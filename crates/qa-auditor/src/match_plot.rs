use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use core_types::{Edl, EdlSegmentKind};
use plotters::prelude::*;

use crate::{
    BACKGROUND, INK, MATCH_PLOT_FILE, MUTED, VisualDebugError, canvas, draw_error, save, shorten,
    source_name, validate,
};

pub const LOW_CONFIDENCE: f64 = 0.80;

const WIDTH: u32 = 1240;
const PLOT_HEIGHT: u32 = 620;
const LEGEND_COLS: usize = 3;
const LEGEND_ROW: u32 = 28;
const GAP_SHADE: RGBColor = RGBColor(230, 235, 244);
const WARNING: RGBColor = RGBColor(184, 46, 57);

/// Writes `match_plot.png` in the output directory. Segments follow their
/// actual EDL endpoints, including clips that start after a leading gap.
pub fn generate_match_plot(
    edl: &Edl,
    output_dir: impl AsRef<Path>,
) -> Result<PathBuf, VisualDebugError> {
    validate(edl)?;
    let mut donors = BTreeMap::<&Path, RGBColor>::new();
    let mut max_donor_ms = 0;
    let mut has_gaps = false;
    let mut has_low_confidence = false;
    for segment in &edl.segments {
        match &segment.kind {
            EdlSegmentKind::Gap => has_gaps = true,
            EdlSegmentKind::Match {
                donor_file,
                src_end_ms,
                confidence,
                ..
            } => {
                let (r, g, b) = Palette99::pick(donors.len()).rgb();
                donors.entry(donor_file).or_insert(RGBColor(r, g, b));
                max_donor_ms = max_donor_ms.max(*src_end_ms);
                has_low_confidence |= *confidence < LOW_CONFIDENCE;
            }
        }
    }
    let x_max = seconds(edl.segments.last().map_or(0, |segment| segment.dst_end_ms)).max(1.0);
    let y_max = seconds(max_donor_ms).max(1.0);
    let legend_items = donors.len() + usize::from(has_gaps) + usize::from(has_low_confidence);
    let rows = u32::try_from(legend_items.div_ceil(LEGEND_COLS)).unwrap_or(u32::MAX);
    let height = PLOT_HEIGHT
        .saturating_add(12)
        .saturating_add(LEGEND_ROW.saturating_mul(rows));
    if height > i32::MAX as u32 {
        return Err(VisualDebugError::CanvasTooLarge {
            width: WIDTH,
            height,
        });
    }
    let mut image = canvas(WIDTH, height)?;
    {
        let root = BitMapBackend::with_buffer(image.as_mut(), (WIDTH, height)).into_drawing_area();
        root.fill(&BACKGROUND).map_err(draw_error)?;
        let (plot, legend) = root.split_vertically(PLOT_HEIGHT);
        let mut chart = ChartBuilder::on(&plot)
            .caption(
                "Matcher timeline",
                ("sans-serif", 27).into_font().color(&INK),
            )
            .margin_top(22)
            .margin_right(28)
            .margin_left(24)
            .margin_bottom(10)
            .x_label_area_size(56)
            .y_label_area_size(72)
            .build_cartesian_2d(0.0..x_max, 0.0..y_max)
            .map_err(draw_error)?;
        chart
            .configure_mesh()
            .x_desc("One Pace time (s)")
            .y_desc("Donor time (s)")
            .axis_desc_style(("sans-serif", 17).into_font().color(&INK))
            .label_style(("sans-serif", 14).into_font().color(&MUTED))
            .light_line_style(RGBColor(240, 243, 247))
            .bold_line_style(RGBColor(217, 225, 235))
            .draw()
            .map_err(draw_error)?;
        chart
            .draw_series(edl.segments.iter().filter_map(|segment| {
                matches!(segment.kind, EdlSegmentKind::Gap).then(|| {
                    Rectangle::new(
                        [
                            (seconds(segment.dst_start_ms), 0.0),
                            (seconds(segment.dst_end_ms), y_max),
                        ],
                        GAP_SHADE.mix(0.72).filled(),
                    )
                })
            }))
            .map_err(draw_error)?;
        for segment in &edl.segments {
            if let EdlSegmentKind::Match {
                donor_file,
                src_start_ms,
                src_end_ms,
                confidence,
                ..
            } = &segment.kind
            {
                let start = (seconds(segment.dst_start_ms), seconds(*src_start_ms));
                let end = (seconds(segment.dst_end_ms), seconds(*src_end_ms));
                chart
                    .draw_series(std::iter::once(PathElement::new(
                        vec![start, end],
                        donors[donor_file.as_path()].stroke_width(3),
                    )))
                    .map_err(draw_error)?;
                if *confidence < LOW_CONFIDENCE {
                    let point = ((start.0 + end.0) / 2.0, (start.1 + end.1) / 2.0);
                    chart
                        .draw_series(std::iter::once(TriangleMarker::new(
                            point,
                            7,
                            WARNING.filled(),
                        )))
                        .map_err(draw_error)?;
                }
            }
        }
        if donors.is_empty() {
            chart
                .draw_series(std::iter::once(Text::new(
                    "No matched spans",
                    (x_max * 0.43, y_max * 0.52),
                    ("sans-serif", 19).into_font().color(&INK),
                )))
                .map_err(draw_error)?;
        }

        let mut item = 0;
        let label = |text: String, (x, y): (i32, i32)| {
            legend
                .draw(&Text::new(
                    text,
                    (x + 32, y - 7),
                    ("sans-serif", 15).into_font().color(&INK),
                ))
                .map_err(draw_error)
        };
        for (path, color) in &donors {
            let position @ (x, y) = legend_position(item);
            legend
                .draw(&PathElement::new(
                    vec![(x, y), (x + 23, y)],
                    color.stroke_width(4),
                ))
                .map_err(draw_error)?;
            let name = source_name(path);
            let duplicate_name = donors
                .keys()
                .any(|other| *other != *path && source_name(other) == name);
            let text = if duplicate_name {
                format!("{}  {}", item + 1, path.display())
            } else {
                name
            };
            label(shorten(&text, 44), position)?;
            item += 1;
        }
        if has_gaps {
            let position @ (x, y) = legend_position(item);
            legend
                .draw(&Rectangle::new(
                    [(x, y - 6), (x + 23, y + 6)],
                    GAP_SHADE.filled(),
                ))
                .map_err(draw_error)?;
            label("Gap".into(), position)?;
            item += 1;
        }
        if has_low_confidence {
            let position @ (x, y) = legend_position(item);
            legend
                .draw(&TriangleMarker::new((x + 11, y), 7, WARNING.filled()))
                .map_err(draw_error)?;
            label(format!("Confidence below {LOW_CONFIDENCE:.2}"), position)?;
        }
        root.present().map_err(draw_error)?;
    }
    save(&image, output_dir.as_ref(), MATCH_PLOT_FILE)
}

fn seconds(ms: u64) -> f64 {
    ms as f64 / 1000.0
}

fn legend_position(index: usize) -> (i32, i32) {
    let column = index % LEGEND_COLS;
    let row = index / LEGEND_COLS;
    (
        32 + column as i32 * 394,
        14 + row as i32 * LEGEND_ROW as i32,
    )
}
