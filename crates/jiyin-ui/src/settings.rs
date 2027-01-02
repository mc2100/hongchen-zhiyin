//! The listener's choices, kept in `settings.json` in the app's data folder,
//! as `settings.go` keeps them.

use gpui_kit::component::ThemeMode;
use jiyin_core::{Setting, SettingOption};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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

/// A byte budget large enough to stand for "no byte cap": the most-played
/// count is then the only limit. Kept below 1 TiB so a custom value can
/// never be mistaken for it.
pub const CACHE_UNLIMITED_MB: u64 = 1_048_576;
pub const CACHE_MIN_CUSTOM_MB: u64 = 64;
pub const CACHE_MAX_CUSTOM_MB: u64 = 102_400;
pub const PLAY_CACHE_MAX_CUSTOM: u32 = 9999;

/// Keeps a custom cache size inside what the page accepts.
pub fn clamp_cache_mb(megabytes: u64) -> u64 {
    megabytes.clamp(CACHE_MIN_CUSTOM_MB, CACHE_MAX_CUSTOM_MB)
}

/// Keeps a custom most-played song count inside what the page accepts.
pub fn clamp_play_cache_limit(songs: u32) -> u32 {
    songs.clamp(1, PLAY_CACHE_MAX_CUSTOM)
}

pub const ANIMATION_FPS_CHOICES: [u32; 5] = [15, 24, 30, 60, 120];
pub const ANIMATION_CURVES: [&str; 4] = ["smooth", "linear", "quick", "spring"];

pub fn clamp_animation_curve(curve: &str) -> String {
    let curve = curve.trim().to_ascii_lowercase();
    if ANIMATION_CURVES.contains(&curve.as_str()) {
        curve
    } else {
        default_animation_curve()
    }
}

pub fn clamp_animation_fps(fps: u32) -> u32 {
    fps.clamp(15, 120)
}

// ---- Floating lyrics settings ------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FloatingOrientation {
    #[default]
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FloatingAlign {
    Start,
    #[default]
    Center,
    End,
}

/// How a lyric line that does not fit the fixed lyric box adapts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FloatingLyricFit {
    /// Shrink only the overflowing line's font size (per row / per column).
    #[default]
    Shrink,
    /// Keep the font size and scroll the line inside the fixed box over the
    /// line's own duration with an adaptive speed.
    Scroll,
}

/// How the current line fills: a smooth progress fill that sweeps each glyph
/// like a bar, discrete per-character karaoke, or highlighting the whole line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FloatingKaraoke {
    Progress,
    #[default]
    Even,
    Line,
}

/// Used by Progress/Even when the lyric line has no per-word timing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FloatingKaraokeFallback {
    /// Spread characters evenly across the line duration.
    #[default]
    Even,
    /// Highlight the whole line as soon as it starts.
    Line,
}

/// Colour mode of the progress / volume bars when the beat pulse is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FloatingBarColorMode {
    /// Animated rainbow hue cycling through the whole wheel.
    Rainbow,
    /// Follow the active played/lyric colour.
    #[default]
    FollowText,
    /// Use the unplayed lyric colour (with its opacity).
    Unplayed,
    /// One user-picked custom colour.
    Custom,
    /// User-editable gradient script: `0:#FF0000,0.5:#00FF00,1:#0000FF`.
    Script,
    /// Static pastel gradient built from the shared colour-flow HSL settings.
    Gradient,
}

/// 三组浮条的并列标识：进度条 / 音量条 / 律动条。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BarKind {
    Progress,
    Volume,
    Rhythm,
}

impl BarKind {
    /// 三组条的固定遍历顺序，供 `sanitize()` 等统一循环使用。
    pub const ALL: [BarKind; 3] = [BarKind::Progress, BarKind::Volume, BarKind::Rhythm];
}

/// 进度/音量条与律动条样式枚举的统一包装（两组样式枚举原本各自独立）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarStyle {
    Bar(FloatingBarStyle),
    Rhythm(FloatingRhythmStyle),
}

impl BarStyle {
    /// 进度/音量条样式；律动条返回 `None`。
    pub fn bar(&self) -> Option<FloatingBarStyle> {
        match self {
            BarStyle::Bar(s) => Some(*s),
            BarStyle::Rhythm(_) => None,
        }
    }
    /// 律动条样式；进度/音量条返回 `None`。
    pub fn rhythm(&self) -> Option<FloatingRhythmStyle> {
        match self {
            BarStyle::Rhythm(s) => Some(*s),
            BarStyle::Bar(_) => None,
        }
    }
}

/// 单组浮条的并列配置：样式、粗细、动效、颜色模式、自定义色/渐变脚本、
/// 轨道底色，以及每风格数值参数、配色覆盖与取色来源。
///
/// 视图借用 `FloatingSettings` 内既有的扁平字段；旧 `settings.json` 的键名
/// 保持不变，反序列化与写回均沿用原有 serde 规则，旧配置无损读入。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarSpec<'a> {
    pub style: BarStyle,
    /// 条厚度（律动条为律动条高度），逻辑像素。
    pub thickness: f32,
    pub speed: f32,
    pub intensity: f32,
    /// 律动条幅度曲线（gamma）；进度/音量条恒为 1.0。
    pub contrast: f32,
    pub mode: FloatingBarColorMode,
    pub custom: &'a str,
    pub script: &'a str,
    /// 轨道底色 `(颜色, 不透明度)`；律动条无轨道，恒为 `("", 0.0)`。
    pub track: (&'a str, f32),
    pub params: &'a std::collections::BTreeMap<String, f32>,
    pub colors: &'a std::collections::BTreeMap<String, String>,
    pub color_source: &'a std::collections::BTreeMap<String, u8>,
}

/// 可写视图：仅暴露一组浮条可变的参数表 / 配色表 / 取色来源表；标量仍由
/// `FloatingSettings` 的既有字段持有，经既有入口修改，保持旧 JSON 结构不变。
#[derive(Debug)]
pub struct BarSpecMut<'a> {
    pub params: &'a mut std::collections::BTreeMap<String, f32>,
    pub colors: &'a mut std::collections::BTreeMap<String, String>,
    pub color_source: &'a mut std::collections::BTreeMap<String, u8>,
}

/// Visual treatment of the progress / volume bars. Every style shares the
/// same real value and hit area; only the drawing changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FloatingBarStyle {
    /// Minimal rounded fill (formerly followed by an optional gloss).
    #[serde(alias = "flow")]
    #[default]
    Solid,
    /// Minimal square-ended bar with a small corner radius.
    Square,
    /// Liquid jelly / gel tube with a wobbling waterline and big soft smoke.
    Jelly,
    /// Material 3 wavy slider: wavy ribbon + pill thumb + thick track.
    Wave,
    /// Material 2 wavy slider: thin squiggle + circle thumb + thin track.
    WaveM2,
    /// Pixel-square mosaic tiles (formerly candy stripes).
    #[serde(alias = "stripes")]
    Mosaic,
    /// Segmented blocks.
    Segments,
    /// Layered neon tube with halo.
    Glow,
    /// Rising bubbles inside the filled range (no background plate).
    Bubbles,
    /// Self-designed flowing aurora / iridescent light ribbons (cheap, vivid).
    Aurora,
}

/// Independent decorative rhythm visualiser strip drawn outside the two
/// value bars; purely visual, never tied to the real progress or volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FloatingRhythmStyle {
    /// A row of bouncing spectrum bars.
    #[default]
    Bars,
    /// A travelling waveform line.
    Wave,
    /// Bouncing neon dots.
    Dots,
    /// An ECG / pulse line with beat spikes.
    Pulse,
}

/// How the playback page derives its backdrop tint from the cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaybackBackgroundColor {
    /// Extracted cover theme colour.
    #[default]
    Cover,
    /// Opposite hue (complementary clash) of the cover theme.
    Complement,
    /// User-picked overlay colour.
    Custom,
}

/// Ken Burns style motion applied to the cover artwork behind Now Playing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaybackBackgroundMotion {
    /// Still image.
    Off,
    /// Slow breathing zoom.
    Zoom,
    /// Slow sideways / vertical drift.
    Pan,
    /// Circular orbit drift.
    Rotate,
    /// Zoom combined with drift.
    #[default]
    ZoomPan,
    /// One of the behaviours chosen deterministically per song.
    Random,
}

/// Which blur algorithm the playback backdrop uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaybackBlurMode {
    /// Smooth gaussian-like blur (downsampled cover, bilinear upscale).
    #[default]
    Gaussian,
    /// Frosted glass: heavier blur plus a fine noise/frost grain.
    Glass,
    /// Pixel mosaic: tiny thumbnails upscaled with hard steps.
    Pixel,
}

/// Easing curve for the backdrop motion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaybackMotionEasing {
    /// Constant-speed back and forth.
    Linear,
    /// Smooth sine-style ease in and out.
    #[default]
    EaseInOut,
    /// Fast start, slow settle.
    EaseOut,
    /// Springy overshoot.
    Elastic,
}

/// Where the hover toolbar sits. Horizontal uses Top/Bottom, vertical uses
/// Left/Right; progress and volume bars sit on the opposite edges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FloatingToolbarSide {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

/// One user-editable colour scheme (方案一…方案六). Selecting a scheme copies
/// its colours into the live fields; editing a live colour writes it back into
/// the active scheme so every scheme keeps its own palette.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct FloatingColorScheme {
    pub name: String,
    pub played: String,
    pub unplayed: String,
    pub shadow: String,
    pub stroke: String,
    pub border: String,
    pub bg_interactive: String,
    pub bg_idle: String,
}

impl Default for FloatingColorScheme {
    fn default() -> Self {
        Self {
            name: "1".into(),
            played: "#FFFFFF".into(),
            unplayed: "#C8D0DC".into(),
            shadow: "#000000".into(),
            stroke: "#000000".into(),
            border: "#FFFFFF".into(),
            bg_interactive: "#000000".into(),
            bg_idle: "#000000".into(),
        }
    }
}

