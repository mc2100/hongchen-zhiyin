//! Keyboard shortcut registry, chord parsing/matching, conflict detection and
//! persistence helpers.
//!
//! This module is deliberately free of GPUI view types: the modifier state and
//! keys are passed in as plain values, so every rule below is unit-testable on
//! its own. The app view and the settings page both resolve chords through the
//! single registry here, which keeps the shortcut list and the live bindings
//! backed by one data source.
//!
//! Persistence: the overrides live in `settings.shortcuts`, a
//! `BTreeMap<action_id, chord_string>`. The map is written/read by the owning
//! views through the existing `Settings` save mechanism; this module only
//! edits the map handed to it.

use std::collections::BTreeMap;

/// Action ids, stable and persisted in `settings.shortcuts`. Do not rename
/// once shipped: an old `settings.json` may still reference the old id.
pub const ACTION_TOGGLE_PLAY: &str = "toggle_play";
pub const ACTION_FOCUS_SEARCH: &str = "focus_search";
pub const ACTION_OPEN_SETTINGS: &str = "open_settings";
pub const ACTION_LIKE_CURRENT: &str = "like_current";
pub const ACTION_TOGGLE_NOW_PLAYING: &str = "toggle_now_playing";
pub const ACTION_NEW_PLAYLIST: &str = "new_playlist";
pub const ACTION_NAV_BACK: &str = "nav_back";
pub const ACTION_NAV_FORWARD: &str = "nav_forward";
pub const ACTION_PREV_TRACK: &str = "prev_track";
pub const ACTION_NEXT_TRACK: &str = "next_track";
pub const ACTION_SWITCH_PANE: &str = "switch_pane";
pub const ACTION_CLOSE_PANEL: &str = "close_panel";
pub const ACTION_BROWSER_BACK: &str = "browser_back";
pub const ACTION_BROWSER_FORWARD: &str = "browser_forward";
pub const ACTION_DEV_MATRIX: &str = "dev_matrix";

/// One registered shortcut: stable id, default chord (plain text), whether the
/// listener may record a new chord, and bilingual labels/descriptions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionMeta {
    pub id: &'static str,
    /// Default chord string, parsed by [`Chord::parse`]. `None` means the action
    /// is a composite (e.g. `Ctrl+1…5`) and has no single recordable chord.
    pub default_chord: Option<&'static str>,
    /// Whether the settings page lets the listener re-bind this action.
    pub recordable: bool,
    pub en_label: &'static str,
    pub zh_label: &'static str,
    pub en_desc: &'static str,
    pub zh_desc: &'static str,
}

