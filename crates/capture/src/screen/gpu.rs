//! Graphics cards, monitors and image conversion, all without leaving the GPU.

use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{HMODULE, LUID, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1};
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::core::{Interface, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    /// The same proportion inside `limit`, and never larger than it already is.
    pub fn within(self, limit: Self) -> Self {
        let scale = f64::min(
            limit.width as f64 / self.width as f64,
            limit.height as f64 / self.height as f64,
        )
        .min(1.0);
        let scaled = |length: u32| ((length as f64 * scale).round() as u32).max(1);
        Self {
            width: scaled(self.width),
            height: scaled(self.height),
        }
    }
}

#[derive(Clone)]
pub struct Adapter {
    pub handle: IDXGIAdapter1,
    pub name: String,
    pub luid: LUID,
    pub is_intel: bool,
}

#[derive(Clone)]
pub struct Monitor {
    pub handle: HMONITOR,
    pub name: String,
    /// Corner on the desktop, in pixels.
    pub position: (i32, i32),
    pub size: Size,
    /// Card that drives the monitor, if Windows tells.
    pub adapter: Option<LUID>,
}

fn text(utf16: &[u16]) -> String {
    let end = utf16.iter().position(|&c| c == 0).unwrap_or(utf16.len());
    String::from_utf16_lossy(&utf16[..end])
}

pub fn adapters() -> Result<Vec<Adapter>> {
    let mut found = Vec::new();
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        while let Ok(handle) = factory.EnumAdapters1(found.len() as u32) {
            let description = handle.GetDesc1()?;
            found.push(Adapter {
                handle,
                name: text(&description.Description),
                luid: description.AdapterLuid,
                is_intel: description.VendorId == 0x8086,
            });
        }
    }
    Ok(found)
}

/// Name of each connected monitor and the card that drives it.
///
/// On laptops with two cards, DXGI says the monitor belongs to the dedicated one because
/// of `NvOptimusEnablement`, even when the integrated one drives it.
fn connections() -> Result<Vec<(String, LUID)>> {
    let (mut path_count, mut mode_count) = (0, 0);
    let (mut paths, mut modes);
    unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
            .ok()?;
        paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut path_count,
            paths.as_mut_ptr(),
            &mut mode_count,
            modes.as_mut_ptr(),
            None,
        )
        .ok()?;
    }
    let mut found = Vec::new();
    for path in &paths[..path_count as usize] {
        let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: path.sourceInfo.adapterId,
                id: path.sourceInfo.id,
            },
            ..Default::default()
        };
        if unsafe { DisplayConfigGetDeviceInfo(&mut source.header) } == 0 {
            found.push((text(&source.viewGdiDeviceName), path.sourceInfo.adapterId));
        }
    }
    Ok(found)
}

pub fn monitors() -> Result<Vec<Monitor>> {
    let mut found = Vec::new();
    // Only used to pick the default card: everything works without it.
    let connections = connections().unwrap_or_default();
    for adapter in adapters()? {
        for index in 0.. {
            let Ok(output) = (unsafe { adapter.handle.EnumOutputs(index) }) else {
                break;
            };
            let description = unsafe { output.GetDesc()? };
            let area = description.DesktopCoordinates;
            let name = text(&description.DeviceName);
            let connection = connections.iter().find(|(monitor, _)| *monitor == name);
            found.push(Monitor {
                handle: description.Monitor,
                adapter: connection.map(|(_, adapter)| *adapter),
                name,
                position: (area.left, area.top),
                size: Size {
                    width: (area.right - area.left) as u32,
                    height: (area.bottom - area.top) as u32,
                },
            });
        }
    }
    Ok(found)
}

#[derive(Clone)]
pub struct Gpu {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
}