pub fn default_floating_color_schemes() -> Vec<FloatingColorScheme> {
    vec![
        FloatingColorScheme {
            name: "1".into(),
            played: "#FFFFFF".into(),
            unplayed: "#C8D0DC".into(),
            shadow: "#000000".into(),
            stroke: "#000000".into(),
            border: "#FFFFFF".into(),
            bg_interactive: "#000000".into(),
            bg_idle: "#000000".into(),
        },
        FloatingColorScheme {
            name: "2".into(),
            played: "#FFD166".into(),
            unplayed: "#FFE8B0".into(),
            shadow: "#2A1600".into(),
            stroke: "#2A1600".into(),
            border: "#FFD166".into(),
            bg_interactive: "#1A0F00".into(),
            bg_idle: "#000000".into(),
        },
        FloatingColorScheme {
            name: "3".into(),
            played: "#7FE7FF".into(),
            unplayed: "#BFEFFF".into(),
            shadow: "#00222E".into(),
            stroke: "#003344".into(),
            border: "#7FE7FF".into(),
            bg_interactive: "#001820".into(),
            bg_idle: "#000000".into(),
        },
        FloatingColorScheme {
            name: "4".into(),
            played: "#FF8FC7".into(),
            unplayed: "#FFD1E8".into(),
            shadow: "#33001A".into(),
            stroke: "#4A0026".into(),
            border: "#FF8FC7".into(),
            bg_interactive: "#260014".into(),
            bg_idle: "#000000".into(),
        },
        FloatingColorScheme {
            name: "5".into(),
            played: "#7CFFCB".into(),
            unplayed: "#C7FFE6".into(),
            shadow: "#003322".into(),
            stroke: "#004433".into(),
            border: "#7CFFCB".into(),
            bg_interactive: "#001A14".into(),
            bg_idle: "#000000".into(),
        },
        FloatingColorScheme {
            name: "6".into(),
            played: "#C6A0FF".into(),
            unplayed: "#E6D4FF".into(),
            shadow: "#1E0A33".into(),
            stroke: "#2A1047".into(),
            border: "#C6A0FF".into(),
            bg_interactive: "#140A26".into(),
            bg_idle: "#000000".into(),
        },
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FloatingTopmost {
    /// Normal always-on-top.
    #[default]
    Normal,
    /// Always-on-top over borderless/windowed fullscreen apps.
    Windowed,
    /// Re-assert highest z-order aggressively (cannot beat secure desktop/UAC).
    Force,
}

impl FloatingTopmost {
    pub fn level(self) -> u8 {
        match self {
            FloatingTopmost::Normal => 0,
            FloatingTopmost::Windowed => 1,
            FloatingTopmost::Force => 2,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            FloatingTopmost::Normal => "Normal",
            FloatingTopmost::Windowed => "Windowed Fullscreen",
            FloatingTopmost::Force => "Force Highest",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UnlockCorner {
    TopLeft,
    #[default]
    TopRight,
    BottomLeft,
    BottomRight,
}

impl UnlockCorner {
    pub fn code(self) -> &'static str {
        match self {
            UnlockCorner::TopLeft => "topleft",
            UnlockCorner::TopRight => "topright",
            UnlockCorner::BottomLeft => "bottomleft",
            UnlockCorner::BottomRight => "bottomright",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            UnlockCorner::TopLeft => "Top Left",
            UnlockCorner::TopRight => "Top Right",
            UnlockCorner::BottomLeft => "Bottom Left",
            UnlockCorner::BottomRight => "Bottom Right",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TranslationMode {
    /// Original line plus translation below it.
    #[default]
    Bilingual,
    /// Translation replaces the original line.
    Replace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TranslationAlign {
    Top,
    #[default]
    Center,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PronunciationLayout {
    /// One pronunciation row for the whole line.
    #[default]
    WholeLine,
    /// Ruby text attached above each word/character.
    Ruby,
}

/// One slot's offset relative to the overlay's content box. `x` grows to the
/// right and `y` grows upward, as the settings page tells the listener.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct FloatingOffset {
    pub x: f32,
    pub y: f32,
}


/// Parses `#RGB`, `#RRGGBB` or `#RRGGBBAA` into straight RGBA bytes.
pub fn parse_hex_rgba(input: &str) -> Option<[u8; 4]> {
    let s = input.trim().trim_start_matches('#');
    let hex = |b: u8| -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    };
    let byte = |i: usize| -> Option<u8> { Some(hex(*s.as_bytes().get(i)?)? * 16 + hex(*s.as_bytes().get(i + 1)?)?) };
    match s.len() {
        3 => {
            let r = hex(s.as_bytes()[0])? * 17;
            let g = hex(s.as_bytes()[1])? * 17;
            let b = hex(s.as_bytes()[2])? * 17;
            Some([r, g, b, 255])
        }
        6 => Some([byte(0)?, byte(2)?, byte(4)?, 255]),
        8 => Some([byte(0)?, byte(2)?, byte(4)?, byte(6)?]),
        _ => None,
    }
}

/// Returns the canonical `#RRGGBB` or `#RRGGBBAA` spelling of a colour, or
/// `None` when the text is not a colour. Used to validate hex inputs.
pub fn normalize_hex_color(input: &str) -> Option<String> {
    let [r, g, b, a] = parse_hex_rgba(input)?;
    if a == 255 {
        Some(format!("#{r:02X}{g:02X}{b:02X}"))
    } else {
        Some(format!("#{r:02X}{g:02X}{b:02X}{a:02X}"))
    }
}

/// Everything the desktop floating lyrics overlay remembers. Kept inside
/// `Settings` as `floatingLyrics`; unrelated fields keep their own old
/// behaviour. Heavy features are gated off by default and only cost anything
/// after being enabled and, for local models/dictionaries, downloaded.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct FloatingSettings {
    /// Master switch; no window or ticker exists while this is off.
    pub enabled: bool,
    /// Locked overlay is click-through and shows only the small unlock corner.
    pub locked: bool,
    pub orientation: FloatingOrientation,
    /// 仅竖排生效：把标点/符号顺时针旋转 90°，正文字形与阴影/描边识别仍按未旋转方向计算。
    #[serde(default)]
    pub rotate_symbols: bool,
    /// 另一排列方向（横排 / 竖排）的独立参数集：横排与竖排是两套互不共享的预设，
    /// 切换方向时整套参数互换，切回来时恢复该方向上次的设置。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alt_profile: Option<Box<FloatingSettings>>,
    /// Horizontal: rows. Vertical: columns. Single line is 1, double is 2.
    pub lines: u32,
    /// Independent offset for each slot, relative to the content box.
    pub slot_offsets: Vec<FloatingOffset>,
    /// Per-slot alignment (0 Start, 1 Center, 2 End). Missing = follow `align`.
    /// Alignment is applied first; the slot offset is applied afterwards.
    #[serde(default)]
    pub slot_aligns: Vec<u8>,
    /// Per-line overflow strategy: shrink just that line, or scroll it.
    #[serde(default)]
    pub lyric_fit_mode: FloatingLyricFit,
    /// Keep the visible page fixed until EVERY line on that page finishes,
    /// then swap in the next page. Off advances one line at a time.
    #[serde(default = "default_true")]
    pub lyric_page_turn: bool,
    /// Off by default: finished lines keep their full played highlight colour.
    /// When on, finished lines (the previously read line) paint their glyphs
    /// in `read_prev_color` instead.
    #[serde(default)]
    pub dim_read_lines: bool,
    /// Colour of already-finished lines when `dim_read_lines` is on.
    #[serde(default = "default_read_prev_color")]
    pub read_prev_color: String,
    /// Logical overlay rect on the desktop; `position_set` is false for the
    /// first run so the overlay opens centred near the bottom of the display.
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub position_set: bool,
    pub font_family: String,
    pub font_size: f32,
    pub font_weight: u16,
    /// Font-relative text metrics: percent of the rendered font size.
    /// Legacy files stored px; `sanitized()` migrates them once.
    #[serde(default)]
    pub text_metrics_percent: bool,
    pub letter_spacing: f32,
    pub line_spacing: f32,
    pub align: FloatingAlign,
    /// Six editable colour schemes (方案一…方案六) and the active one.
    pub color_schemes: Vec<FloatingColorScheme>,
    pub active_scheme: usize,
    /// Live colours copied from the active scheme; edited by the hex inputs.
    pub played_color: String,
    pub unplayed_color: String,
    pub played_opacity: f32,
    pub unplayed_opacity: f32,
    pub shadow: bool,
    pub shadow_color: String,
    /// Photoshop-style drop shadow: angle in degrees (0=right, 90=down),
    /// distance in logical pixels, blur radius, spread/size scale, opacity.
    pub shadow_angle: f32,
    pub shadow_distance: f32,
    pub shadow_blur: f32,
    pub shadow_size: f32,
    pub shadow_opacity: f32,
    /// Outline around the glyphs (distinct from the container border).
    pub text_stroke: bool,
    pub stroke_color: String,
    pub stroke_width: f32,
    /// Border around the whole overlay container (distinct from text stroke).
    pub container_border: bool,
    pub border_color: String,
    pub border_width: f32,
    pub corner_radius: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    /// Background while interactive: hovered/dragging/clicking/toolbar shown.
    pub bg_interactive: String,
    pub bg_interactive_opacity: f32,
    /// Background while idle: locked, pointer away, toolbar hidden. An opacity
    /// above zero stays visible when locked unless the listener sets it to 0.
    pub bg_idle: String,
    pub bg_idle_opacity: f32,
    /// Beat-reactive decorative pulse on the two bars (visual only).
    pub bar_beat: bool,
    pub bar_color_mode: FloatingBarColorMode,
    pub bar_custom_color: String,
    /// Selectable drawing style for the progress & volume bars.
    pub bar_style: FloatingBarStyle,
    /// Bar thickness in logical px (4..18).
    pub bar_thickness: f32,
    /// Animation speed multiplier for flowing / jelly / wave / stripe styles.
    pub bar_speed: f32,
    /// Effect intensity (wave amplitude, gloss, glow), 0.2..2.0.
    pub bar_intensity: f32,
    /// Track background under the value bars: colour and opacity. Opacity 0
    /// (the default) draws no track at all.
    pub bar_track_color: String,
    pub bar_track_opacity: f32,
    // ── shared colour-flow / colour-gradient HSL settings ──
    /// Base hue in degrees (0..360, wrapped).
    pub flow_hue: f32,
    /// Saturation percent (0..100).
    pub flow_sat: f32,
    /// Lightness percent (0..100).
    pub flow_light: f32,
    /// Hue travel per second (degrees, no upper cap).
    pub flow_hue_speed: f32,
    /// Saturation drift per second (percent, no upper cap).
    pub flow_sat_speed: f32,
    /// Lightness drift per second (percent, no upper cap).
    pub flow_light_speed: f32,
    /// Colour phase position offset in degrees (0..360, wrapped).
    pub flow_pos: f32,
    /// How many full hue turns are shown across the full bar (no upper cap).
    pub flow_spread: f32,
    // ── unified, adjustable gaps between overlay groups (px) ──
    /// Gap between the progress bar and the volume bar.
    pub bar_gap: f32,
    /// Gap between the value-bar block and the toolbar.
    pub toolbar_gap: f32,
    /// Gap between the rhythm strip and the bars/toolbar block.
    pub rhythm_gap: f32,
    /// Independent decorative rhythm strip (outside the value bars).
    pub rhythm_enabled: bool,
    pub rhythm_style: FloatingRhythmStyle,
    pub rhythm_height: f32,
    pub rhythm_intensity: f32,
    pub rhythm_speed: f32,
    /// Amplitude curve (gamma): >1 makes quiet bands smaller and loud bands
    /// bigger, <1 flattens the contrast. No artificial upper cap.
    pub rhythm_contrast: f32,
    pub rhythm_color_mode: FloatingBarColorMode,
    /// Keep the real value visible: decorative motion is confined to the
    /// already filled range, and can be switched off completely.
    pub bar_rhythm: bool,
    // ── independent configuration of the VOLUME bar (progress uses bar_*) ──
    pub volume_style: FloatingBarStyle,
    pub volume_thickness: f32,
    pub volume_speed: f32,
    pub volume_intensity: f32,
    pub volume_color_mode: FloatingBarColorMode,
    pub volume_custom_color: String,
    pub volume_color_script: String,
    pub volume_track_color: String,
    pub volume_track_opacity: f32,
    /// Per-style numeric parameters, keyed like `jelly.texture`, `wave.length`.
    #[serde(default)]
    pub bar_params: std::collections::BTreeMap<String, f32>,
    #[serde(default)]
    pub vol_params: std::collections::BTreeMap<String, f32>,
    #[serde(default)]
    pub rhythm_params: std::collections::BTreeMap<String, f32>,
    /// Per-style colour overrides (empty string / missing = automatic).
    #[serde(default)]
    pub bar_colors: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub vol_colors: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub rhythm_colors: std::collections::BTreeMap<String, String>,
    /// Explicit colour source per style key (`0` = general bar colour mode,
    /// `1` = this style's dedicated colour overrides). Only the chosen source
    /// is shown and applied, so the two can never fight each other.
    #[serde(default)]
    pub bar_color_source: std::collections::BTreeMap<String, u8>,
    #[serde(default)]
    pub vol_color_source: std::collections::BTreeMap<String, u8>,
    #[serde(default)]
    pub rhythm_color_source: std::collections::BTreeMap<String, u8>,
    /// Gradient script for the two value bars (`stop:#hex,...`).
    pub bar_color_script: String,
    /// Custom colour for the independent rhythm strip.
    pub rhythm_custom_color: String,
    /// Gradient script for the independent rhythm strip.
    pub rhythm_color_script: String,
    /// Extra breathing room around the fitted lyric box, in logical px.
    pub fit_margin: f32,
    /// True = the window hugs the lyrics automatically; a manual corner drag
    /// turns this off until "Reset Size" is pressed.
    pub auto_size: bool,
    /// Grace period before the toolbar, bars and interactive background hide
    /// after the pointer leaves the overlay, in milliseconds.
    pub hover_hide_delay_ms: u32,
    pub karaoke: FloatingKaraoke,
    /// Fallback when Progress/Even has no per-word timing.
    pub karaoke_fallback: FloatingKaraokeFallback,
    /// Toolbar side: horizontal Top/Bottom, vertical Left/Right.
    pub toolbar_side: FloatingToolbarSide,
    /// Milliseconds added to the subtitle clock; can be stepped or typed.
    pub calibration_ms: i64,
    pub topmost: FloatingTopmost,
    pub unlock_corner: UnlockCorner,
    pub unlock_size: f32,
    /// Re-lock automatically after this many seconds out of the toolbar/hotzone;
    /// 0 keeps the listener's explicit lock state.
    pub auto_relock_seconds: u32,
    /// Cap on the overlay's redraws per second (clamped 15..60).
    pub fps: u32,

    // ---- Mounted capabilities. Off = no requests, no models, no threads. ----
    pub show_translation: bool,
    pub translation_mode: TranslationMode,
    /// 翻译/注音列相对原句的对齐：顶部 / 居中 / 底部。
    #[serde(default)]
    pub translation_align: TranslationAlign,
    /// 翻译文字颜色是否跟随原句：播放色、未播放色、已播放上一句颜色，
    /// 并按原句的演唱进度逐字填充。关闭则使用固定的译文色。
    #[serde(default = "default_true")]
    pub translation_follow_colors: bool,
    pub translation_provider: String,
    pub translation_api_url: String,
    pub translation_api_key: String,
    pub translation_model: String,
    /// Component id of a user-downloaded local translation model; empty = none.
    pub translation_local_model: String,
    /// Target language tag/name for translation, e.g. `zh`, `en`; empty = let
    /// the provider / app language decide.
    #[serde(default)]
    pub translation_target_lang: String,
    /// Per-request timeout in milliseconds (translation online channel).
    #[serde(default = "default_translation_timeout_ms")]
    pub translation_timeout_ms: u64,
    /// Extra retries after the first translation attempt (0 = single attempt).
    #[serde(default = "default_retries")]
    pub translation_retries: u8,
    /// Whether translated lines are kept in the bounded in-memory cache.
    #[serde(default = "default_true")]
    pub translation_cache: bool,
    pub show_pronunciation: bool,
    pub pronunciation_layout: PronunciationLayout,
    pub pronunciation_provider: String,
    pub pronunciation_api_url: String,
    /// Component id of a user-downloaded dictionary; empty = none.
    pub pronunciation_local_dict: String,
    /// Reading target language / scheme preference: `auto`, `pinyin`,
    /// `romaji`, `ipa`.
    #[serde(default = "default_pronunciation_scheme")]
    pub pronunciation_scheme: String,
    /// Target language tag for the online phonetic channel; empty = auto.
    #[serde(default)]
    pub pronunciation_target_lang: String,
    /// Per-request timeout in milliseconds (phonetic online channel).
    #[serde(default = "default_translation_timeout_ms")]
    pub pronunciation_timeout_ms: u64,
    /// Extra retries after the first phonetic attempt.
    #[serde(default = "default_retries")]
    pub pronunciation_retries: u8,
    /// Whether phonetic readings are kept in the bounded in-memory cache.
    #[serde(default = "default_true")]
    pub pronunciation_cache: bool,
    /// Heavy player-stage effects are a mounted module: off = no runtime.
    pub heavy_stage: bool,
    /// Rounded vs square corners for the whole main window (every page,
/// light and heavy stage alike). Formerly `heavyStageRoundCorners`.
    #[serde(alias = "heavyStageRoundCorners")]
    pub window_round_corners: bool,
    /// Keep the mounted heavy stage alive after leaving the stage page or
    /// minimizing (runtime stays allocated, rendering stays off).
    pub heavy_stage_background_keep: bool,
    /// Prewarm the Folia WebView2 host behind the opaque window as soon as
    /// the app / Now Playing opens (parked, rAF paused) so first entry into
    /// the heavy stage is instant. Off = only start when Stage is selected.
    pub heavy_stage_prewarm: bool,
    /// Frame-rate cap for the mounted heavy stage, 10–60 fps; pause drops to
    /// an idle 8 fps.
    pub heavy_stage_fps: u32,
    /// Folia lyric canvas render scale, 0.5–2.0 (1.0 = native). Lower values
    /// reduce GPU fill-rate and memory with softer glyphs.
    pub heavy_stage_render_scale: f32,
    /// Folia lyric antialias mode: auto / on / off.
    pub heavy_stage_antialias: String,
    /// Folia built-in background used by the heavy stage: common / latent /
    /// monet / nomand / sora / url.
    pub heavy_stage_style: String,
    /// Folia built-in lyric performance style (19 modes: classic, sonnet,
    /// still, tilt, partita, monet, hanabi, ...).
    pub heavy_stage_lyrics_style: String,
    /// Performance size multiplier (0.6..1.8).
    pub heavy_stage_scale: f32,
    /// Performance motion speed multiplier (0.2..2.0).
    pub heavy_stage_motion: f32,
    /// Effect intensity (0.2..2.0).
    pub heavy_stage_intensity: f32,
    /// Translation line under the performance.
    pub heavy_stage_translation: bool,
    /// Folia theme animation intensity: calm / normal / chaotic (the real
    /// built-in Folia Theme.animationIntensity value).
    pub heavy_stage_animation: String,
    /// Soft word glow in the performance.
    pub heavy_stage_glow: bool,
    /// Optional font family for lyrics on the heavy stage (empty = stage font).
    pub heavy_stage_font: String,
    // ---- Folia detailed look & feel (ported from Folia's own settings) ----
    /// Scale of the small subtitle line under the performance (0.5..2.0).
    pub heavy_stage_subtitle_scale: f32,
    /// Opacity of the whole visualizer layer (0.1..1.0).
    pub heavy_stage_visual_opacity: f32,
    /// Draw a soft plate behind the bottom subtitle.
    pub heavy_stage_overlay_bg: bool,
    /// Opacity of that subtitle plate (0.1..1.0).
    pub heavy_stage_overlay_opacity: f32,
    /// Blur upcoming lyric lines (depth-of-field look).
    pub heavy_stage_upcoming_blur: bool,
    /// Show background-vocal / harmony subtitles.
    pub heavy_stage_harmony: bool,
    /// Folia static mode: freeze motion for a very low-power stage.
    pub heavy_stage_static: bool,
    /// Use the cover colour to tint the background.
    pub heavy_stage_cover_color: bool,
    /// Opacity of the background layer itself (0..1).
    pub heavy_stage_bg_opacity: f32,
    /// Common background vignette (darkened corners).
    pub heavy_stage_bg_vignette: bool,
    /// Geometric shapes in the common background.
    pub heavy_stage_bg_geometry: bool,
    /// Monet/Nomand picture source: cover / custom.
    pub heavy_stage_bg_source: String,
    /// Path to the listener's own background image (empty = none).
    pub heavy_stage_bg_custom: String,
    /// Monet background blur radius in px (0..60).
    pub heavy_stage_monet_blur: f32,
    /// Monet darkening wash opacity (0..1).
    pub heavy_stage_monet_overlay: f32,
    /// Monet slow drift animation.
    pub heavy_stage_monet_drift: bool,
    /// Monet light streaks.
    pub heavy_stage_monet_streaks: bool,
    /// Nomand effect: dithering / fluted-glass / paper-texture / halftone-dots / lens-distortion / ascii.
    pub heavy_stage_nomand_effect: String,
    /// Nomand dithering matrix: 2x2 / 4x4 / 8x8.
    pub heavy_stage_nomand_dither: String,
    /// Nomand readability overlay on/off.
    pub heavy_stage_nomand_overlay: bool,
    /// Nomand readability overlay opacity (0..1, Folia default 35%).
    pub heavy_stage_nomand_overlay_opacity: f32,
    /// Latent display mode: dithering / mesh / both.
    pub heavy_stage_latent_mode: String,
    /// Latent readability overlay on/off.
    pub heavy_stage_latent_overlay: bool,
    /// Latent readability overlay opacity (0..1).
    pub heavy_stage_latent_overlay_opacity: f32,
    // ---- Folia lyric-style tunings (ported 1:1 from Folia's own tuning definitions) ----
    /// Claddagh: focus glyph scale ratio (0..1.5).
    pub heavy_claddagh_focus_scale: f32,
    /// Claddagh: ring radius multiplier (0.5..1.5).
    pub heavy_claddagh_radius_scale: f32,
    /// Claddagh: ring ellipse tilt in degrees (0..60).
    pub heavy_claddagh_ellipse_tilt: f32,
    /// Claddagh: show the axis line through the ring.
    pub heavy_claddagh_axis_line: bool,
    /// Claddagh: main lyric letter spacing offset in px (-5..20).
    pub heavy_claddagh_spacing: f32,
    /// Claddagh: ring centre X offset, % of width (-40..40).
    pub heavy_claddagh_pos_x: f32,
    /// Claddagh: ring centre Y offset, % of height (-40..40).
    pub heavy_claddagh_pos_y: f32,
    /// Claddagh: show the translation along the ring.
    pub heavy_claddagh_translation: bool,
    /// Claddagh: translation size multiplier (0.5..2).
    pub heavy_claddagh_translation_scale: f32,
    /// Claddagh: translation letter spacing offset in px (-5..20).
    pub heavy_claddagh_translation_spacing: f32,
    /// Classic: rotate each word with the beat.
    pub heavy_classic_word_rotation: bool,
    /// Classic: breathing float multiplier (0..2).
    pub heavy_classic_breath_float: f32,
    /// Classic: use the legacy layout engine.
    pub heavy_classic_legacy_layout: bool,
    /// Classic: word spacing (0..2).
    pub heavy_classic_word_spacing: f32,
    /// Classic: space words by rendered size to avoid overlap.
    pub heavy_classic_avoid_overlap: bool,
    /// Classic: write the singing glyphs stroke-by-stroke.
    pub heavy_classic_handwriting: bool,
    // Cadenza
    pub heavy_cadenza_font_scale: f32,
    pub heavy_cadenza_width_ratio: f32,
    pub heavy_cadenza_motion: f32,
    pub heavy_cadenza_glow: f32,
    pub heavy_cadenza_beam: f32,
    pub heavy_cadenza_handwriting: bool,
    // Partita
    pub heavy_partita_guide_lines: bool,
    pub heavy_partita_semantic: bool,
    pub heavy_partita_stagger_min: f32,
    pub heavy_partita_stagger_max: f32,
    pub heavy_partita_avoid_overlap: bool,
    pub heavy_partita_handwriting: bool,
    // Fume
    pub heavy_fume_hide_symbols: bool,
    pub heavy_fume_disable_geo_bg: bool,
    pub heavy_fume_bg_object_opacity: f32,
    pub heavy_fume_text_hold: f32,
    pub heavy_fume_camera_mode: String,
    pub heavy_fume_camera_speed: f32,
    pub heavy_fume_glow: f32,
    pub heavy_fume_hero_scale: f32,
    pub heavy_fume_handwriting: bool,
    // Cappella
    pub heavy_cappella_emo_messages: bool,
    pub heavy_cappella_emoji_source: String,
    pub heavy_cappella_avatar_source: String,
    // Tilt
    pub heavy_tilt_split: f32,
    pub heavy_tilt_style: f32,
    pub heavy_tilt_color_scheme: String,
    // Tune
    pub heavy_tune_character: String,
    pub heavy_tune_scene: String,
    pub heavy_tune_keyword_colors: bool,
    // Pendolo
    pub heavy_pendolo_arc_radius: f32,
    pub heavy_pendolo_arc_angle: f32,
    pub heavy_pendolo_center_x: f32,
    pub heavy_pendolo_center_y: f32,
    pub heavy_pendolo_tick_snappiness: f32,
    pub heavy_pendolo_active_scale: f32,
    pub heavy_pendolo_gear_decor: String,
    pub heavy_pendolo_center_gradient: bool,
    pub heavy_pendolo_cover_watchface: bool,
    pub heavy_pendolo_line_glow: bool,
    pub heavy_pendolo_mirror_layout: bool,
    pub heavy_pendolo_tilt_deg: f32,
    pub heavy_pendolo_tilt_axis_deg: f32,
    pub heavy_pendolo_parallax_depth: f32,
    pub heavy_pendolo_hub_view: bool,
    pub heavy_pendolo_hub_view_height: f32,
    pub heavy_pendolo_hub_view_back: f32,
    /// Opacity of Now Playing chrome (tabs, close, stage playback bar) 0.2..1.
    pub heavy_stage_ui_opacity: f32,
    /// Seconds the playback page waits after the last pointer activity/leave
    /// before hiding its UI; 0 = never auto-hide.
    pub playback_ui_hide_secs: f32,
    /// Glass panels behind chrome / captions (Folia glass look).
    pub heavy_stage_glass: bool,
    /// Folia-style click-through while the heavy stage page is showing.
    /// Turned off again with the global Ctrl+Alt+P chord or on leaving it.
    pub heavy_stage_click_through: bool,
    /// Per-mode Folia tuning values keyed by `mode:param`.
    pub heavy_stage_params: std::collections::BTreeMap<String, f32>,
    /// String-valued Folia mod settings (color/text) keyed by `mode:param`.
    pub heavy_stage_text_params: std::collections::BTreeMap<String, String>,
    /// Per-style stage sub-plugin switches (absent = enabled).
    pub heavy_style_enabled: std::collections::BTreeMap<String, bool>,
    /// Folia-compatible mods run natively by default; WebView2 is an optional
    /// component the listener downloads and enables explicitly.
    pub folia_mode: String,
    pub webview2_installed: bool,
    pub webview2_enabled: bool,
    pub community_source: String,
    /// On-disk budget for downloaded effects/components and translated lines.
    pub component_cache_mb: u64,
}

impl FloatingSettings {
    /// 切换到另一排列方向：横排与竖排各是一套独立预设，整套参数互换。
    /// 第一次切到某方向时，从当前参数复制一份并按该方向给窗口默认尺寸；
    /// 之后再切回来，恢复该方向上次保存的参数，不再覆盖。
    pub fn switch_orientation_profile(&mut self, new: FloatingOrientation) {
        if self.orientation == new {
            return;
        }
        let carry = self.alt_profile.take();
        let incoming = match carry {
            Some(mut other) if other.orientation == new => {
                other.alt_profile = None;
                Some(*other)
            }
            Some(other) => {
                self.alt_profile = Some(other);
                None
            }
            None => None,
        };
        let next = match incoming {
            Some(profile) => profile,
            None => {
                let mut n = self.clone();
                n.alt_profile = None;
                n.orientation = new;
                match new {
                    FloatingOrientation::Horizontal => {
                        n.width = 460.0;
                        n.height = 190.0;
                        if matches!(n.toolbar_side, FloatingToolbarSide::Left | FloatingToolbarSide::Right) {
                            n.toolbar_side = FloatingToolbarSide::Top;
                        }
                    }
                    FloatingOrientation::Vertical => {
                        n.width = 240.0;
                        n.height = 460.0;
                        n.toolbar_side = FloatingToolbarSide::Left;
                    }
                }
                n.auto_size = false;
                n
            }
        };
        let prev = std::mem::replace(self, next);
        self.orientation = new;
        self.alt_profile = Some(Box::new(prev));
    }
}

impl Default for FloatingSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            locked: false,
            orientation: FloatingOrientation::Horizontal,
            rotate_symbols: false,
            alt_profile: None,
            lines: 2,
            slot_offsets: Vec::new(),
            slot_aligns: Vec::new(),
            lyric_fit_mode: FloatingLyricFit::Shrink,
            lyric_page_turn: true,
            dim_read_lines: false,
            read_prev_color: default_read_prev_color(),
            x: 0.0,
            y: 0.0,
            width: 460.0,
            height: 190.0,
            position_set: false,
            font_family: "Microsoft YaHei UI".into(),
            font_size: 34.0,
            font_weight: 600,
            text_metrics_percent: true,
            letter_spacing: 0.0,
            line_spacing: 18.0,
            align: FloatingAlign::Center,
            color_schemes: default_floating_color_schemes(),
            active_scheme: 0,
            played_color: "#FFFFFF".into(),
            unplayed_color: "#C8D0DC".into(),
            played_opacity: 1.0,
            unplayed_opacity: 0.55,
            shadow: true,
            shadow_color: "#000000".into(),
            shadow_angle: 45.0,
            shadow_distance: 9.0,
            shadow_blur: 4.0,
            shadow_size: 1.0,
            shadow_opacity: 0.75,
            text_stroke: false,
            stroke_color: "#000000".into(),
            stroke_width: 1.5,
            container_border: false,
            border_color: "#FFFFFF".into(),
            border_width: 1.0,
            corner_radius: 12.0,
            padding_x: 18.0,
            padding_y: 10.0,
            bg_interactive: "#000000".into(),
            bg_interactive_opacity: 0.45,
            bg_idle: "#000000".into(),
            bg_idle_opacity: 0.0,
            bar_beat: false,
            bar_color_mode: FloatingBarColorMode::FollowText,
            bar_custom_color: "#FFFFFF".into(),
            bar_style: FloatingBarStyle::Solid,
            bar_thickness: 8.0,
            bar_speed: 1.0,
            bar_intensity: 1.0,
            bar_track_color: "#FFFFFF".into(),
            bar_track_opacity: 0.0,
            flow_hue: 330.0,
            flow_sat: 62.0,
            flow_light: 80.0,
            flow_hue_speed: 32.0,
            flow_sat_speed: 10.0,
            flow_light_speed: 8.0,
            flow_pos: 0.0,
            flow_spread: 1.0,
            bar_gap: 3.0,
            toolbar_gap: 3.0,
            rhythm_gap: 3.0,
            rhythm_enabled: true,
            rhythm_style: FloatingRhythmStyle::Bars,
            bar_rhythm: true,
            bar_color_script: "0:#FFC2D1,0.2:#FFD6A5,0.4:#FDFFB6,0.6:#B5EAD7,0.8:#BBDEFB,1:#D7C4FE".into(),
            volume_style: FloatingBarStyle::Solid,
            volume_thickness: 8.0,
            volume_speed: 1.0,
            volume_intensity: 1.0,
            volume_color_mode: FloatingBarColorMode::FollowText,
            volume_custom_color: "#FFFFFF".into(),
            volume_color_script: "0:#FFC2D1,0.2:#FFD6A5,0.4:#FDFFB6,0.6:#B5EAD7,0.8:#BBDEFB,1:#D7C4FE".into(),
            volume_track_color: "#FFFFFF".into(),
            volume_track_opacity: 0.0,
            bar_params: Default::default(),
            vol_params: Default::default(),
            rhythm_params: Default::default(),
            bar_colors: Default::default(),
            vol_colors: Default::default(),
            rhythm_colors: Default::default(),
            bar_color_source: Default::default(),
            vol_color_source: Default::default(),
            rhythm_color_source: Default::default(),
            rhythm_height: 22.0,
            rhythm_intensity: 1.0,
            rhythm_speed: 1.0,
            rhythm_contrast: 1.0,
            rhythm_color_mode: FloatingBarColorMode::Script,
            rhythm_custom_color: "#FFFFFF".into(),
            rhythm_color_script: "0:#FFC2D1,0.2:#FFD6A5,0.4:#FDFFB6,0.6:#B5EAD7,0.8:#BBDEFB,1:#D7C4FE".into(),
            fit_margin: 6.0,
            auto_size: false,
            hover_hide_delay_ms: 1500,
            karaoke: FloatingKaraoke::Even,
            karaoke_fallback: FloatingKaraokeFallback::Even,
            toolbar_side: FloatingToolbarSide::Top,
            calibration_ms: 0,
            topmost: FloatingTopmost::Normal,
            unlock_corner: UnlockCorner::TopRight,
            unlock_size: 28.0,
            auto_relock_seconds: 0,
            fps: 30,
            show_translation: false,
            translation_mode: TranslationMode::Bilingual,
            translation_align: TranslationAlign::Center,
            translation_follow_colors: true,
            translation_provider: "off".into(),
            translation_api_url: String::new(),
            translation_api_key: String::new(),
            translation_model: String::new(),
            translation_local_model: String::new(),
            translation_target_lang: String::new(),
            translation_timeout_ms: 8000,
            translation_retries: 1,
            translation_cache: true,
            show_pronunciation: false,
            pronunciation_layout: PronunciationLayout::WholeLine,
            pronunciation_provider: "off".into(),
            pronunciation_api_url: String::new(),
            pronunciation_local_dict: String::new(),
            pronunciation_scheme: "auto".into(),
            pronunciation_target_lang: String::new(),
            pronunciation_timeout_ms: 8000,
            pronunciation_retries: 1,
            pronunciation_cache: true,
            heavy_stage: false,
            window_round_corners: true,
            heavy_stage_background_keep: false,
            heavy_stage_prewarm: true,
            heavy_stage_fps: 30,
            heavy_stage_render_scale: 1.0,
            heavy_stage_antialias: "auto".into(),
            heavy_stage_style: "latent".into(),
            heavy_stage_lyrics_style: "classic".into(),
            heavy_stage_scale: 1.0,
            heavy_stage_motion: 1.0,
            heavy_stage_intensity: 1.0,
            heavy_stage_translation: true,
            heavy_stage_animation: "normal".into(),
            heavy_stage_glow: true,
            heavy_stage_font: String::new(),
            heavy_stage_subtitle_scale: 1.0,
            heavy_stage_visual_opacity: 1.0,
            heavy_stage_overlay_bg: true,
            heavy_stage_overlay_opacity: 1.0,
            heavy_stage_upcoming_blur: false,
            heavy_stage_harmony: false,
            heavy_stage_static: false,
            heavy_stage_cover_color: true,
            heavy_stage_bg_opacity: 1.0,
            heavy_stage_bg_vignette: true,
            heavy_stage_bg_geometry: true,
            heavy_stage_bg_source: "cover".into(),
            heavy_stage_bg_custom: String::new(),
            heavy_stage_monet_blur: 6.0,
            heavy_stage_monet_overlay: 0.74,
            heavy_stage_monet_drift: true,
            heavy_stage_monet_streaks: true,
            heavy_stage_nomand_effect: "dithering".into(),
            heavy_stage_nomand_dither: "8x8".into(),
            heavy_stage_nomand_overlay: true,
            heavy_stage_nomand_overlay_opacity: 0.35,
            heavy_stage_latent_mode: "both".into(),
            heavy_stage_latent_overlay: true,
            heavy_stage_latent_overlay_opacity: 0.35,
            heavy_claddagh_focus_scale: 0.65,
            heavy_claddagh_radius_scale: 1.0,
            heavy_claddagh_ellipse_tilt: 45.0,
            heavy_claddagh_axis_line: true,
            heavy_claddagh_spacing: 0.0,
            heavy_claddagh_pos_x: 0.0,
            heavy_claddagh_pos_y: 0.0,
            heavy_claddagh_translation: false,
            heavy_claddagh_translation_scale: 1.0,
            heavy_claddagh_translation_spacing: 0.0,
            heavy_classic_word_rotation: true,
            heavy_classic_breath_float: 1.0,
            heavy_classic_legacy_layout: false,
            heavy_classic_word_spacing: 0.7,
            heavy_classic_avoid_overlap: false,
            heavy_classic_handwriting: false,
            heavy_cadenza_font_scale: 1.12,
            heavy_cadenza_width_ratio: 0.72,
            heavy_cadenza_motion: 1.0,
            heavy_cadenza_glow: 1.0,
            heavy_cadenza_beam: 0.0,
            heavy_cadenza_handwriting: false,
            heavy_partita_guide_lines: true,
            heavy_partita_semantic: true,
            heavy_partita_stagger_min: 20.0,
            heavy_partita_stagger_max: 100.0,
            heavy_partita_avoid_overlap: false,
            heavy_partita_handwriting: false,
            heavy_fume_hide_symbols: false,
            heavy_fume_disable_geo_bg: true,
            heavy_fume_bg_object_opacity: 0.5,
            heavy_fume_text_hold: 1.0,
            heavy_fume_camera_mode: "smooth".into(),
            heavy_fume_camera_speed: 1.0,
            heavy_fume_glow: 1.0,
            heavy_fume_hero_scale: 1.0,
            heavy_fume_handwriting: false,
            heavy_cappella_emo_messages: true,
            heavy_cappella_emoji_source: "builtin".into(),
            heavy_cappella_avatar_source: "cover".into(),
            heavy_tilt_split: 0.75,
            heavy_tilt_style: 0.35,
            heavy_tilt_color_scheme: "default".into(),
            heavy_tune_character: "original".into(),
            heavy_tune_scene: "auto".into(),
            heavy_tune_keyword_colors: true,
            heavy_pendolo_arc_radius: 0.42,
            heavy_pendolo_arc_angle: 100.0,
            heavy_pendolo_center_x: 0.0,
            heavy_pendolo_center_y: 0.5,
            heavy_pendolo_tick_snappiness: 2.0,
            heavy_pendolo_active_scale: 1.25,
            heavy_pendolo_gear_decor: "subtle".into(),
            heavy_pendolo_center_gradient: true,
            heavy_pendolo_cover_watchface: false,
            heavy_pendolo_line_glow: false,
            heavy_pendolo_mirror_layout: false,
            heavy_pendolo_tilt_deg: 0.0,
            heavy_pendolo_tilt_axis_deg: 0.0,
            heavy_pendolo_parallax_depth: 1.0,
            heavy_pendolo_hub_view: false,
            heavy_pendolo_hub_view_height: 1.4,
            heavy_pendolo_hub_view_back: 1.2,
            heavy_stage_ui_opacity: 1.0,
            playback_ui_hide_secs: 2.6,
            heavy_stage_glass: true,
            heavy_stage_click_through: false,
            heavy_stage_params: std::collections::BTreeMap::new(),
            heavy_stage_text_params: std::collections::BTreeMap::new(),
            heavy_style_enabled: std::collections::BTreeMap::new(),
            folia_mode: "native".into(),
            webview2_installed: false,
            webview2_enabled: false,
            community_source: String::new(),
            component_cache_mb: 256,
        }
    }
}

impl FloatingSettings {
    /// 统一读取一组浮条的并列配置（进度条 / 音量条 / 律动条）。
    pub fn bar_spec(&self, kind: BarKind) -> BarSpec<'_> {
        match kind {
            BarKind::Progress => BarSpec {
                style: BarStyle::Bar(self.bar_style),
                thickness: self.bar_thickness,
                speed: self.bar_speed,
                intensity: self.bar_intensity,
                contrast: 1.0,
                mode: self.bar_color_mode,
                custom: &self.bar_custom_color,
                script: &self.bar_color_script,
                track: (&self.bar_track_color, self.bar_track_opacity),
                params: &self.bar_params,
                colors: &self.bar_colors,
                color_source: &self.bar_color_source,
            },
            BarKind::Volume => BarSpec {
                style: BarStyle::Bar(self.volume_style),
                thickness: self.volume_thickness,
                speed: self.volume_speed,
                intensity: self.volume_intensity,
                contrast: 1.0,
                mode: self.volume_color_mode,
                custom: &self.volume_custom_color,
                script: &self.volume_color_script,
                track: (&self.volume_track_color, self.volume_track_opacity),
                params: &self.vol_params,
                colors: &self.vol_colors,
                color_source: &self.vol_color_source,
            },
            BarKind::Rhythm => BarSpec {
                style: BarStyle::Rhythm(self.rhythm_style),
                thickness: self.rhythm_height,
                speed: self.rhythm_speed,
                intensity: self.rhythm_intensity,
                contrast: self.rhythm_contrast,
                mode: self.rhythm_color_mode,
                custom: &self.rhythm_custom_color,
                script: &self.rhythm_color_script,
                track: ("", 0.0),
                params: &self.rhythm_params,
                colors: &self.rhythm_colors,
                color_source: &self.rhythm_color_source,
            },
        }
    }

    /// 统一取得一组浮条可变的参数表 / 配色表 / 取色来源表。
    pub fn bar_spec_mut(&mut self, kind: BarKind) -> BarSpecMut<'_> {
        match kind {
            BarKind::Progress => BarSpecMut {
                params: &mut self.bar_params,
                colors: &mut self.bar_colors,
                color_source: &mut self.bar_color_source,
            },
            BarKind::Volume => BarSpecMut {
                params: &mut self.vol_params,
                colors: &mut self.vol_colors,
                color_source: &mut self.vol_color_source,
            },
            BarKind::Rhythm => BarSpecMut {
                params: &mut self.rhythm_params,
                colors: &mut self.rhythm_colors,
                color_source: &mut self.rhythm_color_source,
            },
        }
    }

    /// Copies the live colours back into the active colour scheme, so edits
    /// made with the hex / opacity fields are remembered per scheme.
    pub fn sync_active_scheme(&mut self) {
        let idx = self.active_scheme.min(self.color_schemes.len().saturating_sub(1));
        if let Some(s) = self.color_schemes.get_mut(idx) {
            s.played = self.played_color.clone();
            s.unplayed = self.unplayed_color.clone();
            s.shadow = self.shadow_color.clone();
            s.stroke = self.stroke_color.clone();
            s.border = self.border_color.clone();
            s.bg_interactive = self.bg_interactive.clone();
            s.bg_idle = self.bg_idle.clone();
        }
    }

    /// Activates scheme `index` and loads all of its colours into the live
    /// fields shared with the renderer.
    pub fn apply_scheme(&mut self, index: usize) -> bool {
        let Some(s) = self.color_schemes.get(index).cloned() else {
            return false;
        };
        self.active_scheme = index;
        self.played_color = s.played;
        self.unplayed_color = s.unplayed;
        self.shadow_color = s.shadow;
        self.stroke_color = s.stroke;
        self.border_color = s.border;
        self.bg_interactive = s.bg_interactive;
        self.bg_idle = s.bg_idle;
        true
    }

    /// Advances to the next scheme (used by the toolbar palette button).
    pub fn cycle_scheme(&mut self) {
        let n = self.color_schemes.len().max(1);
        let next = (self.active_scheme + 1) % n;
        self.apply_scheme(next);
    }

    /// Font-relative text layout helpers. Stored values are percentages of
    /// the glyph size, so auto-fit shrinking keeps every distance proportional
    /// to the actual rendered glyphs instead of letting pixel offsets drift.
    pub fn letter_spacing_px(&self, size: f32) -> f32 {
        self.letter_spacing * size / 100.0
    }
    pub fn line_spacing_px(&self, size: f32) -> f32 {
        self.line_spacing * size / 100.0
    }
    pub fn shadow_distance_px(&self, size: f32) -> f32 {
        self.shadow_distance * size / 100.0
    }
    pub fn slot_offset_px(&self, index: usize, size: f32) -> (f32, f32) {
        let o = self.slot_offsets.get(index).copied().unwrap_or_default();
        (o.x * size / 100.0, o.y * size / 100.0)
    }

    fn migrate_text_metrics_to_percent(&mut self) {
        if self.text_metrics_percent {
            return;
        }
        let fs = self.font_size.max(6.0);
        let k = 100.0 / fs;
        self.letter_spacing *= k;
        self.line_spacing *= k;
        self.shadow_distance *= k;
        for o in &mut self.slot_offsets {
            o.x *= k;
            o.y *= k;
        }
        self.text_metrics_percent = true;
    }

    /// Makes sure there is an independent offset slot for every visible row/column.
    pub fn ensure_offsets(&mut self, slots: usize) {
        if self.slot_offsets.len() < slots {
            self.slot_offsets.resize(slots, FloatingOffset::default());
        }
        if self.slot_aligns.len() < slots {
            self.slot_aligns.resize(slots, 255);
        }
    }

    /// Clamps numeric fields after loading or editing so bad values from an
    /// old file or a text box can never reach the renderer.
    pub fn sanitized(mut self) -> Self {
        self.migrate_text_metrics_to_percent();
        if let Some(alt) = self.alt_profile.as_mut() {
            alt.migrate_text_metrics_to_percent();
            alt.alt_profile = None;
        }
        if self.color_schemes.len() != 6 {
            let defaults = default_floating_color_schemes();
            self.color_schemes.resize_with(6, || FloatingColorScheme::default());
            for (i, slot) in self.color_schemes.iter_mut().enumerate() {
                if slot.name.trim().is_empty() {
                    slot.name = defaults[i].name.clone();
                }
            }
        }
        for (i, scheme) in self.color_schemes.iter_mut().enumerate() {
            let legacy = match i {
                0 => "方案一",
                1 => "方案二",
                2 => "方案三",
                3 => "方案四",
                4 => "方案五",
                _ => "方案六",
            };
            if scheme.name == legacy {
                scheme.name = (i + 1).to_string();
            }
        }
        // Translation / pronunciation online channel bounds.
        self.translation_timeout_ms = self.translation_timeout_ms.clamp(500, 60_000);
        self.pronunciation_timeout_ms = self.pronunciation_timeout_ms.clamp(500, 60_000);
        self.translation_retries = self.translation_retries.min(3);
        self.pronunciation_retries = self.pronunciation_retries.min(3);
        if !matches!(self.pronunciation_scheme.as_str(), "auto" | "pinyin" | "romaji" | "ipa") {
            self.pronunciation_scheme = "auto".into();
        }
        for provider in [&mut self.translation_provider, &mut self.pronunciation_provider] {
            match provider.as_str() {
                "off" | "local" | "api" => {}
                // Legacy stored value: the old built-in dictionary channel.
                "dict" => *provider = "local".into(),
                _ => *provider = "off".into(),
            }
        }
        self.heavy_stage_fps = self.heavy_stage_fps.clamp(10, 60);
        self.heavy_stage_render_scale = if self.heavy_stage_render_scale.is_finite() {
            self.heavy_stage_render_scale.clamp(0.5, 2.0)
        } else {
            1.0
        };
        if !matches!(self.heavy_stage_antialias.as_str(), "auto" | "on" | "off") {
            self.heavy_stage_antialias = "auto".into();
        }
        if !matches!(self.heavy_stage_style.as_str(), "common" | "latent" | "monet" | "nomand" | "sora" | "url") {
            self.heavy_stage_style = "latent".into();
        }
        if !matches!(self.heavy_stage_lyrics_style.as_str(),
            "classic" | "sonnet" | "tune" | "still" | "tempera" | "tilt" | "partita" | "fume"
            | "claddagh" | "monet" | "pendolo" | "cappella" | "diorama" | "cadenza"
            | "lumiere" | "hanabi" | "machi" | "metaphor" | "nebbia"
        ) && !(self.heavy_stage_lyrics_style.starts_with("mod:") && self.heavy_stage_lyrics_style.len() > 4) {
            self.heavy_stage_lyrics_style = "classic".into();
        }
        if !matches!(self.heavy_stage_animation.as_str(), "calm" | "normal" | "chaotic") {
            self.heavy_stage_animation = "normal".into();
        }
        // The lyric box is a fixed frame chosen by the user: overflow is handled
        // by per-line font shrink or in-line scrolling, never by moving or
        // resizing the window itself.
        self.auto_size = false;
        self.slot_aligns.truncate(6);
        for a in &mut self.slot_aligns {
            if *a > 2 {
                *a = 255;
            }
        }
        // Value bars own colour independently; colour flow is a real mode for
        // every style now, so no style is silently forced back to FollowText.
        // Rhythm EQ variants were unified into the single spectrum style.
        if self.rhythm_style == FloatingRhythmStyle::Pulse {
            self.rhythm_style = FloatingRhythmStyle::Bars;
        }
        // Hue / phase offsets are cyclic degrees defined on 0..360: wrap them
        // instead of letting typed values escape that range.
        self.flow_hue = if self.flow_hue.is_finite() { self.flow_hue.rem_euclid(360.0) } else { 0.0 };
        self.flow_pos = if self.flow_pos.is_finite() { self.flow_pos.rem_euclid(360.0) } else { 0.0 };
        self.flow_sat = self.flow_sat.clamp(0.0, 100.0);
        self.flow_light = self.flow_light.clamp(0.0, 100.0);
        self.flow_hue_speed = self.flow_hue_speed.max(0.0);
        self.flow_sat_speed = self.flow_sat_speed.max(0.0);
        self.flow_light_speed = self.flow_light_speed.max(0.0);
        self.flow_spread = self.flow_spread.max(0.0);
        self.bar_gap = self.bar_gap.max(0.0);
        self.toolbar_gap = self.toolbar_gap.max(0.0);
        self.rhythm_gap = self.rhythm_gap.max(0.0);
        self.heavy_stage_scale = self.heavy_stage_scale.clamp(0.6, 1.8);
        self.heavy_stage_motion = self.heavy_stage_motion.clamp(0.2, 2.0);
        self.heavy_stage_intensity = self.heavy_stage_intensity.clamp(0.2, 2.0);
        self.heavy_stage_subtitle_scale = if self.heavy_stage_subtitle_scale.is_finite() { self.heavy_stage_subtitle_scale.clamp(0.5, 2.0) } else { 1.0 };
        self.heavy_stage_visual_opacity = if self.heavy_stage_visual_opacity.is_finite() { self.heavy_stage_visual_opacity.clamp(0.1, 1.0) } else { 1.0 };
        self.heavy_stage_overlay_opacity = if self.heavy_stage_overlay_opacity.is_finite() { self.heavy_stage_overlay_opacity.clamp(0.1, 1.0) } else { 1.0 };
        self.heavy_stage_bg_opacity = if self.heavy_stage_bg_opacity.is_finite() { self.heavy_stage_bg_opacity.clamp(0.0, 1.0) } else { 1.0 };
        self.heavy_stage_monet_blur = if self.heavy_stage_monet_blur.is_finite() { self.heavy_stage_monet_blur.clamp(0.0, 60.0) } else { 6.0 };
        self.heavy_stage_monet_overlay = if self.heavy_stage_monet_overlay.is_finite() { self.heavy_stage_monet_overlay.clamp(0.0, 1.0) } else { 0.74 };
        self.heavy_stage_nomand_overlay_opacity = if self.heavy_stage_nomand_overlay_opacity.is_finite() { self.heavy_stage_nomand_overlay_opacity.clamp(0.0, 1.0) } else { 0.35 };
        self.heavy_stage_latent_overlay_opacity = if self.heavy_stage_latent_overlay_opacity.is_finite() { self.heavy_stage_latent_overlay_opacity.clamp(0.0, 1.0) } else { 0.35 };
        if !matches!(self.heavy_stage_bg_source.as_str(), "cover" | "custom") { self.heavy_stage_bg_source = "cover".into(); }
        if !matches!(self.heavy_stage_nomand_effect.as_str(), "dithering" | "fluted-glass" | "paper-texture" | "halftone-dots" | "lens-distortion" | "ascii") { self.heavy_stage_nomand_effect = "dithering".into(); }
        if !matches!(self.heavy_stage_nomand_dither.as_str(), "2x2" | "4x4" | "8x8") { self.heavy_stage_nomand_dither = "8x8".into(); }
        if !matches!(self.heavy_stage_latent_mode.as_str(), "dithering" | "mesh" | "both") { self.heavy_stage_latent_mode = "both".into(); }
        // Opacity is normally 0..100% but the chrome keeps a 20% floor so the
        // stage navigation stays discoverable; its upper bound is hard 100%.
        self.heavy_stage_ui_opacity = self.heavy_stage_ui_opacity.clamp(0.2, 1.0);
        self.playback_ui_hide_secs = if self.playback_ui_hide_secs.is_finite() {
            self.playback_ui_hide_secs.clamp(0.0, 30.0)
        } else {
            2.6
        };
        self.auto_relock_seconds = if self.auto_relock_seconds == 0 {
            0
        } else {
            self.auto_relock_seconds.clamp(5, 300)
        };
        const MACARON_SCRIPT: &str = "0:#FFC2D1,0.2:#FFD6A5,0.4:#FDFFB6,0.6:#B5EAD7,0.8:#BBDEFB,1:#D7C4FE";
        if self.bar_color_script.trim().is_empty()
            || self.bar_color_script == "0:#FF8A65,0.25:#FFD166,0.5:#6EE7B7,0.75:#38BDF8,1:#A78BFA"
        {
            self.bar_color_script = MACARON_SCRIPT.into();
        }
        if self.rhythm_color_script.trim().is_empty()
            || self.rhythm_color_script == "0:#FF6B6B,0.2:#FFD166,0.4:#6EE7B7,0.6:#38BDF8,0.8:#A78BFA,1:#F472B6"
        {
            self.rhythm_color_script = MACARON_SCRIPT.into();
        }
        if self.volume_color_script.trim().is_empty() {
            self.volume_color_script = MACARON_SCRIPT.into();
        }
        if normalize_hex_color(&self.rhythm_custom_color).is_none() {
            self.rhythm_custom_color = "#FFFFFF".into();
        }
        self.bar_thickness = self.bar_thickness.max(1.0);
        self.bar_speed = self.bar_speed.max(0.0);
        self.bar_intensity = self.bar_intensity.max(0.0);
        self.bar_track_opacity = self.bar_track_opacity.clamp(0.0, 1.0);
        if normalize_hex_color(&self.bar_track_color).is_none() {
            self.bar_track_color = "#FFFFFF".into();
        }
        // Volume bar keeps its own full set of visual settings.
        self.volume_thickness = self.volume_thickness.max(1.0);
        self.volume_speed = self.volume_speed.max(0.0);
        self.volume_intensity = self.volume_intensity.max(0.0);
        self.volume_track_opacity = self.volume_track_opacity.clamp(0.0, 1.0);
        if normalize_hex_color(&self.volume_track_color).is_none() {
            self.volume_track_color = "#FFFFFF".into();
        }
        if normalize_hex_color(&self.volume_custom_color).is_none() {
            self.volume_custom_color = "#FFFFFF".into();
        }
        // Style-specific tunables: keep only known keys, clamp to range.
        let sanitize_nums = |map: &mut std::collections::BTreeMap<String, f32>| {
            map.retain(|k, v| {
                if let Some(c) = crate::floating_params::clamp_param(k, *v) {
                    *v = c;
                    true
                } else {
                    false
                }
            });
        };
        let sanitize_cols = |map: &mut std::collections::BTreeMap<String, String>| {
            map.retain(|k, v| {
                if v.trim().is_empty() || v.eq_ignore_ascii_case("auto") {
                    return false;
                }
                crate::floating_params::bar_color_def(k).is_some()
                    && normalize_hex_color(v).is_some()
            });
        };
        let sanitize_src = |map: &mut std::collections::BTreeMap<String, u8>| {
            let ok = [
                "solid", "square", "jelly", "wave", "wavem2", "mosaic", "seg", "neon",
                "bubble", "aurora", "bars", "dots", "pulse",
            ];
            map.retain(|k, v| {
                if !ok.contains(&k.as_str()) {
                    return false;
                }
                if *v > 1 {
                    *v = 1;
                }
                true
            });
        };
        // 三组浮条（进度 / 音量 / 律动）统一走同一条清洗循环。
        for kind in BarKind::ALL {
            let spec = self.bar_spec_mut(kind);
            sanitize_nums(spec.params);
            sanitize_cols(spec.colors);
            sanitize_src(spec.color_source);
        }
        if self.rhythm_height <= 14.0 {
            // Migrate the old slim default to the wider, clearer visualiser.
            self.rhythm_height = 22.0;
        }
        self.rhythm_height = self.rhythm_height.max(4.0);
        self.rhythm_intensity = self.rhythm_intensity.max(0.0);
        self.rhythm_speed = self.rhythm_speed.max(0.0);
        self.rhythm_contrast = if self.rhythm_contrast.is_finite() { self.rhythm_contrast.max(0.05) } else { 1.0 };
        self.active_scheme = self.active_scheme.min(5);
        self.lines = self.lines.clamp(1, 6);
        self.font_size = self.font_size.max(6.0);
        if normalize_hex_color(&self.read_prev_color).is_none() {
            self.read_prev_color = default_read_prev_color();
        }
        self.font_weight = self.font_weight.clamp(100, 900);
        self.letter_spacing = if self.letter_spacing.is_finite() { self.letter_spacing } else { 0.0 };
        self.line_spacing = if self.line_spacing.is_finite() { self.line_spacing } else { 0.0 };
        self.shadow_angle = if self.shadow_angle.is_finite() { self.shadow_angle.rem_euclid(360.0) } else { 0.0 };
        self.shadow_distance = if self.shadow_distance.is_finite() { self.shadow_distance.max(0.0) } else { 0.0 };
        self.shadow_blur = if self.shadow_blur.is_finite() { self.shadow_blur.max(0.0) } else { 0.0 };
        self.shadow_size = if self.shadow_size.is_finite() { self.shadow_size.max(0.05) } else { 1.0 };
        self.stroke_width = if self.stroke_width.is_finite() { self.stroke_width.max(0.0) } else { 0.0 };
        self.border_width = if self.border_width.is_finite() { self.border_width.max(0.0) } else { 0.0 };
        self.corner_radius = if self.corner_radius.is_finite() { self.corner_radius.max(0.0) } else { 0.0 };
        self.padding_x = if self.padding_x.is_finite() { self.padding_x.max(0.0) } else { 0.0 };
        self.padding_y = if self.padding_y.is_finite() { self.padding_y.max(0.0) } else { 0.0 };
        self.played_opacity = self.played_opacity.clamp(0.0, 1.0);
        self.unplayed_opacity = self.unplayed_opacity.clamp(0.0, 1.0);
        self.shadow_opacity = self.shadow_opacity.clamp(0.0, 1.0);
        self.bg_interactive_opacity = self.bg_interactive_opacity.clamp(0.0, 1.0);
        self.bg_idle_opacity = self.bg_idle_opacity.clamp(0.0, 1.0);
        self.width = self.width.clamp(80.0, 2400.0);
        self.height = self.height.clamp(46.0, 1400.0);
        self.fit_margin = if self.fit_margin.is_finite() { self.fit_margin.max(0.0) } else { 0.0 };
        self.hover_hide_delay_ms = self.hover_hide_delay_ms.min(u32::MAX / 2);
        if normalize_hex_color(&self.bar_custom_color).is_none() {
            self.bar_custom_color = "#FFFFFF".into();
        }
        self.unlock_size = self.unlock_size.clamp(16.0, 64.0);
        self.fps = self.fps.clamp(15, 60);
        self.component_cache_mb = self.component_cache_mb.clamp(16, 16384);
        self
    }
}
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
    /// When the experimental fog backdrop is on, lay it over the normal
    /// cover backdrop (`true`, default) instead of replacing it (`false`).
    #[serde(rename = "fogOverlayCover", default = "default_true")]
    pub fog_overlay_cover: bool,
    /// Frost / blur strength of the Now Playing cover backdrop, 0..40.
    #[serde(rename = "playbackBgBlur", default = "default_pb_blur")]
    pub playback_bg_blur: f32,
    /// Where the backdrop overlay tint comes from: cover / complement / custom.
    #[serde(rename = "playbackBgColor", default)]
    pub playback_bg_color: PlaybackBackgroundColor,
    #[serde(rename = "playbackBgCustomColor", default = "default_pb_custom")]
    pub playback_bg_custom_color: String,
    /// Opacity of the cover image layer, 0..1.
    #[serde(rename = "playbackBgCoverOpacity", default = "default_pb_cover_opacity")]
    pub playback_bg_cover_opacity: f32,
    /// Opacity of the colour overlay on top of the cover, 0..1.
    #[serde(rename = "playbackBgOverlayOpacity", default = "default_pb_overlay_opacity")]
    pub playback_bg_overlay_opacity: f32,
    /// Ken Burns motion applied to the cover backdrop.
    #[serde(rename = "playbackBgMotion", default)]
    pub playback_bg_motion: PlaybackBackgroundMotion,
    /// Speed multiplier for the cover motion, 0.1..3.
    #[serde(rename = "playbackBgMotionSpeed", default = "default_pb_speed")]
    pub playback_bg_motion_speed: f32,
    /// Optional custom image (URL or local file path) used as the backdrop.
    #[serde(rename = "playbackBgCustomImage", default, skip_serializing_if = "String::is_empty")]
    pub playback_bg_custom_image: String,
    /// Sharpness of the backdrop image: 100 / 80 / 50 percent source resolution.
    #[serde(rename = "playbackBgClarity", default = "default_pb_clarity")]
    pub playback_bg_clarity: u32,
    /// Blur algorithm: gaussian / frosted glass / pixel mosaic.
    #[serde(rename = "playbackBgBlurMode", default)]
    pub playback_bg_blur_mode: PlaybackBlurMode,
    /// Corner vignette over the backdrop cover (on/off).
    pub playback_bg_vignette: bool,
    /// Vignette strength 0–100% (darkness at the corners).
    pub playback_bg_vignette_strength: f32,
    /// Vignette range 0–100% (how far inward the darkening reaches).
    pub playback_bg_vignette_range: f32,
    /// Easing curve for the backdrop motion.
    #[serde(rename = "playbackBgMotionEasing", default)]
    pub playback_bg_motion_easing: PlaybackMotionEasing,
    /// Amplitude of the random cover-window motion, 0..2.5.
    #[serde(rename = "playbackBgRandomStrength", default = "default_pb_strength")]
    pub playback_bg_random_strength: f32,
    /// Hue offset in degrees (-180..180) applied on top of the dominant colour.
    #[serde(rename = "playbackBgHueOffset", default)]
    pub playback_bg_hue_offset: f32,
    /// Saturation offset in percent (-100..100) applied on top of the dominant colour.
    #[serde(rename = "playbackBgSatOffset", default)]
    pub playback_bg_sat_offset: f32,
    /// Lightness offset in percent (-100..100) applied on top of the dominant colour.
    #[serde(rename = "playbackBgLightOffset", default)]
    pub playback_bg_light_offset: f32,
    /// Custom source address for style packs (empty = built-in default address).
    #[serde(rename = "stylePackSource", default, skip_serializing_if = "String::is_empty")]
    pub style_pack_source: String,
    /// Central storage root for downloaded / locally managed plugins. Empty
    /// keeps the default `<data_dir>/style-packs/`.
    #[serde(rename = "pluginStorageDir", default, skip_serializing_if = "String::is_empty")]
    pub plugin_storage_dir: String,
    /// User-added community links for the Audio/Script plugin shop.
    #[serde(rename = "pluginSourcesAudio", default, skip_serializing_if = "Vec::is_empty")]
    pub plugin_sources_audio: Vec<String>,
    /// User-added community links for the Beautify plugin shop.
    #[serde(rename = "pluginSourcesBeautify", default, skip_serializing_if = "Vec::is_empty")]
    pub plugin_sources_beautify: Vec<String>,
    /// User-added community links for the Stage plugin shop.
    #[serde(rename = "pluginSourcesStage", default, skip_serializing_if = "Vec::is_empty")]
    pub plugin_sources_stage: Vec<String>,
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
    /// Whether the next song's audio is fetched ahead into the cache so it
    /// starts at once when the current one ends. On by default.
    #[serde(
        rename = "preloadNext",
        default = "default_true",
        skip_serializing_if = "is_true"
    )]
    pub preload_next: bool,
    /// Whether the previous song is also fetched ahead into the cache.
    #[serde(rename = "preloadPrev", default, skip_serializing_if = "is_false")]
    pub preload_prev: bool,
    /// Whether a song that can't be fetched or played (VIP, region, broken
    /// stream) gives a short ding and moves on to the next one. On by default.
    #[serde(
        rename = "skipUnplayable",
        default = "default_true",
        skip_serializing_if = "is_true"
    )]
    pub skip_unplayable: bool,
    /// How many of the most played songs the song cache keeps; 0 keeps the
    /// plain byte-budget cache only.
    #[serde(
        rename = "playCacheLimit",
        default = "default_play_cache_limit",
        skip_serializing_if = "is_default_play_cache_limit"
    )]
    pub play_cache_limit: u32,
    /// Smart transition: overlap the next song in on a bar line, aligned in
    /// tempo and key, instead of cutting over at the end. Off by default.
    #[serde(rename = "smartTransition", default, skip_serializing_if = "is_false")]
    pub smart_transition: bool,
    /// How many seconds the smart transition overlaps for.
    #[serde(
        rename = "transitionSeconds",
        default = "default_transition_seconds",
        skip_serializing_if = "is_default_transition_seconds"
    )]
    pub transition_seconds: f32,
    /// Shape of the volume handover: "smooth", "linear" or "quick".
    #[serde(
        rename = "transitionCurve",
        default = "default_transition_curve",
        skip_serializing_if = "is_default_transition_curve"
    )]
    pub transition_curve: String,
    /// Font families picked from the ones installed in Windows; empty keeps
    /// the system UI font. The three places are set on their own.
    #[serde(rename = "uiFont", default, skip_serializing_if = "String::is_empty")]
    pub ui_font: String,
    #[serde(rename = "lyricsFont", default, skip_serializing_if = "String::is_empty")]
    pub lyrics_font: String,
    #[serde(rename = "stageFont", default, skip_serializing_if = "String::is_empty")]
    pub stage_font: String,
    /// Font weights for the same three places: 300 light, 400 regular, 700 bold.
    #[serde(
        rename = "uiFontWeight",
        default = "default_ui_weight",
        skip_serializing_if = "is_default_ui_weight"
    )]
    pub ui_font_weight: u16,
    #[serde(
        rename = "lyricsFontWeight",
        default = "default_heavy_weight",
        skip_serializing_if = "is_default_heavy_weight"
    )]
    pub lyrics_font_weight: u16,
    #[serde(
        rename = "stageFontWeight",
        default = "default_heavy_weight",
        skip_serializing_if = "is_default_heavy_weight"
    )]
    pub stage_font_weight: u16,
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
    /// Whether interface animations play at all. Off jumps every transition
    /// straight to its end and lets the app idle with much lower CPU/GPU use.
    #[serde(
        rename = "animations",
        default = "default_true",
        skip_serializing_if = "is_true"
    )]
    pub animations: bool,
    /// Frames per second for the app's self-drawn animations.
    #[serde(
        rename = "animationFps",
        default = "default_animation_fps",
        skip_serializing_if = "is_default_animation_fps"
    )]
    pub animation_fps: u32,
    /// Easing curve for interface animations: smooth, linear, quick or spring.
    #[serde(
        rename = "animationCurve",
        default = "default_animation_curve",
        skip_serializing_if = "is_default_animation_curve"
    )]
    pub animation_curve: String,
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
    /// Whether the self-drawn scrollbar stays painted over every scrollable
    /// area, instead of showing only while the pointer is over the box or the
    /// thumb is held. Off by default, as the automatic hidden behavior keeps.
    #[serde(rename = "alwaysShowScrollbars", default, skip_serializing_if = "is_false")]
    pub always_show_scrollbar: bool,
    /// Desktop floating lyrics overlay and mounted heavy capabilities.
    #[serde(rename = "floatingLyrics", default)]
    pub floating: FloatingSettings,

    /// Custom keyboard shortcut overrides: action id -> chord. Managed by the
    /// shortcuts page; old settings.json files without this key stay compatible.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shortcuts: std::collections::BTreeMap<String, String>,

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
            fog_overlay_cover: true,
            playback_bg_blur: 14.0,
            playback_bg_color: PlaybackBackgroundColor::Cover,
            playback_bg_custom_color: "#000000".into(),
            playback_bg_cover_opacity: 0.42,
            playback_bg_overlay_opacity: 0.35,
            playback_bg_motion: PlaybackBackgroundMotion::Random,
            playback_bg_motion_speed: 1.0,
            playback_bg_custom_image: String::new(),
            playback_bg_clarity: 100,
            playback_bg_blur_mode: PlaybackBlurMode::Gaussian,
            playback_bg_vignette: true,
            playback_bg_vignette_strength: 82.0,
            playback_bg_vignette_range: 55.0,
            playback_bg_motion_easing: PlaybackMotionEasing::EaseInOut,
            playback_bg_random_strength: 1.0,
            playback_bg_hue_offset: 0.0,
            playback_bg_sat_offset: 0.0,
            playback_bg_light_offset: 0.0,
            style_pack_source: String::new(),
            plugin_storage_dir: String::new(),
            plugin_sources_audio: Vec::new(),
            plugin_sources_beautify: Vec::new(),
            plugin_sources_stage: Vec::new(),
            grow_from_cover: false,
            cover_scale: 100,
            github_mirror: String::new(),
            preload_next: true,
            preload_prev: false,
            skip_unplayable: true,
            play_cache_limit: 30,
            smart_transition: false,
            transition_seconds: 4.0,
            transition_curve: "smooth".into(),
            ui_font: String::new(),
            lyrics_font: String::new(),
            stage_font: String::new(),
            ui_font_weight: default_ui_weight(),
            lyrics_font_weight: default_heavy_weight(),
            stage_font_weight: default_heavy_weight(),
            agents: false,
            plugins_checked: None,
            plugin_updates: HashMap::new(),
            animations: true,
            animation_fps: default_animation_fps(),
            animation_curve: default_animation_curve(),
            update_checks: true,
            update_downloads: false,
            updates_checked: None,
            disabled_plugins: Vec::new(),
            always_show_scrollbar: false,
            floating: FloatingSettings::default(),
            shortcuts: std::collections::BTreeMap::new(),
            path: None,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_translation_timeout_ms() -> u64 {
    8000
}

