use std::{
    fs::File,
    io::{self, BufReader, BufWriter, Read, Write},
    path::Path,
    time::UNIX_EPOCH,
};

use sha2::{Digest, Sha256};
use tokio::fs;

use super::{FingerprintError, FingerprintExtractor, FrameFingerprint, PresentationTimestamp};

// Little-endian version 1. Header: magic/version, source stamp, frame count.
// Each record stores the time base with its PTS so clip changes never need rounding.
// Bump the version when preprocessing, hashing, or masking semantics change.
const MAGIC: [u8; 8] = *b"OPFPH\0\0\x01";
const HEADER_BYTES: u64 = 48;
const RECORD_BYTES: u64 = 29;
type SourceStamp = [u8; 32];

/// Saves a standalone .fphash file. Source-bound debug caching uses `extract_cached`.
pub fn save_fingerprints(
    path: impl AsRef<Path>,
    frames: &[FrameFingerprint],
) -> Result<(), FingerprintError> {
    save(path.as_ref(), frames, [0; 32])
}

/// Loads fingerprints from a .fphash file, validating the version and record sizes.
pub fn load_fingerprints(
    path: impl AsRef<Path>,
) -> Result<Vec<FrameFingerprint>, FingerprintError> {
    read(path.as_ref(), None)?.ok_or(FingerprintError::InvalidCache("missing fingerprints"))
}

pub(super) async fn extract_cached(
    extractor: &FingerprintExtractor,
    source: &Path,
    cache: &Path,
) -> Result<Vec<FrameFingerprint>, FingerprintError> {
    let source = fs::canonicalize(source).await?;
    let cache = std::path::absolute(cache)?;
    match fs::canonicalize(&cache).await {
        Ok(path) if path == source => return Err(FingerprintError::CacheOverlapsSource),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let stamp = source_stamp(&source).await?;
    let existing = tokio::task::spawn_blocking({
        let cache = cache.clone();
        move || read(&cache, Some(stamp))
    })
    .await
    .map_err(io::Error::other)?;
    match existing {
        Ok(Some(frames)) if !frames.is_empty() => {
            if source_stamp(&source).await? != stamp {
                return Err(FingerprintError::SourceChanged);
            }
            return Ok(frames);
        }
        Ok(_) | Err(FingerprintError::InvalidCache(_)) => {}
        Err(FingerprintError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }

    let frames = extractor.extract(&source).await?;
    if source_stamp(&source).await? != stamp {
        return Err(FingerprintError::SourceChanged);
    }
    tokio::task::spawn_blocking(move || {
        save(&cache, &frames, stamp)?;
        Ok(frames)
    })
    .await
    .map_err(io::Error::other)?
}

async fn source_stamp(path: &Path) -> Result<SourceStamp, FingerprintError> {
    let meta = fs::metadata(path).await?;
    if !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "fingerprint source must be a regular file",
        )
        .into());
    }
    let modified_ns = match meta.modified()?.duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_nanos() as i128,
        Err(error) => -(error.duration().as_nanos() as i128),
    };
    let mut hash = Sha256::new();
    hash.update(path.as_os_str().as_encoded_bytes());
    hash.update(meta.len().to_le_bytes());
    hash.update(modified_ns.to_le_bytes());
    Ok(hash.finalize().into())
}

fn save(
    path: &Path,
    frames: &[FrameFingerprint],
    stamp: SourceStamp,
) -> Result<(), FingerprintError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    {
        let mut writer = BufWriter::new(temp.as_file_mut());
        writer.write_all(&MAGIC)?;
        writer.write_all(&stamp)?;
        writer.write_all(&(frames.len() as u64).to_le_bytes())?;
        for frame in frames {
            validate_frame(frame)?;
            writer.write_all(&frame.pkt_pts_time.ticks.to_le_bytes())?;
            writer.write_all(&frame.pkt_pts_time.time_base_num.to_le_bytes())?;
            writer.write_all(&frame.pkt_pts_time.time_base_den.to_le_bytes())?;
            writer.write_all(&frame.dhash.to_le_bytes())?;
            writer.write_all(&frame.entropy.to_le_bytes())?;
            writer.write_all(&[u8::from(frame.is_masked)])?;
        }
        writer.flush()?;
    }
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|error| error.error)?;
    Ok(())
}

fn read(
    path: &Path,
    expected: Option<SourceStamp>,
) -> Result<Option<Vec<FrameFingerprint>>, FingerprintError> {
    let file = File::open(path)?;
    let bytes = file.metadata()?.len();
    let mut reader = BufReader::new(file);
    if read_exact::<8>(&mut reader)? != MAGIC {
        return Err(FingerprintError::InvalidCache("unknown magic or version"));
    }
    let stamp = read_exact::<32>(&mut reader)?;
    if expected.is_some_and(|expected| stamp != expected) {
        return Ok(None);
    }
    let count = u64::from_le_bytes(read_exact(&mut reader)?);
    if count
        .checked_mul(RECORD_BYTES)
        .and_then(|body| body.checked_add(HEADER_BYTES))
        != Some(bytes)
    {
        return Err(FingerprintError::InvalidCache(
            "frame count does not match file length",
        ));
    }
    let count = usize::try_from(count)
        .map_err(|_| FingerprintError::InvalidCache("frame count is too large"))?;
    let mut frames = Vec::new();
    frames.try_reserve_exact(count).map_err(io::Error::other)?;
    for _ in 0..count {
        let frame = FrameFingerprint {
            pkt_pts_time: PresentationTimestamp {
                ticks: i64::from_le_bytes(read_exact(&mut reader)?),
                time_base_num: u32::from_le_bytes(read_exact(&mut reader)?),
                time_base_den: u32::from_le_bytes(read_exact(&mut reader)?),
            },
            dhash: u64::from_le_bytes(read_exact(&mut reader)?),
            entropy: f32::from_le_bytes(read_exact(&mut reader)?),
            is_masked: match read_exact::<1>(&mut reader)?[0] {
                0 => false,
                1 => true,
                _ => return Err(FingerprintError::InvalidCache("invalid masking flag")),
            },
        };
        validate_frame(&frame)?;
        frames.push(frame);
    }
    Ok(Some(frames))
}

fn validate_frame(frame: &FrameFingerprint) -> Result<(), FingerprintError> {
    if frame.pkt_pts_time.time_base_num == 0
        || frame.pkt_pts_time.time_base_den == 0
        || frame.pkt_pts_time.ticks == i64::MIN
    {
        return Err(FingerprintError::InvalidCache("invalid frame timestamp"));
    }
    if !(0.0..=16_256.25).contains(&frame.entropy) {
        return Err(FingerprintError::InvalidCache("invalid luminance variance"));
    }
    Ok(())
}

fn read_exact<const N: usize>(reader: &mut impl Read) -> Result<[u8; N], FingerprintError> {
    let mut bytes = [0; N];
    match reader.read_exact(&mut bytes) {
        Ok(()) => Ok(bytes),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
            Err(FingerprintError::InvalidCache("truncated header or record"))
        }
        Err(error) => Err(error.into()),
    }
}
