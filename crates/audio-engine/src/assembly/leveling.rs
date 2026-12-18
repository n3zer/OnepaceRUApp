use std::{
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::{CalibrationError, CalibrationOptions, FRAMES_PER_MS, ffmpeg, media, soft_limit};
use crate::media::cache::{Cache, FileVersion};

const LEVELED_CACHE_DIR: &str = ".leveled-cache";
const IO_BUF_BYTES: usize = 1024 * 1024;
const CONTENT_HASH_CHUNK: usize = 64 * 1024;

static SOURCE_HASHES: Cache<FileVersion, [u8; 32]> = Cache::new(128, usize::MAX, |_| 1);
static LEVELED_BED: Cache<LeveledBedKey, Vec<f32>> =
    Cache::with_budget(2, crate::pcm_cache_budget_bytes, |samples| {
        samples.capacity() * size_of::<f32>()
    });
static LEVELED_CLIP: Cache<[u8; 32], Vec<f32>> =
    Cache::with_budget(256, crate::pcm_cache_budget_bytes, |samples| {
        samples.capacity() * size_of::<f32>()
    });

pub(crate) fn clear_leveled_caches() {
    LEVELED_BED.clear();
    LEVELED_CLIP.clear();
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct LeveledBedKey {
    source_hash: [u8; 32],
    stream: u32,
    origin_ms_bits: u64,
    gain_db_bits: u64,
    leveling: Leveling,
    two_pass: bool,
    frames: u64,
    filter_hash: u64,
}

impl LeveledBedKey {
    fn disk_tag(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.source_hash);
        hasher.update(self.stream.to_le_bytes());
        hasher.update(self.origin_ms_bits.to_le_bytes());
        hasher.update(self.gain_db_bits.to_le_bytes());
        hasher.update([self.leveling.tag_byte(), u8::from(self.two_pass)]);
        hasher.update(self.frames.to_le_bytes());
        hasher.update(self.filter_hash.to_le_bytes());
        let digest = hasher.finalize();
        hex_prefix(&digest[..16])
    }
}

fn hex_prefix(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[usize::from(b >> 4)] as char);
        out.push(HEX[usize::from(b & 0x0f)] as char);
    }
    out
}

async fn source_content_hash(path: &Path) -> Result<[u8; 32], CalibrationError> {
    let version = FileVersion::read(path)?;
    let owned_path = version.path.clone();
    let hash = SOURCE_HASHES
        .get(version, async move {
            tokio::task::spawn_blocking(move || -> io::Result<[u8; 32]> {
                let mut file = std::fs::File::open(&owned_path)?;
                let len = file.metadata()?.len();
                let mut hasher = Sha256::new();
                hasher.update(len.to_le_bytes());
                let mut buf = vec![0u8; CONTENT_HASH_CHUNK];
                let mut hash_at = |offset: u64| -> io::Result<()> {
                    file.seek(SeekFrom::Start(offset))?;
                    let n = file.read(&mut buf)?;
                    hasher.update(&buf[..n]);
                    Ok(())
                };
                hash_at(0)?;
                if len > CONTENT_HASH_CHUNK as u64 * 2 {
                    hash_at(len / 2)?;
                }
                if len > CONTENT_HASH_CHUNK as u64 {
                    hash_at(len.saturating_sub(CONTENT_HASH_CHUNK as u64))?;
                }
                Ok(hasher.finalize().into())
            })
            .await
            .map_err(io::Error::other)?
        })
        .await?;
    Ok(*hash)
}

