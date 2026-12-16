use std::{
    collections::VecDeque,
    io,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use thiserror::Error;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader},
    process::Command,
    time,
};

mod cache;

pub use cache::{load_fingerprints, save_fingerprints};

pub const FRAME_WIDTH: usize = 33;
pub const FRAME_HEIGHT: usize = 32;
pub const FRAME_BYTES: usize = FRAME_WIDTH * FRAME_HEIGHT;
pub const MIN_ENTROPY: f32 = 16.0;

// Crop 8% from each edge, rounded inward to a whole pixel. Convert to gray first
// so chroma subsampling doesn't round the crop dimensions.
const FILTER: &str = "format=gray,crop=iw-2*floor(iw*0.08):ih-2*floor(ih*0.08),scale=33:32:flags=fast_bilinear,showinfo@fingerprint=checksum=0";
const SHOWINFO: &str = "[showinfo@fingerprint @ ";

/// The exact FFmpeg presentation timestamp expressed as `ticks * num / den` seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PresentationTimestamp {
    pub ticks: i64,
    pub time_base_num: u32,
    pub time_base_den: u32,
}

impl PresentationTimestamp {
    /// Floating-point conversion for display and approximate calculations.
    pub fn as_seconds(self) -> f64 {
        self.ticks as f64 * f64::from(self.time_base_num) / f64::from(self.time_base_den)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FrameFingerprint {
    pub pkt_pts_time: PresentationTimestamp,
    pub dhash: u64,
    /// Population variance of the original thumbnail luminance, in 8-bit luma units squared.
    pub entropy: f32,
    pub is_masked: bool,
}

#[derive(Debug, Error)]
pub enum FingerprintError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("FFmpeg stopped producing {channel} for {timeout:?}")]
    Timeout {
        channel: &'static str,
        timeout: Duration,
    },
    #[error("FFmpeg failed ({status}): {diagnostics}")]
    Ffmpeg {
        status: std::process::ExitStatus,
        diagnostics: String,
    },
    #[error("FFmpeg returned an incomplete grayscale frame")]
    TruncatedFrame,
    #[error("FFmpeg returned an invalid time base or a missing frame PTS: {0}")]
    InvalidTimestamp(String),
    #[error("FFmpeg returned {frames} frames and {timestamps} timestamps")]
    FrameCount { frames: usize, timestamps: usize },
    #[error("FFmpeg returned no video frames")]
    NoFrames,
    #[error("invalid .fphash cache: {0}")]
    InvalidCache(&'static str),
    #[error("fingerprint source changed during extraction")]
    SourceChanged,
    #[error("fingerprint cache path resolves to the source media")]
    CacheOverlapsSource,
}

#[derive(Debug, Clone)]
pub struct FingerprintExtractor {
    pub ffmpeg: PathBuf,
    pub watchdog: Duration,
}

impl Default for FingerprintExtractor {
    fn default() -> Self {
        Self {
            ffmpeg: "ffmpeg".into(),
            watchdog: Duration::from_secs(60),
        }
    }
}

impl FingerprintExtractor {
    /// Streams the first non-attachment video track in presentation order.
    pub async fn extract(
        &self,
        source: impl AsRef<Path>,
    ) -> Result<Vec<FrameFingerprint>, FingerprintError> {
        Ok(self
            .extract_features(source.as_ref(), |_, frame| {
                (dhash(frame), luminance_variance(frame))
            })
            .await?
            .into_iter()
            .map(|(pkt_pts_time, (dhash, entropy))| FrameFingerprint {
                pkt_pts_time,
                dhash,
                entropy,
                is_masked: entropy < MIN_ENTROPY,
            })
            .collect())
    }

    pub(crate) async fn extract_features<T>(
        &self,
        source: &Path,
        mut measure: impl FnMut(usize, &[u8; FRAME_BYTES]) -> T,
    ) -> Result<Vec<(PresentationTimestamp, T)>, FingerprintError> {
        let source = std::path::absolute(source)?;
        if cfg!(windows) {
            match self.run_extract(&source, true, &mut measure).await {
                Ok(frames) => return Ok(frames),
                Err(_) => {
                    // Fallback transparently to multi-threaded CPU decode if D3D11VA declines the codec.
                }
            }
        }
        self.run_extract(&source, false, &mut measure).await
    }

