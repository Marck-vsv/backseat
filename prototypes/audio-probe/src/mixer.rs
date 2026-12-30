//! Alinha as capturas numa linha do tempo única e soma tudo. Lógica pura.

use std::collections::{HashMap, VecDeque};

pub const SAMPLE_RATE: u32 = 48_000;
/// Um quadro estéreo.
pub type Frame = [f32; 2];
pub type SourceId = u64;

/// Diferença entre o relógio e a contagem de quadros tolerada antes de realinhar.
/// Abaixo disso é só imprecisão do carimbo de tempo, e corrigir causaria estalos.
const TOLERANCE: i64 = SAMPLE_RATE as i64 / 100;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MixerStats {
    /// Vezes em que uma captura foi realinhada pelo relógio.
    pub realignments: u64,
    /// Quadros que chegaram depois de o trecho deles já ter saído.
    pub late_frames: u64,
}

#[derive(Debug)]
struct Source {
    buffer: VecDeque<Frame>,
    /// Posição logo depois do último quadro do buffer.
    end: i64,
    started: bool,
    /// A captura só vale dentro deste intervalo.
    from: i64,
    until: i64,
}

#[derive(Debug, Default)]
pub struct Mixer {
    sources: HashMap<SourceId, Source>,
    /// Próximo quadro a sair.
    position: i64,
    stats: MixerStats,
}

impl Mixer {
    pub fn position(&self) -> i64 {
        self.position
    }

    pub fn stats(&self) -> MixerStats {
        self.stats
    }

    pub fn add_source(&mut self, id: SourceId, from: i64) {
        let source = Source {
            buffer: VecDeque::new(),
            end: from,
            started: false,
            from,
            until: i64::MAX,
        };
        self.sources.insert(id, source);
    }

    /// Encerra a captura em `at` e descarta o que já tinha chegado depois disso.
    pub fn end_source(&mut self, id: SourceId, at: i64) {
        if let Some(source) = self.sources.get_mut(&id) {
            source.until = source.until.min(at);
            let excess = (source.end - source.until).clamp(0, source.buffer.len() as i64);
            source
                .buffer
                .truncate(source.buffer.len() - excess as usize);
            source.end -= excess;
        }
    }

    /// `at` é a posição do primeiro quadro segundo o relógio. Sem ela, emenda no anterior.
    pub fn push(&mut self, id: SourceId, at: Option<i64>, frames: &[Frame]) {
        let Some(source) = self.sources.get_mut(&id) else {
            return;
        };
        let at = at.unwrap_or(source.end);
        let mut start = at;
        if source.started {
            if (at - source.end).abs() <= TOLERANCE {
                start = source.end;
            } else {
                self.stats.realignments += 1;
            }
        }
        source.started = true;

        // Quadros sobrepostos ao que já temos são descartados, nunca somados.
        let first = start.max(source.end).max(source.from);
        let last = (start + frames.len() as i64).min(source.until);
        let on_time = first.max(self.position);
        self.stats.late_frames += (on_time.min(last) - first).max(0) as u64;
        if on_time >= last {
            return;
        }
        if source.buffer.is_empty() {
            source.end = on_time;
        }
        for _ in source.end..on_time {
            source.buffer.push_back([0.0; 2]);
        }
        let range = (on_time - start) as usize..(last - start) as usize;
        source.buffer.extend(&frames[range]);
        source.end = last;
    }

    /// Entrega a soma até `until`. Quem não mandou som nesse trecho conta como silêncio.
    pub fn drain_until(&mut self, until: i64) -> Vec<Frame> {
        let length = (until - self.position).max(0) as usize;
        let mut output = vec![[0.0f32; 2]; length];
        for source in self.sources.values_mut() {
            let start = source.end - source.buffer.len() as i64;
            let offset = (start - self.position).max(0) as usize;
            let count = source.buffer.len().min(length.saturating_sub(offset));
            for (out, frame) in output[offset.min(length)..]
                .iter_mut()
                .zip(source.buffer.drain(..count))
            {
                out[0] += frame[0];
                out[1] += frame[1];
            }
        }
        self.position += length as i64;
        let position = self.position;
        self.sources.retain(|_, source| source.until > position);
        output
    }
}