/// The full registry. Order here is the order shown on the Shortcuts page.
pub const ACTIONS: &[ActionMeta] = &[
    ActionMeta {
        id: ACTION_TOGGLE_PLAY,
        default_chord: Some("space"),
        recordable: true,
        en_label: "Play / Pause",
        zh_label: "播放 / 暂停",
        en_desc: "Play or pause the current song",
        zh_desc: "播放或暂停当前歌曲",
    },
    ActionMeta {
        id: ACTION_FOCUS_SEARCH,
        default_chord: Some("ctrl+f"),
        recordable: true,
        en_label: "Focus Search",
        zh_label: "聚焦搜索",
        en_desc: "Move focus to the search field",
        zh_desc: "光标移到搜索框",
    },
    ActionMeta {
        id: ACTION_OPEN_SETTINGS,
        default_chord: Some("ctrl+,"),
        recordable: true,
        en_label: "Open Settings",
        zh_label: "打开设置",
        en_desc: "Open the settings window",
        zh_desc: "打开设置窗口",
    },
    ActionMeta {
        id: ACTION_LIKE_CURRENT,
        default_chord: Some("ctrl+d"),
        recordable: true,
        en_label: "Like / Unlike",
        zh_label: "喜欢 / 取消喜欢",
        en_desc: "Like or unlike the current song",
        zh_desc: "喜欢或取消喜欢当前歌曲",
    },
    ActionMeta {
        id: ACTION_TOGGLE_NOW_PLAYING,
        default_chord: Some("ctrl+l"),
        recordable: true,
        en_label: "Now Playing",
        zh_label: "正在播放",
        en_desc: "Open or close the Now Playing page",
        zh_desc: "打开或关闭正在播放页",
    },
    ActionMeta {
        id: ACTION_NEW_PLAYLIST,
        default_chord: Some("ctrl+n"),
        recordable: true,
        en_label: "New Playlist",
        zh_label: "新建歌单",
        en_desc: "Create a new playlist",
        zh_desc: "创建新的歌单",
    },
    ActionMeta {
        id: ACTION_NAV_BACK,
        default_chord: Some("ctrl+["),
        recordable: true,
        en_label: "Back",
        zh_label: "返回",
        en_desc: "Go back",
        zh_desc: "返回上一视图",
    },
    ActionMeta {
        id: ACTION_NAV_FORWARD,
        default_chord: Some("ctrl+]"),
        recordable: true,
        en_label: "Forward",
        zh_label: "前进",
        en_desc: "Go forward",
        zh_desc: "前进到下一视图",
    },
    ActionMeta {
        id: ACTION_PREV_TRACK,
        default_chord: Some("ctrl+left"),
        recordable: true,
        en_label: "Previous Track",
        zh_label: "上一首",
        en_desc: "Play the previous track",
        zh_desc: "播放上一首歌曲",
    },
    ActionMeta {
        id: ACTION_NEXT_TRACK,
        default_chord: Some("ctrl+right"),
        recordable: true,
        en_label: "Next Track",
        zh_label: "下一首",
        en_desc: "Play the next track",
        zh_desc: "播放下一首歌曲",
    },
    ActionMeta {
        id: ACTION_SWITCH_PANE,
        default_chord: None,
        recordable: false,
        en_label: "Switch Pane",
        zh_label: "切换面板",
        en_desc: "Choose a Now Playing pane (Ctrl+1…5, when open)",
        zh_desc: "在正在播放页切换面板（Ctrl+1…5）",
    },
    ActionMeta {
        id: ACTION_CLOSE_PANEL,
        default_chord: Some("escape"),
        recordable: false,
        en_label: "Close Panel",
        zh_label: "关闭弹层",
        en_desc: "Close the open menu or Now Playing",
        zh_desc: "关闭打开的菜单或正在播放页",
    },
    ActionMeta {
        id: ACTION_BROWSER_BACK,
        default_chord: Some("back"),
        recordable: true,
        en_label: "Browser Back",
        zh_label: "浏览器后退",
        en_desc: "Browser back key",
        zh_desc: "浏览器后退键",
    },
    ActionMeta {
        id: ACTION_BROWSER_FORWARD,
        default_chord: Some("forward"),
        recordable: true,
        en_label: "Browser Forward",
        zh_label: "浏览器前进",
        en_desc: "Browser forward key",
        zh_desc: "浏览器前进键",
    },
    ActionMeta {
        id: ACTION_DEV_MATRIX,
        default_chord: Some("ctrl+shift+f12"),
        recordable: false,
        en_label: "Dev Matrix",
        zh_label: "开发矩阵",
        en_desc: "Toggle the internal state-matrix audit page (debug only)",
        zh_desc: "切换内部状态矩阵审计页（仅调试）",
    },
];

/// Modifier state captured from a keystroke, plain booleans so the matching
/// logic can be exercised without a GPUI Keystroke value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    pub platform: bool,
    pub function: bool,
}

/// A parsed key chord: one physical key plus the modifiers held with it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Chord {
    pub key: String,
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    pub platform: bool,
}

pub fn normalize_key(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    match trimmed.as_str() {
        "esc" => "escape".to_string(),
        "spacebar" | "space_bar" => "space".to_string(),
        "←" | "arrowleft" => "left".to_string(),
        "→" | "arrowright" => "right".to_string(),
        "↑" | "arrowup" => "up".to_string(),
        "↓" | "arrowdown" => "down".to_string(),
        "browserback" | "browser-back" | "go-back" => "back".to_string(),
        "browserforward" | "browser-forward" | "go-forward" => "forward".to_string(),
        other => other.to_string(),
    }
}

impl Chord {
    /// Builds a chord from a pressed key and its modifier state, normalizing
    /// the key the same way [`Chord::parse`] does.
    pub fn from_parts(key: &str, control: bool, alt: bool, shift: bool, platform: bool) -> Chord {
        Chord {
            key: normalize_key(key),
            control,
            alt,
            shift,
            platform,
        }
    }

