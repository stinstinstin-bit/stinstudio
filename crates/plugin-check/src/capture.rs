//! Reads a rectangle of the screen into an RGBA image: GDI on Windows, the X server on Linux.

use image::RgbaImage;

pub struct Shot {
    pub image: RgbaImage,
    /// Part of the window lay outside the screen.
    pub clipped: bool,
    /// The editor area is one flat colour: the editor drew nothing.
    pub uniform: bool,
}

/// The plugin window at `(x, y, w, h)` (device pixels). On Windows the window is pinned on
/// top for the capture, so nothing covers it; on Linux the checker runs on its own X server
/// (Xvfb), where nothing else is on screen.
pub fn screen_rect(rect: (i32, i32, i32, i32)) -> Result<Shot, String> {
    #[cfg(windows)]
    {
        let image = grab_own_window(rect)?;
        let clipped = image.width() as i32 != rect.2 || image.height() as i32 != rect.3;
        Ok(Shot { uniform: is_uniform(&image), image, clipped })
    }
    #[cfg(not(windows))]
    {
        let (x, y, w, h) = rect;
        let (sw, sh) = screen_size()?;
        let (x0, y0) = (x.max(0), y.max(0));
        let (x1, y1) = ((x + w).min(sw), (y + h).min(sh));
        if x1 <= x0 || y1 <= y0 {
            return Err(format!("the window ({x},{y} {w}x{h}) is off the {sw}x{sh} screen"));
        }
        let clipped = x0 != x || y0 != y || x1 != x + w || y1 != y + h;
        let image = grab(x0, y0, (x1 - x0) as u32, (y1 - y0) as u32)?;
        Ok(Shot { uniform: is_uniform(&image), image, clipped })
    }
}

/// The editor area is (nearly) one flat colour: the editor drew nothing. The area leaves out
/// StinStudio's header (the top quarter, always drawn) and the window frame (8 px at the sides
/// and the bottom); 92 % of one colour counts as flat, so a stray cursor or a hairline does
/// not hide a blank editor.
pub fn is_uniform(img: &RgbaImage) -> bool {
    const FRAME: u32 = 8;
    let (w, h) = img.dimensions();
    let (x0, y0) = (FRAME.min(w / 4), h / 4);
    let (x1, y1) = (w.saturating_sub(FRAME).max(x0 + 1).min(w), h.saturating_sub(FRAME).max(y0 + 1).min(h));
    let mut counts = std::collections::HashMap::new();
    let mut n = 0u32;
    for y in y0..y1 {
        for x in x0..x1 {
            *counts.entry(img.get_pixel(x, y).0).or_insert(0u32) += 1;
            n += 1;
        }
    }
    n == 0 || counts.values().copied().max().unwrap_or(0) as f64 >= n as f64 * 0.92
}

/// BGRA/BGRX rows (what both platforms hand back) to RGBA, opaque.
#[cfg_attr(target_os = "macos", allow(dead_code))] // no screen capture there yet
fn from_bgrx(w: u32, h: u32, stride: usize, data: &[u8]) -> Result<RgbaImage, String> {
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for row in 0..h as usize {
        let line = data.get(row * stride..row * stride + w as usize * 4).ok_or("short pixel data")?;
        for p in line.as_chunks::<4>().0 {
            out.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
    }
    RgbaImage::from_raw(w, h, out).ok_or_else(|| "bad image size".to_string())
}

/// The visible top-level window of this process at `rect` (the editor window the check
/// opened), not a splash screen or a dialog the plugin may also show.
#[cfg(windows)]
fn own_window(want: (i32, i32, i32, i32)) -> Result<windows_sys::Win32::Foundation::HWND, String> {
    use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible};
    struct Find {
        want: (i32, i32, i32, i32),
        found: HWND,
    }
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> i32 {
        // SAFETY: `data` is the `Find` passed below, alive for the whole enumeration.
        unsafe {
            let f = &mut *(data as *mut Find);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != std::process::id() || IsWindowVisible(hwnd) == 0 {
                return 1;
            }
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(hwnd, &mut r);
            let (x, y, w, h) = f.want;
            let near = |a: i32, b: i32| (a - b).abs() <= 2;
            if near(r.left, x) && near(r.top, y) && near(r.right - r.left, w) && near(r.bottom - r.top, h) {
                f.found = hwnd;
                return 0;
            }
        }
        1
    }
    let mut find = Find { want, found: std::ptr::null_mut() };
    // SAFETY: the callback only touches the `Find` it is given.
    unsafe { EnumWindows(Some(each), &mut find as *mut Find as LPARAM) };
    if find.found.is_null() {
        return Err("the editor window is not visible".into());
    }
    Ok(find.found)
}

