//! A test window in another process: it draws like a game and obeys commands.

use std::io::{BufRead, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use backseat_capture::screen::gpu::{Gpu, Size};
use backseat_capture::screen::window::{self, Window, WindowId};
use backseat_capture::sound::selection::Rules;
use clap::{Args, ValueEnum};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCWSTR, Result, w};

use crate::job::Job;
use crate::source::TestPattern;

const START: Duration = Duration::from_secs(5);
const DRAWN: PCWSTR = w!("BackseatQuadros");

#[derive(ValueEnum, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Current,
    /// Presents the image the way that old games do.
    Old,
    /// The same, without the full screen optimizations of Windows, which turn exclusive full
    /// screen into a borderless window.
    Unoptimized,
}

#[derive(Args, Clone, Copy)]
pub struct Look {
    #[arg(long, default_value_t = 1920)]
    largura: u32,
    #[arg(long, default_value_t = 1080)]
    altura: u32,
    #[arg(long, value_enum, default_value = "current")]
    tipo: Kind,
    /// Uma cor só, para cobrir a outra janela
    #[arg(long)]
    pub lisa: bool,
}

pub const GAME: Look = Look {
    largura: 1920,
    altura: 1080,
    tipo: Kind::Current,
    lisa: false,
};

impl Look {
    pub fn plain() -> Self {
        Self { lisa: true, ..GAME }
    }

    pub fn of_size(size: Size, tipo: Kind) -> Self {
        Self {
            largura: size.width,
            altura: size.height,
            tipo,
            lisa: false,
        }
    }
}

pub struct Stage {
    input: ChildStdin,
    pub window: Window,
    _job: Job,
}

impl Stage {
    pub fn open(look: Look) -> std::result::Result<Self, String> {
        let program = std::env::current_exe().map_err(|e| e.to_string())?;
        let (mut child, pid) = spawn(&program, look)?;
        let input = child.stdin.take().ok_or("sem entrada")?;
        let job = Job::new(child).map_err(|e| e.to_string())?;
        let start = Instant::now();
        while start.elapsed() < START {
            let windows = window::list(&children_allowed()).map_err(|e| e.to_string())?;
            if let Some(window) = windows.into_iter().find(|window| window.id.pid == pid) {
                return Ok(Self {
                    input,
                    window,
                    _job: job,
                });
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Err("a janela de teste não abriu".into())
    }

    pub fn tell(&mut self, command: &str) {
        let _ = writeln!(self.input, "{command}");
    }
}

/// The process that shows a test window now, without the rules of the list.
pub fn shown_by() -> Option<u32> {
    let mut pid = 0;
    unsafe {
        let window = FindWindowW(w!("BackseatPalco"), None).ok()?;
        GetWindowThreadProcessId(window, Some(&mut pid));
        IsWindowVisible(window).as_bool().then_some(pid)
    }
}

/// How many frames the test window drew so far.
pub fn drawn(window: WindowId) -> usize {
    unsafe { GetPropW(HWND(window.handle as *mut _), DRAWN) }.0 as usize
}

/// Test windows are children of the probe, which normally stays out.
pub fn children_allowed() -> Rules {
    Rules {
        exclude_own_children: false,
        ..Rules::new(std::process::id())
    }
}

pub fn spawn(program: &Path, look: Look) -> std::result::Result<(Child, u32), String> {
    let mut command = Command::new(program);
    command
        .arg("palco")
        .args(["--largura", &look.largura.to_string()])
        .args(["--altura", &look.altura.to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::null());
    if let Some(kind) = look.tipo.to_possible_value() {
        command.args(["--tipo", kind.get_name()]);
    }
    if look.tipo == Kind::Unoptimized {
        command.env("__COMPAT_LAYER", "DISABLEDXMAXIMIZEDWINDOWEDMODE");
    }
    if look.lisa {
        command.arg("--lisa");
    }
    let child = command.spawn().map_err(|e| e.to_string())?;
    let pid = child.id();
    Ok((child, pid))
}

unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        if message == WM_DESTROY {
            PostQuitMessage(0);
        }
        DefWindowProcW(window, message, wparam, lparam)
    }
}

fn create(title: &str) -> Result<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: instance,
            lpszClassName: w!("BackseatPalco"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class.lpszClassName,
            &HSTRING::from(title),
            WS_POPUP,
            100,
            100,
            1280,
            720,
            None,
            None,
            Some(instance),
            None,
        )?;
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        Ok(window)
    }
}

struct Picture {
    chain: IDXGISwapChain,
    gpu: Gpu,
    pattern: TestPattern,
    size: Size,
}

