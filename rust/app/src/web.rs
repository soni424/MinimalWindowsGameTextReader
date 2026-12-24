//! Fetches pictures a text refers to, after the owner agreed. Nothing else in the app uses the internet.
use std::ffi::c_void;
use windows::{core::*, Win32::{Graphics::Imaging::*, Networking::WinHttp::*, System::Com::*}};

const MOST_BYTES: usize = 12_000_000;
const MOST_PIXELS: u32 = 1600;

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}
fn some(handle: *mut c_void) -> Result<Handle> {
    if handle.is_null() { Err(Error::from_thread()) } else { Ok(Handle(handle)) }
}
fn download(address: &str) -> Result<Vec<u8>> {
    // Windows takes an empty address for one without a known length and would read past its end.
    if address.len() <= "https://".len() || !address.starts_with("https://") {
        return Err(windows::Win32::Foundation::E_INVALIDARG.into());
    }
    let wide: Vec<u16> = address.encode_utf16().collect();
    unsafe {
        let mut parts = URL_COMPONENTS { dwStructSize: size_of::<URL_COMPONENTS>() as u32, dwHostNameLength: u32::MAX, dwUrlPathLength: u32::MAX, dwExtraInfoLength: u32::MAX, ..Default::default() };
        WinHttpCrackUrl(&wide, 0, &mut parts)?;
        let text = |start: PWSTR, length: u32| if start.is_null() { HSTRING::new() } else { HSTRING::from_wide(std::slice::from_raw_parts(start.0, length as usize)) };
        let host = text(parts.lpszHostName, parts.dwHostNameLength);
        // Path and question part follow each other in the address.
        let path = text(parts.lpszUrlPath, parts.dwUrlPathLength + parts.dwExtraInfoLength);
        let session = some(WinHttpOpen(w!("Mozilla/5.0"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(session.0, 5000, 5000, 8000, 10000)?;
        let connection = some(WinHttpConnect(session.0, &host, parts.nPort, 0))?;
        // Pictures only come over encrypted connections; redirects to others are refused by default.
        let request = some(WinHttpOpenRequest(connection.0, w!("GET"), &path, None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        let (mut status, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut status as *mut _ as *mut _), &mut size, std::ptr::null_mut())?;
        let mut data = Vec::new();
        if status != 200 {
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        loop {
            let (start, mut read) = (data.len(), 0);
            data.resize(start + 65536, 0);
            WinHttpReadData(request.0, data[start..].as_mut_ptr().cast(), 65536, &mut read)?;
            data.truncate(start + read as usize);
            if read == 0 || data.len() > MOST_BYTES {
                break;
            }
        }
        if data.is_empty() || data.len() > MOST_BYTES { Err(windows::Win32::Foundation::E_FAIL.into()) } else { Ok(data) }
    }
}
/// Decodes a picture to 0x00RRGGBB, made smaller when it is very large.
fn decode(data: &[u8]) -> Result<(Vec<u32>, usize, usize)> {
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(data)?;
        let frame = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height)?;
        let most = width.max(height).max(1);
        let scaler = factory.CreateBitmapScaler()?;
        let (w, h) = if most > MOST_PIXELS { ((width * MOST_PIXELS / most).max(1), (height * MOST_PIXELS / most).max(1)) } else { (width.max(1), height.max(1)) };
        scaler.Initialize(&frame, w, h, WICBitmapInterpolationModeFant)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(&scaler, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut bytes = vec![0u8; (w * h * 4) as usize];
        converter.CopyPixels(std::ptr::null(), w * 4, &mut bytes)?;
        // See-through parts are shown on white, which most drawings expect.
        let pixel = |p: &[u8]| (0..3).fold(0, |rgb, i| rgb | (u32::from(p[i]) * u32::from(p[3]) / 255 + 255 - u32::from(p[3])) << (8 * i));
        Ok((bytes.chunks_exact(4).map(pixel).collect(), w as usize, h as usize))
    }
}
/// Loads one picture. Call it on its own thread.
pub fn picture(address: &str) -> Option<(Vec<u32>, usize, usize)> {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    download(address).and_then(|d| decode(&d)).ok()
}

#[cfg(test)]
mod tests {
    /// Uses the internet: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn a_real_picture_arrives_and_others_do_not() {
        let (pixels, w, h) = super::picture("https://www.python.org/static/img/python-logo.png").expect("a picture");
        assert!(w > 50 && h > 20 && pixels.len() == w * h);
        for bad in ["http://www.python.org/static/img/python-logo.png", "https://www.python.org/no-such-picture.png", "https://www.python.org/", "https://localhost:1/x.png", "https://www.python.org", "https://", "https:///x", "file:///C:/Windows/win.ini", "x", ""] {
            assert!(super::picture(bad).is_none(), "{bad}");
        }
    }
    #[test]
    fn pictures_are_decoded_on_white_and_made_smaller() {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let file = std::env::temp_dir().join(format!("gtr-web-{}.png", std::process::id()));
        crate::image::save(&file, &vec![0x336699; 2000 * 100], 2000, 100).unwrap();
        let (pixels, w, h) = super::decode(&std::fs::read(&file).unwrap()).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!((w, h, pixels[79 * 1600 + 7]), (1600, 80, 0x336699));
        assert!(super::decode(b"not a picture").is_err());
    }
}
