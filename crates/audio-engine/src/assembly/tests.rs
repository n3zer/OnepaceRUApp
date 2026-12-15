use super::*;
use core_types::EdlSegment;

fn matched(file: &Path, start: u64, end: u64) -> EdlSegment {
    EdlSegment {
        dst_start_ms: start,
        dst_end_ms: end,
        kind: EdlSegmentKind::Match {
            donor_file: file.to_owned(),
            src_start_ms: 350,
            src_end_ms: 350 + end - start,
            confidence: 0.95,
            avg_hamming: 1.0,
            manual_offset_ms: Some(20),
        },
    }
}

async fn donor(path: &Path, frequency: u32, rate: u32, channels: &str) {
    let options = CalibrationOptions::default();
    let mut command = ffmpeg(&options);
    command
        .args(["-f", "lavfi", "-i"])
        .arg(format!(
            "sine=frequency={frequency}:sample_rate={rate}:duration=5"
        ))
        .args([
            "-ac",
            channels,
            "-c:a",
            "pcm_s16le",
            "-metadata:s:a:0",
            "language=rus",
        ])
        .arg(path);
    media::run(command, &options).await.unwrap();
}

async fn probe_json(path: &Path) -> serde_json::Value {
    let options = CalibrationOptions::default();
    let mut command = Command::new(&options.ffprobe);
    command
        .args([
            "-v",
            "error",
            "-show_streams",
            "-show_chapters",
            "-of",
            "json",
            "-i",
        ])
        .arg(path);
    serde_json::from_slice(&media::run(command, &options).await.unwrap().stdout).unwrap()
}

fn tone(samples: &[u8], start: usize, frequency: f64) -> f64 {
    let mut real = 0.0;
    let mut imaginary = 0.0;
    for (index, sample) in samples
        .chunks_exact(4)
        .skip(start * 48)
        .take(9_600)
        .enumerate()
    {
        let sample = f64::from(f32::from_le_bytes(sample.try_into().unwrap()));
        let phase = std::f64::consts::TAU * frequency * index as f64 / 48_000.0;
        real += sample * phase.cos();
        imaginary += sample * phase.sin();
    }
    real.hypot(imaginary)
}

