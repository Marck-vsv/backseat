use backseat_capture::screen::encoder::Settings;
use backseat_capture::screen::gpu::Size;
use serde::Deserialize;

/// What the person chose to transmit.
#[derive(Debug, Clone, Deserialize)]
pub struct Source {
    /// Name that Windows gives to the monitor.
    pub screen: String,
    /// The one that people see.
    pub number: u32,
    pub quality: Quality,
    pub sound: bool,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub enum Quality {
    #[serde(rename = "720p60")]
    Hd60,
    #[serde(rename = "1080p30")]
    FullHd30,
    #[serde(rename = "1080p60")]
    FullHd60,
}

impl Quality {
    pub fn settings(self) -> Settings {
        let (width, height, frame_rate, megabits) = match self {
            Self::Hd60 => (1280, 720, 60, 3),
            Self::FullHd30 => (1920, 1080, 30, 4),
            Self::FullHd60 => (1920, 1080, 60, 6),
        };
        Settings {
            size: Size { width, height },
            frame_rate,
            bitrate: megabits * 1_000_000,
        }
    }
}
