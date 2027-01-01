//! Which programs would be heard right now, by the name people know.

use std::collections::BTreeSet;
use std::path::Path;

use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{HSTRING, PWSTR, Result};

use super::process_tree::{Pid, ProcessTree};
use super::selection::{Decision, Rules, select};
use super::{OwnedHandle, processes, sessions};

/// Needs COM on the thread.
pub fn heard(rules: &Rules) -> Result<BTreeSet<String>> {
    let tree = processes::snapshot()?;
    let pids = sessions::list()?.list.iter().map(|s| s.pid).collect();
    let decisions = select(&tree, &pids, rules);
    let heard = decisions
        .iter()
        .filter(|(_, decision)| !matches!(decision, Decision::Skip(_)));
    Ok(heard.filter_map(|(&pid, _)| name(&tree, pid)).collect())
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