fn default_retries() -> u8 {
    1
}

fn default_pronunciation_scheme() -> String {
    "auto".into()
}

fn default_read_prev_color() -> String {
    "#8C6B2F".into()
}

fn default_pb_blur() -> f32 { 14.0 }
fn default_pb_custom() -> String { "#000000".into() }
fn default_pb_cover_opacity() -> f32 { 0.42 }
fn default_pb_overlay_opacity() -> f32 { 0.35 }
fn default_pb_speed() -> f32 { 1.0 }
fn default_pb_clarity() -> u32 { 100 }
fn default_pb_strength() -> f32 { 1.0 }
#[allow(dead_code)] // 播放器条外观默认值判定，供设置页“是否默认/重置”展示复用
fn is_default_pb_blur(v: &f32) -> bool { (*v - 14.0).abs() < 0.01 }
#[allow(dead_code)] // 播放器条外观默认值判定，供设置页“是否默认/重置”展示复用
fn is_default_pb_custom(v: &String) -> bool { v == "#000000" }
#[allow(dead_code)] // 播放器条外观默认值判定，供设置页“是否默认/重置”展示复用
fn is_default_pb_cover_opacity(v: &f32) -> bool { (*v - 0.42).abs() < 0.01 }
#[allow(dead_code)] // 播放器条外观默认值判定，供设置页“是否默认/重置”展示复用
fn is_default_pb_overlay_opacity(v: &f32) -> bool { (*v - 0.35).abs() < 0.01 }
#[allow(dead_code)] // 播放器条外观默认值判定，供设置页“是否默认/重置”展示复用
fn is_default_pb_speed(v: &f32) -> bool { (*v - 0.6).abs() < 0.01 }

