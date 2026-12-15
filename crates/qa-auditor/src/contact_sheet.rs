use std::{
    collections::BTreeMap,
    ops::Range,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use core_types::{Edl, EdlSegment, EdlSegmentKind};
use image::{RgbImage, imageops};
use plotters::prelude::*;
use tokio::{process::Command, time};

use crate::{
    CUTS_CONTACT_SHEET_FILE, INK, MUTED, VisualDebugError, canvas, clock, draw_error, save,
    shorten, source_name, validate,
};

const FRAME_W: u32 = 320;
const FRAME_H: u32 = 180;
const GUTTER: u32 = 10;
const MARGIN: u32 = 24;
const HEADER: u32 = 58;
const ROW_HEADER: u32 = 30;
const ROW: u32 = FRAME_H + ROW_HEADER + 19;
const STRIP: u32 = FRAME_W * 4 + GUTTER * 3;
const MAX_JPEG: u32 = u16::MAX as u32;
const SAMPLE_MS: u64 = 200;
const VIDEO_FILTER: &str = "scale=320:180:force_original_aspect_ratio=decrease:force_divisible_by=2:reset_sar=1,pad=320:180:(ow-iw)/2:(oh-ih)/2,showinfo@cut=checksum=0";

#[derive(Debug, Clone)]
pub struct ContactSheetOptions {
    pub ffmpeg: PathBuf,
    /// Maximum time per frame grab.
    pub watchdog: Duration,
}

impl Default for ContactSheetOptions {
    fn default() -> Self {
        Self {
            ffmpeg: "ffmpeg".into(),
            watchdog: Duration::from_secs(30),
        }
    }
}

/// Writes `cuts_contact_sheet.jpg` with one before/after strip per EDL transition.
/// A gap still shows its One Pace frames. Donor overlays show segment-average Hamming
/// distance because the EDL stores one aggregate per match.
pub async fn generate_cuts_contact_sheet(
    edl: &Edl,
    one_pace_file: impl AsRef<Path>,
    output_dir: impl AsRef<Path>,
    options: &ContactSheetOptions,
) -> Result<PathBuf, VisualDebugError> {
    validate(edl)?;
    let cuts: Vec<_> = edl
        .segments
        .windows(2)
        .filter(|pair| {
            !pair
                .iter()
                .all(|segment| matches!(segment.kind, EdlSegmentKind::Gap))
        })
        .collect();
    let max_rows = ((MAX_JPEG - HEADER - MARGIN) / ROW) as usize;
    let groups = u32::try_from(cuts.len().div_ceil(max_rows).max(1)).unwrap_or(u32::MAX);
    let rows = cuts.len().div_ceil(groups as usize).max(1) as u32;
    let width = MARGIN.saturating_add(groups.saturating_mul(STRIP + MARGIN));
    let height = HEADER + rows * ROW + MARGIN;
    if width > MAX_JPEG || height > MAX_JPEG {
        return Err(VisualDebugError::CanvasTooLarge { width, height });
    }

    let mut image = canvas(width, height)?;
    let one_pace = absolute(one_pace_file.as_ref())?;
    let mut sources = BTreeMap::new();
    if !cuts.is_empty() {
        prepare_source(&mut sources, &one_pace, options).await?;
        for segment in &edl.segments {
            if let EdlSegmentKind::Match { donor_file, .. } = &segment.kind {
                prepare_source(&mut sources, &absolute(donor_file)?, options).await?;
            }
        }
    }
    let mut labels = Vec::with_capacity(cuts.len());
    for (index, pair) in cuts.into_iter().enumerate() {
        let column = index as u32 / rows;
        let row = index as u32 % rows;
        let x = MARGIN + column * (STRIP + MARGIN);
        let y = HEADER + row * ROW;
        let (before, after) = tokio::try_join!(
            render_side(&pair[0], Side::Before, &one_pace, &sources, options),
            render_side(&pair[1], Side::After, &one_pace, &sources, options),
        )?;
        let frames = before.into_iter().chain(after);
        let mut panels = Vec::with_capacity(4);
        for (column, panel) in frames.enumerate() {
            let px = x + column as u32 * (FRAME_W + GUTTER);
            let py = y + ROW_HEADER;
            let missing = panel.image.is_none();
            if let Some(frame) = panel.image {
                imageops::overlay(&mut image, &frame, i64::from(px), i64::from(py));
            }
            panels.push(PanelLabel {
                x: px as i32,
                y: py as i32,
                title: panel.title,
                detail: panel.detail,
                missing,
            });
        }
        let title = if pair[0].dst_end_ms == pair[1].dst_start_ms {
            format!("Cut at {}", clock(pair[1].dst_start_ms))
        } else {
            format!(
                "Cut from {} to {}",
                clock(pair[0].dst_end_ms),
                clock(pair[1].dst_start_ms)
            )
        };
        labels.push((x as i32, y as i32, title, panels));
    }

    {
        let root = BitMapBackend::with_buffer(image.as_mut(), (width, height)).into_drawing_area();
        root.draw(&Text::new(
            "Cuts contact sheet",
            (MARGIN as i32, 20),
            ("sans-serif", 27).into_font().color(&INK),
        ))
        .map_err(draw_error)?;
        if labels.is_empty() {
            root.draw(&Text::new(
                "No cuts in the EDL",
                (MARGIN as i32, 90),
                ("sans-serif", 19).into_font().color(&MUTED),
            ))
            .map_err(draw_error)?;
        }
        for (x, y, title, panels) in labels {
            root.draw(&Text::new(
                title,
                (x, y),
                ("sans-serif", 18).into_font().color(&INK),
            ))
            .map_err(draw_error)?;
            for panel in panels {
                let (x, y) = (panel.x, panel.y);
                let bottom = y + FRAME_H as i32;
                let right = x + FRAME_W as i32;
                if panel.missing {
                    root.draw(&Rectangle::new(
                        [(x, y), (right - 1, bottom - 1)],
                        RGBColor(43, 55, 72).filled(),
                    ))
                    .map_err(draw_error)?;
                }
                root.draw(&Rectangle::new(
                    [(x, bottom - 46), (right - 1, bottom - 1)],
                    RGBColor(13, 21, 34).mix(0.90).filled(),
                ))
                .map_err(draw_error)?;
                root.draw(&Text::new(
                    shorten(&panel.title, 39),
                    (x + 9, bottom - 41),
                    ("sans-serif", 15).into_font().color(&WHITE),
                ))
                .map_err(draw_error)?;
                root.draw(&Text::new(
                    panel.detail,
                    (x + 9, bottom - 21),
                    ("sans-serif", 14)
                        .into_font()
                        .color(&RGBColor(220, 230, 244)),
                ))
                .map_err(draw_error)?;
            }
        }
        root.present().map_err(draw_error)?;
    }
    save(&image, output_dir.as_ref(), CUTS_CONTACT_SHEET_FILE)
}

#[derive(Clone, Copy)]
enum Side {
    Before,
    After,
}

impl Side {
    fn label(self) -> &'static str {
        match self {
            Self::Before => "Before",
            Self::After => "After",
        }
    }
    fn window(self, range: &Range<u64>) -> Range<u64> {
        match self {
            Self::Before => range.end.saturating_sub(SAMPLE_MS).max(range.start)..range.end,
            Self::After => range.start..range.start.saturating_add(SAMPLE_MS).min(range.end),
        }
    }
}

