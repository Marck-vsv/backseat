//! Toca um tom puro na saída padrão. Só o autoteste usa.

use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};

use backseat_capture::sound::mixer::{Frame, SAMPLE_RATE};
use backseat_capture::sound::wave_format;

/// Baixo o bastante para não incomodar e longe do limitador (-30 dBFS).
pub const AMPLITUDE: f32 = 0.0316;

/// Exige o COM ligado na thread.
pub fn play(frequency: f64, duration: Duration, amplitude: f32) -> windows::core::Result<()> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            1_000_000,
            0,
            &wave_format(),
            None,
        )?;
        let writer: IAudioRenderClient = client.GetService()?;
        let capacity = client.GetBufferSize()?;
        client.Start()?;
        let started = Instant::now();
        let mut position = 0u64;
        while started.elapsed() < duration {
            let free = capacity - client.GetCurrentPadding()?;
            if free > 0 {
                let data = writer.GetBuffer(free)?.cast::<Frame>();
                for index in 0..free as usize {
                    let time = position as f64 / SAMPLE_RATE as f64;
                    let sample = (std::f64::consts::TAU * frequency * time).sin() as f32;
                    data.add(index).write([sample * amplitude; 2]);
                    position += 1;
                }
                writer.ReleaseBuffer(free, 0)?;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        client.Stop()
    }
}
