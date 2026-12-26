//! Line icons (16x16, stroked SVG path data) used by the dock's context
//! menus. The path strings are the same geometry as the original app; arcs
//! are converted to cubic Béziers so tiny-skia can stroke them.

use tiny_skia::{LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, Transform};

pub const RENAME: &str = "M3 13 L3.6 10.4 L10.6 3.4 A1.4 1.4 0 0 1 12.6 5.4 L5.6 12.4 Z M9.6 4.4 L11.6 6.4";
pub const OPEN_LOCATION: &str = "M2.5 4.5 A1 1 0 0 1 3.5 3.5 H6.5 L8 5 H12.5 A1 1 0 0 1 13.5 6 V12 A1 1 0 0 1 12.5 13 H3.5 A1 1 0 0 1 2.5 12 Z";
pub const RETARGET: &str = "M2.5 8 H12.5 M9.5 5 L12.5 8 L9.5 11 M2.5 4 V12";
pub const SEPARATOR: &str = "M8 2.5 V13.5 M5 5.5 L3 8 L5 10.5 M11 5.5 L13 8 L11 10.5";
pub const REMOVE: &str = "M3 4.5 H13 M6.5 4.5 V3 H9.5 V4.5 M4.5 4.5 L5.2 13 H10.8 L11.5 4.5 M7 7 V10.5 M9 7 V10.5";
pub const ADD_PROGRAM: &str = "M3.5 2.5 H12.5 A1 1 0 0 1 13.5 3.5 V12.5 A1 1 0 0 1 12.5 13.5 H3.5 A1 1 0 0 1 2.5 12.5 V3.5 A1 1 0 0 1 3.5 2.5 Z M8 5.5 V10.5 M5.5 8 H10.5";
pub const ADD_FOLDER: &str = "M2.5 4.5 A1 1 0 0 1 3.5 3.5 H6.5 L8 5 H12.5 A1 1 0 0 1 13.5 6 V12 A1 1 0 0 1 12.5 13 H3.5 A1 1 0 0 1 2.5 12 Z M8 7 V11 M6 9 H10";
pub const ADD_MODULE: &str = "M2.5 2.5 H7 V7 H2.5 Z M9 2.5 H13.5 V7 H9 Z M2.5 9 H7 V13.5 H2.5 Z M11.25 9 V13.5 M9 11.25 H13.5";
pub const EMPTY_TRASH: &str = "M3 4.5 H13 M6.5 4.5 V3 H9.5 V4.5 M4.5 4.5 L5.2 13 H10.8 L11.5 4.5 M8 6 V10.5 M6 8.75 L8 10.75 L10 8.75";
pub const LOCK: &str = "M4.5 7.5 H11.5 A1 1 0 0 1 12.5 8.5 V13 A1 1 0 0 1 11.5 14 H4.5 A1 1 0 0 1 3.5 13 V8.5 A1 1 0 0 1 4.5 7.5 Z M5.5 7.5 V5 A2.5 2.5 0 0 1 10.5 5 V7.5";
pub const UNLOCK: &str = "M4.5 7.5 H11.5 A1 1 0 0 1 12.5 8.5 V13 A1 1 0 0 1 11.5 14 H4.5 A1 1 0 0 1 3.5 13 V8.5 A1 1 0 0 1 4.5 7.5 Z M5.5 7.5 V5 A2.5 2.5 0 0 1 10.3 4";
pub const SETTINGS: &str = "M8 5.6 A2.4 2.4 0 1 1 8 10.4 A2.4 2.4 0 1 1 8 5.6 Z M8 1.5 V3.5 M8 12.5 V14.5 M1.5 8 H3.5 M12.5 8 H14.5 M3.4 3.4 L4.8 4.8 M11.2 11.2 L12.6 12.6 M3.4 12.6 L4.8 11.2 M11.2 4.8 L12.6 3.4";
pub const PIN: &str = "M6 2.5 H10 M7 2.5 V6.5 L4.5 9 H11.5 L9 6.5 V2.5 M8 9 V14";
pub const THEME: &str = "M8 2 A6 6 0 1 0 8 14 C9.2 14 9.6 13 9 12 C8.4 11 9 10 10.2 10 H12 A2 2 0 0 0 14 8 A6 6 0 0 0 8 2 Z M5.2 7.4 L5.21 7.4 M7.4 4.9 L7.41 4.9 M10.4 5.6 L10.41 5.6";
pub const CLOSE_WINDOWS: &str = "M4 4 L12 12 M12 4 L4 12";
pub const LAUNCH: &str = "M9 2.5 H13.5 V7 M13.5 2.5 L7.5 8.5 M12 9.5 V12.5 A1 1 0 0 1 11 13.5 H3.5 A1 1 0 0 1 2.5 12.5 V5 A1 1 0 0 1 3.5 4 H6.5";
pub const EXIT: &str = "M8 2 V7.5 M5 4 A5 5 0 1 0 11 4";
pub const POSITION: &str = "M8 2 V14 M2 8 H14 M6 4 L8 2 L10 4 M6 12 L8 14 L10 12 M4 6 L2 8 L4 10 M12 6 L14 8 L12 10";
pub const ARROW_UP: &str = "M8 13 V3 M4 7 L8 3 L12 7";
pub const ARROW_DOWN: &str = "M8 3 V13 M4 9 L8 13 L12 9";
pub const IMPORT: &str = "M8 2.5 V10 M4.5 6.5 L8 10 L11.5 6.5 M2.5 11 V13 A0.5 0.5 0 0 0 3 13.5 H13 A0.5 0.5 0 0 0 13.5 13 V11";
pub const EXPORT: &str = "M8 10 V2.5 M4.5 6 L8 2.5 L11.5 6 M2.5 11 V13 A0.5 0.5 0 0 0 3 13.5 H13 A0.5 0.5 0 0 0 13.5 13 V11";
pub const REFRESH: &str = "M13 8 A5 5 0 1 1 11.5 4.5 M11.5 1.8 V4.5 H8.8";
pub const CREATE: &str = "M8 2 L9.5 6.5 L14 8 L9.5 9.5 L8 14 L6.5 9.5 L2 8 L6.5 6.5 Z";
pub const CHECK: &str = "M3 8.5 L6.5 12 L13 4.5";
/// Chevron used on submenu parents (right-pointing).
pub const CHEVRON: &str = "M6 3.5 L10.5 8 L6 12.5";

