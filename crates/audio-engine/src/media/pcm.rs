use std::{
    io,
    path::Path,
    sync::{Arc, OnceLock},
};

use rayon::prelude::*;
use tokio::sync::Semaphore;

use super::{
    AudioKey, Cache, CalibrationError, CalibrationOptions, FileVersion, INTEGRATED, Tool,
    parse_integrated, run, tool_command,
};

const REEL_RATE: u32 = 24_000;
const ASSEMBLY_RATE: u32 = 48_000;
static DECODERS: Semaphore = Semaphore::const_new(2);
type PcmKey = (AudioKey, u32, u64);
// Keep at most 2 active decoded mono analysis files in RAM within the configured byte budget.
static PCM: Cache<PcmKey, Pcm> = Cache::with_budget(2, crate::pcm_cache_budget_bytes, Pcm::bytes);
// Keep decoded 48 kHz stereo assembly tracks (reference + donors) in RAM within budget.
static STEREO_PCM: Cache<PcmKey, StereoPcm> =
    Cache::with_budget(8, crate::pcm_cache_budget_bytes, StereoPcm::bytes);
static EBU: Cache<AudioKey, EbuTrack> =
    Cache::with_budget(8, crate::pcm_cache_budget_bytes, |track| {
        track.pcm.bytes() + track.metadata.capacity()
    });

/// Drops decoded PCM and R128 track buffers between batch episodes to keep RSS bounded.
pub fn clear_episode_caches() {
    clear_analysis_caches();
    STEREO_PCM.clear();
    crate::assembly::clear_leveled_caches();
}

/// Keep the bounded stereo render cache warm for desktop edits.
pub fn clear_analysis_caches() {
    PCM.clear();
    EBU.clear();
}

pub struct StereoPcm {
    origin_ms: f64,
    samples: Vec<f32>,
}

pub(crate) fn bytes_to_f32_sanitized(bytes: &[u8]) -> Vec<f32> {
    let mut samples: Vec<f32> = Vec::with_capacity(bytes.len() / 4);
    #[cfg(target_endian = "little")]
    {
        let usable = bytes.len() - (bytes.len() % 4);
        samples.resize(usable / 4, 0.0_f32);
        // SAFETY: `samples` is a freshly allocated Vec<f32> of `usable / 4` elements;
        // copying `usable` bytes into its byte view and sanitizing non-finite values is safe on little-endian targets.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), samples.as_mut_ptr() as *mut u8, usable);
        }
        for sample in &mut samples {
            if !sample.is_finite() {
                *sample = 0.0;
            }
        }
        return samples;
    }
    #[cfg(not(target_endian = "little"))]
    {
        for chunk in bytes.chunks_exact(4) {
            let sample = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            samples.push(if sample.is_finite() { sample } else { 0.0 });
        }
        samples
    }
}

impl StereoPcm {
    fn from_bytes(bytes: Vec<u8>, origin_ms: f64) -> Self {
        Self {
            origin_ms,
            samples: bytes_to_f32_sanitized(&bytes),
        }
    }

    pub fn origin_ms(&self) -> f64 {
        self.origin_ms
    }

    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    fn bytes(&self) -> usize {
        self.samples.capacity() * size_of::<f32>()
    }
}

pub struct Pcm {
    rate: u32,
    samples: Vec<f32>,
}

impl Pcm {
    fn from_bytes(bytes: Vec<u8>, rate: u32) -> Self {
        Self {
            rate,
            samples: bytes_to_f32_sanitized(&bytes),
        }
    }

    pub fn duration_ms(&self) -> u64 {
        self.samples.len() as u64 * 1000 / u64::from(self.rate)
    }

    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    pub fn sample_rate(&self) -> u32 {
        self.rate
    }

    /// Returns a window in logical track milliseconds, clipped at EOF.
    pub fn window_ms(&self, start: u64, end: u64) -> &[f32] {
        let index = |ms: u64| {
            (ms.saturating_mul(u64::from(self.rate)) / 1000).min(self.samples.len() as u64) as usize
        };
        &self.samples[index(start)..index(end.max(start))]
    }

    fn bytes(&self) -> usize {
        self.samples.capacity() * size_of::<f32>()
    }

