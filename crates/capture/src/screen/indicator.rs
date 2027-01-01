//! A small dot over the screen that is being transmitted, which fades in and out.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Error, Result, w};

use super::source::Target;

/// Both for a screen at 100%.
const DIAMETER: f32 = 10.0;
const MARGIN: f32 = 16.0;
/// Red, like "live" in the rooms.
const COLOR: [f32; 3] = [229.0, 57.0, 53.0];
const MAX_OPACITY: f32 = 0.9;
const PERIOD: Duration = Duration::from_secs(3);
/// Slow enough to cost nothing, and still smooth for something this small.
const STEP: Duration = Duration::from_millis(50);
const FOLLOW: Duration = Duration::from_secs(1);

/// Shows it until `stop`. Clicks go through it, and it hides while this app is in front, which
/// already says that it is transmitting. Without `is_private`, friends see it too: only for tests.
pub fn run(target: Target, is_private: bool, stop: &AtomicBool) -> Result<()> {
    let window = Window::new()?;
    if is_private {
        unsafe { SetWindowDisplayAffinity(window.0, WDA_EXCLUDEFROMCAPTURE)? };
    }
    let is_still = !animations_on();
    let start = Instant::now();
    let mut followed: Option<Instant> = None;
    let mut dot: Option<(Dot, POINT)> = None;
    while !stop.load(Relaxed) {
        window.answer_messages();
        if followed.is_none_or(|at| at.elapsed() >= FOLLOW) {
            followed = Some(Instant::now());
            dot = match corner(target).filter(|_| !is_in_front()) {
                Some(corner) => Some(window.place(corner, dot.take())?),
                None => {
                    let _ = unsafe { ShowWindow(window.0, SW_HIDE) };
                    None
                }
            };
        }
        if let Some((dot, at)) = &dot {
            let turn = start.elapsed().as_secs_f32() / PERIOD.as_secs_f32();
            let wave = 0.5 - 0.5 * (turn * std::f32::consts::TAU).cos();
            let opacity = MAX_OPACITY * if is_still { 1.0 } else { wave };
            dot.show(window.0, *at, opacity)?;
        }
        std::thread::sleep(STEP);
    }
    Ok(())
}

/// The bottom right one of the monitor, which a window can change. Above the taskbar, unless
/// something like a game covers the whole monitor.
fn corner(target: Target) -> Option<POINT> {
    let monitor = match target {
        Target::Monitor(monitor) => monitor.handle,
        Target::Window(id) => unsafe { MonitorFromWindow(id.hwnd(), MONITOR_DEFAULTTONEAREST) },
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetMonitorInfoW(monitor, &mut info) }.ok().ok()?;
    let RECT { right, bottom, .. } = if is_covered(&info.rcMonitor) {
        info.rcMonitor
    } else {
        info.rcWork
    };
    Some(POINT {
        x: right,
        y: bottom,
    })
}

fn is_covered(monitor: &RECT) -> bool {
    let mut area = RECT::default();
    unsafe {
        let front = GetForegroundWindow();
        // The desktop also has the size of the monitor.
        front != GetShellWindow()
            && GetWindowRect(front, &mut area).is_ok()
            && area.left <= monitor.left
            && area.top <= monitor.top
            && area.right >= monitor.right
            && area.bottom >= monitor.bottom
    }
}

fn is_in_front() -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    pid == std::process::id()
}

fn animations_on() -> bool {
    let mut on = BOOL(1);
    let value = Some((&raw mut on).cast());
    let flags = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, value, flags);
    }
    on.as_bool()
}

struct Window(HWND);

unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

impl Window {
    fn new() -> Result<Self> {
        unsafe {
            let instance = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(on_message),
                hInstance: instance,
                lpszClassName: w!("BackseatIndicator"),
                ..Default::default()
            };
            // Fails from the second time on, when it is already there.
            RegisterClassW(&class);
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE,
                class.lpszClassName,
                w!("Backseat"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )
            .map(Self)
        }
    }

    fn answer_messages(&self) {
        let mut message = MSG::default();
        unsafe {
            while PeekMessageW(&mut message, Some(self.0), 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
    }

    /// Also puts it back above whatever came over it.
    fn place(&self, corner: POINT, old: Option<(Dot, POINT)>) -> Result<(Dot, POINT)> {
        unsafe {
            let flags = SWP_NOACTIVATE | SWP_NOSIZE | SWP_SHOWWINDOW;
            // Inside the monitor first, because each one has its own scale.
            let (x, y) = (corner.x - 1, corner.y - 1);
            if old.is_none() {
                SetWindowPos(self.0, Some(HWND_TOPMOST), x, y, 0, 0, flags)?;
            }
            let scale = GetDpiForWindow(self.0) as f32 / 96.0;
            let side = (DIAMETER * scale).round() as i32;
            let dot = match old {
                Some((dot, _)) if dot.side == side => dot,
                _ => Dot::draw(side)?,
            };
            let margin = (MARGIN * scale).round() as i32;
            let at = POINT {
                x: corner.x - margin - side,
                y: corner.y - margin - side,
            };
            SetWindowPos(self.0, Some(HWND_TOPMOST), at.x, at.y, 0, 0, flags)?;
            Ok((dot, at))
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

struct Dot {
    side: i32,
    memory: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
}

impl Dot {
    fn draw(side: i32) -> Result<Self> {
        let format = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: side,
                biHeight: -side,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let memory = CreateCompatibleDC(None);
            if memory.is_invalid() {
                return Err(Error::from_thread());
            }
            let mut bits = std::ptr::null_mut();
            let bitmap =
                CreateDIBSection(Some(memory), &format, DIB_RGB_COLORS, &mut bits, None, 0)
                    .inspect_err(|_| {
                        let _ = DeleteDC(memory);
                    })?;
            let pixels =
                std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), (side * side) as usize);
            for (index, pixel) in pixels.iter_mut().enumerate() {
                *pixel = color(index as i32 % side, index as i32 / side, side);
            }
            Ok(Self {
                side,
                memory,
                bitmap,
                previous: SelectObject(memory, bitmap.into()),
            })
        }
    }

    fn show(&self, window: HWND, at: POINT, opacity: f32) -> Result<()> {
        let size = SIZE {
            cx: self.side,
            cy: self.side,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: (opacity * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        unsafe {
            UpdateLayeredWindow(
                window,
                None,
                Some(&at),
                Some(&size),
                Some(self.memory),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }
}

impl Drop for Dot {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.memory, self.previous);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.memory);
        }
    }
}

/// BGRA, already multiplied by how much of the pixel is inside the circle.
fn color(x: i32, y: i32, side: i32) -> [u8; 4] {
    let radius = side as f32 / 2.0;
    let away = |at: i32| at as f32 + 0.5 - radius;
    let inside = (radius - away(x).hypot(away(y)) + 0.5).clamp(0.0, 1.0);
    let [red, green, blue] = COLOR.map(|value| (value * inside).round() as u8);
    [blue, green, red, (255.0 * inside).round() as u8]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dot_is_round() {
        assert_eq!(color(0, 0, 20), [0; 4]);
        assert_eq!(color(10, 10, 20), [53, 57, 229, 255]);
        assert!((1..255).contains(&color(2, 3, 20)[3]));
    }
}
