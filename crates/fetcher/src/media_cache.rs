use std::{
    fs::{File, Metadata, TryLockError},
    future::Future,
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use core_types::JobStatus;
use sha2::{Digest, Sha256};
use storage::{Repository, StorageError};
use thiserror::Error;
use tokio::{fs, time};

use crate::{DonorDownloader, DonorError, DonorRelease, DownloadProgress};

const LOCK_RETRY: Duration = Duration::from_millis(25);

#[derive(Debug, Error)]
pub enum MediaCacheError {
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error(transparent)]
    Download(#[from] DonorError),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("a donor cache key requires a positive episode number and a studio")]
    InvalidDonorKey,
    #[error("expected a regular, nonempty media file at {}", .0.display())]
    InvalidMedia(PathBuf),
    #[error("expected a managed directory at {}", .0.display())]
    InvalidDirectory(PathBuf),
    #[error("unknown job {0}")]
    UnknownJob(String),
    #[error("job {0} is not at the approved checkpoint")]
    NotAutoApproved(String),
    #[error("no matching confirmed Telegram upload for job {0}")]
    UploadUnconfirmed(String),
}

/// The exact upload receipt used to authorize cleanup for a job's episode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UploadConfirmation {
    pub chat_id: i64,
    pub message_id: i64,
    pub file_size_bytes: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanupOutcome {
    Removed,
    Missing,
    InUse,
}

/// Keep this lease alive while using the file or directory, including in child processes.
#[derive(Debug)]
#[must_use = "dropping the lease releases the cache lock"]
pub struct CacheLease {
    path: PathBuf,
    _lock: File,
}

impl CacheLease {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// A shared on-disk donor cache and job workspace backed by OS file locks.
/// All workers sharing media must use the same cache root.
#[derive(Debug, Clone)]
pub struct MediaCacheManager {
    root: PathBuf,
    repository: Repository,
}

impl MediaCacheManager {
    pub async fn open(
        root: impl AsRef<Path>,
        repository: Repository,
    ) -> Result<Self, MediaCacheError> {
        fs::create_dir_all(root.as_ref()).await?;
        let root = fs::canonicalize(root).await?;
        for dir in ["donors", "job-sources", "locks"] {
            ensure_directory(&root.join(dir)).await?;
        }
        Ok(Self { root, repository })
    }

    /// Returns a lease on the shared donor, invoking the downloader only on a cache miss.
    pub async fn download_donor(
        &self,
        downloader: &DonorDownloader,
        release: &DonorRelease,
        progress: impl FnMut(DownloadProgress) + Send,
    ) -> Result<CacheLease, MediaCacheError> {
        self.acquire_donor(
            release.episode_number,
            &release.studio,
            |destination| async move {
                downloader.download(release, &destination, progress).await?;
                Ok(())
            },
        )
        .await
    }

    /// Coalesces concurrent fills for the same episode and case-insensitive studio.
    /// The fill callback writes a complete regular file to its private staging path.
    pub async fn acquire_donor<F, Fut>(
        &self,
        episode_number: u32,
        studio: &str,
        fill: F,
    ) -> Result<CacheLease, MediaCacheError>
    where
        F: FnOnce(PathBuf) -> Fut,
        Fut: Future<Output = Result<(), MediaCacheError>>,
    {
        let key = donor_key(episode_number, studio)?;
        let donors = existing_directory(self.root.join("donors")).await?;
        // The gate covers both publication and acquisition of the shared usage lock.
        let _gate = lock(self.lock_path(&key, "gate"), LockMode::Exclusive).await?;
        let path = donors.join(format!("{key}.media"));
        if !media_exists(&path).await? {
            let staging = tempfile::Builder::new()
                .prefix(".fill-")
                .suffix(".part")
                .tempdir_in(donors)?;
            let part = staging.path().join("donor.part");
            fill(part.clone()).await?;
            if !media_exists(&part).await? {
                return Err(MediaCacheError::InvalidMedia(part));
            }
            fs::OpenOptions::new()
                .write(true)
                .open(&part)
                .await?
                .sync_all()
                .await?;
            tempfile::TempPath::try_from_path(&part)?
                .persist_noclobber(&path)
                .map_err(|error| error.error)?;
        }
        let usage = lock(self.lock_path(&key, "use"), LockMode::Shared).await?;
        Ok(CacheLease { path, _lock: usage })
    }

    /// Opens the managed directory for a job's temporary files and source copies.
    /// Shared donors live outside this directory and can be reused by later jobs.
    pub async fn job_sources(&self, job_id: &str) -> Result<CacheLease, MediaCacheError> {
        let key = job_key(job_id);
        let usage = lock(self.lock_path(&key, "use"), LockMode::Shared).await?;
        if self.repository.get_job(job_id).await?.is_none() {
            return Err(MediaCacheError::UnknownJob(job_id.to_owned()));
        }
        let path = existing_directory(self.root.join("job-sources"))
            .await?
            .join(&key);
        ensure_directory(&path).await?;
        Ok(CacheLease { path, _lock: usage })
    }

    /// Removes only the job's managed temporary/source directory after approval and upload.
    pub async fn cleanup_job(
        &self,
        job_id: &str,
        receipt: UploadConfirmation,
    ) -> Result<CleanupOutcome, MediaCacheError> {
        let key = job_key(job_id);
        let Some(usage) = try_exclusive(self.lock_path(&key, "use")).await? else {
            return Ok(CleanupOutcome::InUse);
        };
        self.confirm_upload(job_id, receipt).await?;
        let path = existing_directory(self.root.join("job-sources"))
            .await?
            .join(&key);
        match directory_exists(&path).await? {
            false => Ok(CleanupOutcome::Missing),
            true => remove_locked(usage, path, std::fs::remove_dir_all).await,
        }
    }

    /// Explicitly evicts an idle donor used by the confirmed job.
    /// Call after adjacent jobs are done reusing it, or keep their leases until then.
    pub async fn cleanup_donor(
        &self,
        job_id: &str,
        receipt: UploadConfirmation,
        episode_number: u32,
        studio: &str,
    ) -> Result<CleanupOutcome, MediaCacheError> {
        let key = donor_key(episode_number, studio)?;
        let Some(gate) = try_exclusive(self.lock_path(&key, "gate")).await? else {
            return Ok(CleanupOutcome::InUse);
        };
        let Some(usage) = try_exclusive(self.lock_path(&key, "use")).await? else {
            return Ok(CleanupOutcome::InUse);
        };
        self.confirm_upload(job_id, receipt).await?;
        let path = existing_directory(self.root.join("donors"))
            .await?
            .join(format!("{key}.media"));
        match media_exists(&path).await? {
            false => Ok(CleanupOutcome::Missing),
            true => remove_locked((gate, usage), path, std::fs::remove_file).await,
        }
    }

    fn lock_path(&self, key: &str, purpose: &str) -> PathBuf {
        self.root
            .join("locks")
            .join(format!("{key}.{purpose}.lock"))
    }

    async fn confirm_upload(
        &self,
        job_id: &str,
        receipt: UploadConfirmation,
    ) -> Result<(), MediaCacheError> {
        let job = self
            .repository
            .get_job(job_id)
            .await?
            .ok_or_else(|| MediaCacheError::UnknownJob(job_id.to_owned()))?;
        if job.checkpoint.status != JobStatus::AutoApprove {
            return Err(MediaCacheError::NotAutoApproved(job_id.to_owned()));
        }
        let upload = self
            .repository
            .find_upload(&job.episode_id, receipt.chat_id, receipt.file_size_bytes)
            .await?;
        if !upload.is_some_and(|upload| {
            upload.message_id == receipt.message_id
                && upload.message_id > 0
                && upload.file_size_bytes > 0
                && !upload.file_id.trim().is_empty()
        }) {
            return Err(MediaCacheError::UploadUnconfirmed(job_id.to_owned()));
        }
        if !self
            .repository
            .get_job(job_id)
            .await?
            .is_some_and(|current| {
                current.revision == job.revision
                    && current.checkpoint.status == JobStatus::AutoApprove
            })
        {
            return Err(MediaCacheError::NotAutoApproved(job_id.to_owned()));
        }
        Ok(())
    }
}

fn donor_key(episode_number: u32, studio: &str) -> Result<String, MediaCacheError> {
    let studio = studio.trim().to_lowercase();
    if episode_number == 0 || studio.is_empty() {
        return Err(MediaCacheError::InvalidDonorKey);
    }
    Ok(format!(
        "donor-{episode_number}-{:x}",
        Sha256::digest(studio.as_bytes())
    ))
}

fn job_key(job_id: &str) -> String {
    format!("job-{:x}", Sha256::digest(job_id.as_bytes()))
}

async fn stat(path: &Path) -> Result<Option<Metadata>, io::Error> {
    match fs::symlink_metadata(path).await {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

async fn media_exists(path: &Path) -> Result<bool, MediaCacheError> {
    match stat(path).await? {
        Some(metadata) if metadata.is_file() && metadata.len() > 0 => Ok(true),
        Some(_) => Err(MediaCacheError::InvalidMedia(path.to_owned())),
        None => Ok(false),
    }
}

async fn directory_exists(path: &Path) -> Result<bool, MediaCacheError> {
    match stat(path).await? {
        Some(metadata) if metadata.is_dir() && fs::canonicalize(path).await? == path => Ok(true),
        Some(_) => Err(MediaCacheError::InvalidDirectory(path.to_owned())),
        None => Ok(false),
    }
}

async fn ensure_directory(path: &Path) -> Result<(), MediaCacheError> {
    match fs::create_dir(path).await {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    if directory_exists(path).await? {
        Ok(())
    } else {
        Err(MediaCacheError::InvalidDirectory(path.to_owned()))
    }
}

async fn existing_directory(path: PathBuf) -> Result<PathBuf, MediaCacheError> {
    if directory_exists(&path).await? {
        Ok(path)
    } else {
        Err(MediaCacheError::InvalidDirectory(path))
    }
}

enum LockMode {
    Shared,
    Exclusive,
}

async fn lock_file(path: PathBuf) -> io::Result<File> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("lockfile path has no directory"))?;
    if fs::canonicalize(parent).await? != parent
        || stat(&path)
            .await?
            .is_some_and(|metadata| !metadata.is_file())
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "unsafe cache lock path",
        ));
    }
    // Lockfiles must stay in place to keep independent processes locking the same file.
    Ok(fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .await?
        .into_std()
        .await)
}

async fn lock(path: PathBuf, mode: LockMode) -> io::Result<File> {
    let file = lock_file(path).await?;
    loop {
        let result = match mode {
            LockMode::Shared => file.try_lock_shared(),
            LockMode::Exclusive => file.try_lock(),
        };
        match result {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) => time::sleep(LOCK_RETRY).await,
            Err(TryLockError::Error(error)) => return Err(error),
        }
    }
}

async fn try_exclusive(path: PathBuf) -> io::Result<Option<File>> {
    let file = lock_file(path).await?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

async fn remove_locked(
    locks: impl Send + 'static,
    path: PathBuf,
    remove: impl FnOnce(PathBuf) -> io::Result<()> + Send + 'static,
) -> Result<CleanupOutcome, MediaCacheError> {
    // The blocking deletion keeps its locks even if the caller cancels the future.
    tokio::task::spawn_blocking(move || {
        let _locks = locks;
        match remove(path) {
            Ok(()) => Ok(CleanupOutcome::Removed),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(CleanupOutcome::Missing),
            Err(error) => Err(error.into()),
        }
    })
    .await
    .map_err(io::Error::other)?
}

#[cfg(test)]
#[path = "media_cache_tests.rs"]
mod tests;
