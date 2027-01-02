//! The views: what MyGo Music's `internal/app` draws, on GPUI Kit.
//!
//! M3 brings the window itself: the sidebar of sources and their navigation,
//! the page it opens with, and the player bar under it. M5 added the tray and
//! the system's Now Playing. M6 adds the look the listener chooses, and the
//! settings a source asks for, which is how a plugin is set up.

#![recursion_limit = "2048"]

mod app_view;
pub mod agents;
pub mod components;
pub mod tokens;
mod artwork;
mod bars;
mod detail;
mod disk_writer;
mod floating;
mod floating_art;
mod floating_params;
mod fonts;
mod home;
mod i18n;
mod lazy;
mod list_window;
mod now_playing;
mod page_cache;
mod player_bar;
mod plugins;
mod search;
mod scrollbar;
mod settings;
mod settings_page;
mod settings_window;
mod shortcuts;
mod sidebar;
mod skeleton;
mod song_menu;
mod sprites;
mod folia_embedded;
mod folia_stage;
mod folia_mods;
mod stage_effects;
mod style_pack;
mod updates;
pub use updates::take_pending_update;

pub use app_view::AppView;
pub use floating::startup_floating;
pub use app_view::save_session;
pub(crate) use app_view::{first_playable, PageData};
pub use settings::{Appearance, Language, Settings};

use gpui_kit::*;
use jiyin_core::SearchKind;

/// The name a station goes by while it plays: where it comes from, which one
/// it is and what it is called, as `radioName` in `ui_radio.go` writes it.
pub(crate) fn radio_name(source: &str, station: &str, label: &str) -> String {
    format!("{source}\0{station}\0{label}")
}

/// What `radio_name` wrote, split again: the source, the station and its
/// name.
pub(crate) fn radio_parts(name: &str) -> Option<(&str, &str, &str)> {
    let mut parts = name.splitn(3, '\0');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(source), Some(station), Some(label))
            if !source.is_empty() && !station.is_empty() =>
        {
            Some((source, station, label))
        }
        _ => None,
    }
}

/// What the tray menu says, in the language the settings ask for, as
/// `trayMenu` in `tray.go` names its items.
pub fn tray_labels(
    data_dir: &std::path::Path,
    system_language: &str,
) -> jiyin_platform::TrayLabels {
    let language = settings::Settings::load(data_dir)
        .language
        .resolved(system_language);
    let chinese = language == settings::Language::Chinese;
    let name = "红尘之音";
    jiyin_platform::TrayLabels {
        open: if chinese {
            format!("打开{name}")
        } else {
            format!("Open {name}")
        },
        play_pause: i18n::tr(language, "Play/Pause").to_string(),
        next: i18n::tr(language, "Next").to_string(),
        previous: i18n::tr(language, "Previous").to_string(),
        like: i18n::tr(language, "Like/Unlike").to_string(),
        settings: i18n::tr(language, "Settings…").to_string(),
        toggle_floating: i18n::tr(language, "Floating Lyrics").to_string(),
        check_updates: i18n::tr(language, "Check for Updates…").to_string(),
        quit: if chinese {
            format!("退出{name}")
        } else {
            format!("Quit {name}")
        },
    }
}

/// Names the file of `track` of type `ext` as its credits read, "Artists -
/// Title.ext", with what no file name may hold taken out, as `songFileName`
/// in `download.go` names it.
pub(crate) fn song_file_name(track: &jiyin_core::Track, ext: &str, lang: Language) -> String {
    let mut name = track.name.clone();
    let artists = track.artist_names();
    if !artists.is_empty() {
        name = format!("{artists} - {name}");
    }
    let mut cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    // Most systems take 255 bytes, with room left for the extension.
    while cleaned.len() > 200 {
        cleaned.pop();
    }
    // Windows drops a trailing dot or space, and a leading dot hides the file.
    let cleaned = cleaned.trim_matches(|c| c == '.' || c == ' ').to_string();
    let cleaned = if cleaned.is_empty() {
        i18n::tr(lang, "Song").to_string()
    } else {
        cleaned
    };
    let ext = if ext.is_empty() { "mp3" } else { ext };
    format!("{cleaned}.{ext}")
}

/// Tabular figures for times and counts, as `style.FontFeatures("tnum")` in
/// MyGo's views does, so digits keep their columns as they change.
pub(crate) fn tabular() -> FontFeatures {
    FontFeatures::new([(FontFeatureTag::expect_valid(*b"tnum"), 1)])
}

