//! Medição de tons na gravação.

use backseat_capture::sound::mixer::{Frame, SAMPLE_RATE};

/// Piso usado quando não há sinal, para não devolver menos infinito.
const FLOOR_DB: f64 = -140.0;

/// Nível de um tom em dBFS (amplitude 1,0 = 0 dB), no canal esquerdo.
/// Goertzel com janela de Hann, para um tom não vazar na medida do outro.
pub fn tone_level_db(frames: &[Frame], frequency: f64) -> f64 {
    if frames.is_empty() {
        return FLOOR_DB;
    }
    let step = std::f64::consts::TAU / frames.len() as f64;
    let omega = std::f64::consts::TAU * frequency / SAMPLE_RATE as f64;
    let coefficient = 2.0 * omega.cos();
    let (mut previous, mut before) = (0.0, 0.0);
    let mut window_sum = 0.0;
    for (index, frame) in frames.iter().enumerate() {
        let window = 0.5 - 0.5 * (step * index as f64).cos();
        window_sum += window;
        let current = frame[0] as f64 * window + coefficient * previous - before;
        before = previous;
        previous = current;
    }
    let power = previous * previous + before * before - coefficient * previous * before;
    let amplitude = 2.0 * power.max(0.0).sqrt() / window_sum.max(f64::MIN_POSITIVE);
    (20.0 * amplitude.log10()).max(FLOOR_DB)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tones(parts: &[(f64, f64)]) -> Vec<Frame> {
        (0..SAMPLE_RATE)
            .map(|i| {
                let time = i as f64 / SAMPLE_RATE as f64;
                let sample: f64 = parts
                    .iter()
                    .map(|(hz, amplitude)| (std::f64::consts::TAU * hz * time).sin() * amplitude)
                    .sum();
                [sample as f32; 2]
            })
            .collect()
    }

    #[test]
    fn measures_each_tone_separately() {
        let frames = tones(&[(440.0, 0.1), (660.0, 0.05), (1000.0, 0.0001)]);
        assert!((tone_level_db(&frames, 440.0) + 20.0).abs() < 0.1);
        assert!((tone_level_db(&frames, 660.0) + 26.02).abs() < 0.1);
        assert!((tone_level_db(&frames, 1000.0) + 80.0).abs() < 0.5);
    }

    #[test]
    fn missing_tone_is_far_below() {
        let frames = tones(&[(440.0, 0.1), (660.0, 0.1)]);
        assert!(tone_level_db(&frames, 1000.0) < -90.0);
        assert_eq!(tone_level_db(&[], 1000.0), FLOOR_DB);
    }
}
