#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod capture;
mod keys;
mod publish;
mod source;
mod transmission;
mod update;

use std::collections::BTreeSet;
use std::str::FromStr;
use std::sync::{Mutex, MutexGuard};

use backseat_api_types::Person;
use backseat_capture::screen::gpu::{self, Size};
use backseat_capture::screen::source::draws_border;
use backseat_capture::screen::window::{self, WindowId};
use backseat_capture::sound::programs::Kind;
use backseat_capture::sound::selection::Rules;
use backseat_capture::sound::{browser_tabs, init_com, programs};
use serde::Serialize;
use tauri::async_runtime::spawn_blocking;
use tauri::ipc::{Channel, Response};
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};
use tokio::sync::RwLock;
use windows::Win32::System::Threading::{
    GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
    PROCESS_POWER_THROTTLING_STATE, ProcessPowerThrottling, SetProcessInformation,
};

use source::{Picture, Source};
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
    WindowLost,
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
struct Current {
    transmission: Mutex<Option<Transmission>>,
    /// Read while a transmission starts, and written to keep any from starting.
    starts: RwLock<()>,
}

impl Current {
    fn get(&self) -> MutexGuard<'_, Option<Transmission>> {
        self.transmission
            .lock()
            .expect("no panic while holding the lock")
    }

    /// Paused ones count too.
    fn is_transmitting(&self) -> bool {
        self.get().as_ref().is_some_and(Transmission::is_live)
    }
}

/// One that can be transmitted now.
#[derive(Serialize)]
struct Window {
    handle: isize,
    pid: u32,
    name: String,
    title: String,
    /// Executable, as the sound takes it.
    program: String,
    /// There is no picture of it until it opens again.
    minimized: bool,
    /// Each picture makes Windows draw a border around it for a moment.
    flashes: bool,
}

#[tauri::command]
fn screens() -> Result<Vec<String>, Failure> {
    let monitors = gpu::monitors()?.into_iter();
    Ok(monitors.map(|monitor| monitor.name).collect())
}

#[tauri::command]
async fn windows() -> Result<Vec<Window>, Failure> {
    blocking(|| {
        init_com()?;
        let flashes = draws_border();
        let found = window::list(&Rules::new(std::process::id()))?;
        let windows = found.into_iter().map(|window| Window {
            handle: window.id.handle,
            pid: window.id.pid,
            name: window.program,
            title: window.title,
            program: window.executable,
            minimized: window.is_minimized,
            flashes,
        });
        Ok(windows.collect())
    })
    .await
}

async fn blocking<T: Send + 'static>(
    run: impl FnOnce() -> Result<T, Failure> + Send + 'static,
) -> Result<T, Failure> {
    spawn_blocking(run).await.unwrap_or(Err(Failure::Internal))
}

/// Opens it again if it is minimized.
#[tauri::command]
async fn restore_window(handle: isize, pid: u32) -> Result<(), Failure> {
    blocking(move || {
        WindowId { handle, pid }.restore();
        Ok(())
    })
    .await
}

/// Width, height and RGBA pixels. It fits in the size that was asked for.
#[tauri::command]
async fn screenshot(picture: Picture, width: u32, height: u32) -> Result<Response, Failure> {
    let limit = Size {
        width: width.clamp(1, 1920),
        height: height.clamp(1, 1920),
    };
    blocking(move || {
        let (size, pixels) = picture.take(limit)?;
        let mut answer = Vec::with_capacity(8 + pixels.len());
        answer.extend(size.width.to_le_bytes());
        answer.extend(size.height.to_le_bytes());
        answer.extend(pixels);
        Ok(Response::new(answer))
    })
    .await
}

#[derive(Serialize)]
struct Program {
    id: String,
    name: String,
    kind: &'static str,
    playing: bool,
    blocked: bool,
}

