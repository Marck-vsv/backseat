use std::sync::{Mutex, PoisonError};

use backseat_capture::screen::encoder::Settings;
use backseat_capture::screen::gpu::{self, Gpu, Monitor, Size};
use backseat_capture::screen::snapshot;
use backseat_capture::screen::source::Target;
use backseat_capture::screen::window::WindowId;
use backseat_capture::sound::init_com;
use backseat_capture::sound::selection::Rules;
use serde::Deserialize;

use crate::Failure;

/// What the person chose to transmit.
#[derive(Debug, Clone, Deserialize)]
pub struct Source {
    #[serde(flatten)]
    pub picture: Picture,
    pub quality: Quality,
    pub sound: Sound,
}

/// Programs go by the name of their executable.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Sound {
    All {
        without: Vec<String>,
    },
    /// Of the program that the window belongs to.
    Window,
    Program {
        program: String,
    },
    None,
}

impl Source {
    /// Nothing when friends only watch.
    pub fn sound_rules(&self) -> Result<Option<Rules>, Failure> {
        let mut rules = Rules::new(std::process::id());
        match (&self.sound, &self.picture) {
            (Sound::None, _) => return Ok(None),
            (Sound::All { without }, _) => rules.muted = without.clone(),
            (Sound::Program { program }, _) => rules.only = vec![program.clone()],
            (Sound::Window, &Picture::Window { handle, pid, .. }) => {
                let program = WindowId { handle, pid }.program();
                rules.only = vec![program.ok_or(Failure::WindowLost)?];
            }
            (Sound::Window, Picture::Screen { .. }) => return Err(Failure::Internal),
        }
        Ok(Some(rules))
    }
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
        /// The program, by the name people know.
        name: String,
    },
}

/// A picture that is there right now.
pub enum Found {
    Screen(Monitor),
    Window(WindowId),
}

/// Opening the card again for each small picture would take longer than the picture.
static CARD: Mutex<Option<Gpu>> = Mutex::new(None);

impl Picture {
    /// What it shows now, to choose by.
    pub fn take(&self, limit: Size) -> Result<(Size, Vec<u8>), Failure> {
        let id = match self.find()? {
            Found::Screen(monitor) => {
                let size = monitor.size.within(limit);
                return Ok((size, snapshot::take(&monitor, size)?));
            }
            Found::Window(id) => id,
        };
        init_com()?;
        let mut card = CARD.lock().unwrap_or_else(PoisonError::into_inner);
        let gpu = match card.take().filter(|gpu| gpu.check().is_ok()) {
            Some(gpu) => gpu,
            None => {
                let own = id.monitor()?.and_then(|monitor| monitor.adapter);
                let mut adapters = gpu::adapters()?;
                let at = adapters.iter().position(|a| Some(a.luid) == own);
                Gpu::new(&adapters.swap_remove(at.unwrap_or(0)))?
            }
        };
        let picture = snapshot::take_window(card.insert(gpu), id, limit)?;
        // Nothing comes from a minimized one.
        picture.ok_or(Failure::WindowLost)
    }

    pub fn find(&self) -> Result<Found, Failure> {
        match self {
            Self::Screen { screen, .. } => monitor(screen).map(Found::Screen),
            &Self::Window { handle, pid, .. } => {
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
        let screen =
            r#"{"screen":"DISPLAY1","number":2,"quality":"1080p30","sound":{"mode":"none"}}"#;
        assert!(matches!(read(screen), Picture::Screen { number: 2, .. }));
        let window = r#"{"handle":131400,"pid":77,"name":"Jogo","quality":"720p60","sound":{"mode":"window"}}"#;
        let window = read(window);
        assert!(matches!(window, Picture::Window { pid: 77, .. }));
        assert!(matches!(window.find(), Err(Failure::WindowLost)));
    }

    #[test]
    fn each_kind_of_sound_has_its_rules() {
        let rules = |sound: &str| {
            let json = format!(
                r#"{{"screen":"DISPLAY1","number":1,"quality":"1080p30","sound":{sound}}}"#
            );
            serde_json::from_str::<Source>(&json).unwrap().sound_rules()
        };
        assert!(rules(r#"{"mode":"none"}"#).unwrap().is_none());
        let all = rules(r#"{"mode":"all","without":["a.exe"]}"#)
            .unwrap()
            .unwrap();
        assert_eq!((all.muted, all.only), (vec!["a.exe".to_owned()], vec![]));
        let one = rules(r#"{"mode":"program","program":"b.exe"}"#)
            .unwrap()
            .unwrap();
        assert_eq!((one.muted, one.only), (vec![], vec!["b.exe".to_owned()]));
        // Never everything by mistake.
        assert!(rules(r#"{"mode":"window"}"#).is_err());
    }
}
