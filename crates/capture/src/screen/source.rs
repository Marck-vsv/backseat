//! Images of a monitor through Windows Graphics Capture.

use windows::Foundation::TimeSpan;
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::{Interface, Result, factory};

use super::gpu::{Gpu, Monitor};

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
        // On a 240 Hz monitor, copying every update would only take GPU from the game. Not
        // every Windows 11 has this setting, and the capture works without it.
        let interval = TimeSpan {
            duration: 10_000_000 / 125,
        };
        let _ = session.SetMinUpdateInterval(interval);
        session.StartCapture()?;
        Ok(Self { pool, session })
    }

    /// Gives the newest image to `use_frame`. Returns `None` if nothing changed.
    pub fn latest<T>(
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