struct Panel {
    image: Option<RgbImage>,
    title: String,
    detail: String,
}

struct PanelLabel {
    x: i32,
    y: i32,
    title: String,
    detail: String,
    missing: bool,
}

async fn render_side(
    segment: &EdlSegment,
    side: Side,
    one_pace: &Path,
    sources: &BTreeMap<PathBuf, i64>,
    options: &ContactSheetOptions,
) -> Result<[Panel; 2], VisualDebugError> {
    let reference = near_edge(
        one_pace,
        segment.dst_start_ms..segment.dst_end_ms,
        sources[one_pace],
        side,
        options,
    )
    .await?;
    let reference_ms = reference
        .as_ref()
        .map(|frame| frame.edl_ms(sources[one_pace]));
    let reference = Panel {
        image: reference.map(|frame| frame.image),
        title: format!("{} | One Pace", side.label()),
        detail: reference_ms.map_or_else(|| "Frame unavailable".into(), clock),
    };
    let donor = match &segment.kind {
        EdlSegmentKind::Gap => Panel {
            image: None,
            title: format!("{} | Donor", side.label()),
            detail: "Gap".into(),
        },
        EdlSegmentKind::Match {
            donor_file,
            src_start_ms,
            src_end_ms,
            avg_hamming,
            ..
        } => {
            let path = absolute(donor_file)?;
            let origin = sources[&path];
            let src = *src_start_ms..*src_end_ms;
            let matched = if let Some(reference_ms) = reference_ms {
                let dst = segment.dst_start_ms..segment.dst_end_ms;
                let frame_ms = map_time(reference_ms, &dst, &src);
                capture(
                    &path,
                    Some(pts_range(&path, &(frame_ms..src.end), origin)?),
                    options,
                )
                .await?
            } else {
                None
            };
            let frame = match matched {
                Some(frame) => Some(frame),
                None => near_edge(&path, src, origin, side, options).await?,
            };
            let stamp = frame.as_ref().map_or_else(
                || "Frame unavailable".into(),
                |frame| clock(frame.edl_ms(origin)),
            );
            Panel {
                image: frame.map(|frame| frame.image),
                title: format!("{} | {}", side.label(), source_name(donor_file)),
                detail: format!("{stamp}  |  Hamming avg {avg_hamming:.1}"),
            }
        }
    };
    Ok([reference, donor])
}

