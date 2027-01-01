//! Checks the dot of the transmission over a test window that covers the whole screen.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use backseat_capture::screen::gpu::{Monitor, Size};
use backseat_capture::screen::source::Target;
use backseat_capture::screen::window::WindowId;
use backseat_capture::screen::{indicator, snapshot};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use crate::stage::{self, Kind, Look, Stage};
use crate::windows_test::Verdict;

type Result<T> = std::result::Result<T, String>;

/// A bit more than one whole fade.
const WATCH: Duration = Duration::from_millis(3500);
/// Side of the corner that is compared, which holds the dot and the taskbar up to a scale of 300%.
const CORNER: u32 = 250;

fn failed(error: windows::core::Error) -> String {
    error.to_string()
}

fn corner(monitor: &Monitor) -> Result<Vec<u8>> {
    let Size { width, height } = monitor.size;
    let pixels = snapshot::take(monitor, monitor.size).map_err(failed)?;
    let row = |y: u32| {
        let start = ((y * width + width - CORNER) * 4) as usize;
        &pixels[start..start + CORNER as usize * 4]
    };
    Ok((height - CORNER..height).flat_map(row).copied().collect())
}

/// The biggest difference of each look at the corner from the one without the dot.
fn watch(monitor: &Monitor, clean: &[u8]) -> Result<Vec<u8>> {
    let start = Instant::now();
    let mut seen = Vec::new();
    while start.elapsed() < WATCH {
        let now = corner(monitor)?;
        let differences = now.iter().zip(clean).map(|(a, b)| a.abs_diff(*b));
        seen.push(differences.max().unwrap_or_default());
    }
    Ok(seen)
}

fn rate(stage: &Stage) -> f64 {
    let (start, drawn) = (Instant::now(), stage::drawn(stage.window.id));
    std::thread::sleep(Duration::from_secs(2));
    (stage::drawn(stage.window.id) - drawn) as f64 / start.elapsed().as_secs_f64()
}

/// Whether it is on the screen, and the window that gets a click on it.
fn clicked() -> Option<(bool, HWND)> {
    unsafe {
        let dot = FindWindowW(w!("BackseatIndicator"), None).ok()?;
        let mut area = RECT::default();
        GetWindowRect(dot, &mut area).ok()?;
        let middle = POINT {
            x: (area.left + area.right) / 2,
            y: (area.top + area.bottom) / 2,
        };
        Some((IsWindowVisible(dot).as_bool(), WindowFromPoint(middle)))
    }
}

/// Runs `check` with the dot on the screen.
fn with_dot<T>(window: WindowId, is_private: bool, check: impl FnOnce() -> Result<T>) -> Result<T> {
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let dot = scope.spawn(|| indicator::run(Target::Window(window), is_private, &stop));
        std::thread::sleep(Duration::from_millis(500));
        let result = check();
        stop.store(true, Relaxed);
        let dot = dot.join().map_err(|_| "a bolinha falhou")?;
        dot.map_err(failed)?;
        result
    })
}

pub fn run() -> Result<()> {
    let mut verdict = Verdict(true);
    let small = Stage::open(Look::plain())?;
    let monitor = small.window.id.monitor().map_err(failed)?;
    let monitor = monitor.ok_or("sem monitor")?;
    drop(small);
    let mut look = Look::of_size(monitor.size, Kind::Current);
    look.lisa = true;
    let mut stage = Stage::open(look)?;
    let (x, y) = monitor.position;
    let Size { width, height } = monitor.size;
    stage.tell(&format!("mover {x} {y} {width} {height}"));
    stage.tell("topo");
    std::thread::sleep(Duration::from_secs(1));
    let id = stage.window.id;
    let window = HWND(id.handle as *mut _);

    let clean = corner(&monitor)?;
    let still = watch(&monitor, &clean)?;
    let still = still.into_iter().max().unwrap_or_default();
    verdict.check(still <= 2, &format!("sem ela, o canto não muda ({still})"));
    let alone = rate(&stage);

    let seen = with_dot(id, false, || watch(&monitor, &clean))?;
    let (least, most) = (seen.iter().min(), seen.iter().max());
    let (least, most) = (*least.unwrap_or(&0), *most.unwrap_or(&0));
    verdict.check(
        least <= 12 && (108..=234).contains(&most),
        &format!(
            "sem a proteção, some e aparece: diferença de {least} a {most}, em {} imagens",
            seen.len()
        ),
    );

    let (seen, hit, with) = with_dot(id, true, || {
        let hit = clicked();
        Ok((watch(&monitor, &clean)?, hit, rate(&stage)))
    })?;
    let most = seen.iter().max().copied().unwrap_or_default();
    verdict.check(
        hit.is_some_and(|(is_visible, _)| is_visible) && most <= 2,
        &format!("com a proteção, está na tela e a captura não a vê ({most})"),
    );
    verdict.check(
        hit.is_some_and(|(_, below)| below == window),
        "o clique passa para a janela de baixo",
    );
    verdict.check(
        with > alone * 0.95,
        &format!("a janela continua no ritmo: {alone:.0}/s sem ela, {with:.0}/s com ela"),
    );
    verdict.check(clicked().is_none(), "some quando a transmissão acaba");
    println!("\n{}", if verdict.0 { "PASSOU" } else { "FALHOU" });
    verdict.0.then_some(()).ok_or("o teste não passou".into())
}
