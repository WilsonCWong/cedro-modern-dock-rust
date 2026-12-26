//! ARGB color parsing for theme files and `config.json` colors.
//!
//! Accepted forms (alpha first, like Java/Android hex colors):
//! `#RGB`, `#ARGB`, `#RRGGBB`, `#AARRGGBB`, `rgb(r, g, b)`,
//! `rgba(r, g, b, a)` (a in 0..1) and the config.json form `r, g, b`.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ThemeColor {
    pub a: u8,
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl ThemeColor {
    pub const fn new(a: u8, r: u8, g: u8, b: u8) -> Self {
        ThemeColor { a, r, g, b }
    }
    pub const fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        ThemeColor { a: 255, r, g, b }
    }
    pub const fn transparent() -> Self {
        ThemeColor { a: 0, r: 0, g: 0, b: 0 }
    }
    pub const fn white() -> Self {
        ThemeColor::from_rgb(255, 255, 255)
    }
    pub const fn black() -> Self {
        ThemeColor::from_rgb(0, 0, 0)
    }
    pub const fn with_alpha(self, a: u8) -> Self {
        ThemeColor { a, ..self }
    }
    /// Multiplies the alpha channel by `factor` (0..1).
    pub fn scale_alpha(self, factor: f64) -> Self {
        let f = factor.clamp(0.0, 1.0);
        ThemeColor {
            a: (f * self.a as f64).round() as u8,
            ..self
        }
    }
    /// Relative luminance (0 = black, 1 = white), ignoring alpha.
    pub fn luminance(self) -> f64 {
        (0.2126 * self.r as f64 + 0.7152 * self.g as f64 + 0.0722 * self.b as f64) / 255.0
    }
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}{:02X}", self.a, self.r, self.g, self.b)
    }
    pub fn to_array(self) -> [u8; 4] {
        [self.a, self.r, self.g, self.b]
    }

    pub fn try_parse(text: &str) -> Option<ThemeColor> {
        let s = text.trim();
        if s.is_empty() {
            return None;
        }
        if let Some(hex) = s.strip_prefix('#') {
            return parse_hex(hex);
        }
        let lower = s.to_ascii_lowercase();
        if lower.starts_with("rgba(") && lower.ends_with(')') {
            return parse_components(&s[5..s.len() - 1], true, true);
        }
        if lower.starts_with("rgb(") && lower.ends_with(')') {
            return parse_components(&s[4..s.len() - 1], false, false);
        }
        // config.json legacy form "r, g, b, " (trailing comma tolerated).
        parse_components(s, false, false)
    }

    pub fn parse(text: &str) -> Result<ThemeColor, String> {
        Self::try_parse(text).ok_or_else(|| format!("Invalid color: '{text}'"))
    }
}

fn parse_hex(hex: &str) -> Option<ThemeColor> {
    if hex.is_empty() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let expanded: String = match hex.len() {
        3 | 4 => hex.chars().flat_map(|c| [c, c]).collect(),
        6 | 8 => hex.to_string(),
        _ => return None,
    };
    let expanded = if expanded.len() == 6 {
        format!("FF{expanded}")
    } else {
        expanded
    };
    if expanded.len() != 8 {
        return None;
    }
    let v = u32::from_str_radix(&expanded, 16).ok()?;
    Some(ThemeColor::new(
        (v >> 24) as u8,
        (v >> 16) as u8,
        (v >> 8) as u8,
        v as u8,
    ))
}

fn parse_components(body: &str, allow_alpha: bool, alpha_is_fraction: bool) -> Option<ThemeColor> {
    let parts: Vec<&str> = body
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let max = if allow_alpha { 4 } else { 3 };
    if parts.len() < 3 || parts.len() > max {
        return None;
    }
    let mut rgb = [0u8; 3];
    for i in 0..3 {
        rgb[i] = parts[i].parse::<u8>().ok()?;
    }
    let mut a = 255u8;
    if parts.len() == 4 {
        let av: f64 = parts[3].parse().ok()?;
        let norm = if alpha_is_fraction { av } else { av / 255.0 };
        a = (norm.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    Some(ThemeColor::new(a, rgb[0], rgb[1], rgb[2]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_supported_forms() {
        let cases: &[(&str, u8, u8, u8, u8)] = &[
            ("#F80", 0xFF, 0xFF, 0x88, 0x00),
            ("#8F80", 0x88, 0xFF, 0x88, 0x00),
            ("#FF8800", 0xFF, 0xFF, 0x88, 0x00),
            ("#80FF8800", 0x80, 0xFF, 0x88, 0x00),
            ("#ff8800", 0xFF, 0xFF, 0x88, 0x00),
            ("  #FF8800  ", 0xFF, 0xFF, 0x88, 0x00),
            ("rgb(255, 136, 0)", 0xFF, 0xFF, 0x88, 0x00),
            ("RGB(255,136,0)", 0xFF, 0xFF, 0x88, 0x00),
            ("rgba(255, 136, 0, 0.5)", 128, 0xFF, 0x88, 0x00),
            ("rgba(255, 136, 0, 0)", 0, 0xFF, 0x88, 0x00),
            ("rgba(255, 136, 0, 1)", 255, 0xFF, 0x88, 0x00),
            ("rgba(255, 136, 0, 7)", 255, 0xFF, 0x88, 0x00),
            ("rgba(255, 136, 0)", 255, 0xFF, 0x88, 0x00),
            ("255, 136, 0, ", 0xFF, 0xFF, 0x88, 0x00),
            ("255, 136, 0", 0xFF, 0xFF, 0x88, 0x00),
            ("0, 0, 0, ", 0xFF, 0, 0, 0),
        ];
        for &(text, a, r, g, b) in cases {
            assert_eq!(
                ThemeColor::try_parse(text),
                Some(ThemeColor::new(a, r, g, b)),
                "{text}"
            );
        }
    }

    #[test]
    fn rejects_garbage() {
        let bad = [
            "", "   ", "#", "#12", "#12345", "#1234567", "#123456789", "#GGG", "#XYZXYZ", "red",
            "rgb(256, 0, 0)", "rgb(-1, 0, 0)", "rgb(1, 2)", "rgb(1, 2, 3, 4)", "rgb(1, 2, 3",
            "rgba(1, 2, 3, x)", "rgba(1, 2, 3, 0.5, 9)", "1, 2", "1, 2, 3, 4", "a, b, c",
            "1.5, 2, 3", "# FFF", "# FFFFFFF",
        ];
        for text in bad {
            assert_eq!(ThemeColor::try_parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn to_hex_and_alpha_helpers() {
        let c = ThemeColor::new(0x12, 0xAB, 0xCD, 0xEF);
        assert_eq!(c.to_hex(), "#12ABCDEF");
        assert_eq!(ThemeColor::parse(&c.to_hex()).unwrap(), c);
        assert_eq!(ThemeColor::parse("#F80").unwrap().to_hex(), "#FFFF8800");
        let w = ThemeColor::from_rgb(255, 255, 255);
        assert_eq!(w.with_alpha(10).a, 10);
        assert_eq!(w.scale_alpha(0.5).a, 128);
        assert_eq!(w.scale_alpha(3.0).a, 255);
        assert_eq!(w.scale_alpha(-1.0).a, 0);
        assert!((w.luminance() - 1.0).abs() < 1e-6);
        assert_eq!(ThemeColor::from_rgb(0, 0, 0).luminance(), 0.0);
    }
}