#[tokio::test]
async fn assembles_mixed_donors_and_japanese_gap_preserving_mkv_and_capping_mp4() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name| dir.path().join(name);
    let reference = path("reference.mkv");
    let surround = path("surround.mka");
    let stereo = path("stereo.mka");
    let subtitle = path("reference.srt");
    let chapters = path("chapters.txt");
    fs::write(&subtitle, "1\n00:00:00,500 --> 00:00:01,500\nDialogue\n\n")
        .await
        .unwrap();
    fs::write(
        &chapters,
        ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=5000\ntitle=Opening\n",
    )
    .await
    .unwrap();
    let options = AssemblyOptions::default();
    let mut command = ffmpeg(&options.media);
    command
        .args([
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=24:duration=5",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=220:sample_rate=48000:duration=5",
            "-i",
        ])
        .arg(&subtitle)
        .args(["-f", "ffmetadata", "-i"])
        .arg(&chapters)
        .args([
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-map",
            "2:s",
            "-map_chapters",
            "3",
            "-c:v",
            "libx264",
            "-crf",
            "12",
            "-preset",
            "ultrafast",
            "-c:a",
            "pcm_s16le",
            "-c:s",
            "copy",
            "-metadata:s:a:0",
            "language=jpn",
            "-disposition:a:0",
            "default",
        ])
        .arg(&reference);
    media::run(command, &options.media).await.unwrap();
    tokio::join!(
        donor(&surround, 440, 44_100, "6"),
        donor(&stereo, 880, 32_000, "2")
    );

    let edl = Edl {
        segments: vec![
            matched(&surround, 0, 1_600),
            EdlSegment {
                dst_start_ms: 1_600,
                dst_end_ms: 3_000,
                kind: EdlSegmentKind::Gap,
            },
            matched(&stereo, 3_000, 5_000),
        ],
    };
    let calibration = AudioOffsetReport {
        global_offset_ms: 10.0,
        drift_ms_per_minute: 1_200.0,
        tempo_factor: 1.02,
        sample_points: Vec::new(),
    };
    let output_dir = path("output");
    let copied = assemble(&edl, &reference, Some(&calibration), &output_dir, &options)
        .await
        .unwrap();
    assert!(!copied.telegram_transcoded);
    let copied_size = fs::metadata(&copied.telegram_mp4).await.unwrap().len();
    let original = probe_json(&reference).await;
    let archived = probe_json(&copied.final_mkv).await;
    let streams = archived["streams"].as_array().unwrap();
    assert_eq!(streams.len(), 4);
    assert_eq!(
        streams[0]["codec_name"],
        original["streams"][0]["codec_name"]
    );
    assert_eq!(streams[1]["codec_name"], "pcm_s16le");
    assert_eq!(streams[1]["tags"]["language"], "jpn");
    assert_eq!(streams[1]["disposition"]["default"], 0);
    assert_eq!(streams[2]["codec_name"], "subrip");
    assert_eq!(streams[3]["tags"]["language"], "rus");
    assert_eq!(streams[3]["disposition"]["default"], 1);
    assert_eq!(streams[3]["channels"], 2);
    assert_eq!(streams[3]["sample_rate"], "48000");
    assert_eq!(archived["chapters"][0]["tags"]["title"], "Opening");

    let mut command = ffmpeg(&options.media);
    command
        .arg("-i")
        .arg(&copied.final_mkv)
        .args(["-map", "0:a:1", "-ac", "1", "-f", "f32le", "pipe:1"]);
    let russian = media::run(command, &options.media).await.unwrap().stdout;
    assert!((russian.len() as i64 / 4 - 240_000).abs() <= 2_048);
    for (start, expected) in [(500, 440.0), (2_000, 220.0), (3_500, 880.0)] {
        assert!(tone(&russian, start, expected) > 50.0);
        for other in [220.0, 440.0, 880.0]
            .into_iter()
            .filter(|other| *other != expected)
        {
            assert!(tone(&russian, start, other) < 10.0);
        }
    }

    let capped_options = AssemblyOptions {
        telegram_limit_bytes: 95_000,
        ..options
    };
    assert!(copied_size > capped_options.telegram_limit_bytes);
    let capped = assemble(
        &edl,
        &reference,
        Some(&calibration),
        &output_dir,
        &capped_options,
    )
    .await
    .unwrap();
    assert!(capped.telegram_transcoded);
    let mobile = fs::read(capped.telegram_mp4).await.unwrap();
    assert!(mobile.len() as u64 <= capped_options.telegram_limit_bytes);
    let atom = |name: &[u8]| mobile.windows(4).position(|bytes| bytes == name).unwrap();
    assert!(atom(b"moov") < atom(b"mdat"));
}

#[test]
fn crossfade_overlaps_both_handles_without_losing_timeline_frames() {
    let mut tail = Vec::new();
    let mut joined = Vec::new();
    let left: Vec<_> = [1.0_f32; 16]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    let right: Vec<_> = [-1.0_f32; 16]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    join_piece(&mut joined, &mut left.as_slice(), &mut tail, 8, 0, 4).unwrap();
    join_piece(&mut joined, &mut right.as_slice(), &mut tail, 8, 4, 0).unwrap();
    let left_channel: Vec<_> = joined
        .chunks_exact(8)
        .map(|frame| f32::from_le_bytes(frame[..4].try_into().unwrap()))
        .collect();
    assert_eq!(left_channel.len(), 12);
    assert_eq!(left_channel[3], 1.0);
    assert_eq!(left_channel[8], -1.0);
    assert!(left_channel[4] > left_channel[5] && left_channel[5] > 0.0);
    assert!(left_channel[6] < 0.0 && left_channel[6] > left_channel[7]);
}
