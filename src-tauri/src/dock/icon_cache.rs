//! In-memory cache of decoded (and optionally tinted) icon bitmaps, keyed by
//! source, tint color and target size. Icons are downscaled once to the
//! largest size the dock actually draws them at, keeping idle memory low.

use crate::render::assets;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use tiny_skia::Pixmap;

#[derive(Clone, Debug)]
pub enum IconSource {
    Asset(String),
    File(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct IconKey {
    source: String,
    tint: Option<[u8; 3]>,
    size: u32,
}

fn bucket_size(target_px: u32) -> u32 {
    let t = target_px.clamp(8, 256);
    ((t + 7) / 8 * 8).min(256)
}

#[derive(Default)]
pub struct IconCache {
    map: HashMap<IconKey, Option<Rc<Pixmap>>>,
}

impl IconCache {
    pub fn new() -> Self {
        IconCache::default()
    }

    /// Returns the cached pixmap, decoding it on first use. `None` results are
    /// cached too, so unreadable/missing files are not retried every frame.
    pub fn get(&mut self, source_id: &str, source: &IconSource, tint: Option<[u8; 3]>, target_px: u32) -> Option<Rc<Pixmap>> {
        let size = bucket_size(target_px);
        let key = IconKey {
            source: source_id.to_string(),
            tint,
            size,
        };
        if let Some(cached) = self.map.get(&key) {
            return cached.clone();
        }
        let rgba = match source {
            IconSource::Asset(name) => assets::load_asset_rgba(name, size),
            IconSource::File(path) => assets::load_file_rgba(path, size),
        };
        let result = rgba.and_then(|img| {
            let img = match tint {
                Some(t) => assets::tint_rgba(&img, t),
                None => img,
            };
            assets::rgba_to_pixmap(&img).map(Rc::new)
        });
        self.map.insert(key, result.clone());
        result
    }

    /// Drops every cached entry whose source id starts with `prefix` (e.g.
    /// after a newly extracted icon was written to disk).
    pub fn invalidate_prefix(&mut self, prefix: &str) {
        self.map.retain(|k, _| !k.source.starts_with(prefix));
    }

    pub fn clear(&mut self) {
        self.map.clear();
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }
}

/// A single cached file bitmap (theme skin image), reloaded when its path changes.
pub struct SingleBitmap {
    pub path: Option<PathBuf>,
    pub pixmap: Option<Pixmap>,
}

impl SingleBitmap {
    pub fn new() -> Self {
        SingleBitmap { path: None, pixmap: None }
    }
    pub fn get(&mut self, path: Option<&std::path::Path>) -> Option<&Pixmap> {
        let wanted = path.map(|p| p.to_path_buf());
        if wanted != self.path {
            self.path = wanted.clone();
            self.pixmap = wanted.and_then(|p| image::open(&p).ok()).and_then(|d| assets::rgba_to_pixmap(&d.to_rgba8()));
        }
        self.pixmap.as_ref()
    }
}
