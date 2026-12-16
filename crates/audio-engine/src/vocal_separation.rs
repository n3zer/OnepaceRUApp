//! Local MDX-Net vocal inference for 44.1 kHz stereo donor slices.

mod model;
#[cfg(windows)]
mod windows_runtime;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use ort::{
    session::{Session, builder::GraphOptimizationLevel},
    value::Tensor,
};
use rustfft::{FftPlanner, num_complex::Complex32};
use sha2::{Digest, Sha256};

pub(crate) const RATE: u32 = 44_100;
pub(crate) const WAV_SPEC: hound::WavSpec = hound::WavSpec {
    channels: 2,
    sample_rate: RATE,
    bits_per_sample: 32,
    sample_format: hound::SampleFormat::Float,
};
const FFT: usize = 7680;
const HOP: usize = 1024;
const BINS: usize = 3072;
const STEPS: usize = 256;
const OVERLAP: usize = 64;
const STRIDE: usize = STEPS - OVERLAP;
const SHAPE: [usize; 4] = [1, 4, BINS, STEPS];

type Sessions = HashMap<(PathBuf, crate::InferenceDevice), Arc<Mutex<Session>>>;

fn active_provider_store() -> &'static Mutex<String> {
    static ACTIVE: OnceLock<Mutex<String>> = OnceLock::new();
    ACTIVE.get_or_init(|| Mutex::new("Auto (uninitialized)".into()))
}

pub fn active_inference_provider() -> String {
    active_provider_store()
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_else(|_| "CPU".into())
}

pub fn probe_inference_provider(device_setting: &str, models_dir: &Path) -> &'static str {
    let preferred = crate::InferenceDevice::parse(device_setting);
    match preferred {
        crate::InferenceDevice::Cpu => "CPU",
        crate::InferenceDevice::Cuda => {
            if has_cuda_runtime(models_dir) {
                "CUDA"
            } else {
                "CPU (CUDA runtime missing)"
            }
        }
        crate::InferenceDevice::DirectMl => {
            if cfg!(windows) && has_directml_runtime(models_dir) {
                "DirectML"
            } else {
                "CPU (DirectML unavailable)"
            }
        }
        crate::InferenceDevice::Auto => {
            if has_cuda_runtime(models_dir) {
                "CUDA"
            } else if cfg!(windows) && has_directml_runtime(models_dir) {
                "DirectML"
            } else {
                "CPU"
            }
        }
    }
}

fn has_cuda_runtime(models_dir: &Path) -> bool {
    #[cfg(windows)]
    if windows_runtime::capabilities().cuda {
        return true;
    }
    let ort_cuda_in_models = models_dir
        .join(format!("onnxruntime-1.24.2-{}", std::env::consts::ARCH))
        .join("onnxruntime_providers_cuda.dll")
        .is_file();
    let ort_cuda_env = std::env::var_os("ORT_DYLIB_PATH").is_some_and(|path| {
        PathBuf::from(path)
            .parent()
            .is_some_and(|dir| dir.join("onnxruntime_providers_cuda.dll").is_file())
    });
    if !(ort_cuda_in_models || ort_cuda_env) {
        return false;
    }
    #[cfg(windows)]
    {
        unsafe { libloading::Library::new("nvcuda.dll").is_ok() }
    }
    #[cfg(not(windows))]
    {
        true
    }
}

fn has_directml_runtime(models_dir: &Path) -> bool {
    #[cfg(windows)]
    {
        let caps = windows_runtime::capabilities();
        if caps.directml {
            return true;
        }
        let ort_custom = std::env::var_os("ORT_DYLIB_PATH")
            .map(PathBuf::from)
            .or_else(|| {
                let candidate = models_dir
                    .join(format!("onnxruntime-1.24.2-{}", std::env::consts::ARCH))
                    .join("onnxruntime.dll");
                candidate.is_file().then_some(candidate)
            });
        if let Some(path) = ort_custom
            && let Ok(lib) = unsafe { libloading::Library::new(&path) }
        {
            let has_export = unsafe {
                lib.get::<*const ()>(b"OrtSessionOptionsAppendExecutionProvider_DML\0")
                    .is_ok()
            };
            if !has_export {
                return false;
            }
        } else {
            return false;
        }
        unsafe { libloading::Library::new("DirectML.dll").is_ok() }
    }
    #[cfg(not(windows))]
    {
        let _ = models_dir;
        false
    }
}