/// Limitador de pico com antecipação: baixa o ganho antes do pico chegar, sem cortar a onda.
#[derive(Debug)]
pub struct Limiter {
    delay: VecDeque<Frame>,
    /// Ganho exigido por cada quadro na janela, em ordem crescente (mínimo na frente).
    window: VecDeque<(u64, f32)>,
    envelope: f32,
    smoothing: VecDeque<f32>,
    smoothing_sum: f64,
    count: u64,
    /// Menor ganho aplicado até agora. 1,0 quer dizer que o limitador não agiu.
    pub lowest_gain: f32,
}

impl Limiter {
    pub const CEILING: f32 = 0.98;
    /// 5 ms de antecipação.
    pub const LOOKAHEAD: usize = SAMPLE_RATE as usize / 200;
    /// Recupera o ganho em cerca de 100 ms.
    const RELEASE: f32 = 1.0 / (0.1 * SAMPLE_RATE as f32);

    pub fn new() -> Self {
        Self {
            delay: VecDeque::from(vec![[0.0; 2]; Self::LOOKAHEAD - 1]),
            window: VecDeque::new(),
            envelope: 1.0,
            smoothing: VecDeque::from(vec![1.0; Self::LOOKAHEAD]),
            smoothing_sum: Self::LOOKAHEAD as f64,
            count: 0,
            lowest_gain: 1.0,
        }
    }