fn filter_hash(leveling: Leveling) -> u64 {
    let mut hasher = DefaultHasher::new();
    leveling.filter().hash(&mut hasher);
    hasher.finish()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Leveling {
    #[default]
    Off,
    Gentle,
    Strong,
}

impl Leveling {
    fn tag_byte(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::Gentle => 1,
            Self::Strong => 2,
        }
    }

    fn slug(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Gentle => "gentle",
            Self::Strong => "strong",
        }
    }

    pub(super) fn filter(self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::Gentle => Some(
                "highpass=f=70,dynaudnorm=f=150:g=15:p=0.95:m=8,loudnorm=I=-16:TP=-1.5:LRA=11,alimiter=limit=0.84:attack=5:release=50:level=0:latency=1",
            ),
            Self::Strong => Some(
                "highpass=f=80,acompressor=threshold=-22dB:ratio=4:attack=10:release=180:makeup=2,dynaudnorm=f=120:g=11:p=0.92:m=12,loudnorm=I=-14:TP=-1.5:LRA=7,alimiter=limit=0.84:attack=5:release=50:level=0:latency=1",
            ),
        }
    }

    pub(super) async fn apply(
        self,
        samples: &mut [f32],
        work: &Path,
        track: &str,
        options: &CalibrationOptions,
        two_pass: bool,
    ) -> Result<(), CalibrationError> {
        let Some(filter) = self.filter().filter(|_| !samples.is_empty()) else {
            return Ok(());
        };
        let started = std::time::Instant::now();
        if !two_pass {
            Self::apply_streaming(samples, filter, options).await?;
            tracing::debug!(
                ?self,
                track,
                two_pass = false,
                elapsed_ms = started.elapsed().as_millis() as u64,
                "DSP: dynaudnorm и loudnorm"
            );
            return Ok(());
        }
        tokio::fs::create_dir_all(work).await?;
        let input = tempfile::NamedTempFile::new_in(work)?;
        write_f32_le_file(input.reopen()?, samples)?;
        let measured = Self::measure(input.path(), filter, options).await;
        let applied_filter = measured.as_deref().unwrap_or(filter);
        let output = tempfile::NamedTempFile::new_in(work)?;
        let mut cmd = ffmpeg(options);
        cmd.args(["-f", "f32le", "-ar", "48000", "-ac", "2", "-i"])
            .arg(input.path())
            .args([
                "-af",
                applied_filter,
                "-ar",
                "48000",
                "-ac",
                "2",
                "-f",
                "f32le",
            ])
            .arg(output.path());
        media::run(cmd, options).await?;
        let expected_bytes = samples.len() as u64 * 4;
        if output.reopen()?.metadata()?.len() != expected_bytes {
            return Err(io::Error::other("Выравнивание изменило длительность дорожки").into());
        }
        read_f32_le_file(output.reopen()?, samples)?;
        tracing::debug!(
            ?self,
            track,
            two_pass = measured.is_some(),
            elapsed_ms = started.elapsed().as_millis() as u64,
            "DSP: dynaudnorm и loudnorm"
        );
        Ok(())
    }

    async fn apply_streaming(
        samples: &mut [f32],
        filter: &str,
        options: &CalibrationOptions,
    ) -> Result<(), CalibrationError> {
        let mut cmd = ffmpeg(options);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .args([
                "-protocol_whitelist",
                "file,pipe",
                "-f",
                "f32le",
                "-ar",
                "48000",
                "-ac",
                "2",
                "-i",
                "pipe:0",
                "-af",
                filter,
                "-ar",
                "48000",
                "-ac",
                "2",
                "-f",
                "f32le",
                "pipe:1",
            ]);
        let program = cmd
            .as_std()
            .get_program()
            .to_string_lossy()
            .into_owned();
        let mut child = cmd.spawn().map_err(|error| CalibrationError::Tool {
            program: program.clone(),
            details: error.to_string(),
        })?;
        let mut stdin = child.stdin.take().ok_or_else(|| io::Error::other("missing ffmpeg stdin"))?;
        let mut stdout = child.stdout.take().ok_or_else(|| io::Error::other("missing ffmpeg stdout"))?;
        let mut stderr = child.stderr.take().ok_or_else(|| io::Error::other("missing ffmpeg stderr"))?;
        let expected_bytes = samples.len() * 4;

        let write_fut = async {
            let chunk_floats = IO_BUF_BYTES / 4;
            let mut buf = vec![0u8; chunk_floats * 4];
            for chunk in samples.chunks(chunk_floats) {
                let slice = &mut buf[..chunk.len() * 4];
                copy_f32_to_le_bytes(chunk, slice);
                match stdin.write_all(slice).await {
                    Ok(()) => {}
                    Err(err) if err.kind() == io::ErrorKind::BrokenPipe => break,
                    Err(err) => return Err(err),
                }
            }
            let _ = stdin.shutdown().await;
            drop(stdin);
            Ok::<(), io::Error>(())
        };
        let read_out_fut = async {
            let mut out = Vec::with_capacity(expected_bytes);
            stdout.read_to_end(&mut out).await?;
            Ok::<Vec<u8>, io::Error>(out)
        };
        let read_err_fut = async {
            let mut err = Vec::new();
            stderr.read_to_end(&mut err).await?;
            Ok::<Vec<u8>, io::Error>(err)
        };

        let run_fut = async {
            let (write_res, out_res, err_res) = tokio::join!(write_fut, read_out_fut, read_err_fut);
            let status = child.wait().await?;
            write_res?;
            let out_bytes = out_res?;
            let err_bytes = err_res?;
            Ok::<_, io::Error>((status, out_bytes, err_bytes))
        };

        let (status, out_bytes, err_bytes) = tokio::time::timeout(options.watchdog, run_fut)
            .await
            .map_err(|_| CalibrationError::Tool {
                program: program.clone(),
                details: format!("timed out after {:?}", options.watchdog),
            })??;
        let errors = String::from_utf8_lossy(&err_bytes);
        if !status.success() || !errors.trim().is_empty() {
            return Err(CalibrationError::Tool {
                program,
                details: format!(
                    "{status} {}",
                    errors.trim().chars().take(1000).collect::<String>()
                ),
            });
        }
        if out_bytes.len() != expected_bytes {
            return Err(io::Error::other("Выравнивание изменило длительность дорожки").into());
        }
        copy_le_bytes_to_f32(&out_bytes, samples);
        Ok(())
    }

    async fn measure(input: &Path, filter: &str, options: &CalibrationOptions) -> Option<String> {
        let (normalizer, limiter) = filter.rsplit_once(",alimiter=")?;
        let analysis = format!("{normalizer}:print_format=json");
        let mut cmd = ffmpeg(options);
        cmd.stdin(Stdio::null())
            .kill_on_drop(true)
            .args([
                "-loglevel",
                "info",
                "-f",
                "f32le",
                "-ar",
                "48000",
                "-ac",
                "2",
                "-i",
            ])
            .arg(input)
            .args(["-af", &analysis, "-f", "null", "-"]);
        let result = tokio::time::timeout(options.watchdog, cmd.output())
            .await
            .ok()?
            .ok()?;
        if !result.status.success() {
            return None;
        }
        let log = String::from_utf8_lossy(&result.stderr);
        let stats: serde_json::Value =
            serde_json::from_str(log.get(log.rfind('{')?..=log.rfind('}')?)?).ok()?;
        let values = [
            "input_i",
            "input_tp",
            "input_lra",
            "input_thresh",
            "target_offset",
        ]
        .map(|key| {
            stats
                .get(key)?
                .as_str()?
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())
        });
        let [Some(i), Some(tp), Some(lra), Some(thresh), Some(offset)] = values else {
            return None;
        };
        Some(format!(
            "{normalizer}:linear=true:measured_I={i}:measured_TP={tp}:measured_LRA={lra}:measured_thresh={thresh}:offset={offset},alimiter={limiter}"
        ))
    }
}

