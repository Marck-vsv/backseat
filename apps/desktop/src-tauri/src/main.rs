#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod capture;
mod keys;
mod notice;
mod publish;
mod source;
mod transmission;

use std::collections::BTreeSet;
use std::str::FromStr;
use std::sync::{Mutex, MutexGuard};

use backseat_api_types::Person;
use backseat_capture::screen::gpu::{self, Size};
use backseat_capture::screen::snapshot;
use backseat_capture::sound::selection::Rules;
use backseat_capture::sound::{init_com, programs};
use serde::Serialize;
use tauri::async_runtime::spawn_blocking;
use tauri::ipc::{Channel, Response};
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};
use windows::Win32::System::Threading::{
    GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
    PROCESS_POWER_THROTTLING_STATE, ProcessPowerThrottling, SetProcessInformation,
};

use notice::Notice;
use source::Source;
use transmission::{Event, Place, Transmission};

/// On laptops with two cards, the NVIDIA driver only gives the encoder to programs that
/// export this. Without it, opening the encoder fails with 0x8000FFFF.
#[unsafe(no_mangle)]
#[used]
#[allow(non_upper_case_globals)]
pub static NvOptimusEnablement: u32 = 1;

const MAIN: &str = "main";
const PAUSE: &str = "ctrl+shift+KeyP";

/// Codes that the interface translates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    ScreenLost,
    NoEncoder,
    Unreachable,
    Encryption,
    Sound,
    Internal,
}

impl From<windows::core::Error> for Failure {
    fn from(_: windows::core::Error) -> Self {
        Self::Internal
    }
}

#[derive(Default)]
struct Current(Mutex<Option<Transmission>>);

impl Current {
    fn get(&self) -> MutexGuard<'_, Option<Transmission>> {
        self.0.lock().expect("no panic while holding the lock")
    }
}

#[derive(Serialize)]
struct Screen {
    id: String,
    width: u32,
    height: u32,
}

#[tauri::command]
fn screens() -> Result<Vec<Screen>, Failure> {
    let monitors = gpu::monitors()?.into_iter().map(|monitor| Screen {
        id: monitor.name,
        width: monitor.size.width,
        height: monitor.size.height,
    });
    Ok(monitors.collect())
}

async fn blocking<T: Send + 'static>(
    run: impl FnOnce() -> Result<T, Failure> + Send + 'static,
) -> Result<T, Failure> {
    spawn_blocking(run).await.unwrap_or(Err(Failure::Internal))
}

/// RGBA pixels, without a header.
#[tauri::command]
async fn screenshot(screen: String, width: u32, height: u32) -> Result<Response, Failure> {
    let size = Size {
        width: width.clamp(1, 1920),
        height: height.clamp(1, 1920),
    };
    let take = move || Ok(snapshot::take(&capture::monitor(&screen)?, size)?);
    blocking(take).await.map(Response::new)
}

/// Programs whose sound would go along right now.
#[tauri::command]
async fn heard_programs() -> Result<BTreeSet<String>, Failure> {
    blocking(|| {
        init_com()?;
        Ok(programs::heard(&Rules::new(std::process::id()))?)
    })
    .await
}

/// Says if the pause shortcut is available.
#[tauri::command]
async fn start_transmission(
    app: AppHandle,
    place: Place,
    people: Vec<Person>,
    source: Source,
    paused: bool,
    notice: Notice,
    events: Channel<Event>,
) -> Result<bool, Failure> {
    app.state::<Current>().get().take();
    keep_full_speed();
    let screen = source.screen.clone();
    let emit = {
        let app = app.clone();
        move |event: Event| {
            if let Event::Paused { paused } = event {
                notice::set_paused(&app, paused);
            }
            let _ = events.send(event);
        }
    };
    let transmission = Transmission::start(place, people, source, paused, emit).await?;
    *app.state::<Current>().get() = Some(transmission);
    let _ = notice::show(&app, &screen, &notice);
    let (shortcuts, shortcut) = (app.global_shortcut(), pause_shortcut());
    Ok(shortcuts.is_registered(shortcut) || shortcuts.register(shortcut).is_ok())
}

#[tauri::command]
async fn change_source(app: AppHandle, source: Source, notice: Notice) -> Result<(), Failure> {
    let screen = source.screen.clone();
    let change = match &*app.state::<Current>().get() {
        Some(transmission) => transmission.change(source),
        None => return Err(Failure::Internal),
    };
    change.await?;
    let _ = notice::show(&app, &screen, &notice);
    Ok(())
}

#[tauri::command]
fn set_people(current: State<Current>, people: Vec<Person>, resend: bool) {
    if let Some(transmission) = &*current.get() {
        transmission.set_people(people, resend);
    }
}

#[tauri::command]
fn pause_transmission(current: State<Current>, paused: bool) {
    if let Some(transmission) = &*current.get() {
        transmission.pause(Some(paused));
    }
}

#[tauri::command]
async fn stop_transmission(app: AppHandle) {
    stop(&app);
}

fn stop(app: &AppHandle) {
    app.state::<Current>().get().take();
    let _ = app.global_shortcut().unregister(pause_shortcut());
    notice::close(app);
}

fn pause_shortcut() -> Shortcut {
    Shortcut::from_str(PAUSE).expect("the shortcut is valid")
}

/// Windows slows down and gives coarse timers to apps that nobody is looking at, which is
/// what happens to this one behind a game.
fn keep_full_speed() {
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED
            | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        StateMask: 0,
    };
    unsafe {
        let _ = SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            (&raw const state).cast(),
            size_of_val(&state) as u32,
        );
    }
}

fn on_shortcut(app: &AppHandle, _: &Shortcut, event: ShortcutEvent) {
    if event.state != ShortcutState::Pressed {
        return;
    }
    let current = app.state::<Current>();
    let transmission = current.get();
    if !transmission.as_ref().is_some_and(|it| it.pause(None)) {
        // It is reconnecting, and must not come back showing what the person hid.
        let _ = app.emit_to(MAIN, "pause", ());
    }
}

fn main() {
    tauri::Builder::default()
        // It has to be the first. The link of a second instance goes to the first one.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window(MAIN) {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(on_shortcut)
                .build(),
        )
        .manage(Current::default())
        .manage(notice::Active::default())
        .invoke_handler(tauri::generate_handler![
            screens,
            screenshot,
            heard_programs,
            start_transmission,
            change_source,
            set_people,
            pause_transmission,
            stop_transmission,
        ])
        .on_page_load(|webview, page| {
            // A reloaded window knows nothing about a transmission that was going on.
            if webview.label() == MAIN && page.event() == PageLoadEvent::Started {
                let app = webview.app_handle().clone();
                tauri::async_runtime::spawn(async move { stop(&app) });
            }
        })
        .on_window_event(|window, event| match event {
            WindowEvent::Focused(focused) if window.label() == MAIN => {
                notice::main_focused(window.app_handle(), *focused);
            }
            // The notice would keep the app running.
            WindowEvent::Destroyed if window.label() == MAIN => window.app_handle().exit(0),
            _ => {}
        })
        .setup(|_app| {
            // The installer does this for whoever installs.
            #[cfg(debug_assertions)]
            tauri_plugin_deep_link::DeepLinkExt::deep_link(_app).register_all()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("could not open the window");
}
