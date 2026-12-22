//! Batch settings that are remembered between launches.

use std::path::PathBuf;
use std::{fs, io};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::crop::MAX_DIMENSION;
use crate::imaging::Format;

pub const DEFAULT_OUTPUT: &str = "Opti";
pub const MAX_PERCENT: f64 = 1000.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResizeMode {
    #[default]
    Width,
    Percent,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Settings {
    pub resize_mode: ResizeMode,
    pub width: u32,
    pub percent: f64,
    pub quality: u8,
    pub format: Format,
    pub background: [u8; 3],
    pub enlarge: bool,
    pub keep_metadata: bool,
    pub output_name: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            resize_mode: ResizeMode::Width,
            width: 800,
            percent: 50.0,
            quality: 80,
            format: Format::Jpeg,
            background: [255; 3],
            enlarge: false,
            keep_metadata: false,
            output_name: DEFAULT_OUTPUT.to_string(),
        }
    }
}

impl Settings {
    /// Reads each value on its own, so one bad value only resets itself.
    fn from_json(json: &Value) -> Self {
        fn read<T: for<'de> Deserialize<'de>>(json: &Value, key: &str) -> Option<T> {
            T::deserialize(json.get(key)?).ok()
        }
        let default = Settings::default();
        Settings {
            resize_mode: read(json, "resize_mode").unwrap_or_default(),
            width: read(json, "width")
                .filter(|width| (1..=MAX_DIMENSION).contains(width))
                .unwrap_or(default.width),
            percent: read(json, "percent")
                .filter(|percent| (1.0..=MAX_PERCENT).contains(percent))
                .unwrap_or(default.percent),
            quality: read(json, "quality")
                .filter(|quality| (1..=100).contains(quality))
                .unwrap_or(default.quality),
            format: read(json, "format").unwrap_or_default(),
            background: read(json, "background").unwrap_or(default.background),
            enlarge: read(json, "enlarge").unwrap_or_default(),
            keep_metadata: read(json, "keep_metadata").unwrap_or_default(),
            output_name: read(json, "output_name")
                .filter(|name: &String| !name.trim().is_empty())
                .unwrap_or(default.output_name),
        }
    }
}

/// Where settings live. `None` keeps them in memory only, for tests.
#[derive(Clone, Default)]
pub struct SettingsFile(Option<PathBuf>);

impl SettingsFile {
    pub fn in_library() -> Self {
        SettingsFile(
            std::env::home_dir()
                .map(|home| home.join("Library/Application Support/Rust-Photopti/settings.json")),
        )
    }

    pub fn at(path: PathBuf) -> Self {
        SettingsFile(Some(path))
    }

    pub fn load(&self) -> Settings {
        self.0
            .as_ref()
            .and_then(|path| fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .map(|json| Settings::from_json(&json))
            .unwrap_or_default()
    }

    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        let Some(path) = &self.0 else { return Ok(()) };
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(path, serde_json::to_vec_pretty(settings)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn saves_and_loads() {
        let path = std::env::temp_dir()
            .join(format!("rust-photopti-settings-{}/settings.json", std::process::id()));
        let file = SettingsFile::at(path.clone());
        assert_eq!(file.load(), Settings::default());
        let changed = Settings { width: 2048, format: Format::Avif, ..Settings::default() };
        file.save(&changed).unwrap();
        assert_eq!(file.load(), changed);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_bad_value_only_resets_itself() {
        let json = json!({ "width": 0, "quality": 300, "format": "webp", "output_name": "  ", "enlarge": true });
        let settings = Settings::from_json(&json);
        assert_eq!((settings.width, settings.quality), (800, 80));
        assert_eq!(settings.format, Format::Webp);
        assert_eq!(settings.output_name, "Opti");
        assert!(settings.enlarge);
    }
}
