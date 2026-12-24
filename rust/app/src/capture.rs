//! Copies part of the screen into memory.
use gtr_core::{geometry::Rect, pixels::Frame};
use windows::{core::*, Win32::Graphics::Gdi::*};

/// Keeps its bitmap between captures, so watching a box allocates nothing.
pub struct Camera {
    memory: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *const u8,
    size: (i32, i32),
}
// The handles are only used through `&mut self`, by one thread at a time.
unsafe impl Send for Camera {}

impl Default for Camera {
    fn default() -> Self {
        Camera { memory: HDC::default(), bitmap: HBITMAP::default(), previous: HGDIOBJ::default(), bits: std::ptr::null(), size: (0, 0) }
    }
}
impl Camera {
    /// Copies a box, given in physical screen pixels.
    pub fn capture(&mut self, area: &Rect, frame: &mut Frame) -> Result<()> {
        let (width, height) = (area.width(), area.height());
        if !area.is_valid() || i64::from(width) * i64::from(height) > 100_000_000 {
            return Err(Error::new(windows::Win32::Foundation::E_INVALIDARG, "The box to read has no usable size."));
        }
        unsafe {
            let screen = GetDC(None);
            if screen.is_invalid() {
                return Err(Error::new(windows::Win32::Foundation::E_FAIL, "Windows did not give access to the screen."));
            }
            // CAPTUREBLT includes layered windows, which some games and overlays use for their text.
            let copied = self.prepare(screen, width, height).and_then(|()| BitBlt(self.memory, 0, 0, width, height, Some(screen), area.left, area.top, ROP_CODE(SRCCOPY.0 | CAPTUREBLT.0)));
            ReleaseDC(None, screen);
            copied?;
            let _ = GdiFlush();
            frame.width = width as usize;
            frame.height = height as usize;
            frame.data.clear();
            frame.data.extend_from_slice(std::slice::from_raw_parts(self.bits, frame.width * frame.height * 4));
        }
        Ok(())
    }
    unsafe fn prepare(&mut self, screen: HDC, width: i32, height: i32) -> Result<()> {
        if self.size == (width, height) {
            return Ok(());
        }
        self.release();
        let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: width, biHeight: -height, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        self.memory = CreateCompatibleDC(Some(screen));
        self.bitmap = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        self.previous = SelectObject(self.memory, self.bitmap.into());
        self.bits = bits.cast();
        self.size = (width, height);
        Ok(())
    }
    /// Gives the bitmap back to Windows, for example while nothing is being watched.
    pub fn release(&mut self) {
        // Each handle is taken out before it is freed, so calling this twice is harmless.
        let (memory, bitmap) = (std::mem::take(&mut self.memory), std::mem::take(&mut self.bitmap));
        (self.bits, self.size) = (std::ptr::null(), (0, 0));
        unsafe {
            if !bitmap.is_invalid() {
                SelectObject(memory, self.previous);
                let _ = DeleteObject(bitmap.into());
            }
            if !memory.is_invalid() {
                let _ = DeleteDC(memory);
            }
        }
    }
}
impl Drop for Camera {
    fn drop(&mut self) {
        self.release();
    }
}
