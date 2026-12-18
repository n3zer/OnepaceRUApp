//! First-run AI model verification and progress-reporting downloader.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct RequiredModelsStatus {
    pub models_dir: PathBuf,
    pub whisper_ready: bool,
    pub kim_vocal_ready: bool,
    pub ready: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelDownloadProgress {
    pub model: String,
    pub label: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: u8,
    pub stage: String,
}

/// Checks whether Whisper and MDX-Net Kim_Vocal_2 weights exist in `models_dir`.
pub fn check_required_models(dir: &Path) -> RequiredModelsStatus {
    let whisper_ready = crate::transcription::has_cached_model(dir);
    let kim_vocal_ready = crate::vocal_separation::model::is_cached(dir);
    RequiredModelsStatus {
        models_dir: dir.to_path_buf(),
        whisper_ready,
        kim_vocal_ready,
        ready: whisper_ready && kim_vocal_ready,
    }
}

/// Downloads and verifies missing Whisper and MDX-Net Kim_Vocal_2 models into `dir`.
pub async fn ensure_required_models(
    dir: &Path,
    mut on_progress: impl FnMut(ModelDownloadProgress) + Send,
) -> Result<RequiredModelsStatus> {
    std::fs::create_dir_all(dir)?;
    if !crate::transcription::has_cached_model(dir) {
        crate::transcription::ensure_model_with_progress(dir, |done, total| {
            let pct = ((done.saturating_mul(100)) / total.max(1)).min(100) as u8;
            on_progress(ModelDownloadProgress {
                model: crate::transcription::BASE_MODEL.into(),
                label: "Whisper Speech Model (ggml-base-q5_1.bin)".into(),
                downloaded_bytes: done,
                total_bytes: total,
                percent: pct,
                stage: "downloading".into(),
            });
        })
        .await?;
    }
    if !crate::vocal_separation::model::is_cached(dir) {
        crate::vocal_separation::model::cached_model_with_progress(dir, |done, total| {
            let pct = ((done.saturating_mul(100)) / total.max(1)).min(100) as u8;
            on_progress(ModelDownloadProgress {
                model: crate::vocal_separation::model::MODEL_FILE.into(),
                label: "MDX-Net Vocal Separator (Kim_Vocal_2)".into(),
                downloaded_bytes: done,
                total_bytes: total,
                percent: pct,
                stage: if done >= total {
                    "verifying".into()
                } else {
                    "downloading".into()
                },
            });
        })
        .await?;
    }
    let status = check_required_models(dir);
    on_progress(ModelDownloadProgress {
        model: "all".into(),
        label: "Models ready".into(),
        downloaded_bytes: 1,
        total_bytes: 1,
        percent: 100,
        stage: "ready".into(),
    });
    Ok(status)
}
