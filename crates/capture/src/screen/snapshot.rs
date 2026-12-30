//! A small still picture of a monitor, to choose what to transmit.

use windows::Win32::Graphics::Gdi::*;
use windows::core::{Error, HSTRING, Result, w};

use super::gpu::{Monitor, Size};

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
