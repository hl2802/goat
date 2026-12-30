//! Reading and writing the clipboard. Anything a password manager marks as secret is ignored.
use crate::image::Pixels;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Clip {
    Text(String),
    Files(Vec<String>),
    Image(Pixels),
    /// A picture as a PNG file has it, with whatever is transparent in it.
    Png(Vec<u8>),
}

struct Open;
impl Open {
    fn new(owner: isize) -> Option<Open> {
        // Another program may be holding it for a moment.
        for _ in 0..8 {
            if unsafe { OpenClipboard(Some(crate::util::hwnd(owner))) }.is_ok() {
                return Some(Open);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        None
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// The window that last put something in.
pub fn owner() -> isize {
    unsafe { GetClipboardOwner() }.map_or(0, crate::util::id)
}
/// The program that window belongs to, if it can be told.
pub fn owner_program() -> Option<String> {
    let h = unsafe { GetClipboardOwner() }.ok()?;
    crate::util::process_path(crate::wins::pid(h))
}
/// Ask to be told, through `WM_CLIPBOARDUPDATE`, when the clipboard changes.
pub fn watch(h: isize) {
    unsafe {
        let _ = AddClipboardFormatListener(crate::util::hwnd(h));
    }
}

/// More than this is not something to keep a note of.
const LONGEST: usize = 200_000;
/// Bounded clipboard copy limits enforced BEFORE `GlobalLock` / allocation.
pub const MAX_META_BYTES: usize = 16;
pub const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_IMAGE_BYTES: usize = crate::image::MAX_IMAGE_BYTES;
/// Nor are more files than this. A part of them would look like all, and long lists take Windows ever longer.
pub const MOST_FILES: u32 = 2_000;
pub const MAX_PNG_DIM: u32 = crate::image::MAX_PNG_DIM;
/// The name under which programs leave a picture as a PNG file.
const PNG: PCWSTR = w!("PNG");
const INTERNAL_FORMAT: PCWSTR = w!("GoatInternal");

/// Windows clipboard metadata markers that opt out of history / cloud sync / monitoring.
pub fn private_markers() -> [(&'static str, [u8; 4]); 3] {
    [
        ("ExcludeClipboardContentFromMonitorProcessing", [0; 4]),
        ("CanIncludeInClipboardHistory", [0; 4]),
        ("CanUploadToCloudClipboard", [0; 4]),
    ]
}

pub fn should_capture_meta(has_exclude: bool, has_ignore: bool, has_internal: bool, can_include: Option<u32>, can_upload: Option<u32>) -> bool {
    !has_exclude && !has_ignore && !has_internal && can_include != Some(0) && can_upload != Some(0)
}

pub fn is_skipped_owner(owner_program: Option<&str>, skip_apps: &[String]) -> bool {
    let Some(path) = owner_program else {
        return false;
    };
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    skip_apps.iter().any(|s| s.eq_ignore_ascii_case(name))
}

/// Text in a block of memory that another program filled, with or without a zero at its end.
/// # Safety
/// `g` must be a live handle.
pub unsafe fn text_in(g: HGLOBAL) -> Option<String> {
    let b = unsafe { copy_bounded(g, MAX_TEXT_BYTES) }?;
    let t = crate::util::text(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>());
    (!t.trim().is_empty() && t.len() < LONGEST).then_some(t)
}
fn bytes(format: u32, max_bytes: usize) -> Option<Vec<u8>> {
    unsafe { copy_bounded(HGLOBAL(GetClipboardData(format).ok()?.0), max_bytes) }
}
unsafe fn copy_bounded(g: HGLOBAL, max_bytes: usize) -> Option<Vec<u8>> {
    if g.0.is_null() {
        return None;
    }
    unsafe {
        let size = GlobalSize(g);
        if size == 0 || size > max_bytes {
            return None;
        }
        let p = GlobalLock(g) as *const u8;
        if p.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(p, size).to_vec();
        let _ = GlobalUnlock(g);
        Some(v)
    }
}

pub fn read(owner: isize) -> Option<Clip> {
    read_changed(owner, &mut 0)
}

/// Several notifications may refer to the same clipboard contents. Check while
/// open, before copying or decoding a potentially large bitmap. Zero is unknown.
pub fn read_changed(owner: isize, last: &mut u32) -> Option<Clip> {
    read_changed_filtered(owner, last, &[])
}

pub fn read_changed_filtered(owner: isize, last: &mut u32, skip_apps: &[String]) -> Option<Clip> {
    unsafe {
        let _open = Open::new(owner)?;
        let sequence = GetClipboardSequenceNumber();
        if sequence != 0 && sequence == *last {
            return None;
        }
        let clip = read_open(skip_apps)?;
        *last = GetClipboardSequenceNumber();
        Some(clip)
    }
}

fn read_dword(name: PCWSTR) -> Option<u32> {
    unsafe {
        let fmt = RegisterClipboardFormatW(name);
        if IsClipboardFormatAvailable(fmt).is_err() {
            return None;
        }
        let b = bytes(fmt, MAX_META_BYTES)?;
        b.get(..4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
    }
}

fn read_open(skip_apps: &[String]) -> Option<Clip> {
    unsafe {
        let has = |f: u32| IsClipboardFormatAvailable(f).is_ok();
        let has_exclude = has(RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")));
        let has_ignore = has(RegisterClipboardFormatW(w!("Clipboard Viewer Ignore")));
        let has_internal = has(RegisterClipboardFormatW(INTERNAL_FORMAT));
        let can_include = read_dword(w!("CanIncludeInClipboardHistory"));
        let can_upload = read_dword(w!("CanUploadToCloudClipboard"));
        if !should_capture_meta(has_exclude, has_ignore, has_internal, can_include, can_upload) {
            return None;
        }
        if has(CF_HDROP.0 as u32) {
            let d = HDROP(GetClipboardData(CF_HDROP.0 as u32).ok()?.0);
            return Some(Clip::Files(dropped(d))).filter(|c| *c != Clip::Files(vec![]));
        }
        if has(CF_UNICODETEXT.0 as u32) {
            return text_in(HGLOBAL(GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?.0)).map(Clip::Text);
        }
        // Check owner before reading potentially large image payloads.
        let png = RegisterClipboardFormatW(PNG);
        if has(png) || has(CF_DIB.0 as u32) {
            let prog = owner_program();
            if is_skipped_owner(prog.as_deref(), skip_apps) {
                return None;
            }
        }
        // The usual bitmap knows nothing of transparency.
        if let Some(b) = has(png).then(|| bytes(png, MAX_IMAGE_BYTES)).flatten().filter(|b| b.starts_with(b"\x89PNG\r\n\x1a\n")) {
            return Some(Clip::Png(b));
        }
        if has(CF_DIB.0 as u32) {
            return dib(&bytes(CF_DIB.0 as u32, MAX_IMAGE_BYTES)?).map(Clip::Image);
        }
        None
    }
}

/// Paths carried by a drag or a file copy; none if there are too many.
pub fn dropped(d: HDROP) -> Vec<String> {
    unsafe {
        let n = DragQueryFileW(d, u32::MAX, None);
        if n > MOST_FILES {
            return vec![];
        }
        (0..n)
            .map(|i| {
                let mut b = vec![0u16; DragQueryFileW(d, i, None) as usize + 1];
                DragQueryFileW(d, i, Some(&mut b));
                crate::util::text(&b)
            })
            .collect()
    }
}

/// A device-independent bitmap. GDI converts every variant for us.
fn dib(b: &[u8]) -> Option<Pixels> {
    unsafe {
        if b.len() < size_of::<BITMAPINFOHEADER>() || b.len() > MAX_IMAGE_BYTES {
            return None;
        }
        let h = std::ptr::read_unaligned(b.as_ptr() as *const BITMAPINFOHEADER);
        let (w, rows) = (h.biWidth, h.biHeight.unsigned_abs());
        if h.biSize < 40 || w <= 0 || rows == 0 || !crate::image::valid_dimensions(w as u32, rows, MAX_PNG_DIM, MAX_IMAGE_BYTES) || !matches!(h.biBitCount, 8 | 16 | 24 | 32) {
            return None;
        }
        let colors = if h.biBitCount <= 8 {
            if h.biClrUsed > 0 {
                h.biClrUsed.min(256)
            } else {
                1 << h.biBitCount
            }
        } else {
            h.biClrUsed.min(256)
        };
        let masks = if h.biCompression == BI_BITFIELDS.0 && h.biSize == 40 { 12usize } else { 0 };
        let start = (h.biSize as usize).checked_add(masks)?.checked_add(colors as usize * 4)?;
        let stride = (w as usize).checked_mul(h.biBitCount as usize)?.div_ceil(32).checked_mul(4)?;
        let needed = start.checked_add(stride.checked_mul(rows as usize)?)?;
        if b.len() < needed {
            return None;
        }
        let dc = GetDC(None);
        let bmp = CreateDIBitmap(dc, Some(&h), CBM_INIT as u32, Some(b.as_ptr().add(start) as _), Some(b.as_ptr() as *const BITMAPINFO), DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        let mut p = crate::image::from_hbitmap(bmp)?;
        let _ = DeleteObject(bmp.into());
        p.bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|q| q[3] = 255);
        Some(p)
    }
}

/// The picture on white paper, from the bottom row up.
fn as_dib(p: &Pixels) -> Vec<u8> {
    let h = BITMAPINFOHEADER { biSize: 40, biWidth: p.w as i32, biHeight: p.h as i32, biPlanes: 1, biBitCount: 32, ..Default::default() };
    let mut b = Vec::with_capacity(40 + p.bgra.len());
    b.extend_from_slice(unsafe { std::slice::from_raw_parts(&h as *const _ as *const u8, 40) });
    for row in p.bgra.chunks_exact(p.w as usize * 4).rev() {
        b.extend(row.as_chunks::<4>().0.iter().flat_map(|q| {
            let rest = 255 - q[3];
            [q[0].saturating_add(rest), q[1].saturating_add(rest), q[2].saturating_add(rest), 255]
        }));
    }
    b
}
struct GlobalGuard(Option<HGLOBAL>);
impl GlobalGuard {
    fn disarm(&mut self) {
        self.0 = None;
    }
}
impl Drop for GlobalGuard {
    fn drop(&mut self) {
        if let Some(g) = self.0.take() {
            unsafe {
                let _ = GlobalFree(Some(g));
            }
        }
    }
}

unsafe fn put_with(format: u32, data: &[u8], setter: impl FnOnce(u32, HANDLE) -> bool) -> bool {
    unsafe {
        let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1)) else { return false };
        let mut guard = GlobalGuard(Some(g));
        let p = GlobalLock(g) as *mut u8;
        if p.is_null() {
            return false;
        }
        if !data.is_empty() {
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        } else {
            *p = 0;
        }
        let _ = GlobalUnlock(g);
        if setter(format, HANDLE(g.0)) {
            guard.disarm();
            true
        } else {
            false
        }
    }
}

fn put(format: u32, data: &[u8]) -> bool {
    unsafe { put_with(format, data, |fmt, handle| SetClipboardData(fmt, Some(handle)).is_ok()) }
}

pub fn write(owner: isize, c: &Clip) -> bool {
    write_with_privacy(owner, c, false)
}

pub fn write_with_privacy(owner: isize, c: &Clip, private: bool) -> bool {
    unsafe {
        let Some(_open) = Open::new(owner) else { return false };
        let _ = EmptyClipboard();
        let wrote = match c {
            Clip::Text(t) => put(CF_UNICODETEXT.0 as u32, &t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<_>>()),
            Clip::Files(f) => {
                // DROPFILES: offset 20, unicode names, a double zero at the end.
                let mut b = vec![0u8; 20];
                b[0] = 20;
                b[16] = 1;
                b.extend(f.iter().flat_map(|f| f.encode_utf16().chain([0])).chain([0]).flat_map(u16::to_le_bytes));
                put(CF_HDROP.0 as u32, &b)
            }
            Clip::Image(p) => put(CF_DIB.0 as u32, &as_dib(p)),
            // Both, because half of all programs know only one of them.
            Clip::Png(b) => {
                let Ok(p) = crate::image::decode_bounded(b, MAX_PNG_DIM) else { return false };
                let plain = put(CF_DIB.0 as u32, &as_dib(&p));
                put(RegisterClipboardFormatW(PNG), b) || plain
            }
        };
        if wrote {
            if private {
                for (name, bytes) in private_markers() {
                    let h = windows::core::HSTRING::from(name);
                    let _ = put(RegisterClipboardFormatW(PCWSTR(h.as_ptr())), &bytes);
                }
            }
            let _ = put(RegisterClipboardFormatW(INTERNAL_FORMAT), &[0]);
        }
        wrote
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transparent_pictures_lie_on_white() {
        // Clear, half red (premultiplied), solid blue, above a row of black.
        let top = [[0, 0, 0, 0], [0, 0, 128, 128], [255, 0, 0, 255]];
        let p = Pixels { w: 3, h: 2, bgra: top.into_iter().chain([[0, 0, 0, 255]; 3]).flatten().collect() };
        let back = dib(&as_dib(&p)).unwrap();
        let want = [[255, 255, 255, 255], [127, 127, 255, 255], [255, 0, 0, 255]];
        assert_eq!((back.w, back.h), (3, 2));
        assert_eq!(back.bgra, want.into_iter().chain([[0, 0, 0, 255]; 3]).flatten().collect::<Vec<u8>>());
    }
    #[test]
    fn many_files_are_kept_whole_or_not_at_all() {
        let kept = |n: u32| {
            let paths: Vec<String> = (0..n).map(|i| format!(r"C:\Trip\{i}.jpg")).collect();
            // DROPFILES, as in `write`.
            let mut b = vec![0u8; 20];
            b[0] = 20;
            b[16] = 1;
            b.extend(paths.iter().flat_map(|p| p.encode_utf16().chain([0])).chain([0]).flat_map(u16::to_le_bytes));
            unsafe {
                let g = GlobalAlloc(GMEM_FIXED, b.len()).unwrap();
                std::ptr::copy_nonoverlapping(b.as_ptr(), g.0 as *mut u8, b.len());
                let v = dropped(HDROP(g.0));
                let _ = GlobalFree(Some(g));
                (v == paths, v.len())
            }
        };
        assert_eq!(kept(800), (true, 800));
        assert_eq!(kept(MOST_FILES), (true, 2000));
        assert_eq!(kept(MOST_FILES + 1), (false, 0));
    }
    #[test]
    fn copy_bounded_rejects_empty_and_oversized_before_locking() {
        unsafe {
            assert!(copy_bounded(HGLOBAL(std::ptr::null_mut()), 16).is_none());
            let g0 = GlobalAlloc(GMEM_MOVEABLE, 0).unwrap();
            assert!(copy_bounded(g0, 16).is_none());
            let _ = GlobalFree(Some(g0));

            let g = GlobalAlloc(GMEM_MOVEABLE, 32).unwrap();
            let p = GlobalLock(g) as *mut u8;
            std::ptr::write_bytes(p, 0xAB, 32);
            let _ = GlobalUnlock(g);

            assert!(copy_bounded(g, 16).is_none(), "must reject > max_bytes");
            let ok = copy_bounded(g, 32).unwrap();
            assert_eq!(ok.len(), 32);
            assert!(ok.iter().all(|&b| b == 0xAB));
            let _ = GlobalFree(Some(g));
        }
    }
    #[test]
    fn meta_and_private_markers_enforce_cloud_history_and_internal_opt_out() {
        assert!(should_capture_meta(false, false, false, None, None));
        assert!(should_capture_meta(false, false, false, Some(1), Some(1)));
        assert!(!should_capture_meta(true, false, false, None, None));
        assert!(!should_capture_meta(false, true, false, None, None));
        assert!(!should_capture_meta(false, false, true, None, None), "GoatInternal rejected");
        assert!(!should_capture_meta(false, false, false, Some(0), None), "CanInclude == 0 rejected");
        assert!(!should_capture_meta(false, false, false, None, Some(0)), "CanUpload == 0 rejected");

        let markers = private_markers();
        let names: Vec<&str> = markers.iter().map(|(n, _)| *n).collect();
        assert!(names.contains(&"ExcludeClipboardContentFromMonitorProcessing"));
        assert!(names.contains(&"CanIncludeInClipboardHistory"));
        assert!(names.contains(&"CanUploadToCloudClipboard"));
        assert!(markers.iter().all(|(_, v)| *v == [0; 4]));
    }
    #[test]
    fn put_with_frees_hglobal_when_set_clipboard_fails() {
        unsafe {
            let mut captured = HGLOBAL(std::ptr::null_mut());
            let ok = put_with(1, b"abc", |_, h| {
                captured = HGLOBAL(h.0);
                false
            });
            assert!(!ok);
            assert!(!captured.0.is_null());
            // After GlobalFree by GlobalGuard, GlobalSize returns 0 on freed HGLOBAL.
            assert_eq!(GlobalSize(captured), 0);
        }
    }
    #[test]
    fn owner_skip_matches_filename_case_insensitively() {
        let skip = vec!["1Password.exe".to_string()];
        assert!(is_skipped_owner(Some(r"C:\Program Files\1Password\1password.exe"), &skip));
        assert!(!is_skipped_owner(Some(r"C:\Windows\System32\notepad.exe"), &skip));
        assert!(!is_skipped_owner(None, &skip));
    }
}
