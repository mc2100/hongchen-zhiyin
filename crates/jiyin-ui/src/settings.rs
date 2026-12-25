//! The listener's choices, kept in `settings.json` in the app's data folder,
//! as `settings.go` keeps them.

use gpui_kit::component::ThemeMode;
use jiyin_core::{Setting, SettingOption};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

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

    /// The code plugins know the language by, as `host.language()` and
    /// their `locales/` files spell it: `zh-CN` or `en`.
    pub fn plugin_code(self) -> &'static str {
        match self {
            Language::Chinese => "zh-CN",
            _ => "en",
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

/// How Now Playing shows the song playing: its cover, or one of the retro
/// players, as `playerStyles` in `ui_retro.go` lists them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerStyle {
    #[default]
    #[serde(rename = "")]
    Cover,
    #[serde(rename = "vinyl")]
    Vinyl,
    #[serde(rename = "cassette")]
    Cassette,
}

impl PlayerStyle {
    /// Every style, in the order settings show them.
    pub const ALL: [PlayerStyle; 3] = [PlayerStyle::Cover, PlayerStyle::Vinyl, PlayerStyle::Cassette];

    /// What it is called.
    pub fn name(self) -> &'static str {
        match self {
            PlayerStyle::Cover => "Cover",
            PlayerStyle::Vinyl => "Vinyl",
            PlayerStyle::Cassette => "Cassette",
        }
    }

    /// Whether it is the plain cover, which MyGo leaves out of the file.
    pub fn is_cover(&self) -> bool {
        *self == PlayerStyle::Cover
    }
}

/// The control a source's setting is shown with, as `typedSourceSetting` in
/// `ui_source_settings.go` decides: a native control only when the metadata
/// can be trusted, otherwise the text field it has always had.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingControl {
    Text,
    Password,
    Boolean,
    Select,
}

/// Whether a select's options can be used as they are: some, with each value
/// and each label distinct and no label empty, as `validSettingOptions` in
/// `ui_source_settings.go` checks before choosing a native select.
pub(crate) fn valid_setting_options(options: &[SettingOption]) -> bool {
    if options.is_empty() {
        return false;
    }
    let mut values = std::collections::HashSet::new();
    let mut labels = std::collections::HashSet::new();
    for option in options {
        if option.label.is_empty()
            || !values.insert(option.value.as_str())
            || !labels.insert(option.label.as_str())
        {
            return false;
        }
    }
    true
}

/// The control a setting gets, given what its source holds now: a boolean
/// holding anything but empty, `true` or `false`, a select with ambiguous
/// options, or a kind the app doesn't know, keeps the text field rather than
/// silently changing the saved value.
pub(crate) fn setting_control(setting: &Setting, current: &str) -> SettingControl {
    match setting.kind.as_deref().unwrap_or("text") {
        "password" => SettingControl::Password,
        "boolean" if current.is_empty() || current == "true" || current == "false" => {
            SettingControl::Boolean
        }
        "select" if valid_setting_options(&setting.options) => SettingControl::Select,
        _ => SettingControl::Text,
    }
}

