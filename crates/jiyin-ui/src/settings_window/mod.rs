//! The settings in a window of their own, as `ui_settings.go` opens them: the
//! pages down the left, the chosen page beside it, and the page's rows in a
//! card. The window is the app's: what is chosen here is what the app keeps,
//! and the app's own settings are read to draw it.

use crate::app_view::SettingEdit;
use crate::i18n;
use crate::settings::{
    normalize_hex_color, parse_hex_rgba, hv_bg_defs, hv_common_defs, hv_get, hv_mode_defs, Appearance, FloatingAlign, FloatingBarColorMode, FloatingBarStyle, FloatingKaraoke,
    FloatingKaraokeFallback, FloatingLyricFit, FloatingOrientation, FloatingRhythmStyle, FloatingSettings, FloatingToolbarSide, FloatingTopmost,
    Language, PlaybackBackgroundColor, PlaybackBackgroundMotion, PlaybackBlurMode,
    PlaybackMotionEasing, PlayerStyle, PronunciationLayout, Quality, SettingControl, TranslationAlign, TranslationMode,
    ANIMATION_CURVES, ANIMATION_FPS_CHOICES, CACHE_UNLIMITED_MB,
};
use crate::AppView;
use gpui_kit::component::menu::DropdownMenu;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_core::Setting;

/// The width of the list of pages down the left, as MyGo draws it.
const SIDEBAR_WIDTH: f32 = 200.;

/// What the keyboard does in the settings window, as the shortcuts in
/// `ui_settings.go` do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shortcut {
    /// Cmd+F puts the keyboard in the search field.
    FocusSearch,
    /// Cmd+W puts the window away.
    Close,
}

/// The shortcut a key and its modifiers ask for, if any.
fn shortcut(key: &str, secondary: bool, alt: bool) -> Option<Shortcut> {
    if alt {
        return None;
    }
    // Esc closes the settings window, as the app's other panels do,
    // whether or not the secondary modifier is held.
    if key == "escape" {
        return Some(Shortcut::Close);
    }
    if !secondary {
        return None;
    }
    match key {
        "f" => Some(Shortcut::FocusSearch),
        "w" => Some(Shortcut::Close),
        _ => None,
    }
}

/// One of a source's settings, as the page shows it now.
struct RowData {
    setting: Setting,
    value: String,
    input: Option<Entity<InputState>>,
}

/// Which of the app's own pages a page is, or the source it sets up.
///
/// R4-1: the former eleven flat pages are consolidated into seven top-level
/// groups. `Shortcuts` hangs off the Advanced group but keeps its own entry.
/// Each source keeps an independent trailing group under `Source`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PageKind {
    /// ① 通用与外观：General + Fonts.
    General,
    /// ② 播放与动效：Playback + Motion.
    Playback,
    /// ③ 悬浮歌词：显示/颜色/对齐，in-page tabs.
    Floating,
    /// ④ 翻译与注音：译文、拼音/罗马音、在线 API 通道.
    Translation,
    /// ⑤ 舞台.
    Stage,
    /// ⑥ 网络与存储：GitHub mirror + song cache.
    Network,
    /// ⑦ 进阶：Coding Agents + Experiments.
    Advanced,
    /// ⑦ 进阶下的只读快捷键一览页。
    Shortcuts,
    /// ⑧ 关于与更新.
    About,
    Source(usize),
}

/// A page of the settings window.
struct Page {
    kind: PageKind,
    title: String,
    /// A source's settings, for a page of a source; the app's own are built
    /// as they are drawn.
    rows: Vec<RowData>,
}

/// One of the app's own settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppSettingKind {
    Appearance,
    Language,
    UiFont,
    LyricsFont,
    StageFont,
    UiWeight,
    LyricsWeight,
    StageWeight,
    PlayerStyle,
    Quality,
    HotComments,
    Normalize,
    Cache,
    ClearCache,
    CoverScale,
    GithubMirror,
    Preload,
    SkipUnplayable,
    SmartTransition,
    TransitionSeconds,
    TransitionCurve,
    Smoke,
    FogBackdrop,
    GrowFromCover,
    Animations,
    AnimationFps,
    AnimationCurve,
    UpdateChecks,
    UpdateDownloads,
    UpdateVersion,
    Agents,
    Scrollbar,
}

/// One of the app's own settings: what it is, what it means, and the words a
/// search finds it by.
struct AppRow {
    kind: AppSettingKind,
    label: String,
    detail: String,
}

pub struct SettingsWindow {
    /// The app whose settings these are: the one source of what is chosen.
    app: Entity<AppView>,
    /// Which page shows, in the order of `pages`.
    page: usize,
    /// The field that finds settings across all the pages, as `settingsSearch`
    /// in `ui_settings.go` does.
    search: Entity<InputState>,
    _search: Subscription,
    /// The app notifies this window as what it chose changes.
    _app: Subscription,
    /// Where the page is scrolled, so another page or another search starts
    /// at its top, as `settingsScroll` in `ui_settings.go` does.
    scroll: ScrollHandle,
    /// The page and query the scroll belongs to.
    scrolled: (usize, String),
    /// How far the edge under the header has faded in, as `underTop` and
    /// `edgeShown` in `ui_settings.go` show it over 180 ms while the page
    /// scrolls under the header or the pointer is over it.
    edge: f32,
    edge_target: f32,
    edge_gen: u64,
    edge_animating: bool,
    header_hovered: bool,
    /// How each coding agent stands with the app, as the Agents page shows
    /// it; empty until read.
    agent_setups: std::collections::HashMap<String, crate::agents::AgentSetup>,
    /// Whether their configurations are being read right now.
    agent_reading: bool,
    /// When the Agents page was last read, so it reads again as it opens.
    agent_read_at: Option<std::time::Instant>,
    /// A typed cover percentage, used with Enter or when leaving the field.
    cover_input: Entity<InputState>,
    _cover_input: Subscription,
    /// Whether the custom cover percentage is being typed; while true the
    /// custom spot in the single row is a small field, and once confirmed it
    /// goes back to being a plain pill button like the presets.
    cover_custom_open: bool,
    /// 播放页背景「清晰度」的自定义百分比输入是否展开（预设最后一格变成输入框）。
    pb_clarity_custom_open: bool,
    /// Typed custom song-cache capacity, in GB, and whether its field is open.
    cache_size_input: Entity<InputState>,
    _cache_size_input: Subscription,
    cache_size_custom_open: bool,
    /// Typed custom most-played count and whether its field is open.
    cache_count_input: Entity<InputState>,
    _cache_count_input: Subscription,
    cache_count_custom_open: bool,
    /// A typed GitHub mirror prefix, used with Enter or when leaving the field.
    mirror_input: Entity<InputState>,
    _mirror_input: Subscription,
    /// Whether the GitHub mirror's Custom field is open (replaces the Custom pill).
    mirror_custom_open: bool,
    /// Which Floating-page preset row currently has its Custom value field open.
    fl_custom_open: Option<&'static str>,
    /// Which font slot the picker is choosing for: "ui", "lyrics" or "stage".
    font_picker: Option<&'static str>,
    font_filter: Entity<InputState>,
    _font_filter: Subscription,
    /// Colour, name and numeric fields on the Floating Lyrics page.
    floating_inputs: std::collections::HashMap<&'static str, Entity<InputState>>,
    _floating_inputs: Vec<Subscription>,
    /// Fields on the Playback background card (blur, opacities, speed, hex,
/// custom image path), sharing the same flat Input style as the main app.
    pb_inputs: std::collections::HashMap<&'static str, Entity<InputState>>,
    _pb_inputs: Vec<Subscription>,
    /// Which Floating Lyrics sections are collapsed.
    floating_collapsed: std::collections::HashSet<&'static str>,
    /// Which bar the "Progress & Volume Bars" section is editing: 0 = the
    /// progress bar, 1 = the volume bar. Each keeps its own configuration.
    bar_edit_target: u8,
    /// Active in-page tab on the Floating Lyrics page: 0 显示与行为,
    /// 1 颜色与背景, 2 翻译与注音, 3 校准与对齐.
    fl_tab: u8,
    /// Slider being dragged on the Floating page: visual updates happen while
    /// moving, the value is committed once on mouse release.
    fl_dragging_slider: Option<&'static str>,
    fl_dragging_value: f32,
    /// Track geometry + range captured on press so pointer moves anywhere in
    /// the window keep updating this slider until the mouse is released.
    fl_dragging_x0: f32,
    fl_dragging_w: f32,
    fl_dragging_min: f32,
    fl_dragging_hi: f32,
}

/// What a settings page's scroll belongs to, as the content key in
/// `ui_settings.go` resets `settingsScroll` when the page or search changes.
fn scroll_key(page: usize, query: &str) -> (usize, String) {
    (page, query.to_string())
}

mod controls;
mod pages;
use controls::*;
use pages::floating::*;
use pages::shortcuts::*;

