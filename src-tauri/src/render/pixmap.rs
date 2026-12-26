//! Software 2D drawing primitives on top of tiny-skia: rounded rectangles,
//! gradients, dashed outlines, bitmaps (scaled / fitted / 9-slice) and
//! Gaussian-like blurred shadows. All coordinates are physical pixels.

use crate::theme::ThemeColor;
use crate::theme_render::ShadowSpec;
use tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path, PathBuilder, Pattern, Pixmap,
    PixmapRef, Rect, SpreadMode, Stroke, StrokeDash, Transform,
};

pub const KAPPA: f32 = 0.5522848;

pub fn sk_color(c: ThemeColor) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a)
}

/// Rounded rectangle path with uniform corner radius (clamped to half the
/// smaller side). Returns None for empty rectangles.
pub fn round_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = radius.max(0.0).min(w / 2.0).min(h / 2.0);
    let mut pb = PathBuilder::new();
    if r <= 0.01 {
        pb.move_to(x, y);
        pb.line_to(x + w, y);
        pb.line_to(x + w, y + h);
        pb.line_to(x, y + h);
        pb.close();
        return pb.finish();
    }
    let k = r * KAPPA;
    // top-left corner start
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - k, y, x + w, y + k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - k, x + w - k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + k, y + h, x, y + h - k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + k, x + k, y, x + r, y);
    pb.close();
    pb.finish()
}

pub fn fill_round_rect(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, radius: f32, color: ThemeColor) {
    if color.a == 0 {
        return;
    }
    let Some(path) = round_rect_path(x, y, w, h, radius) else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color(sk_color(color));
    paint.anti_alias = true;
    pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
}

/// Fills a rounded rectangle with a shader (gradients, patterns).
pub fn fill_round_rect_shader(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, radius: f32, shader: tiny_skia::Shader) {
    let Some(path) = round_rect_path(x, y, w, h, radius) else {
        return;
    };
    let mut paint = Paint::default();
    paint.shader = shader;
    paint.anti_alias = true;
    pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
}

/// Linear gradient rounded rectangle. `stops` are `(offset 0..1, color)`;
/// `opacity` multiplies every stop's alpha (like Avalonia's brush Opacity).
#[allow(clippy::too_many_arguments)]
pub fn fill_round_rect_gradient(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, radius: f32, stops: &[(f32, ThemeColor)], start: (f32, f32), end: (f32, f32), opacity: f32) {
    let colors: Vec<GradientStop> = stops
        .iter()
        .map(|(pos, c)| {
            let a = (c.a as f32 / 255.0 * opacity).clamp(0.0, 1.0);
            GradientStop::new(*pos, Color::from_rgba(c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0, a).unwrap_or(Color::TRANSPARENT))
        })
        .collect();
    if colors.len() < 2 {
        return;
    }
    let Some(shader) = LinearGradient::new(tiny_skia::Point::from_xy(start.0, start.1), tiny_skia::Point::from_xy(end.0, end.1), colors, SpreadMode::Pad, Transform::identity()) else {
        return;
    };
    fill_round_rect_shader(pixmap, x, y, w, h, radius, shader);
}

pub fn fill_rect(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, color: ThemeColor) {
    if w <= 0.0 || h <= 0.0 || color.a == 0 {
        return;
    }
    if let Some(rect) = Rect::from_xywh(x, y, w, h) {
        let mut paint = Paint::default();
        paint.set_color(sk_color(color));
        pixmap.fill_rect(rect, &paint, Transform::identity(), None);
    }
}

pub fn fill_circle(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32, color: ThemeColor) {
    fill_round_rect(pixmap, cx - r, cy - r, r * 2.0, r * 2.0, r, color);
}

/// Strokes a rounded rectangle outline centered on the rectangle edge (the
/// rectangle is inset by half the stroke width so the stroke stays inside).
pub fn stroke_round_rect_inside(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, radius: f32, color: ThemeColor, width: f32) {
    if width <= 0.0 || color.a == 0 || w <= width || h <= width {
        return;
    }
    let inset = width / 2.0;
    let Some(path) = round_rect_path(x + inset, y + inset, w - width, h - width, (radius - inset).max(0.0)) else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color(sk_color(color));
    paint.anti_alias = true;
    let stroke = Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    };
    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
}

