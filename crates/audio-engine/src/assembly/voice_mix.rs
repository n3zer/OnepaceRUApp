use std::{
    fs::{self},
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Result, ensure};
use core_types::EnvelopePoint;

use super::{
    CalibrationOptions, Clip, FRAMES_PER_MS, audio_input, extract_pcm, media,
    read_tempo_cache, render_tempo_pcm, tempo_cache_path,
};
use crate::vocal_separation::{RATE, WAV_SPEC, separate_vocals_slice};

const STEM_CACHE_VERSION: &str = "kim-vocal-2-v1";
const TILE_MS: u64 = 8_000;
const CONTEXT_MS: u64 = 1_000;
const TILE_FADE_MS: u64 = 40;
const FILTER_TAIL_MS: f64 = 150.0;
const ATTACK_MS: f32 = 80.0;
const RELEASE_MS: f32 = 220.0;

#[allow(clippy::too_many_arguments)]
pub(super) async fn render_pcm(
    donor: &Clip<'_>,
    bed: &Clip<'_>,
    ducking_db: f32,
    lead_ms: u64,
    tail_fade_ms: u64,
    bed_timeline_frame: u64,
    jp_envelope: Arc<Vec<EnvelopePoint>>,
    job: &Path,
    work: &Path,
    options: &CalibrationOptions,
    dsp: super::RenderDsp,
) -> Result<Vec<f32>> {
    ensure!(
        donor.start_ms.is_finite() && (0.1..=100.0).contains(&donor.pace),
        "Invalid vocal timing"
    );
    let lead_ms = lead_ms.min((donor.start_ms / donor.pace) as u64);
    let source_start = donor.start_ms - lead_ms as f64 * donor.pace;
    let frames = donor.frames + lead_ms * FRAMES_PER_MS;
    let donor_clip = Clip {
        start_ms: source_start,
        frames,
        ..*donor
    };
    let bed_clip = Clip {
        start_ms: (bed.start_ms - lead_ms as f64).max(0.0),
        frames,
        ..*bed
    };
    let (mut vocals, mut background) = tokio::try_join!(
        extract_separated_pcm(&donor_clip, job, work, options, dsp.cached_stems_only),
        async {
            extract_pcm(&bed_clip, Some(job), options)
                .await
                .map_err(anyhow::Error::from)
        }
    )?;

    tokio::try_join!(
        dsp.leveling.apply(&mut vocals, work, "ru", options, dsp.two_pass),
        dsp.leveling.apply(&mut background, work, "jp", options, dsp.two_pass),
    )?;

    let tail_fade = (tail_fade_ms * FRAMES_PER_MS).min(donor.frames);
    let bed_origin_frame = bed_timeline_frame.saturating_sub(lead_ms * FRAMES_PER_MS);
    let pool = crate::render_thread_pool()?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    pool.spawn(move || {
        super::apply_jp_envelope_to_samples(&mut background, bed_origin_frame, &jp_envelope);
        let _ = tx.send(mix_samples(
            &vocals,
            &background,
            ducking_db,
            frames,
            lead_ms * FRAMES_PER_MS,
            tail_fade,
        ));
    });
    Ok(rx.await.map_err(|_| anyhow::anyhow!("Audio mix worker cancelled"))?)
}

pub(super) async fn extract_separated_pcm(
    donor: &Clip<'_>,
    job: &Path,
    work: &Path,
    options: &CalibrationOptions,
    cached_only: bool,
) -> Result<Vec<f32>> {
    ensure!(
        donor.start_ms.is_finite() && (0.1..=100.0).contains(&donor.pace),
        "Invalid vocal timing"
    );
    let stretched = (donor.pace - 1.0).abs() > super::TEMPO_EPSILON;
    let tempo_cache = if stretched {
        tempo_cache_path(job, donor, Some(STEM_CACHE_VERSION))
    } else {
        None
    };
    if let Some(pcm) = read_tempo_cache(tempo_cache.as_deref(), donor).await {
        tracing::debug!(path = ?tempo_cache, "Найден готовый вокальный стем с изменённым темпом");
        return Ok(pcm);
    }
    let duration_ms = donor.frames as f64 / FRAMES_PER_MS as f64;
    let source_end = donor.start_ms + (duration_ms + FILTER_TAIL_MS) * donor.pace;
    let (stem, stem_start) =
        cached_range(donor, donor.start_ms, source_end, job, work, options, cached_only).await?;
    let rel_start_ms = (donor.start_ms - stem_start as f64).max(0.0);
    if !stretched {
        let frames = donor.frames as usize;
        let gain = 10.0_f32.powf(donor.gain_db as f32 / 20.0);
        tokio::task::spawn_blocking(move || resample_wav_slice(&stem, rel_start_ms, frames, gain))
            .await?
    } else {
        Ok(render_tempo_pcm(
            &Clip {
                path: &stem,
                stream: 0,
                start_ms: rel_start_ms,
                ..*donor
            },
            tempo_cache.as_deref(),
            options,
        )
        .await?)
    }
}

