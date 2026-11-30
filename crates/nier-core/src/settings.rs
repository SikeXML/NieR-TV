use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetQuality {
    Highest,
    P1080,
    P720,
}

impl TargetQuality {
    pub fn label(self) -> &'static str {
        match self {
            Self::Highest => "Highest",
            Self::P1080 => "1080p",
            Self::P720 => "720p",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Highest => Self::P1080,
            Self::P1080 => Self::P720,
            Self::P720 => Self::Highest,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Highest => Self::P720,
            Self::P1080 => Self::Highest,
            Self::P720 => Self::P1080,
        }
    }

    pub fn max_height(self) -> u16 {
        match self {
            Self::Highest => 4320,
            Self::P1080 => 1080,
            Self::P720 => 720,
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PictureSize {
    Original,
    Fill,
    Zoom,
}

impl PictureSize {
    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::Fill => "Fill",
            Self::Zoom => "Zoom",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Original => Self::Fill,
            Self::Fill => Self::Zoom,
            Self::Zoom => Self::Original,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Original => Self::Zoom,
            Self::Fill => Self::Original,
            Self::Zoom => Self::Fill,
        }
    }
}

pub const AUDIO_LANGS: &[(&str, &str)] = &[
    ("original", "Original"),
    ("eng", "English"),
    ("ara", "Arabic"),
    ("jpn", "Japanese"),
    ("kor", "Korean"),
    ("chi", "Chinese"),
    ("fre", "French"),
    ("spa", "Spanish"),
    ("ger", "German"),
    ("ita", "Italian"),
    ("por", "Portuguese"),
    ("rus", "Russian"),
    ("tur", "Turkish"),
];

pub const SUB_LANGS: &[(&str, &str)] = &[
    ("", "Off"),
    ("eng", "English"),
    ("ara", "Arabic"),
    ("fre", "French"),
    ("spa", "Spanish"),
    ("ger", "German"),
    ("ita", "Italian"),
    ("por", "Portuguese"),
    ("rus", "Russian"),
    ("tur", "Turkish"),
    ("jpn", "Japanese"),
    ("kor", "Korean"),
];

/// Hardcoded behavioral constants (zero bloat settings).
pub const SEEK_STEP_SECS: f64 = 10.0;
pub const HOVER_TRAILER_DELAY_SECS: f64 = 2.5;
pub const HOVER_TRAILER_VOLUME: u8 = 70;
pub const SKIP_BUTTON_SECS: f64 = 15.0;

/// Exact 8 persisted playback/subtitle settings (paired with the 5 Account/System actions = 13 total).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub default_addon: String,
    pub target_quality: TargetQuality,
    pub default_audio_lang: String,
    pub picture_size: PictureSize,
    pub autoplay_next: bool,
    pub hover_trailers: bool,
    pub subtitle_lang: String,
    pub subtitle_size_pct: u16,
    /// Player-only Auto Sync toggle (defaults Off = zero background resources unless toggled On in Player).
    pub sub_auto_sync: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            default_addon: String::new(),
            target_quality: TargetQuality::Highest,
            default_audio_lang: "original".into(),
            picture_size: PictureSize::Original,
            autoplay_next: true,
            hover_trailers: true,
            subtitle_lang: "eng".into(),
            subtitle_size_pct: 100,
            sub_auto_sync: false,
        }
    }
}

impl Settings {
    pub fn load(data_dir: &Path) -> Self {
        let p = data_dir.join("settings.json");
        let mut s: Self = fs::read_to_string(p)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        s.clamp();
        s
    }

    pub fn save(&self, data_dir: &Path) {
        let _ = fs::create_dir_all(data_dir);
        let tmp = data_dir.join("settings.json.tmp");
        let dst = data_dir.join("settings.json");
        if let Ok(text) = serde_json::to_string_pretty(self) {
            if fs::write(&tmp, text).is_ok() {
                let _ = fs::rename(tmp, dst);
            }
        }
    }

    pub fn clamp(&mut self) {
        self.subtitle_size_pct = self.subtitle_size_pct.clamp(80, 150);
    }

    pub fn step_sub_size(&mut self, delta: i16) {
        let next = (self.subtitle_size_pct as i16 + delta).clamp(80, 150);
        self.subtitle_size_pct = next as u16;
    }

    pub fn audio_label(&self) -> &'static str {
        AUDIO_LANGS
            .iter()
            .find(|(code, _)| *code == self.default_audio_lang)
            .map(|(_, lb)| *lb)
            .unwrap_or("Original")
    }

    pub fn sub_label(&self) -> &'static str {
        SUB_LANGS
            .iter()
            .find(|(code, _)| *code == self.subtitle_lang)
            .map(|(_, lb)| *lb)
            .unwrap_or("Off")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip_and_clamp() {
        let dir = std::env::temp_dir().join(format!("nier_set_{}", std::process::id()));
        let mut s = Settings {
            subtitle_size_pct: 240,
            ..Settings::default()
        };
        s.clamp();
        assert_eq!(s.subtitle_size_pct, 150);
        s.step_sub_size(-100);
        assert_eq!(s.subtitle_size_pct, 80);
        s.default_addon = "Torrentio TB".into();
        s.target_quality = TargetQuality::P1080;
        s.save(&dir);

        let loaded = Settings::load(&dir);
        assert_eq!(loaded.default_addon, "Torrentio TB");
        assert_eq!(loaded.target_quality, TargetQuality::P1080);
        assert_eq!(loaded.subtitle_size_pct, 80);
        let _ = fs::remove_dir_all(dir);
    }
}
