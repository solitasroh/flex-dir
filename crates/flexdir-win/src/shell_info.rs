//! `SHGetFileInfoW` and what comes out of it: the gate, type names, type and item icons.
//! Spec 02 §2, §5, §6.1-6.2.
//!
//! Pixels leave as core `Pixels` (RGBA, premultiplied); `HICON`, `HBITMAP` and DCs are
//! released inside the function that made them.
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, OnceLock, TryLockError};
use std::time::Duration;

use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetObjectW,
    SelectObject, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{
    SHGetFileInfoW, SHGetImageList, SHFILEINFOW, SHGFI_FLAGS, SHGFI_SYSICONINDEX, SHGFI_TYPENAME,
    SHGFI_USEFILEATTRIBUTES, SHIL_EXTRALARGE, SHIL_JUMBO, SHIL_LARGE, SHIL_SMALL,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, DrawIconEx, GetIconInfo, DI_NORMAL, HICON, ICONINFO,
};

use flexdir_core::location::Location;
use flexdir_core::state::Pixels;
use flexdir_core::text::lower;

use crate::com::require_sta;
use crate::{os_path, until_nul, Cancel, Failure, Halt};

const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
const POLL: Duration = Duration::from_millis(1);

static GATE: Mutex<()> = Mutex::new(());

/// Lets one `SHGetFileInfoW` path in at a time, process-wide. Two STA workers calling it at
/// the same moment make one of them return 0 silently (icon index -1), and the image list
/// lookup after it throws; the caller caches that failure, so the icons stayed blank for
/// good. A cancel while waiting is seen within a millisecond. A panic inside still frees it.
pub fn gated<T>(cancel: &Cancel, f: impl FnOnce() -> T) -> Result<T, Halt> {
    let _held = loop {
        cancel.check()?;
        match GATE.try_lock() {
            Ok(held) => break held,
            Err(TryLockError::Poisoned(p)) => break p.into_inner(),
            Err(TryLockError::WouldBlock) => {
                if cancel.sleep(POLL) {
                    return Err(Halt::Cancelled);
                }
            }
        }
    };
    Ok(f())
}

/// The name the shell is asked about: one that does not exist, so with
/// `SHGFI_USEFILEATTRIBUTES` no file is opened. Returns it with its attributes.
pub fn sentinel(ext: &[u16], dir: bool) -> (Vec<u16>, u32) {
    let mut name = vec![u16::from(b'x')];
    if !dir && !ext.is_empty() {
        name.push(u16::from(b'.'));
        name.extend_from_slice(ext);
    }
    let attributes = if dir {
        FILE_ATTRIBUTE_DIRECTORY
    } else {
        FILE_ATTRIBUTE_NORMAL
    };
    (name, attributes)
}

type Cache = HashMap<(Vec<u16>, bool), Arc<str>>;

/// Type names by (lowercased extension, folder), for the life of the process. A failure is
/// cached as the empty string too: once per extension holds for failures.
pub struct TypeNames<F> {
    cache: Mutex<Cache>,
    lookup: F,
}

impl<F: Fn(&[u16], bool) -> Option<String>> TypeNames<F> {
    pub fn new(lookup: F) -> TypeNames<F> {
        TypeNames {
            cache: Mutex::new(HashMap::new()),
            lookup,
        }
    }

    /// A cache hit, from any thread; rows are built off the STA.
    pub fn cached(&self, ext: &[u16], dir: bool) -> Option<Arc<str>> {
        self.lock().get(&(lower(ext), dir)).cloned()
    }

