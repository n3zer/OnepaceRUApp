use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use core_types::{AudioOffsetReport, Edl, EdlSegment, EdlSegmentKind, Manifest};
use serde::Serialize;
use tokio::io::AsyncWriteExt;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use crate::{
    CalibrationOptions, DonorStreams, OFFSET_QA_FILE,
    assembly::{IngestHints, parse_calibration, read_optional_json},
    media,
    signal::SAMPLE_RATE,
};

pub const BASE_MODEL: &str = "ggml-base-q5_1.bin";
pub const SMALL_MODEL: &str = "ggml-small-q5_1.bin";
pub const BASE_MODEL_BYTES: u64 = 59_707_625;
pub const SMALL_MODEL_BYTES: u64 = 190_085_487;
const CHUNK_MS: u64 = 24_000;
const SAMPLES_PER_MS: usize = SAMPLE_RATE / 1000;

#[derive(Debug, Serialize)]
pub struct TimedText {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Debug, Serialize)]
pub struct Phrase {
    #[serde(flatten)]
    pub timing: TimedText,
    pub words: Vec<TimedText>,
}

/// Transcribes a destination-time window using the job's editable EDL and Russian donor tracks.
pub async fn transcribe_ru_window(
    job_dir: &Path,
    start_ms: u64,
    end_ms: u64,
    model_dir: &Path,
) -> Result<Vec<Phrase>> {
    let manifest = read_optional_json::<Manifest>(&job_dir.join("manifest.json")).await?;
    let edl_path = manifest
        .as_ref()
        .and_then(|item| item.artifacts.get("edl"))
        .map(|path| core_types::resolve_job_file(job_dir, path))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| job_dir.join("edl.json"));
    let mut edl: Edl = read_optional_json(&edl_path)
        .await?
        .context("EDL is unavailable")?;
    edl.resolve_donors(job_dir);
    let phrases = run(job_dir, &edl, start_ms, end_ms, model_dir, |_| {}).await?;
    Ok(phrases.into_iter().flatten().collect())
}

/// Extracts destination-time phrases overlapping `[start_ms, end_ms]` for a supplied EDL.
pub(crate) async fn transcribe_edl_phrases(
    job_dir: &Path,
    edl: &Edl,
    start_ms: u64,
    end_ms: u64,
    model_dir: &Path,
) -> Result<Vec<Phrase>> {
    let phrases = run(job_dir, edl, start_ms, end_ms, model_dir, |_| {}).await?;
    Ok(phrases.into_iter().flatten().collect())
}

/// Adds captions and phrase boundaries to the supplied EDL, keeping its full source coverage.
pub async fn transcribe_edl_range(
    job_dir: &Path,
    edl: &Edl,
    start_ms: u64,
    end_ms: u64,
    model_dir: &Path,
    progress: impl Fn(u8) + Send,
) -> Result<Edl> {
    let phrases = run(job_dir, edl, start_ms, end_ms, model_dir, progress).await?;
    let mut segments = Vec::new();
    for (segment, phrases) in edl.segments.iter().zip(phrases) {
        split_match(segment, phrases, start_ms, end_ms, &mut segments);
    }
    Ok(Edl {
        segments,
        jp_volume_envelope: edl.jp_volume_envelope.clone(),
    })
}