fn copy_f32_to_le_bytes(samples: &[f32], dest: &mut [u8]) {
    #[cfg(target_endian = "little")]
    {
        // SAFETY: `samples` is &[f32] of length `n` and `dest` has `n * 4` bytes; reading its raw bytes on little-endian is exact.
        let src = unsafe { std::slice::from_raw_parts(samples.as_ptr() as *const u8, samples.len() * 4) };
        dest.copy_from_slice(src);
    }
    #[cfg(not(target_endian = "little"))]
    {
        for (out, sample) in dest.chunks_exact_mut(4).zip(samples) {
            out.copy_from_slice(&sample.to_le_bytes());
        }
    }
}

fn copy_le_bytes_to_f32(src: &[u8], dest: &mut [f32]) {
    #[cfg(target_endian = "little")]
    {
        // SAFETY: `dest` has `n` f32 elements (`n * 4` bytes) and `src` has `n * 4` bytes on little-endian.
        unsafe {
            std::ptr::copy_nonoverlapping(src.as_ptr(), dest.as_mut_ptr() as *mut u8, dest.len() * 4);
        }
        for sample in dest {
            if !sample.is_finite() {
                *sample = 0.0;
            }
        }
    }
    #[cfg(not(target_endian = "little"))]
    {
        for (sample, raw) in dest.iter_mut().zip(src.chunks_exact(4)) {
            let v = f32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
            *sample = if v.is_finite() { v } else { 0.0 };
        }
    }
}

