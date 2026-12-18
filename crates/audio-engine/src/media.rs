pub mod cache;
mod pcm;

use std::{
    io::{self, Write},
    path::Path,
    process::{Output, Stdio},
    sync::Arc,
};

use serde::Deserialize;
use tokio::{process::Command, time};

use crate::{CalibrationError, CalibrationOptions, DonorStreams, signal::SAMPLE_RATE};
use cache::{Cache, FileVersion, Tool};

pub use cache::tool_path;
pub use pcm::{
    EbuTrack, Pcm, StereoPcm, clear_analysis_caches, clear_episode_caches, decoded_pcm, decoded_stereo_pcm, ebu_track,
    peak_buckets, waveform_pcm,
};
pub(crate) use pcm::bytes_to_f32_sanitized;

#[derive(Debug)]
pub(super) struct Attachment {
    pub filename: Option<String>,
    pub mimetype: Option<String>,
}

#[derive(Debug)]
pub(super) struct Media {
    pub origin_ms: f64,
    pub text_subtitles: Vec<u32>,
    pub attachments: Vec<Attachment>,
    pub duration_ms: Option<f64>,
    tracks: Vec<AudioTrack>,
}

#[derive(Debug)]
pub(super) struct AudioTrack {
    index: u32,
    language: Language,
    default: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Language {
    Japanese,
    Russian,
    Unknown,
    Other,
}

#[derive(Deserialize)]
pub struct StreamMetadata {
    pub streams: Vec<Stream>,
    pub format: Option<Format>,
}

#[derive(Deserialize)]
pub struct Format {
    pub duration: Option<String>,
    pub start_time: Option<String>,
}

#[derive(Deserialize)]
pub struct Stream {
    pub index: u32,
    pub codec_type: String,
    pub codec_name: Option<String>,
    duration: Option<String>,
    start_time: Option<String>,
    #[serde(default)]
    pub disposition: Disposition,
    #[serde(default)]
    pub tags: std::collections::BTreeMap<String, String>,
}

#[derive(Default, Deserialize)]
pub struct Disposition {
    #[serde(default)]
    pub default: u8,
    #[serde(default)]
    pub attached_pic: u8,
}

pub(super) async fn probe(
    path: &Path,
    options: &CalibrationOptions,
) -> Result<Media, CalibrationError> {
    let probe = stream_metadata(path, options).await?;
    let video = probe
        .streams
        .iter()
        .find(|stream| stream.codec_type == "video" && stream.disposition.attached_pic == 0);
    let video_start = video
        .and_then(|stream| seconds(stream.start_time.as_deref()))
        .unwrap_or(0.0);
    let origin_ms = video_start.min(0.0) * 1000.0;
    let duration_ms = video
        .and_then(|stream| {
            seconds(stream.duration.as_deref())
                .map(|duration| duration + video_start)
                .or_else(|| {
                    stream
                        .tags
                        .iter()
                        .find(|(key, _)| key.eq_ignore_ascii_case("duration"))
                        .and_then(|(_, value)| clock_seconds(value))
                })
        })
        .or_else(|| seconds(probe.format.as_ref()?.duration.as_deref()))
        .map(|end| end * 1000.0 - origin_ms)
        .filter(|end| *end > 0.0);
    let text_subtitles = probe
        .streams
        .iter()
        .filter(|stream| {
            stream.codec_type == "subtitle"
                && matches!(stream.codec_name.as_deref(), Some("ass" | "ssa" | "subrip"))
        })
        .map(|stream| stream.index)
        .collect();
    let attachments = probe
        .streams
        .iter()
        .filter(|stream| stream.codec_type == "attachment")
        .map(|stream| {
            let tag = |name: &str| {
                stream
                    .tags
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(name))
                    .map(|(_, value)| value.clone())
            };
            Attachment {
                filename: tag("filename"),
                mimetype: tag("mimetype"),
            }
        })
        .collect();
    let tracks = probe
        .streams
        .iter()
        .filter(|stream| stream.codec_type == "audio")
        .map(|stream| {
            let language = stream
                .tags
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case("language"))
                .map(|(_, value)| value.as_str())
                .unwrap_or_default();
            let language = language.trim().to_ascii_lowercase();
            let language = match language.split(['-', '_']).next().unwrap_or_default() {
                "jpn" | "ja" | "jp" | "jap" | "japanese" => Language::Japanese,
                "rus" | "ru" | "russian" => Language::Russian,
                "" | "und" | "unk" | "unknown" => Language::Unknown,
                _ => Language::Other,
            };
            AudioTrack {
                index: stream.index,
                language,
                default: stream.disposition.default != 0,
            }
        })
        .collect();
    Ok(Media {
        origin_ms,
        text_subtitles,
        attachments,
        duration_ms,
        tracks,
    })
}