/// The three weights every font picker offers: light, regular and bold.
pub const FONT_WEIGHT_LIGHT: u16 = 300;
pub const FONT_WEIGHT_REGULAR: u16 = 400;
pub const FONT_WEIGHT_BOLD: u16 = 700;

fn default_ui_weight() -> u16 {
    FONT_WEIGHT_REGULAR
}

fn default_heavy_weight() -> u16 {
    FONT_WEIGHT_BOLD
}

fn is_default_ui_weight(value: &u16) -> bool {
    *value == FONT_WEIGHT_REGULAR
}

fn is_default_heavy_weight(value: &u16) -> bool {
    *value == FONT_WEIGHT_BOLD
}

/// Snaps any stored weight to the nearest of the three tiers: light (300),
/// regular (400) or bold (700). Old settings that kept six or nine steps
/// still load cleanly.
pub fn clamp_font_weight(weight: u16) -> u16 {
    if weight <= 350 {
        FONT_WEIGHT_LIGHT
    } else if weight < 650 {
        FONT_WEIGHT_REGULAR
    } else {
        FONT_WEIGHT_BOLD
    }
}

fn default_cover_scale() -> u32 {
    100
}

fn default_play_cache_limit() -> u32 {
    30
}

fn is_default_play_cache_limit(value: &u32) -> bool {
    *value == 30
}

