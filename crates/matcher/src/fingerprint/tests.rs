use tokio::fs;

use super::*;

#[test]
fn dhash_encodes_horizontal_differences_in_row_order() {
    let mut ascending = [0; FRAME_BYTES];
    let mut descending = [0; FRAME_BYTES];
    for y in 0..FRAME_HEIGHT {
        for x in 0..FRAME_WIDTH {
            ascending[y * FRAME_WIDTH + x] = (x * 5 + 20) as u8;
            descending[y * FRAME_WIDTH + x] = ((FRAME_WIDTH - 1 - x) * 5 + 20) as u8;
        }
    }
    assert_eq!(dhash(&ascending), 0);
    assert_eq!(dhash(&descending), u64::MAX);
    let mut split = ascending;
    split[..FRAME_BYTES / 2].copy_from_slice(&descending[..FRAME_BYTES / 2]);
    assert_eq!(dhash(&split), 0xffff_ffff_0000_0000);
    let reduced_contrast = split.map(|value| value / 2 + 32);
    assert_eq!(dhash(&reduced_contrast), dhash(&split));
}

#[test]
fn entropy_masks_flat_or_nearly_flat_frames_before_normalization() {
    assert_eq!(luminance_variance(&[0; FRAME_BYTES]), 0.0);
    assert_eq!(luminance_variance(&[255; FRAME_BYTES]), 0.0);
    let mut nearly_flat = [80; FRAME_BYTES];
    let mut textured = [0; FRAME_BYTES];
    for x in (0..FRAME_BYTES).step_by(2) {
        nearly_flat[x] = 82;
        textured[x] = 255;
    }
    assert_eq!(luminance_variance(&nearly_flat), 1.0);
    assert!(luminance_variance(&nearly_flat) < MIN_ENTROPY);
    assert!(luminance_variance(&textured) >= MIN_ENTROPY);
    assert_eq!(luminance_variance(&textured), 16_256.25);
}

#[test]
fn fphash_round_trip_preserves_bits_flags_and_exact_timestamps() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("round-trip.fphash");
    let frames = [
        FrameFingerprint {
            pkt_pts_time: PresentationTimestamp {
                ticks: -27,
                time_base_num: 1001,
                time_base_den: 24000,
            },
            dhash: 0x8123_4567_89ab_cdef,
            entropy: 156.25,
            is_masked: false,
        },
        FrameFingerprint {
            pkt_pts_time: PresentationTimestamp {
                ticks: 1_234_567_891_234,
                time_base_num: 1,
                time_base_den: 90_000,
            },
            dhash: 0,
            entropy: 0.0,
            is_masked: true,
        },
    ];
    save_fingerprints(&cache, &frames).unwrap();
    assert_eq!(load_fingerprints(&cache).unwrap(), frames);
    assert_eq!(std::fs::metadata(&cache).unwrap().len(), 48 + 29 * 2);

    let bytes = std::fs::read(&cache).unwrap();
    std::fs::write(&cache, &bytes[..bytes.len() - 1]).unwrap();
    assert!(matches!(
        load_fingerprints(cache),
        Err(FingerprintError::InvalidCache(_))
    ));
}

#[tokio::test]
async fn extraction_preserves_vfr_presentation_times_and_reuses_a_valid_cache() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("vfr.mkv");
    let cache = dir.path().join("vfr.fphash");
    let fixture = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=64x48:r=10:d=1",
            "-vf",
            r"drawbox=x=0:y=0:w=iw:h=ih:color=black:t=fill:enable='eq(n,0)',setpts=PTS+3/TB+if(gte(N\,4)\,0.4/TB\,0)",
            "-fps_mode",
            "passthrough",
            "-c:v",
            "mpeg4",
            "-bf",
            "2",
        ])
        .arg(&source)
        .output()
        .await
        .expect("FFmpeg is required for the fingerprint fixture");
    assert!(
        fixture.status.success(),
        "{}",
        String::from_utf8_lossy(&fixture.stderr)
    );

    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_frames",
            "-show_entries",
            "frame=pts,pts_time:stream=time_base",
            "-of",
            "json",
            "-i",
        ])
        .arg(&source)
        .output()
        .await
        .unwrap();
    assert!(probe.status.success());
    let probe: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
    let time_base = probe["streams"][0]["time_base"].as_str().unwrap();
    let (num, den) = time_base.split_once('/').unwrap();
    let num: u32 = num.parse().unwrap();
    let den: u32 = den.parse().unwrap();
    let expected: Vec<_> = probe["frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|frame| PresentationTimestamp {
            ticks: frame["pts"].as_i64().unwrap(),
            time_base_num: num,
            time_base_den: den,
        })
        .collect();
    let regular = (expected[1].ticks - expected[0].ticks).abs();
    assert!(expected[0].as_seconds() > 0.0);
    assert!(
        expected
            .windows(2)
            .any(|pair| (pair[1].ticks - pair[0].ticks).abs() > regular)
    );

    let extractor = FingerprintExtractor::default();
    let extracted = extractor.extract_cached(&source, &cache).await.unwrap();
    assert_eq!(
        extracted
            .iter()
            .map(|frame| frame.pkt_pts_time)
            .collect::<Vec<_>>(),
        expected
    );
    assert!(extracted[0].is_masked);
    assert_eq!(extracted[0].entropy, 0.0);
    assert!(extracted[1..].iter().all(|frame| !frame.is_masked));
    let no_ffmpeg = FingerprintExtractor {
        ffmpeg: dir.path().join("missing-ffmpeg"),
        ..extractor
    };
    assert_eq!(
        no_ffmpeg.extract_cached(&source, &cache).await.unwrap(),
        extracted
    );

    // A different input cannot use an existing cache even when its frame bytes match.
    let other = dir.path().join("copy.mkv");
    fs::copy(&source, &other).await.unwrap();
    assert!(matches!(
        no_ffmpeg.extract_cached(other, &cache).await,
        Err(FingerprintError::Io(_))
    ));
    assert!(matches!(
        no_ffmpeg.extract_cached(&source, &source).await,
        Err(FingerprintError::CacheOverlapsSource)
    ));
    let mut changed = fs::read(&source).await.unwrap();
    changed.push(0);
    fs::write(&source, changed).await.unwrap();
    assert!(matches!(
        no_ffmpeg.extract_cached(&source, &cache).await,
        Err(FingerprintError::Io(_))
    ));
}
