use std::sync::atomic::{AtomicUsize, Ordering};

use storage::{Episode, JobCheckpoint};

use super::*;

const RECEIPT: UploadConfirmation = UploadConfirmation {
    chat_id: -100,
    message_id: 12,
    file_size_bytes: 2048,
};

async fn create_job(repository: &Repository, job_id: &str, episode_id: &str, number: i64) {
    repository
        .upsert_episode(&Episode {
            id: episode_id.to_owned(),
            arc: "Test".into(),
            episode_number: number,
            title: format!("Episode {number}"),
            original_episode_numbers: vec![42],
        })
        .await
        .unwrap();
    repository
        .enqueue_job(job_id, "batch", episode_id, "audit", "manifest.json")
        .await
        .unwrap();
}

async fn approve(repository: &Repository, job_id: &str) {
    let job = repository.get_job(job_id).await.unwrap().unwrap();
    repository
        .update_checkpoint(
            job_id,
            job.revision,
            &JobCheckpoint {
                status: JobStatus::AutoApprove,
                ..job.checkpoint
            },
        )
        .await
        .unwrap();
}

async fn record_upload(repository: &Repository, episode_id: &str, message_id: i64) {
    assert!(
        repository
            .record_upload(
                episode_id,
                RECEIPT.chat_id,
                message_id,
                "telegram-file",
                RECEIPT.file_size_bytes
            )
            .await
            .unwrap()
    );
}

async fn fill(path: PathBuf) -> Result<(), MediaCacheError> {
    fs::write(path, b"donor media").await?;
    Ok(())
}

#[tokio::test]
async fn concurrent_and_reopened_managers_share_one_donor_per_episode_and_studio() {
    let temp = tempfile::tempdir().unwrap();
    let repository = Repository::in_memory().await.unwrap();
    let first = MediaCacheManager::open(temp.path(), repository.clone())
        .await
        .unwrap();
    let second = MediaCacheManager::open(temp.path(), repository.clone())
        .await
        .unwrap();
    let fills = AtomicUsize::new(0);
    let download = |path| async {
        fills.fetch_add(1, Ordering::Relaxed);
        time::sleep(Duration::from_millis(60)).await;
        fill(path).await
    };
    let (left, right) = tokio::join!(
        first.acquire_donor(42, "AniLibria", download),
        second.acquire_donor(42, " anilibria ", download)
    );
    let left = left.unwrap();
    let right = right.unwrap();
    assert_eq!(left.path(), right.path());
    assert_eq!(fills.load(Ordering::Relaxed), 1);
    assert_eq!(fs::read(left.path()).await.unwrap(), b"donor media");
    let path = left.path().to_owned();
    drop((left, right, first, second));

    let reopened = MediaCacheManager::open(temp.path(), repository)
        .await
        .unwrap();
    let same = reopened
        .acquire_donor(42, "ANILIBRIA", download)
        .await
        .unwrap();
    assert_eq!(same.path(), path);
    assert_eq!(fills.load(Ordering::Relaxed), 1);
    let different_studio = reopened.acquire_donor(42, "AniDUB", fill).await.unwrap();
    let different_episode = reopened.acquire_donor(43, "AniLibria", fill).await.unwrap();
    assert_ne!(same.path(), different_studio.path());
    assert_ne!(same.path(), different_episode.path());
}

#[tokio::test]
async fn failed_fills_leave_no_published_or_partial_media() {
    let temp = tempfile::tempdir().unwrap();
    let repository = Repository::in_memory().await.unwrap();
    let cache = MediaCacheManager::open(temp.path(), repository)
        .await
        .unwrap();
    let result = cache
        .acquire_donor(42, "AniDUB", |path| async {
            fs::write(path, b"partial download").await?;
            Err(io::Error::other("download interrupted").into())
        })
        .await;
    assert!(matches!(result, Err(MediaCacheError::Io(_))));
    assert!(
        fs::read_dir(cache.root.join("donors"))
            .await
            .unwrap()
            .next_entry()
            .await
            .unwrap()
            .is_none()
    );
    let retry = cache.acquire_donor(42, "AniDUB", fill).await.unwrap();
    assert_eq!(fs::read(retry.path()).await.unwrap(), b"donor media");
}