/// Dashed accent outline (edit mode when icons are unlocked).
#[allow(clippy::too_many_arguments)]
pub fn stroke_round_rect_dashed(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, radius: f32, color: ThemeColor, width: f32, dash: &[f32], phase: f32) {
    if width <= 0.0 || color.a == 0 {
        return;
    }
    let inset = width / 2.0;
    let Some(path) = round_rect_path(x + inset, y + inset, w - width, h - width, (radius - inset).max(0.0)) else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color(sk_color(color));
    paint.anti_alias = true;
    let mut stroke = Stroke {
        width,
        line_cap: LineCap::Butt,
        line_join: LineJoin::Round,
        ..Default::default()
    };
    stroke.dash = StrokeDash::new(dash.to_vec(), phase);
    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
}

/// Draws `src` scaled into the destination rectangle `(dx, dy, dw, dh)`.
#[allow(clippy::too_many_arguments)]
pub fn draw_bitmap_rect(dst: &mut Pixmap, src: PixmapRef, dx: f32, dy: f32, dw: f32, dh: f32, opacity: f32, quality: FilterQuality) {
    let sw = src.width() as f32;
    let sh = src.height() as f32;
    draw_bitmap_subrect(dst, src, 0.0, 0.0, sw, sh, dx, dy, dw, dh, opacity, quality);
}

/// Draws the source sub-rectangle `(sx, sy, sw, sh)` scaled into the
/// destination rectangle `(dx, dy, dw, dh)`.
#[allow(clippy::too_many_arguments)]
pub fn draw_bitmap_subrect(dst: &mut Pixmap, src: PixmapRef, sx: f32, sy: f32, sw: f32, sh: f32, dx: f32, dy: f32, dw: f32, dh: f32, opacity: f32, quality: FilterQuality) {
    if sw <= 0.0 || sh <= 0.0 || dw <= 0.0 || dh <= 0.0 || opacity <= 0.0 {
        return;
    }
    let Some(rect) = Rect::from_xywh(dx, dy, dw, dh) else {
        return;
    };
    let Some(variant_dst) = rect.to_non_zero_rect() else {
        return;
    };
    // Map source pixels onto the destination rectangle:
    // (x, y) -> (dx + (x - sx) * dw/sw, dy + (y - sy) * dh/sh).
    let kx = dw / sw;
    let ky = dh / sh;
    let transform = Transform::from_row(kx, 0.0, 0.0, ky, dx - sx * kx, dy - sy * ky);
    let shader = Pattern::new(src, SpreadMode::Pad, quality, opacity.clamp(0.0, 1.0), transform);
    let mut paint = Paint::default();
    paint.shader = shader;
    paint.anti_alias = false;
    dst.fill_rect(variant_dst.to_rect(), &paint, Transform::identity(), None);
}

/// Draws `src` uniformly scaled (aspect kept) and centered inside the area.
/// Returns the destination rectangle that was used.
#[allow(clippy::too_many_arguments)]
pub fn draw_bitmap_fit(dst: &mut Pixmap, src: PixmapRef, ax: f32, ay: f32, aw: f32, ah: f32, opacity: f32) -> (f32, f32, f32, f32) {
    let sw = src.width() as f32;
    let sh = src.height() as f32;
    if sw <= 0.0 || sh <= 0.0 || aw <= 0.0 || ah <= 0.0 {
        return (ax, ay, 0.0, 0.0);
    }
    let k = (aw / sw).min(ah / sh);
    let dw = sw * k;
    let dh = sh * k;
    let dx = ax + (aw - dw) / 2.0;
    let dy = ay + (ah - dh) / 2.0;
    draw_bitmap_rect(dst, src, dx, dy, dw, dh, opacity, FilterQuality::Bilinear);
    (dx, dy, dw, dh)
}