impl SettingsWindow {
    pub fn new(app: Entity<AppView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let observed = cx.observe(&app, |_, _, cx| cx.notify());
        let (lang, cover_scale, mirror, cache_mb, play_cache_limit) = {
            let app = app.read(cx);
            (
                app.lang,
                app.settings.cover_scale,
                app.settings.github_mirror.clone(),
                app.settings.cache_mb,
                app.settings.play_cache_limit,
            )
        };
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::tr(lang, "Search"))
        });
        let subscription = cx.subscribe_in(
            &search,
            window,
            |_, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change | InputEvent::Blur => cx.notify(),
                InputEvent::PressEnter { .. } => window.blur(cx),
                _ => {}
            },
        );
        let custom_mirror = !mirror.is_empty() && mirror != "direct";
        let cover_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::tr(lang, "Custom"))
                .default_value(cover_scale.to_string())
        });
        let cover_sub = cx.subscribe_in(
            &cover_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                match event {
                    InputEvent::Focus => {
                        input.update(cx, |state, cx| state.select_all(window, cx));
                    }
                    InputEvent::PressEnter { .. } => {
                        this.commit_cover_input(input, window, cx);
                        window.blur(cx);
                    }
                    InputEvent::Blur => {
                        this.commit_cover_input(input, window, cx);
                    }
                    _ => {}
                }
            },
        );
        let cache_size_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::tr(lang, "Custom"))
                .default_value(cache_gb_text(cache_mb.min(crate::settings::CACHE_MAX_CUSTOM_MB)))
        });
        let cache_size_sub = cx.subscribe_in(
            &cache_size_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                match event {
                    InputEvent::Focus => {
                        input.update(cx, |state, cx| state.select_all(window, cx));
                    }
                    InputEvent::PressEnter { .. } => {
                        this.commit_cache_size_input(input, window, cx);
                        window.blur(cx);
                    }
                    InputEvent::Blur => {
                        this.commit_cache_size_input(input, window, cx);
                    }
                    _ => {}
                }
            },
        );
        let cache_count_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::tr(lang, "Custom"))
                .default_value(play_cache_limit.max(1).to_string())
        });
        let cache_count_sub = cx.subscribe_in(
            &cache_count_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                match event {
                    InputEvent::Focus => {
                        input.update(cx, |state, cx| state.select_all(window, cx));
                    }
                    InputEvent::PressEnter { .. } => {
                        this.commit_cache_count_input(input, window, cx);
                        window.blur(cx);
                    }
                    InputEvent::Blur => {
                        this.commit_cache_count_input(input, window, cx);
                    }
                    _ => {}
                }
            },
        );
        let mirror_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://mirror.example/")
                .default_value(if custom_mirror { mirror.clone() } else { String::new() })
        });
        let mirror_sub = cx.subscribe_in(
            &mirror_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                match event {
                    InputEvent::Focus => {
                        input.update(cx, |state, cx| state.select_all(window, cx));
                    }
                    InputEvent::PressEnter { .. } => {
                        this.commit_mirror_input(input, window, cx);
                        window.blur(cx);
                    }
                    InputEvent::Blur => {
                        this.commit_mirror_input(input, window, cx);
                    }
                    _ => {}
                }
            },
        );
        let font_filter = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::tr(lang, "Search"))
        });
        let font_sub = cx.subscribe_in(
            &font_filter,
            window,
            |_, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change | InputEvent::Blur => cx.notify(),
                InputEvent::PressEnter { .. } => window.blur(cx),
                _ => {}
            },
        );
        let float_values: Vec<(&'static str, String)> = {
            let f = app.read(cx).settings.floating.clone();
            let scheme_name = f
                .color_schemes
                .get(f.active_scheme)
                .map(|s| s.name.clone())
                .unwrap_or_default();
            let mut values: Vec<(&'static str, String)> = vec![
                ("played", f.played_color.clone()),
                ("unplayed", f.unplayed_color.clone()),
                ("shadow", f.shadow_color.clone()),
                ("stroke", f.stroke_color.clone()),
                ("border", f.border_color.clone()),
                ("bgInteractive", f.bg_interactive.clone()),
                ("bgIdle", f.bg_idle.clone()),
                ("barCustom", f.bar_custom_color.clone()),
                ("barScript", f.bar_color_script.clone()),
                ("rhythmCustom", f.rhythm_custom_color.clone()),
                ("rhythmScript", f.rhythm_color_script.clone()),
                ("heavyScale", fmt_num(f.heavy_stage_scale)),
                ("heavyFps", f.heavy_stage_fps.to_string()),
                ("heavyRenderScale", fmt_num(f.heavy_stage_render_scale * 100.0)),
                ("heavySubtitleScale", fmt_num(f.heavy_stage_subtitle_scale)),
                ("heavyVisualOp", fmt_num(f.heavy_stage_visual_opacity * 100.0)),
                ("heavyOverlayOp", fmt_num(f.heavy_stage_overlay_opacity * 100.0)),
                ("heavyBgOp", fmt_num(f.heavy_stage_bg_opacity * 100.0)),
                ("heavyMonetBlur", fmt_num(f.heavy_stage_monet_blur)),
                ("heavyMonetOverlay", fmt_num(f.heavy_stage_monet_overlay * 100.0)),
                ("heavyNomandOverlayOp", fmt_num(f.heavy_stage_nomand_overlay_opacity * 100.0)),
                ("heavyLatentOverlayOp", fmt_num(f.heavy_stage_latent_overlay_opacity * 100.0)),
                ("hcFocus", fmt_num(f.heavy_claddagh_focus_scale)),
                ("hcRadius", fmt_num(f.heavy_claddagh_radius_scale)),
                ("hcTilt", fmt_num(f.heavy_claddagh_ellipse_tilt)),
                ("hcSpacing", fmt_num(f.heavy_claddagh_spacing)),
                ("hcPosX", fmt_num(f.heavy_claddagh_pos_x)),
                ("hcPosY", fmt_num(f.heavy_claddagh_pos_y)),
                ("hcTrScale", fmt_num(f.heavy_claddagh_translation_scale)),
                ("hcTrSpacing", fmt_num(f.heavy_claddagh_translation_spacing)),
                ("hClassicFloat", fmt_num(f.heavy_classic_breath_float)),
                ("hClassicSpacing", fmt_num(f.heavy_classic_word_spacing)),
                ("cadFont", fmt_num(f.heavy_cadenza_font_scale)),
                ("cadWidth", fmt_num(f.heavy_cadenza_width_ratio)),
                ("cadMotion", fmt_num(f.heavy_cadenza_motion)),
                ("cadGlow", fmt_num(f.heavy_cadenza_glow)),
                ("cadBeam", fmt_num(f.heavy_cadenza_beam)),
                ("partMin", fmt_num(f.heavy_partita_stagger_min)),
                ("partMax", fmt_num(f.heavy_partita_stagger_max)),
                ("fumeBgObj", fmt_num(f.heavy_fume_bg_object_opacity)),
                ("fumeHold", fmt_num(f.heavy_fume_text_hold)),
                ("fumeSpeed", fmt_num(f.heavy_fume_camera_speed)),
                ("fumeGlow", fmt_num(f.heavy_fume_glow)),
                ("fumeHero", fmt_num(f.heavy_fume_hero_scale)),
                ("tiltSplit", fmt_num(f.heavy_tilt_split)),
                ("tiltStyle", fmt_num(f.heavy_tilt_style)),
                ("penArcR", fmt_num(f.heavy_pendolo_arc_radius)),
                ("penArcA", fmt_num(f.heavy_pendolo_arc_angle)),
                ("penCx", fmt_num(f.heavy_pendolo_center_x)),
                ("penCy", fmt_num(f.heavy_pendolo_center_y)),
                ("penSnap", fmt_num(f.heavy_pendolo_tick_snappiness)),
                ("penActive", fmt_num(f.heavy_pendolo_active_scale)),
                ("penTilt", fmt_num(f.heavy_pendolo_tilt_deg)),
                ("penTiltAxis", fmt_num(f.heavy_pendolo_tilt_axis_deg)),
                ("penParallax", fmt_num(f.heavy_pendolo_parallax_depth)),
                ("penHubH", fmt_num(f.heavy_pendolo_hub_view_height)),
                ("penHubB", fmt_num(f.heavy_pendolo_hub_view_back)),
                ("heavyFont", f.heavy_stage_font.clone()),
                ("barThick", fmt_num(f.bar_thickness)),
                ("barSpd", fmt_num(f.bar_speed)),
                ("barAmt", fmt_num(f.bar_intensity)),
                ("barTrack", f.bar_track_color.clone()),
                ("barTrackOp", fmt_num(f.bar_track_opacity * 100.0)),
                ("volThick", fmt_num(f.volume_thickness)),
                ("volSpd", fmt_num(f.volume_speed)),
                ("volAmt", fmt_num(f.volume_intensity)),
                ("volTrack", f.volume_track_color.clone()),
                ("volTrackOp", fmt_num(f.volume_track_opacity * 100.0)),
                ("volCustom", f.volume_custom_color.clone()),
                ("volScript", f.volume_color_script.clone()),
                ("rhythmH", fmt_num(f.rhythm_height)),
                ("rhythmSpd", fmt_num(f.rhythm_speed)),
                ("rhythmAmt", fmt_num(f.rhythm_intensity)),
                ("rhythmCurve", fmt_num(f.rhythm_contrast)),
                ("autoRelock", f.auto_relock_seconds.to_string()),
                ("flowHue", fmt_num(f.flow_hue)),
                ("flowSat", fmt_num(f.flow_sat)),
                ("flowLight", fmt_num(f.flow_light)),
                ("flowHueSpeed", fmt_num(f.flow_hue_speed)),
                ("flowSatSpeed", fmt_num(f.flow_sat_speed)),
                ("flowLightSpeed", fmt_num(f.flow_light_speed)),
                ("flowPos", fmt_num(f.flow_pos)),
                ("flowSpread", fmt_num(f.flow_spread)),
                ("barGap", fmt_num(f.bar_gap)),
                ("toolbarGap", fmt_num(f.toolbar_gap)),
                ("rhythmGap", fmt_num(f.rhythm_gap)),
                ("fitMargin", fmt_num(f.fit_margin)),
                ("hoverHide", fmt_num(f.hover_hide_delay_ms as f32)),
                ("schemeName", scheme_name),
                ("lines", f.lines.to_string()),
                ("fontSize", fmt_num(f.font_size)),
                ("letter", fmt_num(f.letter_spacing)),
                ("lineGap", fmt_num(f.line_spacing)),
                ("strokeW", fmt_num(f.stroke_width)),
                ("borderW", fmt_num(f.border_width)),
                ("radius", fmt_num(f.corner_radius)),
                ("padX", fmt_num(f.padding_x)),
                ("padY", fmt_num(f.padding_y)),
                ("shadowAngle", fmt_num(f.shadow_angle)),
                ("shadowDist", fmt_num(f.shadow_distance)),
                ("shadowBlur", fmt_num(f.shadow_blur)),
                ("shadowSize", fmt_num(f.shadow_size)),
                ("opPlayed", fmt_num(f.played_opacity * 100.0)),
                ("opUnplayed", fmt_num(f.unplayed_opacity * 100.0)),
                ("opShadow", fmt_num(f.shadow_opacity * 100.0)),
                ("opBgActive", fmt_num(f.bg_interactive_opacity * 100.0)),
                ("opBgIdle", fmt_num(f.bg_idle_opacity * 100.0)),
                ("readPrev", f.read_prev_color.clone()),
                ("fps", f.fps.to_string()),
                ("cacheMb", f.component_cache_mb.to_string()),
                ("calibration", f.calibration_ms.to_string()),
                ("translationApiUrl", f.translation_api_url.clone()),
                ("translationApiKey", f.translation_api_key.clone()),
                ("translationModel", f.translation_model.clone()),
                ("translationTarget", f.translation_target_lang.clone()),
                ("transTimeout", f.translation_timeout_ms.to_string()),
                ("transRetries", f.translation_retries.to_string()),
                ("pronunciationApiUrl", f.pronunciation_api_url.clone()),
                ("pronunciationTarget", f.pronunciation_target_lang.clone()),
                ("pronunciationScheme", f.pronunciation_scheme.clone()),
                ("pronTimeout", f.pronunciation_timeout_ms.to_string()),
                ("pronRetries", f.pronunciation_retries.to_string()),
            ];
            // Per-style bar / volume / rhythm parameters and colour overrides,
            // keyed `p:<style.param>`, `v:<style.param>`, `r:<style.param>`,
            // `pcol:…`, `vcol:…`.
            for style in [
                FloatingBarStyle::Solid, FloatingBarStyle::Square, FloatingBarStyle::Jelly,
                FloatingBarStyle::Wave, FloatingBarStyle::WaveM2, FloatingBarStyle::Mosaic,
                FloatingBarStyle::Segments, FloatingBarStyle::Glow, FloatingBarStyle::Bubbles,
                FloatingBarStyle::Aurora,
            ] {
                for d in crate::floating_params::bar_param_defs(style) {
                    for (prefix, map) in [("p", &f.bar_params), ("v", &f.vol_params)] {
                        let full: &'static str = Box::leak(format!("{prefix}:{}", d.key).into_boxed_str());
                        values.push((full, fmt_num(crate::floating_params::pval(map, d.key))));
                    }
                }
                for c in crate::floating_params::bar_color_defs(style) {
                    for (prefix, map) in [("pcol", &f.bar_colors), ("vcol", &f.vol_colors)] {
                        let full: &'static str = Box::leak(format!("{prefix}:{}", c.key).into_boxed_str());
                        let stored = map.get(c.key).cloned().unwrap_or_default();
                        let shown = if stored.trim().is_empty() {
                            crate::floating_params::default_style_color(c.key).to_string()
                        } else {
                            stored
                        };
                        values.push((full, shown));
                    }
                }
            }
            for style in [
                crate::settings::FloatingRhythmStyle::Bars,
                crate::settings::FloatingRhythmStyle::Wave,
                crate::settings::FloatingRhythmStyle::Dots,
                crate::settings::FloatingRhythmStyle::Pulse,
            ] {
                for d in crate::floating_params::rhythm_param_defs(style) {
                    let full: &'static str = Box::leak(format!("r:{}", d.key).into_boxed_str());
                    values.push((full, fmt_num(crate::floating_params::pval(&f.rhythm_params, d.key))));
                }
            }
            for i in 0..6 {
                let off = f.slot_offsets.get(i).copied().unwrap_or_default();
                values.push((FL_SLOT_X[i], fmt_num(off.x)));
                values.push((FL_SLOT_Y[i], fmt_num(off.y)));
            }
            values
        };
        let mut floating_inputs: std::collections::HashMap<&'static str, Entity<InputState>> =
            std::collections::HashMap::new();
        let mut floating_subs: Vec<Subscription> = Vec::new();
        for (key, value) in float_values {
            let placeholder = if matches!(
                key,
                "played"
                    | "unplayed"
                    | "shadow"
                    | "stroke"
                    | "border"
                    | "bgInteractive"
                    | "bgIdle"
                    | "barCustom"
                    | "rhythmCustom"
                    | "barTrack"
                    | "readPrev"
            ) || key.contains("col:")
            {
                "#RRGGBB"
            } else if key == "schemeName" {
                i18n::tr(lang, "Scheme Name")
            } else {
                ""
            };
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(value)
            });
            let sub = cx.subscribe_in(
                &input,
                window,
                move |this, input, event: &InputEvent, window, cx| match event {
                    InputEvent::Focus => {
                        input.update(cx, |state, cx| state.select_all(window, cx));
                    }
                    InputEvent::PressEnter { .. } => {
                        this.commit_floating_value(key, input, window, cx);
                        window.blur(cx);
                    }
                    InputEvent::Blur => this.commit_floating_value(key, input, window, cx),
                    _ => {}
                },
            );
            floating_inputs.insert(key, input);
            floating_subs.push(sub);
        }
        let mut pb_inputs_map: std::collections::HashMap<&'static str, Entity<InputState>> =
            std::collections::HashMap::new();
        let mut pb_subs: Vec<Subscription> = Vec::new();
        {
            let s = app.read(cx).settings.clone();
            let values: Vec<(&'static str, String, &'static str)> = vec![
                ("pbBlur", fmt_num(s.playback_bg_blur), ""),
        ("pbVigStrength", fmt_num(s.playback_bg_vignette_strength), "%"),
        ("pbVigRange", fmt_num(s.playback_bg_vignette_range), "%"),
                ("pbClarity", fmt_num(s.playback_bg_clarity as f32), "%"),
                ("pbCoverOp", fmt_num(s.playback_bg_cover_opacity * 100.0), "%"),
                ("pbOverlayOp", fmt_num(s.playback_bg_overlay_opacity * 100.0), "%"),
                ("pbSpeed", fmt_num(s.playback_bg_motion_speed), "x"),
                ("pbStrength", fmt_num(s.playback_bg_random_strength), "0–2.5"),
                ("pbHue", fmt_num(s.playback_bg_hue_offset), "°"),
                ("pbSat", fmt_num(s.playback_bg_sat_offset), "%"),
                ("pbLight", fmt_num(s.playback_bg_light_offset), "%"),
                ("pbCustomColor", s.playback_bg_custom_color.clone(), "#RRGGBB"),
                ("pbCustomImage", s.playback_bg_custom_image.clone(), "https://… / C:\\path\\image.jpg"),
                ("pbPackSource", s.style_pack_source.clone(), "https://…/{id}.jpack"),
                ("pbPluginStorage", s.plugin_storage_dir.clone(), "留空使用默认位置，或填写文件夹路径"),
            ];
            for (key, value, placeholder) in values {
                let input = cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder(placeholder)
                        .default_value(value)
                });
                let sub = cx.subscribe_in(
                    &input,
                    window,
                    move |this, input, event: &InputEvent, window, cx| match event {
                        InputEvent::Focus => {
                            input.update(cx, |state, cx| state.select_all(window, cx));
                        }
                        InputEvent::PressEnter { .. } => {
                            this.commit_pb_value(key, input, window, cx);
                            window.blur(cx);
                        }
                        InputEvent::Blur => this.commit_pb_value(key, input, window, cx),
                        _ => {}
                    },
                );
                pb_inputs_map.insert(key, input);
                pb_subs.push(sub);
            }
        }
        Self {
            app,
            page: 0,
            search,
            _search: subscription,
            _app: observed,
            scroll: ScrollHandle::new(),
            scrolled: (usize::MAX, String::new()),
            edge: 0.0,
            edge_target: 0.0,
            edge_gen: 0,
            edge_animating: false,
            header_hovered: false,
            agent_setups: std::collections::HashMap::new(),
            agent_reading: false,
            agent_read_at: None,
            cover_input,
            _cover_input: cover_sub,
            cover_custom_open: false,
            pb_clarity_custom_open: false,
            cache_size_input,
            _cache_size_input: cache_size_sub,
            cache_size_custom_open: false,
            cache_count_input,
            _cache_count_input: cache_count_sub,
            cache_count_custom_open: false,
            mirror_input,
            _mirror_input: mirror_sub,
            mirror_custom_open: false,
            fl_custom_open: None,
            font_picker: None,
            font_filter,
            _font_filter: font_sub,
            floating_inputs,
            _floating_inputs: floating_subs,
            pb_inputs: pb_inputs_map,
            _pb_inputs: pb_subs,
            floating_collapsed: [
                "type", "bars", "rhythm",
                "trans", "pron", "stage", "perf", "ext",
                "lang",
                "barparams", "barcolors", "barmode", "bartrack",
                "rhythmparams", "rhythmcolors",
                "slotOffset", "calibration", "spacing", "colorflow", "tuning", "windowBar",
            ]
            .into_iter()
            .collect(),
            bar_edit_target: 0,
            fl_tab: 0,
            fl_dragging_slider: None,
            fl_dragging_value: 0.0,
            fl_dragging_x0: 0.0,
            fl_dragging_w: 1.0,
            fl_dragging_min: 0.0,
            fl_dragging_hi: 1.0,
        }
    }
    /// Fades the edge under the header in while the page scrolls under it
    /// or the pointer is over the header, as `ui_settings.go` does.
    pub(in crate::settings_window) fn sync_edge(&mut self, cx: &mut Context<Self>) {
        let under = f32::from(self.scroll.offset().y) > 0.5;
        let target = if under || self.header_hovered { 1.0 } else { 0.0 };
        if self.edge == target {
            if self.edge_animating {
                self.edge_animating = false;
                self.edge_gen += 1;
            }
            return;
        }
        if cx.reduce_motion() {
            self.edge_gen += 1;
            self.edge = target;
            self.edge_animating = false;
            cx.notify();
            return;
        }
        if self.edge_animating && self.edge_target == target {
            return;
        }
        self.edge_target = target;
        self.edge_animating = true;
        self.edge_gen += 1;
        let generation = self.edge_gen;
        let fps = crate::settings::clamp_animation_fps(
            self.app.read(cx).settings.animation_fps,
        );
        let frame = std::time::Duration::from_millis((1000 / fps) as u64);
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(frame).await;
            let keep = this
                .update(cx, |view, cx| {
                    if view.edge_gen != generation {
                        return false;
                    }
                    let under = f32::from(view.scroll.offset().y) > 0.5;
                    let target = if under || view.header_hovered { 1.0 } else { 0.0 };
                    if cx.reduce_motion() {
                        view.edge = target;
                        view.edge_animating = false;
                        cx.notify();
                        return false;
                    }
                    let fps = crate::settings::clamp_animation_fps(
                        view.app.read(cx).settings.animation_fps,
                    );
                    let step = (1.0 / fps as f32) / 0.18;
                    view.edge = if view.edge < target {
                        (view.edge + step).min(target)
                    } else {
                        (view.edge - step).max(target)
                    };
                    let keep = view.edge != target;
                    if !keep {
                        view.edge_animating = false;
                    }
                    cx.notify();
                    keep
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
    }
    /// The name of one of the app's own pages, in the language the app
    /// speaks now.
    pub(in crate::settings_window) fn page_title(kind: PageKind, lang: Language) -> String {
        match kind {
            PageKind::General => i18n::tr(lang, "General & Appearance").to_string(),
            PageKind::Playback => i18n::tr(lang, "Playback & Motion").to_string(),
            PageKind::Floating => i18n::tr(lang, "Floating Lyrics").to_string(),
            PageKind::Translation => i18n::tr(lang, "Translation & Pronunciation").to_string(),
            PageKind::Stage => i18n::tr(lang, "Stage").to_string(),
            PageKind::Network => i18n::tr(lang, "Network & Storage").to_string(),
            PageKind::Advanced => i18n::tr(lang, "Advanced").to_string(),
            PageKind::Shortcuts => i18n::tr(lang, "Keyboard Shortcuts").to_string(),
            PageKind::About => i18n::tr(lang, "About & Updates").to_string(),
            PageKind::Source(_) => String::new(),
        }
    }
    /// The pages the window offers: the app's own settings, then each source
    /// that asks for any.
    pub(in crate::settings_window) fn pages(&self, cx: &Context<Self>) -> Vec<Page> {
        let app = self.app.read(cx);
        let lang = app.lang;
        let page = |kind| Page {
            kind,
            title: Self::page_title(kind, lang),
            rows: Vec::new(),
        };
        let mut pages = vec![
            page(PageKind::General),
            page(PageKind::Playback),
            page(PageKind::Floating),
            page(PageKind::Translation),
            page(PageKind::Stage),
            page(PageKind::Network),
            page(PageKind::Advanced),
            page(PageKind::Shortcuts),
            page(PageKind::About),
        ];
        for (index, info) in app.infos.iter().enumerate() {
            if info.settings.is_empty() {
                continue;
            }
            pages.push(Page {
                kind: PageKind::Source(index),
                title: info.name.clone(),
                rows: info
                    .settings
                    .iter()
                    .map(|setting| RowData {
                        setting: setting.clone(),
                        value: app.sources[index].setting(&setting.key),
                        input: app.setting_input(index, &setting.key).cloned(),
                    })
                    .collect(),
            });
        }
        pages
    }
    /// The app's own settings on a page, as its rows and a search see them.
    pub(in crate::settings_window) fn app_rows(&self, kind: PageKind, cx: &Context<Self>) -> Vec<AppRow> {
        let app = self.app.read(cx);
        let lang = app.lang;
        match kind {
            PageKind::Floating | PageKind::Translation | PageKind::Stage | PageKind::Shortcuts => Vec::new(),
            PageKind::General => vec![
                AppRow {
                    kind: AppSettingKind::Appearance,
                    label: i18n::tr(lang, "Appearance").to_string(),
                    detail: i18n::tr(lang, "Light, dark, or whatever the system is set to.")
                        .to_string(),
                },
                AppRow {
                    kind: AppSettingKind::Language,
                    label: i18n::tr(lang, "Language").to_string(),
                    detail: i18n::tr(lang, "The language the app speaks.").to_string(),
                },
                AppRow {
                    kind: AppSettingKind::PlayerStyle,
                    label: i18n::tr(lang, "Now Playing Style").to_string(),
                    detail: i18n::tr(
                        lang,
                        "Cover, vinyl or cassette while playing",
                    )
                    .to_string(),
                },
                AppRow {
                    kind: AppSettingKind::UiFont,
                    label: i18n::tr(lang, "Interface Font").to_string(),
                    detail: i18n::tr(lang, "Typeface across the app; System keeps the Windows font.").to_string(),
                },
                AppRow {
                    kind: AppSettingKind::UiWeight,
                    label: i18n::tr(lang, "Interface Weight").to_string(),
                    detail: i18n::tr(lang, "How heavy the app's own text is.").to_string(),
                },
                AppRow {
                    kind: AppSettingKind::LyricsFont,
                    label: i18n::tr(lang, "Lyrics Font").to_string(),
                    detail: i18n::tr(lang, "The typeface of the scrolling lyrics pane.").to_string(),
                },
                AppRow {
                    kind: AppSettingKind::LyricsWeight,
                    label: i18n::tr(lang, "Lyrics Weight").to_string(),
                    detail: i18n::tr(lang, "How heavy the lyrics pane text is.").to_string(),
                },
                AppRow {
                    kind: AppSettingKind::StageFont,
                    label: i18n::tr(lang, "Stage Font").to_string(),
                    detail: i18n::tr(lang, "The typeface drawn on the stage.").to_string(),
                },
                AppRow {
                    kind: AppSettingKind::StageWeight,
                    label: i18n::tr(lang, "Stage Weight").to_string(),
                    detail: i18n::tr(lang, "How heavy the stage text is.").to_string(),
                },
                AppRow {
                    kind: AppSettingKind::CoverScale,
                    label: i18n::tr(lang, "Cover Resolution").to_string(),
                    detail: i18n::tr(
                        lang,
                        "Cover sharpness as a share of display size; 10–200%",
                    )
                    .to_string(),
                },
                AppRow {
                    kind: AppSettingKind::Scrollbar,
                    label: i18n::tr(lang, "Always Show Scrollbars").to_string(),
                    detail: i18n::tr(lang, "Keep scrollbars visible instead of auto-hiding").to_string(),
                },
            ],
            PageKind::Playback => {
                // The motion master switch sits at the top of the group, per
                // the R4-1 three-level hierarchy (master switch → parameters).
                let mut rows = vec![
                    AppRow {
                        kind: AppSettingKind::Animations,
                        label: i18n::tr(lang, "Interface Animations").to_string(),
                        detail: i18n::tr(
                            lang,
                            "Master switch for interface animations",
                        )
                        .to_string(),
                    },
                    AppRow {
                        kind: AppSettingKind::Quality,
                        label: i18n::tr(lang, "Quality").to_string(),
                        detail: i18n::tr(
                            lang,
                            "Audio quality requested from the next song on",
                        )
                        .to_string(),
                    },
                ];
                // Only a source that has comments has quiet parts to fill
                // with them.
                if app.sources.iter().any(|source| source.can("comments")) {
                    rows.push(AppRow {
                        kind: AppSettingKind::HotComments,
                        label: i18n::tr(lang, "Top Comments in Quiet Parts").to_string(),
                        detail: i18n::tr(
                            lang,
                            "In intros, breaks and outros, a song's top comments show in place of the lyrics.",
                        )
                        .to_string(),
                    });
                }
                rows.push(AppRow {
                    kind: AppSettingKind::Normalize,
                    label: i18n::tr(lang, "Even Out Loudness").to_string(),
                    detail: i18n::tr(
                        lang,
                        "Balance each song's loudness by plugin measurement",
                    )
                    .to_string(),
                });
                rows.push(AppRow {
                    kind: AppSettingKind::Preload,
                    label: i18n::tr(lang, "Preload Songs").to_string(),
                    detail: i18n::tr(
                        lang,
                        "Preload next/previous songs into the cache",
                    )
                    .to_string(),
                });
                rows.push(AppRow {
                    kind: AppSettingKind::SkipUnplayable,
                    label: i18n::tr(lang, "Skip Unplayable Songs").to_string(),
                    detail: i18n::tr(
                        lang,
                        "Skip songs that can't be played automatically",
                    )
                    .to_string(),
                });
                rows.push(AppRow {
                    kind: AppSettingKind::SmartTransition,
                    label: i18n::tr(lang, "Smart Transition").to_string(),
                    detail: i18n::tr(
                        lang,
                        "Crossfade the next song on a bar line",
                    )
                    .to_string(),
                });
                if app.settings.smart_transition {
                    rows.push(AppRow {
                        kind: AppSettingKind::TransitionSeconds,
                        label: i18n::tr(lang, "Transition Length").to_string(),
                        detail: i18n::tr(
                            lang,
                            "How many seconds the two songs overlap during a smart transition.",
                        )
                        .to_string(),
                    });
                    rows.push(AppRow {
                        kind: AppSettingKind::TransitionCurve,
                        label: i18n::tr(lang, "Transition Curve").to_string(),
                        detail: i18n::tr(
                            lang,
                            "How the volumes cross over",
                        )
                        .to_string(),
                    });
                }
                rows.push(AppRow {
                    kind: AppSettingKind::AnimationFps,
                    label: i18n::tr(lang, "Animation Frame Rate").to_string(),
                    detail: i18n::tr(
                        lang,
                        "Frame rate for self-drawn animations",
                    )
                    .to_string(),
                });
                rows.push(AppRow {
                    kind: AppSettingKind::AnimationCurve,
                    label: i18n::tr(lang, "Animation Curve").to_string(),
                    detail: i18n::tr(
                        lang,
                        "How animations ease: Smooth, Linear, Quick or Spring.",
                    )
                    .to_string(),
                });
                rows
            }
            PageKind::Network => vec![
                AppRow {
                    kind: AppSettingKind::GithubMirror,
                    label: i18n::tr(lang, "GitHub Download Channel").to_string(),
                    detail: i18n::tr(
                        lang,
                        "Download channel for plugins and updates",
                    )
                    .to_string(),
                },
                AppRow {
                    kind: AppSettingKind::Cache,
                    label: i18n::tr(lang, "Song Cache").to_string(),
                    detail: i18n::tr(
                        lang,
                        "Cache limit by disk size or most-played count",
                    )
                    .to_string(),
                },
                AppRow {
                    kind: AppSettingKind::ClearCache,
                    label: i18n::tr(lang, "Clear the Cache").to_string(),
                    detail: i18n::tr(lang, "Delete all the songs kept here").to_string(),
                },
            ],
            PageKind::Advanced => {
                // The agents enable switch lives in `agents_page`; the base card
                // here carries only the experimental feature rows.
                let mut rows = vec![AppRow {
                    kind: AppSettingKind::Smoke,
                    label: i18n::tr(lang, "Smoke on the Progress Bar").to_string(),
                    detail: i18n::tr(
                        lang,
                        "Trailing smoke on the progress bar",
                    )
                    .to_string(),
                }];
                rows.push(AppRow {
                    kind: AppSettingKind::FogBackdrop,
                    label: i18n::tr(lang, "Fog Backdrop").to_string(),
                    detail: i18n::tr(
                        lang,
                        "Foggy backdrop in the cover's colours",
                    )
                    .to_string(),
                });
                rows.push(AppRow {
                    kind: AppSettingKind::GrowFromCover,
                    label: i18n::tr(lang, "Grow From the Cover").to_string(),
                    detail: i18n::tr(
                        lang,
                        "Open Now Playing from the cover",
                    )
                    .to_string(),
                });
                rows
            }
            PageKind::About => {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                let detail = app
                    .settings
                    .updates_checked
                    .as_deref()
                    .and_then(crate::settings::parse_rfc3339)
                    .map(|at| {
                        i18n::last_checked(lang, &i18n::ago(lang, at * 1000, now * 1000))
                    })
                    .unwrap_or_else(|| {
                        i18n::tr(lang, "Check for a new version once a day").to_string()
                    });
                let status = match &app.update_state {
                    crate::updates::UpdateState::Idle => String::new(),
                    crate::updates::UpdateState::Checking => {
                        i18n::tr(lang, "Checking for updates…").to_string()
                    }
                    crate::updates::UpdateState::UpToDate => {
                        i18n::tr(lang, "Up to date").to_string()
                    }
                    crate::updates::UpdateState::Available(release) => {
                        i18n::update_available(lang, &release.version)
                    }
                    crate::updates::UpdateState::Downloading(_) => {
                        i18n::tr(lang, "Downloading…").to_string()
                    }
                    crate::updates::UpdateState::Ready(_, _) => i18n::update_ready(lang),
                    crate::updates::UpdateState::DownloadFailed(_, _) => {
                        i18n::tr(lang, "Couldn't download the update").to_string()
                    }
                    crate::updates::UpdateState::Failed(_) => {
                        i18n::tr(lang, "Couldn't check for updates").to_string()
                    }
                };
                vec![
                    AppRow {
                        kind: AppSettingKind::UpdateChecks,
                        label: i18n::tr(lang, "Check for Updates Automatically").to_string(),
                        detail,
                    },
                    AppRow {
                        kind: AppSettingKind::UpdateDownloads,
                        label: i18n::tr(lang, "Download and Install Automatically").to_string(),
                        detail: i18n::tr(
                            lang,
                            "Download new versions in the background",
                        )
                        .to_string(),
                    },
                    AppRow {
                        kind: AppSettingKind::UpdateVersion,
                        label: i18n::current_version(lang, crate::updates::current_version()),
                        detail: status,
                    },
                ]
            }
            PageKind::Source(_) => Vec::new(),
        }
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let lang = self.app.read(cx).lang;
        let pages = self.pages(cx);
        self.page = self.page.min(pages.len().saturating_sub(1));
        let page = self.page;
        let query = self.search.read(cx).value().trim().to_lowercase();
        let key = scroll_key(page, &query);
        if self.scrolled != key {
            self.scroll.set_offset(point(px(0.), px(0.)));
            self.scrolled = key;
        }
        self.sync_edge(cx);
        let title = if query.is_empty() {
            pages[page].title.clone()
        } else {
            i18n::tr(lang, "Search Results").to_string()
        };

        let nav: Vec<AnyElement> = pages
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let selected = query.is_empty() && index == page;
                // Shortcuts hangs off the Advanced group: render it as a child
                // row (indented, smaller secondary glyph) without touching the
                // PageKind, routing, click handler or selected state.
                let child = matches!(item.kind, PageKind::Shortcuts);
                let icon = match item.kind {
                    PageKind::General => IconName::Settings,
                    PageKind::Playback => IconName::Volume,
                    PageKind::Floating => IconName::Palette,
                    PageKind::Translation => IconName::Languages,
                    PageKind::Stage => IconName::Star,
                    PageKind::Network => IconName::Database,
                    PageKind::Advanced => IconName::SquareTerminal,
                    PageKind::Shortcuts => IconName::Type,
                    PageKind::About => IconName::RefreshCw,
                    PageKind::Source(_) => IconName::Music,
                };
                let theme = theme.clone();
                div()
                    .id(("settings-page", index))
                    .h_flex()
                    .w_full()
                    .h(px(32.))
                    .px(px(if child { 18. } else { 9. }))
                    .gap(px(9.))
                    .items_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(selected, |row| row.bg(theme.muted))
                    .when(!selected, |row| row.hover(|row| row.bg(theme.muted)))
                    .child(
                        Icon::new(icon)
                            .size(px(if child { 13. } else { 15. }))
                            .text_color(if selected {
                                theme.primary
                            } else {
                                theme.muted_foreground
                            }),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(if child { 12. } else { 13. }))
                            .when(!child, |t| t.font_medium())
                            .text_color(if child {
                                theme.muted_foreground
                            } else {
                                theme.foreground
                            })
                            .child(item.title.clone()),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.page = index;
                        this.search
                            .update(cx, |state, cx| state.set_value("", window, cx));
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();

        let card = if !query.is_empty() {
            self.results(&pages, &query, &theme, lang, cx)
        } else {
            match pages[page].kind {
                PageKind::Floating => self.floating_page(PageKind::Floating, &theme, lang, cx),
                PageKind::Translation => self.translation_page(&theme, lang, cx),
                PageKind::Stage => self.floating_page(PageKind::Stage, &theme, lang, cx),
                PageKind::Source(_) => self.source_page(&pages[page], &theme, lang, cx),
                PageKind::Advanced => {
                    self.ensure_agents(cx);
                    let app = self.app_page(PageKind::Advanced, &theme, lang, cx);
                    let agents = self.agents_page(&theme, lang, cx);
                    v_flex().w_full().gap(px(14.)).child(app).child(agents).into_any_element()
                }
                PageKind::Shortcuts => self.shortcuts_page(&theme, lang, cx),
                kind => self.app_page(kind, &theme, lang, cx),
            }
        };
        let settings_error = self.app.read(cx).settings_error.clone();
        let ui_weight =
            crate::settings::clamp_font_weight(self.app.read(cx).settings.ui_font_weight);

        h_flex()
            .relative()
            .size_full()
            .bg(theme.background)
            .font_family(theme.font_family.clone())
            .font_weight(FontWeight(ui_weight as f32))
            // Clicking anywhere outside an input puts the focus ring away.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, window, cx| window.blur(cx)),
            )
            // A slider drag is captured for the whole window: moving the
            // pointer outside the 112 px track (or onto other controls) keeps
            // updating the original slider, clamped to its range, and only
            // releasing the left button commits/ends the drag.
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if this.fl_dragging_slider.is_none() {
                    return;
                }
                if !event.dragging() {
                    // Release happened outside the window and its up-event was
                    // lost: settle the drag instead of leaving it stuck.
                    this.finish_fl_slider_drag(window, cx);
                    return;
                }
                let w = this.fl_dragging_w.max(1.0);
                let r = ((f32::from(event.position.x) - this.fl_dragging_x0) / w).clamp(0.0, 1.0);
                let v = this.fl_dragging_min + r * (this.fl_dragging_hi - this.fl_dragging_min);
                if v != this.fl_dragging_value {
                    this.fl_dragging_value = v;
                    cx.notify();
                }
            }))
            .capture_any_mouse_up(cx.listener(|this, event: &MouseUpEvent, window, cx| {
                if event.button == MouseButton::Left && this.fl_dragging_slider.is_some() {
                    cx.stop_propagation();
                    this.finish_fl_slider_drag(window, cx);
                }
            }))
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let mods = event.keystroke.modifiers;
                match shortcut(event.keystroke.key.as_str(), mods.secondary(cx), mods.alt) {
                    Some(Shortcut::FocusSearch) => {
                        let handle = this.search.read(cx).focus_handle(cx);
                        window.focus(&handle, cx);
                        cx.stop_propagation();
                    }
                    Some(Shortcut::Close) => {
                        window.remove_window();
                        cx.stop_propagation();
                    }
                    None => {}
                }
            }))
            .child(
                v_flex()
                    .w(px(SIDEBAR_WIDTH))
                    .h_full()
                    .flex_shrink_0()
                    .bg(theme.sidebar)
                    .border_r_1()
                    .border_color(theme.border)
                    .child(
                        // Under the window's buttons, as the main window's
                        // sidebar reaches up: where the pointer takes nothing,
                        // it moves the window.
                        div()
                            .h(px(50.))
                            .w_full()
                            .flex_shrink_0()
                            .window_control_area(WindowControlArea::Drag),
                    )
                    .child(
                        v_flex()
                            .px(px(12.))
                            .pb(px(14.))
                            .gap(px(2.))
                            .child(self.search_field(&theme))
                            .children(nav),
                    ),
            )
            .child(
                v_flex()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        // The page's title in the strip the window buttons
                        // leave, which moves the window where nothing else
                        // does.
                        h_flex()
                            .id("settings-header")
                            .h(px(crate::TOP_BAR_HEIGHT))
                            .w_full()
                            .flex_shrink_0()
                            .items_center()
                            .pl(px(28.))
                            .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
                                if view.header_hovered != *hovered {
                                    view.header_hovered = *hovered;
                                    view.sync_edge(cx);
                                }
                            }))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(15.))
                                    .font_bold()
                                    .text_color(theme.foreground)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .h_full()
                                    .window_control_area(WindowControlArea::Drag),
                            )
                            .child(close_button(&theme, cx)),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .child(
                                v_flex()
                                    .id("settings-page")
                                    .size_full()
                                    .px(px(28.))
                                    .pt(px(24.))
                                    .pb(px(32.))
                                    .gap(px(8.))
                                    .track_scroll(&self.scroll)
                                    .overflow_y_scroll()
                                    .on_scroll(cx.listener(|_, _: &ScrollEvent, _, cx| cx.notify()))
                                    .child(card)
                                    .children((!settings_error.is_empty()).then(|| {
                                        div()
                                            .text_size(px(13.))
                                            .text_color(theme.danger)
                                            .child(settings_error.clone())
                                    })),
                            )
                            .child(
                                crate::scrollbar::vertical(
                                    "settings-page-bar",
                                    &self.scroll,
                                    crate::scrollbar::BarInsets::default(),
                                ),
                            ),
                    )
                    .when(self.edge > 0.0, |column| {
                        column.child(
                            div()
                                .absolute()
                                .top(px(crate::TOP_BAR_HEIGHT))
                                .left_0()
                                .right_0()
                                .h(px(18.))
                                .opacity(self.edge)
                                .bg(linear_gradient(
                                    180.,
                                    linear_color_stop(theme.background, 0.),
                                    linear_color_stop(theme.background.opacity(0.), 1.),
                                )),
                        )
                    })
                    .when_some(self.font_picker, |column, which| {
                        column.child(self.font_picker_overlay(which, &theme, lang, cx))
                    }),
            )
    }
}

