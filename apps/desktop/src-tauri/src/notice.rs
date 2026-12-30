//! The notice over the game. Friends do not see it, and clicks go through it.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use serde::Deserialize;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

use crate::{MAIN, capture};

const LABEL: &str = "notice";
/// Room for the longest text. The rest of the window is transparent.
const SIZE: (f64, f64) = (720.0, 64.0);
const TOP: f64 = 20.0;

/// Texts already translated by the window.
#[derive(Deserialize)]
pub struct Notice {
    /// Goes to the page as it is.
    query: String,
}

/// Whether there is something to show. It stays hidden while the app itself is in front.
#[derive(Default)]
pub struct Active(AtomicBool);

fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(LABEL)
}

/// Cannot run on the main thread: creating a window waits for it.
pub fn show(
    app: &AppHandle,
    screen: &str,
    notice: &Notice,
) -> Result<(), Box<dyn std::error::Error>> {
    let page = WebviewUrl::App(format!("notice.html?{}", notice.query).into());
    if let Some(old) = window(app) {
        old.destroy()?;
    }
    let mut builder = WebviewWindowBuilder::new(app, LABEL, page)
        .title("Backseat")
        .inner_size(SIZE.0, SIZE.1)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .focused(false)
        .focusable(false)
        .content_protected(true)
        .visible(false);
    // WebView2 refuses windows of the same app with different arguments.
    if let Some(args) = &app.config().app.windows[0].additional_browser_args {
        builder = builder.additional_browser_args(args);
    }
    let window = builder.build()?;
    window.set_ignore_cursor_events(true)?;
    if let Ok(monitor) = capture::monitor(screen) {
        // First inside the monitor, because the scale can be another one there.
        let (left, top) = monitor.position;
        window.set_position(PhysicalPosition::new(left, top))?;
        let scale = window.scale_factor()?;
        let left = left + (monitor.size.width as i32 - (SIZE.0 * scale) as i32) / 2;
        window.set_position(PhysicalPosition::new(left, top + (TOP * scale) as i32))?;
    }
    app.state::<Active>().0.store(true, Relaxed);
    let in_front = app
        .get_webview_window(MAIN)
        .is_some_and(|main| main.is_focused().unwrap_or(false));
    if !in_front {
        window.show()?;
    }
    Ok(())
}

pub fn set_paused(app: &AppHandle, paused: bool) {
    let _ = app.emit_to(LABEL, "paused", paused);
}

pub fn main_focused(app: &AppHandle, focused: bool) {
    if let Some(window) = window(app)
        && app.state::<Active>().0.load(Relaxed)
    {
        let _ = if focused {
            window.hide()
        } else {
            window.show()
        };
    }
}

pub fn close(app: &AppHandle) {
    app.state::<Active>().0.store(false, Relaxed);
    if let Some(window) = window(app) {
        let _ = window.destroy();
    }
}
