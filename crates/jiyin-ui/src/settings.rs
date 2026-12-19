//! The listener's choices, kept in `settings.json` in the app's data folder,
//! as `settings.go` keeps them.

use gpui_kit::component::ThemeMode;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// What the windows look like: light, dark, or whatever the system says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    /// Follow the system, changing as it changes.
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    /// Every appearance, in the order settings show them.
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];

    /// What it is called.
    pub fn name(self) -> &'static str {
        match self {
            Appearance::System => "System",
            Appearance::Light => "Light",
            Appearance::Dark => "Dark",
        }
    }

    /// The theme this asks for, given whether the system is dark now.
    pub fn mode(self, system_is_dark: bool) -> ThemeMode {
        match self {
            Appearance::Light => ThemeMode::Light,
            Appearance::Dark => ThemeMode::Dark,
            Appearance::System if system_is_dark => ThemeMode::Dark,
            Appearance::System => ThemeMode::Light,
        }
    }
}

/// What the app speaks: English, Chinese, or whatever the system says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    /// Follow the system.
    #[default]
    System,
    English,
    Chinese,
}

impl Language {
    /// Every language, in the order settings show them.
    pub const ALL: [Language; 3] = [Language::System, Language::English, Language::Chinese];

    /// What it is called, in the language the app speaks now.
    pub fn name(self, now: Language) -> &'static str {
        match (self, now) {
            (Language::System, Language::Chinese) => "跟随系统",
            (Language::System, _) => "System",
            (Language::English, _) => "English",
            (Language::Chinese, _) => "中文",
        }
    }

    /// The language this asks for, given the system's tag.
    pub fn resolved(self, system: &str) -> Language {
        match self {
            Language::System => {
                if system.to_ascii_lowercase().starts_with("zh") {
                    Language::Chinese
                } else {
                    Language::English
                }
            }
            chosen => chosen,
        }
    }
}

/// How many searches the history keeps, as `searchHistoryLimit` in
/// `ui_search.go` counts them.
pub const SEARCH_HISTORY_LIMIT: usize = 20;

/// What is asked of plugins that have a choice, by what it sounds like.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    Standard,
    #[default]
    High,
    Lossless,
}

impl Quality {
    /// Every quality, in the order settings show them.
    pub const ALL: [Quality; 3] = [Quality::Standard, Quality::High, Quality::Lossless];

    /// What it is called.
    pub fn name(self) -> &'static str {
        match self {
            Quality::Standard => "Standard",
            Quality::High => "High",
            Quality::Lossless => "Lossless",
        }
    }

    /// What is asked of the source.
    pub fn level(self) -> &'static str {
        match self {
            Quality::Standard => "standard",
            Quality::High => "high",
            Quality::Lossless => "lossless",
        }
    }
}

/// How the stage sets its lyrics: Flow, Folia's classic, or one of its other
/// visualizers, as `stageStyles` in `ui_stage_styles.go` lists them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StageStyle {
    #[default]
    #[serde(rename = "")]
    Flow,
    #[serde(rename = "partita")]
    Steps,
    #[serde(rename = "tilt")]
    Tilt,
}

impl StageStyle {
    /// Every style, in the order the stage's menu lists them.
    pub const ALL: [StageStyle; 3] = [StageStyle::Flow, StageStyle::Steps, StageStyle::Tilt];

    /// What it is called.
    pub fn name(self) -> &'static str {
        match self {
            StageStyle::Flow => "Flow",
            StageStyle::Steps => "Steps",
            StageStyle::Tilt => "Tilt",
        }
    }

    /// Whether it is the classic Flow, which MyGo leaves out of the file.
    pub fn is_flow(&self) -> bool {
        *self == StageStyle::Flow
    }
}

/// The sizes the song cache may take, in megabytes, as `cacheLimits` in
/// `settings.go` lists them; 0 keeps none.
pub const CACHE_LIMITS: [(u64, &str); 5] = [
    (0, "Off"),
    (1024, "1 GB"),
    (2048, "2 GB"),
    (5120, "5 GB"),
    (10240, "10 GB"),
];

