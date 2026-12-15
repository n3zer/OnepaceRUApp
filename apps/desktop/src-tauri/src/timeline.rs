use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use anyhow::{Context, Result, bail, ensure};
use audio_engine::assembly::FINAL_MKV_FILE;
use core_types::{Edl, EdlSegment, EdlSegmentKind, Manifest};
use serde::{Deserialize, Serialize};
use tauri::Emitter;
use tokio::process::Command;

use crate::{Dashboard, EditableEdl, TimelineMarker, build_markers};

const CACHE_FILE: &str = "timeline_cache.json";
const TARGET_PEAK_BUCKETS: u64 = 1_500;
const PEAK_SAMPLE_RATE: u64 = 2_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SubtitleEvent {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct WaveformPeaks {
    pub bucket_ms: u64,
    pub jp: Vec<f32>,
    pub ru: Vec<f32>,
}

#[derive(Serialize)]
pub(crate) struct PlayerTimelineData {
    pub job_id: String,
    pub duration_ms: u64,
    pub segments: Vec<EdlSegment>,
    pub subtitles: Vec<SubtitleEvent>,
    pub markers: Vec<TimelineMarker>,
    pub waveform: WaveformPeaks,
}

#[derive(Serialize)]
pub(crate) struct PreviewSliceView {
    pub job_id: String,
    pub path: PathBuf,
    pub center_ms: u64,
    pub window_ms: u64,
}

#[derive(Serialize, Deserialize)]
struct TimelineCache {
    stamp: String,
    subtitles: Vec<SubtitleEvent>,
    waveform: WaveformPeaks,
}

#[derive(Deserialize)]
struct ProbeStreams {
    #[serde(default)]
    streams: Vec<ProbeStream>,
}

#[derive(Deserialize)]
struct ProbeStream {
    index: u32,
    codec_type: String,
    codec_name: Option<String>,
    #[serde(default)]
    disposition: ProbeDisposition,
    #[serde(default)]
    tags: BTreeMap<String, String>,
}

#[derive(Default, Deserialize)]
struct ProbeDisposition {
    #[serde(default)]
    default: u8,
}

pub(crate) async fn transcribe(
    app: &tauri::AppHandle,
    state: &Dashboard,
    job_id: &str,
    range: Option<(u64, u64)>,
) -> Result<()> {
    static WORKER: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    let _worker = WORKER
        .try_acquire()
        .context("Another transcription is already running")?;
    let check_job = |job: &crate::QueuedJob| {
        ensure!(
            matches!(
                job.event.queue_state,
                crate::QueueState::Finished | crate::QueueState::Paused
            ) && job.event.status != crate::JobStatus::Running,
            "Wait for the job to finish or pause before transcribing"
        );
        Ok(())
    };
    let (dir, path, original, edl) = {
        let _edit = state.qa_edit.lock().await;
        let job = crate::find_job(state, job_id.to_owned()).await?;
        check_job(&job)?;
        let dir = crate::job_dir(&job)?.canonicalize()?;
        let manifest: Option<Manifest> = crate::runner::read_json(&job.manifest_path)?;
        let path = crate::raw_edl_path(&dir, manifest.as_ref()).canonicalize()?;
        ensure!(path.starts_with(&dir), "Invalid editable EDL path");
        let original = fs::read(&path)?;
        let edl =
            crate::load_display_edl(&dir, manifest.as_ref())?.context("EDL is unavailable")?;
        crate::validate_edl(&edl)?;
        (dir, path, original, edl)
    };
    let duration = edl.segments.last().map_or(0, |segment| segment.dst_end_ms);
    let (start, end) = range.unwrap_or((0, duration));
    let end = end.min(duration);
    ensure!(start < end, "Transcription range is outside the timeline");

    #[derive(Clone, Serialize)]
    struct Progress<'a> {
        job_id: &'a str,
        percent: u8,
    }
    let progress = |percent| {
        let _ = app.emit(
            "timeline-transcription-progress",
            Progress { job_id, percent },
        );
    };
    let model_dir = crate::data_root(app)?.join("models");
    progress(0);
    let updated = audio_engine::transcription::transcribe_edl_range(
        &dir, &edl, start, end, &model_dir, progress,
    )
    .await?;
    if updated != edl {
        let _edit = state.qa_edit.lock().await;
        let job = crate::find_job(state, job_id.to_owned()).await?;
        check_job(&job)?;
        ensure!(
            fs::read(&path)? == original,
            "The EDL changed during transcription. Try again."
        );
        crate::validate_edl(&updated)?;
        let document = EditableEdl {
            fixed_cut_indices: (0..updated.segments.len().saturating_sub(1)).collect(),
            edl: updated,
            transcribed_phrases: true,
        };
        crate::write_json_atomic(&dir, &path, &document)?;
    }
    progress(100);
    Ok(())
}