#[tokio::test]
async fn job_cleanup_checks_the_approved_job_and_its_exact_upload() {
    let temp = tempfile::tempdir().unwrap();
    let repository = Repository::in_memory().await.unwrap();
    create_job(&repository, "job-a", "pace-a", 1).await;
    create_job(&repository, "job-b", "pace-b", 2).await;
    let cache = MediaCacheManager::open(temp.path(), repository.clone())
        .await
        .unwrap();
    let workspace = cache.job_sources("job-a").await.unwrap();
    let sources = workspace.path().to_owned();
    fs::write(sources.join("download.part"), b"partial")
        .await
        .unwrap();
    fs::write(sources.join("one-pace-source.mkv"), b"source")
        .await
        .unwrap();
    drop(workspace);

    // An upload for another job in the same batch cannot confirm this job.
    record_upload(&repository, "pace-b", RECEIPT.message_id + 1).await;
    assert!(matches!(
        cache.cleanup_job("job-a", RECEIPT).await,
        Err(MediaCacheError::NotAutoApproved(_))
    ));
    approve(&repository, "job-a").await;
    assert!(matches!(
        cache.cleanup_job("job-a", RECEIPT).await,
        Err(MediaCacheError::UploadUnconfirmed(_))
    ));
    record_upload(&repository, "pace-a", RECEIPT.message_id).await;
    let wrong_message = UploadConfirmation {
        message_id: RECEIPT.message_id + 1,
        ..RECEIPT
    };
    assert!(matches!(
        cache.cleanup_job("job-a", wrong_message).await,
        Err(MediaCacheError::UploadUnconfirmed(_))
    ));

    let in_use = cache.job_sources("job-a").await.unwrap();
    let other = cache.job_sources("job-b").await.unwrap();
    fs::write(other.path().join("keep.mkv"), b"unrelated")
        .await
        .unwrap();
    let donor = cache.acquire_donor(42, "AniLibria", fill).await.unwrap();
    assert_eq!(
        cache.cleanup_job("job-a", RECEIPT).await.unwrap(),
        CleanupOutcome::InUse
    );
    assert!(sources.join("one-pace-source.mkv").is_file());
    drop(in_use);
    assert_eq!(
        cache.cleanup_job("job-a", RECEIPT).await.unwrap(),
        CleanupOutcome::Removed
    );
    assert!(!sources.exists());
    assert!(other.path().join("keep.mkv").is_file());
    assert!(donor.path().is_file());
    assert_eq!(
        cache.cleanup_job("job-a", RECEIPT).await.unwrap(),
        CleanupOutcome::Missing
    );
}

#[tokio::test]
async fn donor_cleanup_can_only_remove_an_idle_entry_with_confirmed_upload() {
    let temp = tempfile::tempdir().unwrap();
    let repository = Repository::in_memory().await.unwrap();
    create_job(&repository, "finished", "pace-a", 1).await;
    approve(&repository, "finished").await;
    let cache = MediaCacheManager::open(temp.path(), repository.clone())
        .await
        .unwrap();
    let other_manager = MediaCacheManager::open(temp.path(), repository.clone())
        .await
        .unwrap();
    let first = cache.acquire_donor(42, "AniLibria", fill).await.unwrap();
    let second = other_manager
        .acquire_donor(42, "AniLibria", fill)
        .await
        .unwrap();
    let path = first.path().to_owned();
    let retained = cache.acquire_donor(42, "AniDUB", fill).await.unwrap();
    let evict = || cache.cleanup_donor("finished", RECEIPT, 42, "AniLibria");

    drop(first);
    assert_eq!(evict().await.unwrap(), CleanupOutcome::InUse);
    drop(second);
    assert!(matches!(
        evict().await,
        Err(MediaCacheError::UploadUnconfirmed(_))
    ));
    assert!(path.is_file());
    record_upload(&repository, "pace-a", RECEIPT.message_id).await;
    assert_eq!(evict().await.unwrap(), CleanupOutcome::Removed);
    assert!(!path.exists());
    assert!(retained.path().is_file());
    assert_eq!(evict().await.unwrap(), CleanupOutcome::Missing);
}

#[tokio::test]
async fn cancelling_cleanup_keeps_the_exclusive_lock_until_deletion_finishes() {
    let temp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(temp.path()).await.unwrap();
    let path = root.join("source.mkv");
    fs::write(&path, b"temporary source").await.unwrap();
    let lock_path = root.join("source.lock");
    let exclusive = lock(lock_path.clone(), LockMode::Exclusive).await.unwrap();
    let (started, started_rx) = tokio::sync::oneshot::channel();
    let (finish, finish_rx) = std::sync::mpsc::channel();
    let task = tokio::spawn(remove_locked(exclusive, path.clone(), move |path| {
        let _ = started.send(());
        finish_rx.recv().map_err(io::Error::other)?;
        std::fs::remove_file(path)
    }));
    started_rx.await.unwrap();
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    assert!(try_exclusive(lock_path.clone()).await.unwrap().is_none());
    finish.send(()).unwrap();
    let _new_lease = time::timeout(Duration::from_secs(5), lock(lock_path, LockMode::Shared))
        .await
        .unwrap()
        .unwrap();
    assert!(!path.exists());
}

#[cfg(unix)]
#[tokio::test]
async fn cleanup_rejects_a_job_directory_linked_outside_the_cache() {
    let temp = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let repository = Repository::in_memory().await.unwrap();
    create_job(&repository, "job", "pace-a", 1).await;
    approve(&repository, "job").await;
    record_upload(&repository, "pace-a", RECEIPT.message_id).await;
    let cache = MediaCacheManager::open(temp.path(), repository)
        .await
        .unwrap();
    let link = cache.root.join("job-sources").join(job_key("job"));
    fs::write(
        outside.path().join("preserve.mkv"),
        b"not owned by this cache",
    )
    .await
    .unwrap();
    std::os::unix::fs::symlink(outside.path(), &link).unwrap();

    assert!(matches!(cache.cleanup_job("job", RECEIPT).await,
        Err(MediaCacheError::InvalidDirectory(path)) if path == link));
    assert!(outside.path().join("preserve.mkv").is_file());
}