    /// Compact prefix of per-millisecond energy from a millisecond-aligned sample rate.
    pub(crate) fn millisecond_power(&self) -> Vec<f64> {
        let per_ms = self.rate as usize / 1000;
        let powers: Vec<f64> = analysis_workers().install(|| {
            self.samples
                .par_chunks_exact(per_ms)
                .map(|slice| {
                    slice
                        .iter()
                        .map(|sample| f64::from(*sample).powi(2))
                        .sum::<f64>()
                        / per_ms as f64
                })
                .collect()
        });
        let mut prefix = Vec::with_capacity(powers.len() + 1);
        prefix.push(0.0);
        let mut total = 0.0;
        for power in powers {
            total += power;
            prefix.push(total);
        }
        prefix
    }
}

fn analysis_workers() -> &'static rayon::ThreadPool {
    static WORKERS: OnceLock<rayon::ThreadPool> = OnceLock::new();
    WORKERS.get_or_init(|| {
        let threads = std::thread::available_parallelism().map_or(1, |count| count.get().min(4));
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|index| format!("audio-analysis-{index}"))
            .build()
            .expect("could not start audio analysis workers")
    })
}

pub fn peak_buckets(samples: &[f32], samples_per_bucket: usize) -> Vec<f32> {
    analysis_workers().install(|| {
        samples
            .par_chunks(samples_per_bucket.max(1))
            .map(|bucket| {
                bucket
                    .iter()
                    .fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
                    .min(1.0)
            })
            .collect()
    })
}

/// Decode a mono track once and share immutable sample windows between consumers.
/// The origin is the container timestamp corresponding to logical time zero.
pub async fn decoded_pcm(
    path: &Path,
    stream: u32,
    rate: u32,
    origin_ms: f64,
    options: &CalibrationOptions,
) -> Result<Arc<Pcm>, CalibrationError> {
    if rate == 0 || !origin_ms.is_finite() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid PCM timing").into());
    }
    let key = (
        (FileVersion::read(path)?, Tool::new(&options.ffmpeg), stream),
        rate,
        origin_ms.to_bits(),
    );
    PCM.get(key.clone(), async {
        let _decoder = DECODERS
            .acquire()
            .await
            .expect("audio decoder semaphore is never closed");
        let (file, tool, stream) = &key.0;
        let mut command = tool_command(&tool.path);
        command
            .args([
                "-v",
                "error",
                "-nostdin",
                "-copyts",
                "-protocol_whitelist",
                "file",
                "-i",
            ])
            .arg(&file.path)
            .args([
                "-map",
                &format!("0:{stream}"),
                "-af",
                &format!(
                    "asetpts=PTS-({:.6})/TB,aresample={rate}:async=1:first_pts=0",
                    origin_ms / 1000.0
                ),
                "-ac",
                "1",
                "-c:a",
                "pcm_f32le",
                "-f",
                "f32le",
                "pipe:1",
            ]);
        let bytes = run(command, options).await?.stdout;
        convert(bytes, rate).await
    })
    .await
}

async fn convert(bytes: Vec<u8>, rate: u32) -> Result<Pcm, CalibrationError> {
    tokio::task::spawn_blocking(move || Pcm::from_bytes(bytes, rate))
        .await
        .map_err(|err| io::Error::other(err).into())
}

/// Decodes a stereo 48 kHz `f32` PCM track once per file/stream for fast in-memory assembly slicing.
pub async fn decoded_stereo_pcm(
    path: &Path,
    stream: u32,
    origin_ms: f64,
    options: &CalibrationOptions,
) -> Result<Arc<StereoPcm>, CalibrationError> {
    if !origin_ms.is_finite() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid PCM timing").into());
    }
    let key = (
        (FileVersion::read(path)?, Tool::new(&options.ffmpeg), stream),
        ASSEMBLY_RATE,
        origin_ms.to_bits(),
    );
    STEREO_PCM
        .get(key.clone(), async {
            let _decoder = DECODERS
                .acquire()
                .await
                .expect("audio decoder semaphore is never closed");
            let (file, tool, stream) = &key.0;
            let mut command = tool_command(&tool.path);
            command
                .args([
                    "-v",
                    "error",
                    "-nostdin",
                    "-copyts",
                    "-protocol_whitelist",
                    "file",
                    "-i",
                ])
                .arg(&file.path)
                .args([
                    "-map",
                    &format!("0:{stream}"),
                    "-af",
                    &format!(
                        "asetpts=PTS-({:.6})/TB,aresample={ASSEMBLY_RATE}:async=1:first_pts=0",
                        origin_ms / 1000.0
                    ),
                    "-ac",
                    "2",
                    "-c:a",
                    "pcm_f32le",
                    "-f",
                    "f32le",
                    "pipe:1",
                ]);
            let bytes = run(command, options).await?.stdout;
            tokio::task::spawn_blocking(move || StereoPcm::from_bytes(bytes, origin_ms))
                .await
                .map_err(|err| io::Error::other(err).into())
        })
        .await
}