/// The listener's choices, and where they were loaded from.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub appearance: Appearance,
    pub language: Language,
    /// The searches submitted, most recent first, as MyGo keeps them.
    #[serde(rename = "searchHistory")]
    pub search_history: Vec<String>,
    /// A song's top comments show in its quiet parts, in place of the lyrics,
    /// as `settings.HotComments` in `settings.go` keeps it.
    #[serde(rename = "hotComments")]
    pub hot_comments: bool,
    /// What is asked of sources: standard, high or lossless.
    pub quality: Quality,
    /// Whether songs' loudness is evened out, by what their source measured.
    pub normalize: bool,
    /// How many megabytes the songs kept on disk may take; 0 keeps none.
    #[serde(rename = "cacheMB")]
    pub cache_mb: u64,
    /// Where the volume was left, from 0 to 1, as `settings.Volume` keeps it.
    pub volume: f32,
    /// How the stage sets its lyrics, as `StageStyle` in `settings.go` keeps
    /// it: Flow, which is left out of the file, Steps or Tilt.
    #[serde(
        rename = "stageStyle",
        default,
        skip_serializing_if = "StageStyle::is_flow"
    )]
    pub stage_style: StageStyle,
    /// Where they are kept; not a choice of the listener's.
    #[serde(skip)]
    path: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            appearance: Appearance::default(),
            language: Language::default(),
            search_history: Vec::new(),
            hot_comments: false,
            quality: Quality::default(),
            normalize: true,
            cache_mb: 2048,
            volume: 0.8,
            stage_style: StageStyle::Flow,
            path: None,
        }
    }
}

