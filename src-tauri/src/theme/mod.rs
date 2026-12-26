//! Theme format, parser, repository and catalog service.

pub mod color;
pub mod json;
pub mod manifest;
pub mod parser;
pub mod rawzip;
pub mod repo;
pub mod service;

pub use color::ThemeColor;
pub use manifest::*;
pub use parser::{LoadedTheme, ThemeError};
pub use repo::FileSystemThemeRepository;
pub use service::ThemeService;
