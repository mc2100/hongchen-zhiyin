//! The views: what MyGo Music's `internal/app` draws, on GPUI Kit.
//!
//! M3 brings the window itself: the sidebar of sources and their navigation,
//! the page it opens with, and the player bar under it. M5 added the tray and
//! the system's Now Playing. M6 adds the look the listener chooses, and the
//! settings a source asks for, which is how a plugin is set up.

mod app_view;
pub mod agents;
mod artwork;
mod bars;
mod detail;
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

pub(crate) use artwork::artwork;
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
    use super::{clock, tabular};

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
}

