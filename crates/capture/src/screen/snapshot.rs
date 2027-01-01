//! A small still picture of a monitor or a window, to choose what to transmit.

use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSORINFO, DI_NORMAL, DrawIconEx, GetCursorInfo, GetIconInfo, ICONINFO,
};
use windows::core::{Error, HSTRING, Result, w};

use super::gpu::{Gpu, Monitor, Size};
use super::source::{ScreenCapture, Target};
use super::window::WindowId;

/// A window that has an image gives it well before this.
const WINDOW_TIMEOUT: Duration = Duration::from_millis(300);

/// RGBA, from the top down, with the proportion of the window inside `limit`. It comes from a
/// real capture, so it shows what friends would see, also for games. `None` if nothing came.
pub fn take_window(gpu: &Gpu, window: WindowId, limit: Size) -> Result<Option<(Size, Vec<u8>)>> {
    let mut capture = ScreenCapture::start(gpu, Target::Window(window))?;
    let deadline = Instant::now() + WINDOW_TIMEOUT;
    while Instant::now() < deadline && !capture.is_closed() {
        if let Some(picture) = capture.latest(|image, size| shrink(gpu, image, size, limit))? {
            return Ok(Some(picture));
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    Ok(None)
}

/// The card halves the image until it is almost small enough, so little memory is read back.
fn shrink(gpu: &Gpu, image: &ID3D11Texture2D, size: Size, limit: Size) -> Result<(Size, Vec<u8>)> {
    let scale = f64::min(
        limit.width as f64 / size.width as f64,
        limit.height as f64 / size.height as f64,
    )
    .min(1.0);
    let scaled = |length: u32| ((length as f64 * scale).round() as u32).max(1);
    let target = Size {
        width: scaled(size.width),
        height: scaled(size.height),
    };
    let level = (1.0 / scale).log2().floor() as u32;
    let half = |length: u32| (length >> level).max(1);
    let small = Size {
        width: half(size.width),
        height: half(size.height),
    };
    let description = |size: Size, levels: u32| D3D11_TEXTURE2D_DESC {
        Width: size.width,
        Height: size.height,
        MipLevels: levels,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        ..Default::default()
    };
    let pyramid = D3D11_TEXTURE2D_DESC {
        BindFlags: (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).0 as u32,
        MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
        ..description(size, level + 1)
    };
    let staging = D3D11_TEXTURE2D_DESC {
        Usage: D3D11_USAGE_STAGING,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        ..description(small, 1)
    };
    let (mut levels, mut view, mut read) = (None, None, None);
    let mut pixels = Vec::with_capacity((target.width * target.height * 4) as usize);
    unsafe {
        let (device, context) = (&gpu.device, &gpu.context);
        device.CreateTexture2D(&pyramid, None, Some(&mut levels))?;
        device.CreateTexture2D(&staging, None, Some(&mut read))?;
        let levels = levels.expect("D3D11 returned no texture");
        let read = read.expect("D3D11 returned no texture");
        let from = D3D11_BOX {
            left: 0,
            top: 0,
            front: 0,
            right: size.width,
            bottom: size.height,
            back: 1,
        };
        context.CopySubresourceRegion(&levels, 0, 0, 0, 0, image, 0, Some(&from));
        device.CreateShaderResourceView(&levels, None, Some(&mut view))?;
        context.GenerateMips(view.as_ref().expect("D3D11 returned no view"));
        context.CopySubresourceRegion(&read, 0, 0, 0, 0, &levels, level, None);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(&read, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        let row = |y: u32| {
            let start = mapped
                .pData
                .cast::<u8>()
                .add((y * mapped.RowPitch) as usize);
            std::slice::from_raw_parts(start, small.width as usize * 4)
        };
        for y in 0..target.height {
            for x in 0..target.width {
                pixels.extend(blend(&row, small, target, x, y));
            }
        }
        context.Unmap(&read, 0);
    }
    Ok((target, pixels))
}

/// The color at one point of the target, between the four closest ones, from BGRA to RGBA.
fn blend<'a>(row: &impl Fn(u32) -> &'a [u8], from: Size, to: Size, x: u32, y: u32) -> [u8; 4] {
    let place = |at: u32, from: u32, to: u32| {
        let exact = (at as f32 + 0.5) * from as f32 / to as f32 - 0.5;
        let exact = exact.clamp(0.0, (from - 1) as f32);
        let first = exact as u32;
        (first, (first + 1).min(from - 1), exact.fract())
    };
    let (left, right, across) = place(x, from.width, to.width);
    let (top, bottom, down) = place(y, from.height, to.height);
    let (top, bottom) = (row(top), row(bottom));
    let channel = |index: usize| {
        let at = |line: &[u8], x: u32| line[x as usize * 4 + index] as f32;
        let mix = |line: &[u8]| at(line, left) * (1.0 - across) + at(line, right) * across;
        (mix(top) * (1.0 - down) + mix(bottom) * down).round() as u8
    };
    [channel(2), channel(1), channel(0), 255]
}

/// RGBA, from the top down. GDI is enough for this, and starting a capture is not.
pub fn take(monitor: &Monitor, size: Size) -> Result<Vec<u8>> {
    let (width, height) = (size.width as i32, size.height as i32);
    let mut pixels = vec![0u8; (size.width * size.height * 4) as usize];
    unsafe {
        let screen = CreateDCW(w!("DISPLAY"), &HSTRING::from(&monitor.name), None, None);
        if screen.is_invalid() {
            return Err(Error::from_thread());
        }
        let memory = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        let previous = SelectObject(memory, bitmap.into());
        SetStretchBltMode(memory, HALFTONE);
        let copied = StretchBlt(
            memory,
            0,
            0,
            width,
            height,
            Some(screen),
            0,
            0,
            monitor.size.width as i32,
            monitor.size.height as i32,
            SRCCOPY,
        );
        let _ = draw_cursor(memory, monitor, size);
        // The bitmap cannot be selected while its pixels are read.
        SelectObject(memory, previous);
        let mut format = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let lines = GetDIBits(
            memory,
            bitmap,
            0,
            size.height,
            Some(pixels.as_mut_ptr().cast()),
            &mut format,
            DIB_RGB_COLORS,
        );
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        let _ = DeleteDC(screen);
        copied.ok()?;
        if lines == 0 {
            return Err(Error::from_thread());
        }
    }
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    Ok(pixels)
}

/// GDI leaves the mouse out, and friends do see it.
unsafe fn draw_cursor(target: HDC, monitor: &Monitor, size: Size) -> Result<()> {
    let mut cursor = CURSORINFO {
        cbSize: size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    let mut icon = ICONINFO::default();
    let mut shape = BITMAP::default();
    unsafe {
        GetCursorInfo(&mut cursor)?;
        if cursor.flags != CURSOR_SHOWING {
            return Ok(());
        }
        GetIconInfo(cursor.hCursor.into(), &mut icon)?;
        GetObjectW(
            icon.hbmMask.into(),
            size_of::<BITMAP>() as i32,
            Some((&raw mut shape).cast()),
        );
        // Without colors, the mask has two pictures, one above the other.
        let height = if icon.hbmColor.is_invalid() {
            shape.bmHeight / 2
        } else {
            shape.bmHeight
        };
        let _ = DeleteObject(icon.hbmMask.into());
        let _ = DeleteObject(icon.hbmColor.into());
        let scale = size.width as f32 / monitor.size.width as f32;
        let scaled = |pixels: i32| (pixels as f32 * scale).round() as i32;
        let left = cursor.ptScreenPos.x - icon.xHotspot as i32 - monitor.position.0;
        let top = cursor.ptScreenPos.y - icon.yHotspot as i32 - monitor.position.1;
        DrawIconEx(
            target,
            scaled(left),
            scaled(top),
            cursor.hCursor.into(),
            scaled(shape.bmWidth).max(1),
            scaled(height).max(1),
            0,
            None,
            DI_NORMAL,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::gpu::monitors;

    #[test]
    fn has_the_size_asked_and_a_real_picture() {
        let Some(monitor) = monitors().unwrap().into_iter().next() else {
            return;
        };
        let size = Size {
            width: 160,
            height: 90,
        };
        let pixels = take(&monitor, size).unwrap();
        assert_eq!(pixels.len(), 160 * 90 * 4);
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[3] == 255)
        );
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[..3] != [0, 0, 0])
        );
    }
}