pub struct EbuTrack {
    pub metadata: String,
    pub pcm: Arc<Pcm>,
}

/// A waveform can use a warm higher-resolution analysis without decoding again.
pub async fn waveform_pcm(
    path: &Path,
    stream: u32,
    rate: u32,
    origin_ms: f64,
    options: &CalibrationOptions,
) -> Result<Arc<Pcm>, CalibrationError> {
    let key = (FileVersion::read(path)?, Tool::new(&options.ffmpeg), stream);
    if let Some(track) = EBU.ready(&key) {
        return Ok(track.pcm.clone());
    }
    if let Some(pcm) = PCM.ready(&(key, crate::signal::SAMPLE_RATE as u32, origin_ms.to_bits())) {
        return Ok(pcm);
    }
    decoded_pcm(path, stream, rate, origin_ms, options).await
}

/// Run standards-based R128 and true-peak analysis before resampling the
/// same decoded track to mono PCM for audit excerpts.
pub async fn ebu_track(
    path: &Path,
    stream: u32,
    options: &CalibrationOptions,
) -> Result<Arc<EbuTrack>, CalibrationError> {
    let key = (FileVersion::read(path)?, Tool::new(&options.ffmpeg), stream);
    let track = EBU.get(key.clone(), async {
        let _decoder = DECODERS.acquire().await.expect("audio decoder semaphore is never closed");
        let temp = tempfile::NamedTempFile::new()?;
        let mut command = tool_command(&key.1.path);
        command.args(["-v", "error", "-nostdin", "-y", "-protocol_whitelist", "file", "-i"])
            .arg(&key.0.path)
            .args(["-map", &format!("0:{stream}"), "-af",
                "ebur128=metadata=1:peak=true,ametadata=print:file=-,aresample=24000:async=1:first_pts=0",
                "-ac", "1", "-c:a", "pcm_f32le", "-f", "f32le"])
            .arg(temp.path());
        let metadata = String::from_utf8_lossy(&run(command, options).await?.stdout).into_owned();
        let pcm = convert(tokio::fs::read(temp.path()).await?, REEL_RATE).await?;
        Ok::<_, CalibrationError>(EbuTrack { metadata, pcm: Arc::new(pcm) })
    }).await?;
    INTEGRATED
        .get(key, async {
            Ok::<_, CalibrationError>(parse_integrated(&track.metadata))
        })
        .await?;
    Ok(track)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn pcm_windows_reuse_unchanged_media_and_refresh_after_replacement() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("donor.wav");
        let write = |length| {
            let mut wav = hound::WavWriter::create(
                &path,
                hound::WavSpec {
                    channels: 1,
                    sample_rate: 2_000,
                    bits_per_sample: 16,
                    sample_format: hound::SampleFormat::Int,
                },
            )
            .unwrap();
            for _ in 0..length {
                wav.write_sample(8_192_i16).unwrap();
            }
            wav.finalize().unwrap();
        };
        write(2_000);
        let options = CalibrationOptions::default();
        let first = decoded_pcm(&path, 0, 2_000, 0.0, &options).await.unwrap();
        let second = decoded_pcm(&path, 0, 2_000, 0.0, &options).await.unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(first.duration_ms(), 1_000);
        assert_eq!(first.window_ms(250, 750), &[0.25; 1_000]);
        write(4_000);
        let replaced = decoded_pcm(&path, 0, 2_000, 0.0, &options).await.unwrap();
        assert!(!Arc::ptr_eq(&first, &replaced));
        assert_eq!(replaced.duration_ms(), 2_000);
    }
}