    async fn run_extract<T>(
        &self,
        source: &Path,
        hwaccel_d3d11va: bool,
        measure: &mut impl FnMut(usize, &[u8; FRAME_BYTES]) -> T,
    ) -> Result<Vec<(PresentationTimestamp, T)>, FingerprintError> {
        let mut command = Command::new(&self.ffmpeg);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000);
        command.args([
            "-hide_banner",
            "-nostats",
            "-loglevel",
            "info",
            "-nostdin",
            "-xerror",
            "-copyts",
            "-protocol_whitelist",
            "file",
        ]);
        if hwaccel_d3d11va {
            command.args(["-hwaccel", "d3d11va"]);
        }
        let mut child = command
            .arg("-i")
            .arg(source)
            .args([
                "-map",
                "0:V:0",
                "-vf",
                FILTER,
                "-fps_mode",
                "passthrough",
                "-enc_time_base",
                "filter",
                "-c:v",
                "rawvideo",
                "-pix_fmt",
                "gray",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("missing FFmpeg frame pipe"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| io::Error::other("missing FFmpeg timestamp pipe"))?;
        let (hashes, (timestamps, diagnostics)) = match tokio::try_join!(
            read_features(BufReader::new(stdout), self.watchdog, measure),
            read_timestamps(stderr, self.watchdog),
        ) {
            Ok(result) => result,
            Err(error) => {
                let _ = child.kill().await;
                return Err(error);
            }
        };
        let status = match time::timeout(self.watchdog, child.wait()).await {
            Ok(status) => status?,
            Err(_) => {
                let _ = child.kill().await;
                return Err(FingerprintError::Timeout {
                    channel: "process exit",
                    timeout: self.watchdog,
                });
            }
        };
        if !status.success() {
            return Err(FingerprintError::Ffmpeg {
                status,
                diagnostics,
            });
        }
        if hashes.len() != timestamps.len() {
            return Err(FingerprintError::FrameCount {
                frames: hashes.len(),
                timestamps: timestamps.len(),
            });
        }
        if hashes.is_empty() {
            return Err(FingerprintError::NoFrames);
        }
        Ok(timestamps.into_iter().zip(hashes).collect())
    }

    /// Reuses a matching cache and atomically replaces it when the input or cache version changes.
    pub async fn extract_cached(
        &self,
        source: impl AsRef<Path>,
        cache_path: impl AsRef<Path>,
    ) -> Result<Vec<FrameFingerprint>, FingerprintError> {
        cache::extract_cached(self, source.as_ref(), cache_path.as_ref()).await
    }
}

/// A 64-bit horizontal dHash. The first comparison is the high bit and a bit
/// is set when the left cell is brighter than the right cell.
pub fn dhash(frame: &[u8; FRAME_BYTES]) -> u64 {
    let mut min = u8::MAX;
    let mut max = u8::MIN;
    for &value in frame {
        min = min.min(value);
        max = max.max(value);
    }
    if min == max {
        return 0;
    }
    let span = u32::from(max - min);
    let mut cells = [[0u32; 9]; 8];
    for (y, row) in frame.chunks_exact(FRAME_WIDTH).enumerate() {
        for (x, &pixel) in row.iter().enumerate() {
            // Normalize contrast at 16-bit precision, then area-average to 9x8.
            // Each source column spans 9 units and each destination column 33 units.
            let value = u32::from(pixel - min) * u32::from(u16::MAX) / span;
            let start = x * 9;
            let cell = start / FRAME_WIDTH;
            let left_weight = 9.min(FRAME_WIDTH - start % FRAME_WIDTH);
            cells[y / 4][cell] += value * left_weight as u32;
            if left_weight < 9 {
                cells[y / 4][cell + 1] += value * (9 - left_weight) as u32;
            }
        }
    }
    cells
        .iter()
        .flat_map(|row| row.windows(2))
        .fold(0, |hash, pair| (hash << 1) | u64::from(pair[0] > pair[1]))
}

/// Luminance variance before contrast normalization, so flat scenes stay masked.
pub fn luminance_variance(frame: &[u8; FRAME_BYTES]) -> f32 {
    let (sum, squares) = frame.iter().fold((0u64, 0u64), |(sum, squares), &pixel| {
        let pixel = u64::from(pixel);
        (sum + pixel, squares + pixel * pixel)
    });
    let count = FRAME_BYTES as u64;
    ((count * squares - sum * sum) as f64 / (count * count) as f64) as f32
}

async fn read_features<T>(
    mut input: impl AsyncRead + Unpin,
    watchdog: Duration,
    mut measure: impl FnMut(usize, &[u8; FRAME_BYTES]) -> T,
) -> Result<Vec<T>, FingerprintError> {
    let mut frame = [0; FRAME_BYTES];
    let mut hashes = Vec::new();
    loop {
        let read = time::timeout(watchdog, async {
            let first = input.read(&mut frame).await?;
            if first == 0 {
                return Ok::<_, io::Error>(false);
            }
            input.read_exact(&mut frame[first..]).await?;
            Ok(true)
        })
        .await
        .map_err(|_| FingerprintError::Timeout {
            channel: "frames",
            timeout: watchdog,
        })?;
        match read {
            Ok(true) => hashes.push(measure(hashes.len(), &frame)),
            Ok(false) => return Ok(hashes),
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
                return Err(FingerprintError::TruncatedFrame);
            }
            Err(error) => return Err(error.into()),
        }
    }
}

async fn read_timestamps(
    input: impl AsyncRead + Unpin,
    watchdog: Duration,
) -> Result<(Vec<PresentationTimestamp>, String), FingerprintError> {
    let mut lines = BufReader::new(input).lines();
    let mut diagnostics = VecDeque::with_capacity(12);
    let mut time_base = None;
    let mut timestamps = Vec::new();
    while let Some(line) = time::timeout(watchdog, lines.next_line())
        .await
        .map_err(|_| FingerprintError::Timeout {
            channel: "timestamps",
            timeout: watchdog,
        })??
    {
        let info = line
            .strip_prefix(SHOWINFO)
            .and_then(|line| line.split_once("] "))
            .map(|(_, info)| info);
        let Some(info) = info else {
            if diagnostics.len() == 12 {
                diagnostics.pop_front();
            }
            diagnostics.push_back(line.chars().take(240).collect::<String>());
            continue;
        };
        if let Some(config) = info.strip_prefix("config in time_base: ") {
            time_base = config.split(',').next().and_then(|ratio| {
                let (num, den) = ratio.trim().split_once('/')?;
                let num: u32 = num.parse().ok()?;
                let den: u32 = den.parse().ok()?;
                (num > 0 && den > 0).then_some((num, den))
            });
            if time_base.is_none() {
                return Err(FingerprintError::InvalidTimestamp(info.to_owned()));
            }
        } else if info.starts_with("n:") {
            // The printed pts_time can be rounded. Store integer PTS with its exact time base.
            let ticks = info
                .split_once("pts:")
                .and_then(|(_, pts)| pts.split_whitespace().next())
                .and_then(|pts| pts.parse::<i64>().ok())
                .filter(|&pts| pts != i64::MIN);
            let (Some(ticks), Some((time_base_num, time_base_den))) = (ticks, time_base) else {
                return Err(FingerprintError::InvalidTimestamp(info.to_owned()));
            };
            timestamps.push(PresentationTimestamp {
                ticks,
                time_base_num,
                time_base_den,
            });
        }
    }
    Ok((
        timestamps,
        diagnostics.into_iter().collect::<Vec<_>>().join("\n"),
    ))
}

#[cfg(test)]
mod tests;
