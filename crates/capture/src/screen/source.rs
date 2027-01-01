//! Images of a monitor or of a window through Windows Graphics Capture.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::Foundation::Metadata::ApiInformation;
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Graphics::Direct3D11::{D3D11_TEXTURE2D_DESC, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::{Interface, Result, factory, h};

use super::gpu::{Gpu, Monitor, Size};
use super::window::WindowId;

#[derive(Clone, Copy)]
pub enum Target<'a> {
    Monitor(&'a Monitor),
    Window(WindowId),
}

impl From<SizeInt32> for Size {
    fn from(size: SizeInt32) -> Self {
        Self {
            width: size.Width.max(1) as u32,
            height: size.Height.max(1) as u32,
        }
    }
}

impl From<Size> for SizeInt32 {
    fn from(size: Size) -> Self {
        Self {
            Width: size.width as i32,
            Height: size.height as i32,
        }
    }
}

/// Windows 10 draws a yellow border around what is captured.
pub fn draws_border() -> bool {
    !ApiInformation::IsPropertyPresent(
        h!("Windows.Graphics.Capture.GraphicsCaptureSession"),
        h!("IsBorderRequired"),
    )
    .unwrap_or_default()
}

pub struct ScreenCapture {
    device: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    /// Of the textures. The image can take only part of them, from the top left corner.
    room: Size,
    size: Size,
    window: Option<WindowId>,
    closed: Arc<AtomicBool>,
}

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
const BUFFERS: i32 = 3;
/// The textures of a window grow in these steps, and never shrink. Dragging its border gives
/// another size at every image, and new textures each time would cost too much.
const STEP: u32 = 256;

fn room_for(size: Size) -> Size {
    Size {
        width: size.width.next_multiple_of(STEP),
        height: size.height.next_multiple_of(STEP),
    }
}

impl ScreenCapture {
    pub fn start(gpu: &Gpu, target: Target) -> Result<Self> {
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let (item, window): (GraphicsCaptureItem, _) = match target {
            Target::Monitor(monitor) => {
                (unsafe { interop.CreateForMonitor(monitor.handle)? }, None)
            }
            Target::Window(id) => (unsafe { interop.CreateForWindow(id.hwnd())? }, Some(id)),
        };
        let dxgi: IDXGIDevice = gpu.device.cast()?;
        let device: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
        let size = Size::from(item.Size()?);
        let room = if window.is_some() {
            room_for(size)
        } else {
            size
        };
        let pool =
            Direct3D11CaptureFramePool::CreateFreeThreaded(&device, FORMAT, BUFFERS, room.into())?;
        let closed = Arc::new(AtomicBool::new(false));
        item.Closed(&TypedEventHandler::new({
            let closed = closed.clone();
            move |_, _| {
                closed.store(true, Relaxed);
                Ok(())
            }
        }))?;
        let session = pool.CreateCaptureSession(&item)?;
        session.SetIsCursorCaptureEnabled(true)?;
        // The app already shows that it is transmitting. Windows 10 always draws the border.
        let _ = session.SetIsBorderRequired(false);
        // On a 240 Hz monitor, copying every update would only take GPU from the game. Not
        // every Windows 11 has this setting, and the capture works without it.
        let interval = TimeSpan {
            duration: 10_000_000 / 125,
        };
        let _ = session.SetMinUpdateInterval(interval);
        session.StartCapture()?;
        Ok(Self {
            device,
            pool,
            session,
            room,
            size,
            window,
            closed,
        })
    }

    /// Of the newest image. It changes along with the window or the resolution of the monitor.
    pub fn size(&self) -> Size {
        self.size
    }

    /// The monitor was disconnected or the window closed, and nothing else will come.
    pub fn is_closed(&self) -> bool {
        self.closed.load(Relaxed) || self.window.is_some_and(|window| !window.exists())
    }

    /// Nothing comes for now, because the window is minimized.
    pub fn is_hidden(&self) -> bool {
        self.window.is_some_and(WindowId::is_hidden)
    }

    /// Gives the newest image to `use_frame`, with the size that it has inside the texture.
    /// Returns `None` if nothing changed.
    pub fn latest<T>(
        &mut self,
        use_frame: impl FnOnce(&ID3D11Texture2D, Size) -> Result<T>,
    ) -> Result<Option<T>> {
        let mut newest = None;
        loop {
            match self.pool.TryGetNextFrame() {
                Ok(frame) => {
                    if let Some(old) = newest.replace(frame) {
                        old.Close()?;
                    }
                }
                // No image comes as an error with a success code.
                Err(error) if error.code().is_ok() => break,
                Err(error) => return Err(error),
            }
        }
        let Some(frame) = newest else {
            return Ok(None);
        };
        self.size = frame.ContentSize()?.into();
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        let texture: ID3D11Texture2D = unsafe { access.GetInterface()? };
        let mut description = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&mut description) };
        // What does not fit is cut, only for an image or two. The texture can still be one from
        // before the last growth, so its own size is what counts.
        let inside = Size {
            width: self.size.width.min(description.Width),
            height: self.size.height.min(description.Height),
        };
        let result = use_frame(&texture, inside);
        frame.Close()?;
        if self.size.width > self.room.width || self.size.height > self.room.height {
            let needed = room_for(self.size);
            self.room.width = self.room.width.max(needed.width);
            self.room.height = self.room.height.max(needed.height);
            self.pool
                .Recreate(&self.device, FORMAT, BUFFERS, self.room.into())?;
        }
        result.map(Some)
    }
}

impl Drop for ScreenCapture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