/// Share one FFprobe result between assembly, analysis, and the editor.
pub async fn stream_metadata(
    path: &Path,
    options: &CalibrationOptions,
) -> Result<Arc<StreamMetadata>, CalibrationError> {
    static PROBES: Cache<(FileVersion, Tool), StreamMetadata> = Cache::new(128, usize::MAX, |_| 1);
    let key = (FileVersion::read(path)?, Tool::new(&options.ffprobe));
    PROBES.get(key.clone(), async {
        let mut command = tool_command(&key.1.path);
        command.args(["-v", "error", "-protocol_whitelist", "file", "-show_streams",
            "-show_entries", "stream=index,codec_type,codec_name,pix_fmt,start_time,duration:stream_tags=language,DURATION,filename,mimetype,title:stream_disposition=default,attached_pic:format=duration,start_time",
            "-of", "json", "-i"]).arg(&key.0.path);
        Ok(serde_json::from_slice(&run(command, options).await?.stdout)?)
    }).await
}

/// Undo the previous mux's timestamp shift before combining its video with
/// source audio. The first source audio track is stream-copied in both files.
pub(super) async fn copied_audio_shift_seconds(
    reference: &Path,
    existing_export: &Path,
    options: &CalibrationOptions,
) -> Result<f64, CalibrationError> {
    let (source, export) = tokio::try_join!(
        stream_metadata(reference, options),
        stream_metadata(existing_export, options),
    )?;
    let audio_start = |media: &StreamMetadata| {
        media.streams.iter()
            .find(|stream| stream.codec_type == "audio")
            .and_then(|stream| seconds(stream.start_time.as_deref()))
    };
    Ok(audio_start(&source).zip(audio_start(&export))
        .map_or(0.0, |(source, export)| source - export))
}

pub fn tool_command(program: &Path) -> Command {
    let mut command = Command::new(tool_path(program));
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    #[cfg(not(windows))]
    let _ = &mut command;
    command
}

pub(super) async fn supports_librubberband(ffmpeg: &Path) -> bool {
    static FILTERS: Cache<Tool, bool> = Cache::new(16, usize::MAX, |_| 1);
    let key = Tool::new(ffmpeg);
    FILTERS
        .get(key.clone(), async {
            let mut command = tool_command(&key.path);
            command.args(["-hide_banner", "-filters"]);
            let output = run(command, &CalibrationOptions::default()).await?;
            Ok::<_, CalibrationError>(
                String::from_utf8_lossy(&output.stdout)
                    .split_ascii_whitespace()
                    .any(|token| token == "rubberband"),
            )
        })
        .await
        .is_ok_and(|available| *available)
}

impl Media {
    pub fn audio_count(&self) -> usize {
        self.tracks.len()
    }

    pub fn reference(&self, path: &Path, explicit: Option<u32>) -> Result<u32, CalibrationError> {
        self.choose(path, explicit, Language::Japanese, "Japanese reference")?
            .or_else(|| self.single_untagged(None))
            .or_else(|| self.single_non_russian_reference())
            .ok_or_else(|| track_error(path, "Japanese reference"))
    }

    pub fn has_single_audio_track(&self) -> bool {
        self.tracks.len() == 1
    }

    pub fn donor(
        &self,
        path: &Path,
        explicit: DonorStreams,
    ) -> Result<(Option<u32>, u32), CalibrationError> {
        let jp = self.choose(
            path,
            explicit.japanese,
            Language::Japanese,
            "Japanese donor",
        )?;
        let ru = self
            .choose(path, explicit.russian, Language::Russian, "Russian donor")?
            .or_else(|| self.single_untagged(jp))
            .ok_or_else(|| track_error(path, "Russian donor"))?;
        if jp == Some(ru) {
            return Err(track_error(path, "distinct Japanese and Russian donor"));
        }
        Ok((jp, ru))
    }

