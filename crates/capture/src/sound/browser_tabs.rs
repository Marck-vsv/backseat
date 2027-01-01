//! Finds Discord open in a browser, where its voice cannot be told apart from the other tabs.

use std::collections::{BTreeSet, HashMap};

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Accessibility::*;
use windows::core::Result;

use super::process_tree::Pid;
use super::processes;
use super::programs::{Kind, kind};
use crate::screen::window;

/// The bar of tabs is well above this, in every browser.
const MAX_DEPTH: u32 = 16;

/// Ids of the browsers with Discord in any tab, also one in the background. Only the name of
/// each tab is read, never the pages. Needs COM on the thread.
pub fn with_discord() -> Result<BTreeSet<String>> {
    let tree = processes::snapshot()?;
    let mut browsers: HashMap<Pid, String> = HashMap::new();
    for process in tree.iter() {
        let id = process.name.to_lowercase();
        if kind(&id, None) == Kind::Browser {
            browsers.insert(process.pid, id);
        }
    }
    let mut found = BTreeSet::new();
    if browsers.is_empty() {
        return Ok(found);
    }
    let tabs = Tabs::new()?;
    for (handle, pid) in window::all_shown()? {
        let Some(id) = browsers.get(&pid).filter(|&id| !found.contains(id)) else {
            continue;
        };
        // A window can close while it is being read.
        if tabs.any_in(handle, is_discord).unwrap_or(false) {
            found.insert(id.clone());
        }
    }
    Ok(found)
}

/// The app names its pages "Discord | #room | Server", with the unread ones before it.
fn is_discord(title: &str) -> bool {
    let title = title.trim_start_matches(|c: char| !c.is_alphabetic());
    title
        .strip_prefix("Discord")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(" |"))
}

struct Tabs {
    automation: IUIAutomation,
    wanted: IUIAutomationCacheRequest,
    every: IUIAutomationCondition,
}

impl Tabs {
    fn new() -> Result<Self> {
        unsafe {
            let automation: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let wanted = automation.CreateCacheRequest()?;
            wanted.AddProperty(UIA_ControlTypePropertyId)?;
            wanted.AddProperty(UIA_NamePropertyId)?;
            let every = automation.ControlViewCondition()?;
            Ok(Self {
                automation,
                wanted,
                every,
            })
        }
    }

    fn any_in(&self, window: HWND, matches: fn(&str) -> bool) -> Result<bool> {
        let root = unsafe { self.automation.ElementFromHandle(window)? };
        self.search(&root, matches, 0)
    }

    /// Does not enter pages: they are large, and not what is being looked for.
    fn search(
        &self,
        parent: &IUIAutomationElement,
        matches: fn(&str) -> bool,
        depth: u32,
    ) -> Result<bool> {
        if depth > MAX_DEPTH {
            return Ok(false);
        }
        unsafe {
            let children =
                parent.FindAllBuildCache(TreeScope_Children, &self.every, &self.wanted)?;
            for index in 0..children.Length()? {
                let child = children.GetElement(index)?;
                let kind = child.CachedControlType()?;
                if kind == UIA_TabItemControlTypeId {
                    if matches(&String::from_utf16_lossy(&child.CachedName()?)) {
                        return Ok(true);
                    }
                } else if kind != UIA_DocumentControlTypeId
                    && self.search(&child, matches, depth + 1)?
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_pages_of_the_discord_app() {
        for title in [
            "Discord",
            "Discord | Amigos",
            "(3) Discord | #geral | Amigos do jogo",
            "• Discord | @ana",
        ] {
            assert!(is_discord(title), "{title}");
        }
        for title in [
            "Discord.js Guide",
            "Discord - Group Chat That's All Fun & Games",
            "Como usar o Discord | Blog",
            "",
        ] {
            assert!(!is_discord(title), "{title}");
        }
    }
}
