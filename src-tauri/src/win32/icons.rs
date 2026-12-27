//! Icon extraction and disk cache under `%APPDATA%\CedroModernDock\iconsCache`.
//! Cache file names are identical to the original app (SHA-256 of the source
//! path), so an existing cache is reused as-is.
//!
//! Resolution order for programs: cached PNG (256 px extracted from the exe
//! resource via `PrivateExtractIcons`), then the running window's own icon
//! (`WM_GETICON` / class icon), then the AppX manifest logo.

use super::util::wide;
use crate::paths;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{HWND, WPARAM};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHGetImageList, SHFILEINFOW, SHGFI_SYSICONINDEX, SHIL_JUMBO};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetClassLongPtrW, GetIconInfo, PrivateExtractIconsW, SendMessageW, GCLP_HICON, HICON, ICONINFO, ICON_BIG,
    ICON_SMALL2, WM_GETICON,
};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;

const ICON_SIZE: i32 = 256;

pub fn cache_dir() -> PathBuf {
    let dir = paths::icons_cache_dir();
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn hashed_name(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn cached_program_icon_path(exe_path: &str) -> PathBuf {
    cache_dir().join(format!("program_{}.png", hashed_name(exe_path)))
}

pub fn cached_folder_icon_path(folder_path: &str) -> PathBuf {
    cache_dir().join(format!("folder_v3_{}.png", hashed_name(folder_path)))
}

fn save_png(path: &Path, image: &image::RgbaImage) -> bool {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let ok = image.save(path).is_ok();
    ok && std::fs::metadata(path).map(|m| m.len() > 0).unwrap_or(false)
}

/// Extracts the 256 px icon resource of an executable as an RGBA image.
fn extract_icon_image(exe_path: &str) -> Option<image::RgbaImage> {
    let w = wide(exe_path);
    if w.len() > 260 {
        return None;
    }
    let mut file_buf = [0u16; 260];
    file_buf[..w.len()].copy_from_slice(&w);
    let mut icons = [HICON::default(); 1];
    let mut ids = [0u32; 1];
    // windows-rs derives `nIcons` from the length of the output slice.
    let extracted = unsafe { PrivateExtractIconsW(&file_buf, 0, ICON_SIZE, ICON_SIZE, Some(&mut icons), Some(ids.as_mut_ptr()), 0) };
    if extracted == 0 || icons[0].0.is_null() {
        return None;
    }
    let image = hicon_to_rgba(icons[0]);
    unsafe {
        let _ = DestroyIcon(icons[0]);
    }
    image
}

/// Extracts the 256 px icon resource of an executable into the cache.
pub fn extract_and_cache_icon(exe_path: &str) -> Option<PathBuf> {
    let cached = cached_program_icon_path(exe_path);
    if cached.is_file() {
        return Some(cached);
    }
    let image = extract_icon_image(exe_path)?;
    if save_png(&cached, &image) { Some(cached) } else { None }
}

/// Extracts the shell's jumbo folder icon into the cache.
pub fn extract_and_cache_folder_icon(folder_path: &str) -> Option<PathBuf> {
    let cached = cached_folder_icon_path(folder_path);
    if cached.is_file() {
        return Some(cached);
    }
    if !Path::new(folder_path).is_dir() {
        return None;
    }
    let image = extract_folder_icon(folder_path)?;
    if save_png(&cached, &image) { Some(cached) } else { None }
}

fn extract_folder_icon(folder_path: &str) -> Option<image::RgbaImage> {
    let w = wide(folder_path);
    let mut shfi = SHFILEINFOW::default();
    let result = unsafe {
        SHGetFileInfoW(
            windows::core::PCWSTR(w.as_ptr()),
            FILE_ATTRIBUTE_DIRECTORY,
            Some(&mut shfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX,
        )
    };
    if result == 0 {
        return None;
    }
    let image_list: IImageList = unsafe { SHGetImageList(SHIL_JUMBO as i32).ok()? };
    let hicon = unsafe { image_list.GetIcon(shfi.iIcon, ILD_TRANSPARENT.0).ok()? };
    let image = hicon_to_rgba(hicon);
    unsafe {
        let _ = DestroyIcon(hicon);
    }
    image
}

/// Fallback for modern/UWP apps: grabs the running window's own icon
/// (`WM_GETICON`, falling back to the class icon). The HICON is owned by the
/// window and never destroyed here.
pub fn extract_and_cache_window_icon(exe_path: &str, window_handle: isize) -> Option<PathBuf> {
    if window_handle == 0 {
        return None;
    }
    let cached = cached_program_icon_path(exe_path);
    if cached.is_file() {
        return Some(cached);
    }
    let hwnd = HWND(window_handle as *mut core::ffi::c_void);
    let mut hicon = unsafe { SendMessageW(hwnd, WM_GETICON, Some(WPARAM(ICON_BIG as usize)), None).0 as *mut core::ffi::c_void };
    if hicon.is_null() {
        hicon = unsafe { GetClassLongPtrW(hwnd, GCLP_HICON) as *mut core::ffi::c_void };
    }
    if hicon.is_null() {
        hicon = unsafe { SendMessageW(hwnd, WM_GETICON, Some(WPARAM(ICON_SMALL2 as usize)), None).0 as *mut core::ffi::c_void };
    }
    if hicon.is_null() {
        return None;
    }
    let image = hicon_to_rgba(HICON(hicon))?;
    if save_png(&cached, &image) { Some(cached) } else { None }
}

/// Fallback for UWP/AppX apps: reads the `Square44x44Logo` asset (with scale
/// variants) from the package manifest and copies it into the icon cache.
pub fn extract_and_cache_appx_icon(exe_path: &str) -> Option<PathBuf> {
    let cached = cached_program_icon_path(exe_path);
    if cached.is_file() {
        return Some(cached);
    }
    let asset = resolve_appx_logo_asset(exe_path)?;
    let _ = std::fs::create_dir_all(cache_dir());
    std::fs::copy(&asset, &cached).ok()?;
    if std::fs::metadata(&cached).map(|m| m.len() > 0).unwrap_or(false) {
        Some(cached)
    } else {
        None
    }
}

fn resolve_appx_logo_asset(exe_path: &str) -> Option<PathBuf> {
    let mut dir = Path::new(exe_path).parent()?.to_path_buf();
    let mut root = None;
    for _ in 0..5 {
        if dir.join("AppxManifest.xml").is_file() {
            root = Some(dir.clone());
            break;
        }
        match dir.parent() {
            Some(p) => dir = p.to_path_buf(),
            None => break,
        }
    }
    let root = root?;
    let xml = std::fs::read_to_string(root.join("AppxManifest.xml")).ok()?;
    let doc = roxmltree::Document::parse(&xml).ok()?;
    let visual = doc.descendants().find(|n| n.is_element() && n.tag_name().name() == "VisualElements");
    let mut rel_path: Option<String> = None;
    if let Some(ve) = visual {
        for attr in ["Square44x44Logo", "Square150x150Logo", "Square71x71Logo"] {
            if let Some(v) = ve.attribute(attr)
                && !v.is_empty()
            {
                rel_path = Some(v.to_string());
                break;
            }
        }
    }
    if rel_path.is_none() {
        if let Some(logo) = doc.descendants().find(|n| n.is_element() && n.tag_name().name() == "Logo") {
            rel_path = logo.text().map(|t| t.trim().to_string());
        }
    }
    let rel = rel_path.filter(|s| !s.is_empty())?;
    let rel_win = rel.replace('/', "\\");
    let base_path = root.join(rel_win);
    let dir = base_path.parent()?.to_path_buf();
    let file_name = base_path.file_name()?.to_string_lossy().to_string();
    let (stem, ext) = match file_name.rfind('.') {
        Some(i) => (&file_name[..i], &file_name[i..]),
        None => (file_name.as_str(), ""),
    };
    if base_path.is_file() {
        return Some(base_path);
    }
    for scale in [400, 300, 240, 200, 150, 125, 100] {
        for cand in [
            dir.join(format!("{stem}.scale-{scale}{ext}")),
            dir.join(format!("{stem}_scale-{scale}{ext}")),
        ] {
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

/// Converts an HICON into a 32-bit RGBA image, combining the color bitmap
/// with the AND mask for legacy icons that carry no alpha channel.
pub fn hicon_to_rgba(hicon: HICON) -> Option<image::RgbaImage> {
    if hicon.0.is_null() {
        return None;
    }
    let mut info = ICONINFO::default();
    unsafe { GetIconInfo(hicon, &mut info).ok()? };
    let color = info.hbmColor;
    let mask = info.hbmMask;
    // `GetDIBits` requires a real device context: a NULL HDC returns 0 lines,
    // which silently broke extraction for most modern 256 px icons.
    let hdc = unsafe { GetDC(None) };

    let result = (|| -> Option<image::RgbaImage> {
        if hdc.0.is_null() || color.0.is_null() {
            return None;
        }
        let mut bmp = BITMAP::default();
        let got = unsafe { GetObjectW(HGDIOBJ(color.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut bmp as *mut BITMAP as *mut core::ffi::c_void)) };
        if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
            return None;
        }
        let w = bmp.bmWidth;
        let h = bmp.bmHeight.abs();

        // Color bitmap: 32bpp top-down BGRA.
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h; // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        let lines = unsafe {
            GetDIBits(
                hdc,
                color,
                0,
                h as u32,
                Some(pixels.as_mut_ptr() as *mut core::ffi::c_void),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        };
        if lines == 0 {
            return None;
        }
        let has_alpha = pixels.chunks_exact(4).any(|p| p[3] != 0);

        let mut out = image::RgbaImage::new(w as u32, h as u32);
        if has_alpha {
            for (i, px) in pixels.chunks_exact(4).enumerate() {
                let (x, y) = ((i as i32 % w) as u32, (i as i32 / w) as u32);
                out.put_pixel(x, y, image::Rgba([px[2], px[1], px[0], px[3]]));
            }
        } else {
            // Legacy icon: alpha comes from the 1bpp AND mask (1 = transparent).
            let mut mask_pixels: Vec<u8> = Vec::new();
            let mut mask_w = w;
            if !mask.0.is_null() {
                let mut mbmp = BITMAP::default();
                let mgot = unsafe { GetObjectW(HGDIOBJ(mask.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut mbmp as *mut BITMAP as *mut core::ffi::c_void)) };
                if mgot != 0 && mbmp.bmWidth > 0 {
                    // A monochrome icon has only the mask bitmap, twice as tall
                    // (AND + XOR halves); the AND mask is the top half.
                    mask_w = mbmp.bmWidth;
                    let mask_h = if color.0.is_null() { mbmp.bmHeight / 2 } else { mbmp.bmHeight };
                    let mut mbmi = BITMAPINFO::default();
                    mbmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                    mbmi.bmiHeader.biWidth = mask_w;
                    mbmi.bmiHeader.biHeight = -mask_h;
                    mbmi.bmiHeader.biPlanes = 1;
                    mbmi.bmiHeader.biBitCount = 1;
                    mbmi.bmiHeader.biCompression = BI_RGB.0;
                    let stride = ((mask_w + 31) / 32) * 4;
                    mask_pixels.resize((stride * mask_h) as usize, 0);
                    unsafe {
                        GetDIBits(
                            hdc,
                            mask,
                            0,
                            mask_h as u32,
                            Some(mask_pixels.as_mut_ptr() as *mut core::ffi::c_void),
                            &mut mbmi,
                            DIB_RGB_COLORS,
                        );
                    }
                }
            }
            for (i, px) in pixels.chunks_exact(4).enumerate() {
                let (x, y) = ((i as i32 % w) as u32, (i as i32 / w) as u32);
                let mut alpha = 255u8;
                if !mask_pixels.is_empty() && (x as i32) < mask_w {
                    let stride = (((mask_w + 31) / 32) * 4) as usize;
                    let byte = mask_pixels[y as usize * stride + (x as usize / 8)];
                    let bit = (byte >> (7 - (x as usize % 8))) & 1;
                    if bit == 1 {
                        alpha = 0;
                    }
                }
                if alpha == 0 {
                    out.put_pixel(x, y, image::Rgba([0, 0, 0, 0]));
                } else {
                    out.put_pixel(x, y, image::Rgba([px[2], px[1], px[0], 255]));
                }
            }
        }
        Some(out)
    })();

    unsafe {
        if !hdc.0.is_null() {
            let _ = ReleaseDC(None, hdc);
        }
        if !color.0.is_null() {
            let _ = DeleteObject(HGDIOBJ(color.0));
        }
        if !mask.0.is_null() {
            let _ = DeleteObject(HGDIOBJ(mask.0));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_256px_icon_with_alpha_from_exe_resources() {
        let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let shell = root.join("System32").join("shell32.dll");
        let image = extract_icon_image(&shell.to_string_lossy()).expect("shell32.dll icon resource");
        assert_eq!((image.width(), image.height()), (256, 256));
        assert!(image.pixels().any(|px| px[3] > 0), "icon has visible pixels");
        assert!(image.pixels().any(|px| px[3] == 0), "icon keeps transparent pixels");
    }

    #[test]
    fn missing_file_yields_no_icon() {
        let missing = std::env::temp_dir().join("cedro_icon_missing_file.exe");
        assert!(extract_icon_image(&missing.to_string_lossy()).is_none());
    }
}
