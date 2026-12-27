//! Bundled image assets (compiled into the binary) and image helpers for
//! icons: decoding, downscaling, duotone tinting and PNG encoding for the
//! settings UI.

use base64::Engine;
use image::RgbaImage;
use std::path::Path;

/// Looks up a bundled icon asset by its file name (the original app maps
/// Java-style resource paths to `Assets/icons/<fileName>`).
pub fn asset_bytes(file_name: &str) -> Option<&'static [u8]> {
    match file_name.to_ascii_lowercase().as_str() {
        "settings.png" => Some(include_bytes!("../../assets/icons/settings.png")),
        "start_menu.png" => Some(include_bytes!("../../assets/icons/start_menu.png")),
        "my_computer.png" => Some(include_bytes!("../../assets/icons/my_computer.png")),
        "trash.png" => Some(include_bytes!("../../assets/icons/trash.png")),
        "trash_empty.png" => Some(include_bytes!("../../assets/icons/trash_empty.png")),
        "control.png" => Some(include_bytes!("../../assets/icons/control.png")),
        "windows_settings.png" => Some(include_bytes!("../../assets/icons/windows_settings.png")),
        "folder.png" => Some(include_bytes!("../../assets/icons/folder.png")),
        "draggable.png" => Some(include_bytes!("../../assets/icons/draggable.png")),
        "open-softwares-separator-1.png" => Some(include_bytes!("../../assets/icons/open-softwares-separator-1.png")),
        "open-softwares-separator-2.png" => Some(include_bytes!("../../assets/icons/open-softwares-separator-2.png")),
        "logo_256.png" => Some(include_bytes!("../../assets/icons/cedro/logo_256.png")),
        "logo_32.png" => Some(include_bytes!("../../assets/icons/cedro/logo_32.png")),
        _ => None,
    }
}

/// Maps a Java-style resource path (e.g. "/com/github/.../icons/settings.png")
/// to the bundled asset file name ("settings.png").
pub fn resource_file_name(java_resource_path: &str) -> String {
    java_resource_path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(java_resource_path)
        .to_string()
}

/// Bundled icon for a built-in Windows module.
pub fn windows_module_icon_bytes(module_id: &str) -> Option<&'static [u8]> {
    let file = match module_id {
        "start" => "start_menu.png",
        "mypc" => "my_computer.png",
        "trash" => "trash.png",
        "ctrlpnl" => "control.png",
        "pconfig" => "windows_settings.png",
        _ => return None,
    };
    asset_bytes(file)
}

fn decode_bytes(bytes: &[u8]) -> Option<RgbaImage> {
    image::load_from_memory(bytes).ok().map(|d| d.to_rgba8())
}

fn decode_file(path: &Path) -> Option<RgbaImage> {
    image::open(path).ok().map(|d| d.to_rgba8())
}

/// Decodes and, when larger than `max_dim`, downscales an image (keeps aspect).
fn fit_within(mut image: RgbaImage, max_dim: u32) -> RgbaImage {
    let (w, h) = (image.width(), image.height());
    let largest = w.max(h);
    if largest <= max_dim || max_dim == 0 {
        return image;
    }
    let scale = max_dim as f32 / largest as f32;
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    image = image::imageops::resize(&image, nw, nh, image::imageops::FilterType::Triangle);
    image
}

/// Loads a bundled asset as RGBA, downscaled to at most `max_dim` pixels.
pub fn load_asset_rgba(file_name: &str, max_dim: u32) -> Option<RgbaImage> {
    let bytes = asset_bytes(file_name)?;
    let image = decode_bytes(bytes)?;
    Some(fit_within(image, max_dim))
}

/// Loads an image file as RGBA, downscaled to at most `max_dim` pixels.
pub fn load_file_rgba(path: &Path, max_dim: u32) -> Option<RgbaImage> {
    let image = decode_file(path)?;
    Some(fit_within(image, max_dim))
}

pub fn rgba_to_pixmap(image: &RgbaImage) -> Option<tiny_skia::Pixmap> {
    let mut pixmap = tiny_skia::Pixmap::new(image.width(), image.height())?;
    // tiny-skia expects premultiplied RGBA.
    for (i, px) in image.as_raw().chunks_exact(4).enumerate() {
        let a = px[3] as u32;
        let d = pixmap.data_mut();
        d[i * 4] = ((px[0] as u32 * a + 127) / 255) as u8;
        d[i * 4 + 1] = ((px[1] as u32 * a + 127) / 255) as u8;
        d[i * 4 + 2] = ((px[2] as u32 * a + 127) / 255) as u8;
        d[i * 4 + 3] = px[3];
    }
    Some(pixmap)
}