impl From<programs::Program> for Program {
    fn from(program: programs::Program) -> Self {
        Self {
            id: program.id,
            name: program.name,
            kind: match program.kind {
                Kind::Game => "game",
                Kind::Browser => "browser",
                Kind::Music => "music",
                Kind::Editor => "editor",
                Kind::Other => "other",
            },
            playing: program.playing,
            blocked: program.blocked,
        }
    }
}

/// Programs whose sound can go along, with these left out.
#[tauri::command]
async fn list_programs(without: Vec<String>) -> Result<Vec<Program>, Failure> {
    blocking(|| {
        init_com()?;
        let mut rules = Rules::new(std::process::id());
        rules.muted = without;
        let list = programs::list(&rules)?;
        Ok(list.into_iter().map(Program::from).collect())
    })
    .await
}

/// Browsers where the voice of a Discord call would go along with the rest.
#[tauri::command]
async fn browsers_with_discord() -> Result<BTreeSet<String>, Failure> {
    blocking(|| {
        init_com()?;
        Ok(browser_tabs::with_discord()?)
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
    events: Channel<Event>,
) -> Result<bool, Failure> {
    let current = app.state::<Current>();
    let _starting = current.starts.read().await;
    current.get().take();
    keep_full_speed();
    let emit = move |event| {
        let _ = events.send(event);
    };
    let transmission = Transmission::start(place, people, source, paused, emit).await?;
    *current.get() = Some(transmission);
    let (shortcuts, shortcut) = (app.global_shortcut(), pause_shortcut());
    Ok(shortcuts.is_registered(shortcut) || shortcuts.register(shortcut).is_ok())
}

#[tauri::command]
async fn change_source(app: AppHandle, source: Source) -> Result<(), Failure> {
    let change = match &*app.state::<Current>().get() {
        Some(transmission) => transmission.change(source),
        None => return Err(Failure::Internal),
    };
    change.await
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

/// WebView2 refuses windows of the same app with different arguments.
fn browser_args(app: &AppHandle) -> &str {
    let main = &app.config().app.windows[0];
    main.additional_browser_args.as_deref().unwrap_or_default()
}

/// The first WebRTC connection looks for video hardware, which was measured at 3 to 5 seconds and
/// freezes the page that makes it. What a hidden page finds is there for the others.
fn warm_up(app: &AppHandle) -> tauri::Result<()> {
    WebviewWindowBuilder::new(app, "warm-up", WebviewUrl::App("warm-up.html".into()))
        .visible(false)
        .focused(false)
        .skip_taskbar(true)
        .additional_browser_args(browser_args(app))
        .on_page_load(|window, page| {
            if page.event() == PageLoadEvent::Finished {
                let _ = window.destroy();
            }
        })
        .build()?;
    Ok(())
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
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(on_shortcut)
                .build(),
        )
        .manage(Current::default())
        .manage(update::Downloaded::default())
        .invoke_handler(tauri::generate_handler![
            screens,
            windows,
            restore_window,
            screenshot,
            list_programs,
            browsers_with_discord,
            start_transmission,
            change_source,
            set_people,
            pause_transmission,
            stop_transmission,
            update::find_update,
            update::download_update,
            update::install_update,
        ])
        .on_page_load(|webview, page| {
            // A reloaded window knows nothing about a transmission that was going on.
            if webview.label() == MAIN && page.event() == PageLoadEvent::Started {
                let app = webview.app_handle().clone();
                tauri::async_runtime::spawn(async move { stop(&app) });
            }
        })
        .on_window_event(|window, event| {
            // The other windows would keep the app running.
            if matches!(event, WindowEvent::Destroyed) && window.label() == MAIN {
                window.app_handle().exit(0);
            }
        })
        .setup(|app| {
            // The installer does this for whoever installs.
            #[cfg(debug_assertions)]
            tauri_plugin_deep_link::DeepLinkExt::deep_link(app).register_all()?;
            warm_up(app.handle())?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("could not open the window");
}
