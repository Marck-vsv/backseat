//! From a monitor or a window to H.264, without leaving the GPU.

pub mod encoder;
pub mod gpu;
pub mod h264;
pub mod indicator;
pub mod snapshot;
pub mod source;
pub mod window;

use windows::Win32::Media::MediaFoundation::{MF_VERSION, MFSTARTUP_FULL, MFStartup};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::Result;

use gpu::{Adapter, Monitor};

/// Starts what capturing and encoding need. Call it on each thread that does either.
pub fn init() -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
        MFStartup(MF_VERSION, MFSTARTUP_FULL)
    }
}

/// Cards that encode, without repeating the one that shows up again for a virtual monitor.
pub fn encoding_adapters() -> Result<Vec<Adapter>> {
    let mut found: Vec<Adapter> = Vec::new();
    for adapter in gpu::adapters()? {
        let encodes = encoder::available(&adapter).is_ok_and(|list| !list.is_empty());
        if encodes && found.iter().all(|other| other.name != adapter.name) {
            found.push(adapter);
        }
    }
    Ok(found)
}

/// The card that drives the monitor, so that images are not copied between cards. If it does
/// not encode, any other that does.
pub fn adapter_for(monitor: &Monitor, mut adapters: Vec<Adapter>) -> Option<Adapter> {
    let own = |adapter: &Adapter| Some(adapter.luid) == monitor.adapter;
    let at = adapters.iter().position(own).unwrap_or(0);
    (at < adapters.len()).then(|| adapters.swap_remove(at))
}