/// iOS-style duotone tint: every pixel keeps its alpha and luminance, but its
/// hue is replaced by the tint color (`result = tint * luminance`, per pixel).
pub fn tint_rgba(image: &RgbaImage, tint: [u8; 3]) -> RgbaImage {
    let mut out = RgbaImage::new(image.width(), image.height());
    let tr = tint[0] as u32;
    let tg = tint[1] as u32;
    let tb = tint[2] as u32;
    for (dst, src) in out.pixels_mut().zip(image.pixels()) {
        let a = src[3];
        if a == 0 {
            *dst = image::Rgba([0, 0, 0, 0]);
            continue;
        }
        let lum = (src[0] as u32 + src[1] as u32 + src[2] as u32) / 3;
        let r = ((tr * lum) / 255).min(255) as u8;
        let g = ((tg * lum) / 255).min(255) as u8;
        let b = ((tb * lum) / 255).min(255) as u8;
        *dst = image::Rgba([r, g, b, a]);
    }
    out
}

/// Parses `"r, g, b"` (config.json form) into RGB bytes; missing/invalid parts are 0.
pub fn parse_rgb(rgb: &str) -> [u8; 3] {
    let parts: Vec<&str> = rgb.split(',').map(str::trim).filter(|p| !p.is_empty()).collect();
    let get = |i: usize| parts.get(i).and_then(|p| p.parse::<u8>().ok()).unwrap_or(0);
    [get(0), get(1), get(2)]
}

pub fn format_rgb(rgb: [u8; 3]) -> String {
    format!("{}, {}, {}, ", rgb[0], rgb[1], rgb[2])
}

/// Encodes an RGBA image as PNG bytes.
pub fn encode_png(image: &RgbaImage) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// Small PNG thumbnail as a data URL for the settings web UI.
pub fn data_url_from_file(path: &Path, max_dim: u32) -> Option<String> {
    let image = load_file_rgba(path, max_dim)?;
    data_url_from_image(&image)
}

pub fn data_url_from_asset(file_name: &str, max_dim: u32) -> Option<String> {
    let image = load_asset_rgba(file_name, max_dim)?;
    data_url_from_image(&image)
}

pub fn data_url_from_image(image: &RgbaImage) -> Option<String> {
    let png = encode_png(image)?;
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_assets_decode() {
        for name in [
            "settings.png", "start_menu.png", "my_computer.png", "trash.png", "trash_empty.png", "control.png", "windows_settings.png",
            "folder.png", "open-softwares-separator-1.png", "open-softwares-separator-2.png", "logo_256.png", "logo_32.png",
        ] {
            let img = load_asset_rgba(name, 256).unwrap_or_else(|| panic!("asset {name}"));
            assert!(img.width() > 0 && img.height() > 0);
        }
        assert!(asset_bytes("nope.png").is_none());
        assert_eq!(resource_file_name("/com/github/arthurdeka/cedromoderndock/icons/settings.png"), "settings.png");
    }

    #[test]
    fn tint_preserves_alpha_and_luminance_shading() {
        let mut img = RgbaImage::new(2, 2);
        img.put_pixel(0, 0, image::Rgba([255, 255, 255, 255]));
        img.put_pixel(1, 0, image::Rgba([0, 0, 0, 255]));
        img.put_pixel(0, 1, image::Rgba([128, 128, 128, 100]));
        img.put_pixel(1, 1, image::Rgba([200, 100, 50, 0]));
        let out = tint_rgba(&img, [0, 80, 140]);
        assert_eq!(*out.get_pixel(0, 0), image::Rgba([0, 80, 140, 255]));
        assert_eq!(*out.get_pixel(1, 0), image::Rgba([0, 0, 0, 255]));
        assert_eq!(out.get_pixel(0, 1)[3], 100);
        assert_eq!(out.get_pixel(0, 1)[1], ((80u32 * 128) / 255) as u8);
        assert_eq!(*out.get_pixel(1, 1), image::Rgba([0, 0, 0, 0]));
    }

    #[test]
    fn rgb_helpers() {
        assert_eq!(parse_rgb("0, 80, 140"), [0, 80, 140]);
        assert_eq!(parse_rgb("0, 0, 0, "), [0, 0, 0]);
        assert_eq!(parse_rgb("bad"), [0, 0, 0]);
        assert_eq!(parse_rgb("10, 20, 30, "), [10, 20, 30]);
        assert_eq!(format_rgb([1, 2, 3]), "1, 2, 3, ");
    }
}
