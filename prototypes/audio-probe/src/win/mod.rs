//! Tudo que fala com o Windows.

pub mod job;
pub mod loopback;
pub mod processes;
pub mod sessions;
pub mod tone;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Media::Audio::WAVEFORMATEX;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

use crate::mixer::{Frame, SAMPLE_RATE};

/// Liga o COM nesta thread. Fica ligado até a thread acabar.
pub fn init_com() -> windows::core::Result<()> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() }
}

/// Relógio do Windows em unidades de 100 ns, o mesmo dos pacotes de som.
pub fn clock_100ns() -> u64 {
    let (mut counter, mut frequency) = (0i64, 0i64);
    // Não falham desde o Windows XP.
    unsafe {
        let _ = QueryPerformanceCounter(&mut counter);
        let _ = QueryPerformanceFrequency(&mut frequency);
    }
    (counter as i128 * 10_000_000 / frequency.max(1) as i128) as u64
}

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// 48 kHz, estéreo, float de 32 bits.
fn wave_format() -> WAVEFORMATEX {
    const IEEE_FLOAT: u16 = 3;
    let block = size_of::<Frame>() as u16;
    WAVEFORMATEX {
        wFormatTag: IEEE_FLOAT,
        nChannels: 2,
        nSamplesPerSec: SAMPLE_RATE,
        nAvgBytesPerSec: SAMPLE_RATE * block as u32,
        nBlockAlign: block,
        wBitsPerSample: 32,
        cbSize: 0,
    }
}
