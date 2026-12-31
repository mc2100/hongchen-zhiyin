//! The typefaces the listener picked, from the fonts installed in Windows.
//!
//! Three places choose on their own: the app's own text, the lyrics pane, and
//! the stage. An empty family means the system UI font. The choices live here
//! so the text system, the lyrics and the stage canvas all read the same ones
//! without threading them through every view.

use std::sync::{OnceLock, RwLock};

use gpui_kit::component::Theme;
use gpui_kit::{App, FontWeight, SharedString};

use crate::settings::Settings;

#[derive(Clone, Debug)]
pub(crate) struct Choice {
    /// Empty asks for the system UI family.
    pub family: SharedString,
    pub weight: u16,
}

impl Choice {
    pub fn font_weight(&self) -> FontWeight {
        FontWeight(self.weight as f32)
    }
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            family: SharedString::default(),
            weight: 400,
        }
    }
}

fn slot() -> &'static RwLock<Choice> {
    static UI: OnceLock<RwLock<Choice>> = OnceLock::new();
    UI.get_or_init(|| RwLock::new(Choice::default()))
}
fn lyrics_slot() -> &'static RwLock<Choice> {
    static L: OnceLock<RwLock<Choice>> = OnceLock::new();
    L.get_or_init(|| RwLock::new(Choice {
        family: SharedString::default(),
        weight: crate::settings::FONT_WEIGHT_BOLD,
    }))
}
fn stage_slot() -> &'static RwLock<Choice> {
    static S: OnceLock<RwLock<Choice>> = OnceLock::new();
    S.get_or_init(|| RwLock::new(Choice {
        family: SharedString::default(),
        weight: crate::settings::FONT_WEIGHT_BOLD,
    }))
}

fn system_slot() -> &'static RwLock<SharedString> {
    static SYSTEM: OnceLock<RwLock<SharedString>> = OnceLock::new();
    SYSTEM.get_or_init(|| RwLock::new(SharedString::from(".SystemUIFont")))
}

pub(crate) fn ui() -> Choice {
    slot().read().map(|c| c.clone()).unwrap_or_default()
}

pub(crate) fn lyrics() -> Choice {
    lyrics_slot().read().map(|c| c.clone()).unwrap_or_default()
}

pub(crate) fn stage() -> Choice {
    stage_slot().read().map(|c| c.clone()).unwrap_or_default()
}

fn system_family() -> SharedString {
    system_slot()
        .read()
        .map(|c| c.clone())
        .unwrap_or_else(|_| SharedString::from(".SystemUIFont"))
}

/// Remembers the theme's own UI family before any choice replaces it, so
/// picking "System" again goes back to exactly what the kit resolved.
pub(crate) fn remember_system(cx: &App) {
    let mut saved = system_slot().write().unwrap_or_else(|e| e.into_inner());
    let current = Theme::global(cx).font_family.clone();
    if !current.is_empty() && current.as_ref() != ".SystemUIFont" {
        *saved = current;
    }
}

/// Pushes the settings' font choices into the theme and into the lyrics and
/// stage slots, then redraws every window.
pub(crate) fn apply(settings: &Settings, cx: &mut App) {
    let ui = Choice {
        family: SharedString::from(settings.ui_font.clone()),
        weight: crate::settings::clamp_font_weight(settings.ui_font_weight),
    };
    let lyrics = Choice {
        family: SharedString::from(settings.lyrics_font.clone()),
        weight: crate::settings::clamp_font_weight(settings.lyrics_font_weight),
    };
    let stage = Choice {
        family: SharedString::from(settings.stage_font.clone()),
        weight: crate::settings::clamp_font_weight(settings.stage_font_weight),
    };
    let ui_family = if ui.family.is_empty() {
        system_family()
    } else {
        ui.family.clone()
    };
    if let Ok(mut slot) = slot().write() {
        *slot = ui;
    }
    if let Ok(mut slot) = lyrics_slot().write() {
        *slot = lyrics;
    }
    if let Ok(mut slot) = stage_slot().write() {
        *slot = stage;
    }
    Theme::global_mut(cx).font_family = ui_family;
    cx.refresh_windows();
}

/// The families Windows has installed, as GPUI's font system sees them.
pub(crate) fn installed(cx: &App) -> Vec<String> {
    let mut names = cx.text_system().all_font_names();
    names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
    names.dedup();
    names
}