    /// Parses a chord string such as `ctrl+shift+f12`, `space` or `ctrl+[`.
    /// Returns `None` when the string has no recognizable key.
    pub fn parse(input: &str) -> Option<Chord> {
        let mut chord = Chord::default();
        let mut key: Option<String> = None;
        for token in input.split(['+', '-']) {
            let token = token.trim().to_ascii_lowercase();
            if token.is_empty() {
                continue;
            }
            match token.as_str() {
                "ctrl" | "control" => chord.control = true,
                "alt" | "option" => chord.alt = true,
                "shift" => chord.shift = true,
                "cmd" | "command" | "meta" | "win" | "windows" | "super" | "platform" => {
                    chord.platform = true;
                }
                "fn" | "function" => {}
                _ => {
                    // The last non-modifier token wins, mirroring how a chord is
                    // typed; a stray modifier token is not a key.
                    key = Some(normalize_key(&token));
                }
            }
        }
        let key = key.filter(|k| !k.is_empty())?;
        chord.key = key;
        Some(chord)
    }

    /// Whether this chord matches the pressed key and modifiers. Modifier sets
    /// must match exactly: a bare `f` must not fire a `ctrl+f` binding.
    pub fn matches(&self, key: &str, mods: &Mods) -> bool {
        if self.key != normalize_key(key) {
            return false;
        }
        self.control == mods.control
            && self.alt == mods.alt
            && self.shift == mods.shift
            && self.platform == mods.platform
    }

    /// A short, human-readable label, language-neutral.
    pub fn label(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.control {
            parts.push("Ctrl".into());
        }
        if self.platform {
            parts.push(if cfg!(target_os = "macos") { "⌘".into() } else { "Win".into() });
        }
        if self.alt {
            parts.push("Alt".into());
        }
        if self.shift {
            parts.push("Shift".into());
        }
        parts.push(pretty_key(&self.key));
        parts.join("+")
    }

    /// The chord serialized back to the persisted `settings.shortcuts` form.
    pub fn serialize(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if self.control {
            parts.push("ctrl");
        }
        if self.platform {
            parts.push("meta");
        }
        if self.alt {
            parts.push("alt");
        }
        if self.shift {
            parts.push("shift");
        }
        parts.push(self.key.as_str());
        parts.join("+")
    }
}

fn pretty_key(key: &str) -> String {
    match key {
        "space" => "Space".into(),
        "escape" => "Esc".into(),
        "enter" => "Enter".into(),
        "tab" => "Tab".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "back" => "Back".into(),
        "forward" => "Forward".into(),
        other => other.to_string(),
    }
}

/// Metadata for an action id, if it is registered.
pub fn meta(action: &str) -> Option<&'static ActionMeta> {
    ACTIONS.iter().find(|meta| meta.id == action)
}

/// The effective chord for an action: the recorded override if it parses,
/// otherwise the registry default.
pub fn effective_chord(
    action: &str,
    overrides: &BTreeMap<String, String>,
) -> Option<Chord> {
    if let Some(raw) = overrides.get(action) {
        if let Some(chord) = Chord::parse(raw) {
            return Some(chord);
        }
    }
    meta(action).and_then(|meta| meta.default_chord.and_then(Chord::parse))
}

/// Resolves a pressed keystroke to a registered action id.
///
/// `switch_pane` is a composite: Ctrl+1…5 map to it generically, so the
/// caller reads the number off the pressed key itself.
pub fn resolve(
    overrides: &BTreeMap<String, String>,
    key: &str,
    mods: &Mods,
) -> Option<&'static str> {
    let normalized = normalize_key(key);

    // Composite pane switch: the number itself is the argument, not a binding
    // we can re-record one chord for.
    if mods.control && !mods.alt && !mods.platform {
        if let Ok(number) = normalized.parse::<usize>() {
            if (1..=5).contains(&number) {
                return Some(ACTION_SWITCH_PANE);
            }
        }
    }

    for action in ACTIONS {
        if action.id == ACTION_SWITCH_PANE {
            continue;
        }
        if let Some(chord) = effective_chord(action.id, overrides) {
            if chord.matches(&normalized, mods) {
                return Some(action.id);
            }
        }
    }
    None
}

/// Finds chords bound to more than one action. Returns `(chord_label, action
/// ids)` pairs that share a chord, so the settings page can flag the clash.
pub fn find_conflicts(
    overrides: &BTreeMap<String, String>,
) -> Vec<(String, Vec<&'static str>)> {
    let mut by_chord: BTreeMap<String, Vec<&'static str>> = BTreeMap::new();
    for action in ACTIONS {
        let Some(chord) = effective_chord(action.id, overrides) else {
            continue;
        };
        // Composite actions do not occupy a single chord.
        if action.id == ACTION_SWITCH_PANE {
            continue;
        }
        by_chord.entry(chord.serialize()).or_default().push(action.id);
    }
    by_chord
        .into_iter()
        .filter(|(_, actions)| actions.len() > 1)
        .map(|(chord, actions)| (Chord::parse(&chord).map(|c| c.label()).unwrap_or(chord), actions))
        .collect()
}