/// 9-slice drawing: corners keep their size, edges stretch along one axis and
/// the center stretches both ways. `slice` is `[left, top, right, bottom]` in
/// destination (device pixel) units.
#[allow(clippy::too_many_arguments)]
pub fn draw_nine_slice(dst: &mut Pixmap, src: PixmapRef, dx: f32, dy: f32, dw: f32, dh: f32, slice: [f32; 4], opacity: f32) {
    let sw = src.width() as f32;
    let sh = src.height() as f32;
    if sw <= 0.0 || sh <= 0.0 || dw <= 0.0 || dh <= 0.0 {
        return;
    }
    let l = slice[0].clamp(0.0, sw);
    let r = slice[2].clamp(0.0, sw - l);
    let t = slice[1].clamp(0.0, sh);
    let b = slice[3].clamp(0.0, sh - t);
    let scale_x = if l + r > dw { dw / (l + r) } else { 1.0 };
    let scale_y = if t + b > dh { dh / (t + b) } else { 1.0 };
    let dl = l * scale_x;
    let dr = r * scale_x;
    let dt = t * scale_y;
    let db = b * scale_y;
    // Integer source boundaries with fractional destination offsets: each
    // tile is extracted into its own pixmap so filtering never bleeds pixels
    // from a neighbouring slice across the seam.
    let sxi = [0u32, l.round() as u32, (sw - r).round().max(l.round()) as u32, sw as u32];
    let syi = [0u32, t.round() as u32, (sh - b).round().max(t.round()) as u32, sh as u32];
    let ddx = [0.0, dl, dw - dr, dw];
    let ddy = [0.0, dt, dh - db, dh];
    for row in 0..3 {
        for col in 0..3 {
            let s_w = sxi[col + 1].saturating_sub(sxi[col]);
            let s_h = syi[row + 1].saturating_sub(syi[row]);
            let d_w = ddx[col + 1] - ddx[col];
            let d_h = ddy[row + 1] - ddy[row];
            if s_w == 0 || s_h == 0 || d_w <= 0.0 || d_h <= 0.0 {
                continue;
            }
            let Some(irect) = tiny_skia::IntRect::from_xywh(sxi[col] as i32, syi[row] as i32, s_w, s_h) else {
                continue;
            };
            let Some(tile) = src.clone_rect(irect) else {
                continue;
            };
            draw_bitmap_rect(dst, tile.as_ref(), dx + ddx[col], dy + ddy[row], d_w, d_h, opacity, FilterQuality::Bilinear);
        }
    }
}

// ---------------------------------------------------------------------------
// Blurred shadows / glows
// ---------------------------------------------------------------------------

/// Fast separable box blur (three passes approximate a Gaussian with the
/// given sigma) over a single-channel float buffer.
fn box_blur_alpha(alpha: &mut [f32], w: usize, h: usize, sigma: f32) {
    if sigma < 0.3 || w == 0 || h == 0 {
        return;
    }
    let radius = sigma.round().max(1.0) as usize;
    let mut temp = vec![0.0f32; alpha.len()];
    let window = (2 * radius + 1) as f32;
    for _ in 0..3 {
        // Horizontal pass
        for y in 0..h {
            let row = &alpha[y * w..(y + 1) * w];
            let out = &mut temp[y * w..(y + 1) * w];
            let mut sum = 0.0f32;
            for i in 0..=radius.min(w - 1) {
                sum += row[i];
            }
            for x in 0..w {
                let add = x + radius + 1;
                let sub = x as isize - radius as isize - 1;
                if add < w {
                    sum += row[add];
                }
                if sub >= 0 {
                    sum -= row[sub as usize];
                }
                // Edge pixels count as zero outside the buffer; rescale so the
                // result stays stable near borders (divisor stays constant).
                out[x] = sum / window;
            }
        }
        // Vertical pass
        for x in 0..w {
            let mut sum = 0.0f32;
            for y in 0..=radius.min(h - 1) {
                sum += temp[y * w + x];
            }
            for y in 0..h {
                let add = y + radius + 1;
                let sub = y as isize - radius as isize - 1;
                if add < h {
                    sum += temp[add * w + x];
                }
                if sub >= 0 {
                    sum -= temp[sub as usize * w + x];
                }
                alpha[y * w + x] = sum / window;
            }
        }
    }
}