/// A song's time, as `m:ss` or `h:mm:ss`, rounded to the nearest second as
/// `clock` in `ui_kit.go` does.
pub(crate) fn clock(milliseconds: i64) -> String {
    let seconds = (milliseconds.max(0) + 500) / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, (seconds / 60) % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// Which page the content shows.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Route {
    /// The source's own front page.
    Home,
    /// One of the source's pages, by the name in a navigation item.
    Browse(String),
    /// The listener's liked songs.
    Liked,
    /// The albums the listener saved.
    SavedAlbums,
    /// The podcasts the listener subscribes to.
    Shows,
    /// The radio stations the source offers.
    Stations,
    /// One podcast, by its ID at the source.
    Show(String),
    /// An album, by its ID at the source.
    Album(String),
    /// An artist, by their ID at the source.
    Artist(String),
    /// A playlist, by its ID at the source.
    Playlist(String),
    /// What a source found for a query, of one kind.
    Search { query: String, kind: SearchKind },
    /// The listener's choices: how the app looks.
    Settings,
    /// The plugins installed, and the folders the local source looks in.
    Plugins,
}

/// The colors of the app, light and dark, from `ui_kit.go`.
///
/// 遗留调色板：存量调用方仍在使用；新代码请改用 [`SemanticColors`] 语义色单一真源。
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub background: u32,
    pub sidebar: u32,
    pub card: u32,
    pub text: u32,
    pub muted: u32,
    pub faint: u32,
    pub accent: u32,
    pub line: u32,
}

pub const LIGHT: Palette = Palette {
    background: 0xffffff,
    sidebar: 0xf6f6f7,
    card: 0xf2f2f4,
    text: 0x1c1c1e,
    muted: 0x6b6b70,
    faint: 0xa0a0a6,
    accent: 0xe8483f,
    line: 0xe6e6e9,
};

pub const DARK: Palette = Palette {
    background: 0x111113,
    sidebar: 0x17171a,
    card: 0x1e1e22,
    text: 0xf3f3f5,
    muted: 0x9a9aa2,
    faint: 0x62626a,
    accent: 0xff6b61,
    line: 0x2a2a2f,
};

// ---------------------------------------------------------------------------
// R3-2 语义色单一真源
// ---------------------------------------------------------------------------

/// 语义色（每个值是 0xRRGGBBAA 打包：R<<24 | G<<16 | B<<8 | A）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SemanticColors {
    /// 页面最底层背景。
    pub surface0: u32,
    /// 侧栏 / 次级面板背景。
    pub surface1: u32,
    /// 卡片背景。
    pub surface2: u32,
    /// 主要可读文字。
    pub text_primary: u32,
    /// 次要可读文字（≥ 4.5:1）。
    pub text_secondary: u32,
    /// 装饰性文字/占位（仅装饰，不可承载可读信息）。
    pub text_tertiary: u32,
    /// 分隔线 / 边框。
    pub border: u32,
    /// 悬停态。
    pub state_hover: u32,
    /// 按下态。
    pub state_pressed: u32,
    /// 选中态。
    pub state_selected: u32,
    /// 强调色填充（按钮底色等）。
    pub accent_fill: u32,
    /// 强调色文字（在浅色底上比填充色更深，保证可读）。
    pub accent_text: u32,
    /// 焦点环。
    pub focus_ring: u32,
}

/// 浅色主题语义色。
pub const LIGHT_SEMANTIC: SemanticColors = SemanticColors {
    surface0: rgb_opaque(0xFF, 0xFF, 0xFF),
    surface1: rgb_opaque(0xF6, 0xF6, 0xF7),
    surface2: rgb_opaque(0xF2, 0xF2, 0xF4),
    text_primary: pack_rgba(0x1C, 0x1C, 0x1E, 0xFF),
    text_secondary: pack_rgba(0x1C, 0x1C, 0x1E, 184),
    text_tertiary: pack_rgba(0x1C, 0x1C, 0x1E, 82),
    border: rgb_opaque(0xE6, 0xE6, 0xE9),
    state_hover: rgb_opaque(0xEC, 0xEC, 0xEF),
    state_pressed: rgb_opaque(0xE2, 0xE2, 0xE6),
    state_selected: rgb_opaque(0xFD, 0xEC, 0xE9),
    accent_fill: rgb_opaque(0xE8, 0x48, 0x3F),
    accent_text: rgb_opaque(0xBC, 0x2C, 0x24),
    focus_ring: rgb_opaque(0xE8, 0x48, 0x3F),
};