/// The action already bound to this chord, if it differs from `except`.
/// Used while recording to refuse a clash with another action.
pub fn conflict_for(
    overrides: &BTreeMap<String, String>,
    chord: &Chord,
    except: &str,
) -> Option<&'static str> {
    for action in ACTIONS {
        if action.id == except || action.id == ACTION_SWITCH_PANE {
            continue;
        }
        if let Some(existing) = effective_chord(action.id, overrides) {
            if existing == *chord {
                return Some(action.id);
            }
        }
    }
    None
}

/// Records a new binding for `action`, dropping any previous one. The caller
/// persists the edited map and saves settings.
pub fn write_binding(map: &mut BTreeMap<String, String>, action: &str, chord: &Chord) {
    map.insert(action.to_string(), chord.serialize());
}

/// Removes the override for `action`, restoring its default chord.
pub fn clear_binding(map: &mut BTreeMap<String, String>, action: &str) {
    map.remove(action);
}

/// Drops every override, restoring all default chords.
pub fn reset_all(map: &mut BTreeMap<String, String>) {
    map.clear();
}

/// Whether the pressed key is a modifier on its own: such presses are
/// modifiers-changed events, not a recordable chord.
pub fn is_modifier_only(key: &str) -> bool {
    matches!(
        normalize_key(key).as_str(),
        "control" | "shift" | "alt" | "platform" | "meta" | "super" | "function" | "fn"
    )
}

/// Whether a key may be recorded as a binding. Escape is reserved: it closes
/// panels (and the settings window) and must not be rebound from this page.
pub fn recordable(key: &str) -> bool {
    let key = normalize_key(key);
    !is_modifier_only(&key) && key != "escape"
}

/// Tooltip suffix for a player-bar button: the effective chord label, or an
/// empty string when the action has no binding. Kept side-effect free so the
/// bar can call it per render.
pub fn tooltip_for(action: &str, overrides: &BTreeMap<String, String>) -> String {
    effective_chord(action, overrides)
        .map(|chord| chord.label())
        .unwrap_or_default()
}

/// One row shown on the Shortcuts page, resolved against the current overrides.
pub struct Entry {
    pub action: &'static str,
    pub keys: String,
    pub label: String,
    pub description: String,
    pub recordable: bool,
    pub custom: bool,
}