/// Writes ru_vocals.wav beside a 44.1 kHz stereo float WAV.
pub async fn separate_vocals_slice(input_wav: &Path, model_dir: &Path) -> Result<PathBuf> {
    let model = model::cached_model(model_dir).await?;
    let device = crate::runtime_settings().inference_device;
    #[cfg(windows)]
    let _ = windows_runtime::initialize(model_dir).await?;
    let input = input_wav.to_owned();
    tokio::task::spawn_blocking(move || separate(&input, &model, device)).await?
}

fn separate(input: &Path, model: &Path, device: crate::InferenceDevice) -> Result<PathBuf> {
    static SESSION: OnceLock<Mutex<Sessions>> = OnceLock::new();
    let session = {
        let mut cached = SESSION
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .map_err(|_| anyhow::anyhow!("Vocal inference pool is unavailable"))?;
        let key = (model.to_owned(), device);
        match cached.entry(key) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.get().clone(),
            std::collections::hash_map::Entry::Vacant(entry) => entry
                .insert(Arc::new(Mutex::new(open_session(model, device)?)))
                .clone(),
        }
    };
    let mut reader = hound::WavReader::open(input)?;
    ensure!(
        reader.spec() == WAV_SPEC,
        "Expected a 44.1 kHz stereo float WAV"
    );
    let samples = reader.samples::<f32>().collect::<Result<Vec<_>, _>>()?;
    let voice = {
        let mut session = session
            .lock()
            .map_err(|_| anyhow::anyhow!("Vocal inference session is unavailable"))?;
        infer(&mut session, &samples)?
    };
    let output = input.with_file_name("ru_vocals.wav");
    let temp = tempfile::NamedTempFile::new_in(input.parent().context("Missing WAV directory")?)?;
    let mut writer = hound::WavWriter::new(temp.reopen()?, WAV_SPEC)?;
    for frame in voice {
        for sample in frame {
            writer.write_sample(sample)?;
        }
    }
    writer.finalize()?;
    temp.persist(&output)?;
    Ok(output)
}

fn record_active_provider(provider: &str) {
    if let Ok(mut guard) = active_provider_store().lock() {
        *guard = provider.to_owned();
    }
    tracing::info!(provider, "MDX-Net execution provider active");
}

fn open_session(model: &Path, device: crate::InferenceDevice) -> Result<Session> {
    let intra = crate::effective_render_threads().min(6);
    let mut builder = Session::builder()?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(|error| anyhow::anyhow!("{error}"))?
        .with_intra_threads(intra)
        .map_err(|error| anyhow::anyhow!("{error}"))?;

    #[cfg(windows)]
    let (cuda_ready, dml_ready) = {
        let caps = windows_runtime::capabilities();
        (caps.cuda, caps.directml)
    };
    #[cfg(not(windows))]
    let (cuda_ready, dml_ready) = (has_cuda_runtime(model.parent().unwrap_or_else(|| Path::new("."))), false);

    if cuda_ready
        && matches!(
            device,
            crate::InferenceDevice::Auto | crate::InferenceDevice::Cuda
        )
    {
        let cuda_attempt = (|| -> Result<Session> {
            let mut ep_builder = builder
                .clone()
                .with_memory_pattern(true)
                .map_err(|error| anyhow::anyhow!("{error}"))?
                .with_execution_providers([ort::ep::CUDA::default()
                    .with_device_id(0)
                    .build()
                    .error_on_failure()])
                .map_err(|error| anyhow::anyhow!("{error}"))?;
            Ok(ep_builder.commit_from_file(model)?)
        })();
        match cuda_attempt {
            Ok(session) => {
                record_active_provider("CUDA");
                return Ok(session);
            }
            Err(error) => tracing::debug!(%error, "CUDA execution provider unavailable; falling back"),
        }
    }

    #[cfg(windows)]
    if dml_ready
        && matches!(
            device,
            crate::InferenceDevice::Auto | crate::InferenceDevice::DirectMl
        )
    {
        let dml_attempt = (|| -> Result<Session> {
            let mut ep_builder = builder
                .clone()
                .with_memory_pattern(false)
                .map_err(|error| anyhow::anyhow!("{error}"))?
                .with_execution_providers([ort::ep::DirectML::default()
                    .with_device_id(0)
                    .build()
                    .error_on_failure()])
                .map_err(|error| anyhow::anyhow!("{error}"))?;
            Ok(ep_builder.commit_from_file(model)?)
        })();
        match dml_attempt {
            Ok(session) => {
                record_active_provider("DirectML");
                return Ok(session);
            }
            Err(error) => tracing::debug!(%error, "DirectML execution provider unavailable; falling back to CPU"),
        }
    }
    let _ = (cuda_ready, dml_ready);

    record_active_provider("CPU");
    Ok(builder.commit_from_file(model)?)
}