/// Composites a blurred, colorized rounded-rect shape (shadow / glow) onto
/// the destination pixmap. The shape is `(x, y, w, h, radius)` in destination
/// pixels; `blur_px` is the blur radius (sigma = blur/2), `spread_px` grows
/// the shape. Blending is source-over of a premultiplied color.
#[allow(clippy::too_many_arguments)]
pub fn draw_blurred_round_rect(dst: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, radius: f32, color: ThemeColor, blur_px: f32, spread_px: f32) {
    if color.a == 0 || w <= 0.0 || h <= 0.0 {
        return;
    }
    let sigma = (blur_px / 2.0).max(0.0);
    let pad = (sigma * 3.0).ceil() as i32 + 2;
    let sx = x - spread_px;
    let sy = y - spread_px;
    let sw = w + spread_px * 2.0;
    let sh = h + spread_px * 2.0;
    let sr = (radius + spread_px).max(0.0);

    // Region of the destination that can be affected.
    let rx0 = ((sx - pad as f32).floor() as i32).max(0);
    let ry0 = ((sy - pad as f32).floor() as i32).max(0);
    let rx1 = ((sx + sw + pad as f32).ceil() as i32).min(dst.width() as i32);
    let ry1 = ((sy + sh + pad as f32).ceil() as i32).min(dst.height() as i32);
    let rw = rx1 - rx0;
    let rh = ry1 - ry0;
    if rw <= 0 || rh <= 0 {
        return;
    }
    let mut mask_pix = match Pixmap::new(rw as u32, rh as u32) {
        Some(p) => p,
        None => return,
    };
    fill_round_rect(&mut mask_pix, sx - rx0 as f32, sy - ry0 as f32, sw, sh, sr, ThemeColor::from_rgb(255, 255, 255));
    let mut alpha: Vec<f32> = mask_pix.data().chunks_exact(4).map(|p| p[3] as f32 / 255.0).collect();
    box_blur_alpha(&mut alpha, rw as usize, rh as usize, sigma);

    let ca = color.a as f32 / 255.0;
    let cr = color.r as f32 / 255.0 * ca;
    let cg = color.g as f32 / 255.0 * ca;
    let cb = color.b as f32 / 255.0 * ca;
    let dst_w = dst.width() as usize;
    let data = dst.data_mut();
    for yy in 0..rh as usize {
        for xx in 0..rw as usize {
            let cov = alpha[yy * rw as usize + xx];
            let a = cov * ca;
            if a <= 0.0005 {
                continue;
            }
            let idx = ((ry0 as usize + yy) * dst_w + (rx0 as usize + xx)) * 4;
            let inv = 1.0 - a;
            // Source premultiplied color = color * coverage * color_alpha.
            let pr = cr * cov;
            let pg = cg * cov;
            let pb = cb * cov;
            let d0 = data[idx] as f32 / 255.0;
            let d1 = data[idx + 1] as f32 / 255.0;
            let d2 = data[idx + 2] as f32 / 255.0;
            let d3 = data[idx + 3] as f32 / 255.0;
            let out_a = a + d3 * inv;
            let out_r = pr + d0 * inv;
            let out_g = pg + d1 * inv;
            let out_b = pb + d2 * inv;
            data[idx] = (out_r * 255.0).round().clamp(0.0, 255.0) as u8;
            data[idx + 1] = (out_g * 255.0).round().clamp(0.0, 255.0) as u8;
            data[idx + 2] = (out_b * 255.0).round().clamp(0.0, 255.0) as u8;
            data[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// Draws the dock bar's drop shadow into `dst` (whole-canvas bounds of the
/// bar in destination pixels).
#[allow(clippy::too_many_arguments)]
pub fn draw_box_shadow(dst: &mut Pixmap, bar_x: f32, bar_y: f32, bar_w: f32, bar_h: f32, bar_radius: f32, shadow: &ShadowSpec, scale: f64) {
    let s = scale as f32;
    draw_blurred_round_rect(
        dst,
        bar_x + shadow.offset_x as f32 * s,
        bar_y + shadow.offset_y as f32 * s,
        bar_w,
        bar_h,
        bar_radius,
        shadow.color,
        shadow.blur as f32 * s,
        shadow.spread as f32 * s,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(p: &Pixmap, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * p.width() + x) * 4) as usize;
        let d = p.data();
        [d[i], d[i + 1], d[i + 2], d[i + 3]]
    }

    #[test]
    fn fills_rounded_rect_with_anti_aliased_corners() {
        let mut p = Pixmap::new(100, 50).unwrap();
        fill_round_rect(&mut p, 10.0, 10.0, 80.0, 30.0, 8.0, ThemeColor::from_rgb(255, 0, 0));
        assert_eq!(px(&p, 50, 25), [255, 0, 0, 255]);
        // Outside the rounded corner vs. inside it.
        assert_eq!(px(&p, 11, 11)[3], 0);
        assert!(px(&p, 12, 12)[3] > 0);
        assert_eq!(px(&p, 14, 14)[3], 255);
        assert_eq!(px(&p, 5, 5)[3], 0);
    }

    #[test]
    fn blur_shadow_spreads_and_fades() {
        let mut p = Pixmap::new(200, 120).unwrap();
        let shadow = ShadowSpec {
            color: ThemeColor::new(0xFF, 0, 0, 0),
            blur: 16.0,
            spread: 0.0,
            offset_x: 0.0,
            offset_y: 4.0,
        };
        draw_box_shadow(&mut p, 50.0, 30.0, 100.0, 40.0, 8.0, &shadow, 1.0);
        // Deep inside the shape: almost opaque.
        let inside = px(&p, 100, 50);
        assert!(inside[3] > 240, "{inside:?}");
        // Outside the shape but within blur reach: partially transparent.
        let edge = px(&p, 46, 50);
        assert!(edge[3] > 5 && edge[3] < 200, "{edge:?}");
        // Far away: nothing.
        assert_eq!(px(&p, 2, 2)[3], 0);
    }

    #[test]
    fn nine_slice_keeps_corners_and_stretches_edges() {
        // 6x6 source: corners colored, center white.
        let mut src = Pixmap::new(6, 6).unwrap();
        fill_rect(&mut src, 0.0, 0.0, 6.0, 6.0, ThemeColor::from_rgb(255, 255, 255));
        fill_rect(&mut src, 0.0, 0.0, 2.0, 2.0, ThemeColor::from_rgb(255, 0, 0));
        let mut dst = Pixmap::new(40, 20).unwrap();
        draw_nine_slice(&mut dst, src.as_ref(), 0.0, 0.0, 40.0, 20.0, [2.0, 2.0, 2.0, 2.0], 1.0);
        // Top-left 2x2 stays red, scaled corner is still 2 px.
        assert_eq!(px(&dst, 1, 1), [255, 0, 0, 255]);
        assert_eq!(px(&dst, 3, 1), [255, 255, 255, 255]);
        assert_eq!(px(&dst, 37, 17), [255, 255, 255, 255]);
    }

    #[test]
    fn bitmap_fit_keeps_aspect() {
        let mut src = Pixmap::new(10, 5).unwrap();
        fill_rect(&mut src, 0.0, 0.0, 10.0, 5.0, ThemeColor::from_rgb(0, 255, 0));
        let mut dst = Pixmap::new(40, 40).unwrap();
        let rect = draw_bitmap_fit(&mut dst, src.as_ref(), 0.0, 0.0, 40.0, 40.0, 1.0);
        assert_eq!(rect, (0.0, 10.0, 40.0, 20.0));
        assert_eq!(px(&dst, 20, 20), [0, 255, 0, 255]);
        assert_eq!(px(&dst, 20, 5)[3], 0);
    }
}
