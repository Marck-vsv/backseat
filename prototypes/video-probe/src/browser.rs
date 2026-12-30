//! Navegador sem janela, para o autoteste.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::job::Job;
use crate::viewer::Role;

const PROGRAMS: [&str; 2] = [
    "C:/Program Files/Google/Chrome/Application/chrome.exe",
    "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
];

pub struct Browser {
    job: Option<Job>,
    /// Perfil temporário, para não tocar no da pessoa.
    profile: PathBuf,
}

impl Browser {
    pub fn open(role: Role) -> Result<Self, String> {
        let program = PROGRAMS
            .iter()
            .find(|path| Path::new(path).exists())
            .ok_or("o autoteste precisa do Chrome ou do Edge")?;
        let name = format!("video-probe-{}-{role:?}", std::process::id());
        let profile = std::env::temp_dir().join(name);
        let child = Command::new(program)
            .args([
                "--headless=new",
                "--no-first-run",
                "--no-default-browser-check",
                "--mute-audio",
                "--autoplay-policy=no-user-gesture-required",
            ])
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg(role.url())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("ao abrir o navegador: {e}"))?;
        Ok(Self {
            job: Some(Job::new(child).map_err(|e| e.to_string())?),
            profile,
        })
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        drop(self.job.take());
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.profile).is_ok() || !self.profile.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
