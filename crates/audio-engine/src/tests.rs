use core_types::EdlSegment;

use super::*;

fn matched(start: u64, end: u64, donor: &Path, confidence: f64) -> EdlSegment {
    EdlSegment::new(
        start,
        end,
        EdlSegmentKind::Match {
            donor_file: donor.to_owned(),
            src_start_ms: start,
            src_end_ms: end,
            confidence,
            avg_hamming: 1.0,
            manual_offset_ms: None,
        },
    )
}

#[test]
fn selects_longest_high_confidence_windows_across_the_timeline() {
    let donor = Path::new("donor.mkv");
    let edl = Edl {
        segments: vec![
            matched(0, 10_000, donor, 0.95),
            matched(10_000, 20_000, donor, 0.95),
            matched(20_000, 50_000, donor, 0.72),
            matched(50_000, 70_000, donor, 0.99),
            matched(70_000, 90_000, donor, 0.90),
            matched(90_000, 120_000, donor, 0.98),
        ],
        ..Default::default()
    };
    let (chosen, end) = windows(&edl).unwrap();
    assert!((3..=5).contains(&chosen.len()));
    assert_eq!(end, 120_000);
    assert!(chosen.iter().any(|window| window.time() < 40_000));
    assert!(
        chosen
            .iter()
            .any(|window| (40_000..80_000).contains(&window.time()))
    );
    assert!(chosen.iter().any(|window| window.time() >= 80_000));
    assert!(
        chosen
            .iter()
            .all(|window| window.segment.confidence >= MIN_CONFIDENCE)
    );

    let continuous = Edl {
        segments: vec![matched(0, 60_000, donor, 0.95)],
        ..Default::default()
    };
    let (chosen, _) = windows(&continuous).unwrap();
    assert_eq!(
        chosen
            .iter()
            .map(|window| window.time())
            .collect::<Vec<_>>(),
        [10_000, 30_000, 50_000]
    );
}

#[test]
fn fits_signed_global_offset_and_atempo_direction() {
    for (offset, drift) in [(155.0, 120.0), (-82.0, -120.0), (10.0, 60.0)] {
        let points = [10_000, 30_000, 50_000]
            .into_iter()
            .map(|timestamp_ms| AudioOffsetSample {
                timestamp_ms,
                offset_ms: offset + drift / 60_000.0 * timestamp_ms as f64,
            })
            .collect::<Vec<_>>();
        let model = fit(&points, 60_000).unwrap();
        assert!((model.offset_ms - offset).abs() < 1e-8);
        assert!((model.drift_ms - drift).abs() < 1e-8);
        let expected = if drift.abs() > 60.0 {
            1.0 + drift / 60_000.0
        } else {
            1.0
        };
        assert!((model.tempo_factor() - expected).abs() < 1e-8);
    }
}

fn noise(seed: u32, count: usize) -> Vec<i16> {
    let mut seed = seed;
    (0..count)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((seed >> 16) as i16) / 2
        })
        .collect()
}

#[test]
fn fft_measures_waveform_lag_and_russian_envelope_lag() {
    let reference = noise(42, SAMPLE_RATE * 3);
    let mut shifted = vec![0; 2_003];
    shifted.extend_from_slice(&reference);
    shifted.extend(vec![0; 4_000]);
    let waveform = signal::lag(&reference, &shifted, CorrelationMethod::JapaneseWaveform).unwrap();
    assert!((waveform.delay_ms - 125.1875).abs() < 0.02);
    assert!(waveform.score > 0.99);

    let amplitudes = noise(90, 60);
    let carrier = |seed| {
        noise(seed, SAMPLE_RATE * 3)
            .into_iter()
            .enumerate()
            .map(|(index, sample)| {
                let amplitude = 0.1 + amplitudes[index / 800].unsigned_abs() as f32 / 18000.0;
                (f32::from(sample) * amplitude) as i16
            })
            .collect::<Vec<_>>()
    };
    let reference = carrier(2);
    let mut translated = vec![0; 2_960];
    translated.extend(carrier(3));
    translated.extend(vec![0; 6_000]);
    let envelope =
        signal::lag(&reference, &translated, CorrelationMethod::RussianEnvelope).unwrap();
    assert!((envelope.delay_ms - 185.0).abs() < 6.0, "{envelope:?}");
    assert!(
        signal::lag(
            &vec![0; SAMPLE_RATE * 2],
            &translated,
            CorrelationMethod::RussianEnvelope
        )
        .is_none()
    );
}

#[test]
fn measured_waveform_lags_recover_end_to_end_drift() {
    let mut current = 0.0;
    let reference: Vec<_> = noise(501, SAMPLE_RATE * 40)
        .into_iter()
        .map(|sample| {
            current = 0.992 * current + 0.008 * f64::from(sample);
            (current * 5.0) as i16
        })
        .collect();
    let delay = SAMPLE_RATE as f64 / 10.0;
    let donor: Vec<_> = (0..SAMPLE_RATE * 41)
        .map(|i| interpolate(&reference, (i as f64 - delay) / 1.002))
        .collect();
    let points: Vec<_> = [5_000u64, 20_000, 35_000]
        .into_iter()
        .map(|timestamp_ms| {
            let center = SAMPLE_RATE * timestamp_ms as usize / 1000;
            let start = center - 3 * SAMPLE_RATE;
            let stop = center + 3 * SAMPLE_RATE;
            let pad = SAMPLE_RATE * 300 / 1000;
            let peak = signal::window_lag(
                &reference[start..stop],
                &donor[start - pad..stop + pad],
                CorrelationMethod::JapaneseWaveform,
            )
            .unwrap();
            AudioOffsetSample {
                timestamp_ms,
                offset_ms: peak.delay_ms - 300.0,
            }
        })
        .collect();
    let model = fit(&points, 40_000).unwrap();
    assert!(model.drift_detected());
    assert!((model.drift_ms - 80.0).abs() < 4.0, "{points:?}");
    assert!((model.offset_ms - 100.0).abs() < 4.0, "{points:?}");
}

