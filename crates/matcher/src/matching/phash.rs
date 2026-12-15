use std::sync::OnceLock;

use crate::fingerprint::{FRAME_BYTES, FRAME_WIDTH};

const SIDE: usize = 16;
const LOW: usize = 8;

/// Low-frequency 2-D DCT hash. The DC coefficient is excluded so changes
/// in average brightness do not determine any bit.
pub(super) fn phash(frame: &[u8; FRAME_BYTES]) -> u64 {
    static BASIS: OnceLock<[[f32; SIDE]; LOW]> = OnceLock::new();
    let basis = BASIS.get_or_init(|| {
        std::array::from_fn(|frequency| {
            std::array::from_fn(|sample| {
                let angle =
                    std::f32::consts::PI * (sample as f32 + 0.5) * frequency as f32 / SIDE as f32;
                angle.cos()
                    * if frequency == 0 {
                        std::f32::consts::FRAC_1_SQRT_2
                    } else {
                        1.0
                    }
            })
        })
    });
    let mut rows = [[0.0; LOW]; SIDE];
    for (y, filtered) in rows.iter_mut().enumerate() {
        let mut pixels = [0.0; SIDE];
        for (x, pixel) in pixels.iter_mut().enumerate() {
            let offset = (y * FRAME_WIDTH + x) * 2;
            *pixel = [
                offset,
                offset + 1,
                offset + FRAME_WIDTH,
                offset + FRAME_WIDTH + 1,
            ]
            .into_iter()
            .map(|i| f32::from(frame[i]))
            .sum::<f32>()
                / 4.0;
        }
        for (result, weights) in filtered.iter_mut().zip(basis) {
            *result = pixels
                .iter()
                .zip(weights)
                .map(|(pixel, weight)| pixel * weight)
                .sum();
        }
    }
    let mut low = [0.0; LOW * LOW];
    for (i, value) in low.iter_mut().enumerate().skip(1) {
        *value = rows
            .iter()
            .zip(&basis[i / LOW])
            .map(|(row, weight)| row[i % LOW] * weight)
            .sum();
    }
    let epsilon = low.iter().map(|value| value.abs()).fold(0.0, f32::max) * 1e-5;
    for value in &mut low {
        if value.abs() < epsilon {
            *value = 0.0;
        }
    }
    let mut sorted = low;
    let median = *sorted[1..].select_nth_unstable_by(31, f32::total_cmp).1;
    low[1..]
        .iter()
        .fold(0, |hash, value| (hash << 1) | u64::from(*value > median))
}