/// Keeps a cover quality percentage sensible: from 10% to 200%.
pub fn clamp_cover_scale(percent: u32) -> u32 {
    percent.clamp(10, 200)
}

fn default_transition_seconds() -> f32 {
    4.0
}

fn is_default_transition_seconds(value: &f32) -> bool {
    (*value - 4.0).abs() < 0.01
}

fn default_transition_curve() -> String {
    "smooth".into()
}

fn default_animation_fps() -> u32 {
    30
}

fn is_default_animation_fps(value: &u32) -> bool {
    *value == 30
}

fn default_animation_curve() -> String {
    "smooth".into()
}

fn is_default_animation_curve(value: &str) -> bool {
    value == "smooth"
}

fn is_default_transition_curve(value: &String) -> bool {
    value == "smooth"
}

/// Keeps a transition overlap between half a second and fifteen seconds.
pub fn clamp_transition_seconds(seconds: f32) -> f32 {
    if seconds.is_finite() {
        seconds.clamp(0.5, 15.0)
    } else {
        4.0
    }
}

/// Keeps a transition curve to one the engine knows, falling back to smooth.
pub fn clamp_transition_curve(curve: &str) -> String {
    match curve {
        "linear" | "quick" | "smooth" => curve.to_string(),
        _ => "smooth".to_string(),
    }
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
        settings.floating = settings.floating.sanitized();
        settings.playback_bg_blur = settings.playback_bg_blur.clamp(0.0, 100.0);
        settings.playback_bg_vignette_strength = settings.playback_bg_vignette_strength.clamp(0.0, 100.0);
        settings.playback_bg_vignette_range = settings.playback_bg_vignette_range.clamp(0.0, 100.0);
        settings.floating.heavy_claddagh_focus_scale = settings.floating.heavy_claddagh_focus_scale.clamp(0.0, 1.5);
        settings.floating.heavy_claddagh_radius_scale = settings.floating.heavy_claddagh_radius_scale.clamp(0.5, 1.5);
        settings.floating.heavy_claddagh_ellipse_tilt = settings.floating.heavy_claddagh_ellipse_tilt.clamp(0.0, 60.0);
        settings.floating.heavy_claddagh_spacing = settings.floating.heavy_claddagh_spacing.clamp(-5.0, 20.0);
        settings.floating.heavy_claddagh_pos_x = settings.floating.heavy_claddagh_pos_x.clamp(-40.0, 40.0);
        settings.floating.heavy_claddagh_pos_y = settings.floating.heavy_claddagh_pos_y.clamp(-40.0, 40.0);
        settings.floating.heavy_claddagh_translation_scale = settings.floating.heavy_claddagh_translation_scale.clamp(0.5, 2.0);
        settings.floating.heavy_claddagh_translation_spacing = settings.floating.heavy_claddagh_translation_spacing.clamp(-5.0, 20.0);
        settings.floating.heavy_classic_breath_float = settings.floating.heavy_classic_breath_float.clamp(0.0, 2.0);
        settings.floating.heavy_classic_word_spacing = settings.floating.heavy_classic_word_spacing.clamp(0.0, 2.0);
        settings.floating.heavy_cadenza_font_scale = settings.floating.heavy_cadenza_font_scale.clamp(0.4, 3.0);
        settings.floating.heavy_cadenza_width_ratio = settings.floating.heavy_cadenza_width_ratio.clamp(0.2, 1.0);
        settings.floating.heavy_cadenza_motion = settings.floating.heavy_cadenza_motion.clamp(0.0, 2.0);
        settings.floating.heavy_cadenza_glow = settings.floating.heavy_cadenza_glow.clamp(0.0, 2.0);
        settings.floating.heavy_cadenza_beam = settings.floating.heavy_cadenza_beam.clamp(0.0, 2.0);
        settings.floating.heavy_partita_stagger_min = settings.floating.heavy_partita_stagger_min.clamp(0.0, 200.0);
        settings.floating.heavy_partita_stagger_max = settings.floating.heavy_partita_stagger_max.clamp(0.0, 300.0);
        settings.floating.heavy_fume_bg_object_opacity = settings.floating.heavy_fume_bg_object_opacity.clamp(0.0, 1.0);
        settings.floating.heavy_fume_text_hold = settings.floating.heavy_fume_text_hold.clamp(0.0, 2.0);
        settings.floating.heavy_fume_camera_speed = settings.floating.heavy_fume_camera_speed.clamp(0.0, 3.0);
        settings.floating.heavy_fume_glow = settings.floating.heavy_fume_glow.clamp(0.0, 2.0);
        settings.floating.heavy_fume_hero_scale = settings.floating.heavy_fume_hero_scale.clamp(0.3, 2.0);
        settings.floating.heavy_tilt_split = settings.floating.heavy_tilt_split.clamp(0.0, 1.0);
        settings.floating.heavy_tilt_style = settings.floating.heavy_tilt_style.clamp(0.0, 1.0);
        settings.floating.heavy_pendolo_arc_radius = settings.floating.heavy_pendolo_arc_radius.clamp(0.1, 1.0);
        settings.floating.heavy_pendolo_arc_angle = settings.floating.heavy_pendolo_arc_angle.clamp(20.0, 180.0);
        settings.floating.heavy_pendolo_center_x = settings.floating.heavy_pendolo_center_x.clamp(-1.0, 1.0);
        settings.floating.heavy_pendolo_center_y = settings.floating.heavy_pendolo_center_y.clamp(0.0, 1.0);
        settings.floating.heavy_pendolo_tick_snappiness = settings.floating.heavy_pendolo_tick_snappiness.clamp(0.2, 6.0);
        settings.floating.heavy_pendolo_active_scale = settings.floating.heavy_pendolo_active_scale.clamp(0.5, 2.0);
        settings.floating.heavy_pendolo_tilt_deg = settings.floating.heavy_pendolo_tilt_deg.clamp(-60.0, 60.0);
        settings.floating.heavy_pendolo_tilt_axis_deg = settings.floating.heavy_pendolo_tilt_axis_deg.clamp(-180.0, 180.0);
        settings.floating.heavy_pendolo_parallax_depth = settings.floating.heavy_pendolo_parallax_depth.clamp(0.0, 3.0);
        settings.floating.heavy_pendolo_hub_view_height = settings.floating.heavy_pendolo_hub_view_height.clamp(0.2, 4.0);
        settings.floating.heavy_pendolo_hub_view_back = settings.floating.heavy_pendolo_hub_view_back.clamp(0.0, 4.0);
        settings.playback_bg_vignette_range = settings.playback_bg_vignette_range.clamp(0.0, 100.0);
        settings.playback_bg_cover_opacity = settings.playback_bg_cover_opacity.clamp(0.0, 1.0);
        settings.playback_bg_overlay_opacity = settings.playback_bg_overlay_opacity.clamp(0.0, 1.0);
        settings.playback_bg_motion_speed = settings.playback_bg_motion_speed.clamp(0.1, 3.0);
        settings.playback_bg_clarity = settings.playback_bg_clarity.clamp(1, 100);
        settings.playback_bg_random_strength = settings.playback_bg_random_strength.clamp(0.0, 2.5);
        settings.playback_bg_hue_offset = settings.playback_bg_hue_offset.clamp(-180.0, 180.0);
        settings.playback_bg_sat_offset = settings.playback_bg_sat_offset.clamp(-100.0, 100.0);
        settings.playback_bg_light_offset = settings.playback_bg_light_offset.clamp(-100.0, 100.0);
        if normalize_hex_color(&settings.playback_bg_custom_color).is_none() {
            settings.playback_bg_custom_color = "#000000".into();
        }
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
    /// The write is debounced (300 ms of silence) and lands on the background
    /// writer thread through a temp file + rename; call [`Self::flush`] on the
    /// normal exit path to make sure the last choices are persisted.
    pub fn save(&self) {
        // Keep the in-memory agents switch in step with the saved choice,
        // whether or not a path was set for this copy.
        crate::agents::set_enabled(self.agents);
        let Some(path) = &self.path else {
            return;
        };
        let Ok(bytes) = serde_json::to_vec(self) else {
            return;
        };
        crate::disk_writer::submit_debounced(
            path.to_string_lossy().into_owned(),
            path.clone(),
            bytes,
            Duration::from_millis(300),
        );
    }

    /// Flushes every pending background write (including this settings file)
    /// to disk, waiting at most 350 ms for the writer thread to catch up so
    /// the app shutdown budget is not stretched. On timeout the pending
    /// writes are kept in the background writer queue (not dropped) and land
    /// later; called on the normal exit path so the last choices are flushed.
    pub(crate) fn flush(&self) {
        let _ = crate::disk_writer::flush_all(Duration::from_millis(350));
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

    #[test]
    fn save_writes_atomically_with_unique_temp_names() {
        let dir = std::env::temp_dir().join(format!("jiyin-settings-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temporary settings dir");

        let mut settings = Settings::load(&dir);
        settings.volume = 0.42;
        settings.agents = true;
        settings.save();
        settings.volume = 0.37;
        settings.save();
        // The write is debounced and backgrounded: flush before reading back.
        settings.flush();

        let text = std::fs::read_to_string(dir.join("settings.json")).expect("settings.json written");
        let parsed: serde_json::Value =
            serde_json::from_str(&text).expect("saved settings are valid JSON");
        assert_eq!(parsed["volume"].as_f64(), Some(0.37));
        assert_eq!(parsed["agents"].as_bool(), Some(true));

        for entry in std::fs::read_dir(&dir).expect("read settings dir") {
            let name = entry.expect("dir entry").file_name().to_string_lossy().to_string();
            assert!(
                !name.ends_with(".part") && !name.ends_with(".tmp"),
                "leftover temporary file: {name}"
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_coalesces_repeated_choices_into_the_last_copy() {
        let dir = std::env::temp_dir().join(format!(
            "jiyin-settings-coalesce-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temporary settings dir");

        let mut settings = Settings::load(&dir);
        for i in 0..5u8 {
            settings.volume = 0.2 + f32::from(i) * 0.05;
            settings.save();
        }
        settings.flush();

        let text = std::fs::read_to_string(dir.join("settings.json")).expect("settings.json written");
        let parsed: serde_json::Value =
            serde_json::from_str(&text).expect("saved settings are valid JSON");
        // The newest choice wins; the earlier debounced copies were merged.
        assert_eq!(parsed["volume"].as_f64(), Some(0.40));
        // Compact JSON: no pretty indentation newlines in the file.
        assert!(!text.contains('\n'));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn always_show_scrollbar_defaults_off_and_round_trips() {
        // The switch is off until the listener asks for it.
        assert!(!Settings::default().always_show_scrollbar);
        // An old settings file with no such key still reads as off.
        let legacy: Settings = serde_json::from_str(r#"{"volume":0.35}"#).expect("settings");
        assert!(!legacy.always_show_scrollbar);
        let legacy: Settings = serde_json::from_str("{}").expect("settings");
        assert!(!legacy.always_show_scrollbar);
        // Off stays left out of the compact JSON, as the other omitempty bools do.
        let json = serde_json::to_string(&Settings::default()).expect("settings");
        assert!(!json.contains("alwaysShowScrollbars"));
        // On writes the camelCase key, and reads back as on.
        let on = Settings {
            always_show_scrollbar: true,
            ..Settings::default()
        };
        let json = serde_json::to_string(&on).expect("settings");
        assert!(json.contains(r#""alwaysShowScrollbars":true"#));
        let read: Settings = serde_json::from_str(&json).expect("settings");
        assert!(read.always_show_scrollbar);
        // A round trip through the file keeps the choice.
        let back: Settings =
            serde_json::from_str(r#"{"alwaysShowScrollbars":true}"#).expect("settings");
        assert!(back.always_show_scrollbar);
        let json = serde_json::to_string(&back).expect("settings");
        assert!(json.contains(r#""alwaysShowScrollbars":true"#));
    }

    #[test]
    fn floating_bar_specs_read_legacy_json_and_roundtrip() {
        // 旧格式 settings.json：进度 / 音量 / 律动三组条沿用旧扁平 camelCase 键。
        let legacy = r##"{
            "barStyle":"jelly","barThickness":10.0,"barSpeed":1.5,"barIntensity":1.2,
            "barColorMode":"custom","barCustomColor":"#112233","barColorScript":"0:#FF0000,1:#0000FF",
            "barTrackColor":"#FFFFFF","barTrackOpacity":0.4,
            "barParams":{"jelly.texture":0.7},
            "barColors":{"jelly.glow":"#AABBCC"},
            "barColorSource":{"jelly":1},
            "volumeStyle":"wave","volumeThickness":9.0,"volumeSpeed":0.8,"volumeIntensity":0.9,
            "volumeColorMode":"script","volumeCustomColor":"#332211","volumeColorScript":"0:#00FF00,1:#0000FF",
            "volumeTrackColor":"#EEEEEE","volumeTrackOpacity":0.2,
            "volParams":{"wave.length":3.0},
            "volColors":{"wave.thumb":"#123456"},
            "volColorSource":{"wave":1},
            "rhythmStyle":"bars","rhythmHeight":26.0,"rhythmSpeed":1.1,"rhythmIntensity":1.3,
            "rhythmContrast":1.4,"rhythmColorMode":"custom",
            "rhythmCustomColor":"#654321","rhythmColorScript":"0:#FFFFFF,1:#000000",
            "rhythmParams":{"bars.count":32.0},
            "rhythmColors":{"bars.glow":"#CCDDEE"},
            "rhythmColorSource":{"bars":1}
        }"##;
        let settings: FloatingSettings =
            serde_json::from_str(legacy).expect("legacy floating settings");

        let bar = settings.bar_spec(BarKind::Progress);
        assert_eq!(bar.style.bar(), Some(FloatingBarStyle::Jelly));
        assert_eq!(bar.thickness, 10.0);
        assert_eq!(bar.speed, 1.5);
        assert_eq!(bar.intensity, 1.2);
        assert_eq!(bar.mode, FloatingBarColorMode::Custom);
        assert_eq!(bar.custom, "#112233");
        assert_eq!(bar.script, "0:#FF0000,1:#0000FF");
        assert_eq!(bar.track, ("#FFFFFF", 0.4));
        assert_eq!(bar.params.get("jelly.texture"), Some(&0.7));
        assert_eq!(bar.colors.get("jelly.glow").map(|s| s.as_str()), Some("#AABBCC"));
        assert_eq!(bar.color_source.get("jelly"), Some(&1));

        let vol = settings.bar_spec(BarKind::Volume);
        assert_eq!(vol.style.bar(), Some(FloatingBarStyle::Wave));
        assert_eq!(vol.thickness, 9.0);
        assert_eq!(vol.speed, 0.8);
        assert_eq!(vol.intensity, 0.9);
        assert_eq!(vol.mode, FloatingBarColorMode::Script);
        assert_eq!(vol.custom, "#332211");
        assert_eq!(vol.params.get("wave.length"), Some(&3.0));
        assert_eq!(vol.colors.get("wave.thumb").map(|s| s.as_str()), Some("#123456"));
        assert_eq!(vol.color_source.get("wave"), Some(&1));

        let rhy = settings.bar_spec(BarKind::Rhythm);
        assert_eq!(rhy.style.rhythm(), Some(FloatingRhythmStyle::Bars));
        assert_eq!(rhy.thickness, 26.0);
        assert_eq!(rhy.speed, 1.1);
        assert_eq!(rhy.intensity, 1.3);
        assert_eq!(rhy.contrast, 1.4);
        assert_eq!(rhy.mode, FloatingBarColorMode::Custom);
        assert_eq!(rhy.custom, "#654321");
        assert_eq!(rhy.params.get("bars.count"), Some(&32.0));
        assert_eq!(rhy.colors.get("bars.glow").map(|s| s.as_str()), Some("#CCDDEE"));
        assert_eq!(rhy.color_source.get("bars"), Some(&1));

        // 写回仍是旧扁平键名（不出现新的嵌套分组键）。
        let json = serde_json::to_string(&settings).expect("serialize floating settings");
        for key in [
            "barParams",
            "volParams",
            "rhythmParams",
            "barColors",
            "volColors",
            "rhythmColors",
            "barColorSource",
            "volColorSource",
            "rhythmColorSource",
        ] {
            assert!(json.contains(&format!("\"{key}\"")), "missing legacy key {key}");
        }
        assert!(!json.contains("\"barSpec\""));
        assert!(!json.contains("\"rhythmSpec\""));

        // 新结构 serialize 后再 deserialize，三组参数 / 配色 / 取色来源无损。
        let back: FloatingSettings =
            serde_json::from_str(&json).expect("roundtrip floating settings");
        for kind in BarKind::ALL {
            let a = settings.bar_spec(kind);
            let b = back.bar_spec(kind);
            assert_eq!(a.params, b.params);
            assert_eq!(a.colors, b.colors);
            assert_eq!(a.color_source, b.color_source);
            assert_eq!(a.style, b.style);
            assert_eq!(a.thickness, b.thickness);
            assert_eq!(a.speed, b.speed);
            assert_eq!(a.intensity, b.intensity);
            assert_eq!(a.contrast, b.contrast);
            assert_eq!(a.mode, b.mode);
            assert_eq!(a.custom, b.custom);
            assert_eq!(a.script, b.script);
        }
    }

    #[test]
    fn sanitize_clamps_out_of_range_numeric_and_opacity_fields() {
        let mut f = FloatingSettings::default();
        // Out-of-range / non-finite values the renderer must never see.
        f.lines = 99;
        f.font_size = 2.0;
        f.font_weight = 40;
        f.width = 20.0;
        f.height = 5.0;
        f.unlock_size = 4.0;
        f.played_opacity = 2.0;
        f.unplayed_opacity = -0.5;
        f.shadow_opacity = 1.5;
        f.bg_interactive_opacity = 2.0;
        f.bg_idle_opacity = -1.0;
        f.flow_hue = 540.0;
        f.flow_pos = -90.0;
        f.flow_sat = 140.0;
        f.flow_light = -10.0;
        f.flow_hue_speed = -1.0;
        f.bar_gap = -2.0;
        f.toolbar_gap = -2.0;
        f.rhythm_gap = -2.0;
        f.bar_thickness = 0.2;
        f.volume_thickness = 0.2;
        f.rhythm_height = 10.0;
        f = f.sanitized();

        assert_eq!(f.lines, 6);
        assert!((f.font_size - 6.0).abs() < 1e-6);
        assert_eq!(f.font_weight, 100);
        assert!((f.width - 80.0).abs() < 1e-6);
        assert!((f.height - 46.0).abs() < 1e-6);
        assert!((f.unlock_size - 16.0).abs() < 1e-6);
        // Opacity keeps a hard 100% upper bound and a 0 lower bound.
        assert!((f.played_opacity - 1.0).abs() < 1e-6);
        assert!((f.unplayed_opacity - 0.0).abs() < 1e-6);
        assert!((f.shadow_opacity - 1.0).abs() < 1e-6);
        assert!((f.bg_interactive_opacity - 1.0).abs() < 1e-6);
        assert!((f.bg_idle_opacity - 0.0).abs() < 1e-6);
        // Hue and phase wrap on 0..360; saturation/lightness clamp 0..100.
        assert!((f.flow_hue - 180.0).abs() < 1e-6);
        assert!((f.flow_pos - 270.0).abs() < 1e-6);
        assert!((f.flow_sat - 100.0).abs() < 1e-6);
        assert!((f.flow_light - 0.0).abs() < 1e-6);
        assert!((f.flow_hue_speed - 0.0).abs() < 1e-6);
        assert!((f.bar_gap - 0.0).abs() < 1e-6);
        assert!((f.toolbar_gap - 0.0).abs() < 1e-6);
        assert!((f.rhythm_gap - 0.0).abs() < 1e-6);
        assert!((f.bar_thickness - 1.0).abs() < 1e-6);
        assert!((f.volume_thickness - 1.0).abs() < 1e-6);
        // Old slim rhythm default migrates to the wider 22 px.
        assert!((f.rhythm_height - 22.0).abs() < 1e-6);
        // Layout flags and scheme bookkeeping are normalised.
        assert!(!f.auto_size);
        assert_eq!(f.active_scheme, 0);
        assert_eq!(f.color_schemes.len(), 6);
    }

    #[test]
    fn sanitize_repairs_invalid_colors_and_keeps_the_three_bar_groups() {
        let mut f = FloatingSettings::default();
        f.bar_custom_color = "not a color".into();
        f.volume_custom_color = "".into();
        f.bar_track_color = "###".into();
        f.volume_track_color = "nope".into();
        f.rhythm_custom_color = "".into();
        f.read_prev_color = "??".into();
        // The three groups (progress / volume / rhythm) share one cleaning
        // loop: numeric params, colour overrides and colour source tables.
        f.bar_params.insert("bars.count".into(), 99_999.0);
        f.bar_params.insert("bogus.param".into(), 1.0);
        f.bar_colors.insert("jelly.top".into(), "#112233".into());
        f.bar_colors.insert("bogus.color".into(), "#112233".into());
        f.bar_colors.insert("jelly.bottom".into(), "also bad".into());
        f.bar_color_source.insert("jelly".into(), 5);
        f.bar_color_source.insert("bogus".into(), 0);
        f.vol_params.insert("bars.count".into(), -5.0);
        f.vol_colors.insert("wave.thumb".into(), "#AABBCC".into());
        f.rhythm_params.insert("bars.count".into(), 40.0);

        f = f.sanitized();

        assert_eq!(f.bar_custom_color, "#FFFFFF");
        assert_eq!(f.volume_custom_color, "#FFFFFF");
        assert_eq!(f.bar_track_color, "#FFFFFF");
        assert_eq!(f.volume_track_color, "#FFFFFF");
        assert_eq!(f.rhythm_custom_color, "#FFFFFF");
        assert!(normalize_hex_color(&f.read_prev_color).is_some());

        // Progress group: the hard-bounded integer count clamps to its max;
        // the unknown key and bad colour drop out; the source > 1 clamps to 1.
        let bar = f.bar_spec(BarKind::Progress);
        assert_eq!(bar.params.get("bars.count"), Some(&160.0));
        assert!(!bar.params.contains_key("bogus.param"));
        assert_eq!(
            bar.colors.get("jelly.top").map(|s| s.as_str()),
            Some("#112233")
        );
        assert!(!bar.colors.contains_key("bogus.color"));
        assert!(!bar.colors.contains_key("jelly.bottom"));
        assert_eq!(bar.color_source.get("jelly"), Some(&1));
        assert!(!bar.color_source.contains_key("bogus"));

        let vol = f.bar_spec(BarKind::Volume);
        assert_eq!(vol.params.get("bars.count"), Some(&2.0));
        assert_eq!(
            vol.colors.get("wave.thumb").map(|s| s.as_str()),
            Some("#AABBCC")
        );

        let rhy = f.bar_spec(BarKind::Rhythm);
        assert_eq!(rhy.params.get("bars.count"), Some(&40.0));
    }
}

// ---- Folia heavy-stage tuning catalogue -------------------------------
// Every built-in Folia lyric mode exposes its own tunables. Values live in
// `heavy_stage_params` keyed by `"<mode>:<key>"` so each mode remembers its
// settings independently, exactly like Folia's per-mode tuning stores.

#[derive(Clone, Copy)]
pub struct HvParamDef {
    pub key: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    pub default: f32,
    pub min: f32,
    pub max: f32,
    /// Non-empty => discrete options (label index); bools use Off/On.
    pub options: &'static [&'static str],
}

const fn hp(key: &'static str, en: &'static str, zh: &'static str, default: f32, min: f32, max: f32) -> HvParamDef {
    HvParamDef { key, en, zh, default, min, max, options: &[] }
}
const fn hc(key: &'static str, en: &'static str, zh: &'static str, default: f32, options: &'static [&'static str]) -> HvParamDef {
    HvParamDef { key, en, zh, default, min: 0.0, max: (options.len().saturating_sub(1)) as f32, options }
}
const fn hb(key: &'static str, en: &'static str, zh: &'static str, default: bool) -> HvParamDef {
    HvParamDef { key, en, zh, default: if default { 1.0 } else { 0.0 }, min: 0.0, max: 1.0, options: &["Off", "On"] }
}
#[allow(dead_code)] // 布尔选项标签集，供后续参数下拉复用
const BOOL_OPTS: &[&str] = &["Off", "On"];

/// Common parameters offered on every mode, matching Folia's shared stage /
/// chrome / transition options.
pub fn hv_common_defs() -> Vec<HvParamDef> {
    vec![
        hp("scale", "Overall Scale", "整体缩放", 1.0, 0.6, 1.8),
        hp("speed", "Motion Speed", "动画速度", 1.0, 0.2, 2.5),
        hp("motion_amount", "Motion Amount", "动画幅度", 1.0, 0.0, 2.0),
        hp("glow", "Glow Intensity", "辉光强度", 1.0, 0.0, 2.0),
        hp("decor_opacity", "Decor Opacity", "装饰不透明度", 1.0, 0.0, 1.0),
        hp("bg_dim", "Background Dim", "背景压暗", 0.12, 0.0, 0.8),
        hp("text_opacity", "Lyric Opacity", "歌词不透明度", 1.0, 0.2, 1.0),
        hp("width_ratio", "Lyric Width Ratio", "歌词宽度占比", 0.82, 0.4, 1.0),
        hb("show_decor", "Show Ornaments", "显示装饰", true),
        hb("show_neighbors", "Show Next Line", "显示下一句", true),
        hb("show_translation", "Show Translation", "显示翻译", true),
        hb("avoid_overlap", "Avoid Word Overlap", "避免文字重叠", false),
        hb("handwriting", "Handwriting Stroke Reveal", "手写笔顺显字（原生近似）", false),
        hb("style_transition", "Seamless Style Transition", "样式无缝过渡", true),
        hc("blend_mode", "Lyric Sizing", "歌词自适应方式", 0.0, &["Fit Width", "Fixed", "Small / Wide"]),
    ]
}

/// Tunables for one Folia lyric style.
pub fn hv_mode_defs(mode: &str) -> Vec<HvParamDef> {
    match mode {
        "classic" => vec![
            hb("word_rotation", "Word Rotation", "逐词旋转", true),
            hp("float_amp", "Breathing Float", "呼吸浮动", 1.0, 0.0, 2.0),
            hb("legacy_layout", "Legacy Layout", "旧版排版", false),
            hp("word_spacing", "Word Spacing", "词间距", 0.7, 0.0, 2.0),
        ],
        "sonnet" => vec![
            hp("cameraIntensity", "Camera Intensity", "镜头强度", 1.0, 0.0, 2.0),
            hp("typographyMotion", "Typography Motion", "字体动效", 1.0, 0.0, 2.0),
            hp("mgDensity", "Motion Graphics Density", "动态图形密度", 1.0, 0.0, 2.0),
            hb("showOnlyText", "Text Only", "仅文字", false),
            hb("showGuide", "Show Guide", "显示辅助线", true),
            hb("showBackgroundMg", "Background Motion Graphics", "背景动态图形", true),
            hb("showFixedGeo", "Fixed Geometry", "固定几何体", true),
            hb("showGiantDecorativeText", "Giant Decorative Text", "巨型装饰字", true),
            hb("showBackgroundDecor", "Background Decor", "背景装饰", true),
            hb("enableTransitions", "Enable Transitions", "启用转场", true),
            hc("outerFrameMode", "Outer Frame", "外框样式", 2.0, &["none", "frame", "full"]),
            hp("textureResolution", "Texture Resolution", "纹理精度", 1.5, 0.5, 2.0),
            hb("postProcessEnabled", "Post Process", "后期处理", false),
            hp("postProcessGrain", "Post Grain", "后期颗粒", 0.2, 0.0, 1.0),
            hp("postProcessContrast", "Post Contrast", "后期对比度", 0.0, 0.0, 1.0),
            hp("postProcessRgbShift", "Post RGB Shift", "RGB 色散", 0.0, 0.0, 1.0),
            hp("postProcessHalftone", "Post Halftone", "半调网点", 0.0, 0.0, 1.0),
            hp("postProcessVignette", "Post Vignette", "后期暗角", 0.85, 0.0, 2.0),
            hp("postProcessLensDistortion", "Lens Distortion", "镜头畸变", 0.3, 0.0, 2.0),
            hp("postProcessLensDispersion", "Lens Dispersion", "镜头色散", 0.6, 0.0, 1.0),
        ],
        "tune" => vec![
            hp("pixel_density", "Pixel Density", "像素密度", 1.0, 0.4, 2.0),
            hp("floor_height", "Synth Floor Height", "合成器地平线", 0.72, 0.45, 0.9),
            hc("character", "Scene Character", "场景角色", 0.0, &["Original", "Pixel", "Night"]),
            hc("scene", "Scene", "场景", 0.0, &["Auto", "City", "Studio", "Arcade"]),
            hb("keyword_colors", "Keyword Colours", "关键词着色", true),
            hp("beat_pulse", "Beat Pulse", "节拍脉冲", 1.0, 0.0, 2.0),
        ],
        "still" => vec![
            hp("ring_radius", "Halo Radius", "光环半径", 0.27, 0.1, 0.5),
            hp("ring_speed", "Halo Speed", "光环速度", 0.6, 0.0, 2.0),
            hb("show_ring", "Show Halo Ring", "显示光环", true),
            hb("show_frame", "Show Frame", "显示画框", true),
            hp("minimal", "Minimalism", "极简程度", 0.7, 0.0, 1.0),
        ],
        "tempera" => vec![
            hp("cameraIntensity", "Camera Intensity", "镜头强度", 1.0, 0.0, 2.0),
            hp("glyphMotion", "Glyph Motion", "字符动效", 1.0, 0.0, 2.0),
            hb("wholeLineLyrics", "Whole Line Lyrics", "整行歌词", false),
            hp("glyphSettleStretch", "Glyph Settle Stretch", "落字拉伸", 0.5, 0.0, 1.0),
            hp("depthOfField", "Depth of Field", "景深", 1.0, 0.0, 2.0),
            hp("depthPan", "Depth Pan", "景深平移", 1.0, 0.0, 2.0),
            hp("glyphDepth", "Glyph Depth", "字符景深", 1.0, 0.0, 2.0),
            hc("colorMode", "Colour Mode", "配色模式", 0.0, &["duo", "mono", "gradient"]),
            hb("showBlocks", "Show Blocks", "显示色块", true),
            hb("showDecor", "Show Decor", "显示装饰", true),
            hb("showCornerMarks", "Corner Marks", "角标", true),
            hb("textInversion", "Text Inversion", "文字反色", true),
            hc("layerImageDepth", "Layer Image Depth", "图层图前后", 0.0, &["back", "front"]),
            hp("layerImageFrequency", "Layer Image Frequency", "图层图频率", 0.6, 0.0, 1.0),
            hb("enableTransitions", "Enable Transitions", "启用转场", true),
            hp("textureResolution", "Texture Resolution", "纹理精度", 1.5, 0.5, 2.0),
            hb("postProcessEnabled", "Post Process", "后期处理", true),
            hb("postProcessTextureCompression", "Texture Compression", "纹理压缩", false),
            hp("postProcessGrain", "Post Grain", "后期颗粒", 0.2, 0.0, 1.0),
            hp("postProcessContrast", "Post Contrast", "后期对比度", 0.0, 0.0, 1.0),
            hp("postProcessRgbShift", "Post RGB Shift", "RGB 色散", 0.0, 0.0, 1.0),
            hp("postProcessVignette", "Post Vignette", "后期暗角", 0.85, 0.0, 2.0),
            hp("postProcessLensDistortion", "Lens Distortion", "镜头畸变", 0.3, 0.0, 2.0),
        ],
        "tilt" => vec![
            hp("split_prob", "Split Probability", "拆分概率", 0.75, 0.0, 1.0),
            hp("tilt_prob", "Tilt Style Probability", "倾斜风格概率", 0.35, 0.0, 1.0),
            hc("color_scheme", "Colour Scheme", "配色模式", 0.0, &["Default", "Swap", "Accent All", "Primary All"]),
            hp("lean", "Ribbon Lean", "光带倾角", 0.52, 0.0, 1.0),
            hp("ribbons", "Ribbon Count", "光带数量", 6.0, 1.0, 10.0),
        ],
        "partita" => vec![
            hb("guide_lines", "Show Guide Lines", "显示辅助线", true),
            hb("semantic_layout", "Semantic Layout", "语义排版", true),
            hp("stagger_min", "Stagger Min", "错位最小值", 20.0, 0.0, 100.0),
            hp("stagger_max", "Stagger Max", "错位最大值", 100.0, 20.0, 180.0),
            hp("rows", "Stair Rows", "阶梯层数", 9.0, 3.0, 16.0),
        ],
        "fume" => vec![
            hb("print_symbols", "Hide Print Symbols", "隐藏印刷符号", false),
            hb("geometric_bg", "Disable Geometric BG", "禁用几何背景", true),
            hp("bg_object_opacity", "Background Object Opacity", "背景物体不透明度", 0.5, 0.0, 1.0),
            hp("text_hold_ratio", "Text Hold Ratio", "文字停留比例", 1.0, 0.3, 2.0),
            hc("camera_mode", "Camera Tracking", "镜头跟随", 1.0, &["Stepped", "Smooth"]),
            hp("camera_speed", "Camera Speed", "镜头速度", 1.0, 0.2, 2.5),
            hp("hero_scale", "Hero Scale", "主句缩放", 1.0, 0.5, 1.8),
            hp("plumes", "Smoke Plumes", "烟雾柱数量", 10.0, 3.0, 18.0),
        ],
        "claddagh" => vec![
            hp("focus_scale", "Focus Scale Ratio", "焦点缩放比", 0.65, 0.3, 1.0),
            hp("radius_scale", "Ring Radius Scale", "圆环半径倍率", 1.0, 0.5, 1.8),
            hp("tilt_deg", "Ellipse Tilt", "椭圆倾角", 45.0, -90.0, 90.0),
            hb("axis_line", "Show Axis Line", "显示轴线", true),
            hp("letter_spacing", "Letter Spacing", "字间距", 0.0, -4.0, 14.0),
            hp("position_x", "Ring Center X", "圆环中心 X", 0.0, -0.4, 0.4),
            hp("position_y", "Ring Center Y", "圆环中心 Y", 0.0, -0.4, 0.4),
            hb("ring_translation", "Translation On Ring", "环上翻译", false),
            hp("translation_scale", "Translation Scale", "翻译倍率", 1.0, 0.5, 1.8),
        ],
        "monet" => vec![
            hb("keywordColoringEnabled", "Keyword Colouring", "关键词着色", true),
            hb("showDescription", "Show Description", "显示介绍", true),
            hc("descriptionVisibility", "Description Visibility", "介绍显隐", 0.0, &["auto", "always", "hidden"]),
            hc("portraitHangerVisibility", "Portrait Hanger Visibility", "画像挂杆显隐", 0.0, &["auto", "always", "hidden"]),
            hb("showAudioVisualization", "Show Audio Visualisation", "显示音频可视化", true),
            hc("audioStyle", "Audio Style", "音频样式", 0.0, &["bar", "line"]),
            hp("fontScale", "Font Scale", "字体缩放", 1.2, 0.7, 1.5),
            hc("portraitSource", "Portrait Source", "画像来源", 0.0, &["cover", "custom", "none"]),
            hp("portraitOffsetX", "Portrait Offset X", "画像偏移 X", 0.0, -1.0, 1.0),
            hc("portraitStyle", "Portrait Style", "画像画框", 0.0, &["square", "rectangular"]),
            hb("mirrorLayout", "Mirror Layout", "镜像布局", false),
        ],
        "pendolo" => vec![
            hp("arc_radius", "Arc Radius", "弧线半径", 0.42, 0.2, 0.55),
            hp("arc_angle", "Arc Angle", "弧线角度", 100.0, 40.0, 160.0),
            hp("wheel_x", "Wheel Center X", "表盘中心 X", 0.0, -0.4, 0.4),
            hp("wheel_y", "Wheel Center Y", "表盘中心 Y", 0.5, 0.2, 0.8),
            hp("tick_snappiness", "Tick Snappiness", "指针干脆度", 2.0, 0.5, 4.0),
            hp("active_scale", "Active Scale", "焦点缩放", 1.25, 0.8, 1.8),
            hc("gear_decor", "Gear Decor", "齿轮装饰", 1.0, &["None", "Subtle", "Full"]),
            hb("center_gradient", "Center Gradient", "中心渐变", true),
            hb("cover_face", "Cover On Watch Face", "表盘封面", false),
            hb("line_glow", "Enable Line Glow", "线条辉光", false),
            hb("mirror", "Mirror Layout", "镜像布局", false),
            hp("tilt_deg", "Dial Tilt", "表盘倾角", 0.0, -60.0, 60.0),
            hp("parallax", "Parallax Depth", "视差深度", 1.0, 0.0, 2.0),
        ],
        "cappella" => vec![
            hb("emo_messages", "Show Emo Messages", "显示情绪气泡", true),
            hc("emoji_pack", "Emoji Pack Source", "表情包来源", 0.0, &["Built-in", "Custom"]),
            hc("avatar", "Avatar Source", "头像来源", 0.0, &["Cover", "Built-in", "Colour", "Custom"]),
            hp("bubbles", "Bubble Count", "气泡数量", 6.0, 2.0, 10.0),
        ],
        "diorama" => vec![
            hp("cameraSpeed", "Camera Speed", "镜头速度", 1.0, 0.55, 1.85),
            hp("motionAmount", "Motion Amount", "动画幅度", 1.0, 0.4, 1.6),
            hp("audioReactivity", "Audio Reactivity", "音频响应", 1.0, 0.0, 1.5),
            hb("geometryEnabled", "Geometry Enabled", "几何体总开关", true),
            hb("geometryStrands", "Geometry Strands", "几何丝带", true),
            hb("geometryBlobs", "Geometry Blobs", "几何团块", true),
            hb("geometryRibbons", "Geometry Ribbons", "几何飘带", true),
            hb("geometryRings", "Geometry Rings", "几何圆环", true),
            hp("particleDensity", "Particle Density", "粒子密度", 576.0, 96.0, 1536.0),
            hp("particleScale", "Particle Scale", "粒子大小", 1.0, 0.65, 1.6),
            hb("particleGlowEnabled", "Particle Glow", "粒子辉光", true),
            hp("particleGlowIntensity", "Particle Glow Intensity", "粒子辉光强度", 0.65, 0.1, 1.5),
            hb("showParticles", "Show Particles", "显示粒子", true),
            hp("backgroundParticleCircumference", "Mote Circumference", "背景光尘周长", 28.0, 4.0, 48.0),
            hp("backgroundParticleRadial", "Mote Radial", "背景光尘径向", 2.0, 1.0, 4.0),
            hb("glowEnabled", "Scene Glow", "场景辉光开关", true),
            hp("glowIntensity", "Glow Intensity", "场景辉光强度", 1.0, 0.1, 1.5),
            hb("soulEnabled", "Soul Enabled", "灵魂辉光开关", true),
            hp("soulIntensity", "Soul Intensity", "灵魂辉光强度", 1.0, 0.1, 1.5),
            hb("soulActiveEnabled", "Soul Active", "激活态灵魂辉光", false),
            hb("gradientEnabled", "Gradient Enabled", "渐变开关", false),
            hp("gradientIntensity", "Gradient Intensity", "渐变强度", 1.0, 0.1, 1.5),
            hb("keywordColoringEnabled", "Keyword Colouring", "关键词着色", true),
        ],
        "cadenza" => vec![
            hp("font_scale", "Font Scale", "字体缩放", 1.12, 0.7, 1.6),
            hp("motion", "Motion Amount", "动画幅度", 1.0, 0.0, 2.0),
            hp("beam", "Beam Intensity", "光束强度", 0.4, 0.0, 2.0),
            hp("flourishes", "Flourish Loops", "花体环数", 3.0, 1.0, 6.0),
        ],
        "lumiere" => vec![
            hp("lightIntensity", "Light Intensity", "光强", 1.0, 0.3, 2.0),
            hp("audioResponse", "Audio Response", "音频响应", 1.0, 0.0, 2.0),
            hp("fogDensity", "Fog Density", "雾密度", 1.0, 0.0, 2.0),
            hp("darkField", "Dark Field", "暗场", 0.75, 0.0, 1.0),
            hp("moteAmount", "Mote Amount", "光尘数量", 1.0, 0.0, 2.0),
            hp("bloom", "Bloom", "泛光", 1.0, 0.0, 2.0),
            hp("textBloom", "Text Bloom", "文字泛光", 1.0, 0.0, 2.0),
            hp("unlitOpacity", "Unlit Opacity", "未点亮不透明度", 0.22, 0.05, 0.6),
            hp("windowNeighbors", "Window Neighbours", "邻近句数", 2.0, 1.0, 2.0),
            hp("decay", "Decay", "余辉衰减", 1.0, 0.0, 2.0),
            hp("echo", "Echo", "回声", 1.0, 0.0, 2.0),
            hb("lineArt", "Line Art", "线稿", true),
            hb("frontBokeh", "Front Bokeh", "前景光斑", true),
            hb("trails", "Trails", "拖尾", true),
            hb("hideTrails", "Hide Trails", "隐藏拖尾", false),
            hb("seamlessTransitions", "Seamless Transitions", "无缝转场", true),
            hb("overlayFrame", "Overlay Frame", "叠加画框", true),
            hb("textOnly", "Text Only", "仅文字", false),
            hb("keywordColors", "Keyword Colours", "关键词着色", true),
            hb("themeIcons", "Theme Icons", "主题图标", true),
            hp("themeColorMix", "Theme Colour Mix", "主题色混合", 0.3, 0.0, 1.0),
        ],
        "hanabi" => vec![
            hc("colorMode", "Colour Mode", "配色模式", 2.0, &["theme", "vivid", "mixed"]),
            hp("sparkAmount", "Spark Amount", "火花数量", 1.0, 0.0, 2.0),
            hp("ornamentAmount", "Ornament Amount", "装饰数量", 1.0, 0.0, 2.0),
            hp("textMotion", "Text Motion", "文字动效", 1.0, 0.0, 2.0),
            hp("blockOpacity", "Block Opacity", "色块不透明度", 1.0, 0.0, 1.0),
            hp("riseSpeed", "Rise Speed", "升空速度", 1.0, 0.0, 2.0),
            hp("spin", "Spin", "旋转", 1.0, 0.0, 2.0),
            hp("ambient", "Ambient", "环境光", 1.0, 0.0, 2.0),
            hp("glow", "Glow", "辉光", 1.0, 0.0, 2.0),
            hp("bloom", "Bloom", "泛光", 0.8, 0.0, 2.0),
            hp("chorusBloom", "Chorus Bloom", "副歌泛光", 1.3, 0.0, 2.0),
            hb("launches", "Launches", "升空发射", true),
            hb("overlayFrame", "Overlay Frame", "叠加画框", true),
            hb("textOnly", "Text Only", "仅文字", false),
            hp("sky", "Sky", "夜空亮度", 0.85, 0.0, 1.0),
            hp("collage", "Collage", "拼贴", 1.0, 0.0, 2.0),
        ],
        "machi" => vec![
            hc("scene", "Scene", "场景", 0.0, &["auto", "konbini", "station", "kowloon"]),
            hc("timeOfDay", "Time of Day", "时段", 0.0, &["auto", "day", "dusk", "night"]),
            hc("weather", "Weather", "天气", 0.0, &["auto", "clear", "rain", "snow", "fog"]),
            hc("camera", "Camera", "镜头模式", 0.0, &["default", "custom"]),
            hb("motion", "Motion", "运镜", false),
            hp("motionSpeed", "Motion Speed", "运镜速度", 1.0, 0.25, 3.0),
            hp("aperture", "Aperture", "光圈", 8.0, 1.4, 16.0),
            hp("dof", "Depth of Field", "景深强度", 1.0, 0.0, 2.0),
            hp("dofRange", "Depth of Field Range", "清晰范围", 1.0, 0.3, 3.0),
            hp("tiltShift", "Tilt Shift", "移轴", 0.3, 0.0, 1.0),
            hc("focus", "Focus", "对焦位置", 0.0, &["center", "lyrics", "manual"]),
            hp("focusOffset", "Focus Offset", "手动对焦", 0.0, -10.0, 10.0),
            hb("simulatedBeat", "Simulated Beat", "模拟节拍", true),
        ],
        "metaphor" => vec![
            hp("cutPace", "Cut Pace", "剪辑节奏", 1.0, 0.4, 2.0),
            hp("cameraMotion", "Camera Motion", "镜头运动", 1.0, 0.0, 2.0),
            hp("flow", "Flow", "流动", 1.0, 0.0, 2.0),
            hp("blobs", "Blobs", "流体团块", 1.0, 0.0, 2.0),
            hp("halftone", "Halftone", "半调网点", 1.0, 0.5, 2.5),
            hp("grain", "Grain", "颗粒", 1.0, 0.0, 2.0),
            hb("negative", "Negative", "负片", true),
            hb("flip", "Flip", "翻转", false),
            hb("keywordColors", "Keyword Colours", "关键词着色", false),
            hb("transitions", "Transitions", "转场", true),
        ],
        "nebbia" => vec![
            hc("behind", "Window Scene", "窗外场景", 0.0, &["night", "snowNight", "aquarium", "backdrop"]),
            hc("glass", "Glass Water", "玻璃水汽", 0.0, &["rain", "dew", "snow"]),
            hc("rain", "Window Rain", "窗外雨", 0.0, &["slant", "straight", "off"]),
            hb("credits", "Credits", "片尾署名", true),
            hp("jitter", "Jitter", "手写歪斜", 0.6, 0.0, 1.5),
            hp("warp", "Warp", "手写变形", 0.6, 0.0, 1.5),
            hp("mist", "Mist", "雾气浓度", 0.75, 0.2, 1.0),
            hp("hold", "Hold", "书写保持", 1.2, 0.0, 6.0),
            hp("refog", "Refog", "重新起雾", 4.0, 0.5, 12.0),
            hp("strokeWidth", "Stroke Width", "笔画粗细", 0.09, 0.04, 0.16),
            hp("writeSpeed", "Write Speed", "书写速度", 1.0, 0.4, 2.5),
            hp("doodle", "Doodle", "涂鸦概率", 0.3, 0.0, 1.0),
            hp("busSpeed", "Vehicle Speed", "车速", 1.0, 0.0, 3.0),
            hp("neon", "Neon", "霓虹亮度", 1.0, 0.0, 2.0),
            hp("spot", "Spotlight", "聚光灯", 0.5, 0.0, 2.0),
            hp("spotX", "Spotlight X", "聚光灯横向位置", 0.8, 0.0, 1.0),
            hp("rainHit", "Rain Hit", "玻璃雨点密度", 1.0, 0.0, 3.0),
            hp("rainBig", "Rain Big Drops", "吐字大雨点", 1.0, 0.0, 2.0),
            hp("bump", "Bump", "颠簸强度", 1.0, 0.0,2.5),
            hp("jellies", "Jellyfish", "水母数量", 16.0, 0.0, 24.0),
            hp("jellySize", "Jellyfish Size", "水母大小", 1.0, 0.5, 1.8),
            hp("bubbles", "Bubbles", "气泡多少", 0.6, 0.0, 1.0),
            hp("dew", "Dew", "凝露水珠多少", 1.0, 0.0, 1.5),
            hp("dewSize", "Dew Size", "凝露水珠大小", 1.0, 0.5, 2.0),
            hp("dewGlint", "Dew Glint", "凝露高光", 1.0, 0.0, 2.0),
            hp("snow", "Snow", "玻璃落雪多少", 1.0, 0.0, 3.0),
            hp("snowSize", "Snow Size", "雪花大小", 1.0, 0.5, 2.0),
            hp("snowMelt", "Snow Melt", "雪花融化速度", 1.0, 0.25, 3.0),
            hp("snowGroundMelt", "Ground Snow Melt", "地面积雪融化", 1.0, 0.2, 3.0),
            hp("snowGroundLight", "Ground Snow Light", "雪地光照", 0.55, 0.0, 1.0),
        ],
        _ => Vec::new(),
    }
}

/// Background tuning catalogue (group key is `bg:<style>`).
pub fn hv_bg_defs(style: &str) -> Vec<HvParamDef> {
    match style {
        "common" => vec![
            hp("blobs", "Fluid Blobs", "流体光斑数量", 5.0, 1.0, 10.0),
            hp("speed", "Drift Speed", "漂移速度", 1.0, 0.1, 2.5),
            hp("geo_opacity", "Geometry Opacity", "几何线框透明度", 1.0, 0.0, 1.0),
            hp("overlay", "Dark Overlay", "压暗遮罩", 0.0, 0.0, 0.85),
            hp("energy_gain", "Beat Response", "节拍响应", 1.0, 0.0, 2.0),
        ],
        "monet" => vec![
            hp("blur", "Softness", "柔化程度", 1.0, 0.0, 2.0),
            hp("overlay", "Dark Overlay", "压暗遮罩", 0.0, 0.0, 0.85),
            hp("dabs", "Brush Dabs", "笔触数量", 1.0, 0.25, 2.0),
            hp("drift", "Drift Speed", "漂移速度", 1.0, 0.0, 2.5),
            hb("drift_enabled", "Drift Enabled", "启用漂移", true),
            hb("streaks", "Light Blooms", "斜向光晕", true),
            hb("grayscale", "Grayscale", "灰度", false),
        ],
        "nomand" => vec![
            hc("effect", "Effect", "滤镜效果", 0.0, &["Dithering", "Fluted Glass", "Paper", "Halftone", "Lens", "ASCII"]),
            hc("dithering_type", "Dither Matrix", "抖动矩阵", 2.0, &["2x2", "4x4", "8x8"]),
            hp("size", "Cell Size", "单元大小", 3.0, 0.5, 12.0),
            hc("color_steps", "Colour Steps", "色阶数", 3.0, &["1", "2", "3", "4", "5", "6", "7"]),
            hb("original_colors", "Original Colours", "保留原色", false),
            hb("inverted", "Inverted", "反相", false),
            hp("halftone_radius", "Halftone Dot Size", "半调点大小", 1.25, 0.1, 2.0),
            hp("overlay", "Dark Overlay", "压暗遮罩", 0.35, 0.0, 0.85),
        ],
        "latent" => vec![
            hc("display_mode", "Display Mode", "呈现模式", 2.0, &["Dithering", "Mesh", "Both"]),
            hp("mesh_speed", "Mesh Speed", "网格速度", 0.3, 0.0, 2.0),
            hp("distortion", "Mesh Distortion", "网格扭曲", 0.8, 0.0, 2.0),
            hp("swirl", "Swirl", "旋涡", 0.1, 0.0, 1.0),
            hp("dithering_speed", "Dot Speed", "点阵速度", 0.1, 0.0, 2.0),
            hp("dot_opacity", "Dot Opacity", "点阵不透明度", 0.55, 0.0, 1.0),
            hp("overlay", "Dark Overlay", "压暗遮罩", 0.35, 0.0, 0.85),
            hb("enhanced_beat", "Enhanced Beat Response", "增强节拍响应", true),
        ],
        "sora" => vec![
            hb("blank", "Blank (Gradient Only)", "留空（仅渐变）", false),
            hp("stars", "Star Count", "星星数量", 150.0, 20.0, 400.0),
            hp("brightness", "Star Brightness", "星星亮度", 1.0, 0.2, 2.0),
            hp("speed", "Drift Speed", "漂移速度", 1.0, 0.0, 2.5),
            hp("overlay", "Dark Overlay", "压暗遮罩", 0.0, 0.0, 0.85),
        ],
        _ => Vec::new(),
    }
}

/// Current value for one tuning key (stored override, else catalogue default).
pub fn hv_get(params: &std::collections::BTreeMap<String, f32>, mode: &str, key: &str) -> f32 {
    let full = format!("{mode}:{key}");
    if let Some(v) = params.get(&full) {
        return *v;
    }
    if let Some(d) = hv_bg_defs(mode.strip_prefix("bg:").unwrap_or("")).into_iter().find(|d| d.key == key) {
        return d.default;
    }
    if let Some(d) = hv_mode_defs(mode).into_iter().find(|d| d.key == key) {
        return d.default;
    }
    if let Some(d) = hv_common_defs().into_iter().find(|d| d.key == key) {
        return d.default;
    }
    0.0
}

/// 取参数缺省值（忽略当前自定义值），供舞台参数面板展示默认值复用。
#[allow(dead_code)]
pub fn hv_def(params_ignored: &std::collections::BTreeMap<String, f32>, mode: &str, key: &str) -> f32 {
    let _ = params_ignored;
    hv_get(&std::collections::BTreeMap::new(), mode, key)
}
/// Current string choice for one tuning key (option id at the stored index).
pub fn hv_str(params: &std::collections::BTreeMap<String, f32>, mode: &str, key: &str) -> String {
    let idx = hv_get(params, mode, key).round().max(0.0) as usize;
    let mut defs = hv_mode_defs(mode);
    if defs.is_empty() { defs = hv_common_defs(); }
    if let Some(d) = defs.into_iter().find(|d| d.key == key) {
        if !d.options.is_empty() {
            let i = idx.min(d.options.len() - 1);
            return d.options[i].to_string();
        }
    }
    String::new()
}
/// Built-in Folia lyric styles, in the original Folia order.
pub const HEAVY_STYLE_IDS: &[&str] = &[
    "classic", "sonnet", "tune", "still", "tempera", "tilt", "partita",
    "fume", "claddagh", "monet", "pendolo", "cappella", "diorama",
    "cadenza", "lumiere", "hanabi", "machi", "metaphor", "nebbia",
];

/// Whether a stage sub-plugin (lyric style) is switched on in plugin management.
pub fn heavy_style_on(f: &FloatingSettings, id: &str) -> bool {
    f.heavy_style_enabled.get(id).copied().unwrap_or(true)
}

/// First enabled style, used when the active style is switched off or hidden.
pub fn heavy_first_style(f: &FloatingSettings) -> String {
    HEAVY_STYLE_IDS.iter().find(|id| heavy_style_on(f, id)).copied().unwrap_or("classic").to_string()
}