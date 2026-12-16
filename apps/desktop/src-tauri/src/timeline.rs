use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use anyhow::{Context, Result, ensure};
use audio_engine::{CalibrationOptions, assembly::FINAL_MKV_FILE, media};
use core_types::{Edl, EdlSegment, EdlSegmentKind, Manifest};
use serde::{Deserialize, Serialize};
use tauri::Emitter;

use crate::{Dashboard, EditableEdl, TimelineMarker, build_markers};

const CACHE_FILE: &str = "waveform_peaks.json";
const TARGET_PEAK_BUCKETS: u64 = 1_500;
const PEAK_SAMPLE_RATE: u32 = 2_000;
const DONOR_BUCKET_MS: u64 = 25;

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
    pub donor_audio: BTreeMap<PathBuf, DonorAudio>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct DonorAudio {
    pub duration_ms: u64,
    pub bucket_ms: u64,
    pub peaks: Vec<f32>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct PreviewSliceView {
    pub job_id: String,
    pub path: PathBuf,
    pub center_ms: u64,
    pub window_ms: u64,
    pub preview_offset_ms: u64,
    pub total_duration_ms: u64,
}

#[derive(Serialize, Deserialize)]
struct TimelineCache {
    stamp: String,
    duration_ms: u64,
    subtitles: Vec<SubtitleEvent>,
    waveform: WaveformPeaks,
    #[serde(default)]
    donor_audio: BTreeMap<PathBuf, DonorAudio>,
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
    let duration = edl.duration_ms();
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
    let model_dir = state.settings.models_dir();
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

    let final_mkv = dir.join(FINAL_MKV_FILE);
    let one_pace = manifest
        .and_then(|item| item.source_paths.get("one_pace"))
        .map(|path| core_types::resolve_job_file(dir, path))
        .filter(|path| path.is_file());
    let donor = manifest
        .and_then(|item| item.source_paths.get("donor"))
        .map(|path| core_types::resolve_job_file(dir, path))
        .filter(|path| path.is_file());
    let mut donor_files: BTreeSet<_> = segments
        .iter()
        .filter_map(|segment| match &segment.kind {
            EdlSegmentKind::Match { donor_file, .. } => Some(donor_file.as_path()),
            _ => None,
        })
        .collect();
    donor_files.retain(|path| path.is_file());
    let donor_hint = metadata_stream(manifest, "donor_ru_stream");

    let jp_hint = one_pace
        .as_ref()
        .and_then(|_| metadata_stream(manifest, "reference_audio_stream"));
    let jp_source = one_pace
        .clone()
        .or_else(|| final_mkv.is_file().then(|| final_mkv.clone()));
    let (ru_source, ru_hint) = if final_mkv.is_file() {
        (Some(final_mkv.clone()), None)
    } else {
        (donor.clone(), donor_hint)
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
        &donor_files,
        (jp_hint, ru_hint, donor_hint),
    );
    let cache_path = dir.join(CACHE_FILE);
    let read_path = cache_path.clone();
    let cached = tokio::task::spawn_blocking(move || {
        crate::runner::read_json::<TimelineCache>(&read_path)
            .ok()
            .flatten()
    })
    .await?;
    if let Some(cached) = cached
        && cached.stamp == stamp
    {
        append_gap_markers(&segments, cached.duration_ms, &mut markers);
        markers.sort_by_key(|marker| marker.timestamp_ms);
        return Ok(PlayerTimelineData {
            job_id,
            duration_ms: cached.duration_ms,
            segments,
            subtitles: cached.subtitles,
            markers,
            waveform: cached.waveform,
            donor_audio: cached.donor_audio,
        });
    }

    let reference_duration = match jp_source.as_deref() {
        Some(path) => media::stream_metadata(path, &CalibrationOptions::default())
            .await
            .ok()
            .and_then(|probe| {
                probe
                    .format
                    .as_ref()?
                    .duration
                    .as_deref()?
                    .parse::<f64>()
                    .ok()
            })
            .filter(|value| value.is_finite() && *value > 0.0)
            .map_or(0, |value| (value * 1000.0).ceil() as u64),
        None => 0,
    };
    let duration_ms = duration_ms.max(reference_duration);
    append_gap_markers(&segments, duration_ms, &mut markers);
    markers.sort_by_key(|marker| marker.timestamp_ms);
    let bucket_ms = (duration_ms.max(1) / TARGET_PEAK_BUCKETS).max(50);
    let (subtitles, jp_audio, ru_audio, donor_audio) = tokio::try_join!(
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
        extract_donor_audio(&donor_files, donor_hint),
    )?;

    let mut jp = jp_audio.peaks;
    jp.resize(duration_ms.div_ceil(bucket_ms) as usize, 0.0);
    let waveform = WaveformPeaks {
        bucket_ms,
        jp,
        ru: ru_audio.peaks,
    };
    if donor_audio.len() == donor_files.len() {
        let cache = TimelineCache {
            stamp,
            duration_ms,
            subtitles: subtitles.clone(),
            waveform: waveform.clone(),
            donor_audio: donor_audio.clone(),
        };
        let dir = dir.to_owned();
        tokio::task::spawn_blocking(move || {
            if let Err(error) = crate::write_json_atomic(&dir, &cache_path, &cache) {
                tracing::debug!(%error, "Could not persist timeline waveform peaks");
            }
        })
        .await?;
    }

    Ok(PlayerTimelineData {
        job_id,
        duration_ms,
        segments,
        subtitles,
        markers,
        waveform,
        donor_audio,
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

    let mut covered: Vec<(u64, u64)> = segments
        .iter()
        .filter(|segment| matches!(segment.kind, EdlSegmentKind::Match { .. }))
        .map(|segment| (segment.dst_start_ms, segment.dst_end_ms))
        .collect();
    covered.sort_unstable();
    for (start, end) in covered {
        if cursor < start {
            push_gap(cursor, start);
        }
        cursor = cursor.max(end);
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
    donors: &BTreeSet<&Path>,
    hints: (Option<u32>, Option<u32>, Option<u32>),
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
    let donor_signatures: Vec<_> = donors.iter().map(|path| file_sig(Some(path))).collect();
    format!(
        "4|{duration_ms}|{}|{}|{}|{hints:?}|{donor_signatures:?}",
        file_sig(jp),
        file_sig(ru),
        file_sig(sub)
    )
}

async fn extract_subtitles(source: Option<&Path>) -> Result<Vec<SubtitleEvent>> {
    let Some(path) = source else {
        return Ok(Vec::new());
    };
    let options = CalibrationOptions {
        ffmpeg: crate::settings::resolve_tool_executable("ffmpeg"),
        ffprobe: crate::settings::resolve_tool_executable("ffprobe"),
        ..Default::default()
    };
    let probe = media::stream_metadata(path, &options).await?;
    let streams = &probe.streams;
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

    let mut command = media::tool_command(&options.ffmpeg);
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
) -> Result<DonorAudio> {
    let Some(path) = source else {
        return Ok(DonorAudio::default());
    };
    let options = CalibrationOptions {
        ffmpeg: crate::settings::resolve_tool_executable("ffmpeg"),
        ffprobe: crate::settings::resolve_tool_executable("ffprobe"),
        ..Default::default()
    };
    let probe = media::stream_metadata(path, &options).await?;
    let streams = &probe.streams;
    let audio_streams: Vec<_> = streams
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
        return Ok(DonorAudio::default());
    };

    let pcm = media::waveform_pcm(path, stream.index, PEAK_SAMPLE_RATE, 0.0, &options).await?;
    let samples_per_bucket = (bucket_ms * u64::from(pcm.sample_rate()) / 1000).max(1) as usize;
    let duration_ms = pcm.duration_ms();
    let peaks =
        tokio::task::spawn_blocking(move || media::peak_buckets(pcm.samples(), samples_per_bucket))
            .await?;
    Ok(DonorAudio {
        duration_ms,
        bucket_ms,
        peaks,
    })
}

async fn extract_donor_audio(
    paths: &BTreeSet<&Path>,
    hint: Option<u32>,
) -> Result<BTreeMap<PathBuf, DonorAudio>> {
    let mut donors = BTreeMap::new();
    for &path in paths {
        match extract_waveform(Some(path), &["ru", "rus"], hint, true, DONOR_BUCKET_MS).await {
            Ok(audio) if audio.duration_ms > 0 => {
                donors.insert(path.to_owned(), audio);
            }
            Ok(_) => {
                tracing::warn!(donor = %path.display(), "Donor audio contains no waveform samples")
            }
            Err(error) => {
                tracing::warn!(donor = %path.display(), %error, "Could not load donor audio")
            }
        }
    }
    Ok(donors)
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
        let peaks = media::peak_buckets(&samples, 2);
        assert_eq!(peaks, vec![0.5, 1.0, 0.4]);
    }

    #[tokio::test]
    async fn japanese_waveform_covers_reference_past_the_edl_duration() {
        let dir = tempfile::tempdir().unwrap();
        let generated = media::tool_command(Path::new("ffmpeg"))
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=4",
                "-c:a",
                "pcm_s16le",
                "-metadata:s:a:0",
                "language=jpn",
            ])
            .arg(dir.path().join(FINAL_MKV_FILE))
            .output()
            .await
            .unwrap();
        assert!(generated.status.success());
        let timeline =
            load_timeline_data("wave-test".into(), dir.path(), None, None, 2_000, vec![])
                .await
                .unwrap();
        assert_eq!(timeline.duration_ms, 4_000);
        assert_eq!(
            timeline.waveform.jp.len() as u64 * timeline.waveform.bucket_ms,
            4_000
        );
        assert!(timeline.waveform.jp.last().copied().unwrap_or_default() > 0.01);
        let cache_path = dir.path().join(CACHE_FILE);
        let mut saved: TimelineCache = crate::runner::read_json(&cache_path).unwrap().unwrap();
        saved.waveform.jp[0] = 0.9;
        crate::write_json_atomic(dir.path(), &cache_path, &saved).unwrap();
        let reopened =
            load_timeline_data("wave-test".into(), dir.path(), None, None, 2_000, vec![])
                .await
                .unwrap();
        assert_eq!(reopened.waveform.jp[0], 0.9);

        let reference = fs::OpenOptions::new()
            .write(true)
            .open(dir.path().join(FINAL_MKV_FILE))
            .unwrap();
        reference
            .set_times(
                fs::FileTimes::new().set_modified(
                    std::time::SystemTime::now() + std::time::Duration::from_secs(60),
                ),
            )
            .unwrap();
        drop(reference);
        let refreshed =
            load_timeline_data("wave-test".into(), dir.path(), None, None, 2_000, vec![])
                .await
                .unwrap();
        assert_eq!(refreshed.waveform.jp[0], timeline.waveform.jp[0]);
    }
}