async fn download(url: &str, size: usize, sha256: &str) -> Result<Vec<u8>> {
    let mut response = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(90))
        .build()?
        .get(url)
        .send()
        .await?
        .error_for_status()?;
    let mut data = Vec::with_capacity(size);
    let mut digest = Sha256::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(data.len() + chunk.len() <= size, "Unexpected download size");
        digest.update(&chunk);
        data.extend_from_slice(&chunk);
    }
    ensure!(
        data.len() == size && format!("{:x}", digest.finalize()) == sha256,
        "Download failed integrity verification"
    );
    Ok(data)
}

fn publish(temp: tempfile::NamedTempFile, path: &Path) -> Result<()> {
    temp.as_file().sync_all()?;
    match temp.persist_noclobber(path) {
        Ok(_) => Ok(()),
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error.error.into()),
    }
}

fn infer(session: &mut Session, input: &[f32]) -> Result<Vec<[f32; 2]>> {
    let frames = input.len() / 2;
    let mut voice = vec![[0.0; 2]; frames];
    let mut weights = vec![0.0; frames];
    let window: Vec<f32> = (0..FFT)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT as f32).cos())
        .collect();
    let mut planner = FftPlanner::new();
    let forward = planner.plan_fft_forward(FFT);
    let inverse = planner.plan_fft_inverse(FFT);
    let mut scratch = vec![
        Complex32::default();
        forward
            .get_inplace_scratch_len()
            .max(inverse.get_inplace_scratch_len())
    ];
    let mut spectrum = vec![Complex32::default(); FFT];
    // The two outer channels are stereo. Each channel has a real and imaginary plane.
    let index = |channel, bin, step| (channel * BINS + bin) * STEPS + step;
    let mut first_center = -((OVERLAP / 2 * HOP) as isize);
    while first_center < frames as isize {
        let mut planes = vec![0.0; SHAPE.iter().product()];
        for step in 0..STEPS {
            let start = first_center + (step * HOP) as isize - (FFT / 2) as isize;
            for channel in 0..2 {
                for (i, value) in spectrum.iter_mut().enumerate() {
                    let frame = start + i as isize;
                    let sample = if (0..frames as isize).contains(&frame) {
                        input[frame as usize * 2 + channel]
                    } else {
                        0.0
                    };
                    *value = Complex32::new(sample * window[i], 0.0);
                }
                forward.process_with_scratch(&mut spectrum, &mut scratch);
                for (bin, value) in spectrum.iter().enumerate().take(BINS).skip(3) {
                    planes[index(channel * 2, bin, step)] = value.re;
                    planes[index(channel * 2 + 1, bin, step)] = value.im;
                }
            }
        }
        let tensor = Tensor::from_array((SHAPE, planes.into_boxed_slice()))?;
        let result = session.run(ort::inputs![tensor])?;
        let (_, vocals) = result[0].try_extract_tensor::<f32>()?;
        ensure!(
            vocals.len() == SHAPE.iter().product::<usize>(),
            "Unexpected MDX-Net output shape"
        );
        for step in 0..STEPS {
            let start = first_center + (step * HOP) as isize - (FFT / 2) as isize;
            let taper = ((step + 1).min(STEPS - step).min(OVERLAP)) as f32 / OVERLAP as f32;
            let from = (-start).max(0) as usize;
            let to = (frames as isize - start).clamp(0, FFT as isize) as usize;
            for channel in 0..2 {
                spectrum.fill(Complex32::default());
                for bin in 1..BINS {
                    let value = Complex32::new(
                        vocals[index(channel * 2, bin, step)],
                        vocals[index(channel * 2 + 1, bin, step)],
                    );
                    spectrum[bin] = value;
                    spectrum[FFT - bin] = value.conj();
                }
                inverse.process_with_scratch(&mut spectrum, &mut scratch);
                for i in from..to {
                    let frame = (start + i as isize) as usize;
                    voice[frame][channel] += spectrum[i].re * window[i] * taper / FFT as f32;
                    if channel == 0 {
                        weights[frame] += window[i] * window[i] * taper;
                    }
                }
            }
        }
        first_center += (STRIDE * HOP) as isize;
    }
    for (frame, weight) in voice.iter_mut().zip(weights) {
        for sample in frame {
            *sample = (*sample / weight.max(1e-6)).clamp(-1.0, 1.0);
            ensure!(sample.is_finite(), "MDX-Net returned non-finite audio");
        }
    }
    Ok(voice)
}
