use backseat_capture::screen::encoder::Settings;
use backseat_capture::screen::gpu::{self, Monitor, Size};
use backseat_capture::screen::source::Target;
use backseat_capture::screen::window::WindowId;
use serde::Deserialize;

use crate::Failure;

/// What the person chose to transmit.
#[derive(Debug, Clone, Deserialize)]
pub struct Source {
    #[serde(flatten)]
    pub picture: Picture,
    pub quality: Quality,
    pub sound: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Picture {
    Screen {
        /// Name that Windows gives to the monitor.
        screen: String,
        /// The one that people see.
        number: u32,
    },
    Window {
        handle: isize,
        pid: u32,
    },
}

/// A picture that is there right now.
pub enum Found {
    Screen(Monitor),
    Window(WindowId),
}

impl Picture {
    pub fn find(&self) -> Result<Found, Failure> {
        match self {
            Self::Screen { screen, .. } => monitor(screen).map(Found::Screen),
            &Self::Window { handle, pid } => {
                let id = WindowId { handle, pid };
                let found = id.exists().then_some(Found::Window(id));
                found.ok_or(Failure::WindowLost)
            }
        }
    }
}

impl Found {
    pub fn target(&self) -> Target<'_> {
        match self {
            Self::Screen(monitor) => Target::Monitor(monitor),
            Self::Window(id) => Target::Window(*id),
        }
    }

    /// Where it is now. A window can move to another one, and the capture follows it.
    pub fn monitor(&self) -> Result<Monitor, Failure> {
        match self {
            Self::Screen(monitor) => Ok(monitor.clone()),
            Self::Window(id) => id.monitor()?.ok_or(Failure::Internal),
        }
    }
}

pub fn monitor(name: &str) -> Result<Monitor, Failure> {
    let mut monitors = gpu::monitors()?.into_iter();
    monitors
        .find(|monitor| monitor.name == name)
        .ok_or(Failure::ScreenLost)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn read(json: &str) -> Picture {
        serde_json::from_str::<Source>(json).unwrap().picture
    }

    #[test]
    fn takes_a_screen_or_a_window() {
        let screen = r#"{"screen":"DISPLAY1","number":2,"quality":"1080p30","sound":true}"#;
        assert!(matches!(read(screen), Picture::Screen { number: 2, .. }));
        let window = r#"{"handle":131400,"pid":77,"quality":"720p60","sound":false}"#;
        let window = read(window);
        assert!(matches!(window, Picture::Window { pid: 77, .. }));
        assert!(matches!(window.find(), Err(Failure::WindowLost)));
    }
}