#[derive(Clone, Debug)]
enum Token {
    Cmd(char),
    Num(f32),
}

fn tokenize(data: &str) -> Vec<Token> {
    let chars: Vec<char> = data.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() || c == ',' {
            i += 1;
            continue;
        }
        if c.is_ascii_alphabetic() {
            out.push(Token::Cmd(c));
            i += 1;
            continue;
        }
        // number (including leading -, ., digits; exponent not used in glyphs)
        let start = i;
        if c == '-' || c == '+' {
            i += 1;
        }
        let mut seen_dot = false;
        while i < chars.len() {
            let d = chars[i];
            if d.is_ascii_digit() {
                i += 1;
            } else if d == '.' && !seen_dot {
                seen_dot = true;
                i += 1;
            } else {
                break;
            }
        }
        let text: String = chars[start..i].iter().collect();
        if let Ok(v) = text.parse::<f32>() {
            out.push(Token::Num(v));
        }
    }
    out
}

/// Converts an SVG elliptical arc (endpoint parameterization) to cubic Béziers.
#[allow(clippy::too_many_arguments)]
fn arc_to_cubics(x1: f32, y1: f32, mut rx: f32, mut ry: f32, phi_deg: f32, large_arc: bool, sweep: bool, x2: f32, y2: f32) -> Vec<[f32; 6]> {
    if (x1 - x2).abs() < 1e-6 && (y1 - y2).abs() < 1e-6 {
        return Vec::new();
    }
    rx = rx.abs();
    ry = ry.abs();
    if rx < 1e-6 || ry < 1e-6 {
        return vec![[x1, y1, x2, y2, x2, y2]];
    }
    let phi = phi_deg.to_radians();
    let (sin_phi, cos_phi) = phi.sin_cos();
    let dx2 = (x1 - x2) / 2.0;
    let dy2 = (y1 - y2) / 2.0;
    let x1p = cos_phi * dx2 + sin_phi * dy2;
    let y1p = -sin_phi * dx2 + cos_phi * dy2;
    // Ensure radii are large enough.
    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let sign = if large_arc != sweep { 1.0 } else { -1.0 };
    let num = (rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p).max(0.0);
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let coef = sign * (num / den.max(1e-12)).sqrt();
    let cxp = coef * (rx * y1p / ry);
    let cyp = coef * -(ry * x1p / rx);
    let cx = cos_phi * cxp - sin_phi * cyp + (x1 + x2) / 2.0;
    let cy = sin_phi * cxp + cos_phi * cyp + (y1 + y2) / 2.0;

    let angle = |ux: f32, uy: f32, vx: f32, vy: f32| -> f32 {
        let dot = ux * vx + uy * vy;
        let len = ((ux * ux + uy * uy) * (vx * vx + vy * vy)).sqrt();
        let mut a = (dot / len.max(1e-12)).clamp(-1.0, 1.0).acos();
        if ux * vy - uy * vx < 0.0 {
            a = -a;
        }
        a
    };
    let theta1 = angle(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry);
    let mut dtheta = angle((x1p - cxp) / rx, (y1p - cyp) / ry, (-x1p - cxp) / rx, (-y1p - cyp) / ry);
    if !sweep && dtheta > 0.0 {
        dtheta -= std::f32::consts::TAU;
    } else if sweep && dtheta < 0.0 {
        dtheta += std::f32::consts::TAU;
    }
    let segments = (dtheta.abs() / (std::f32::consts::FRAC_PI_2)).ceil().max(1.0) as usize;
    let delta = dtheta / segments as f32;
    let t = (4.0 / 3.0) * (delta.abs() / 4.0).tan();
    let mut out = Vec::with_capacity(segments);
    let mut cur_theta = theta1;
    let map = |px: f32, py: f32| -> (f32, f32) {
        (cos_phi * px - sin_phi * py + cx, sin_phi * px + cos_phi * py + cy)
    };
    for _ in 0..segments {
        let t2 = cur_theta + delta;
        let (s1, c1) = cur_theta.sin_cos();
        let (s2, c2) = t2.sin_cos();
        let p1 = map(rx * c1, ry * s1);
        let p2 = map(rx * (c1 - t * s1), ry * (s1 + t * c1));
        let p3 = map(rx * (c2 + t * s2), ry * (s2 - t * c2));
        let p4 = map(rx * c2, ry * s2);
        let _ = p1;
        out.push([p2.0, p2.1, p3.0, p3.1, p4.0, p4.1]);
        cur_theta = t2;
    }
    out
}