/// Builds the display entries for a language, sharing the registry and the
/// current overrides with the live key dispatch.
pub fn entries(
    lang: bool,
    overrides: &BTreeMap<String, String>,
) -> Vec<Entry> {
    ACTIONS
        .iter()
        .map(|meta| {
            let keys = effective_chord(meta.id, overrides)
                .map(|chord| chord.label())
                .unwrap_or_else(|| "Ctrl+1…5".into());
            let custom = overrides.contains_key(meta.id);
            Entry {
                action: meta.id,
                keys,
                label: if lang { meta.zh_label } else { meta.en_label }.to_string(),
                description: if lang { meta.zh_desc } else { meta.en_desc }.to_string(),
                recordable: meta.recordable,
                custom,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mods(control: bool, alt: bool, shift: bool, platform: bool) -> Mods {
        Mods {
            control,
            alt,
            shift,
            platform,
            function: false,
        }
    }

    #[test]
    fn parse_chord_lowercases_and_normalizes_aliases() {
        let chord = Chord::parse("Ctrl+SHIFT+F12").unwrap();
        assert!(chord.control && chord.shift && !chord.alt && !chord.platform);
        assert_eq!(chord.key, "f12");

        let back = Chord::parse("browser-back").unwrap();
        assert_eq!(back.key, "back");

        let arrow = Chord::parse("ctrl+←").unwrap();
        assert_eq!(arrow.key, "left");
    }

    #[test]
    fn parse_rejects_a_keyless_chord() {
        assert!(Chord::parse("ctrl+alt+shift").is_none());
        assert!(Chord::parse("").is_none());
        assert!(Chord::parse("   ").is_none());
    }

    #[test]
    fn matches_exact_modifiers_and_key() {
        let chord = Chord::parse("ctrl+f").unwrap();
        assert!(chord.matches("f", &mods(true, false, false, false)));
        assert!(!chord.matches("f", &mods(false, false, false, false)));
        assert!(!chord.matches("f", &mods(true, true, false, false)));
        assert!(!chord.matches("g", &mods(true, false, false, false)));
    }

    #[test]
    fn roundtrip_serialize_and_label() {
        let chord = Chord::parse("ctrl+shift+[").unwrap();
        let back = Chord::parse(&chord.serialize()).unwrap();
        assert_eq!(chord, back);
        assert_eq!(chord.label(), "Ctrl+Shift+[");
    }

    #[test]
    fn resolve_default_and_override() {
        let overrides = BTreeMap::new();
        assert_eq!(
            resolve(&overrides, "f", &mods(true, false, false, false)),
            Some(ACTION_FOCUS_SEARCH)
        );
        assert_eq!(resolve(&overrides, "space", &mods(false, false, false, false)), Some(ACTION_TOGGLE_PLAY));
        assert_eq!(resolve(&overrides, "left", &mods(true, false, false, false)), Some(ACTION_PREV_TRACK));

        let mut overrides = BTreeMap::new();
        overrides.insert(ACTION_FOCUS_SEARCH.to_string(), "ctrl+k".to_string());
        assert_eq!(resolve(&overrides, "k", &mods(true, false, false, false)), Some(ACTION_FOCUS_SEARCH));
        assert_eq!(resolve(&overrides, "f", &mods(true, false, false, false)), None);
    }

    #[test]
    fn resolve_switch_pane_numbers() {
        let overrides = BTreeMap::new();
        for n in 1..=5 {
            assert_eq!(
                resolve(&overrides, &n.to_string(), &mods(true, false, false, false)),
                Some(ACTION_SWITCH_PANE)
            );
        }
        // Bare numbers, or 6+, do not switch panes.
        assert_eq!(resolve(&overrides, "6", &mods(true, false, false, false)), None);
        assert_eq!(resolve(&overrides, "1", &mods(false, false, false, false)), None);
    }

    #[test]
    fn detect_two_actions_sharing_one_chord() {
        let mut overrides = BTreeMap::new();
        overrides.insert(ACTION_LIKE_CURRENT.to_string(), "ctrl+l".to_string());
        let conflicts = find_conflicts(&overrides);
        assert_eq!(conflicts.len(), 1);
        let (_, actions) = &conflicts[0];
        assert!(actions.contains(&ACTION_LIKE_CURRENT));
        assert!(actions.contains(&ACTION_TOGGLE_NOW_PLAYING));
    }

    #[test]
    fn conflict_for_ignores_the_same_action() {
        let mut overrides = BTreeMap::new();
        overrides.insert(ACTION_LIKE_CURRENT.to_string(), "ctrl+d".to_string());
        let chord = Chord::parse("ctrl+d").unwrap();
        assert!(conflict_for(&overrides, &chord, ACTION_LIKE_CURRENT).is_none());
        assert_eq!(
            conflict_for(&overrides, &chord, ACTION_TOGGLE_NOW_PLAYING),
            Some(ACTION_LIKE_CURRENT)
        );
    }

    #[test]
    fn clear_and_reset_restore_defaults() {
        let mut overrides = BTreeMap::new();
        overrides.insert(ACTION_LIKE_CURRENT.to_string(), "ctrl+x".to_string());
        overrides.insert(ACTION_OPEN_SETTINGS.to_string(), "ctrl+p".to_string());
        clear_binding(&mut overrides, ACTION_LIKE_CURRENT);
        assert!(!overrides.contains_key(ACTION_LIKE_CURRENT));
        reset_all(&mut overrides);
        assert!(overrides.is_empty());
    }

    #[test]
    fn modifier_only_and_escape_are_not_recordable() {
        assert!(is_modifier_only("control"));
        assert!(is_modifier_only("shift"));
        assert!(!recordable("escape"));
        assert!(!recordable("control"));
        assert!(recordable("k"));
        assert!(recordable("space"));
    }

    #[test]
    fn tooltip_is_empty_without_binding() {
        let overrides = BTreeMap::new();
        assert!(tooltip_for(ACTION_TOGGLE_PLAY, &overrides).contains("Space"));
        assert!(tooltip_for("does_not_exist", &overrides).is_empty());
    }
}
