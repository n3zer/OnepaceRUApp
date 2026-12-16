use rustfft::{FftPlanner, num_complex::Complex};

pub(super) const SAMPLE_RATE: usize = 16_000;
const ENVELOPE_HOP: usize = SAMPLE_RATE / 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CorrelationMethod {
    JapaneseWaveform,
    RussianEnvelope,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Peak {
    pub delay_ms: f64,
    pub score: f64,
}

pub(super) fn window_lag(
    reference: &[i16],
    donor: &[i16],
    method: CorrelationMethod,
) -> Option<Peak> {
    window_lag_with(reference, donor, method, false)
}

pub(super) fn voiceover_window_lag(reference: &[i16], donor: &[i16]) -> Option<Peak> {
    window_lag_with(reference, donor, CorrelationMethod::JapaneseWaveform, true)
}

fn window_lag_with(
    reference: &[i16],
    donor: &[i16],
    method: CorrelationMethod,
    voiceover: bool,
) -> Option<Peak> {
    lag_with(reference, donor, method, voiceover).or_else(|| {
        let length = SAMPLE_RATE * 5 / 4;
        if method != CorrelationMethod::JapaneseWaveform || reference.len() <= length {
            return None;
        }
        // Use a shorter centered probe when drift smears the full-window peak.
        // Removing the same prefix from both signals preserves the lag origin.
        let prefix = (reference.len() - length) / 2;
        let suffix = reference.len() - prefix - length;
        let donor = donor.get(prefix..donor.len().checked_sub(suffix)?)?;
        lag_with(&reference[prefix..prefix + length], donor, method, voiceover)
    })
}

/// Finds the donor-window position of the start of the reference window.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn lag(reference: &[i16], donor: &[i16], method: CorrelationMethod) -> Option<Peak> {
    lag_with(reference, donor, method, false)
}

fn lag_with(
    reference: &[i16],
    donor: &[i16],
    method: CorrelationMethod,
    voiceover: bool,
) -> Option<Peak> {
    let (reference, donor, step, min_score, prominence) = match method {
        CorrelationMethod::JapaneseWaveform => {
            (waveform(reference), waveform(donor), 1, 0.38, 0.06)
        }
        CorrelationMethod::RussianEnvelope => (
            envelope(reference),
            envelope(donor),
            ENVELOPE_HOP,
            0.44,
            0.045,
        ),
    };
    // Keep full overlaps and reject short or silent windows.
    let n = reference.len();
    if n < SAMPLE_RATE / step || donor.len() < n {
        return None;
    }
    let mean = reference.iter().map(|&v| f64::from(v)).sum::<f64>() / n as f64;
    let reference: Vec<_> = reference.into_iter().map(|v| v - mean as f32).collect();
    let power = reference.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>();
    if power < n as f64 * 1e-7 {
        return None;
    }

    let mut sum = Vec::with_capacity(donor.len() + 1);
    let mut squares = Vec::with_capacity(donor.len() + 1);
    sum.push(0.0);
    squares.push(0.0);
    for &value in &donor {
        let value = f64::from(value);
        sum.push(sum.last().unwrap() + value);
        squares.push(squares.last().unwrap() + value * value);
    }
    let size = (n + donor.len() - 1).next_power_of_two();
    let mut left = vec![Complex::default(); size];
    let mut right = vec![Complex::default(); size];
    for (out, &value) in left.iter_mut().zip(reference.iter().rev()) {
        out.re = value;
    }
    for (out, &value) in right.iter_mut().zip(&donor) {
        out.re = value;
    }
    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(size);
    fft.process(&mut left);
    fft.process(&mut right);
    for (out, value) in left.iter_mut().zip(right) {
        *out *= value;
    }
    planner.plan_fft_inverse(size).process(&mut left);

    let scores: Vec<f64> = (0..=donor.len() - n)
        .map(|i| {
            let total = sum[i + n] - sum[i];
            let variance = squares[i + n] - squares[i] - total * total / n as f64;
            if variance < n as f64 * 1e-7 {
                return 0.0;
            }
            let score = f64::from(left[i + n - 1].re) / (size as f64 * (power * variance).sqrt());
            match method {
                CorrelationMethod::JapaneseWaveform => score.abs().min(1.0),
                CorrelationMethod::RussianEnvelope => score.clamp(0.0, 1.0),
            }
        })
        .collect();
    let (index, &best) = scores
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))?;
    let guard = (SAMPLE_RATE / step / 14).max(1);
    let runner_up = scores
        .iter()
        .enumerate()
        .filter(|(i, _)| i.abs_diff(index) > guard)
        .map(|(_, score)| *score)
        .fold(0.0, f64::max);
    let standard_match = best >= min_score && best - runner_up >= prominence;
    // Voice-over tracks keep attenuated Japanese audio under Russian speech,
    // giving a lower absolute correlation that still spikes sharply above noise.
    let voiceover_match =
        voiceover && best >= 0.08 && best - runner_up >= 0.05 && best >= runner_up * 3.0;
    if !standard_match && !voiceover_match {
        return None;
    }
    let adjustment = if index > 0 && index + 1 < scores.len() {
        let (a, b) = (scores[index - 1], scores[index + 1]);
        let curve = a - 2.0 * best + b;
        if curve < -1e-9 {
            (0.5 * (a - b) / curve).clamp(-0.5, 0.5)
        } else {
            0.0
        }
    } else {
        0.0
    };
    Some(Peak {
        delay_ms: (index as f64 + adjustment) * step as f64 * 1000.0 / SAMPLE_RATE as f64,
        score: best,
    })
}

fn waveform(samples: &[i16]) -> Vec<f32> {
    let mut previous = 0.0;
    samples
        .iter()
        .map(|&value| {
            let value = f32::from(value) / 32768.0;
            let filtered = value - 0.85 * previous;
            previous = value;
            filtered
        })
        .collect()
}

fn envelope(samples: &[i16]) -> Vec<f32> {
    // 20 ms RMS with 5 ms hops suppresses voice pitch and retains dynamics.
    samples
        .windows(4 * ENVELOPE_HOP)
        .step_by(ENVELOPE_HOP)
        .map(|window| {
            let energy = window
                .iter()
                .map(|&sample| (f32::from(sample) / 32768.0).powi(2))
                .sum::<f32>();
            (20.0 * (energy / window.len() as f32).sqrt()).ln_1p()
        })
        .collect()
}