    /// Must be called on an STA for a miss. Two first requests racing for one key may both
    /// ask; the second answer overwrites an equal first.
    pub fn get(&self, ext: &[u16], dir: bool, cancel: &Cancel) -> Result<Arc<str>, Halt> {
        cancel.check()?;
        let key = (lower(ext), dir);
        if let Some(hit) = self.lock().get(&key) {
            return Ok(hit.clone());
        }
        require_sta()?;
        let found = gated(cancel, || (self.lookup)(&key.0, dir))?;
        let name: Arc<str> = Arc::from(found.unwrap_or_default());
        self.lock().insert(key, name.clone());
        Ok(name)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Cache> {
        self.cache.lock().unwrap_or_else(|p| p.into_inner())
    }
}

type Lookup = fn(&[u16], bool) -> Option<String>;

static TYPE_NAMES: LazyLock<TypeNames<Lookup>> = LazyLock::new(|| TypeNames::new(query_type_name));

/// The process cache over the real shell. Must be called on an STA for a miss.
pub fn type_name(ext: &[u16], dir: bool, cancel: &Cancel) -> Result<Arc<str>, Halt> {
    TYPE_NAMES.get(ext, dir, cancel)
}

pub fn cached_type_name(ext: &[u16], dir: bool) -> Option<Arc<str>> {
    TYPE_NAMES.cached(ext, dir)
}

/// One `SHGFI_TYPENAME` lookup, ungated; `None` when the shell returns 0. No `SHGFI_ICON`, so
/// no `HICON` is made.
pub fn query_type_name(ext: &[u16], dir: bool) -> Option<String> {
    let (mut name, attributes) = sentinel(ext, dir);
    name.push(0);
    let mut info = SHFILEINFOW::default();
    // SAFETY: NUL-terminated name; `info` is a valid local of the size given.
    let r = unsafe {
        SHGetFileInfoW(
            PCWSTR(name.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(attributes),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES,
        )
    };
    (r != 0).then(|| String::from_utf16_lossy(until_nul(&info.szTypeName)))
}

/// The smallest system image list that holds the request, from the lists' real sizes in
/// this process (they follow the system DPI: 20, 40, 60 and 256 at 120 DPI); the largest when
/// none does. Larger and shrunk wastes a 256 KB jumbo buffer; smaller and stretched is blurry.
pub fn image_list(px: u32, sizes: &[(i32, u32)]) -> i32 {
    let holds = sizes
        .iter()
        .filter(|(_, size)| *size >= px)
        .min_by_key(|(_, size)| *size);
    let largest = || sizes.iter().max_by_key(|(_, size)| *size);
    holds
        .or_else(largest)
        .map_or(SHIL_JUMBO as i32, |(list, _)| *list)
}

/// The system image lists and their icon sizes, read once: they do not change while the
/// process runs.
fn list_sizes() -> &'static [(i32, u32)] {
    static SIZES: OnceLock<Vec<(i32, u32)>> = OnceLock::new();
    SIZES.get_or_init(|| {
        let lists = [SHIL_SMALL, SHIL_LARGE, SHIL_EXTRALARGE, SHIL_JUMBO];
        let size = |list: u32| {
            // SAFETY: plain COM calls with valid out-pointers.
            let list: IImageList = unsafe { SHGetImageList(list as i32) }.ok()?;
            let (mut cx, mut cy) = (0, 0);
            unsafe { list.GetIconSize(&mut cx, &mut cy) }.ok()?;
            u32::try_from(cx).ok().map(|cx| cx.max(cy.max(0) as u32))
        };
        lists
            .iter()
            .filter_map(|&list| Some((list as i32, size(list)?)))
            .collect()
    })
}

/// Premultiplied BGRA of `w`×`h` as `px`×`px`, each pixel the average of the area it covers.
/// The renderer would shrink by skipping whole rows and columns, an icon's outline among them.
pub fn fit(w: u32, h: u32, bgra: &[u8], px: u32) -> Vec<u8> {
    if (w, h) == (px, px) {
        return bgra.to_vec();
    }
    // The spans of the source, in its pixels, that one pixel of the result covers.
    let spans = |from: u32| -> Vec<Vec<(usize, f64)>> {
        let step = f64::from(from) / f64::from(px);
        (0..px)
            .map(|i| {
                let (a, b) = (f64::from(i) * step, f64::from(i + 1) * step);
                (a.floor() as u32..(b.ceil() as u32).min(from))
                    .map(|j| {
                        let cover = (f64::from(j + 1)).min(b) - f64::from(j).max(a);
                        (j as usize, cover)
                    })
                    .filter(|(_, cover)| *cover > 0.0)
                    .collect()
            })
            .collect()
    };
    let (columns, rows) = (spans(w), spans(h));
    let mut out = Vec::with_capacity(px as usize * px as usize * 4);
    for row in &rows {
        for column in &columns {
            let (mut sum, mut area) = ([0.0f64; 4], 0.0);
            for &(y, wy) in row {
                for &(x, wx) in column {
                    let at = (y * w as usize + x) * 4;
                    for (c, total) in sum.iter_mut().enumerate() {
                        *total += f64::from(bgra[at + c]) * wx * wy;
                    }
                    area += wx * wy;
                }
            }
            out.extend(sum.map(|total| (total / area).round().min(255.0) as u8));
        }
    }
    out
}

/// Top-down BGRA from the shell as core pixels: R and B swapped, nothing else. The alpha is
/// already premultiplied (both paths go through GDI alpha blending); multiplying again would
/// darken every soft edge. Refused when the length does not match the size.
pub fn pixels(w: u32, h: u32, bgra: &[u8]) -> Result<Pixels, String> {
    if w == 0 || h == 0 {
        return Err(format!("BGRA32 폭과 높이는 양수여야 한다. {w}×{h} 이다."));
    }
    let expected = w as usize * h as usize * 4;
    if bgra.len() != expected {
        return Err(format!(
            "BGRA32 픽셀 길이가 맞지 않는다. {w}×{h} 는 {expected} 바이트여야 하는데 {} 바이트다.",
            bgra.len()
        ));
    }
    let rgba: Vec<u8> = bgra
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0], p[3]])
        .collect();
    Ok(Pixels {
        w,
        h,
        rgba: Arc::from(rgba),
    })
}