impl Settings {
    /// Reads the settings in `data_dir`, or answers the defaults.
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("settings.json");
        let mut settings: Settings = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        settings.path = Some(path);
        settings
    }

    /// Puts `query` first in the history of searches, once, as
    /// `rememberSearch` in `ui_search.go` does.
    pub fn remember_search(&mut self, query: &str) {
        let query = query.trim();
        if query.is_empty() {
            return;
        }
        let mut history = vec![query.to_string()];
        for search in &self.search_history {
            if search != query && history.len() < SEARCH_HISTORY_LIMIT {
                history.push(search.clone());
            }
        }
        self.search_history = history;
    }

    /// Forgets every search before.
    pub fn clear_search_history(&mut self) {
        self.search_history.clear();
    }

    /// Keeps the settings where they were loaded from, whole or not at all.
    pub fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let Ok(json) = serde_json::to_string_pretty(self) else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let part = path.with_extension("json.part");
        if std::fs::write(&part, json).is_ok() {
            let _ = std::fs::rename(&part, path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appearance_reads_as_mygo_writes_it() {
        // The file MyGo leaves behind is still read.
        let settings: Settings =
            serde_json::from_str(r#"{"appearance":"dark"}"#).expect("settings");
        assert_eq!(settings.appearance, Appearance::Dark);
        // Missing, or a word from a newer app, means the system's.
        let settings: Settings = serde_json::from_str("{}").expect("settings");
        assert_eq!(settings.appearance, Appearance::System);
        let settings: Settings =
            serde_json::from_str(r#"{"appearance":"sepia"}"#).unwrap_or_default();
        assert_eq!(settings.appearance, Appearance::System);
    }

    #[test]
    fn the_system_decides_only_when_asked_to() {
        assert_eq!(Appearance::System.mode(true), ThemeMode::Dark);
        assert_eq!(Appearance::System.mode(false), ThemeMode::Light);
        // A choice of the listener's stands, whatever the system says.
        assert_eq!(Appearance::Light.mode(true), ThemeMode::Light);
        assert_eq!(Appearance::Dark.mode(false), ThemeMode::Dark);
    }

    #[test]
    fn the_language_is_kept_as_it_is_written() {
        let settings: Settings =
            serde_json::from_str(r#"{"appearance":"dark","language":"chinese"}"#)
                .expect("settings");
        assert_eq!(settings.language, Language::Chinese);
        // Left to the system, it asks the system.
        assert_eq!(
            Language::System.resolved("zh-Hans-CN"),
            Language::Chinese
        );
        assert_eq!(Language::System.resolved("en-GB"), Language::English);
        // A choice stands whatever the system speaks.
        assert_eq!(Language::English.resolved("zh"), Language::English);
    }

    #[test]
    fn playback_and_cache_settings_start_as_mygo_does() {
        let settings = Settings::default();
        assert_eq!(settings.quality, Quality::High);
        assert!(settings.normalize);
        assert_eq!(settings.cache_mb, 2048);
        let settings: Settings = serde_json::from_str(
            r#"{"quality":"lossless","normalize":false,"cacheMB":5120}"#,
        )
        .expect("settings");
        assert_eq!(settings.quality, Quality::Lossless);
        assert!(!settings.normalize);
        assert_eq!(settings.cache_mb, 5120);
        assert!((settings.volume - 0.8).abs() < f32::EPSILON);
        let settings: Settings = serde_json::from_str(r#"{"volume":0.35}"#).expect("settings");
        assert!((settings.volume - 0.35).abs() < 1e-6);
        assert_eq!(Quality::Standard.level(), "standard");
        assert_eq!(Quality::Lossless.level(), "lossless");
    }

    #[test]
    fn the_searches_before_are_kept_most_recent_first() {
        // The file MyGo leaves behind is still read.
        let settings: Settings =
            serde_json::from_str(r#"{"searchHistory":["壱雫空","迷星叫"]}"#).expect("settings");
        assert_eq!(settings.search_history, ["壱雫空", "迷星叫"]);

        let mut settings = Settings::default();
        for query in ["壱雫空", "迷星叫", "壱雫空"] {
            settings.remember_search(query);
        }
        // Searched for again, a query moves first rather than repeating.
        assert_eq!(settings.search_history, ["壱雫空", "迷星叫"]);
        // It keeps only so many, dropping the oldest.
        for count in 0..SEARCH_HISTORY_LIMIT + 5 {
            settings.remember_search(&count.to_string());
        }
        assert_eq!(settings.search_history.len(), SEARCH_HISTORY_LIMIT);
        assert_eq!(
            settings.search_history[0],
            (SEARCH_HISTORY_LIMIT + 4).to_string()
        );
        settings.clear_search_history();
        assert!(settings.search_history.is_empty());
    }

    #[test]
    fn the_stage_style_reads_as_mygo_writes_it() {
        let settings = Settings::default();
        assert_eq!(settings.stage_style, StageStyle::Flow);
        let settings: Settings =
            serde_json::from_str(r#"{"stageStyle":"partita"}"#).expect("settings");
        assert_eq!(settings.stage_style, StageStyle::Steps);
        let settings: Settings =
            serde_json::from_str(r#"{"stageStyle":"tilt"}"#).expect("settings");
        assert_eq!(settings.stage_style, StageStyle::Tilt);
        let settings: Settings = serde_json::from_str(r#"{"stageStyle":""}"#).expect("settings");
        assert_eq!(settings.stage_style, StageStyle::Flow);
        // Flow is left out of the file, as MyGo's omitempty leaves it.
        let flow = Settings {
            stage_style: StageStyle::Flow,
            ..Settings::default()
        };
        let json = serde_json::to_string(&flow).expect("settings");
        assert!(!json.contains("stageStyle"));
        let tilted = Settings {
            stage_style: StageStyle::Tilt,
            ..Settings::default()
        };
        let json = serde_json::to_string(&tilted).expect("settings");
        assert!(json.contains(r#""stageStyle":"tilt""#));
    }
}