fn wav(path: &Path, samples: &[i16]) {
    use std::io::Write;
    let mut file = std::fs::File::create(path).unwrap();
    let mut header = b"RIFF".to_vec();
    let bytes = samples.len() as u32 * 2;
    header.extend_from_slice(&(36 + bytes).to_le_bytes());
    header.extend_from_slice(b"WAVEfmt ");
    header.extend_from_slice(&[16, 0, 0, 0, 1, 0, 1, 0]);
    header.extend_from_slice(&(SAMPLE_RATE as u32).to_le_bytes());
    header.extend_from_slice(&(SAMPLE_RATE as u32 * 2).to_le_bytes());
    header.extend_from_slice(&[2, 0, 16, 0]);
    header.extend_from_slice(b"data");
    header.extend_from_slice(&bytes.to_le_bytes());
    file.write_all(&header).unwrap();
    let samples: Vec<_> = samples
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    file.write_all(&samples).unwrap();
}

#[tokio::test]
async fn calibrates_real_media_and_writes_ten_second_stereo_samples() {
    let temp = tempfile::tempdir().unwrap();
    let path = |name| temp.path().join(name);
    let reference = path("jp.wav");
    let shifted_jp = path("shifted-jp.wav");
    let shifted_ru = path("shifted-ru.wav");
    let donor = path("donor.mka");
    let samples = noise(11, SAMPLE_RATE * 24);
    wav(&reference, &samples);
    let delay = SAMPLE_RATE / 5;
    let mut shifted = vec![0; delay];
    shifted.extend_from_slice(&samples);
    wav(&shifted_jp, &shifted);
    let mut russian = vec![0; delay];
    russian.extend((0..samples.len()).map(|i| (8000.0 * (i as f32 * 0.2).sin()) as i16));
    wav(&shifted_ru, &russian);
    let status = media::tool_command(Path::new("ffmpeg"))
        .args(["-v", "error", "-i"])
        .arg(&shifted_jp)
        .arg("-i")
        .arg(&shifted_ru)
        .args([
            "-map",
            "0:a",
            "-map",
            "1:a",
            "-metadata:s:a:0",
            "language=jpn",
            "-metadata:s:a:1",
            "language=rus",
            "-c:a",
            "pcm_s16le",
        ])
        .arg(&donor)
        .status()
        .await
        .expect("FFmpeg on PATH is required for the calibration fixture");
    assert!(status.success());

    let edl = Edl {
        segments: vec![matched(0, 24_000, &donor, 0.99)],
        ..Default::default()
    };
    let report = calibrate(
        &edl,
        &reference,
        temp.path(),
        &CalibrationOptions::default(),
    )
    .await
    .unwrap();
    assert!(
        (report.offset.global_offset_ms - 200.0).abs() < 1.0,
        "{:?}",
        report.offset
    );
    assert!(!report.drift_detected);
    assert_eq!(report.observations.len(), 3);
    assert!(
        report
            .observations
            .iter()
            .all(|point| point.method == CorrelationMethod::JapaneseWaveform)
    );
    let json: CalibrationReport =
        serde_json::from_slice(&std::fs::read(path(OFFSET_QA_FILE)).unwrap()).unwrap();
    for (parsed, measured) in json
        .offset
        .sample_points
        .iter()
        .zip(&report.offset.sample_points)
    {
        assert_eq!(parsed.timestamp_ms, measured.timestamp_ms);
        assert!((parsed.offset_ms - measured.offset_ms).abs() < 1e-9);
    }
    for filename in AB_FILES {
        let output = media::tool_command(Path::new("ffprobe"))
            .args([
                "-v",
                "error",
                "-show_entries",
                "format=duration:stream=channels",
                "-of",
                "json",
            ])
            .arg(path(filename))
            .output()
            .await
            .unwrap();
        assert!(output.status.success());
        let info: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(info["streams"][0]["channels"], 2);
        let duration: f64 = info["format"]["duration"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        assert!((9.98..10.2).contains(&duration), "{duration}");
    }
    let pcm = media::tool_command(Path::new("ffmpeg"))
        .args(["-v", "error", "-i"])
        .arg(path(AB_FILES[0]))
        .args(["-t", "1", "-f", "s16le", "pipe:1"])
        .output()
        .await
        .unwrap();
    assert!(pcm.status.success());
    let stereo: Vec<_> = pcm
        .stdout
        .chunks_exact(4)
        .map(|pair| {
            [
                f64::from(i16::from_le_bytes([pair[0], pair[1]])),
                f64::from(i16::from_le_bytes([pair[2], pair[3]])),
            ]
        })
        .collect();
    let texture = |channel: usize| {
        let differences = stereo
            .windows(2)
            .map(|pair| (pair[0][channel] - pair[1][channel]).powi(2))
            .sum::<f64>();
        let energy = stereo.iter().map(|pair| pair[channel].powi(2)).sum::<f64>();
        differences / energy
    };
    assert!(
        texture(0) > 0.5 && texture(1) < 0.15,
        "A/B channels should contain JP noise and RU tone respectively"
    );
}
