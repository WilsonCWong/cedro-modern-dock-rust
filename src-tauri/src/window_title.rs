//! Window preview title formatting and background-contrast logic.

pub const MAX_TITLE_LENGTH: usize = 40;

pub fn format_title(window_title: Option<&str>, app_label: Option<&str>) -> String {
    truncate(&strip_redundant_app_suffix(window_title, app_label), MAX_TITLE_LENGTH)
}

/// Strips a trailing " - <appLabel>" (case-insensitive) unless that would
/// leave the title empty.
pub fn strip_redundant_app_suffix(window_title: Option<&str>, app_label: Option<&str>) -> String {
    let Some(title) = window_title else {
        return String::new();
    };
    if title.is_empty() {
        return String::new();
    }
    let Some(label) = app_label else {
        return title.to_string();
    };
    if label.is_empty() {
        return title.to_string();
    }
    let suffix = format!(" - {label}");
    if title.len() >= suffix.len() {
        let split = title.len() - suffix.len();
        if title.is_char_boundary(split) && title[split..].eq_ignore_ascii_case(&suffix) {
            let stripped = title[..split].trim();
            if !stripped.is_empty() {
                return stripped.to_string();
            }
        }
    }
    title.to_string()
}

pub fn truncate(title: &str, max_length: usize) -> String {
    if title.is_empty() {
        return String::new();
    }
    let count = title.chars().count();
    if count <= max_length {
        return title.to_string();
    }
    let mut out: String = title.chars().take(max_length).collect();
    out.push_str("...");
    out
}

/// True when the dock background RGB is dark enough to need light text
/// (brightness threshold 128).
pub fn is_dark_background(color_rgb: Option<&str>) -> bool {
    let Some(rgb) = color_rgb else {
        return true;
    };
    if rgb.trim().is_empty() {
        return true;
    }
    let parts: Vec<&str> = rgb.split(',').map(str::trim).filter(|p| !p.is_empty()).collect();
    if parts.len() >= 3
        && let (Ok(r), Ok(g), Ok(b)) = (parts[0].parse::<u8>(), parts[1].parse::<u8>(), parts[2].parse::<u8>())
    {
        let brightness = r as f64 * 0.299 + g as f64 * 0.587 + b as f64 * 0.114;
        return brightness <= 128.0;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_strips_suffix_and_truncates() {
        assert_eq!(format_title(Some("Untitled - Chrome"), Some("Chrome")), "Untitled");
        assert_eq!(format_title(Some("Untitled - CHROME"), Some("chrome")), "Untitled");
        assert_eq!(format_title(Some("Untitled - Chrome"), Some("Vivaldi")), "Untitled - Chrome");
        assert_eq!(format_title(Some(&"a".repeat(45)), Some("Chrome")), format!("{}...", "a".repeat(40)));
        assert_eq!(format_title(None, Some("Chrome")), "");
        assert_eq!(format_title(Some("Chrome"), Some("Chrome")), "Chrome");
    }

    #[test]
    fn dark_background_detection() {
        assert!(is_dark_background(Some("0, 0, 0, ")));
        assert!(!is_dark_background(Some("255, 255, 255, ")));
        assert!(is_dark_background(Some("255, 0, 0, ")));
        assert!(is_dark_background(Some("")));
        assert!(is_dark_background(None));
    }
}