pub(crate) async fn load_timeline_data(
    job_id: String,
    dir: &Path,
    manifest: Option<&Manifest>,
    edl: Option<&Edl>,
    duration_ms: u64,
    mut markers: Vec<TimelineMarker>,
) -> Result<PlayerTimelineData> {
    let segments = edl.map(|edl| edl.segments.clone()).unwrap_or_default();

    append_gap_markers(&segments, duration_ms, &mut markers);
    markers.sort_by_key(|marker| marker.timestamp_ms);

    let final_mkv = dir.join(FINAL_MKV_FILE);
    let one_pace = manifest
        .and_then(|item| item.source_paths.get("one_pace"))
        .filter(|path| path.is_file())
        .cloned();
    let donor = manifest
        .and_then(|item| item.source_paths.get("donor"))
        .filter(|path| path.is_file())
        .cloned();

    let (jp_source, jp_hint) = if final_mkv.is_file() {
        (Some(final_mkv.clone()), None)
    } else {
        (
            one_pace.clone(),
            metadata_stream(manifest, "reference_audio_stream"),
        )
    };
    let (ru_source, ru_hint) = if final_mkv.is_file() {
        (Some(final_mkv.clone()), None)
    } else {
        (donor.clone(), metadata_stream(manifest, "donor_ru_stream"))
    };
    let sub_source = if final_mkv.is_file() {
        Some(final_mkv.clone())
    } else {
        one_pace.clone()
    };

    let stamp = build_stamp(
        jp_source.as_deref(),
        ru_source.as_deref(),
        sub_source.as_deref(),
        duration_ms,
    );
    let cache_path = dir.join(CACHE_FILE);
    if let Some(cached) = crate::runner::read_json::<TimelineCache>(&cache_path)?
        && cached.stamp == stamp
    {
        return Ok(PlayerTimelineData {
            job_id,
            duration_ms,
            segments,
            subtitles: cached.subtitles,
            markers,
            waveform: cached.waveform,
        });
    }

    let bucket_ms = (duration_ms.max(1) / TARGET_PEAK_BUCKETS).max(50);
    let (subtitles, jp_peaks, ru_peaks) = tokio::try_join!(
        extract_subtitles(sub_source.as_deref()),
        extract_waveform(
            jp_source.as_deref(),
            &["jp", "jpn"],
            jp_hint,
            false,
            bucket_ms
        ),
        extract_waveform(
            ru_source.as_deref(),
            &["ru", "rus"],
            ru_hint,
            true,
            bucket_ms
        ),
    )?;

    let waveform = WaveformPeaks {
        bucket_ms,
        jp: jp_peaks,
        ru: ru_peaks,
    };
    let cache = TimelineCache {
        stamp,
        subtitles: subtitles.clone(),
        waveform: waveform.clone(),
    };
    let _ = crate::write_json_atomic(dir, &cache_path, &cache);

    Ok(PlayerTimelineData {
        job_id,
        duration_ms,
        segments,
        subtitles,
        markers,
        waveform,
    })
}

pub(crate) fn merge_markers(
    issues: &[crate::QaFinding],
    safe_cuts: Option<&audio_engine::safe_cut::SafeCutReport>,
    cuts: &[crate::CutBoundaryView],
) -> Vec<TimelineMarker> {
    build_markers(issues, safe_cuts, cuts)
}

fn append_gap_markers(
    segments: &[EdlSegment],
    duration_ms: u64,
    markers: &mut Vec<TimelineMarker>,
) {
    let mut cursor = 0_u64;
    let mut gap_index = 0_usize;
    let mut push_gap = |start: u64, end: u64| {
        if start >= end {
            return;
        }
        markers.push(TimelineMarker {
            id: format!("gap-{gap_index}-{start}"),
            stage: "match".into(),
            code: "Gap".into(),
            message: format!("Japanese fallback gap ({} ms)", end - start),
            timestamp_ms: start,
            cut_index: None,
            pre_rms_50ms: None,
            post_rms_50ms: None,
        });
        gap_index += 1;
    };

    for segment in segments {
        if cursor < segment.dst_start_ms {
            push_gap(cursor, segment.dst_start_ms);
        }
        if matches!(segment.kind, EdlSegmentKind::Gap) {
            push_gap(segment.dst_start_ms, segment.dst_end_ms);
        }
        cursor = segment.dst_end_ms;
    }
    if cursor < duration_ms {
        push_gap(cursor, duration_ms);
    }
}