/// What a select shows: each option's label with its value, and, when the
/// current value isn't one of them, that value first as `Current value [x]`
/// without a value of its own, as `buildOptions` in `ui_source_settings.go`
/// keeps a legacy value visible and untouched.
pub(crate) fn select_choices(
    setting: &Setting,
    current: &str,
    lang: Language,
) -> Vec<(Option<String>, String)> {
    let mut choices: Vec<(Option<String>, String)> = setting
        .options
        .iter()
        .map(|option| (Some(option.value.clone()), option.label.clone()))
        .collect();
    if !setting.options.iter().any(|option| option.value == current) {
        let mut label = format!("{} [{current}]", crate::i18n::tr(lang, "Current value"));
        while choices.iter().any(|(_, existing)| existing == &label) {
            label.push(' ');
        }
        choices.insert(0, (None, label));
    }
    choices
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
    /// The ID of the source last used, which the app opens on again, as
    /// `Source` in `settings.go` keeps it; empty means the first one.
    #[serde(rename = "source", default, skip_serializing_if = "String::is_empty")]
    pub source: String,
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
    /// Whether lyrics show on the stage, Folia's style, when Now Playing
    /// opens or the bar's lyrics button is pressed, as `LyricsStage` in
    /// `settings.go` keeps it.
    #[serde(rename = "lyricsStage", default, skip_serializing_if = "is_false")]
    pub lyrics_stage: bool,
    /// How the stage sets its lyrics, as `StageStyle` in `settings.go` keeps
    /// it: Flow, which is left out of the file, Steps or Tilt.
    #[serde(
        rename = "stageStyle",
        default,
        skip_serializing_if = "StageStyle::is_flow"
    )]
    pub stage_style: StageStyle,
    /// Whether each word throws sparks on the stage as it is sung, as
    /// `StageSparks` in `settings.go` keeps it.
    #[serde(rename = "stageSparks", default)]
    pub stage_sparks: bool,
    /// How Now Playing shows the song playing, as `PlayerStyle` in
    /// `settings.go` keeps it: Cover, left out of the file, Vinyl or Cassette.
    #[serde(
        rename = "playerStyle",
        default,
        skip_serializing_if = "PlayerStyle::is_cover"
    )]
    pub player_style: PlayerStyle,
    /// Whether the progress bars trail smoke like a comet while music plays,
    /// as `settings.Smoke` in `settings.go` keeps it.
    #[serde(rename = "smoke", default)]
    pub smoke: bool,
    /// Whether Now Playing's backdrop turns into fog in the cover's colors,
    /// as `settings.Fog` in `settings.go` keeps it.
    #[serde(rename = "fog", default)]
    pub fog_backdrop: bool,
    /// Whether Now Playing opens out of the cover in the player bar and
    /// shrinks back into it, rather than sliding up from the bottom, as
    /// `GrowFromCover` in `settings.go` keeps it.
    #[serde(rename = "growFromCover", default)]
    pub grow_from_cover: bool,
    /// The share, in percent, of a cover's shown size covers are asked for
    /// at: 100 keeps what the layout asks for, 50 fetches and decodes half as
    /// wide pictures, saving memory and network.
    #[serde(rename = "coverScale", default = "default_cover_scale")]
    pub cover_scale: u32,
    /// Where GitHub downloads go: empty tries built-in mirrors first and
    /// falls back to GitHub; `direct` uses GitHub only; anything else is a
    /// mirror prefix put in front of the address.
    #[serde(rename = "githubMirror", default, skip_serializing_if = "String::is_empty")]
    pub github_mirror: String,
    /// Whether coding agents may use the app over MCP, as `Agents` in
    /// `settings.go` keeps it.
    #[serde(rename = "agents", default, skip_serializing_if = "is_false")]
    pub agents: bool,
    /// When plugins were last checked for new versions, once a day, as
    /// `PluginsChecked` in `settings.go` keeps it (RFC 3339, absent when
    /// never).
    #[serde(rename = "pluginsChecked", default, skip_serializing_if = "Option::is_none")]
    pub plugins_checked: Option<String>,
    /// The newer versions the last check found, by plugin ID, as
    /// `PluginUpdates` in `settings.go` keeps them.
    #[serde(rename = "pluginUpdates", default, skip_serializing_if = "HashMap::is_empty")]
    pub plugin_updates: HashMap<String, String>,
    /// Whether the app checks GitHub for a new version once a day, as the
    /// updater's `AutomaticChecks` has it: on unless turned off.
    #[serde(
        rename = "updateChecks",
        default = "default_true",
        skip_serializing_if = "is_true"
    )]
    pub update_checks: bool,
    /// Whether a new version is downloaded in the background, to take effect
    /// the next time the app opens, as `AutomaticDownloads` has it; it needs
    /// automatic checks and starts off.
    #[serde(rename = "updateDownloads", default, skip_serializing_if = "is_false")]
    pub update_downloads: bool,
    /// When the app last looked for a new version (RFC 3339, absent when
    /// never), as `LastCheck` in the updater has it.
    #[serde(
        rename = "updatesChecked",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub updates_checked: Option<String>,
    /// The plugins the listener has turned off, by ID, as `DisabledPlugins`
    /// in `settings.go` keeps them: they stay installed but bring nothing
    /// into the app until turned back on.
    #[serde(rename = "disabledPlugins", default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_plugins: Vec<String>,
    /// Where they are kept; not a choice of the listener's.
    #[serde(skip)]
    path: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            appearance: Appearance::default(),
            language: Language::default(),
            source: String::new(),
            search_history: Vec::new(),
            hot_comments: false,
            quality: Quality::default(),
            normalize: true,
            cache_mb: 2048,
            volume: 0.8,
            lyrics_stage: false,
            stage_style: StageStyle::Flow,
            stage_sparks: false,
            player_style: PlayerStyle::Cover,
            smoke: false,
            fog_backdrop: false,
            grow_from_cover: false,
            cover_scale: 100,
            github_mirror: String::new(),
            agents: false,
            plugins_checked: None,
            plugin_updates: HashMap::new(),
            update_checks: true,
            update_downloads: false,
            updates_checked: None,
            disabled_plugins: Vec::new(),
            path: None,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_cover_scale() -> u32 {
    100
}