    fn choose(
        &self,
        path: &Path,
        explicit: Option<u32>,
        language: Language,
        role: &'static str,
    ) -> Result<Option<u32>, CalibrationError> {
        if let Some(index) = explicit {
            return self
                .tracks
                .iter()
                .any(|track| track.index == index)
                .then_some(Some(index))
                .ok_or_else(|| track_error(path, role));
        }
        let tagged: Vec<_> = self
            .tracks
            .iter()
            .filter(|track| track.language == language)
            .collect();
        Ok(match tagged.as_slice() {
            [track] => Some(track.index),
            _ => {
                let mut defaults = tagged.iter().filter(|track| track.default);
                defaults
                    .next()
                    .filter(|_| defaults.next().is_none())
                    .map(|track| track.index)
            }
        })
    }

    fn single_non_russian_reference(&self) -> Option<u32> {
        // Fan muxes with a single audio track sometimes leave a default `"eng"` tag on Japanese audio.
        (self.tracks.len() == 1 && self.tracks[0].language != Language::Russian)
            .then_some(self.tracks[0].index)
    }

    fn single_untagged(&self, except: Option<u32>) -> Option<u32> {
        let mut candidates = self
            .tracks
            .iter()
            .filter(|track| Some(track.index) != except);
        let only = candidates.next()?;
        (candidates.next().is_none() && only.language == Language::Unknown).then_some(only.index)
    }
}

fn seconds(value: Option<&str>) -> Option<f64> {
    value?.parse::<f64>().ok().filter(|value| value.is_finite())
}

fn clock_seconds(value: &str) -> Option<f64> {
    let mut fields = value.split(':');
    let hours = seconds(fields.next())?;
    let minutes = seconds(fields.next())?;
    let seconds = seconds(fields.next())?;
    Some(hours * 3600.0 + minutes * 60.0 + seconds)
}

fn track_error(path: &Path, role: &'static str) -> CalibrationError {
    CalibrationError::Track {
        path: path.to_owned(),
        role,
    }
}

pub(super) async fn decode(
    path: &Path,
    origin_ms: f64,
    track: u32,
    start_ms: f64,
    duration_ms: f64,
    options: &CalibrationOptions,
) -> Result<Vec<i16>, CalibrationError> {
    decode_with_filter(path, origin_ms, track, start_ms, duration_ms, None, options).await
}

pub(super) async fn decode_speech_band(
    path: &Path,
    origin_ms: f64,
    track: u32,
    start_ms: f64,
    duration_ms: f64,
    options: &CalibrationOptions,
) -> Result<Vec<i16>, CalibrationError> {
    decode_with_filter(
        path,
        origin_ms,
        track,
        start_ms,
        duration_ms,
        Some("highpass=f=300,lowpass=f=3400"),
        options,
    )
    .await
}

async fn decode_with_filter(
    path: &Path,
    origin_ms: f64,
    track: u32,
    start_ms: f64,
    duration_ms: f64,
    extra_filter: Option<&str>,
    options: &CalibrationOptions,
) -> Result<Vec<i16>, CalibrationError> {
    let start = (origin_ms + start_ms) / 1000.0;
    let end = start + duration_ms / 1000.0;
    let mut command = tool_command(&options.ffmpeg);
    command.args([
        "-v",
        "error",
        "-nostdin",
        "-copyts",
        "-protocol_whitelist",
        "file",
    ]);
    if start > 1.0 {
        // Trim against absolute PTS after seeking to a preceding keyframe.
        command
            .args(["-noaccurate_seek", "-seek_timestamp", "1", "-ss"])
            .arg(format!("{:.6}", start - 1.0));
    }
    let filter_suffix = extra_filter
        .map(|filter| format!(",{filter}"))
        .unwrap_or_default();
    command.arg("-i").arg(path).arg("-map").arg(format!("0:{track}"))
        .arg("-af").arg(format!("atrim=start={start:.6}:end={end:.6},asetpts=PTS-({start:.6})/TB,aresample={SAMPLE_RATE}:async=1:first_pts=0{filter_suffix}"))
        .args(["-vn", "-sn", "-dn", "-ac", "1", "-c:a", "pcm_s16le", "-f", "s16le", "pipe:1"]);
    let output = run(command, options).await?;
    Ok(output
        .stdout
        .chunks_exact(2)
        .map(|bytes| i16::from_le_bytes([bytes[0], bytes[1]]))
        .collect())
}

