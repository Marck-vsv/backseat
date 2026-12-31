//! Images of a monitor through Windows Graphics Capture.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::{Interface, Result, factory};

use super::gpu::{Gpu, Monitor, Size};

impl From<SizeInt32> for Size {
    fn from(size: SizeInt32) -> Self {
        Self {
            width: size.Width as u32,
            height: size.Height as u32,
        }
    }
}

pub struct ScreenCapture {
    device: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: Size,
    closed: Arc<AtomicBool>,
}

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
const BUFFERS: i32 = 3;

impl ScreenCapture {
    pub fn start(gpu: &Gpu, monitor: &Monitor) -> Result<Self> {
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe { interop.CreateForMonitor(monitor.handle)? };
        let dxgi: IDXGIDevice = gpu.device.cast()?;
        let device: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
        let size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, FORMAT, BUFFERS, size)?;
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
            size: size.into(),
            closed,
        })
    }

    /// Of the next images. It changes along with the resolution of the monitor.
    pub fn size(&self) -> Size {
        self.size
    }

    /// The monitor was disconnected, and nothing else will come.
    pub fn is_closed(&self) -> bool {
        self.closed.load(Relaxed)
    }

    /// Gives the newest image to `use_frame`. Returns `None` if nothing changed.
    pub fn latest<T>(
        &mut self,
        use_frame: impl FnOnce(&ID3D11Texture2D) -> Result<T>,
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
        let size = frame.ContentSize()?;
        if Size::from(size) != self.size {
            self.size = size.into();
            frame.Close()?;
            self.pool.Recreate(&self.device, FORMAT, BUFFERS, size)?;
            return Ok(None);
        }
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
