//! Text layout and rasterization through DirectWrite.
//!
//! DirectWrite provides native Windows text shaping and font fallback for all
//! 21 UI languages. Layouts are created in physical pixels. Drawing uses a
//! custom `IDWriteTextRenderer`: each glyph run is rasterized by DirectWrite's
//! `IDWriteGlyphRunAnalysis` into an 8-bit coverage texture which is then
//! blended directly into the target tiny-skia pixmap. No Direct2D or GDI
//! device is involved, so text rendering costs almost no memory.

use crate::theme::ThemeColor;
use tiny_skia::Pixmap;
use windows::core::{implement, BOOL, PCWSTR};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteGlyphRunAnalysis, IDWriteInlineObject, IDWritePixelSnapping_Impl, IDWriteTextFormat,
    IDWriteTextLayout, IDWriteTextRenderer, IDWriteTextRenderer_Impl, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_GLYPH_RUN, DWRITE_GLYPH_RUN_DESCRIPTION, DWRITE_MATRIX,
    DWRITE_MEASURING_MODE, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_RENDERING_MODE_NATURAL,
    DWRITE_STRIKETHROUGH, DWRITE_TEXTURE_CLEARTYPE_3x1, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_UNDERLINE, DWRITE_WORD_WRAPPING_NO_WRAP,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontWeight {
    Regular,
    Medium,
    SemiBold,
    Bold,
}

impl FontWeight {
    fn to_dwrite(self) -> DWRITE_FONT_WEIGHT {
        match self {
            FontWeight::Regular => DWRITE_FONT_WEIGHT(400),
            FontWeight::Medium => DWRITE_FONT_WEIGHT(500),
            FontWeight::SemiBold => DWRITE_FONT_WEIGHT(600),
            FontWeight::Bold => DWRITE_FONT_WEIGHT(700),
        }
    }
}

pub struct TextLayout {
    layout: IDWriteTextLayout,
    width: f32,
    height: f32,
}

impl TextLayout {
    pub fn width(&self) -> f32 {
        self.width
    }
    pub fn height(&self) -> f32 {
        self.height
    }
}

/// Custom DirectWrite renderer that blends glyph runs directly into a
/// premultiplied RGBA pixmap.
#[implement(IDWriteTextRenderer)]
struct GlyphRenderer {
    dwrite: IDWriteFactory,
    data: usize,
    width: i32,
    height: i32,
    color: ThemeColor,
    origin_x: f32,
    origin_y: f32,
}

