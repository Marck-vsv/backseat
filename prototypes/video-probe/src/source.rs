//! De onde vem a imagem: um monitor ou o padrão de teste.

use windows::Foundation::TimeSpan;
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::{Interface, Result, factory};

use crate::gpu::{Gpu, Monitor, Size};

pub enum Source {
    Screen(ScreenCapture),
    Pattern(TestPattern),
}

impl Source {
    /// Entrega a imagem mais nova para `use_frame`. Devolve `None` se nada mudou.
    pub fn latest<T>(
        &mut self,
        use_frame: impl FnOnce(&ID3D11Texture2D) -> Result<T>,
    ) -> Result<Option<T>> {
        match self {
            Self::Screen(screen) => screen.latest(use_frame),
            Self::Pattern(pattern) => pattern.draw().and_then(use_frame).map(Some),
        }
    }
}

pub struct ScreenCapture {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
}

impl ScreenCapture {
    pub fn start(gpu: &Gpu, monitor: &Monitor) -> Result<Self> {
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe { interop.CreateForMonitor(monitor.handle)? };
        let dxgi: IDXGIDevice = gpu.device.cast()?;
        let device: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            3,
            item.Size()?,
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        // Num monitor de 240 Hz, copiar toda atualização só gastaria GPU do jogo.
        // Nem todo Windows 11 tem este ajuste, e sem ele a captura funciona igual.
        let interval = TimeSpan {
            duration: 10_000_000 / 125,
        };
        let _ = session.SetMinUpdateInterval(interval);
        session.StartCapture()?;
        Ok(Self { pool, session })
    }

    fn latest<T>(
        &mut self,
        use_frame: impl FnOnce(&ID3D11Texture2D) -> Result<T>,
    ) -> Result<Option<T>> {
        let mut newest = None;
        while let Ok(frame) = self.pool.TryGetNextFrame() {
            if let Some(old) = newest.replace(frame) {
                old.Close()?;
            }
        }
        let Some(frame) = newest else {
            return Ok(None);
        };
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        let texture: ID3D11Texture2D = unsafe { access.GetInterface()? };
        let result = use_frame(&texture);
        frame.Close()?;
        result.map(Some)
    }
}

impl Drop for ScreenCapture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

const BLOCK: i32 = 16;
/// Blocos menores, para a troca de cena pesar como a de uma tela cheia de texto.
const SCENE_BLOCK: i32 = 8;
const SCENE_FRAMES: usize = 120;
const SHADES: usize = 8;

/// Imagem de teste, com as mesmas dificuldades de uma tela real:
///
/// - quatro cores fixas nos cantos, para conferir a imagem do outro lado;
/// - um fundo detalhado que troca de repente, como ao alternar entre janelas;
/// - numa das cenas nada se move, e o codificador acumula folga para a troca;
/// - na outra, uma faixa de blocos aleatórios muda sempre, como um jogo com ação.
pub struct TestPattern {
    canvas: Canvas,
    scenes: [Canvas; 2],
    frame: usize,
    random: Random,
}

impl TestPattern {
    pub fn new(gpu: &Gpu, size: Size) -> Result<Self> {
        let mut random = Random(1);
        Ok(Self {
            canvas: Canvas::new(gpu, size)?,
            scenes: [
                Canvas::scene(gpu, size, &mut random)?,
                Canvas::scene(gpu, size, &mut random)?,
            ],
            frame: 0,
            random,
        })
    }

    fn draw(&mut self) -> Result<&ID3D11Texture2D> {
        let index = self.frame / SCENE_FRAMES % self.scenes.len();
        let scene = &self.scenes[index];
        self.frame += 1;
        unsafe {
            self.canvas
                .context
                .CopyResource(&self.canvas.texture, &scene.texture)
        };
        let (width, height) = (self.canvas.width, self.canvas.height);
        if index == 1 {
            let band = area(0, height * 3 / 8, width, height * 5 / 8);
            self.canvas.noise(band, BLOCK, &mut self.random);
        }
        Ok(&self.canvas.texture)
    }
}

/// Xorshift: repete a mesma sequência em toda execução.
struct Random(u32);

impl Random {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
}

fn area(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}

struct Canvas {
    context: ID3D11DeviceContext1,
    texture: ID3D11Texture2D,
    view: ID3D11View,
    width: i32,
    height: i32,
}

impl Canvas {
    fn new(gpu: &Gpu, size: Size) -> Result<Self> {
        let texture = gpu.texture(size, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_RENDER_TARGET)?;
        let mut view = None;
        unsafe {
            gpu.device
                .CreateRenderTargetView(&texture, None, Some(&mut view))?;
        }
        Ok(Self {
            context: gpu.context.cast()?,
            texture,
            view: view.expect("sem visão de desenho").cast()?,
            width: size.width as i32,
            height: size.height as i32,
        })
    }

    /// As quatro cores, com o detalhe no meio para não encostar nos cantos medidos.
    fn scene(gpu: &Gpu, size: Size, random: &mut Random) -> Result<Self> {
        let canvas = Self::new(gpu, size)?;
        let (width, height) = (canvas.width, canvas.height);
        let (middle_x, middle_y) = (width / 2, height / 2);
        canvas.fill([0.8, 0.0, 0.0, 1.0], &[area(0, 0, middle_x, middle_y)]);
        canvas.fill([0.0, 0.8, 0.0, 1.0], &[area(middle_x, 0, width, middle_y)]);
        canvas.fill([0.0, 0.0, 0.8, 1.0], &[area(0, middle_y, middle_x, height)]);
        canvas.fill(
            [0.5, 0.5, 0.5, 1.0],
            &[area(middle_x, middle_y, width, height)],
        );
        let detail = area(width / 4, 0, width * 3 / 4, height);
        canvas.noise(detail, SCENE_BLOCK, random);
        Ok(canvas)
    }

    fn fill(&self, color: [f32; 4], areas: &[RECT]) {
        unsafe { self.context.ClearView(&self.view, &color, Some(areas)) };
    }

    fn noise(&self, inside: RECT, block: i32, random: &mut Random) {
        let mut shades = vec![Vec::new(); SHADES];
        for top in (inside.top..inside.bottom).step_by(block as usize) {
            for left in (inside.left..inside.right).step_by(block as usize) {
                let shade = random.next() as usize % SHADES;
                shades[shade].push(area(left, top, left + block, top + block));
            }
        }
        for (index, blocks) in shades.iter().enumerate() {
            let light = index as f32 / (SHADES - 1) as f32;
            self.fill([light, 1.0 - light, light * light, 1.0], blocks);
        }
    }
}