async fn run(
    job_dir: &Path,
    edl: &Edl,
    start_ms: u64,
    end_ms: u64,
    model_dir: &Path,
    progress: impl Fn(u8) + Send,
) -> Result<Vec<Vec<Phrase>>> {
    ensure!(
        start_ms < end_ms,
        "Transcription range must have a positive duration"
    );
    let manifest = read_optional_json::<Manifest>(&job_dir.join("manifest.json")).await?;
    let ingest = read_optional_json::<IngestHints>(&job_dir.join("ingest_qa.json")).await?;
    let calibration =
        read_optional_json::<AudioOffsetReport>(&job_dir.join(OFFSET_QA_FILE)).await?;
    let (offset, slope) = parse_calibration(calibration.as_ref())?;
    let russian = manifest
        .as_ref()
        .and_then(|item| item.metadata.get("donor_ru_stream")?.as_u64())
        .and_then(|value| u32::try_from(value).ok())
        .or_else(|| ingest.as_ref()?.audio.as_ref()?.donor_russian_stream);
    let options = CalibrationOptions::default();
    let mut donors = HashMap::new();
    let mut model = None;
    let mut result = Vec::with_capacity(edl.segments.len());
    for segment in &edl.segments {
        let mut phrases = Vec::new();
        let mut start = start_ms.max(segment.dst_start_ms);
        let end = end_ms.min(segment.dst_end_ms);
        if start < end
            && let EdlSegmentKind::Match {
                donor_file,
                src_start_ms,
                manual_offset_ms,
                ..
            } = &segment.kind
        {
            let (origin, stream) = match donors.get(donor_file) {
                Some(&track) => track,
                None => {
                    let info = media::probe(donor_file, &options).await?;
                    let (_, stream) = info.donor(
                        donor_file,
                        DonorStreams {
                            russian,
                            japanese: None,
                        },
                    )?;
                    let track = (info.origin_ms, stream);
                    donors.insert(donor_file.clone(), track);
                    track
                }
            };
            let pace = base_pace(segment) + slope;
            ensure!(
                pace.is_finite() && pace > 0.0,
                "Invalid donor playback speed"
            );
            let source_origin = origin
                + *src_start_ms as f64
                + manual_offset_ms.unwrap_or_default() as f64
                + offset
                + slope * segment.dst_start_ms as f64;
            while start < end {
                let stop = end.min(start.saturating_add(CHUNK_MS));
                let source_start = (source_origin + (start - segment.dst_start_ms) as f64 * pace)
                    .max(0.0)
                    - origin;
                let pcm = media::decode(
                    donor_file,
                    origin,
                    stream,
                    source_start,
                    (stop - start) as f64 * pace,
                    &options,
                )
                .await?;
                if pcm.iter().any(|sample| sample.unsigned_abs() >= 164) {
                    if model.is_none() {
                        model = Some(cached_model(model_dir).await?);
                    }
                    let path = model.as_ref().unwrap().clone();
                    let decoded = tokio::task::spawn_blocking(move || infer(&path, pcm)).await??;
                    phrases.extend(decoded.into_iter().filter_map(|mut phrase| {
                        let map_time = |time: u64| {
                            start
                                .saturating_add((time as f64 / pace).round() as u64)
                                .min(stop)
                        };
                        for timing in std::iter::once(&mut phrase.timing).chain(&mut phrase.words) {
                            timing.start_ms = map_time(timing.start_ms);
                            timing.end_ms = map_time(timing.end_ms);
                        }
                        phrase.words.retain(|word| word.start_ms < word.end_ms);
                        (phrase.timing.start_ms < phrase.timing.end_ms).then_some(phrase)
                    }));
                }
                start = stop;
                progress(
                    (((start - start_ms) as u128 * 100 / (end_ms - start_ms) as u128).min(99))
                        as u8,
                );
            }
        }
        result.push(phrases);
    }
    Ok(result)
}

pub fn has_cached_model(dir: &Path) -> bool {
    [(BASE_MODEL, BASE_MODEL_BYTES), (SMALL_MODEL, SMALL_MODEL_BYTES)]
        .into_iter()
        .any(|(filename, size)| {
            dir.join(filename)
                .metadata()
                .is_ok_and(|metadata| metadata.is_file() && metadata.len() == size)
        })
}

async fn cached_model(dir: &Path) -> Result<PathBuf> {
    ensure_model_with_progress(dir, |_, _| {}).await
}

