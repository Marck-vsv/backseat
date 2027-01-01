//! Programs with sound on this PC, by the name people know.

use std::collections::BTreeMap;
use std::path::Path;

use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{HSTRING, PWSTR, Result};

use super::process_tree::{Pid, ProcessTree};
use super::selection::{Decision, Reason, Rules, program_of, select};
use super::{OwnedHandle, processes, sessions};

/// Below it nobody hears anything.
const AUDIBLE: f32 = 0.0001;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Game,
    Browser,
    Music,
    Editor,
    Other,
}

#[derive(Debug, Clone)]
pub struct Program {
    /// Name of the executable, in lower case. What `Rules` takes.
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub playing: bool,
    /// It stays out because something excluded runs below it.
    pub blocked: bool,
}

/// The ones that can go along, in order of name. Discord, this app and the sounds of Windows
/// are not there. Needs COM on the thread.
pub fn list(rules: &Rules) -> Result<Vec<Program>> {
    let tree = processes::snapshot()?;
    let sessions = sessions::list()?.list;
    let pids = sessions.iter().map(|session| session.pid).collect();
    let decisions = select(&tree, &pids, rules);
    let mut found: BTreeMap<String, Program> = BTreeMap::new();
    for session in sessions {
        let decision = &decisions[&session.pid];
        if let Decision::Skip(
            Reason::SystemSounds
            | Reason::ProcessGone
            | Reason::Discord
            | Reason::OwnApp
            | Reason::Shell,
        ) = decision
        {
            continue;
        }
        let Some(process) = program_of(&tree, session.pid) else {
            continue;
        };
        let id = process.name.to_lowercase();
        let program = found.entry(id.clone()).or_insert_with(|| Program {
            name: name(&tree, process.pid).unwrap_or_else(|| process.name.clone()),
            kind: kind(&id, path(process.pid).as_deref()),
            id,
            playing: false,
            blocked: false,
        });
        program.playing |= session.playing && session.peak > AUDIBLE;
        program.blocked |= matches!(decision, Decision::Skip(Reason::ContainsExcluded(_)));
    }
    let mut programs: Vec<_> = found.into_values().collect();
    programs.sort_by_key(|program| program.name.to_lowercase());
    Ok(programs)
}

const BROWSERS: [&str; 11] = [
    "chrome",
    "msedge",
    "firefox",
    "opera",
    "brave",
    "vivaldi",
    "zen",
    "arc",
    "librewolf",
    "thorium",
    "chromium",
];
const MUSIC: [&str; 10] = [
    "spotify",
    "deezer",
    "tidal",
    "applemusic",
    "itunes",
    "vlc",
    "foobar2000",
    "aimp",
    "musicbee",
    "microsoft.media.player",
];
const EDITORS: [&str; 10] = [
    "code",
    "cursor",
    "devenv",
    "idea64",
    "rider64",
    "webstorm64",
    "pycharm64",
    "sublime_text",
    "zed",
    "notepad++",
];
/// Where the stores install games.
const GAME_FOLDERS: [&str; 6] = [
    r"\steamapps\common\",
    r"\epic games\",
    r"\riot games\",
    r"\xboxgames\",
    r"\gog galaxy\games\",
    r"\ubisoft game launcher\games\",
];

/// Only picks the drawing beside the name, except for browsers.
pub(super) fn kind(id: &str, path: Option<&str>) -> Kind {
    let name = id.strip_suffix(".exe").unwrap_or(id);
    let path = path.unwrap_or_default().to_lowercase();
    if BROWSERS.contains(&name) {
        Kind::Browser
    } else if MUSIC.contains(&name) {
        Kind::Music
    } else if EDITORS.contains(&name) {
        Kind::Editor
    } else if GAME_FOLDERS.iter().any(|folder| path.contains(folder)) {
        Kind::Game
    } else {
        Kind::Other
    }
}

pub(crate) fn name(tree: &ProcessTree, pid: Pid) -> Option<String> {
    friendly_name(pid).or_else(|| Some(tree.get(pid)?.name.clone()))
}

fn friendly_name(pid: Pid) -> Option<String> {
    let path = path(pid)?;
    description(&path).or_else(|| Some(Path::new(&path).file_stem()?.to_str()?.to_owned()))
}

fn path(pid: Pid) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    unsafe {
        let process = OwnedHandle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let text = PWSTR(buffer.as_mut_ptr());
        QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, text, &mut length).ok()?;
    }
    String::from_utf16(&buffer[..length as usize]).ok()
}

/// What Task Manager shows as the name of the program.
fn description(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        let mut info = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, info.as_mut_ptr().cast()).ok()?;
        let query = |name: &str| {
            let (mut value, mut length) = (std::ptr::null_mut(), 0u32);
            VerQueryValueW(
                info.as_ptr().cast(),
                &HSTRING::from(name),
                &mut value,
                &mut length,
            )
            .as_bool()
            .then(|| std::slice::from_raw_parts(value.cast::<u16>(), length as usize))
        };
        // Language and code page. The length here is in bytes.
        let language = query(r"\VarFileInfo\Translation").filter(|l| l.len() >= 4)?;
        let (language, page) = (language[0], language[1]);
        let name = query(&format!(
            r"\StringFileInfo\{language:04x}{page:04x}\FileDescription"
        ))?;
        let name = String::from_utf16_lossy(name);
        let name = name.trim_end_matches('\0').trim();
        (!name.is_empty()).then(|| name.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_programs_by_their_description() {
        let shell = r"C:\Windows\explorer.exe";
        assert!(description(shell).is_some_and(|name| name != "explorer"));
        assert!(description(r"C:\missing.exe").is_none());
        assert!(friendly_name(std::process::id()).is_some_and(|name| !name.ends_with(".exe")));
    }
}