impl Gpu {
    pub fn new(adapter: &Adapter) -> Result<Self> {
        let (mut device, mut context) = (None, None);
        unsafe {
            D3D11CreateDevice(
                &adapter.handle,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }
        let gpu = Self {
            device: device.expect("D3D11 returned no device"),
            context: context.expect("D3D11 returned no context"),
        };
        // The encoder uses the same device on another thread.
        let threads: ID3D11Multithread = gpu.context.cast()?;
        unsafe {
            let _ = threads.SetMultithreadProtected(true);
        }
        Ok(gpu)
    }

    /// Fails once the driver restarted, after which nothing made with this device works.
    pub fn check(&self) -> Result<()> {
        unsafe { self.device.GetDeviceRemovedReason() }
    }

    pub fn texture(
        &self,
        size: Size,
        format: DXGI_FORMAT,
        usage: D3D11_BIND_FLAG,
    ) -> Result<ID3D11Texture2D> {
        let description = D3D11_TEXTURE2D_DESC {
            Width: size.width,
            Height: size.height,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: usage.0 as u32,
            ..Default::default()
        };
        let mut texture = None;
        unsafe {
            self.device
                .CreateTexture2D(&description, None, Some(&mut texture))?;
        }
        Ok(texture.expect("D3D11 returned no texture"))
    }
}

/// Largest rectangle with the proportion of the source that fits the target, centered
/// and with even sides, as NV12 requires.
pub fn fit(source: Size, target: Size) -> RECT {
    let scale = f64::min(
        target.width as f64 / source.width as f64,
        target.height as f64 / source.height as f64,
    );
    let even =
        |length: u32, limit: u32| ((length as f64 * scale / 2.0).round() as u32 * 2).min(limit);
    let (width, height) = (
        even(source.width, target.width),
        even(source.height, target.height),
    );
    let left = (target.width - width) / 4 * 2;
    let top = (target.height - height) / 4 * 2;
    RECT {
        left: left as i32,
        top: top as i32,
        right: (left + width) as i32,
        bottom: (top + height) as i32,
    }
}

fn whole(size: Size) -> RECT {
    RECT {
        left: 0,
        top: 0,
        right: size.width as i32,
        bottom: size.height as i32,
    }
}

/// How many images the encoder can hold before the first one is reused.
const POOL: usize = 10;

/// Resizes and converts from BGRA to NV12, the format the encoder takes. The image can change
/// its size at any time: it keeps the proportion, and the rest is black.
pub struct Converter {
    video: ID3D11VideoDevice,
    context: ID3D11VideoContext1,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    outputs: Vec<(ID3D11Texture2D, ID3D11VideoProcessorOutputView)>,
    next: usize,
    source: Option<Size>,
    target: Size,
}

impl Converter {
    pub fn new(gpu: &Gpu, source: Size, target: Size) -> Result<Self> {
        let video: ID3D11VideoDevice = gpu.device.cast()?;
        let context: ID3D11VideoContext1 = gpu.context.cast()?;
        let rate = DXGI_RATIONAL {
            Numerator: 60,
            Denominator: 1,
        };
        let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: source.width,
            InputHeight: source.height,
            OutputFrameRate: rate,
            OutputWidth: target.width,
            OutputHeight: target.height,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        unsafe {
            let enumerator = video.CreateVideoProcessorEnumerator(&content)?;
            let processor = video.CreateVideoProcessor(&enumerator, 0)?;

            context.VideoProcessorSetOutputTargetRect(&processor, true, Some(&whole(target)));
            context.VideoProcessorSetStreamColorSpace1(
                &processor,
                0,
                DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
            );
            context.VideoProcessorSetOutputColorSpace1(
                &processor,
                DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
            );
            let mut outputs = Vec::new();
            for _ in 0..POOL {
                let texture = gpu.texture(target, DXGI_FORMAT_NV12, D3D11_BIND_RENDER_TARGET)?;
                let description = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                    ..Default::default()
                };
                let mut view = None;
                video.CreateVideoProcessorOutputView(
                    &texture,
                    &enumerator,
                    &description,
                    Some(&mut view),
                )?;
                outputs.push((texture, view.expect("no output view")));
            }
            Ok(Self {
                video,
                context,
                enumerator,
                processor,
                outputs,
                next: 0,
                source: None,
                target,
            })
        }
    }

    /// The image takes `size` from the top left corner of the texture.
    pub fn convert(&mut self, source: &ID3D11Texture2D, size: Size) -> Result<ID3D11Texture2D> {
        if self.source.replace(size) != Some(size) {
            let (from, to) = (whole(size), fit(size, self.target));
            let (context, processor) = (&self.context, &self.processor);
            unsafe {
                context.VideoProcessorSetStreamSourceRect(processor, 0, true, Some(&from));
                context.VideoProcessorSetStreamDestRect(processor, 0, true, Some(&to));
            }
        }
        let (texture, output) = &self.outputs[self.next];
        self.next = (self.next + 1) % self.outputs.len();
        let description = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        unsafe {
            let mut input = None;
            self.video.CreateVideoProcessorInputView(
                source,
                &self.enumerator,
                &description,
                Some(&mut input),
            )?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: std::mem::ManuallyDrop::new(input),
                ..Default::default()
            };
            let result = self.context.VideoProcessorBlt(
                &self.processor,
                output,
                0,
                std::slice::from_ref(&stream),
            );
            // The field is not released by itself, and this runs 60 times a second.
            std::mem::ManuallyDrop::drop(&mut stream.pInputSurface);
            result?;
        }
        Ok(texture.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL_HD: Size = Size {
        width: 1920,
        height: 1080,
    };

    fn edges(rect: RECT) -> [i32; 4] {
        [rect.left, rect.top, rect.right, rect.bottom]
    }

    #[test]
    fn same_proportion_fills_everything() {
        let source = Size {
            width: 3840,
            height: 2160,
        };
        assert_eq!(edges(fit(source, FULL_HD)), [0, 0, 1920, 1080]);
    }

    #[test]
    fn taller_screen_gets_side_bars() {
        let source = Size {
            width: 2560,
            height: 1600,
        };
        assert_eq!(edges(fit(source, FULL_HD)), [96, 0, 1824, 1080]);
    }

    #[test]
    fn odd_sizes_stay_even_and_inside() {
        for (width, height) in [(1366, 768), (3440, 1440), (1080, 1920), (1, 5000)] {
            let rect = edges(fit(Size { width, height }, FULL_HD));
            assert!(rect.iter().all(|edge| edge % 2 == 0), "{rect:?}");
            assert!(rect[0] >= 0 && rect[1] >= 0 && rect[2] <= 1920 && rect[3] <= 1080);
        }
    }
}