pub async fn ensure_model_with_progress(
    dir: &Path,
    mut on_progress: impl FnMut(u64, u64) + Send,
) -> Result<PathBuf> {
    static DOWNLOAD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _download = DOWNLOAD.lock().await;
    for (filename, size) in [
        (BASE_MODEL, BASE_MODEL_BYTES),
        (SMALL_MODEL, SMALL_MODEL_BYTES),
    ] {
        let path = dir.join(filename);
        if path
            .metadata()
            .is_ok_and(|metadata| metadata.is_file() && metadata.len() == size)
        {
            return Ok(path.canonicalize()?);
        }
    }

    tokio::fs::create_dir_all(dir).await?;
    let path = dir.join(BASE_MODEL);
    let temp = tempfile::NamedTempFile::new_in(dir)?;
    let mut file = tokio::fs::File::from_std(temp.reopen()?);
    let url = format!(
        "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/{BASE_MODEL}"
    );
    let download = async {
        on_progress(0, BASE_MODEL_BYTES);
        let mut response = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(600))
            .build()?
            .get(url)
            .send()
            .await?
            .error_for_status()?;
        let mut received = 0_u64;
        while let Some(chunk) = response.chunk().await? {
            file.write_all(&chunk).await?;
            received = received.saturating_add(chunk.len() as u64);
            on_progress(received.min(BASE_MODEL_BYTES), BASE_MODEL_BYTES);
        }
        file.sync_all().await?;
        ensure!(
            file.metadata().await?.len() == BASE_MODEL_BYTES,
            "Incomplete Whisper model download"
        );
        Ok::<_, anyhow::Error>(())
    };
    download.await.with_context(|| format!(
        "Could not download the Whisper model. Connect to the internet or place {BASE_MODEL} or {SMALL_MODEL} in {}",
        dir.display()
    ))?;
    drop(file);
    temp.persist(&path).map_err(|error| error.error)?;
    Ok(path.canonicalize()?)
}

fn infer(model: &Path, pcm: Vec<i16>) -> Result<Vec<Phrase>> {
    static CONTEXT: OnceLock<Mutex<HashMap<(PathBuf, bool), WhisperContext>>> = OnceLock::new();
    let device = crate::runtime_settings().inference_device;
    let try_gpu = matches!(
        device,
        crate::InferenceDevice::Auto | crate::InferenceDevice::Cuda
    );
    let mut cached = CONTEXT
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .map_err(|_| anyhow::anyhow!("Whisper worker is unavailable"))?;
    let active_key = if try_gpu {
        let gpu_key = (model.to_owned(), true);
        if !cached.contains_key(&gpu_key) {
            let mut ctx_params = WhisperContextParameters::default();
            ctx_params.use_gpu(true);
            match WhisperContext::new_with_params(model, ctx_params) {
                Ok(context) => {
                    tracing::info!(model = %model.display(), "Whisper context active with GPU acceleration enabled");
                    cached.insert(gpu_key.clone(), context);
                    gpu_key
                }
                Err(error) => {
                    tracing::debug!(%error, "Whisper GPU context unavailable; falling back to CPU");
                    let cpu_key = (model.to_owned(), false);
                    if !cached.contains_key(&cpu_key) {
                        let mut cpu_params = WhisperContextParameters::default();
                        cpu_params.use_gpu(false);
                        let context = WhisperContext::new_with_params(model, cpu_params)
                            .with_context(|| format!("Cannot load Whisper model {}", model.display()))?;
                        tracing::info!(model = %model.display(), "Whisper context active on CPU");
                        cached.insert(cpu_key.clone(), context);
                    }
                    cpu_key
                }
            }
        } else {
            gpu_key
        }
    } else {
        let cpu_key = (model.to_owned(), false);
        if !cached.contains_key(&cpu_key) {
            let mut cpu_params = WhisperContextParameters::default();
            cpu_params.use_gpu(false);
            let context = WhisperContext::new_with_params(model, cpu_params)
                .with_context(|| format!("Cannot load Whisper model {}", model.display()))?;
            tracing::info!(model = %model.display(), "Whisper context active on CPU");
            cached.insert(cpu_key.clone(), context);
        }
        cpu_key
    };
    let context = &cached[&active_key];
    let end_token = context.token_eot();
    let mut state = context.create_state()?;
    drop(cached);
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_n_threads(crate::effective_render_threads().min(8) as i32);
    params.set_language(Some("ru"));
    params.set_no_context(true);
    params.set_print_progress(false);
    params.set_print_timestamps(false);
    params.set_token_timestamps(true);
    params.set_max_len(72);
    params.set_split_on_word(true);
    if pcm.len() <= 4 * SAMPLE_RATE {
        params.set_audio_ctx(256);
    }
    let audio: Vec<f32> = pcm
        .iter()
        .map(|&value| f32::from(value) / 32768.0)
        .collect();
    state.full(params, &audio)?;
    let mut phrases = Vec::new();
    for segment in state.as_iter() {
        let text = segment.to_str_lossy()?.trim().to_owned();
        if !text.chars().any(char::is_alphanumeric)
            || ((text.starts_with('[') && text.ends_with(']'))
                || (text.starts_with('(') && text.ends_with(')')))
        {
            continue;
        }
        let start = segment.start_timestamp().max(0) as u64 * 10;
        let end = segment.end_timestamp().max(0) as u64 * 10;
        let Some((start_ms, end_ms)) = trim_energy(&audio, start, end) else {
            continue;
        };
        let mut words = Vec::new();
        let mut bytes = Vec::new();
        let mut word_start = end_ms;
        let mut word_end = start_ms;
        for index in 0..=segment.n_tokens() {
            let token = segment
                .get_token(index)
                .filter(|token| token.token_id() < end_token);
            let part = token
                .as_ref()
                .map(|token| token.to_bytes())
                .transpose()?
                .unwrap_or_default();
            if (index == segment.n_tokens() || part.first().is_some_and(u8::is_ascii_whitespace))
                && !bytes.is_empty()
            {
                let text = String::from_utf8_lossy(&bytes).trim().to_owned();
                if word_start < word_end && !text.is_empty() {
                    words.push(TimedText {
                        start_ms: word_start,
                        end_ms: word_end,
                        text,
                    });
                }
                bytes.clear();
                word_start = end_ms;
                word_end = start_ms;
            }
            if let Some(token) = token {
                let data = token.token_data();
                bytes.extend_from_slice(part);
                if data.t0 >= 0 && data.t1 > data.t0 {
                    word_start = word_start.min((data.t0 as u64 * 10).clamp(start_ms, end_ms));
                    word_end = word_end.max((data.t1 as u64 * 10).clamp(start_ms, end_ms));
                }
            }
        }
        phrases.push(Phrase {
            timing: TimedText {
                start_ms,
                end_ms,
                text,
            },
            words,
        });
    }
    Ok(phrases)
}