/// Parses SVG path data (M/L/H/V/A/Z and relative variants) into a tiny-skia path.
pub fn parse_svg_path(data: &str) -> Option<Path> {
    let tokens = tokenize(data);
    let mut pb = PathBuilder::new();
    let mut i = 0usize;
    let mut cmd = '\0';
    let mut cx = 0.0f32;
    let mut cy = 0.0f32;
    let mut sx = 0.0f32;
    let mut sy = 0.0f32;
    let mut any = false;

    let next_num = |i: &mut usize| -> Option<f32> {
        match tokens.get(*i) {
            Some(Token::Num(v)) => {
                *i += 1;
                Some(*v)
            }
            _ => None,
        }
    };
    while i < tokens.len() {
        if let Token::Cmd(c) = tokens[i] {
            cmd = c;
            i += 1;
            if c == 'Z' || c == 'z' {
                pb.close();
                cx = sx;
                cy = sy;
                any = true;
                continue;
            }
        } else if cmd == '\0' {
            return None;
        }
        match cmd {
            'M' | 'm' => {
                let Some(x) = next_num(&mut i) else { return None };
                let Some(y) = next_num(&mut i) else { return None };
                let (nx, ny) = if cmd == 'm' { (cx + x, cy + y) } else { (x, y) };
                pb.move_to(nx, ny);
                cx = nx;
                cy = ny;
                sx = nx;
                sy = ny;
                any = true;
                // Subsequent coordinate pairs are implicit line-tos.
                cmd = if cmd == 'm' { 'l' } else { 'L' };
            }
            'L' | 'l' => {
                let Some(x) = next_num(&mut i) else { return None };
                let Some(y) = next_num(&mut i) else { return None };
                let (nx, ny) = if cmd == 'l' { (cx + x, cy + y) } else { (x, y) };
                pb.line_to(nx, ny);
                cx = nx;
                cy = ny;
            }
            'H' | 'h' => {
                let Some(x) = next_num(&mut i) else { return None };
                let nx = if cmd == 'h' { cx + x } else { x };
                pb.line_to(nx, cy);
                cx = nx;
            }
            'V' | 'v' => {
                let Some(y) = next_num(&mut i) else { return None };
                let ny = if cmd == 'v' { cy + y } else { y };
                pb.line_to(cx, ny);
                cy = ny;
            }
            'A' | 'a' => {
                let Some(rx) = next_num(&mut i) else { return None };
                let Some(ry) = next_num(&mut i) else { return None };
                let Some(rot) = next_num(&mut i) else { return None };
                let Some(la) = next_num(&mut i) else { return None };
                let Some(sw) = next_num(&mut i) else { return None };
                let Some(x) = next_num(&mut i) else { return None };
                let Some(y) = next_num(&mut i) else { return None };
                let (nx, ny) = if cmd == 'a' { (cx + x, cy + y) } else { (x, y) };
                for c in arc_to_cubics(cx, cy, rx, ry, rot, la != 0.0, sw != 0.0, nx, ny) {
                    pb.cubic_to(c[0], c[1], c[2], c[3], c[4], c[5]);
                }
                cx = nx;
                cy = ny;
            }
            'C' | 'c' => {
                let Some(x1) = next_num(&mut i) else { return None };
                let Some(y1) = next_num(&mut i) else { return None };
                let Some(x2) = next_num(&mut i) else { return None };
                let Some(y2) = next_num(&mut i) else { return None };
                let Some(x) = next_num(&mut i) else { return None };
                let Some(y) = next_num(&mut i) else { return None };
                let (ox, oy) = if cmd == 'c' { (cx, cy) } else { (0.0, 0.0) };
                pb.cubic_to(ox + x1, oy + y1, ox + x2, oy + y2, ox + x, oy + y);
                cx = ox + x;
                cy = oy + y;
            }
            _ => return None,
        }
    }
    if any { pb.finish() } else { None }
}