fn write_f32_le_file(file: std::fs::File, samples: &[f32]) -> io::Result<()> {
    let mut writer = BufWriter::with_capacity(IO_BUF_BYTES, file);
    let chunk_floats = IO_BUF_BYTES / 4;
    let mut buf = vec![0u8; chunk_floats * 4];
    for chunk in samples.chunks(chunk_floats) {
        let slice = &mut buf[..chunk.len() * 4];
        copy_f32_to_le_bytes(chunk, slice);
        writer.write_all(slice)?;
    }
    writer.flush()
}

fn read_f32_le_file(file: std::fs::File, samples: &mut [f32]) -> io::Result<()> {
    let mut reader = BufReader::with_capacity(IO_BUF_BYTES, file);
    let chunk_floats = IO_BUF_BYTES / 4;
    let mut buf = vec![0u8; chunk_floats * 4];
    for chunk in samples.chunks_mut(chunk_floats) {
        let slice = &mut buf[..chunk.len() * 4];
        reader.read_exact(slice)?;
        copy_le_bytes_to_f32(slice, chunk);
    }
    Ok(())
}

fn persist_f32_cache(path: PathBuf, samples: Arc<Vec<f32>>) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
        let temp = tempfile::NamedTempFile::new_in(parent)?;
        write_f32_le_file(temp.reopen()?, &samples)?;
        temp.into_temp_path()
            .persist(&path)
            .map_err(|error| error.error)?;
    }
    Ok(())
}

fn read_f32_cache_range(
    path: &Path,
    expected_total_frames: Option<u64>,
    start_frame: u64,
    frames: u64,
) -> Option<Vec<f32>> {
    let file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let frame_bytes = 8_u64;
    if let Some(total) = expected_total_frames {
        if len != total.saturating_mul(frame_bytes) {
            return None;
        }
    } else if !len.is_multiple_of(frame_bytes) {
        return None;
    }
    let byte_offset = start_frame.checked_mul(frame_bytes)?;
    let byte_len = frames.checked_mul(frame_bytes)?;
    if byte_offset.checked_add(byte_len)? > len {
        return None;
    }
    let mut reader = BufReader::with_capacity(IO_BUF_BYTES.min(byte_len.max(4096) as usize), file);
    reader.seek(SeekFrom::Start(byte_offset)).ok()?;
    let mut samples = vec![0.0_f32; (frames as usize) * 2];
    let chunk_floats = IO_BUF_BYTES / 4;
    let mut buf = vec![0u8; chunk_floats * 4];
    for chunk in samples.chunks_mut(chunk_floats) {
        let slice = &mut buf[..chunk.len() * 4];
        reader.read_exact(slice).ok()?;
        copy_le_bytes_to_f32(slice, chunk);
    }
    Some(samples)
}

