//! Real previews: `IShellItemImageFactory` with `SIIGBF_THUMBNAILONLY`. Spec 02 §6.3.
//!
//! Not through the `SHGetFileInfoW` gate, and no cache of our own: the shell's thumbnail
//! cache is reused (two caches would disagree). The caller never asks for cloud placeholders
//! or offline files: touching their content starts a download.
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF, SIIGBF_THUMBNAILONLY,
};

use flexdir_core::location::Location;
use flexdir_core::state::Pixels;

use crate::com::require_sta;
use crate::shell_info::pixels;
use crate::{os_path, Cancel, Failure, Halt};

/// The contract: without it the shell hands back the type icon when there is no thumbnail,
/// and "a real thumbnail or `None`" (on which the caller's no-retry rests) breaks. The other
/// bits are 0, which is `SIIGBF_RESIZETOFIT`: the result never exceeds the request.
pub const FLAGS: SIIGBF = SIIGBF_THUMBNAILONLY;

/// A preview at most `px` square. Must be called on an STA. `None` for a missing item, a
/// folder, or a type without a thumbnail handler; `px` 0 is refused. The alpha is kept as the
/// shell gives it.
pub fn thumbnail(at: &Location, px: u32, cancel: &Cancel) -> Result<Option<Pixels>, Halt> {
    cancel.check()?;
    if px == 0 {
        return Err(Failure::Other("썸네일 크기는 양수여야 한다.".to_string()).into());
    }
    require_sta()?;
    let path = os_path(at);
    // SAFETY: NUL-terminated path; no bind context.
    let Ok(factory) = (unsafe {
        SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(PCWSTR(path.as_ptr()), None)
    }) else {
        return Ok(None);
    };
    let size = SIZE {
        cx: px as i32,
        cy: px as i32,
    };
    let mut bitmap = HBITMAP::default();
    // Raw call: S_FALSE is "no image" too, and the generated wrapper would take it as success.
    // SAFETY: `factory` is a live interface and `bitmap` a valid out-pointer.
    let hr = unsafe {
        (Interface::vtable(&factory).GetImage)(factory.as_raw(), size, FLAGS, &mut bitmap)
    };
    if hr.0 != 0 || bitmap.is_invalid() {
        if !bitmap.is_invalid() {
            // SAFETY: the bitmap is ours to delete.
            let _ = unsafe { DeleteObject(HGDIOBJ(bitmap.0)) };
        }
        return Ok(None);
    }
    let bgra = read(bitmap);
    // SAFETY: the bitmap came from GetImage and is deleted once.
    let _ = unsafe { DeleteObject(HGDIOBJ(bitmap.0)) };
    cancel.check()?;
    Ok(bgra.and_then(|(w, h, bgra)| pixels(w, h, &bgra).ok()))
}

/// The bitmap as top-down 32-bit BGRA; `None` unless every row is copied.
fn read(bitmap: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    let mut bm = BITMAP::default();
    // SAFETY: `bm` is a valid local of the size given; the DC is deleted before returning.
    unsafe {
        let read = GetObjectW(
            HGDIOBJ(bitmap.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some((&mut bm as *mut BITMAP).cast()),
        );
        // A bottom-up bitmap reports a negative height.
        let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
        if read == 0 || w <= 0 || h <= 0 {
            return None;
        }
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra = vec![0u8; w as usize * h as usize * 4];
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let rows = GetDIBits(
            dc,
            bitmap,
            0,
            h as u32,
            Some(bgra.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        (rows == h).then_some((w as u32, h as u32, bgra))
    }
}
