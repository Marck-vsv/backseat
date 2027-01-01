//! Windows that can be transmitted, and how they are doing.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWINDOWATTRIBUTE, DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Result};

use super::gpu::{Monitor, Size, monitors};
use crate::sound::process_tree::{Pid, Process, ProcessTree};
use crate::sound::selection::{Rules, stays_out};
use crate::sound::{processes, programs};

const RESTORE: Duration = Duration::from_secs(1);
const STORE_FRAME: &str = "applicationframehost.exe";

/// Windows reuses handles. The process tells if it is still the window that was chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowId {
    pub handle: isize,
    pub pid: Pid,
}

#[derive(Debug, Clone)]
pub struct Window {
    pub id: WindowId,
    pub title: String,
    /// The program, by the name people know.
    pub program: String,
    /// Its executable, as `Rules` takes it.
    pub executable: String,
    pub size: Size,
    pub is_minimized: bool,
}

impl WindowId {
    pub(super) fn hwnd(self) -> HWND {
        HWND(self.handle as *mut _)
    }

    pub fn exists(self) -> bool {
        owner(self.hwnd()) == Some(self.pid)
    }

    /// Minimized, or hidden by the program. No image comes from it then, unlike from one that is
    /// covered or cloaked.
    pub fn is_hidden(self) -> bool {
        let window = self.hwnd();
        unsafe { IsIconic(window).as_bool() || !IsWindowVisible(window).as_bool() }
    }

    /// Opens a minimized one again, and waits a bit for that.
    pub fn restore(self) {
        let window = self.hwnd();
        let is_minimized = || self.exists() && unsafe { IsIconic(window) }.as_bool();
        if !is_minimized() {
            return;
        }
        // It does not wait for a program that stopped answering.
        let _ = unsafe { ShowWindowAsync(window, SW_RESTORE) };
        let start = Instant::now();
        while is_minimized() && start.elapsed() < RESTORE {
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Executable of the program that it shows, as `Rules` takes it.
    pub fn program(self) -> Option<String> {
        let tree = processes::snapshot().ok()?;
        let process = tree.get(shown_by(&tree, self.hwnd(), self.pid))?;
        Some(process.name.to_lowercase())
    }

    /// Where most of it is.
    pub fn monitor(self) -> Result<Option<Monitor>> {
        let handle = unsafe { MonitorFromWindow(self.hwnd(), MONITOR_DEFAULTTONEAREST) };
        let mut monitors = monitors()?.into_iter();
        Ok(monitors.find(|monitor| monitor.handle == handle))
    }
}

fn owner(window: HWND) -> Option<Pid> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

/// Windows frames store apps with a window of its own, and the app is inside it.
fn shown_by(tree: &ProcessTree, window: HWND, pid: Pid) -> Pid {
    let is_frame = |process: &Process| process.name.eq_ignore_ascii_case(STORE_FRAME);
    if !tree.get(pid).is_some_and(is_frame) {
        return pid;
    }
    let mut inside: Vec<HWND> = Vec::new();
    let found = LPARAM(&raw mut inside as isize);
    let _ = unsafe { EnumChildWindows(Some(window), Some(collect), found) };
    let mut pids = inside.into_iter().filter_map(owner);
    pids.find(|&other| other != pid).unwrap_or(pid)
}

fn attribute<T: Default>(window: HWND, which: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut value = T::default();
    let size = size_of::<T>() as u32;
    unsafe { DwmGetWindowAttribute(window, which, (&raw mut value).cast(), size) }.ok()?;
    Some(value)
}

/// Store apps in the background and other virtual desktops are "visible", but not shown.
fn is_cloaked(window: HWND) -> bool {
    attribute::<u32>(window, DWMWA_CLOAKED).is_some_and(|reasons| reasons != 0)
}

/// Every top window that is shown, minimized ones too, and whose it is.
pub(crate) fn all_shown() -> Result<Vec<(HWND, Pid)>> {
    let mut handles: Vec<HWND> = Vec::new();
    unsafe { EnumWindows(Some(collect), LPARAM(&raw mut handles as isize))? };
    let shown = |window: &HWND| unsafe { IsWindowVisible(*window) }.as_bool();
    let handles = handles.into_iter().filter(shown);
    Ok(handles
        .filter_map(|window| Some((window, owner(window)?)))
        .collect())
}

/// The ones that the taskbar shows, from front to back, minimized ones too. What `rules` keeps
/// out of the sound is left out.
pub fn list(rules: &Rules) -> Result<Vec<Window>> {
    let mut shown = all_shown()?;
    shown.retain(|&(window, _)| is_for_people(window));
    let tree = processes::snapshot()?;
    let found = shown.into_iter().filter_map(|(window, pid)| {
        let program = shown_by(&tree, window, pid);
        if stays_out(&tree, rules, program) {
            return None;
        }
        let title = title(window)?;
        let area: RECT = attribute(window, DWMWA_EXTENDED_FRAME_BOUNDS)?;
        Some(Window {
            id: WindowId {
                handle: window.0 as isize,
                pid,
            },
            title,
            program: programs::name(&tree, program)?,
            executable: tree.get(program)?.name.to_lowercase(),
            size: Size {
                width: (area.right - area.left).max(0) as u32,
                height: (area.bottom - area.top).max(0) as u32,
            },
            is_minimized: unsafe { IsIconic(window) }.as_bool(),
        })
    });
    Ok(found
        .filter(|window| window.size.width > 0 && window.size.height > 0)
        .collect())
}

unsafe extern "system" fn collect(window: HWND, found: LPARAM) -> BOOL {
    unsafe { (*(found.0 as *mut Vec<HWND>)).push(window) };
    true.into()
}

fn is_for_people(window: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(window).as_bool() || window == GetShellWindow() || is_cloaked(window) {
            return false;
        }
        let style = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32);
        let is_secondary = GetWindow(window, GW_OWNER).is_ok()
            || style.contains(WS_EX_TOOLWINDOW)
            || style.contains(WS_EX_NOACTIVATE);
        // Overlays that let the mouse through are not something to choose.
        if style.contains(WS_EX_TRANSPARENT) || (is_secondary && !style.contains(WS_EX_APPWINDOW)) {
            return false;
        }
        // The program asked Windows to keep it out of captures: it would be all black.
        let mut affinity = 0;
        GetWindowDisplayAffinity(window, &mut affinity).is_err() || affinity == WDA_NONE.0
    }
}

fn title(window: HWND) -> Option<String> {
    let mut buffer = [0u16; 512];
    let length = unsafe { GetWindowTextW(window, &mut buffer) };
    let title = String::from_utf16_lossy(&buffer[..length as usize]);
    let title = title.trim();
    (!title.is_empty()).then(|| title.to_owned())
}