fn extract_stereo_window_with_gain(
    src: &[f32],
    start_frame: i64,
    frames: u64,
    gain_db: f64,
) -> Vec<f32> {
    let expected_samples = (frames as usize) * 2;
    let total_frames = (src.len() / 2) as i64;
    let linear_gain = 10.0_f32.powf(gain_db as f32 / 20.0);
    let mut out = vec![0.0_f32; expected_samples];
    let copy_frames = |slice: &mut [f32], base_frame: i64| {
        for (idx, stereo) in slice.chunks_exact_mut(2).enumerate() {
            let src_idx = base_frame + idx as i64;
            if src_idx >= 0 && src_idx < total_frames {
                let s = src_idx as usize * 2;
                stereo[0] = soft_limit(src[s] * linear_gain);
                stereo[1] = soft_limit(src[s + 1] * linear_gain);
            }
        }
    };
    if frames >= 48_000 * 10
        && let Ok(pool) = crate::render_thread_pool()
    {
        use rayon::prelude::*;
        let chunk_floats = (48_000 * 5) * 2;
        pool.install(|| {
            out.par_chunks_mut(chunk_floats)
                .enumerate()
                .for_each(|(chunk_idx, slice)| {
                    let base = start_frame + (chunk_idx * (chunk_floats / 2)) as i64;
                    copy_frames(slice, base);
                });
        });
    } else {
        copy_frames(&mut out, start_frame);
    }
    out
}