fn trim_energy(audio: &[f32], start: u64, end: u64) -> Option<(u64, u64)> {
    let duration = (audio.len() / SAMPLES_PER_MS) as u64;
    let end = end.min(duration);
    if start >= end {
        return None;
    }
    let rms: Vec<_> = audio[start as usize * SAMPLES_PER_MS..end as usize * SAMPLES_PER_MS]
        .chunks(10 * SAMPLES_PER_MS)
        .map(|frame| {
            (frame.iter().map(|sample| sample * sample).sum::<f32>() / frame.len() as f32).sqrt()
        })
        .collect();
    let threshold = (rms.iter().copied().fold(0.0_f32, f32::max) * 0.12).max(0.005);
    let first = rms.iter().position(|&value| value >= threshold)? as u64;
    let last = rms.iter().rposition(|&value| value >= threshold)? as u64;
    Some((
        (start + first * 10).saturating_sub(20).max(start),
        (start + (last + 3) * 10).min(end),
    ))
}

fn base_pace(segment: &EdlSegment) -> f64 {
    let EdlSegmentKind::Match {
        src_start_ms,
        src_end_ms,
        ..
    } = segment.kind
    else {
        return 1.0;
    };
    let tempo = segment.clamped_tempo_factor();
    if (tempo - 1.0).abs() > 1e-9 {
        tempo
    } else {
        (src_end_ms - src_start_ms) as f64 / (segment.dst_end_ms - segment.dst_start_ms) as f64
    }
}

