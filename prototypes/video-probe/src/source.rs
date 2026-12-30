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

const BLOCK: i32 = 32;
const SHADES: usize = 8;

/// Quatro cores fixas nos cantos, para conferir a imagem do outro lado, e uma faixa
/// de blocos aleatórios no meio, difícil de comprimir como um jogo com muita ação.
pub struct TestPattern {
    context: ID3D11DeviceContext1,
    texture: ID3D11Texture2D,
    view: ID3D11View,
    size: Size,
    /// Estado do gerador pseudoaleatório.
    noise: u32,
}

impl TestPattern {
    pub fn new(gpu: &Gpu, size: Size) -> Result<Self> {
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
            size,
            noise: 1,
        })
    }

    /// Xorshift: repete a mesma sequência em toda execução.
    fn random(&mut self) -> u32 {
        self.noise ^= self.noise << 13;
        self.noise ^= self.noise >> 17;
        self.noise ^= self.noise << 5;
        self.noise
    }

    fn draw(&mut self) -> Result<&ID3D11Texture2D> {
        let (width, height) = (self.size.width as i32, self.size.height as i32);
        let area = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        let (middle_x, middle_y) = (width / 2, height / 2);
        let corners = [
            ([0.8, 0.0, 0.0, 1.0], area(0, 0, middle_x, middle_y)),
            ([0.0, 0.8, 0.0, 1.0], area(middle_x, 0, width, middle_y)),
            ([0.0, 0.0, 0.8, 1.0], area(0, middle_y, middle_x, height)),
            (
                [0.5, 0.5, 0.5, 1.0],
                area(middle_x, middle_y, width, height),
            ),
        ];
        for (color, rect) in corners {
            unsafe { self.context.ClearView(&self.view, &color, Some(&[rect])) };
        }
        let mut shades = vec![Vec::new(); SHADES];
        for top in (height * 3 / 8..height * 5 / 8).step_by(BLOCK as usize) {
            for left in (0..width).step_by(BLOCK as usize) {
                let shade = self.random() as usize % SHADES;
                shades[shade].push(area(left, top, left + BLOCK, top + BLOCK));
            }
        }
        for (index, blocks) in shades.iter().enumerate() {
            let light = index as f32 / (SHADES - 1) as f32;
            let color = [light, 1.0 - light, light * light, 1.0];
            unsafe { self.context.ClearView(&self.view, &color, Some(blocks)) };
        }
        Ok(&self.texture)
    }
}