fn map_time(time: u64, dst: &Range<u64>, src: &Range<u64>) -> u64 {
    let offset = time.clamp(dst.start, dst.end - 1) - dst.start;
    let mapped =
        u128::from(offset) * u128::from(src.end - src.start) / u128::from(dst.end - dst.start);
    src.start + mapped as u64
}

struct CapturedFrame {
    image: RgbImage,
    pts_us: i64,
}

impl CapturedFrame {
    fn edl_ms(&self, origin: i64) -> u64 {
        self.pts_us.saturating_sub(origin).max(0) as u64 / 1000
    }
}

async fn prepare_source(
    sources: &mut BTreeMap<PathBuf, i64>,
    path: &Path,
    options: &ContactSheetOptions,
) -> Result<(), VisualDebugError> {
    if !sources.contains_key(path) {
        let first = capture(path, None, options)
            .await?
            .ok_or_else(|| grab_error(path, "no video frames"))?;
        // The matcher preserves positive starting PTS and translates a negative video origin.
        sources.insert(path.to_owned(), first.pts_us.min(0));
    }
    Ok(())
}

async fn near_edge(
    path: &Path,
    segment: Range<u64>,
    origin: i64,
    side: Side,
    options: &ContactSheetOptions,
) -> Result<Option<CapturedFrame>, VisualDebugError> {
    let window = side.window(&segment);
    let frame = capture(path, Some(pts_range(path, &window, origin)?), options).await?;
    if frame.is_some() || window == segment {
        Ok(frame)
    } else {
        capture(path, Some(pts_range(path, &segment, origin)?), options).await
    }
}

fn pts_range(path: &Path, range: &Range<u64>, origin: i64) -> Result<Range<i64>, VisualDebugError> {
    let convert = |ms: u64| {
        i64::try_from(i128::from(ms) * 1000 + i128::from(origin))
            .map_err(|_| grab_error(path, "EDL timestamp is outside the FFmpeg time range"))
    };
    Ok(convert(range.start)?..convert(range.end)?)
}