fn metadata_stream(manifest: Option<&Manifest>, key: &str) -> Option<u32> {
    manifest?
        .metadata
        .get(key)?
        .as_u64()
        .and_then(|value| u32::try_from(value).ok())
}

fn build_stamp(
    jp: Option<&Path>,
    ru: Option<&Path>,
    sub: Option<&Path>,
    duration_ms: u64,
) -> String {
    let file_sig = |path: Option<&Path>| -> String {
        let Some(path) = path else {
            return "none".into();
        };
        match fs::metadata(path) {
            Ok(meta) => {
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|ts| ts.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_nanos());
                format!("{}:{}:{}", path.display(), meta.len(), mtime)
            }
            Err(_) => "missing".into(),
        }
    };
    format!(
        "{duration_ms}|{}|{}|{}",
        file_sig(jp),
        file_sig(ru),
        file_sig(sub)
    )
}

async fn probe_streams(path: &Path) -> Result<Vec<ProbeStream>> {
    let mut command = Command::new("ffprobe");
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    command
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-show_entries",
            "stream=index,codec_type,codec_name:stream_tags=language,title:stream_disposition=default",
            "-of",
            "json",
            "-i",
        ])
        .arg(path);
    let output = command
        .output()
        .await
        .with_context(|| format!("Failed to launch ffprobe for {}", path.display()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("ffprobe failed on {}: {}", path.display(), stderr.trim());
    }
    let parsed: ProbeStreams = serde_json::from_slice(&output.stdout)?;
    Ok(parsed.streams)
}

async fn extract_subtitles(source: Option<&Path>) -> Result<Vec<SubtitleEvent>> {
    let Some(path) = source else {
        return Ok(Vec::new());
    };
    let streams = probe_streams(path).await?;
    let sub_stream = streams
        .iter()
        .filter(|stream| {
            stream.codec_type == "subtitle"
                && !matches!(
                    stream.codec_name.as_deref(),
                    Some("hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle")
                )
        })
        .max_by_key(|stream| {
            let is_ass = matches!(stream.codec_name.as_deref(), Some("ass" | "ssa"));
            (stream.disposition.default, is_ass)
        });
    let Some(stream) = sub_stream else {
        return Ok(Vec::new());
    };

    let mut command = Command::new("ffmpeg");
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    command
        .args([
            "-v",
            "error",
            "-nostdin",
            "-y",
            "-protocol_whitelist",
            "file",
            "-i",
        ])
        .arg(path)
        .args(["-map", &format!("0:{}", stream.index), "-f", "ass", "-"]);
    let output = command.output().await.context("Failed to launch ffmpeg")?;
    if !output.status.success() {
        return Ok(Vec::new());
    }
    let ass = String::from_utf8_lossy(&output.stdout);
    Ok(parse_ass_dialogue(&ass))
}

async fn extract_waveform(
    source: Option<&Path>,
    lang_codes: &[&str],
    explicit_stream: Option<u32>,
    prefer_default: bool,
    bucket_ms: u64,
) -> Result<Vec<f32>> {
    let Some(path) = source else {
        return Ok(Vec::new());
    };
    let streams = probe_streams(path).await?;
    let audio_streams: Vec<&ProbeStream> = streams
        .iter()
        .filter(|stream| stream.codec_type == "audio")
        .collect();
    let chosen = explicit_stream
        .and_then(|id| audio_streams.iter().copied().find(|s| s.index == id))
        .or_else(|| {
            audio_streams
                .iter()
                .copied()
                .filter(|s| {
                    s.tags
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case("language"))
                        .is_some_and(|(_, lang)| {
                            let base = lang.split(['-', '_']).next().unwrap_or_default();
                            lang_codes
                                .iter()
                                .any(|code| base.eq_ignore_ascii_case(code))
                        })
                })
                .max_by_key(|s| s.disposition.default)
        })
        .or_else(|| {
            if prefer_default {
                audio_streams
                    .iter()
                    .copied()
                    .max_by_key(|s| s.disposition.default)
            } else {
                audio_streams.first().copied()
            }
        });
    let Some(stream) = chosen else {
        return Ok(Vec::new());
    };

    let mut command = Command::new("ffmpeg");
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    command
        .args([
            "-v",
            "error",
            "-nostdin",
            "-y",
            "-protocol_whitelist",
            "file",
            "-i",
        ])
        .arg(path)
        .args([
            "-map",
            &format!("0:{}", stream.index),
            "-ac",
            "1",
            "-ar",
            &PEAK_SAMPLE_RATE.to_string(),
            "-f",
            "f32le",
            "-",
        ]);
    let output = command.output().await.context("Failed to launch ffmpeg")?;
    if !output.status.success() {
        return Ok(Vec::new());
    }
    let samples_per_bucket = ((bucket_ms * PEAK_SAMPLE_RATE) / 1_000).max(1) as usize;
    Ok(downsample_f32le_peaks(&output.stdout, samples_per_bucket))
}