/// Loads or computes the leveled Japanese fallback bed (before `jp_volume_envelope`),
/// caching full-length results in RAM and under `<job_dir>/.leveled-cache/` keyed by
/// source content hash + leveling preset.
#[allow(clippy::too_many_arguments)]
pub(super) async fn leveled_jp_bed(
    reference: &Path,
    origin_ms: f64,
    stream: u32,
    gain_db: f64,
    start_ms: u64,
    frames: u64,
    full_frames: u64,
    job_dir: Option<&Path>,
    work_dir: &Path,
    options: &CalibrationOptions,
    leveling: Leveling,
    two_pass: bool,
) -> Result<Arc<Vec<f32>>, CalibrationError> {
    let source_hash = source_content_hash(reference).await?;
    let full_key = LeveledBedKey {
        source_hash,
        stream,
        origin_ms_bits: origin_ms.to_bits(),
        gain_db_bits: gain_db.to_bits(),
        leveling,
        two_pass,
        frames: full_frames,
        filter_hash: filter_hash(leveling),
    };
    let disk_path = (leveling != Leveling::Off)
        .then(|| job_dir)
        .flatten()
        .map(|dir| {
            dir.join(LEVELED_CACHE_DIR)
                .join(format!("jp-{}-{}.f32le", full_key.disk_tag(), leveling.slug()))
        });

    let is_full = start_ms == 0 && frames == full_frames;
    let full_start_frame = ((origin_ms.max(0.0) - origin_ms) * FRAMES_PER_MS as f64).round() as i64;
    if is_full {
        return LEVELED_BED
            .get(full_key.clone(), async {
                if let Some(cache_path) = disk_path.clone() {
                    let read_path = cache_path.clone();
                    if let Ok(Some(cached)) = tokio::task::spawn_blocking(move || {
                        read_f32_cache_range(&read_path, Some(full_frames), 0, full_frames)
                    })
                    .await
                    {
                        tracing::debug!(?leveling, path = %cache_path.display(), "Кэш выровненной JP-дорожки найден");
                        return Ok(cached);
                    }
                }
                let decoded = media::decoded_stereo_pcm(reference, stream, origin_ms, options).await?;
                let mut samples = tokio::task::spawn_blocking(move || {
                    extract_stereo_window_with_gain(decoded.samples(), full_start_frame, full_frames, gain_db)
                })
                .await
                .map_err(io::Error::other)?;
                leveling
                    .apply(&mut samples, work_dir, "jp", options, two_pass)
                    .await?;
                let arc_samples = Arc::new(samples);
                if let Some(cache_path) = disk_path {
                    let to_save = Arc::clone(&arc_samples);
                    let _ = tokio::task::spawn_blocking(move || persist_f32_cache(cache_path, to_save))
                        .await;
                }
                Ok::<_, CalibrationError>(Arc::try_unwrap(arc_samples).unwrap_or_else(|arc| (*arc).clone()))
            })
            .await;
    }

    let clip_start_ms = (origin_ms + start_ms as f64).max(0.0);
    let rel_start_frame = ((clip_start_ms - origin_ms) * FRAMES_PER_MS as f64).round() as i64;
    if let Ok(cache_frame) = u64::try_from(rel_start_frame - full_start_frame) {
        if let Some(full) = LEVELED_BED.ready(&full_key) {
            let s = (cache_frame as usize) * 2;
            let e = s.saturating_add((frames as usize) * 2);
            if e <= full.len() {
                return Ok(Arc::new(full[s..e].to_vec()));
            }
        }
        if let Some(cache_path) = disk_path
            && let Ok(Some(sliced)) = tokio::task::spawn_blocking(move || {
                read_f32_cache_range(&cache_path, Some(full_frames), cache_frame, frames)
            })
            .await
        {
            return Ok(Arc::new(sliced));
        }
    }

    let decoded = media::decoded_stereo_pcm(reference, stream, origin_ms, options).await?;
    let mut samples = tokio::task::spawn_blocking(move || {
        extract_stereo_window_with_gain(
            decoded.samples(),
            rel_start_frame,
            frames,
            gain_db,
        )
    })
    .await
    .map_err(io::Error::other)?;
    leveling
        .apply(&mut samples, work_dir, "jp", options, two_pass)
        .await?;
    Ok(Arc::new(samples))
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn clip_leveling_key(
    path: &Path,
    stream: u32,
    start_ms: f64,
    frames: u64,
    pace: f64,
    gain_db: f64,
    separated: bool,
    overlaps: &[std::ops::Range<u64>],
    leveling: Leveling,
    two_pass: bool,
) -> Result<[u8; 32], CalibrationError> {
    let source_hash = source_content_hash(path).await?;
    let mut hasher = Sha256::new();
    hasher.update(source_hash);
    hasher.update(stream.to_le_bytes());
    hasher.update(start_ms.to_bits().to_le_bytes());
    hasher.update(frames.to_le_bytes());
    hasher.update(pace.to_bits().to_le_bytes());
    hasher.update(gain_db.to_bits().to_le_bytes());
    hasher.update([u8::from(separated), leveling.tag_byte(), u8::from(two_pass)]);
    hasher.update((overlaps.len() as u64).to_le_bytes());
    for range in overlaps {
        hasher.update(range.start.to_le_bytes());
        hasher.update(range.end.to_le_bytes());
    }
    hasher.update(filter_hash(leveling).to_le_bytes());
    Ok(hasher.finalize().into())
}

pub(super) async fn try_read_cached_leveled_clip(
    key: [u8; 32],
    frames: u64,
    job_dir: &Path,
    leveling: Leveling,
) -> Option<Vec<f32>> {
    if leveling == Leveling::Off {
        return None;
    }
    if let Some(hit) = LEVELED_CLIP.ready(&key)
        && hit.len() == (frames as usize) * 2
    {
        return Some((*hit).clone());
    }
    if frames < 48_000 {
        return None;
    }
    let path = job_dir
        .join(LEVELED_CACHE_DIR)
        .join(format!("ru-{}-{}.f32le", hex_prefix(&key[..16]), leveling.slug()));
    let loaded = tokio::task::spawn_blocking(move || read_f32_cache_range(&path, Some(frames), 0, frames))
        .await
        .ok()
        .flatten()?;
    let _ = LEVELED_CLIP
        .get(key, async { Ok::<_, CalibrationError>(loaded.clone()) })
        .await;
    Some(loaded)
}

pub(super) async fn apply_and_cache_clip(
    key: Option<[u8; 32]>,
    samples: &mut Vec<f32>,
    frames: u64,
    job_dir: &Path,
    work: &Path,
    track: &str,
    options: &CalibrationOptions,
    leveling: Leveling,
    two_pass: bool,
) -> Result<(), CalibrationError> {
    if leveling == Leveling::Off {
        return Ok(());
    }
    if let Some(cache_key) = key
        && let Some(cached) = try_read_cached_leveled_clip(cache_key, frames, job_dir, leveling).await
    {
        *samples = cached;
        return Ok(());
    }
    leveling.apply(samples, work, track, options, two_pass).await?;
    if let Some(cache_key) = key {
        let arc_samples = Arc::new(samples.clone());
        let _ = LEVELED_CLIP
            .get(cache_key, async { Ok::<_, CalibrationError>((*arc_samples).clone()) })
            .await;
        if frames >= 48_000 {
            let path = job_dir
                .join(LEVELED_CACHE_DIR)
                .join(format!("ru-{}-{}.f32le", hex_prefix(&cache_key[..16]), leveling.slug()));
            let _ = tokio::task::spawn_blocking(move || persist_f32_cache(path, arc_samples)).await;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_the_preset_filters() {
        assert_eq!(Leveling::Off.filter(), None);
        let gentle = Leveling::Gentle.filter().unwrap();
        assert!(gentle.starts_with("highpass=f=70,dynaudnorm=f=150:g=15:p=0.95:m=8,"));
        assert!(gentle.contains("loudnorm=I=-16:TP=-1.5:LRA=11"));
        let strong = Leveling::Strong.filter().unwrap();
        assert!(strong.starts_with("highpass=f=80,acompressor=threshold=-22dB:ratio=4:"));
        assert!(strong.contains("dynaudnorm=f=120:g=11:p=0.92:m=12,loudnorm=I=-14:TP=-1.5:LRA=7"));
        for filter in [gentle, strong] {
            assert!(filter.ends_with("alimiter=limit=0.84:attack=5:release=50:level=0:latency=1"));
        }
    }

    #[tokio::test]
    async fn lifts_quiet_audio_and_limits_peaks() {
        use std::f32::consts::TAU;

        let options = CalibrationOptions::default();
        let work = tempfile::tempdir().unwrap();
        let input: Vec<_> = (0..480_000)
            .flat_map(|frame| {
                let amplitude = if (288_000..292_800).contains(&frame) {
                    0.99
                } else {
                    0.025
                };
                let tone = (TAU * 440.0 * frame as f32 / 48_000.0).sin();
                [amplitude * tone; 2]
            })
            .collect();
        let quiet = 48_000 * 2..144_000 * 2;
        let rms = |samples: &[f32]| {
            (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32)
                .sqrt()
        };
        for preset in [Leveling::Gentle, Leveling::Strong] {
            let mut output = input.clone();
            preset
                .apply(&mut output, work.path(), "test", &options, false)
                .await
                .unwrap();
            assert!(
                rms(&output[quiet.clone()]) > rms(&input[quiet.clone()]) * 1.5,
                "{preset:?}"
            );
            let pcm = work.path().join("leveled.pcm");
            let mut file = BufWriter::new(std::fs::File::create(&pcm).unwrap());
            for sample in output {
                file.write_all(&sample.to_le_bytes()).unwrap();
            }
            file.flush().unwrap();
            drop(file);
            let measured = ffmpeg(&options)
                .args([
                    "-loglevel",
                    "info",
                    "-f",
                    "f32le",
                    "-ar",
                    "48000",
                    "-ac",
                    "2",
                    "-i",
                ])
                .arg(&pcm)
                .args(["-af", "ebur128=peak=true", "-f", "null", "-"])
                .output()
                .await
                .unwrap();
            assert!(measured.status.success());
            let log = String::from_utf8_lossy(&measured.stderr);
            let peak: f32 = log
                .lines()
                .rev()
                .find_map(|line| {
                    line.trim()
                        .strip_prefix("Peak:")?
                        .split_whitespace()
                        .next()?
                        .parse()
                        .ok()
                })
                .expect("integrated true peak");
            assert!(peak <= -1.0, "{preset:?}: {peak} dBTP");
            println!("{preset:?}: {peak} dBTP");
        }
    }

    #[tokio::test]
    async fn leveled_jp_bed_caches_by_source_hash_and_preset_independently_of_envelope() {
        let dir = tempfile::tempdir().unwrap();
        let ref_path = dir.path().join("ref.mka");
        let job_dir = dir.path().join("job");
        let work_dir = dir.path().join("work");
        std::fs::create_dir_all(&job_dir).unwrap();
        std::fs::create_dir_all(&work_dir).unwrap();
        let options = CalibrationOptions::default();
        let mut cmd = ffmpeg(&options);
        cmd.args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=220:sample_rate=48000:duration=3",
            "-ac",
            "2",
            "-c:a",
            "pcm_s16le",
        ])
        .arg(&ref_path);
        media::run(cmd, &options).await.unwrap();

        let frames = 3 * 48_000_u64;
        clear_leveled_caches();
        let first = leveled_jp_bed(
            &ref_path,
            0.0,
            0,
            0.0,
            0,
            frames,
            frames,
            Some(&job_dir),
            &work_dir,
            &options,
            Leveling::Gentle,
            false,
        )
        .await
        .unwrap();
        assert_eq!(first.len(), (frames as usize) * 2);
        let cache_files: Vec<_> = std::fs::read_dir(job_dir.join(LEVELED_CACHE_DIR))
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .collect();
        assert_eq!(cache_files.len(), 1);
        assert!(cache_files[0].file_name().unwrap().to_string_lossy().ends_with("-gentle.f32le"));

        // Clear RAM cache and verify disk cache hit without re-running FFmpeg (even with invalid ffmpeg path).
        clear_leveled_caches();
        let broken_ffmpeg = CalibrationOptions {
            ffmpeg: dir.path().join("nonexistent-ffmpeg"),
            ..options.clone()
        };
        let second = leveled_jp_bed(
            &ref_path,
            0.0,
            0,
            0.0,
            0,
            frames,
            frames,
            Some(&job_dir),
            &work_dir,
            &broken_ffmpeg,
            Leveling::Gentle,
            false,
        )
        .await
        .unwrap();
        assert_eq!(*first, *second);

        // Partial slice also reuses the disk cache without FFmpeg.
        let slice = leveled_jp_bed(
            &ref_path,
            0.0,
            0,
            0.0,
            1_000,
            48_000,
            frames,
            Some(&job_dir),
            &work_dir,
            &broken_ffmpeg,
            Leveling::Gentle,
            false,
        )
        .await
        .unwrap();
        assert_eq!(slice.as_slice(), &first[48_000 * 2..96_000 * 2]);

        // Switching preset misses the Gentle key and builds a distinct Strong cache entry.
        let strong = leveled_jp_bed(
            &ref_path,
            0.0,
            0,
            0.0,
            0,
            frames,
            frames,
            Some(&job_dir),
            &work_dir,
            &options,
            Leveling::Strong,
            false,
        )
        .await
        .unwrap();
        assert_ne!(*first, *strong);
    }
}