/// 深色主题语义色。
pub const DARK_SEMANTIC: SemanticColors = SemanticColors {
    surface0: rgb_opaque(0x11, 0x11, 0x13),
    surface1: rgb_opaque(0x17, 0x17, 0x1A),
    surface2: rgb_opaque(0x1E, 0x1E, 0x22),
    text_primary: pack_rgba(0xF3, 0xF3, 0xF5, 0xFF),
    text_secondary: pack_rgba(0xF3, 0xF3, 0xF5, 184),
    text_tertiary: pack_rgba(0xF3, 0xF3, 0xF5, 82),
    border: rgb_opaque(0x2A, 0x2A, 0x2F),
    state_hover: rgb_opaque(0x24, 0x24, 0x2A),
    state_pressed: rgb_opaque(0x2C, 0x2C, 0x33),
    state_selected: rgb_opaque(0x3A, 0x24, 0x22),
    accent_fill: rgb_opaque(0xFF, 0x6B, 0x61),
    accent_text: rgb_opaque(0xFF, 0x6B, 0x61),
    focus_ring: rgb_opaque(0xFF, 0x6B, 0x61),
};

/// 打包 0xRRGGBBAA。
pub const fn pack_rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    ((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | (a as u32)
}

/// 解包 0xRRGGBBAA 为 `(r, g, b, a)`。
pub const fn unpack_rgba(c: u32) -> (u8, u8, u8, u8) {
    (
        ((c >> 24) & 0xFF) as u8,
        ((c >> 16) & 0xFF) as u8,
        ((c >> 8) & 0xFF) as u8,
        (c & 0xFF) as u8,
    )
}

/// 不透明颜色打包（alpha = 255）。
pub const fn rgb_opaque(r: u8, g: u8, b: u8) -> u32 {
    pack_rgba(r, g, b, 0xFF)
}

/// 把 fg（可带 alpha）按 source-over 叠在不透明 bg_rgb 上，返回最终 `(r, g, b)`。
///
/// 每通道：`out = (fg * a + bg * (255 - a) + 127) / 255`，四舍五入。
pub fn composite_over(fg: u32, bg: u32) -> (u8, u8, u8) {
    let (fr, fg_ch, fb, fa) = unpack_rgba(fg);
    let (br, bg_ch, bb, _) = unpack_rgba(bg);
    let a = fa as u32;
    let inv = 255 - a;
    let over = |f: u8, b: u8| -> u8 {
        ((f as u32 * a + b as u32 * inv + 127) / 255) as u8
    };
    (over(fr, br), over(fg_ch, bg_ch), over(fb, bb))
}

/// WCAG 2.x 相对亮度（sRGB，0..1）。
pub fn relative_luminance(rgb: (u8, u8, u8)) -> f64 {
    let channel = |c: u8| -> f64 {
        let v = c as f64 / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(rgb.0) + 0.7152 * channel(rgb.1) + 0.0722 * channel(rgb.2)
}

/// WCAG 对比度（1..21）。
pub fn contrast_ratio(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// The sidebar's width, from `ui_main.go`.
pub const SIDEBAR_WIDTH: f32 = 232.0;
/// A page's padding, from `ui_pages.go`.
pub const PAGE_PAD: f32 = 40.0;
/// The player bar's height, from `ui_player.go`.
pub const PLAYER_BAR_HEIGHT: f32 = 84.0;
/// The strip along the top of a page: the window buttons' height, which the
/// page's content scrolls under, from `ui_main.go`.
pub const TOP_BAR_HEIGHT: f32 = 46.0;

/// The width a page has to draw in: the window's, less the sidebar's, as
/// `ui_pages.go` measures it.
pub(crate) fn content_width(window: &Window) -> f32 {
    f32::from(window.viewport_size().width) - SIDEBAR_WIDTH
}

/// How many cards of at least `min` fit across the page, as `columns` in
/// `ui_pages.go` counts them.
pub(crate) fn columns(content_width: f32, min: f32) -> usize {
    let inner = content_width - 2. * PAGE_PAD;
    (((inner + 20.) / (min + 20.)) as usize).max(2)
}

/// The width of a card in a row of `columns` across the page, as the grid in
/// `ui_pages.go` stretches each of them.
pub(crate) fn card_width(content_width: f32, columns: usize) -> Pixels {
    let inner = (content_width - 2. * PAGE_PAD).max(0.);
    px(((inner - 20. * (columns.saturating_sub(1)) as f32) / columns as f32).max(80.))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    #[test]
    fn times_round_to_the_nearest_second() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(499), "0:00");
        assert_eq!(clock(500), "0:01");
        assert_eq!(clock(61_500), "1:02");
        assert_eq!(clock(3_600_500), "1:00:01");
        assert_eq!(clock(-10), "0:00");
    }

    #[test]
    fn tabular_figures_turn_on_tnum() {
        let features = tabular();
        assert_eq!(
            features.tag_value_list(),
            &[(gpui_kit::FontFeatureTag::expect_valid(*b"tnum"), 1)]
        );
    }

    #[test]
    fn semantic_text_contrast_meets_wcag_aa_on_both_themes() {
        let themes: [(&str, &SemanticColors); 2] = [
            ("light", &LIGHT_SEMANTIC),
            ("dark", &DARK_SEMANTIC),
        ];
        let surfaces: [(&str, fn(&SemanticColors) -> u32); 3] = [
            ("surface0", |s| s.surface0),
            ("surface1", |s| s.surface1),
            ("surface2", |s| s.surface2),
        ];
        let texts: [(&str, fn(&SemanticColors) -> u32); 3] = [
            ("text_primary", |s| s.text_primary),
            ("text_secondary", |s| s.text_secondary),
            ("accent_text", |s| s.accent_text),
        ];
        for (theme_name, theme) in themes {
            for (surf_name, surf) in surfaces {
                let bg_packed = surf(theme);
                let bg_u = unpack_rgba(bg_packed);
                let bg_rgb = (bg_u.0, bg_u.1, bg_u.2);
                for (text_name, text) in texts {
                    let composite = composite_over(text(theme), bg_packed);
                    let ratio = contrast_ratio(composite, bg_rgb);
                    assert!(
                        ratio >= 4.5,
                        "{theme_name} {text_name} on {surf_name}: contrast {ratio:.3} < 4.5"
                    );
                }
            }
        }
    }

    #[test]
    fn light_accent_text_is_deeper_red_than_fill() {
        assert_eq!(
            LIGHT_SEMANTIC.accent_fill,
            pack_rgba(0xE8, 0x48, 0x3F, 0xFF)
        );
        let fill = unpack_rgba(LIGHT_SEMANTIC.accent_fill);
        let text = unpack_rgba(LIGHT_SEMANTIC.accent_text);
        let fill_lum = relative_luminance((fill.0, fill.1, fill.2));
        let text_lum = relative_luminance((text.0, text.1, text.2));
        assert!(
            text_lum < fill_lum,
            "accent_text 亮度 {text_lum:.3} 应低于 accent_fill {fill_lum:.3}"
        );
        let white = (255u8, 255u8, 255u8);
        let ratio_text = contrast_ratio((text.0, text.1, text.2), white);
        let ratio_fill = contrast_ratio((fill.0, fill.1, fill.2), white);
        assert!(
            ratio_text >= ratio_fill,
            "accent_text 对比度 {ratio_text:.3} 应不低于 accent_fill {ratio_fill:.3}"
        );
    }

    #[test]
    fn tertiary_is_decorative_only() {
        // 0.32 alpha 档：仅做装饰，不可承载可读文字。
        let max_alpha = (0.34 * 255.0) as u32;
        for theme in [&LIGHT_SEMANTIC, &DARK_SEMANTIC] {
            let (_, _, _, a) = unpack_rgba(theme.text_tertiary);
            assert!(
                a as u32 <= max_alpha,
                "tertiary alpha {a} 超过装饰档上限 {max_alpha}（不可承载可读文字）"
            );
        }
    }

    #[test]
    fn pack_unpack_roundtrip_and_contrast_knowns() {
        let c = pack_rgba(0x12, 0x34, 0x56, 0x78);
        assert_eq!(unpack_rgba(c), (0x12, 0x34, 0x56, 0x78));

        let black = (0u8, 0u8, 0u8);
        let white = (255u8, 255u8, 255u8);
        let bw = contrast_ratio(black, white);
        assert!((bw - 21.0).abs() <= 0.01, "black/white contrast {bw}");
        assert!((contrast_ratio(black, black) - 1.0).abs() <= 0.01);
        assert!((contrast_ratio(white, white) - 1.0).abs() <= 0.01);
        assert!((relative_luminance(white) - 1.0).abs() <= 1e-6);
        assert!(relative_luminance(black).abs() <= 1e-6);
    }
}