fn resample_wav_slice(
    wav_path: &Path,
    start_ms: f64,
    out_frames: usize,
    gain: f32,
) -> Result<Vec<f32>> {
    let mut reader = hound::WavReader::open(wav_path)?;
    ensure!(reader.spec() == WAV_SPEC, "Expected 44.1 kHz stereo float WAV");
    let total_in_frames = reader.duration() as usize;
    let start_in_frame = start_ms * f64::from(RATE) / 1000.0;
    let step = f64::from(RATE) / 48_000.0;
    let mut out = vec![0.0_f32; out_frames * 2];
    let first = start_in_frame.floor() as usize;
    if out_frames == 0 || first >= total_in_frames {
        return Ok(out);
    }
    let last = ((start_in_frame + (out_frames - 1) as f64 * step).floor() as usize + 1)
        .min(total_in_frames - 1);
    reader.seek(first as u32)?;
    let in_samples = reader.samples::<f32>()
        .take((last - first + 1) * 2)
        .collect::<Result<Vec<_>, _>>()?;
    for frame in 0..out_frames {
        let pos = start_in_frame + frame as f64 * step;
        if pos >= total_in_frames as f64 {
            break;
        }
        let base = pos.floor() as usize;
        let i0 = base - first;
        let i1 = (base + 1).min(last) - first;
        let frac = (pos - base as f64) as f32;
        for ch in 0..2 {
            let s0 = in_samples[i0 * 2 + ch];
            let s1 = in_samples[i1 * 2 + ch];
            out[frame * 2 + ch] = super::soft_limit((s0 + (s1 - s0) * frac) * gain);
        }
    }
    Ok(out)
}

async fn cached_range(
    donor: &Clip<'_>,
    from_ms: f64,
    to_ms: f64,
    job: &Path,
    work: &Path,
    options: &CalibrationOptions,
    cached_only: bool,
) -> Result<(PathBuf, u64)> {
    let metadata = fs::metadata(donor.path)?;
    let mut key = DefaultHasher::new();
    (
        donor.path.canonicalize()?,
        donor.stream,
        metadata.len(),
        metadata.modified()?,
    )
        .hash(&mut key);
    let donor_key = format!("{:016x}", key.finish());
    let cache = job
        .join("vocal-stems")
        .join(STEM_CACHE_VERSION)
        .join(donor_key);
    let model_dir = resolve_model_dir(job);
    let start = from_ms as u64 / TILE_MS * TILE_MS;
    let mut slices = Vec::new();
    for tile in (start..to_ms.ceil() as u64).step_by(TILE_MS as usize) {
        let directory = cache.join(format!("{tile}-{}", tile + TILE_MS));
        slices.push(cached_tile(donor, tile, &directory, &model_dir, options, cached_only).await?);
    }
    if let [stem] = slices.as_slice() {
        return Ok((stem.clone(), start.saturating_sub(CONTEXT_MS)));
    }
    let joined = work.join("ru_vocals.wav");
    let path = joined.clone();
    tokio::task::spawn_blocking(move || {
        let mut writer = hound::WavWriter::create(path, WAV_SPEC)?;
        let overlap = samples(TILE_FADE_MS) * 2;
        let mut previous_tail = Vec::new();
        for (i, slice) in slices.into_iter().enumerate() {
            let tile = start + i as u64 * TILE_MS;
            let skip_ms = tile.min(CONTEXT_MS);
            let mut reader = hound::WavReader::open(slice)?;
            reader.seek(samples(skip_ms) as u32)?;
            let mut input = reader.samples::<f32>();
            for (index, sample) in input.by_ref().take(samples(TILE_MS) * 2).enumerate() {
                let mut sample = sample?;
                if let Some(previous) = previous_tail.get(index) {
                    let alpha = (index / 2) as f32 / (overlap / 2) as f32;
                    sample = previous * (1.0 - alpha) + sample * alpha;
                }
                writer.write_sample(sample)?;
            }
            previous_tail = input.take(overlap).collect::<Result<Vec<_>, _>>()?;
        }
        writer.finalize()
    })
    .await??;
    Ok((joined, start))
}

fn resolve_model_dir(job: &Path) -> PathBuf {
    let configured = crate::runtime_settings().models_dir;
    let trimmed = configured.trim();
    if !trimmed.is_empty() && trimmed != "models" {
        let candidate = PathBuf::from(trimmed);
        if candidate.is_absolute() || candidate.is_dir() {
            return candidate;
        }
    }
    job.parent()
        .filter(|parent| parent.file_name().is_some_and(|name| name == "jobs"))
        .and_then(Path::parent)
        .unwrap_or(job)
        .join("models")
}

