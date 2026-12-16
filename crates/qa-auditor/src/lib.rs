//! Matcher visualizations and final media quality audits.

use std::{
    fmt::Debug,
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use core_types::{Edl, EdlSegmentKind};
use image::{
    ExtendedColorType, ImageEncoder, RgbImage,
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
};
use plotters::prelude::{RGBColor, WHITE};
use thiserror::Error;

pub mod audit;
mod contact_sheet;
mod match_plot;

pub use contact_sheet::{ContactSheetOptions, generate_cuts_contact_sheet};
pub use match_plot::{LOW_CONFIDENCE, generate_match_plot};

pub const MATCH_PLOT_FILE: &str = "match_plot.png";
pub const CUTS_CONTACT_SHEET_FILE: &str = "cuts_contact_sheet.jpg";

const INK: RGBColor = RGBColor(28, 41, 58);
const MUTED: RGBColor = RGBColor(73, 89, 108);
const BACKGROUND: RGBColor = WHITE;

#[derive(Debug, Error)]
pub enum VisualDebugError {
    #[error("invalid EDL segment {segment}: {reason}")]
    InvalidEdl {
        segment: usize,
        reason: &'static str,
    },
    #[error("could not draw matcher visual: {0}")]
    Draw(String),
    #[error("image dimensions {width} x {height} exceed the format or allocation limit")]
    CanvasTooLarge { width: u32, height: u32 },
    #[error("FFmpeg timed out after {timeout:?} reading {}", path.display())]
    Timeout { path: PathBuf, timeout: Duration },
    #[error("FFmpeg could not read {}: {details}", path.display())]
    FrameGrab { path: PathBuf, details: String },
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Image(#[from] image::ImageError),
}

fn validate(edl: &Edl) -> Result<(), VisualDebugError> {
    let mut ends = [0_u64; 2];
    for (index, segment) in edl.segments.iter().enumerate() {
        let invalid = |reason| VisualDebugError::InvalidEdl {
            segment: index + 1,
            reason,
        };
        let Some(end) = ends.get_mut(usize::from(segment.track)) else {
            return Err(invalid("track must be 0 (main) or 1 (overlap)"));
        };
        if segment.dst_start_ms < *end || segment.dst_start_ms >= segment.dst_end_ms {
            return Err(invalid(
                "destination ranges must be ordered, nonempty and nonoverlapping",
            ));
        }
        match &segment.kind {
            EdlSegmentKind::Gap => {
                if segment.track != 0 {
                    return Err(invalid("gap segments are only allowed on main track 0"));
                }
            }
            EdlSegmentKind::Match {
                src_start_ms,
                src_end_ms,
                confidence,
                avg_hamming,
                ..
            } => {
                if src_start_ms >= src_end_ms {
                    return Err(invalid("donor ranges must be nonempty"));
                }
                if !(0.0..=1.0).contains(confidence) || !(0.0..=64.0).contains(avg_hamming) {
                    return Err(invalid(
                        "confidence must be in 0–1 and average Hamming distance in 0–64",
                    ));
                }
            }
        }
        *end = segment.dst_end_ms;
    }
    Ok(())
}

fn canvas(width: u32, height: u32) -> Result<RgbImage, VisualDebugError> {
    let too_large = || VisualDebugError::CanvasTooLarge { width, height };
    let len = usize::try_from(u64::from(width) * u64::from(height))
        .ok()
        .and_then(|pixels| pixels.checked_mul(3))
        .ok_or_else(too_large)?;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(len).map_err(|_| too_large())?;
    pixels.resize(len, 255);
    RgbImage::from_raw(width, height, pixels).ok_or_else(too_large)
}

fn draw_error(error: impl Debug) -> VisualDebugError {
    VisualDebugError::Draw(format!("{error:?}"))
}

fn save(image: &RgbImage, dir: &Path, filename: &str) -> Result<PathBuf, VisualDebugError> {
    fs::create_dir_all(dir)?;
    let destination = dir.join(filename);
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    let (width, height) = image.dimensions();
    if filename == CUTS_CONTACT_SHEET_FILE {
        JpegEncoder::new_with_quality(file.as_file_mut(), 90).encode(
            image.as_raw(),
            width,
            height,
            ExtendedColorType::Rgb8,
        )?;
    } else {
        PngEncoder::new(file.as_file_mut()).write_image(
            image.as_raw(),
            width,
            height,
            ExtendedColorType::Rgb8,
        )?;
    }
    file.as_file().sync_all()?;
    file.persist(&destination).map_err(|error| error.error)?;
    Ok(destination)
}

fn clock(ms: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1_000 % 60,
        ms % 1_000
    )
}

fn source_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn shorten(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_owned()
    } else {
        text.chars()
            .take(max_chars.saturating_sub(3))
            .chain("...".chars())
            .collect()
    }
}

#[cfg(test)]
mod tests;