    /// A saída tem o mesmo tamanho da entrada, atrasada em `LOOKAHEAD - 1` quadros.
    pub fn process(&mut self, frames: &mut [Frame]) {
        for frame in frames {
            let peak = frame[0].abs().max(frame[1].abs());
            let needed = if peak > Self::CEILING {
                Self::CEILING / peak
            } else {
                1.0
            };
            while self.window.back().is_some_and(|&(_, gain)| gain >= needed) {
                self.window.pop_back();
            }
            self.window.push_back((self.count, needed));
            if self.window[0].0 + (Self::LOOKAHEAD as u64) <= self.count {
                self.window.pop_front();
            }
            self.count += 1;

            let recovered = self.envelope + (1.0 - self.envelope) * Self::RELEASE;
            self.envelope = recovered.min(self.window[0].1);
            self.smoothing.push_back(self.envelope);
            self.smoothing_sum += self.envelope as f64;
            self.smoothing_sum -= self.smoothing.pop_front().unwrap_or(1.0) as f64;
            let gain = ((self.smoothing_sum / Self::LOOKAHEAD as f64) as f32).min(1.0);
            self.lowest_gain = self.lowest_gain.min(gain);

            self.delay.push_back(*frame);
            let delayed = self.delay.pop_front().unwrap_or_default();
            *frame = delayed.map(|s| (s * gain).clamp(-Self::CEILING, Self::CEILING));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn constant(value: f32, count: usize) -> Vec<Frame> {
        vec![[value, -value]; count]
    }

    fn left(frames: &[Frame]) -> Vec<f32> {
        frames.iter().map(|f| f[0]).collect()
    }

    #[test]
    fn sums_sources_at_their_own_positions() {
        let mut mixer = Mixer::default();
        mixer.add_source(1, 0);
        mixer.add_source(2, 0);
        mixer.push(1, Some(0), &constant(0.25, 4));
        mixer.push(2, Some(2), &constant(0.5, 4));
        let output = mixer.drain_until(7);
        assert_eq!(left(&output), [0.25, 0.25, 0.75, 0.75, 0.5, 0.5, 0.0]);
        assert_eq!(output[2][1], -0.75);
    }

    #[test]
    fn silence_when_there_are_no_sources() {
        assert_eq!(left(&Mixer::default().drain_until(3)), [0.0; 3]);
    }

    #[test]
    fn small_clock_jitter_does_not_open_gaps() {
        let mut mixer = Mixer::default();
        mixer.add_source(1, 0);
        for (index, jitter) in [0, 3, -3, 100, -100].into_iter().enumerate() {
            mixer.push(1, Some(index as i64 * 480 + jitter), &constant(0.5, 480));
        }
        assert!(left(&mixer.drain_until(2400)).iter().all(|&s| s == 0.5));
        assert_eq!(mixer.stats(), MixerStats::default());
    }

    #[test]
    fn a_real_gap_becomes_silence_and_keeps_alignment() {
        let mut mixer = Mixer::default();
        mixer.add_source(1, 0);
        mixer.push(1, Some(0), &constant(0.5, 480));
        mixer.push(1, Some(4800), &constant(0.5, 480));
        let output = left(&mixer.drain_until(5280));
        assert!(output[480..4800].iter().all(|&s| s == 0.0));
        assert!(output[4800..].iter().all(|&s| s == 0.5));
        assert_eq!(mixer.stats().realignments, 1);
    }

    #[test]
    fn overlapping_packets_are_not_summed_twice() {
        let mut mixer = Mixer::default();
        mixer.add_source(1, 0);
        mixer.push(1, Some(0), &constant(0.5, 2000));
        mixer.push(1, Some(1000), &constant(0.5, 2000));
        assert!(left(&mixer.drain_until(3000)).iter().all(|&s| s == 0.5));
    }

    #[test]
    fn late_frames_are_dropped_and_counted() {
        let mut mixer = Mixer::default();
        mixer.add_source(1, 0);
        mixer.drain_until(100);
        mixer.push(1, Some(40), &constant(0.5, 100));
        assert_eq!(mixer.stats().late_frames, 60);
        assert_eq!(left(&mixer.drain_until(141)).len(), 41);
        assert_eq!(mixer.position(), 141);
    }

    #[test]
    fn handover_from_child_to_parent_has_no_gap_or_overlap() {
        let mut mixer = Mixer::default();
        mixer.add_source(1, 0);
        mixer.push(1, Some(0), &constant(0.5, 800));
        mixer.end_source(1, 1000);
        mixer.add_source(2, 1000);
        mixer.push(1, Some(800), &constant(0.5, 800));
        mixer.push(2, Some(700), &constant(0.5, 900));
        assert!(left(&mixer.drain_until(1600)).iter().all(|&s| s == 0.5));
    }

    #[test]
    fn ending_a_source_discards_what_was_waiting() {
        let mut mixer = Mixer::default();
        mixer.add_source(1, 0);
        mixer.push(1, Some(0), &constant(0.5, 1000));
        mixer.drain_until(400);
        mixer.end_source(1, mixer.position());
        mixer.push(1, Some(1000), &constant(0.5, 100));
        assert!(left(&mixer.drain_until(1100)).iter().all(|&s| s == 0.0));
    }

    #[test]
    fn limiter_is_transparent_below_the_ceiling() {
        let input: Vec<Frame> = (0..2000)
            .map(|i| [(i as f32 * 0.05).sin() * 0.9; 2])
            .collect();
        let mut output = input.clone();
        let mut limiter = Limiter::new();
        limiter.process(&mut output);
        let delay = Limiter::LOOKAHEAD - 1;
        assert_eq!(output[delay..], input[..input.len() - delay]);
        assert_eq!(limiter.lowest_gain, 1.0);
    }

    #[test]
    fn limiter_holds_peaks_without_clipping_the_wave() {
        // Três programas no máximo ao mesmo tempo.
        let mut frames: Vec<Frame> = (0..48_000)
            .map(|i| [(i as f32 * 0.05).sin() * 3.0; 2])
            .collect();
        Limiter::new().process(&mut frames);
        assert!(frames.iter().all(|f| f[0].abs() <= Limiter::CEILING));
        // Onda cortada teria muitos quadros seguidos colados no teto.
        let stuck = frames
            .windows(2)
            .filter(|w| w[0][0].abs() >= Limiter::CEILING && w[1][0].abs() >= Limiter::CEILING)
            .count();
        assert!(stuck < 48, "{stuck} quadros cortados");
    }

    #[test]
    fn limiter_recovers_after_a_peak() {
        let mut frames = constant(0.5, 48_000);
        frames[100] = [4.0, 4.0];
        let mut limiter = Limiter::new();
        limiter.process(&mut frames);
        assert!(limiter.lowest_gain < 0.3);
        assert!((frames[47_999][0] - 0.5).abs() < 0.001);
    }
}