/// Keeps a cover quality percentage sensible: from 10% to 200%.
pub fn clamp_cover_scale(percent: u32) -> u32 {
    percent.clamp(10, 200)
}

fn is_true(value: &bool) -> bool {
    *value
}

fn is_false(value: &bool) -> bool {
    !*value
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

/// The current time as RFC 3339 in UTC, as Go writes a `time.Time`.
pub fn now_rfc3339() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format_rfc3339(secs)
}

fn format_rfc3339(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3_600,
        (rem % 3_600) / 60,
        rem % 60
    )
}

/// Reads an RFC 3339 time, as Go's `time.Time` writes one, into seconds since
/// the Unix epoch.
pub fn parse_rfc3339(text: &str) -> Option<i64> {
    let text = text.trim();
    let (date, rest) = text.split_once(|c| c == 'T' || c == 't' || c == ' ')?;
    let mut parts = date.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (clock, offset) = if let Some(clock) = rest.strip_suffix(['Z', 'z']) {
        (clock, 0i64)
    } else if let Some(pos) = rest.rfind(|c| c == '+' || c == '-') {
        let (clock, zone) = rest.split_at(pos);
        let sign = if zone.starts_with('-') { -1 } else { 1 };
        let zone = &zone[1..];
        let (hours, minutes) = zone.split_once(':')?;
        let hours: i64 = hours.parse().ok()?;
        let minutes: i64 = minutes.parse().ok()?;
        (clock, sign * (hours * 3_600 + minutes * 60))
    } else {
        (rest, 0)
    };
    let clock = clock.split('.').next().unwrap_or(clock);
    let mut parts = clock.split(':');
    let hour: i64 = parts.next()?.parse().ok()?;
    let minute: i64 = parts.next()?.parse().ok()?;
    let second: i64 = parts.next().unwrap_or("0").parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second - offset)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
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
    fn source_settings_use_a_control_only_when_their_metadata_can_be_trusted() {
        let setting = |kind: Option<&str>, options: Vec<SettingOption>| Setting {
            key: "k".into(),
            label: "K".into(),
            help: None,
            link: None,
            kind: kind.map(str::to_string),
            options,
        };
        let option = |value: &str, label: &str| SettingOption {
            value: value.into(),
            label: label.into(),
        };
        // A select needs some options, with distinct values and labels.
        assert!(!valid_setting_options(&[]));
        assert!(valid_setting_options(&[option("a", "A"), option("b", "B")]));
        assert!(!valid_setting_options(&[option("a", "A"), option("a", "B")]));
        assert!(!valid_setting_options(&[option("a", "A"), option("b", "A")]));
        assert!(!valid_setting_options(&[option("a", "")]));
        let good = setting(Some("select"), vec![option("a", "A")]);
        assert_eq!(setting_control(&good, "a"), SettingControl::Select);
        let bad = setting(Some("select"), vec![option("a", "A"), option("a", "B")]);
        assert_eq!(setting_control(&bad, "a"), SettingControl::Text);
        // A boolean knows only empty, true and false.
        let boolean = setting(Some("boolean"), vec![]);
        assert_eq!(setting_control(&boolean, ""), SettingControl::Boolean);
        assert_eq!(setting_control(&boolean, "true"), SettingControl::Boolean);
        assert_eq!(setting_control(&boolean, "yes"), SettingControl::Text);
        assert_eq!(
            setting_control(&setting(Some("password"), vec![]), "secret"),
            SettingControl::Password
        );
        assert_eq!(
            setting_control(&setting(None, vec![]), "x"),
            SettingControl::Text
        );
        // An unlisted value stays visible first, labelled with what it is.
        let select = setting(Some("select"), vec![option("a", "A"), option("b", "B")]);
        assert_eq!(
            select_choices(&select, "a", Language::English),
            vec![
                (Some("a".into()), "A".into()),
                (Some("b".into()), "B".into())
            ]
        );
        let unlisted = select_choices(&select, "legacy", Language::Chinese);
        assert_eq!(unlisted[0], (None, "当前值 [legacy]".into()));
        assert_eq!(unlisted.len(), 3);
        // A label that matches the unlisted one is kept distinct.
        let mut colliding = setting(Some("select"), vec![option("x", "A")]);
        colliding.options.push(option("y", "当前值 [legacy]"));
        assert_eq!(
            select_choices(&colliding, "legacy", Language::Chinese)[0].1,
            "当前值 [legacy] "
        );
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
        // Sparks are off until asked for, and read as MyGo writes them.
        assert!(!Settings::default().stage_sparks);
        let settings: Settings =
            serde_json::from_str(r#"{"stageSparks":true}"#).expect("settings");
        assert!(settings.stage_sparks);
        // Lyrics show on the stage only once chosen, as MyGo's LyricsStage
        // keeps the choice for the next song.
        assert!(!Settings::default().lyrics_stage);
        let stage: Settings =
            serde_json::from_str(r#"{"lyricsStage":true}"#).expect("settings");
        assert!(stage.lyrics_stage);
        let json = serde_json::to_string(&stage).expect("settings");
        assert!(json.contains(r#""lyricsStage":true"#));
        let json = serde_json::to_string(&Settings::default()).expect("settings");
        assert!(!json.contains("lyricsStage"));
        // The player style reads as MyGo writes it, and Cover is left out.
        assert_eq!(Settings::default().player_style, PlayerStyle::Cover);
        let vinyl: Settings =
            serde_json::from_str(r#"{"playerStyle":"vinyl"}"#).expect("settings");
        assert_eq!(vinyl.player_style, PlayerStyle::Vinyl);
        let cassette: Settings =
            serde_json::from_str(r#"{"playerStyle":"cassette"}"#).expect("settings");
        assert_eq!(cassette.player_style, PlayerStyle::Cassette);
        let cover = Settings::default();
        let json = serde_json::to_string(&cover).expect("settings");
        assert!(!json.contains("playerStyle"));
        let json = serde_json::to_string(&vinyl).expect("settings");
        assert!(json.contains(r#""playerStyle":"vinyl""#));
        // The fog backdrop is off until asked for, and read as MyGo writes it.
        assert!(!Settings::default().fog_backdrop);
        let fog: Settings = serde_json::from_str(r#"{"fog":true}"#).expect("settings");
        assert!(fog.fog_backdrop);
        let json = serde_json::to_string(&fog).expect("settings");
        assert!(json.contains(r#""fog":true"#));
        // The smoke on the progress bar is off until asked for, as MyGo keeps it.
        assert!(!Settings::default().smoke);
        let smoke: Settings = serde_json::from_str(r#"{"smoke":true}"#).expect("settings");
        assert!(smoke.smoke);
        let json = serde_json::to_string(&smoke).expect("settings");
        assert!(json.contains(r#""smoke":true"#));
        // Growing out of the cover is off until asked for, as MyGo keeps it.
        assert!(!Settings::default().grow_from_cover);
        let grow: Settings =
            serde_json::from_str(r#"{"growFromCover":true}"#).expect("settings");
        assert!(grow.grow_from_cover);
        let json = serde_json::to_string(&grow).expect("settings");
        assert!(json.contains(r#""growFromCover":true"#));
    }

    #[test]
    fn plugin_update_checks_are_kept_as_mygo_writes_them() {
        // The file MyGo leaves behind is still read: when it last checked,
        // and the versions it found.
        let settings: Settings = serde_json::from_str(
            r#"{"pluginsChecked":"2026-12-19T10:00:00.123456789+08:00","pluginUpdates":{"gh":"0.2.0"}}"#,
        )
        .expect("settings");
        assert_eq!(settings.plugin_updates.get("gh").map(String::as_str), Some("0.2.0"));
        assert_eq!(
            parse_rfc3339(settings.plugins_checked.as_deref().unwrap()),
            Some(1_797_645_600)
        );
        // A time to the second, in UTC, reads back as itself.
        assert_eq!(parse_rfc3339("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_rfc3339("2026-12-19T02:00:00Z"), Some(1_797_645_600));
        assert_eq!(parse_rfc3339("not a time"), None);
        let now = now_rfc3339();
        let parsed = parse_rfc3339(&now).expect("now");
        let actual = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        assert!((parsed - actual).abs() <= 2);
        // Nothing found leaves the field out of the file, as MyGo's omitempty does.
        let json = serde_json::to_string(&Settings::default()).expect("settings");
        assert!(!json.contains("pluginUpdates"));
        assert!(!json.contains("pluginsChecked"));
        assert!(!json.contains("disabledPlugins"));
        // The source last used reads as MyGo writes it, and is left out until
        // there is one.
        assert!(Settings::default().source.is_empty());
        assert!(!json.contains("\"source\""));
        let used: Settings =
            serde_json::from_str(r#"{"source":"netease"}"#).expect("settings");
        assert_eq!(used.source, "netease");
        let json = serde_json::to_string(&used).expect("settings");
        assert!(json.contains(r#""source":"netease""#));
        let off: Settings =
            serde_json::from_str(r#"{"disabledPlugins":["musicbrainz","lastfm"]}"#)
                .expect("settings");
        assert_eq!(off.disabled_plugins, vec!["musicbrainz", "lastfm"]);
        let json = serde_json::to_string(&off).expect("settings");
        assert!(json.contains(r#""disabledPlugins":["musicbrainz","lastfm"]"#));
    }

    #[test]
    fn update_preferences_start_as_the_updater_has_them() {
        let settings = Settings::default();
        assert!(settings.update_checks);
        assert!(!settings.update_downloads);
        assert!(settings.updates_checked.is_none());
        // The defaults are left out of the file, and read back when absent.
        let json = serde_json::to_string(&settings).expect("settings");
        assert!(!json.contains("updateChecks"));
        assert!(!json.contains("updateDownloads"));
        assert!(!json.contains("updatesChecked"));
        let read: Settings = serde_json::from_str(
            r#"{"updateChecks":false,"updateDownloads":true,"updatesChecked":"2026-12-19T10:00:00Z"}"#,
        )
        .expect("settings");
        assert!(!read.update_checks);
        assert!(read.update_downloads);
        assert_eq!(read.updates_checked.as_deref(), Some("2026-12-19T10:00:00Z"));
        let json = serde_json::to_string(&read).expect("settings");
        assert!(json.contains(r#""updateChecks":false"#));
        assert!(json.contains(r#""updateDownloads":true"#));
    }
}
