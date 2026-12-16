use std::path::{Path, PathBuf};

use core_types::QaIssue;
use rustfft::{FftPlanner, num_complex::Complex};
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::{
    IngestOptions, diagnostics, issue,
    probe::{MediaProbe, MediaStream},
    run_tool, write_artifact,
};

const SAMPLE_RATE: usize = 8_000;
const MIN_CORRELATION: f64 = 0.65;
const MIN_MARGIN: f64 = 0.15;

#[derive(Debug, Serialize, Deserialize)]
pub struct DonorAudioTrack {
    pub stream_index: u32,
    pub language_tag: Option<String>,
    pub japanese_correlation: Option<f64>,
    pub preview_path: Option<PathBuf>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct AudioSelection {
    pub reference_japanese_stream: Option<u32>,
    pub donor_japanese_stream: Option<u32>,
    pub donor_russian_stream: Option<u32>,
    pub donor_tracks: Vec<DonorAudioTrack>,
}

pub(crate) async fn analyze(
    one_pace: &MediaProbe,
    donor: &MediaProbe,
    options: &IngestOptions,
    issues: &mut Vec<QaIssue>,
) -> AudioSelection {
    let reference_japanese_stream = reference_stream(one_pace, options.reference_audio_stream);
    let mut reference_snippets = Vec::new();
    let starts: &[u32] = if one_pace
        .duration_secs
        .is_some_and(|duration| duration >= 45.0)
        && donor.duration_secs.is_some_and(|duration| duration >= 45.0)
    {
        &[0, 30]
    } else {
        &[0]
    };
    if let Some(index) = reference_japanese_stream {
        for &start in starts {
            match snippet(&one_pace.path, index, start, options).await {
                Ok(samples) => reference_snippets.push((start, samples)),
                Err(error) => issues.push(issue(
                    "reference_sample_failed",
                    format!("One Pace stream {index}: {error}"),
                )),
            }
        }
    } else {
        issues.push(issue(
            "reference_track_unknown",
            "Could not identify the One Pace Japanese audio stream",
        ));
    }

    let mut donor_tracks = Vec::new();
    for stream in donor.audio_streams() {
        let mut scores = Vec::new();
        for (start, reference) in &reference_snippets {
            match snippet(&donor.path, stream.index, *start, options).await {
                Ok(samples) => {
                    let reference = reference.clone();
                    if let Some(score) =
                        tokio::task::spawn_blocking(move || correlate(&reference, &samples))
                            .await
                            .ok()
                            .flatten()
                    {
                        scores.push(score);
                    }
                }
                Err(error) => issues.push(issue(
                    "donor_sample_failed",
                    format!("Donor stream {}: {error}", stream.index),
                )),
            }
        }
        let japanese_correlation = (!scores.is_empty() && scores.len() == reference_snippets.len())
            .then(|| scores.iter().sum::<f64>() / scores.len() as f64);
        let preview_path = options
            .output_dir
            .join(format!("donor_track_{}.mp3", stream.index));
        let preview_path = match preview(&donor.path, stream.index, &preview_path, options).await {
            Ok(()) => Some(preview_path),
            Err(error) => {
                issues.push(issue(
                    "preview_failed",
                    format!("Donor stream {}: {error}", stream.index),
                ));
                None
            }
        };
        donor_tracks.push(DonorAudioTrack {
            stream_index: stream.index,
            language_tag: stream.language.clone(),
            japanese_correlation,
            preview_path,
        });
    }
    let (mut donor_japanese_stream, mut donor_russian_stream) = classify(&donor_tracks);
    if let Some(index) = options.donor_ru_stream {
        donor_russian_stream = donor_tracks
            .iter()
            .find(|track| track.stream_index == index)
            .map(|track| track.stream_index);
        if donor_russian_stream.is_none() {
            issues.push(issue(
                "invalid_donor_track",
                format!("Selected Russian donor stream {index} is missing"),
            ));
        } else if donor_japanese_stream == donor_russian_stream {
            donor_japanese_stream = None;
        }
    }
    AudioSelection {
        reference_japanese_stream,
        donor_japanese_stream,
        donor_russian_stream,
        donor_tracks,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Language {
    Japanese,
    Russian,
    Unknown,
    Other,
}

fn language(tag: Option<&str>) -> Language {
    let tag = tag.unwrap_or_default().trim().to_ascii_lowercase();
    match tag.split(['-', '_']).next().unwrap_or_default() {
        "ja" | "jpn" | "jap" | "jp" | "japanese" => Language::Japanese,
        "ru" | "rus" | "russian" => Language::Russian,
        "" | "und" | "unk" | "unknown" => Language::Unknown,
        _ => Language::Other,
    }
}

fn reference_stream(probe: &MediaProbe, override_index: Option<u32>) -> Option<u32> {
    if let Some(index) = override_index {
        return probe
            .audio_streams()
            .any(|stream| stream.index == index)
            .then_some(index);
    }
    let all: Vec<_> = probe.audio_streams().collect();
    let japanese: Vec<_> = all
        .iter()
        .copied()
        .filter(|stream| language(stream.language.as_deref()) == Language::Japanese)
        .collect();
    match japanese.as_slice() {
        [only] => Some(only.index),
        [] => match all.as_slice() {
            // Fan muxes with a single audio track often retain a default `"eng"` tag on Japanese audio.
            [only] if language(only.language.as_deref()) != Language::Russian => Some(only.index),
            _ => None,
        },
        _ => unique_default(&japanese),
    }
}

fn unique_default(streams: &[&MediaStream]) -> Option<u32> {
    let mut defaults = streams.iter().filter(|stream| stream.is_default);
    let first = defaults.next()?;
    defaults.next().is_none().then_some(first.index)
}

pub(crate) fn classify(tracks: &[DonorAudioTrack]) -> (Option<u32>, Option<u32>) {
    let tagged_jp: Vec<_> = tracks
        .iter()
        .filter(|track| language(track.language_tag.as_deref()) == Language::Japanese)
        .collect();
    let unknown: Vec<_> = tracks
        .iter()
        .filter(|track| language(track.language_tag.as_deref()) == Language::Unknown)
        .collect();
    let japanese = match tagged_jp.as_slice() {
        [track] => Some(track.stream_index),
        [] => correlated_japanese(&unknown),
        _ => correlated_japanese(&tagged_jp),
    };
    let tagged_ru: Vec<_> = tracks
        .iter()
        .filter(|track| language(track.language_tag.as_deref()) == Language::Russian)
        .collect();
    let russian = match tagged_ru.as_slice() {
        [track] => Some(track.stream_index),
        [] if japanese.is_some() => {
            let japanese_score = tracks
                .iter()
                .find(|track| Some(track.stream_index) == japanese)
                .and_then(|track| track.japanese_correlation);
            let mut candidates = unknown
                .iter()
                .filter(|track| Some(track.stream_index) != japanese);
            candidates
                .next()
                .filter(|_| candidates.next().is_none())
                .filter(|track| {
                    japanese_score
                        .zip(track.japanese_correlation)
                        .is_some_and(|(jp, other)| {
                            jp >= MIN_CORRELATION
                                && jp - other >= MIN_MARGIN
                                && other < MIN_CORRELATION
                        })
                })
                .map(|track| track.stream_index)
        }
        _ => None,
    };
    (japanese, russian)
}

fn correlated_japanese(candidates: &[&DonorAudioTrack]) -> Option<u32> {
    if candidates
        .iter()
        .any(|track| track.japanese_correlation.is_none())
    {
        return None;
    }
    let mut scores: Vec<_> = candidates
        .iter()
        .filter_map(|track| Some((track.japanese_correlation?, track.stream_index)))
        .collect();
    scores.sort_by(|left, right| right.0.total_cmp(&left.0));
    let &(best, index) = scores.first()?;
    let runner_up = scores.get(1).map_or(0.0, |score| score.0);
    (best >= MIN_CORRELATION && best - runner_up >= MIN_MARGIN).then_some(index)
}

async fn snippet(
    path: &Path,
    index: u32,
    start: u32,
    options: &IngestOptions,
) -> Result<Vec<i16>, String> {
    let mut command = ffmpeg_audio(path, index, start, options);
    command.args([
        "-t",
        "15",
        "-ac",
        "1",
        "-ar",
        "8000",
        "-c:a",
        "pcm_s16le",
        "-f",
        "s16le",
        "pipe:1",
    ]);
    let data = audio_output(command, options).await?;
    Ok(data
        .chunks_exact(2)
        .map(|bytes| i16::from_le_bytes([bytes[0], bytes[1]]))
        .collect())
}

async fn preview(
    path: &Path,
    index: u32,
    destination: &Path,
    options: &IngestOptions,
) -> Result<(), String> {
    let mut command = ffmpeg_audio(path, index, 0, options);
    command.args([
        "-t",
        "10",
        "-ac",
        "1",
        "-c:a",
        "libmp3lame",
        "-b:a",
        "96k",
        "-f",
        "mp3",
        "pipe:1",
    ]);
    let data = audio_output(command, options).await?;
    write_artifact(destination, &data).map_err(|error| error.to_string())
}

fn ffmpeg_audio(path: &Path, index: u32, start: u32, options: &IngestOptions) -> Command {
    let mut command = Command::new(&options.ffmpeg);
    command
        .args([
            "-v",
            "error",
            "-nostdin",
            "-protocol_whitelist",
            "file,pipe",
            "-ss",
        ])
        .arg(start.to_string())
        .arg("-i")
        .arg(path)
        .arg("-map")
        .arg(format!("0:{index}"))
        .args(["-vn", "-sn", "-dn"]);
    command
}

async fn audio_output(command: Command, options: &IngestOptions) -> Result<Vec<u8>, String> {
    let output = run_tool(command, options.watchdog).await?;
    let errors = diagnostics(&output.stderr);
    if !output.status.success() || !errors.is_empty() {
        Err(format!(
            "FFmpeg audio extraction ({}): {errors}",
            output.status
        ))
    } else if output.stdout.is_empty() {
        Err("FFmpeg produced no audio".into())
    } else {
        Ok(output.stdout)
    }
}

// Linear cross-correlation via FFT, normalized by the signal energy in each overlap.
// A five-second minimum overlap prevents short coincidences from deciding a track.
pub(crate) fn correlate(reference: &[i16], donor: &[i16]) -> Option<f64> {
    let min_overlap = 5 * SAMPLE_RATE;
    if reference.len().min(donor.len()) < min_overlap {
        return None;
    }
    let reference = emphasized(reference);
    let donor = emphasized(donor);
    let reference_energy = prefix_energy(&reference);
    let donor_energy = prefix_energy(&donor);
    let length = (reference.len() + donor.len() - 1).next_power_of_two();
    let mut left = vec![Complex::default(); length];
    let mut right = vec![Complex::default(); length];
    for (dest, sample) in left.iter_mut().zip(reference.iter().rev()) {
        dest.re = *sample;
    }
    for (dest, sample) in right.iter_mut().zip(&donor) {
        dest.re = *sample;
    }
    let mut planner = FftPlanner::new();
    let forward = planner.plan_fft_forward(length);
    forward.process(&mut left);
    forward.process(&mut right);
    for (left, right) in left.iter_mut().zip(right) {
        *left *= right;
    }
    planner.plan_fft_inverse(length).process(&mut left);

    let max_lag = (5 * SAMPLE_RATE) as isize;
    (-max_lag..=max_lag)
        .filter_map(|lag| {
            let ref_start = (-lag).max(0) as usize;
            let donor_start = lag.max(0) as usize;
            let overlap = reference
                .len()
                .saturating_sub(ref_start)
                .min(donor.len().saturating_sub(donor_start));
            if overlap < min_overlap {
                return None;
            }
            let energy_a = reference_energy[ref_start + overlap] - reference_energy[ref_start];
            let energy_b = donor_energy[donor_start + overlap] - donor_energy[donor_start];
            let minimum_energy = overlap as f64 * 1e-6;
            if energy_a < minimum_energy || energy_b < minimum_energy {
                return None;
            }
            let index = (reference.len() as isize - 1 + lag) as usize;
            Some((left[index].re.abs() / (length as f64 * (energy_a * energy_b).sqrt())).min(1.0))
        })
        .reduce(f64::max)
}

fn emphasized(input: &[i16]) -> Vec<f64> {
    let mean = input.iter().map(|&sample| f64::from(sample)).sum::<f64>() / input.len() as f64;
    let mut previous = 0.0;
    input
        .iter()
        .map(|&sample| {
            let centered = (f64::from(sample) - mean) / 32768.0;
            let emphasized = centered - 0.85 * previous;
            previous = centered;
            emphasized
        })
        .collect()
}

fn prefix_energy(samples: &[f64]) -> Vec<f64> {
    std::iter::once(0.0)
        .chain(samples.iter().scan(0.0, |sum, sample| {
            *sum += sample * sample;
            Some(*sum)
        }))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audio_stream(index: u32, language: Option<&str>, is_default: bool) -> MediaStream {
        MediaStream {
            index,
            kind: "audio".into(),
            codec: Some("aac".into()),
            language: language.map(str::to_string),
            channels: Some(2),
            sample_rate_hz: Some(48_000),
            is_default,
            timing: None,
        }
    }

    #[test]
    fn single_eng_tagged_reference_track_is_selected_when_unique() {
        let probe = MediaProbe {
            path: PathBuf::from("ep10.mkv"),
            container: Some("matroska".into()),
            duration_secs: Some(1200.0),
            fps: Some(25.0),
            integrity_ok: true,
            needs_cfr_retime: false,
            streams: vec![audio_stream(1, Some("eng"), true)],
        };
        assert_eq!(reference_stream(&probe, None), Some(1));

        let russian = MediaProbe {
            streams: vec![audio_stream(1, Some("rus"), true)],
            ..probe
        };
        assert_eq!(reference_stream(&russian, None), None);
    }
}