/// A legacy icon without alpha is drawn by `BitBlt`, which leaves every alpha byte 0: fully
/// invisible. So all-zero alpha becomes opaque; a truly transparent icon turns black instead.
pub fn opaque_if_blank(bgra: &mut [u8]) {
    if bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        for p in bgra.as_chunks_mut::<4>().0 {
            p[3] = 0xFF;
        }
    }
}

/// The icon for an extension, shared by every file with it. Touches no file. Must be called
/// on an STA. `None` when the shell has none; `px` 0 is refused.
pub fn type_icon(ext: &[u16], dir: bool, px: u32, cancel: &Cancel) -> Result<Option<Pixels>, Halt> {
    let (mut name, attributes) = sentinel(&lower(ext), dir);
    name.push(0);
    icon(
        &name,
        attributes,
        SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES,
        px,
        cancel,
    )
}

/// The icon the shell gives this very item (the Downloads arrow, a `desktop.ini` icon). It
/// looks at the item, so it can block on a network or cloud path: only for places counted in
/// advance, never per listed row. Must be called on an STA.
pub fn item_icon(at: &Location, px: u32, cancel: &Cancel) -> Result<Option<Pixels>, Halt> {
    icon(&os_path(at), 0, SHGFI_SYSICONINDEX, px, cancel)
}

fn icon(
    path: &[u16],
    attributes: u32,
    flags: SHGFI_FLAGS,
    px: u32,
    cancel: &Cancel,
) -> Result<Option<Pixels>, Halt> {
    cancel.check()?;
    if px == 0 {
        return Err(Failure::Other("아이콘 크기는 양수여야 한다.".to_string()).into());
    }
    require_sta()?;
    // The whole path is gated, image list and drawing included: they fail together.
    let bgra = gated(cancel, || {
        let mut info = SHFILEINFOW::default();
        // SAFETY: NUL-terminated path; `info` is a valid local of the size given.
        let r = unsafe {
            SHGetFileInfoW(
                PCWSTR(path.as_ptr()),
                FILE_FLAGS_AND_ATTRIBUTES(attributes),
                Some(&mut info),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                flags,
            )
        };
        if r == 0 {
            return None;
        }
        // The system owns the list: it is only released, never destroyed.
        // SAFETY: plain COM calls; the icon is destroyed below.
        let list: IImageList = unsafe { SHGetImageList(image_list(px, list_sizes())) }.ok()?;
        let icon = unsafe { list.GetIcon(info.iIcon, ILD_TRANSPARENT.0) }.ok()?;
        let drawn = draw(icon);
        // SAFETY: the icon came from GetIcon and is destroyed once.
        let _ = unsafe { DestroyIcon(icon) };
        drawn
    })?;
    Ok(bgra.and_then(|(w, h, mut bgra)| {
        opaque_if_blank(&mut bgra);
        pixels(px, px, &fit(w, h, &bgra, px)).ok()
    }))
}

/// The icon drawn into a top-down 32-bit DIB, as (width, height, BGRA).
fn draw(icon: HICON) -> Option<(u32, u32, Vec<u8>)> {
    let (w, h) = measure(icon)?;
    // SAFETY: every GDI object made here is selected out and deleted before returning; the
    // DIB's bits are read only after GdiFlush, while the DIB is alive.
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                // Negative: top-down rows.
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let out = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(dib) if !bits.is_null() => {
                let old = SelectObject(dc, HGDIOBJ(dib.0));
                let ok = DrawIconEx(dc, 0, 0, icon, w, h, 0, None, DI_NORMAL).is_ok();
                SelectObject(dc, old);
                // GDI batches drawing; without the flush the bits are still blank.
                let _ = GdiFlush();
                let len = w as usize * h as usize * 4;
                let copy = ok.then(|| std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec());
                let _ = DeleteObject(HGDIOBJ(dib.0));
                copy.map(|b| (w as u32, h as u32, b))
            }
            Ok(dib) => {
                let _ = DeleteObject(HGDIOBJ(dib.0));
                None
            }
            Err(_) => None,
        };
        let _ = DeleteDC(dc);
        out
    }
}

/// Width and height from the icon's bitmaps. A mask-only icon stacks AND over XOR, so its
/// height is half the mask's.
fn measure(icon: HICON) -> Option<(i32, i32)> {
    let mut info = ICONINFO::default();
    // SAFETY: `info` is a valid local; both bitmaps GetIconInfo makes are deleted here.
    unsafe {
        GetIconInfo(icon, &mut info).ok()?;
        let color = !info.hbmColor.is_invalid();
        let source = if color { info.hbmColor } else { info.hbmMask };
        let mut bm = BITMAP::default();
        let read = GetObjectW(
            HGDIOBJ(source.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some((&mut bm as *mut BITMAP).cast()),
        );
        for b in [info.hbmColor, info.hbmMask] {
            if !b.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(b.0));
            }
        }
        let h = if color { bm.bmHeight } else { bm.bmHeight / 2 };
        (read != 0 && bm.bmWidth > 0 && h > 0).then_some((bm.bmWidth, h))
    }
}
