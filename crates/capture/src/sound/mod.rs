//! Sound of the programs allowed by the rules, mixed into one stream.

pub mod browser_tabs;
pub mod loopback;
pub mod mixer;
pub mod process_tree;
pub mod processes;
pub mod programs;
pub mod recorder;
pub mod selection;
pub mod sessions;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Media::Audio::WAVEFORMATEX;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

use mixer::{Frame, SAMPLE_RATE};

/// Starts COM on this thread. It stays on until the thread ends.
pub fn init_com() -> windows::core::Result<()> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() }
}

/// Windows clock in units of 100 ns, the same one that sound packets use.
pub fn clock_100ns() -> u64 {
    let (mut counter, mut frequency) = (0i64, 0i64);
    // They never fail since Windows XP.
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

/// 48 kHz, stereo, 32-bit float.
pub fn wave_format() -> WAVEFORMATEX {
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