impl SettingsWindow {
    /// The field that finds settings across all the pages, atop the list.
    pub(in crate::settings_window) fn search_field(&self, theme: &Theme) -> AnyElement {
        div()
            .relative()
            .h(px(30.))
            .w_full()
            .mb(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.muted)
            .flex()
            .items_center()
            .child(
                Input::new(&self.search)
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .pl(px(29.))
                    .pr(px(9.))
                    .text_size(px(13.))
                    .w_full(),
            )
            .child(
                Icon::new(IconName::Search)
                    .size(px(13.))
                    .text_color(theme.muted_foreground)
                    .absolute()
                    .left(px(9.))
                    .top(px(8.)),
            )
            .into_any_element()
    }
    /// One of the app's own pages, as `settingsGroup` in `ui_settings.go`
    /// draws its rows in a card.
    pub(in crate::settings_window) fn app_page(
        &self,
        kind: PageKind,
        theme: &Theme,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows: Vec<AnyElement> = self
            .app_rows(kind, cx)
            .into_iter()
            .map(|entry| {
                let control = self.app_control(entry.kind, theme, lang, cx);
                row(&entry.label, &entry.detail, control, theme)
            })
            .collect();
        let base = card(rows, theme);
        match kind {
            PageKind::General => {
                // Whole-window appearance: rounded vs square corners applies
                // to every page and to the light/heavy stage alike, so it
                // lives on General instead of inside the stage section.
                let zh = lang == Language::Chinese;
                let label = if zh { "窗口圆角" } else { "Window Corners" };
                let detail = if zh {
                    "主窗口使用圆角还是直角"
                } else {
                    "Rounded or square corners for the main window"
                };
                let round = self.app.read(cx).settings.floating.window_round_corners;
                let corner_row = row(
                    label,
                    detail,
                    self.floating_switch("window-round-corners", round, theme, |s, next| s.window_round_corners = next),
                    theme,
                );
                // 插件集中存储目录：下载的样式包、舞台组件、Folia 社区样式与
                // WebView2 缓存统一放到此处；修改后立即切换并重扫。
                let pick_title = if zh { "选择插件集中存储目录" } else { "Choose Plugin Storage Folder" }.to_string();
                let storage_control = h_flex()
                    .gap(px(8.))
                    .items_center()
                    .flex_wrap()
                    .child(self.pb_input_control("pbPluginStorage", theme, 300.0))
                    .child(
                        Button::new("pb-plugin-storage-pick")
                            .label(SharedString::from(if zh { "选择文件夹…" } else { "Choose Folder…" }))
                            .ghost()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let Some(path) = jiyin_platform::pick_folder(&pick_title) else {
                                    return;
                                };
                                let app = this.app.clone();
                                let _ = app.update(cx, |view, cx| view.set_plugin_storage_dir(&path, cx));
                                if let Some(input) = this.pb_inputs.get("pbPluginStorage") {
                                    input.update(cx, |state, cx| state.set_value(path.clone(), window, cx));
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("pb-plugin-storage-open")
                            .label(SharedString::from(if zh { "打开目录" } else { "Open Folder" }))
                            .ghost()
                            .on_click(cx.listener(|_this, _, _, cx| {
                                let dir = crate::style_pack::install_dir();
                                let _ = std::fs::create_dir_all(&dir);
                                let _ = jiyin_platform::reveal(&dir);
                                cx.notify();
                            })),
                    )
                    .into_any_element();
                let storage_row = row(
                    if zh { "插件集中存储位置" } else { "Plugin Storage Location" },
                    if zh {
                        "下载的样式、舞台组件与缓存的存放目录；留空恢复默认"
                    } else {
                        "Folder for downloaded styles, stage components and caches"
                    },
                    storage_control,
                    theme,
                );
                v_flex()
                    .w_full()
                    .gap(px(14.))
                    .child(base)
                    .child(card(vec![corner_row, storage_row], theme))
                    .into_any_element()
            }
            PageKind::Playback => {
                // R4-1: three-level motion hierarchy note, kept above the
                // master-switch card. No group, row-height or control-rail
                // layout is changed; this is a single caption line.
                let motion_note = i18n::tr(
                    lang,
                    "Three levels: master switch -> shared frame rate / easing -> independent toggles for cover motion, Folia stage and lyric rhythm.",
                );
                v_flex()
                    .w_full()
                    .gap(px(14.))
                    .child(
                        div()
                            .px(px(16.))
                            .text_size(px(12.))
                            .text_color(theme.muted_foreground)
                            .child(motion_note.to_string()),
                    )
                    .child(base)
                    .child(self.playback_background_panel(theme, lang, cx))
                    .into_any_element()
            }
            PageKind::Advanced => {
                let fog_on = self.app.read(cx).settings.fog_backdrop;
                let overlay = self.app.read(cx).settings.fog_overlay_cover;
                if !fog_on {
                    return base;
                }
                let t = |en: &str, zh: &str| -> String {
                    if lang == Language::Chinese { zh.to_string() } else { en.to_string() }
                };
                let mut btns: Vec<AnyElement> = Vec::new();
                for (mode, en, zh) in [
                    (true, "Overlay on Cover Backdrop", "叠加在封面背景上"),
                    (false, "Replace Cover Backdrop", "覆盖 / 替换封面背景"),
                ] {
                    let selected = overlay == mode;
                    let app = self.app.clone();
                    btns.push(
                        Button::new(SharedString::from(if mode { "fog-overlay" } else { "fog-replace" }))
                            .label(SharedString::from(t(en, zh)))
                            .when(selected, |b| b.primary())
                            .when(!selected, |b| b.ghost())
                            .on_click(cx.listener(move |_, _, _, cx| {
                                let _ = app.update(cx, |view, cx| {
                                    view.settings.fog_overlay_cover = mode;
                                    view.settings.save();
                                    cx.notify();
                                });
                            }))
                            .into_any_element(),
                    );
                }
                let fog_row = row(
                    &t("Fog Backdrop Composition", "烟雾 / 烟花背景叠加方式"),
                    &t(
                        "Keep the normal backdrop underneath, or use the fog alone",
                        "保留下方正常背景，或只显示烟雾背景",
                    ),
                    h_flex().flex_wrap().gap(px(6.)).items_center().children(btns).into_any_element(),
                    theme,
                );
                v_flex().w_full().gap(px(14.)).child(base).child(card(vec![fog_row], theme)).into_any_element()
            }
            _ => base,
        }
    }
    /// The control for one of the app's own settings.
    pub(in crate::settings_window) fn app_control(
        &self,
        kind: AppSettingKind,
        theme: &Theme,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (
            appearance,
            language,
            player_style,
            quality,
            hot,
            normalize,
            cache,
            used,
            smoke,
            fog,
            grow,
            update_checks,
            update_downloads,
            checking_updates,
            agents_on,
            cover_scale,
            github_mirror,
            preload_next,
            preload_prev,
            skip_unplayable,
            smart_transition,
            transition_seconds,
            transition_curve,
            play_cache_limit,
            ui_font,
            lyrics_font,
            stage_font,
            ui_weight,
            lyrics_weight,
            stage_weight,
            animations,
            animation_fps,
            animation_curve,
        ) = {
            let app = self.app.read(cx);
            (
                app.settings.appearance,
                app.settings.language,
                app.settings.player_style,
                app.settings.quality,
                app.settings.hot_comments,
                app.settings.normalize,
                app.settings.cache_mb,
                app.cache_used.unwrap_or(0) > 0,
                app.settings.smoke,
                app.settings.fog_backdrop,
                app.settings.grow_from_cover,
                app.settings.update_checks,
                app.settings.update_downloads,
                matches!(app.update_state, crate::updates::UpdateState::Checking),
                app.settings.agents,
                app.settings.cover_scale,
                app.settings.github_mirror.clone(),
                app.settings.preload_next,
                app.settings.preload_prev,
                app.settings.skip_unplayable,
                app.settings.smart_transition,
                app.settings.transition_seconds,
                app.settings.transition_curve.clone(),
                app.settings.play_cache_limit,
                app.settings.ui_font.clone(),
                app.settings.lyrics_font.clone(),
                app.settings.stage_font.clone(),
                app.settings.ui_font_weight,
                app.settings.lyrics_font_weight,
                app.settings.stage_font_weight,
                app.settings.animations,
                app.settings.animation_fps,
                app.settings.animation_curve.clone(),
            )
        };
        match kind {
            AppSettingKind::Appearance => {
                self.appearance_control(theme, lang, appearance, cx)
            }
            AppSettingKind::Language => self.language_control(theme, lang, language, cx),
            AppSettingKind::UiFont => {
                self.font_family_control("ui", ui_font, lang, theme, cx)
            }
            AppSettingKind::LyricsFont => {
                self.font_family_control("lyrics", lyrics_font, lang, theme, cx)
            }
            AppSettingKind::StageFont => {
                self.font_family_control("stage", stage_font, lang, theme, cx)
            }
            AppSettingKind::UiWeight => self.weight_control("ui", ui_weight, cx),
            AppSettingKind::LyricsWeight => self.weight_control("lyrics", lyrics_weight, cx),
            AppSettingKind::StageWeight => self.weight_control("stage", stage_weight, cx),
            AppSettingKind::PlayerStyle => {
                let choices: Vec<AnyElement> = PlayerStyle::ALL
                    .into_iter()
                    .map(|choice| {
                        let selected = player_style == choice;
                        let app = self.app.clone();
                        Button::new(SharedString::from(format!(
                            "settings-player-style-{}",
                            choice.name()
                        )))
                        .label(i18n::tr(lang, choice.name()))
                        .when(selected, |button| button.primary())
                        .when(!selected, |button| button.ghost())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            app.update(cx, |view, cx| view.set_player_style(choice, cx));
                        }))
                        .into_any_element()
                    })
                    .collect();
                h_flex().gap(px(8.)).children(choices).into_any_element()
            }
            AppSettingKind::GithubMirror => {
                let auto = github_mirror.is_empty();
                let direct = github_mirror == "direct";
                let custom = !auto && !direct;
                let mode_button = |id: &'static str, label: String, selected: bool, want: String| {
                    let app = self.app.clone();
                    let input = self.mirror_input.clone();
                    Button::new(id)
                        .label(label)
                        .when(selected, |button| button.primary())
                        .when(!selected, |button| button.ghost())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.mirror_custom_open = false;
                            app.update(cx, |view, cx| view.set_github_mirror(want.clone(), cx));
                            if want.is_empty() || want == "direct" {
                                input.update(cx, |state, cx| state.set_value("", window, cx));
                            }
                            cx.notify();
                        }))
                        .into_any_element()
                };
                let custom_input = self.mirror_input.clone();
                let mut row = h_flex().gap(px(8.)).items_center().child(mode_button(
                    "settings-mirror-auto",
                    i18n::tr(lang, "Auto").to_string(),
                    auto,
                    String::new(),
                ));
                row = row.child(mode_button(
                    "settings-mirror-direct",
                    i18n::tr(lang, "Direct").to_string(),
                    direct,
                    "direct".to_string(),
                ));
                if self.mirror_custom_open {
                    row = row.child(
                        div()
                            .w(px(150.))
                            .child(flat_field(
                                Input::new(&self.mirror_input)
                                    .w_full()
                                    .text_size(px(13.)),
                                theme,
                            )),
                    );
                } else {
                    row = row.child(
                        Button::new("settings-mirror-custom")
                            .label(i18n::tr(lang, "Custom"))
                            .when(custom, |button| button.primary())
                            .when(!custom, |button| button.ghost())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.mirror_custom_open = true;
                                let current =
                                    this.app.read(cx).settings.github_mirror.clone();
                                let shown = if current.is_empty() || current == "direct" {
                                    String::new()
                                } else {
                                    current
                                };
                                custom_input.update(cx, |state, cx| {
                                    state.set_value(shown, window, cx);
                                    state.focus(window, cx);
                                });
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                row.into_any_element()
            }
            AppSettingKind::Quality => {
                let choices: Vec<AnyElement> = Quality::ALL
                    .into_iter()
                    .map(|choice| {
                        let selected = quality == choice;
                        let app = self.app.clone();
                        Button::new(SharedString::from(format!(
                            "settings-quality-{}",
                            choice.level()
                        )))
                        .label(i18n::tr(lang, choice.name()))
                        .when(selected, |button| button.primary())
                        .when(!selected, |button| button.ghost())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            app.update(cx, |view, cx| view.set_quality(choice, cx));
                        }))
                        .into_any_element()
                    })
                    .collect();
                h_flex().gap(px(8.)).children(choices).into_any_element()
            }
            AppSettingKind::HotComments => native_switch(
                "settings-hot-comments".into(),
                hot,
                false,
                theme,
                self.app.clone(),
                |view, next, cx| view.set_hot_comments(next, cx),
            ),
            AppSettingKind::Normalize => native_switch(
                "settings-normalize".into(),
                normalize,
                false,
                theme,
                self.app.clone(),
                |view, next, cx| view.set_normalize(next, cx),
            ),
            AppSettingKind::Cache => {
                let mode = if play_cache_limit > 0 {
                    if cache >= CACHE_UNLIMITED_MB {
                        "played"
                    } else {
                        "both"
                    }
                } else {
                    "capacity"
                };
                let mode_button = |id: &'static str,
                                   key: &'static str,
                                   label: &'static str|
                 -> AnyElement {
                    let app = self.app.clone();
                    let selected = mode == key;
                    Button::new(id)
                        .label(i18n::tr(lang, label))
                        .when(selected, |button| button.primary())
                        .when(!selected, |button| button.ghost())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.cache_size_custom_open = false;
                            this.cache_count_custom_open = false;
                            app.update(cx, |view, cx| view.set_cache_mode(key, cx));
                            cx.notify();
                        }))
                        .into_any_element()
                };
                let mut col = v_flex().gap(px(6.)).items_end().child(
                    h_flex()
                        .gap(px(6.))
                        .items_center()
                        .child(mode_button(
                            "settings-cache-mode-capacity",
                            "capacity",
                            "Capacity",
                        ))
                        .child(mode_button(
                            "settings-cache-mode-played",
                            "played",
                            "Most Played",
                        ))
                        .child(mode_button("settings-cache-mode-both", "both", "Both")),
                );
                if mode != "played" {
                    let mut choices: Vec<AnyElement> = Vec::new();
                    for preset in [1024u64, 2048, 5120, 10240] {
                        let selected = cache == preset && !self.cache_size_custom_open;
                        let app = self.app.clone();
                        let input = self.cache_size_input.clone();
                        choices.push(
                            Button::new(SharedString::from(format!(
                                "settings-cache-{preset}"
                            )))
                            .label(i18n::tr(lang, match preset {
                                1024 => "1 GB",
                                2048 => "2 GB",
                                5120 => "5 GB",
                                _ => "10 GB",
                            }))
                            .when(selected, |button| button.primary())
                            .when(!selected, |button| button.ghost())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.cache_size_custom_open = false;
                                app.update(cx, |view, cx| view.set_cache_limit(preset, cx));
                                input.update(cx, |state, cx| {
                                    state.set_value(cache_gb_text(preset), window, cx)
                                });
                                cx.notify();
                            }))
                            .into_any_element(),
                        );
                    }
                    if self.cache_size_custom_open {
                        let field = div().w(px(70.)).child(flat_field(
                            Input::new(&self.cache_size_input).w_full().text_size(px(13.)),
                            theme,
                        ));
                        choices.push(
                            h_flex()
                                .gap(px(4.))
                                .items_center()
                                .child(field)
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme.muted_foreground)
                                        .child("GB"),
                                )
                                .into_any_element(),
                        );
                    } else {
                        let custom = cache > 0
                            && cache < CACHE_UNLIMITED_MB
                            && !matches!(cache, 1024 | 2048 | 5120 | 10240);
                        let input = self.cache_size_input.clone();
                        let label = if custom {
                            cache_size_text(cache)
                        } else {
                            i18n::tr(lang, "Custom").to_string()
                        };
                        choices.push(
                            Button::new("settings-cache-size-custom")
                                .label(label)
                                .when(custom, |button| button.primary())
                                .when(!custom, |button| button.ghost())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.cache_size_custom_open = true;
                                    let current =
                                        this.app.read(cx).settings.cache_mb;
                                    let shown = if current == 0
                                        || current >= CACHE_UNLIMITED_MB
                                    {
                                        2048
                                    } else {
                                        current
                                    };
                                    input.update(cx, |state, cx| {
                                        state.set_value(cache_gb_text(shown), window, cx);
                                        state.focus(window, cx);
                                    });
                                    cx.notify();
                                }))
                                .into_any_element(),
                        );
                    }
                    col = col.child(
                        v_flex()
                            .gap(px(3.))
                            .items_end()
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(theme.muted_foreground)
                                    .child(i18n::tr(lang, "Capacity")),
                            )
                            .child(
                                h_flex()
                                    .gap(px(4.))
                                    .items_center()
                                    .children(choices),
                            ),
                    );
                }
                if mode != "capacity" {
                    let mut choices: Vec<AnyElement> = Vec::new();
                    for preset in [20u32, 30, 50, 100] {
                        let selected =
                            play_cache_limit == preset && !self.cache_count_custom_open;
                        let app = self.app.clone();
                        let input = self.cache_count_input.clone();
                        choices.push(
                            Button::new(SharedString::from(format!(
                                "settings-play-cache-{preset}"
                            )))
                            .label(preset.to_string())
                            .when(selected, |button| button.primary())
                            .when(!selected, |button| button.ghost())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.cache_count_custom_open = false;
                                app.update(cx, |view, cx| {
                                    view.set_play_cache_limit(preset, cx)
                                });
                                input.update(cx, |state, cx| {
                                    state.set_value(preset.to_string(), window, cx)
                                });
                                cx.notify();
                            }))
                            .into_any_element(),
                        );
                    }
                    if self.cache_count_custom_open {
                        let field = div().w(px(70.)).child(flat_field(
                            Input::new(&self.cache_count_input).w_full().text_size(px(13.)),
                            theme,
                        ));
                        choices.push(
                            h_flex()
                                .gap(px(4.))
                                .items_center()
                                .child(field)
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme.muted_foreground)
                                        .child(i18n::tr(lang, "Songs")),
                                )
                                .into_any_element(),
                        );
                    } else {
                        let custom = play_cache_limit > 0
                            && !matches!(play_cache_limit, 20 | 30 | 50 | 100);
                        let input = self.cache_count_input.clone();
                        let label = if custom {
                            play_cache_limit.to_string()
                        } else {
                            i18n::tr(lang, "Custom").to_string()
                        };
                        choices.push(
                            Button::new("settings-cache-count-custom")
                                .label(label)
                                .when(custom, |button| button.primary())
                                .when(!custom, |button| button.ghost())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.cache_count_custom_open = true;
                                    let current =
                                        this.app.read(cx).settings.play_cache_limit.max(1);
                                    input.update(cx, |state, cx| {
                                        state.set_value(current.to_string(), window, cx);
                                        state.focus(window, cx);
                                    });
                                    cx.notify();
                                }))
                                .into_any_element(),
                        );
                    }
                    col = col.child(
                        v_flex()
                            .gap(px(3.))
                            .items_end()
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(theme.muted_foreground)
                                    .child(i18n::tr(lang, "Most Played")),
                            )
                            .child(
                                h_flex()
                                    .gap(px(4.))
                                    .items_center()
                                    .children(choices),
                            ),
                    );
                }
                col.into_any_element()
            }
            AppSettingKind::ClearCache => {
                let app = self.app.clone();
                Button::new("settings-clear-cache")
                    .label(i18n::tr(lang, "Clear"))
                    .ghost()
                    .disabled(!used)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        app.update(cx, |view, cx| view.clear_cache(cx));
                    }))
                    .into_any_element()
            }
            AppSettingKind::CoverScale => {
                let mut choices: Vec<AnyElement> = Vec::new();
                for preset in [100u32, 80, 50, 30] {
                    let selected = cover_scale == preset && !self.cover_custom_open;
                    let app = self.app.clone();
                    let input = self.cover_input.clone();
                    choices.push(
                        Button::new(SharedString::from(format!("settings-cover-{preset}")))
                            .label(format!("{preset}%"))
                            .when(selected, |button| button.primary())
                            .when(!selected, |button| button.ghost())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.cover_custom_open = false;
                                app.update(cx, |view, cx| view.set_cover_scale(preset, cx));
                                input.update(cx, |state, cx| {
                                    state.set_value(preset.to_string(), window, cx)
                                });
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                if self.cover_custom_open {
                    let field = div().w(px(70.)).child(flat_field(
                        Input::new(&self.cover_input).w_full().text_size(px(13.)),
                        theme,
                    ));
                    choices.push(
                        h_flex()
                            .gap(px(4.))
                            .items_center()
                            .child(field)
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(theme.muted_foreground)
                                    .child("%"),
                            )
                            .into_any_element(),
                    );
                } else {
                    let custom = !matches!(cover_scale, 100 | 80 | 50 | 30);
                    let input = self.cover_input.clone();
                    let current = if custom {
                        format!("{cover_scale}%")
                    } else {
                        i18n::tr(lang, "Custom").to_string()
                    };
                    choices.push(
                        Button::new("settings-cover-custom")
                            .label(current)
                            .when(custom, |button| button.primary())
                            .when(!custom, |button| button.ghost())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.cover_custom_open = true;
                                let percent =
                                    this.app.read(cx).settings.cover_scale.to_string();
                                input.update(cx, |state, cx| {
                                    state.set_value(percent, window, cx);
                                    state.focus(window, cx);
                                });
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .children(choices)
                    .into_any_element()
            }
            AppSettingKind::Preload => {
                let mini = |label: &'static str, control: AnyElement, theme: &Theme| {
                    h_flex()
                        .gap(px(6.))
                        .items_center()
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(theme.muted_foreground)
                                .child(i18n::tr(lang, label)),
                        )
                        .child(control)
                        .into_any_element()
                };
                h_flex()
                    .gap(px(12.))
                    .items_center()
                    .child(mini(
                        "Next",
                        native_switch(
                            "settings-preload-next".into(),
                            preload_next,
                            false,
                            theme,
                            self.app.clone(),
                            |view, next, cx| view.set_preload_next(next, cx),
                        ),
                        theme,
                    ))
                    .child(mini(
                        "Previous",
                        native_switch(
                            "settings-preload-prev".into(),
                            preload_prev,
                            false,
                            theme,
                            self.app.clone(),
                            |view, next, cx| view.set_preload_prev(next, cx),
                        ),
                        theme,
                    ))
                    .into_any_element()
            }
            AppSettingKind::SkipUnplayable => native_switch(
                "settings-skip-unplayable".into(),
                skip_unplayable,
                false,
                theme,
                self.app.clone(),
                |view, next, cx| view.set_skip_unplayable(next, cx),
            ),
            AppSettingKind::SmartTransition => native_switch(
                "settings-smart-transition".into(),
                smart_transition,
                false,
                theme,
                self.app.clone(),
                |view, next, cx| view.set_smart_transition(next, cx),
            ),
            AppSettingKind::Animations => native_switch(
                "settings-animations".into(),
                animations,
                false,
                theme,
                self.app.clone(),
                |view, next, cx| view.set_animations(next, cx),
            ),
            AppSettingKind::AnimationFps => {
                let active_rate: Vec<AnyElement> = ANIMATION_FPS_CHOICES
                    .iter()
                    .map(|&fps| {
                        let selected = animation_fps == fps;
                        let app = self.app.clone();
                        Button::new(SharedString::from(format!("settings-anim-fps-{fps}")))
                            .label(fps.to_string())
                            .when(selected, |button| button.primary())
                            .when(!selected, |button| button.ghost())
                            .disabled(!animations)
                            .on_click(cx.listener(move |_, _, _, cx| {
                                app.update(cx, |view, cx| view.set_animation_fps(fps, cx));
                            }))
                            .into_any_element()
                    })
                    .collect();
                h_flex()
                    .gap(px(6.))
                    .items_center()
                    .children(active_rate)
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(theme.muted_foreground)
                            .child("fps"),
                    )
                    .into_any_element()
            }
            AppSettingKind::AnimationCurve => {
                let choices: Vec<AnyElement> = ANIMATION_CURVES
                    .iter()
                    .map(|&curve| {
                        let selected = animation_curve == curve;
                        let app = self.app.clone();
                        let label = match curve {
                            "linear" => i18n::tr(lang, "Linear"),
                            "quick" => i18n::tr(lang, "Quick"),
                            "spring" => i18n::tr(lang, "Spring"),
                            _ => i18n::tr(lang, "Smooth"),
                        };
                        Button::new(SharedString::from(format!(
                            "settings-anim-curve-{curve}"
                        )))
                        .label(label)
                        .when(selected, |button| button.primary())
                        .when(!selected, |button| button.ghost())
                        .disabled(!animations)
                        .on_click(cx.listener(move |_, _, _, cx| {
                            app.update(cx, |view, cx| view.set_animation_curve(curve, cx));
                        }))
                        .into_any_element()
                    })
                    .collect();
                h_flex().gap(px(6.)).children(choices).into_any_element()
            }
            AppSettingKind::TransitionSeconds => {
                let choices: Vec<AnyElement> = [2.0f32, 3.0, 4.0, 6.0, 8.0]
                    .into_iter()
                    .map(|seconds| {
                        let selected = (transition_seconds - seconds).abs() < 0.01;
                        let app = self.app.clone();
                        Button::new(SharedString::from(format!(
                            "settings-transition-{}",
                            seconds as u32
                        )))
                        .label(format!("{}s", seconds as u32))
                        .when(selected, |button| button.primary())
                        .when(!selected, |button| button.ghost())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            app.update(cx, |view, cx| view.set_transition_seconds(seconds, cx));
                        }))
                        .into_any_element()
                    })
                    .collect();
                h_flex().gap(px(8.)).children(choices).into_any_element()
            }
            AppSettingKind::TransitionCurve => {
                let choices: Vec<AnyElement> = ["smooth", "linear", "quick"]
                    .into_iter()
                    .map(|curve| {
                        let selected = transition_curve == curve;
                        let app = self.app.clone();
                        let label = match curve {
                            "linear" => i18n::tr(lang, "Linear"),
                            "quick" => i18n::tr(lang, "Quick"),
                            _ => i18n::tr(lang, "Smooth"),
                        };
                        Button::new(SharedString::from(format!("settings-curve-{curve}")))
                            .label(label)
                            .when(selected, |button| button.primary())
                            .when(!selected, |button| button.ghost())
                            .on_click(cx.listener(move |_, _, _, cx| {
                                app.update(cx, |view, cx| {
                                    view.set_transition_curve(curve, cx)
                                });
                            }))
                            .into_any_element()
                    })
                    .collect();
                h_flex().gap(px(8.)).children(choices).into_any_element()
            }
            AppSettingKind::Smoke => native_switch(
                "settings-smoke".into(),
                smoke,
                false,
                theme,
                self.app.clone(),
                |view, next, cx| view.set_smoke(next, cx),
            ),
            AppSettingKind::FogBackdrop => native_switch(
                "settings-fog-backdrop".into(),
                fog,
                false,
                theme,
                self.app.clone(),
                |view, next, cx| view.set_fog_backdrop(next, cx),
            ),
            AppSettingKind::GrowFromCover => native_switch(
                "settings-grow-from-cover".into(),
                grow,
                false,
                theme,
                self.app.clone(),
                |view, next, cx| view.set_grow_from_cover(next, cx),
            ),
            AppSettingKind::UpdateChecks => native_switch(
                "settings-update-checks".into(),
                update_checks,
                false,
                theme,
                self.app.clone(),
                |view, next, cx| view.set_update_checks(next, cx),
            ),
            AppSettingKind::UpdateDownloads => native_switch(
                "settings-update-downloads".into(),
                update_downloads,
                !update_checks,
                theme,
                self.app.clone(),
                |view, next, cx| view.set_update_downloads(next, cx),
            ),
            AppSettingKind::Agents => native_switch(
                "settings-agents".into(),
                agents_on,
                false,
                theme,
                self.app.clone(),
                |view, next, cx| view.set_agents(next, cx),
            ),
            AppSettingKind::Scrollbar => native_switch(
                "settings-always-show-scrollbars".into(),
                self.app.read(cx).settings.always_show_scrollbar,
                false,
                theme,
                self.app.clone(),
                |view, next, cx| {
                    view.settings.always_show_scrollbar = next;
                    view.settings.save();
                    cx.notify();
                },
            ),
            AppSettingKind::UpdateVersion => {
                let (available, downloading, ready, release_url, retry) = {
                    let app = self.app.read(cx);
                    match &app.update_state {
                        crate::updates::UpdateState::Available(release) => (
                            release.installer.is_some(),
                            false,
                            false,
                            release.url.clone(),
                            false,
                        ),
                        crate::updates::UpdateState::Downloading(_) => {
                            (false, true, false, String::new(), false)
                        }
                        crate::updates::UpdateState::Ready(_, _) => {
                            (false, false, true, String::new(), false)
                        }
                        crate::updates::UpdateState::DownloadFailed(release, _) => {
                            (release.installer.is_some(), false, false, release.url.clone(), true)
                        }
                        _ => (false, false, false, String::new(), false),
                    }
                };
                let check_app = self.app.clone();
                let download_app = self.app.clone();
                let install_app = self.app.clone();
                h_flex()
                    .gap(px(8.))
                    .when(downloading, |row| {
                        row.child(
                            Button::new("settings-update-busy")
                                .label(i18n::tr(lang, "Downloading…"))
                                .ghost()
                                .disabled(true),
                        )
                    })
                    .when(!downloading, |row| {
                        row.child(
                            Button::new("settings-check-updates")
                                .label(i18n::tr(lang, "Check for Updates"))
                                .ghost()
                                .disabled(checking_updates)
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    check_app.update(cx, |view, cx| {
                                        view.check_updates(true, cx)
                                    });
                                })),
                        )
                    })
                    .when(available || retry, |row| {
                        row.child(
                            Button::new("settings-download-update")
                                .label(i18n::tr(lang, "Download Update"))
                                .primary()
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    download_app.update(cx, |view, cx| {
                                        view.download_update_now(cx)
                                    });
                                })),
                        )
                    })
                    .when(ready, |row| {
                        row.child(
                            Button::new("settings-install-update")
                                .label(i18n::tr(lang, "Install Update"))
                                .primary()
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    install_app.update(cx, |view, cx| view.install_update(cx));
                                })),
                        )
                    })
                    .when(!available && !downloading && !ready && !release_url.is_empty(), |row| {
                        row.child(
                            Button::new("settings-release-page")
                                .label(i18n::tr(lang, "Open Release Page"))
                                .ghost()
                                .on_click(cx.listener(move |_, _, _, _| {
                                    let _ = jiyin_platform::open_url(&release_url);
                                })),
                        )
                    })
                    .into_any_element()
            }
        }
    }
    /// The choices of how the app looks.
    pub(in crate::settings_window) fn appearance_control(
        &self,
        _theme: &Theme,
        lang: Language,
        appearance: Appearance,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        h_flex()
            .gap(px(8.))
            .children(
                Appearance::ALL.map(|choice| self.appearance_button(choice, lang, appearance, cx)),
            )
            .into_any_element()
    }
    /// The choices of what the app speaks.
    pub(in crate::settings_window) fn language_control(
        &self,
        _theme: &Theme,
        lang: Language,
        current: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        h_flex()
            .gap(px(8.))
            .children(
                Language::ALL.map(|choice| self.language_button(choice, lang, current, cx)),
            )
            .into_any_element()
    }
    /// Whether a search, lower case, finds any of the texts, as `settingsMatch`
    /// in `ui_settings.go` answers.
    pub(in crate::settings_window) fn matches(query: &str, texts: &[&str]) -> bool {
        texts
            .iter()
            .any(|text| text.to_lowercase().contains(query))
    }
    /// Every setting the search finds, across all the pages, grouped under the
    /// name of its page, as `settingsGroup` in `ui_settings.go` draws them.
    pub(in crate::settings_window) fn results(
        &self,
        pages: &[Page],
        query: &str,
        theme: &Theme,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut groups: Vec<AnyElement> = Vec::new();
        // The app's own pages, each searched as a whole when its name matches,
        // as `settingsGroup` in `ui_settings.go` draws them.
        for kind in [
            PageKind::General,
            PageKind::Playback,
            PageKind::Network,
            PageKind::Advanced,
            PageKind::About,
        ] {
            let title = Self::page_title(kind, lang);
            let all = Self::matches(query, &[title.as_str()]);
            // The coding agents switch is drawn by `agents_page` inside the
            // Advanced group rather than by `app_rows`, so add it to the
            // search index here to keep it findable.
            let mut entries = self.app_rows(kind, cx);
            if kind == PageKind::Advanced {
                entries.push(AppRow {
                    kind: AppSettingKind::Agents,
                    label: i18n::tr(lang, "Let Coding Agents Play Music").to_string(),
                    detail: i18n::tr(lang, "Let coding agents play and queue music over MCP")
                        .to_string(),
                });
            }
            let rows: Vec<AnyElement> = entries
                .into_iter()
                .filter(|entry| {
                    all || Self::matches(query, &[entry.label.as_str(), entry.detail.as_str()])
                })
                .map(|entry| {
                    let control = self.app_control(entry.kind, theme, lang, cx);
                    row(&entry.label, &entry.detail, control, theme)
                })
                .collect();
            if !rows.is_empty() {
                groups.push(group(&title, card(rows, theme), theme));
            }
        }
        // The read-only Shortcuts page also takes part in search.
        {
            let shortcut_title = Self::page_title(PageKind::Shortcuts, lang);
            let all_shortcut = Self::matches(query, &[shortcut_title.as_str()]);
            let shortcut_rows: Vec<AnyElement> = shortcuts_entries(lang)
                .into_iter()
                .filter(|e| {
                    all_shortcut || Self::matches(query, &[
                        e.label.as_str(),
                        e.description.as_str(),
                        e.keys.as_str(),
                    ])
                })
                .map(|e| {
                    let badge = div()
                        .flex_shrink_0()
                        .text_size(px(12.))
                        .text_color(theme.muted_foreground)
                        .child(e.keys)
                        .into_any_element();
                    row(&e.label, &e.description, badge, theme)
                })
                .collect();
            if !shortcut_rows.is_empty() {
                groups.push(group(&shortcut_title, card(shortcut_rows, theme), theme));
            }
        }
        for item in pages.iter() {
            let PageKind::Source(index) = item.kind else {
                continue;
            };
            let all = Self::matches(query, &[item.title.as_str()]);
            let mut rows: Vec<AnyElement> = Vec::new();
            for data in &item.rows {
                let mut detail = data.setting.help.clone().unwrap_or_default();
                if let Some(link) = &data.setting.link {
                    if !detail.is_empty() {
                        detail.push_str(" · ");
                    }
                    detail.push_str(link);
                }
                if all
                    || Self::matches(
                        query,
                        &[
                            data.setting.label.as_str(),
                            detail.as_str(),
                            data.setting.key.as_str(),
                        ],
                    )
                {
                    rows.push(self.source_row(index, data, theme, lang, cx));
                }
            }
            if !rows.is_empty() {
                groups.push(group(&item.title, card(rows, theme), theme));
            }
        }
        if groups.is_empty() {
            return div()
                .mt(px(8.))
                .mx(px(4.))
                .text_size(px(13.5))
                .text_color(theme.muted_foreground)
                .child(i18n::tr(lang, "No settings found"))
                .into_any_element();
        }
        v_flex().w_full().gap(px(8.)).children(groups).into_any_element()
    }
    /// One appearance, to take or to see is already taken.
    pub(in crate::settings_window) fn appearance_button(
        &self,
        appearance: Appearance,
        lang: Language,
        current: Appearance,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let app = self.app.clone();
        Button::new(SharedString::from(format!(
            "settings-appearance-{}",
            appearance.name()
        )))
        .label(i18n::tr(lang, appearance.name()))
        .when(current == appearance, |button| button.primary())
        .when(current != appearance, |button| button.ghost())
        .on_click(cx.listener(move |_, _, window, cx| {
            app.update(cx, |view, cx| {
                view.set_appearance(appearance, window, cx)
            });
        }))
        .into_any_element()
    }
    /// One language, to take or to see is already taken.
    pub(in crate::settings_window) fn language_button(
        &self,
        language: Language,
        lang: Language,
        current: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let app = self.app.clone();
        Button::new(SharedString::from(format!(
            "settings-language-{}",
            language.name(Language::English)
        )))
        .label(language.name(lang))
        .when(current == language, |button| button.primary())
        .when(current != language, |button| button.ghost())
        .on_click(cx.listener(move |_, _, window, cx| {
            app.update(cx, |view, cx| view.set_language(language, window, cx));
        }))
        .into_any_element()
    }
    /// A source's settings, under the source's name in the list.
    pub(in crate::settings_window) fn source_page(
        &self,
        item: &Page,
        theme: &Theme,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let PageKind::Source(index) = item.kind else {
            return div().into_any_element();
        };
        let rows: Vec<AnyElement> = item
            .rows
            .iter()
            .map(|data| self.source_row(index, data, theme, lang, cx))
            .collect();
        card(rows, theme)
    }
    /// One of a source's settings, as the page draws it.
    pub(in crate::settings_window) fn source_row(
        &self,
        index: usize,
        data: &RowData,
        theme: &Theme,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let setting = &data.setting;
        let (kind, edit) = {
            let app = self.app.read(cx);
            (
                crate::settings::setting_control(setting, &data.value),
                app.setting_edit(index, &setting.key),
            )
        };
        let inner = match kind {
            SettingControl::Boolean => {
                self.boolean_control(index, setting, &edit, theme, lang, cx)
            }
            SettingControl::Select => self.select_control(index, setting, &edit, lang, cx),
            SettingControl::Password | SettingControl::Text => match &data.input {
                Some(input) => div()
                    .w(px(260.))
                    .child(flat_field(Input::new(input).w_full(), theme))
                    .into_any_element(),
                None => div().into_any_element(),
            },
        };
        // A password is kept by its buttons, and any typed setting that failed
        // to save offers to try again or put it back.
        let control = if kind == SettingControl::Password
            || (kind != SettingControl::Text && edit.failed)
        {
            v_flex()
                .items_end()
                .gap(px(6.))
                .child(inner)
                .child(self.typed_actions(index, setting, &edit, lang, cx))
                .into_any_element()
        } else {
            inner
        };
        let mut detail = setting.help.clone().unwrap_or_default();
        if let Some(link) = &setting.link {
            if !detail.is_empty() {
                detail.push_str(" · ");
            }
            detail.push_str(link);
        }
        row(&setting.label, &detail, control, theme)
    }
    /// Save changes and Discard changes for a typed setting: both wait while
    /// the value is saving or matches what the source holds, unless the last
    /// save failed.
    pub(in crate::settings_window) fn typed_actions(
        &self,
        index: usize,
        setting: &Setting,
        edit: &SettingEdit,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let disabled = edit.saving || (!edit.failed && edit.value == edit.source);
        let key = setting.key.clone();
        let save_key = key.clone();
        let save_app = self.app.clone();
        let discard_app = self.app.clone();
        h_flex()
            .gap(px(8.))
            .child(
                Button::new(SharedString::from(format!("setting-{index}-{key}-save")))
                    .label(i18n::tr(lang, "Save changes"))
                    .primary()
                    .disabled(disabled)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let key = save_key.clone();
                        save_app.update(cx, |view, cx| {
                            view.keep_typed_setting(index, &key, cx)
                        });
                    }))
                    .into_any_element(),
            )
            .child(
                Button::new(SharedString::from(format!(
                    "setting-{index}-{key}-discard"
                )))
                .label(i18n::tr(lang, "Discard changes"))
                .ghost()
                .disabled(disabled)
                .on_click(cx.listener(move |_, _, window, cx| {
                    let key = key.clone();
                    discard_app.update(cx, |view, cx| {
                        view.discard_typed_setting(index, &key, window, cx)
                    });
                }))
                .into_any_element(),
            )
            .into_any_element()
    }
    /// A setting that is on or off.
    pub(in crate::settings_window) fn boolean_control(
        &self,
        index: usize,
        setting: &Setting,
        edit: &SettingEdit,
        theme: &Theme,
        _lang: Language,
        _cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = setting.key.clone();
        let on = edit.value == "true";
        native_switch(
            SharedString::from(format!("setting-{index}-{key}")),
            on,
            edit.saving,
            theme,
            self.app.clone(),
            move |view, next, cx| {
                let value = if next { "true" } else { "false" };
                let key = key.clone();
                view.set_typed_setting(index, &key, value, cx);
            },
        )
    }
    /// A setting chosen from its options, each shown by its own label; an
    /// unlisted current value shows first as `Current value [x]`.
    pub(in crate::settings_window) fn select_control(
        &self,
        index: usize,
        setting: &Setting,
        edit: &SettingEdit,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = setting.key.clone();
        let options: Vec<AnyElement> =
            crate::settings::select_choices(setting, &edit.value, lang)
                .into_iter()
                .enumerate()
                .map(|(position, (value, label))| {
                    let selected = match &value {
                        Some(value) => value == &edit.value,
                        None => true,
                    };
                    let button = Button::new(SharedString::from(format!(
                        "setting-{index}-{key}-{position}"
                    )))
                    .label(label)
                    .disabled(edit.saving)
                    .when(selected, |button| button.primary())
                    .when(!selected, |button| button.ghost());
                    match value {
                        Some(value) => {
                            let key = key.clone();
                            let app = self.app.clone();
                            button
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    app.update(cx, |view, cx| {
                                        view.set_typed_setting(index, &key, &value, cx)
                                    });
                                }))
                                .into_any_element()
                        }
                        None => button.into_any_element(),
                    }
                })
                .collect();
        h_flex()
            .gap(px(4.))
            .flex_wrap()
            .children(options)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::prelude::v1::test;
    use super::{scroll_key, shortcut, shortcuts_entries, SettingsWindow, Shortcut};
    use crate::settings::Language;

    #[test]
    fn another_page_or_search_starts_the_settings_at_the_top() {
        assert_eq!(scroll_key(1, ""), scroll_key(1, ""));
        assert_ne!(scroll_key(1, ""), scroll_key(2, ""));
        assert_ne!(scroll_key(1, ""), scroll_key(1, "fog"));
        assert_ne!(scroll_key(1, "fog"), scroll_key(1, "smoke"));
    }

    #[test]
    fn a_search_finds_settings_by_any_of_their_texts() {
        assert!(SettingsWindow::matches(
            "language",
            &["Language", "The language the app speaks."]
        ));
        assert!(SettingsWindow::matches("app speaks", &["Language", "The language the app speaks."]));
        assert!(!SettingsWindow::matches("theme", &["Language", "The language the app speaks."]));
    }

    #[test]
    fn the_keyboard_finds_and_closes() {
        assert_eq!(shortcut("f", true, false), Some(Shortcut::FocusSearch));
        assert_eq!(shortcut("w", true, false), Some(Shortcut::Close));
        assert_eq!(shortcut("w", false, false), None);
        assert_eq!(shortcut("w", true, true), None);
        assert_eq!(shortcut("x", true, false), None);
        // Esc closes without a modifier, matching the main window panels.
        assert_eq!(shortcut("escape", false, false), Some(Shortcut::Close));
        assert_eq!(shortcut("escape", true, false), Some(Shortcut::Close));
        assert_eq!(shortcut("f", false, false), None);
    }

    #[test]
    fn shortcuts_entries_exist_and_are_bilingual() {
        let en = shortcuts_entries(Language::English);
        let zh = shortcuts_entries(Language::Chinese);
        assert_eq!(en.len(), zh.len());
        assert!(en.len() >= 10, "shortcut list must not be empty");
        for e in &en {
            assert!(!e.label.is_empty(), "English label missing");
            assert!(!e.description.is_empty(), "English description missing");
        }
        for e in &zh {
            assert!(!e.label.is_empty(), "Chinese label missing");
            assert!(!e.description.is_empty(), "Chinese description missing");
        }
        // The chord itself is language-neutral and identical in both.
        assert_eq!(
            en.iter().map(|e| e.keys.as_str()).collect::<Vec<_>>(),
            zh.iter().map(|e| e.keys.as_str()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn search_match_is_a_substring_of_the_entry_texts() {
        // A lower-case query matches an entry's title or description.
        assert!(SettingsWindow::matches(
            "language",
            &["Language", "The language the app speaks."]
        ));
        assert!(SettingsWindow::matches(
            "language the app",
            &["Language", "The language the app speaks."]
        ));
        // An entry with no match loses, and an unrelated query misses.
        assert!(!SettingsWindow::matches(
            "volume",
            &["Language", "The language the app speaks."]
        ));
        assert!(SettingsWindow::matches(
            "peaks",
            &["Smoke", "Trail smoke that peaks over the bar."]
        ));
        assert!(!SettingsWindow::matches("peaks", &["Smoke", "No smoke here."]));
    }

    #[test]
    fn shortcut_table_maps_modifiers_and_keys() {
        let cases: [(&str, bool, bool, Option<Shortcut>); 14] = [
            ("f", true, false, Some(Shortcut::FocusSearch)),
            ("w", true, false, Some(Shortcut::Close)),
            ("escape", false, false, Some(Shortcut::Close)),
            ("escape", true, false, Some(Shortcut::Close)),
            ("escape", false, true, None),
            ("escape", true, true, None),
            ("f", false, false, None),
            ("w", false, false, None),
            ("w", true, true, None),
            ("f", true, true, None),
            ("x", true, false, None),
            ("q", true, false, None),
            ("", true, false, None),
            ("backspace", true, false, None),
        ];
        for (key, secondary, alt, want) in cases {
            assert_eq!(
                shortcut(key, secondary, alt),
                want,
                "shortcut({key}, secondary={secondary}, alt={alt})"
            );
        }
    }

    #[test]
    fn scroll_key_follows_page_and_query() {
        assert_eq!(scroll_key(0, ""), scroll_key(0, ""));
        assert_ne!(scroll_key(0, ""), scroll_key(1, ""));
        assert_ne!(scroll_key(0, "fog"), scroll_key(0, "smoke"));
        // The same page and query always rebuild the same key.
        assert_eq!(scroll_key(3, "bar"), scroll_key(3, "bar"));
    }
}