async fn cached_tile(
    donor: &Clip<'_>,
    tile: u64,
    directory: &Path,
    model_dir: &Path,
    options: &CalibrationOptions,
    cached_only: bool,
) -> Result<PathBuf> {
    let stem = directory.join("ru_vocals.wav");
    let start_ms = tile.saturating_sub(CONTEXT_MS);
    let end_ms = tile + TILE_MS + CONTEXT_MS;
    let frames = samples(end_ms - start_ms);
    // Coalesce cache misses across concurrent previews and builds in this process.
    static SEPARATION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let lookup = std::time::Instant::now();
    if valid_tile(&stem, frames) {
        tracing::debug!(path = %stem.display(), frames, elapsed_ms = lookup.elapsed().as_millis() as u64, "Найден готовый вокальный стем");
        return Ok(stem);
    }
    if cached_only {
        tracing::info!(path = %stem.display(), frames, exists = stem.is_file(), elapsed_ms = lookup.elapsed().as_millis() as u64, "Промах кэша стемов, используется озвучка до выделения");
        anyhow::bail!("Нет готового вокального стема: {}", stem.display());
    }
    let _separation = SEPARATION.lock().await;
    if valid_tile(&stem, frames) {
        return Ok(stem);
    }
    tracing::info!(path = %stem.display(), frames, exists = stem.is_file(), elapsed_ms = lookup.elapsed().as_millis() as u64, "Стем отсутствует или не соответствует формату");
    if cfg!(test) && !model_dir.join("Kim_Vocal_2.weights-fp16-v1.onnx").is_file() {
        anyhow::bail!("Kim Vocal 2 weights unavailable in unit test directory");
    }
    fs::create_dir_all(directory)?;
    let work = tempfile::tempdir_in(directory)?;
    let input = work.path().join("donor.wav");
    let start = start_ms as f64 / 1000.0;
    let end = end_ms as f64 / 1000.0;
    let filter = format!(
        "atrim=start={start:.6}:end={end:.6},asetpts=PTS-({start:.6})/TB,\
        aresample={RATE}:async=1:first_pts=0,apad=whole_len={frames},atrim=end_sample={frames}"
    );
    let mut command = audio_input(donor.path, donor.stream, start, options);
    command
        .args(["-af", &filter, "-ac", "2", "-c:a", "pcm_f32le"])
        .arg(&input);
    media::run(command, options).await?;
    // Skip expensive MDX-Net neural inference on completely silent tiles.
    let silent = tokio::task::spawn_blocking({
        let input = input.clone();
        move || -> Result<bool> {
            let mut reader = hound::WavReader::open(&input)?;
            let mut sum_sq = 0.0_f64;
            let mut count = 0_u64;
            for sample in reader.samples::<f32>() {
                let v = f64::from(sample?);
                sum_sq += v * v;
                count += 1;
            }
            let rms = if count > 0 { (sum_sq / count as f64).sqrt() } else { 0.0 };
            Ok(rms < 0.0015)
        }
    })
    .await??;
    let separated = if silent {
        tokio::task::spawn_blocking(move || -> Result<PathBuf> {
            let mut writer = hound::WavWriter::create(&stem, WAV_SPEC)?;
            for _ in 0..(frames * 2) {
                writer.write_sample(0.0_f32)?;
            }
            writer.finalize()?;
            Ok(stem.clone())
        })
        .await??
    } else {
        tracing::info!(donor = %donor.path.display(), tile_start_ms = tile, "Vocal stem cache miss; running MDX-Net");
        let started = std::time::Instant::now();
        let out = separate_vocals_slice(&input, model_dir).await?;
        tracing::info!(tile_start_ms = tile, elapsed_ms = started.elapsed().as_millis() as u64, "MDX-Net tile completed");
        ensure!(
            valid_tile(&out, frames),
            "Separated vocals had an unexpected duration"
        );
        if let Err(error) = fs::rename(&out, &stem)
            && !valid_tile(&stem, frames)
        {
            return Err(error.into());
        }
        stem.clone()
    };
    Ok(separated)
}

fn samples(ms: u64) -> usize {
    (ms * u64::from(RATE) / 1000) as usize
}

fn valid_tile(path: &Path, frames: usize) -> bool {
    hound::WavReader::open(path)
        .is_ok_and(|file| file.spec() == WAV_SPEC && file.duration() as usize == frames)
}