impl GlyphRenderer {
    fn blend_run(&self, baseline_x: f32, baseline_y: f32, glyph_run: *const DWRITE_GLYPH_RUN) {
        if glyph_run.is_null() || self.data == 0 || self.color.a == 0 {
            return;
        }
        let bx = self.origin_x + baseline_x;
        let by = self.origin_y + baseline_y;
        let analysis: IDWriteGlyphRunAnalysis = match unsafe {
            self.dwrite.CreateGlyphRunAnalysis(
                glyph_run,
                1.0,
                None,
                DWRITE_RENDERING_MODE_NATURAL,
                DWRITE_MEASURING_MODE_NATURAL,
                bx,
                by,
            )
        } {
            Ok(a) => a,
            Err(_) => return,
        };
        let rect = match unsafe { analysis.GetAlphaTextureBounds(DWRITE_TEXTURE_CLEARTYPE_3x1) } {
            Ok(r) => r,
            Err(_) => return,
        };
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w <= 0 || h <= 0 {
            return;
        }
        // ClearType alpha textures store 3 subpixel coverage bytes per pixel.
        let mut alpha = vec![0u8; (w as usize).saturating_mul(h as usize).saturating_mul(3)];
        if unsafe { analysis.CreateAlphaTexture(DWRITE_TEXTURE_CLEARTYPE_3x1, &rect, &mut alpha) }.is_err() {
            return;
        }
        let color_a = self.color.a as f32 / 255.0;
        let cr = self.color.r as f32 / 255.0 * color_a;
        let cg = self.color.g as f32 / 255.0 * color_a;
        let cb = self.color.b as f32 / 255.0 * color_a;
        let dst = unsafe { std::slice::from_raw_parts_mut(self.data as *mut u8, (self.width as usize) * (self.height as usize) * 4) };
        for row in 0..h {
            let py = rect.top + row;
            if py < 0 || py >= self.height {
                continue;
            }
            for col in 0..w {
                let px = rect.left + col;
                if px < 0 || px >= self.width {
                    continue;
                }
                let ai = ((row * w + col) * 3) as usize;
                let cov = (alpha[ai] as u32 + alpha[ai + 1] as u32 + alpha[ai + 2] as u32) as f32 / (3.0 * 255.0);
                if cov <= 0.0 {
                    continue;
                }
                let a = cov * color_a;
                let idx = ((py as usize) * (self.width as usize) + px as usize) * 4;
                let inv = 1.0 - a;
                let d0 = dst[idx] as f32 / 255.0;
                let d1 = dst[idx + 1] as f32 / 255.0;
                let d2 = dst[idx + 2] as f32 / 255.0;
                let d3 = dst[idx + 3] as f32 / 255.0;
                let out_a = a + d3 * inv;
                let out_r = cr * cov + d0 * inv;
                let out_g = cg * cov + d1 * inv;
                let out_b = cb * cov + d2 * inv;
                dst[idx] = (out_r * 255.0).round().clamp(0.0, 255.0) as u8;
                dst[idx + 1] = (out_g * 255.0).round().clamp(0.0, 255.0) as u8;
                dst[idx + 2] = (out_b * 255.0).round().clamp(0.0, 255.0) as u8;
                dst[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

impl IDWritePixelSnapping_Impl for GlyphRenderer_Impl {
    fn IsPixelSnappingDisabled(&self, _clientdrawingcontext: *const core::ffi::c_void) -> windows::core::Result<BOOL> {
        Ok(BOOL(0))
    }
    fn GetCurrentTransform(&self, _clientdrawingcontext: *const core::ffi::c_void, transform: *mut DWRITE_MATRIX) -> windows::core::Result<()> {
        if !transform.is_null() {
            unsafe {
                *transform = DWRITE_MATRIX {
                    m11: 1.0,
                    m12: 0.0,
                    m21: 0.0,
                    m22: 1.0,
                    dx: 0.0,
                    dy: 0.0,
                };
            }
        }
        Ok(())
    }
    fn GetPixelsPerDip(&self, _clientdrawingcontext: *const core::ffi::c_void) -> windows::core::Result<f32> {
        Ok(1.0)
    }
}

impl IDWriteTextRenderer_Impl for GlyphRenderer_Impl {
    fn DrawGlyphRun(
        &self,
        _clientdrawingcontext: *const core::ffi::c_void,
        baselineoriginx: f32,
        baselineoriginy: f32,
        _measuringmode: DWRITE_MEASURING_MODE,
        glyphrun: *const DWRITE_GLYPH_RUN,
        _glyphrundescription: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _clientdrawingeffect: windows::core::Ref<'_, windows::core::IUnknown>,
    ) -> windows::core::Result<()> {
        self.blend_run(baselineoriginx, baselineoriginy, glyphrun);
        Ok(())
    }

    fn DrawUnderline(
        &self,
        _clientdrawingcontext: *const core::ffi::c_void,
        _baselineoriginx: f32,
        _baselineoriginy: f32,
        _underline: *const DWRITE_UNDERLINE,
        _clientdrawingeffect: windows::core::Ref<'_, windows::core::IUnknown>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn DrawStrikethrough(
        &self,
        _clientdrawingcontext: *const core::ffi::c_void,
        _baselineoriginx: f32,
        _baselineoriginy: f32,
        _strikethrough: *const DWRITE_STRIKETHROUGH,
        _clientdrawingeffect: windows::core::Ref<'_, windows::core::IUnknown>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn DrawInlineObject(
        &self,
        _clientdrawingcontext: *const core::ffi::c_void,
        _originx: f32,
        _originy: f32,
        _inlineobject: windows::core::Ref<'_, IDWriteInlineObject>,
        _issideways: BOOL,
        _isrighttoleft: BOOL,
        _clientdrawingeffect: windows::core::Ref<'_, windows::core::IUnknown>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
}

pub struct TextEngine {
    dwrite: IDWriteFactory,
}

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

impl TextEngine {
    pub fn new() -> Option<TextEngine> {
        unsafe {
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            Some(TextEngine { dwrite })
        }
    }

    /// Creates a single-line layout. `size_px` is the font size in physical
    /// pixels. When `max_width` is set and `ellipsis` is true, overflowing text
    /// is trimmed with an ellipsis; otherwise the layout is as wide as needed.
    pub fn layout(&self, text: &str, family: &str, size_px: f32, weight: FontWeight, max_width: Option<f32>, ellipsis: bool) -> Option<TextLayout> {
        if text.is_empty() {
            return None;
        }
        unsafe {
            let family_w = utf16(family);
            let locale_w = utf16("en-us");
            let format: IDWriteTextFormat = self
                .dwrite
                .CreateTextFormat(
                    PCWSTR(family_w.as_ptr()),
                    None,
                    weight.to_dwrite(),
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size_px,
                    PCWSTR(locale_w.as_ptr()),
                )
                .ok()?;
            let _ = format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            let _ = format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            if ellipsis && max_width.is_some() {
                let trimming = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                if let Ok(sign) = self.dwrite.CreateEllipsisTrimmingSign(&format) {
                    let _ = format.SetTrimming(&trimming, Some(&sign));
                }
            }
            let text_w: Vec<u16> = text.encode_utf16().collect();
            let box_w = max_width.unwrap_or(100_000.0);
            let box_h = 100_000.0;
            let layout: IDWriteTextLayout = self.dwrite.CreateTextLayout(&text_w, &format, box_w, box_h).ok()?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut metrics).ok()?;
            let width = if ellipsis && max_width.is_some() {
                metrics.width.min(box_w)
            } else {
                metrics.widthIncludingTrailingWhitespace
            };
            Some(TextLayout {
                layout,
                width,
                height: metrics.height,
            })
        }
    }

    /// Blends `layout` into `pixmap` with its top-left corner at `(x, y)` in
    /// physical pixels. The pixmap stores premultiplied RGBA, matching the
    /// coverage blending in the glyph renderer.
    pub fn draw(&self, pixmap: &mut Pixmap, x: f32, y: f32, layout: &TextLayout, color: ThemeColor) -> bool {
        if color.a == 0 {
            return true;
        }
        let w = pixmap.width() as i32;
        let h = pixmap.height() as i32;
        let renderer: IDWriteTextRenderer = GlyphRenderer {
            dwrite: self.dwrite.clone(),
            data: pixmap.data_mut().as_mut_ptr() as usize,
            width: w,
            height: h,
            color,
            origin_x: x,
            origin_y: y,
        }
        .into();
        // The layout origin is (0, 0); x/y are added inside the renderer so the
        // glyph-run baseline coordinates stay relative to the layout box.
        unsafe { layout.layout.Draw(None, &renderer, 0.0, 0.0) }.is_ok()
    }

    /// Measures natural text size (physical pixels).
    #[allow(dead_code)]
    pub fn measure(&self, text: &str, family: &str, size_px: f32, weight: FontWeight) -> (f32, f32) {
        match self.layout(text, family, size_px, weight, None, false) {
            Some(l) => (l.width, l.height),
            None => (0.0, 0.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_text_into_pixmap_at_origin() {
        let Some(engine) = TextEngine::new() else { return };
        let layout = engine.layout("Hello, dock!", "Segoe UI", 24.0, FontWeight::SemiBold, None, false).unwrap();
        assert!(layout.width() > 50.0, "width={}", layout.width());
        assert!(layout.height() > 20.0 && layout.height() < 60.0, "height={}", layout.height());
        let mut pix = Pixmap::new(240, 80).unwrap();
        assert!(engine.draw(&mut pix, 40.0, 20.0, &layout, ThemeColor::white()));
        let mut min_x = 9999i32;
        let mut min_y = 9999i32;
        let mut max_x = -1i32;
        let mut max_y = -1i32;
        let mut ink = 0;
        for y in 0..80 {
            for x in 0..240 {
                let px = pix.pixel(x, y).unwrap();
                if px.alpha() > 0 {
                    ink += 1;
                    min_x = min_x.min(x as i32);
                    min_y = min_y.min(y as i32);
                    max_x = max_x.max(x as i32);
                    max_y = max_y.max(y as i32);
                }
            }
        }
        eprintln!("ink={ink} bbox=({min_x},{min_y})..({max_x},{max_y}) layout={}x{}", layout.width(), layout.height());
        assert!(ink > 100, "expected glyph pixels");
        // Ink must be positioned near the requested origin (40, 20), allowing
        // for glyph side bearings and ascent.
        assert!(min_x >= 38 && min_x < 90, "min_x={min_x}");
        assert!(min_y >= 18 && min_y < 50, "min_y={min_y}");
        assert!(max_x <= 40 + layout.width() as i32 + 2, "max_x={max_x}");
        assert!(max_y <= 20 + layout.height() as i32 + 4, "max_y={max_y}");
    }
}