fn split_match(
    segment: &EdlSegment,
    phrases: Vec<Phrase>,
    window_start: u64,
    window_end: u64,
    out: &mut Vec<EdlSegment>,
) {
    if phrases.is_empty() {
        out.push(segment.clone());
        return;
    }
    if segment.fade_in_ms != 0 || segment.fade_out_ms != 0 {
        let mut clip = segment.clone();
        clip.text = Some(
            phrases
                .into_iter()
                .map(|phrase| phrase.timing.text)
                .collect::<Vec<_>>()
                .join(" "),
        );
        out.push(clip);
        return;
    }
    let EdlSegmentKind::Match {
        src_start_ms,
        src_end_ms,
        ..
    } = segment.kind
    else {
        out.push(segment.clone());
        return;
    };
    let mut dst = segment.dst_start_ms;
    let mut src = src_start_ms;
    let pace = base_pace(segment);
    let mut push = |end: u64, text: Option<String>| {
        let source_end = if end == segment.dst_end_ms {
            src_end_ms
        } else {
            src_start_ms
                .saturating_add(((end - segment.dst_start_ms) as f64 * pace).round() as u64)
                .min(src_end_ms.saturating_sub(1))
        };
        if end <= dst || source_end <= src {
            return;
        }
        let mut clip = segment.clone();
        clip.dst_start_ms = dst;
        clip.dst_end_ms = end;
        clip.text = text;
        if let EdlSegmentKind::Match {
            src_start_ms,
            src_end_ms,
            ..
        } = &mut clip.kind
        {
            *src_start_ms = src;
            *src_end_ms = source_end;
        }
        out.push(clip);
        dst = end;
        src = source_end;
    };
    let preserve_caption = segment.text.is_some();
    if preserve_caption && window_start > segment.dst_start_ms {
        push(window_start, segment.text.clone());
    }
    for phrase in phrases {
        push(phrase.timing.start_ms, None);
        push(phrase.timing.end_ms, Some(phrase.timing.text));
    }
    if preserve_caption && window_end < segment.dst_end_ms {
        push(window_end, None);
        push(segment.dst_end_ms, segment.text.clone());
    } else {
        push(segment.dst_end_ms, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrase_split_keeps_donor_endpoints_and_edited_tempo() {
        let mut segment = EdlSegment::new(
            1_000,
            5_000,
            EdlSegmentKind::Match {
                donor_file: "donor.mkv".into(),
                src_start_ms: 10_000,
                src_end_ms: 15_000,
                confidence: 0.9,
                avg_hamming: 2.0,
                manual_offset_ms: Some(-30),
            },
        );
        segment.tempo_factor = 1.25;
        segment.isolate_vocals = true;
        let mut out = Vec::new();
        split_match(
            &segment,
            vec![Phrase {
                timing: TimedText {
                    start_ms: 2_000,
                    end_ms: 3_000,
                    text: "Привет!".into(),
                },
                words: Vec::new(),
            }],
            2_000,
            4_000,
            &mut out,
        );

        let boundaries: Vec<_> = out
            .iter()
            .map(|clip| {
                assert_eq!(clip.tempo_factor, 1.25);
                assert!(clip.isolate_vocals);
                let EdlSegmentKind::Match {
                    src_start_ms,
                    src_end_ms,
                    manual_offset_ms,
                    ..
                } = clip.kind
                else {
                    panic!("Expected donor audio");
                };
                assert_eq!(manual_offset_ms, Some(-30));
                (clip.dst_start_ms, clip.dst_end_ms, src_start_ms, src_end_ms)
            })
            .collect();
        assert_eq!(
            boundaries,
            [
                (1_000, 2_000, 10_000, 11_250),
                (2_000, 3_000, 11_250, 12_500),
                (3_000, 5_000, 12_500, 15_000)
            ]
        );
        assert_eq!(out[1].text.as_deref(), Some("Привет!"));
    }

    #[test]
    fn trims_quiet_edges_but_keeps_padding_around_speech() {
        let mut audio = vec![0.0; SAMPLE_RATE];
        audio[200 * SAMPLES_PER_MS..600 * SAMPLES_PER_MS].fill(0.1);
        assert_eq!(trim_energy(&audio, 0, 1_500), Some((180, 620)));
        assert_eq!(trim_energy(&audio, 0, 150), None);
    }
}