fn mix_samples(
    voice: &[f32],
    bed: &[f32],
    ducking_db: f32,
    frames: u64,
    lead: u64,
    tail_fade: u64,
) -> Vec<f32> {
    let depth = if ducking_db.is_finite() {
        ducking_db.clamp(-30.0, 0.0)
    } else {
        -11.0
    };
    let smooth = |ms: f32| 1.0 - (-1.0 / (ms * FRAMES_PER_MS as f32)).exp();
    let attack = smooth(ATTACK_MS);
    let release = smooth(RELEASE_MS);
    let detector = smooth(10.0);
    let mut power = 0.0_f32;
    let mut envelope = 0.0;
    let tail_start = frames.saturating_sub(tail_fade);
    let keep_frames = frames.saturating_sub(lead) as usize;
    let mut out = Vec::with_capacity(keep_frames * 2);
    for frame in 0..frames {
        let i = frame as usize * 2;
        let raw_left = voice.get(i).copied().unwrap_or(0.0);
        let raw_right = voice.get(i + 1).copied().unwrap_or(0.0);
        let tail_gain = if tail_fade > 0 && frame >= tail_start {
            let remaining = frames - 1 - frame;
            (std::f32::consts::FRAC_PI_2 * remaining as f32 / tail_fade as f32).sin()
        } else {
            1.0
        };
        let left = raw_left * tail_gain;
        let right = raw_right * tail_gain;
        power += detector * ((left * left + right * right) * 0.5 - power);
        let target = ((power.sqrt() - 0.006) / (0.04 - 0.006)).clamp(0.0, 1.0);
        let step = if target > envelope { attack } else { release };
        envelope += step * (target - envelope);
        if frame >= lead {
            let gain = 10.0_f32.powf(depth * envelope / 20.0);
            let jp_left = bed.get(i).copied().unwrap_or(0.0);
            let jp_right = bed.get(i + 1).copied().unwrap_or(0.0);
            out.push((left + jp_left * gain).clamp(-1.0, 1.0));
            out.push((right + jp_right * gain).clamp(-1.0, 1.0));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cached_stem_is_reused_without_a_model_or_media_decode() {
        let work = tempfile::tempdir().unwrap();
        let path = work.path().join("donor.mka");
        // A real media decoder would reject this file.
        fs::write(&path, b"donor version").unwrap();
        let metadata = fs::metadata(&path).unwrap();
        let mut hash = DefaultHasher::new();
        (path.canonicalize().unwrap(), 0_u32, metadata.len(), metadata.modified().unwrap())
            .hash(&mut hash);
        let directory = work.path().join("vocal-stems").join(STEM_CACHE_VERSION)
            .join(format!("{:016x}/8000-16000", hash.finish()));
        fs::create_dir_all(&directory).unwrap();
        let mut writer = hound::WavWriter::create(directory.join("ru_vocals.wav"), WAV_SPEC).unwrap();
        for frame in 0..samples(10_000) {
            let sample = if frame >= samples(1_000) { 0.25_f32 } else { -0.25 };
            writer.write_sample(sample).unwrap();
            writer.write_sample(sample).unwrap();
        }
        writer.finalize().unwrap();
        let donor = Clip {
            path: &path,
            stream: 0,
            start_ms: 8_000.0,
            pace: 1.0,
            frames: FRAMES_PER_MS * 25,
            gain_db: 0.0,
            preview_micro_tempo: false,
        };
        let options = CalibrationOptions::default();
        for mode in [super::super::Leveling::Off, super::super::Leveling::Gentle, super::super::Leveling::Strong] {
            let mut pcm = extract_separated_pcm(&donor, work.path(), work.path(), &options, true)
                .await.unwrap();
            assert_eq!(pcm.len(), donor.frames as usize * 2);
            assert!(pcm.iter().all(|sample| *sample == 0.25));
            mode.apply(&mut pcm, work.path(), "ru", &options, false).await.unwrap();
        }
    }

    #[test]
    fn native_bed_ducks_smoothly_and_recovers_after_voice() {
        let frames = 2_000 * FRAMES_PER_MS;
        let mut vocal_samples = Vec::with_capacity((frames * 2) as usize);
        let mut bed_samples = Vec::with_capacity((frames * 2) as usize);
        for frame in 0..frames {
            let sample = if (200..700).contains(&(frame / FRAMES_PER_MS)) {
                0.2_f32
            } else {
                0.0
            };
            vocal_samples.push(sample);
            vocal_samples.push(sample);
            bed_samples.push(0.5_f32);
            bed_samples.push(0.5_f32);
        }
        let out = mix_samples(&vocal_samples, &bed_samples, -11.0, frames, 0, 0);
        let at_ms = |ms: u64| out[(ms * FRAMES_PER_MS) as usize * 2];
        assert_eq!(out.len(), (frames * 2) as usize);
        assert_eq!(at_ms(100), 0.5);
        assert!(at_ms(200) > 0.69);
        assert!((at_ms(650) - 0.341).abs() < 0.004);
        assert!(at_ms(700) < at_ms(920) && at_ms(920) < at_ms(1_900));
        assert!((at_ms(1_900) - 0.5).abs() < 0.005);
    }
}
