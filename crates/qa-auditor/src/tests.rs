use core_types::EdlSegment;
use plotters::prelude::{Color, Palette, Palette99};
use tokio::process::Command;

use super::*;

fn matched(dst: (u64, u64), donor: &Path, src: (u64, u64), confidence: f64) -> EdlSegment {
    EdlSegment {
        dst_start_ms: dst.0,
        dst_end_ms: dst.1,
        kind: EdlSegmentKind::Match {
            donor_file: donor.to_owned(),
            src_start_ms: src.0,
            src_end_ms: src.1,
            confidence,
            avg_hamming: 3.25,
            manual_offset_ms: None,
        },
    }
}

#[test]
fn generates_match_plot_from_mock_edl() {
    let dir = tempfile::tempdir().unwrap();
    let edl = Edl {
        segments: vec![
            matched(
                (0, 5_000),
                Path::new("episode-1.mkv"),
                (6_000, 11_000),
                0.97,
            ),
            EdlSegment {
                dst_start_ms: 5_000,
                dst_end_ms: 8_000,
                kind: EdlSegmentKind::Gap,
            },
            matched(
                (8_000, 14_000),
                Path::new("episode-2.mkv"),
                (0, 6_000),
                0.62,
            ),
        ],
    };
    let path = generate_match_plot(&edl, dir.path()).unwrap();
    assert_eq!(path.file_name().unwrap(), MATCH_PLOT_FILE);
    let image = image::open(path).unwrap().into_rgb8();
    assert_eq!(image.width(), 1240);
    for color in [
        Palette99::pick(0).rgb(),
        Palette99::pick(1).rgb(),
        (184, 46, 57),
    ] {
        assert!(
            image
                .pixels()
                .any(|pixel| pixel.0 == [color.0, color.1, color.2])
        );
    }
    assert!(
        image
            .pixels()
            .filter(|pixel| {
                let [r, g, b] = pixel.0;
                (230..241).contains(&r) && r < g && g < b
            })
            .count()
            > 10_000,
        "missing shaded gap band"
    );
}

#[tokio::test]
async fn contact_sheet_shows_both_sources_on_each_side_of_a_cut() {
    let dir = tempfile::tempdir().unwrap();
    let one_pace = dir.path().join("one-pace.mkv");
    let earlier = dir.path().join("earlier.mkv");
    let later = dir.path().join("later.mkv");
    let output = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=red:s=64x36:r=25:d=1",
            "-f",
            "lavfi",
            "-i",
            "color=c=yellow:s=64x36:r=25:d=1",
            "-filter_complex",
            "[0:v][1:v]concat=n=2:v=1:a=0,setpts=PTS+3/TB[out]",
            "-map",
            "[out]",
            "-fps_mode",
            "passthrough",
            "-c:v",
            "ffv1",
        ])
        .arg(&one_pace)
        .output()
        .await
        .expect("FFmpeg is needed for the contact sheet fixture");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    for (path, color, offset) in [
        (&earlier, "green", "setpts=PTS+5/TB"),
        (&later, "blue", "setpts=PTS+2/TB"),
    ] {
        let output = Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i"])
            .arg(format!("color=c={color}:s=64x36:r=25:d=1"))
            .args(["-vf", offset, "-fps_mode", "passthrough", "-c:v", "ffv1"])
            .arg(path)
            .output()
            .await
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let edl = Edl {
        segments: vec![
            matched((3_000, 4_000), &earlier, (5_000, 6_000), 1.0),
            matched((4_000, 5_000), &later, (2_000, 3_000), 0.9),
        ],
    };
    let path =
        generate_cuts_contact_sheet(&edl, &one_pace, dir.path(), &ContactSheetOptions::default())
            .await
            .unwrap();
    assert_eq!(path.file_name().unwrap(), CUTS_CONTACT_SHEET_FILE);
    let image = image::open(path).unwrap().into_rgb8();
    let [red, green, yellow, blue] = [184, 514, 844, 1174].map(|x| image.get_pixel(x, 150).0);
    assert!(red[0] > 200 && red[1] < 25, "One Pace before: {red:?}");
    assert!(green[1] > 85 && green[0] < 25, "Donor before: {green:?}");
    assert!(
        yellow[0] > 200 && yellow[1] > 200,
        "One Pace after: {yellow:?}"
    );
    assert!(blue[2] > 200 && blue[0] < 25, "Donor after: {blue:?}");
}
