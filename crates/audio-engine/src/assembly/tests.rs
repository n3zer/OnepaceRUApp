use super::*;
use core_types::EdlSegment;

fn matched(file: &Path, start: u64, end: u64) -> EdlSegment {
    EdlSegment::new(
        start,
        end,
        EdlSegmentKind::Match {
            donor_file: file.to_owned(),
            src_start_ms: 350,
            src_end_ms: 350 + end - start,
            confidence: 0.95,
            avg_hamming: 1.0,
            manual_offset_ms: Some(20),
        },
    )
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
    let mut command = media::tool_command(&options.ffprobe);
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
async fn layered_preview_and_full_pcm_keep_both_voices_and_duck_the_bed() {
    let work = tempfile::tempdir().unwrap();
    let path = |name| work.path().join(name);
    let jp = path("jp.mka");
    let ru = path("ru.mka");
    let overlap = path("overlap.mka");
    donor(&jp, 220, 48_000, "2").await;
    donor(&ru, 440, 48_000, "2").await;
    donor(&overlap, 660, 48_000, "2").await;
    let mut main = matched(&ru, 500, 2_000);
    main.fade_out_ms = 300;
    let mut second = matched(&overlap, 1_700, 3_200);
    second.track = 1;
    second.fade_in_ms = 300;
    let edl = Edl {
        segments: vec![main, second],
        ..Default::default()
    };
    safe_cut::validate(&edl).unwrap();
    let options = CalibrationOptions::default();
    let reference = media::probe(&jp, &options).await.unwrap();
    let read_left = |file: &Path| {
        std::fs::read(file)
            .unwrap()
            .chunks_exact(8)
            .flat_map(|frame| frame[..4].iter().copied())
            .collect::<Vec<_>>()
    };
    let full = path("full.pcm");
    render_pcm(
        &edl,
        0,
        4_000,
        &jp,
        &reference,
        0,
        0.0,
        0.0,
        0.0,
        &[],
        work.path(),
        work.path(),
        &full,
        &options,
        false,
        RenderDsp::default(),
    )
    .await
    .unwrap();
    let pcm = read_left(&full);
    assert_eq!(pcm.len(), 4_000 * 48 * 4);
    let alone = tone(&pcm, 1_100, 440.0);
    let other_alone = tone(&pcm, 2_500, 660.0);
    assert!(alone > 200.0 && (other_alone / alone - 1.0).abs() < 0.05);
    assert!(tone(&pcm, 1_750, 440.0) > alone * 0.35);
    assert!(tone(&pcm, 1_750, 660.0) > alone * 0.35);
    assert!(tone(&pcm, 1_100, 220.0) < tone(&pcm, 100, 220.0) * 0.7);
    assert!(tone(&pcm, 2_500, 220.0) < tone(&pcm, 100, 220.0) * 0.7);
    let slice = path("slice.pcm");
    render_pcm(
        &edl,
        1_650,
        800,
        &jp,
        &reference,
        0,
        0.0,
        0.0,
        0.0,
        &[],
        work.path(),
        work.path(),
        &slice,
        &options,
        false,
        RenderDsp::default(),
    )
    .await
    .unwrap();
    let slice = read_left(&slice);
    for frequency in [220.0, 440.0, 660.0] {
        assert!((tone(&slice, 100, frequency) / tone(&pcm, 1_750, frequency) - 1.0).abs() < 0.06);
    }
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
    let font = path("font.ttf");
    fs::write(&subtitle, "1\n00:00:00,500 --> 00:00:01,500\nDialogue\n\n")
        .await
        .unwrap();
    fs::write(&font, b"dummy-ttf-font").await.unwrap();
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
            "-attach",
        ])
        .arg(&font)
        .args([
            "-metadata:s:t:0",
            "filename=font.ttf",
            "-metadata:s:t:0",
            "mimetype=application/x-truetype-font",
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
            EdlSegment::new(1_600, 3_000, EdlSegmentKind::Gap),
            matched(&stereo, 3_000, 5_000),
        ],
        ..Default::default()
    };
    let calibration = AudioOffsetReport {
        global_offset_ms: 10.0,
        drift_ms_per_minute: 1_200.0,
        tempo_factor: 1.02,
        sample_points: Vec::new(),
    };
    let output_dir = path("output");
    let baseline = std::time::Instant::now();
    let copied = assemble(&edl, &reference, Some(&calibration), &output_dir, &options)
        .await
        .unwrap();
    let baseline_elapsed = baseline.elapsed();
    assert!(!copied.telegram_transcoded);
    let copied_tg = copied.telegram_mp4.as_ref().unwrap();
    let copied_size = fs::metadata(copied_tg).await.unwrap().len();
    let original = probe_json(&reference).await;
    let archived = probe_json(&copied.final_mkv).await;
    let streams = archived["streams"].as_array().unwrap();
    assert_eq!(streams.len(), 5);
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
    assert_eq!(streams[4]["codec_type"], "attachment");
    assert_eq!(streams[4]["tags"]["filename"], "font.ttf");
    assert_eq!(
        streams[4]["tags"]["mimetype"],
        "application/x-truetype-font"
    );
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

    let telegram_probe = probe_json(copied_tg).await;
    let telegram_streams = telegram_probe["streams"].as_array().unwrap();
    assert_eq!(telegram_streams.len(), 2);
    assert_eq!(
        telegram_streams[0]["codec_name"],
        original["streams"][0]["codec_name"]
    );
    assert_eq!(telegram_streams[1]["codec_name"], "aac");
    assert!(copied_size > 0);
    let mobile = fs::read(copied_tg).await.unwrap();
    let atom = |name: &[u8]| mobile.windows(4).position(|bytes| bytes == name).unwrap();
    assert!(atom(b"moov") < atom(b"mdat"));

    async fn video_hash(path: &Path, options: &CalibrationOptions) -> Vec<u8> {
        let mut command = ffmpeg(options);
        command.arg("-i").arg(path)
            .args(["-map", "0:v:0", "-c:v", "copy", "-f", "streamhash", "-"]);
        media::run(command, options).await.unwrap().stdout
    }

    let original_video = video_hash(&copied.final_mkv, &options.media).await;
    let edited = Edl {
        jp_volume_envelope: vec![EnvelopePoint { time_ms: 0, gain: 0.0 }],
        ..edl.clone()
    };
    let fast = std::time::Instant::now();
    let updated = remix(&edited, &reference, Some(&calibration), &output_dir, &options)
        .await
        .unwrap();
    eprintln!("5-second fixture assembly + mux baseline {baseline_elapsed:?}, warm remix + mux {:?}", fast.elapsed());
    assert_eq!(video_hash(&updated.final_mkv, &options.media).await, original_video);
    let probe = probe_json(&updated.final_mkv).await;
    let updated_streams = probe["streams"].as_array().unwrap();
    assert_eq!(updated_streams.len(), streams.len());
    for (before, after) in streams.iter().zip(updated_streams) {
        assert_eq!(before["codec_name"], after["codec_name"]);
    }
    assert_eq!(probe["chapters"], archived["chapters"]);
    let mut command = ffmpeg(&options.media);
    command.arg("-i").arg(&updated.final_mkv)
        .args(["-map", "0:a:1", "-ac", "1", "-f", "f32le", "pipe:1"]);
    let russian = media::run(command, &options.media).await.unwrap().stdout;
    assert!(tone(&russian, 2_000, 220.0) < 1.0);
    assert!(tone(&russian, 500, 440.0) > 50.0);

    let no_tg_dir = path("no_tg");
    let no_tg = assemble(
        &edl,
        &reference,
        Some(&calibration),
        &no_tg_dir,
        &AssemblyOptions {
            generate_telegram_mp4: false,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(no_tg.telegram_mp4.is_none());
    assert!(no_tg.final_mkv.is_file());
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

#[test]
fn tempo_filters_prefers_rubberband_and_falls_back_to_atempo() {
    assert_eq!(tempo_filters(1.0, true), "");
    assert_eq!(
        tempo_filters(1.15, true),
        ",rubberband=tempo=1.150000000:formant=preserved"
    );
    assert_eq!(tempo_filters(1.15, false), ",atempo=1.150000000");
    assert_eq!(tempo_filters(0.4, false), ",atempo=0.5,atempo=0.800000000");
}

#[tokio::test]
async fn tempo_stretched_segment_and_preview_slice_render_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name| dir.path().join(name);
    let reference = path("reference.mkv");
    let donor_mkv = path("donor.mkv");
    let options = CalibrationOptions::default();

    let mut mkv_cmd = ffmpeg(&options);
    mkv_cmd
        .args([
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=160x120:rate=24:duration=10",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=10",
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-metadata:s:a:0",
            "language=jpn",
        ])
        .arg(&reference);
    media::run(mkv_cmd, &options).await.unwrap();
    donor(&donor_mkv, 660, 48_000, "2").await;

    let mut stretched = EdlSegment::new(
        1_000,
        3_000,
        EdlSegmentKind::Match {
            donor_file: donor_mkv.clone(),
            src_start_ms: 500,
            src_end_ms: 2_500,
            confidence: 0.96,
            avg_hamming: 1.0,
            manual_offset_ms: None,
        },
    );
    stretched.tempo_factor = 1.2;
    stretched.isolate_vocals = true;

    let downstream = EdlSegment::new(
        5_000,
        8_000,
        EdlSegmentKind::Match {
            donor_file: donor_mkv.clone(),
            src_start_ms: 1_000,
            src_end_ms: 4_000,
            confidence: 0.96,
            avg_hamming: 1.0,
            manual_offset_ms: None,
        },
    );

    let edl = Edl {
        segments: vec![stretched.clone(), downstream.clone()],
        ..Default::default()
    };
    let job_dir = path("job");
    fs::create_dir_all(&job_dir).await.unwrap();
    let manifest = serde_json::json!({
        "job_id": "slice-job",
        "metadata": {},
        "source_paths": { "one_pace": reference },
        "stage": "build-audio",
        "status": "Running",
        "artifacts": {},
        "created_at": "2026-12-15T00:00:00Z",
        "updated_at": "2026-12-15T00:00:00Z"
    });
    fs::write(
        job_dir.join("manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .await
    .unwrap();
    fs::write(job_dir.join("edl.json"), serde_json::to_vec(&edl).unwrap())
        .await
        .unwrap();

    let older = job_dir.join("preview_slice_old.m4a");
    fs::write(&older, b"old preview").await.unwrap();
    let slice = render_edl_preview_slice(&job_dir, 4_000, 6_000, Some(edl.segments.clone()))
        .await
        .unwrap();
    assert!(
        slice
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with(PREVIEW_SLICE_PREFIX) && name.ends_with(".m4a"))
    );
    assert!(slice.is_file());
    assert!(!older.exists());
    assert_eq!(latest_preview_slice(&job_dir).unwrap(), slice);
    let probed = probe_json(&slice).await;
    let duration_secs: f64 = probed["streams"][0]["duration"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        (duration_secs - 6.0).abs() < 0.25,
        "duration was {duration_secs}"
    );

    let second = render_edl_preview_slice(&job_dir, 4_000, 6_000, Some(edl.segments.clone()))
        .await
        .unwrap();
    assert_ne!(second, slice);
    assert!(!slice.exists());
    assert_eq!(latest_preview_slice(&job_dir).unwrap(), second);

    let assembled = assemble(
        &edl,
        &reference,
        None,
        &path("full"),
        &AssemblyOptions::default(),
    )
    .await
    .unwrap();
    let full_probe = probe_json(&assembled.final_mkv).await;
    assert_eq!(full_probe["streams"].as_array().unwrap().len(), 3);
}

#[test]
fn jp_volume_envelope_ramps_smoothly_across_breakpoints_without_clicks() {
    use core_types::{EnvelopePoint, normalize_jp_volume_envelope};

    // Constant stereo signal at 0.8 amplitude over 2,000 ms (96,000 stereo frames).
    let total_frames = 2_000 * FRAMES_PER_MS as usize;
    let mut samples = vec![0.8_f32; total_frames * 2];
    let envelope = normalize_jp_volume_envelope(&[
        EnvelopePoint { time_ms: 500, gain: 1.0 },
        EnvelopePoint { time_ms: 1_000, gain: 0.0 },
        EnvelopePoint { time_ms: 1_500, gain: 0.0 },
        EnvelopePoint { time_ms: 1_600, gain: 1.0 },
    ]);
    apply_jp_envelope_to_samples(&mut samples, 0, &envelope);

    // No clipping anywhere and full attenuation at 0.0 / full level at 1.0.
    assert!(samples.iter().all(|&s| s >= 0.0 && s <= 0.8 + 1e-6));
    assert!((samples[200 * FRAMES_PER_MS as usize * 2] - 0.8).abs() < 1e-5);
    assert!(samples[1_250 * FRAMES_PER_MS as usize * 2].abs() < 1e-6);
    assert!((samples[1_800 * FRAMES_PER_MS as usize * 2] - 0.8).abs() < 1e-5);

    // Smooth sample-by-sample ramp between 500ms (0.8) and 1000ms (0.0): no zipper step jumps.
    let ramp_start = 500 * FRAMES_PER_MS as usize;
    let ramp_end = 1_000 * FRAMES_PER_MS as usize;
    let expected_step = 0.8 / ((ramp_end - ramp_start) as f32);
    let mut max_step = 0.0_f32;
    for f in ramp_start..ramp_end {
        let cur = samples[f * 2];
        let nxt = samples[(f + 1) * 2];
        assert!(cur >= nxt, "ramp must decrease monotonically");
        max_step = max_step.max((cur - nxt).abs());
    }
    assert!(
        max_step < expected_step * 1.5,
        "unexpected step jump {max_step} vs expected ~{expected_step}"
    );
}

#[tokio::test]
async fn preview_slice_applies_leveling_presets_without_vocal_separation() {
    let dir = tempfile::tempdir().unwrap();
    let job_dir = dir.path().join("job");
    fs::create_dir_all(&job_dir).await.unwrap();
    let reference = dir.path().join("ref.mkv");
    let donor_mkv = dir.path().join("donor.mka");
    let options = CalibrationOptions::default();

    let mk_quiet = |path: &Path, freq: u32| {
        let mut cmd = ffmpeg(&options);
        cmd.args([
            "-f",
            "lavfi",
            "-i",
            &format!("sine=frequency={freq}:sample_rate=48000:duration=6,volume=0.025"),
            "-ac",
            "2",
            "-c:a",
            "pcm_s16le",
        ])
        .arg(path);
        cmd
    };
    media::run(mk_quiet(&reference, 220), &options).await.unwrap();
    media::run(mk_quiet(&donor_mkv, 440), &options).await.unwrap();

    let mut match_seg = matched(&donor_mkv, 0, 4_000);
    match_seg.isolate_vocals = true;
    let edl = Edl {
        segments: vec![match_seg, EdlSegment::new(4_000, 6_000, EdlSegmentKind::Gap)],
        ..Default::default()
    };
    let manifest = serde_json::json!({
        "job_id": "preview-level-job",
        "metadata": {},
        "source_paths": { "one_pace": reference },
        "stage": "build-audio",
        "status": "Running",
        "artifacts": {},
        "created_at": "2026-12-18T00:00:00Z",
        "updated_at": "2026-12-18T00:00:00Z"
    });
    fs::write(job_dir.join("manifest.json"), serde_json::to_vec(&manifest).unwrap())
        .await
        .unwrap();

    let measure_rms = |path: PathBuf| async move {
        let opts = CalibrationOptions::default();
        let mut cmd = ffmpeg(&opts);
        cmd.arg("-i")
            .arg(&path)
            .args(["-ac", "2", "-ar", "48000", "-f", "f32le", "pipe:1"]);
        let raw = media::run(cmd, &opts).await.unwrap().stdout;
        let samples = media::bytes_to_f32_sanitized(&raw);
        slice_rms_f32(&samples)
    };

    let off_slice = render_edl_preview_slice_leveled(
        &job_dir,
        3_000,
        4_000,
        Some(edl.segments.clone()),
        None,
        Leveling::Off,
        &options,
    )
    .await
    .unwrap();
    let off_rms = measure_rms(off_slice.path).await;

    let gentle_slice = render_edl_preview_slice_leveled(
        &job_dir,
        3_000,
        4_000,
        Some(edl.segments.clone()),
        None,
        Leveling::Gentle,
        &options,
    )
    .await
    .unwrap();
    let gentle_rms = measure_rms(gentle_slice.path).await;

    let strong_slice = render_edl_preview_slice_leveled(
        &job_dir,
        3_000,
        4_000,
        Some(edl.segments.clone()),
        None,
        Leveling::Strong,
        &options,
    )
    .await
    .unwrap();
    let strong_rms = measure_rms(strong_slice.path).await;

    assert!(gentle_rms > off_rms * 2.0, "off={off_rms}, gentle={gentle_rms}");
    assert!(strong_rms > gentle_rms * 1.1, "gentle={gentle_rms}, strong={strong_rms}");
    assert!(!job_dir.join("vocal-stems").exists(), "preview must not run vocal separation");
}
