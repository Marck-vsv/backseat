//! Uma gravação com fim marcado, contando na tela o que entra e o que fica de fora.

use std::ops::ControlFlow;
use std::time::{Duration, Instant};

use backseat_capture::sound::mixer::{Frame, MixerStats, SAMPLE_RATE};
use backseat_capture::sound::recorder::{self, Event};
use backseat_capture::sound::selection::Rules;

use crate::report;

/// A folga do aplicativo é menor. Aqui a qualidade importa mais que o atraso.
const HOLD_BACK: Duration = Duration::from_millis(200);

pub struct Summary {
    pub errors: u32,
    pub mixer: MixerStats,
    pub lowest_gain: f32,
}

pub fn record(
    rules: &Rules,
    duration: Duration,
    log: &mut dyn FnMut(String),
    mut sink: impl FnMut(&[Frame]) -> Result<(), String>,
) -> Result<Summary, String> {
    let (start, mut errors) = (Instant::now(), 0);
    let mut observe = |event: Event| {
        let text = match event {
            Event::Decided {
                tree,
                pid,
                decision,
            } => format!(
                "{}: {}",
                report::program(tree, pid),
                report::decision(tree, decision)
            ),
            Event::Failed(error) => {
                errors += 1;
                format!("ERRO: {error}")
            }
        };
        log(format!("[{:6.1}s] {text}", start.elapsed().as_secs_f64()));
    };
    let mut missing = (duration.as_secs_f64() * SAMPLE_RATE as f64) as usize;
    let mut result = Ok(());
    let summary = recorder::record(rules, HOLD_BACK, &mut observe, |frames| {
        let frames = &frames[..frames.len().min(missing)];
        missing -= frames.len();
        result = sink(frames);
        if missing == 0 || result.is_err() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })?;
    result?;
    Ok(Summary {
        errors,
        mixer: summary.mixer,
        lowest_gain: summary.lowest_gain,
    })
}