/// Pins the plugin window above every other window for a moment and reads its pixels off
/// the screen. `PrintWindow` would avoid touching the desktop, but it leaves OpenGL and
/// Direct3D editors black, and those are most plugin editors.
#[cfg(windows)]
fn grab_own_window(rect: (i32, i32, i32, i32)) -> Result<RgbaImage, String> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    };
    let hwnd = own_window(rect)?;
    // SAFETY: plain window calls on our own window; GDI objects created here are released
    // before returning; the buffer is sized for the 32-bit top-down DIB requested.
    unsafe {
        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
        crate::inner::settle(std::time::Duration::from_millis(400));
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(hwnd, &mut r);
        let (sw, sh) = screen_size()?;
        let (x0, y0, x1, y1) = (r.left.max(0), r.top.max(0), r.right.min(sw), r.bottom.min(sh));
        if x1 <= x0 || y1 <= y0 {
            SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            return Err("the plugin window is off screen".into());
        }
        let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
        let screen = GetDC(std::ptr::null_mut());
        let mem = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, w as i32, h as i32);
        let old = SelectObject(mem, bmp);
        let ok = BitBlt(mem, 0, 0, w as i32, h as i32, screen, x0, y0, SRCCOPY | CAPTUREBLT) != 0;
        SelectObject(mem, old);
        SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w as i32;
        info.bmiHeader.biHeight = -(h as i32); // top-down
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let mut data = vec![0u8; (w * h * 4) as usize];
        let rows = GetDIBits(mem, bmp, 0, h, data.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS);
        DeleteObject(bmp);
        DeleteDC(mem);
        ReleaseDC(std::ptr::null_mut(), screen);
        if !ok || rows != h as i32 {
            return Err("the screen could not be read (no interactive desktop?)".into());
        }
        from_bgrx(w, h, w as usize * 4, &data)
    }
}

#[cfg(windows)]
fn screen_size() -> Result<(i32, i32), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    // SAFETY: plain queries.
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    if w <= 0 || h <= 0 {
        return Err("no screen".into());
    }
    Ok((w, h))
}

#[cfg(target_os = "linux")]
fn connect() -> Result<(x11rb::rust_connection::RustConnection, usize), String> {
    x11rb::connect(None).map_err(|e| format!("no X display: {e}"))
}

#[cfg(target_os = "linux")]
fn screen_size() -> Result<(i32, i32), String> {
    use x11rb::connection::Connection;
    let (conn, n) = connect()?;
    let s = &conn.setup().roots[n];
    Ok((s.width_in_pixels as i32, s.height_in_pixels as i32))
}

#[cfg(target_os = "linux")]
fn grab(x: i32, y: i32, w: u32, h: u32) -> Result<RgbaImage, String> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt, ImageFormat};
    let (conn, n) = connect()?;
    let root = conn.setup().roots[n].root;
    let reply = conn
        .get_image(ImageFormat::Z_PIXMAP, root, x as i16, y as i16, w as u16, h as u16, !0)
        .map_err(|e| e.to_string())?
        .reply()
        .map_err(|e| format!("GetImage: {e}"))?;
    if reply.depth != 24 && reply.depth != 32 {
        return Err(format!("unsupported screen depth {}", reply.depth));
    }
    from_bgrx(w, h, reply.data.len() / h as usize, &reply.data)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn screen_size() -> Result<(i32, i32), String> {
    Err("screen capture is not implemented on this OS".into())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn grab(_: i32, _: i32, _: u32, _: u32) -> Result<RgbaImage, String> {
    Err("screen capture is not implemented on this OS".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_bgrx_rows_with_padding() {
        // 2x2, stride 12 (4 bytes of padding per row)
        let data = [1, 2, 3, 0, 4, 5, 6, 0, 9, 9, 9, 9, 7, 8, 9, 0, 10, 11, 12, 0, 9, 9, 9, 9];
        let img = from_bgrx(2, 2, 12, &data).unwrap();
        assert_eq!(img.get_pixel(0, 0).0, [3, 2, 1, 255]);
        assert_eq!(img.get_pixel(1, 1).0, [12, 11, 10, 255]);
        assert!(from_bgrx(2, 2, 12, &data[..16]).is_err(), "short data is an error, not a panic");
    }

    #[test]
    fn a_flat_image_is_uniform() {
        let mut img = RgbaImage::from_pixel(100, 100, image::Rgba([10, 10, 10, 255]));
        for x in 0..100 {
            img.put_pixel(x, 0, image::Rgba([200, 0, 0, 255])); // the header does not count
            img.put_pixel(x, 99, image::Rgba([90, 90, 90, 255])); // nor the frame
        }
        img.put_pixel(50, 50, image::Rgba([255, 255, 255, 255])); // a stray pixel is still blank
        assert!(is_uniform(&img));
        for y in 40..60 {
            for x in 20..80 {
                img.put_pixel(x, y, image::Rgba([11, 200, 10, 255])); // a drawn control
            }
        }
        assert!(!is_uniform(&img));
    }
}