fn parse_ass_dialogue(ass: &str) -> Vec<SubtitleEvent> {
    let mut events = Vec::new();
    for line in ass.lines() {
        let Some(rest) = line.strip_prefix("Dialogue:") else {
            continue;
        };
        let parts: Vec<&str> = rest.splitn(10, ',').collect();
        if parts.len() < 10 {
            continue;
        }
        let Some(start_ms) = parse_ass_timestamp(parts[1].trim()) else {
            continue;
        };
        let Some(end_ms) = parse_ass_timestamp(parts[2].trim()) else {
            continue;
        };
        if end_ms <= start_ms {
            continue;
        }
        let raw_text = parts[9];
        if contains_ass_drawing(raw_text) {
            continue;
        }
        let cleaned = clean_ass_text(raw_text);
        if cleaned.is_empty() {
            continue;
        }
        events.push(SubtitleEvent {
            start_ms,
            end_ms,
            text: cleaned,
        });
    }
    events
}

fn contains_ass_drawing(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes
        .windows(3)
        .any(|w| w[0] == b'\\' && w[1] == b'p' && (b'1'..=b'9').contains(&w[2]))
}

fn parse_ass_timestamp(value: &str) -> Option<u64> {
    let mut parts = value.split(':');
    let hours: u64 = parts.next()?.trim().parse().ok()?;
    let minutes: u64 = parts.next()?.trim().parse().ok()?;
    let sec_part = parts.next()?.trim();
    let (secs_str, cs_str) = sec_part.split_once('.')?;
    let seconds: u64 = secs_str.parse().ok()?;
    let centis: u64 = cs_str.parse().ok()?;
    Some((hours * 3_600 + minutes * 60 + seconds) * 1_000 + centis * 10)
}

fn clean_ass_text(raw: &str) -> String {
    let mut stripped = String::with_capacity(raw.len());
    let mut in_brace = false;
    for ch in raw.chars() {
        match ch {
            '{' => in_brace = true,
            '}' => in_brace = false,
            _ if !in_brace => stripped.push(ch),
            _ => {}
        }
    }
    let normalized = stripped
        .replace(r"\N", " ")
        .replace(r"\n", " ")
        .replace(r"\h", " ");
    normalized.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn downsample_f32le_peaks(pcm_bytes: &[u8], samples_per_bucket: usize) -> Vec<f32> {
    let sample_step = samples_per_bucket.max(1);
    let byte_step = sample_step * 4;
    let mut peaks = Vec::with_capacity(pcm_bytes.len().div_ceil(byte_step));
    for chunk in pcm_bytes.chunks(byte_step) {
        let mut peak = 0.0_f32;
        for sample in chunk.chunks_exact(4) {
            let value = f32::from_le_bytes(sample.try_into().unwrap());
            if value.is_finite() {
                peak = peak.max(value.abs());
            }
        }
        peaks.push((peak.clamp(0.0, 1.0) * 1_000.0).round() / 1_000.0);
    }
    peaks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_cleans_ass_dialogue_events() {
        let ass = "\
[Script Info]
Title: Test
[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:01:02.35,0:01:05.80,Default,,0,0,0,,{\\i1}Captain\\N{\\r}Luffy!
Dialogue: 0,0:02:00.00,0:02:03.00,Signs,,0,0,0,,{\\p1}m 0 0 l 10 10{\\p0}
Dialogue: 0,0:03:00.00,0:03:02.50,Default,,0,0,0,,{\\pos(320,200)}Hello\\hworld
";
        let events = parse_ass_dialogue(ass);
        assert_eq!(
            events,
            vec![
                SubtitleEvent {
                    start_ms: 62_350,
                    end_ms: 65_800,
                    text: "Captain Luffy!".into(),
                },
                SubtitleEvent {
                    start_ms: 180_000,
                    end_ms: 182_500,
                    text: "Hello world".into(),
                },
            ]
        );
    }

    #[test]
    fn downsamples_f32le_samples_to_normalized_peaks() {
        let samples = [0.0_f32, -0.5, 0.25, 1.5, -0.2, 0.4];
        let bytes: Vec<u8> = samples.into_iter().flat_map(f32::to_le_bytes).collect();
        let peaks = downsample_f32le_peaks(&bytes, 2);
        assert_eq!(peaks, vec![0.5, 1.0, 0.4]);
    }
}