async fn capture(
    path: &Path,
    range: Option<Range<i64>>,
    options: &ContactSheetOptions,
) -> Result<Option<CapturedFrame>, VisualDebugError> {
    let mut command = Command::new(&options.ffmpeg);
    command.args([
        "-hide_banner",
        "-nostats",
        "-nostdin",
        "-loglevel",
        "info",
        "-copyts",
        "-protocol_whitelist",
        "file",
    ]);
    if let Some(range) = &range
        && range.start > 0
    {
        // Trim against preserved PTS after the demuxer seek. FFmpeg's default
        // accurate seek can apply another trim on nonzero-start media.
        command
            .args(["-noaccurate_seek", "-seek_timestamp", "1", "-ss"])
            .arg(seconds(range.start));
    }
    let filter = range.as_ref().map_or_else(
        || VIDEO_FILTER.to_owned(),
        |range| {
            format!(
                "trim=start={}:end={},{}",
                seconds(range.start),
                seconds(range.end),
                VIDEO_FILTER
            )
        },
    );
    command
        .arg("-i")
        .arg(path)
        .args(["-map", "0:V:0", "-vf"])
        .arg(filter)
        .args([
            "-frames:v",
            "1",
            "-fps_mode",
            "passthrough",
            "-c:v",
            "rawvideo",
            "-threads:v",
            "1",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "pipe:1",
        ]);
    command.stdin(Stdio::null()).kill_on_drop(true);
    let output = time::timeout(options.watchdog, command.output())
        .await
        .map_err(|_| VisualDebugError::Timeout {
            path: path.to_owned(),
            timeout: options.watchdog,
        })?
        .map_err(|error| grab_error(path, format!("{}: {error}", options.ffmpeg.display())))?;
    if !output.status.success() {
        let log = String::from_utf8_lossy(&output.stderr);
        let details = log.lines().rev().take(4).collect::<Vec<_>>().join(" | ");
        return Err(grab_error(path, details));
    }
    if output.stdout.is_empty() {
        return Ok(None);
    }
    let image = RgbImage::from_raw(FRAME_W, FRAME_H, output.stdout)
        .ok_or_else(|| grab_error(path, "invalid RGB frame length"))?;
    let pts_us = read_pts(&output.stderr)
        .ok_or_else(|| grab_error(path, "missing presentation timestamp"))?;
    if range.is_some_and(|range| !range.contains(&pts_us)) {
        return Ok(None);
    }
    Ok(Some(CapturedFrame { image, pts_us }))
}

fn read_pts(stderr: &[u8]) -> Option<i64> {
    let mut base = None;
    for line in String::from_utf8_lossy(stderr).lines() {
        let Some((_, line)) = line
            .strip_prefix("[showinfo@cut @ ")
            .and_then(|line| line.split_once("] "))
        else {
            continue;
        };
        if let Some(config) = line.strip_prefix("config in time_base: ") {
            let (num, den) = config.split_once(',')?.0.trim().split_once('/')?;
            base = Some((num.parse::<u32>().ok()?, den.parse::<u32>().ok()?));
        } else if line.starts_with("n:") {
            let pts: i64 = line
                .split_once("pts:")?
                .1
                .split_whitespace()
                .next()?
                .parse()
                .ok()?;
            let (num, den) = base?;
            if pts == i64::MIN || num == 0 || den == 0 {
                return None;
            }
            return i64::try_from(i128::from(pts) * i128::from(num) * 1_000_000 / i128::from(den))
                .ok();
        }
    }
    None
}

fn absolute(path: &Path) -> Result<PathBuf, VisualDebugError> {
    Ok(std::path::absolute(path)?)
}

fn seconds(micros: i64) -> String {
    let abs = micros.unsigned_abs();
    format!(
        "{}{}.{:06}",
        if micros < 0 { "-" } else { "" },
        abs / 1_000_000,
        abs % 1_000_000
    )
}

fn grab_error(path: &Path, details: impl Into<String>) -> VisualDebugError {
    VisualDebugError::FrameGrab {
        path: path.to_owned(),
        details: details.into(),
    }
}