/// Strokes a 16x16 glyph at `(x, y)` (top-left, physical px) with a box size of
/// `box_px` and the given stroke width in glyph units (16x16 space).
#[allow(clippy::too_many_arguments)]
pub fn draw_glyph(pixmap: &mut Pixmap, data: &str, x: f32, y: f32, box_px: f32, color: crate::theme::ThemeColor, stroke_units: f32) {
    if color.a == 0 || box_px <= 0.0 {
        return;
    }
    let Some(path) = parse_svg_path(data) else {
        return;
    };
    let k = box_px / 16.0;
    let mut paint = Paint::default();
    paint.set_color(crate::render::pixmap::sk_color(color));
    paint.anti_alias = true;
    let stroke = Stroke {
        width: stroke_units,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    };
    let transform = Transform::from_row(k, 0.0, 0.0, k, x, y);
    pixmap.stroke_path(&path, &paint, &stroke, transform, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_glyphs() {
        for data in [
            RENAME, OPEN_LOCATION, RETARGET, SEPARATOR, REMOVE, ADD_PROGRAM, ADD_FOLDER, ADD_MODULE, EMPTY_TRASH, LOCK, UNLOCK, SETTINGS, PIN, THEME,
            CLOSE_WINDOWS, LAUNCH, EXIT, POSITION, ARROW_UP, ARROW_DOWN, IMPORT, EXPORT, REFRESH, CREATE, CHECK, CHEVRON,
        ] {
            let path = parse_svg_path(data).unwrap_or_else(|| panic!("failed to parse: {data}"));
            assert!(path.bounds().width() > 0.0 || path.bounds().height() > 0.0, "{data}");
        }
    }

    #[test]
    fn draws_glyph_pixels() {
        let mut p = Pixmap::new(64, 64).unwrap();
        draw_glyph(&mut p, CHECK, 16.0, 16.0, 32.0, crate::theme::ThemeColor::white(), 2.0);
        assert!(p.data().chunks_exact(4).any(|px| px[3] > 200));
        assert_eq!(p.data()[3], 0);
    }

    #[test]
    fn arc_endpoint_matches_circle() {
        // Quarter circle of radius 4 from (4,0) to (0,4) centered at origin.
        let cubics = arc_to_cubics(4.0, 0.0, 4.0, 4.0, 0.0, false, false, 0.0, 4.0);
        assert_eq!(cubics.len(), 1);
        let last = cubics[0];
        assert!((last[4] - 0.0).abs() < 1e-3 && (last[5] - 4.0).abs() < 1e-3, "{last:?}");
    }
}