impl Picture {
    fn new(window: HWND, look: Look) -> Result<Self> {
        let size = Size {
            width: look.largura,
            height: look.altura,
        };
        let adapter = backseat_capture::screen::gpu::adapters()?.swap_remove(0);
        let gpu = Gpu::new(&adapter)?;
        let description = DXGI_SWAP_CHAIN_DESC {
            BufferDesc: DXGI_MODE_DESC {
                Width: size.width,
                Height: size.height,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                ..Default::default()
            },
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            OutputWindow: window,
            Windowed: true.into(),
            SwapEffect: if look.tipo == Kind::Current {
                DXGI_SWAP_EFFECT_FLIP_DISCARD
            } else {
                DXGI_SWAP_EFFECT_DISCARD
            },
            ..Default::default()
        };
        let mut chain = None;
        unsafe {
            let factory: IDXGIFactory1 = adapter.handle.GetParent()?;
            factory
                .CreateSwapChain(&gpu.device, &description, &mut chain)
                .ok()?;
        }
        Ok(Self {
            chain: chain.expect("sem cadeia de imagens"),
            pattern: TestPattern::new(&gpu, size, look.lisa)?,
            gpu,
            size,
        })
    }

    fn draw(&mut self) -> Result<()> {
        unsafe {
            let back: ID3D11Texture2D = self.chain.GetBuffer(0)?;
            let image = self.pattern.draw()?;
            self.gpu.context.CopyResource(&back, image);
            self.chain.Present(1, DXGI_PRESENT(0)).ok()
        }
    }

    fn fullscreen(&self, on: bool) -> Result<()> {
        unsafe {
            self.chain.SetFullscreenState(on, None)?;
            let (width, height) = (self.size.width, self.size.height);
            self.chain.ResizeBuffers(
                0,
                width,
                height,
                DXGI_FORMAT_UNKNOWN,
                DXGI_SWAP_CHAIN_FLAG(0),
            )
        }
    }
}

/// The process of the window: reads one command per line until it closes.
pub fn run(look: Look) -> Result<()> {
    let window = create("Janela de teste do Backseat")?;
    // For the tests that open it by themselves.
    println!("{} {}", window.0 as isize, std::process::id());
    let mut picture = Picture::new(window, look)?;
    let (sender, commands) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(|line| line.ok()) {
            let _ = sender.send(line);
        }
    });
    let mut resizing: Option<(Instant, Duration)> = None;
    let mut message = MSG::default();
    let mut drawn = 0usize;
    loop {
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            if message.message == WM_QUIT {
                return Ok(());
            }
            unsafe { DispatchMessageW(&message) };
        }
        while let Ok(line) = commands.try_recv() {
            let mut words = line.split(' ');
            let command = words.next().unwrap_or_default();
            let values: Vec<i32> = words.filter_map(|word| word.parse().ok()).collect();
            unsafe {
                match (command, values.as_slice()) {
                    ("mover", &[x, y, width, height]) => {
                        let flags = SWP_NOACTIVATE | SWP_NOZORDER;
                        SetWindowPos(window, None, x, y, width, height, flags)?;
                    }
                    ("topo", _) => {
                        let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
                        SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags)?;
                    }
                    ("minimizar", _) => {
                        let _ = ShowWindow(window, SW_SHOWMINNOACTIVE);
                    }
                    ("restaurar", _) => {
                        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                    }
                    ("esconder", &[on]) => {
                        let on = BOOL::from(on != 0);
                        let value = (&raw const on).cast();
                        DwmSetWindowAttribute(window, DWMWA_CLOAK, value, 4)?;
                    }
                    ("redimensionar", &[seconds]) => {
                        let duration = Duration::from_secs(seconds as u64);
                        resizing = Some((Instant::now(), duration));
                    }
                    ("exclusiva", &[on]) => {
                        if on != 0 {
                            let _ = SetForegroundWindow(window);
                        }
                        if let Err(error) = picture.fullscreen(on != 0) {
                            eprintln!("  (tela cheia exclusiva recusada: {error})");
                        }
                    }
                    ("fechar", _) => DestroyWindow(window)?,
                    _ => {}
                }
            }
        }
        if let Some((start, duration)) = resizing {
            let at = start.elapsed().as_secs_f64();
            // Grows past the first size and changes proportion, like someone dragging the border.
            let width = 1100.0 + 700.0 * (at * 2.1).sin();
            let height = 750.0 + 450.0 * (at * 3.3).sin();
            let flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE;
            unsafe { SetWindowPos(window, None, 0, 0, width as i32, height as i32, flags)? };
            if start.elapsed() > duration {
                resizing = None;
            }
        }
        if unsafe { IsWindow(Some(window)) }.as_bool() {
            picture.draw()?;
            drawn += 1;
            let _ = unsafe { SetPropW(window, DRAWN, Some(HANDLE(drawn as *mut _))) };
        }
    }
}