pub(super) async fn speech_band_rms(
    path: &Path,
    origin_ms: f64,
    track: u32,
    start_ms: f64,
    duration_ms: f64,
    options: &CalibrationOptions,
) -> Result<Option<f64>, CalibrationError> {
    let pcm = decode_speech_band(path, origin_ms, track, start_ms, duration_ms, options).await?;
    if pcm.is_empty() {
        return Ok(None);
    }
    let mean_sq = pcm
        .iter()
        .map(|&sample| (f64::from(sample) / 32768.0).powi(2))
        .sum::<f64>()
        / pcm.len() as f64;
    Ok(Some(mean_sq.sqrt()))
}

pub(super) async fn encode_ab(
    raw: &[u8],
    dir: &Path,
    options: &CalibrationOptions,
) -> Result<Vec<u8>, CalibrationError> {
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(raw)?;
    temp.as_file().sync_all()?;
    let mut command = tool_command(&options.ffmpeg);
    command
        .args([
            "-v",
            "error",
            "-nostdin",
            "-protocol_whitelist",
            "file",
            "-f",
            "s16le",
            "-ar",
        ])
        .arg(SAMPLE_RATE.to_string())
        .args(["-ac", "2", "-i"])
        .arg(temp.path())
        .args(["-c:a", "libmp3lame", "-b:a", "112k", "-f", "mp3", "pipe:1"]);
    Ok(run(command, options).await?.stdout)
}

pub(super) async fn integrated_lufs(
    path: &Path,
    stream: u32,
    options: &CalibrationOptions,
) -> Result<Option<f64>, CalibrationError> {
    let key = (FileVersion::read(path)?, Tool::new(&options.ffmpeg), stream);
    let value = INTEGRATED
        .get(key.clone(), async {
            let mut command = tool_command(&key.1.path);
            command
                .args([
                    "-v",
                    "error",
                    "-nostdin",
                    "-protocol_whitelist",
                    "file",
                    "-i",
                ])
                .arg(&key.0.path)
                .arg("-map")
                .arg(format!("0:{stream}"))
                .args([
                    "-vn",
                    "-sn",
                    "-dn",
                    "-af",
                    "ebur128=metadata=1,ametadata=print:file=-",
                    "-f",
                    "null",
                    "-",
                ]);
            let output = run(command, options).await?;
            Ok::<_, CalibrationError>(parse_integrated(&String::from_utf8_lossy(&output.stdout)))
        })
        .await?;
    Ok(*value)
}

type AudioKey = (FileVersion, Tool, u32);
static INTEGRATED: Cache<AudioKey, Option<f64>> = Cache::new(192, usize::MAX, |_| 1);

fn parse_integrated(metadata: &str) -> Option<f64> {
    metadata.lines().rev().find_map(|line| {
        let value = line.trim().strip_prefix("lavfi.r128.I=")?;
        value
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v > -60.0)
    })
}

pub(super) async fn run(
    mut command: Command,
    options: &CalibrationOptions,
) -> Result<Output, CalibrationError> {
    let program = command
        .as_std()
        .get_program()
        .to_string_lossy()
        .into_owned();
    command.stdin(Stdio::null()).kill_on_drop(true);
    let output = time::timeout(options.watchdog, command.output())
        .await
        .map_err(|_| CalibrationError::Tool {
            program: program.clone(),
            details: format!("timed out after {:?}", options.watchdog),
        })?
        .map_err(|error| CalibrationError::Tool {
            program: program.clone(),
            details: error.to_string(),
        })?;
    let errors = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() || !errors.trim().is_empty() {
        return Err(CalibrationError::Tool {
            program,
            details: format!(
                "{} {}",
                output.status,
                errors.trim().chars().take(1000).collect::<String>()
            ),
        });
    }
    Ok(output)
}

pub(super) fn publish(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().unwrap_or_else(|| Path::new(".")))?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    let temp_path = file.into_temp_path();
    temp_path.persist(path).map_err(|error| error.error)?;
    Ok(())
}
