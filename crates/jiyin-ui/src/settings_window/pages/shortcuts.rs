use super::*;
use std::collections::BTreeMap;
use std::sync::OnceLock;

use crate::shortcuts;

/// Which action's binding is being recorded right now, if any. The recording
/// state cannot live on the `SettingsWindow` (its struct is owned elsewhere),
/// so a small process-static holds the single in-flight recording. Only one
/// shortcut is recorded at a time.
static RECORDING: std::sync::Mutex<Option<&'static str>> = std::sync::Mutex::new(None);

/// The action the rejected chord collided with, if the last recording was
/// refused on conflict. Shown as a note until the next successful binding.
static CONFLICT: std::sync::Mutex<Option<&'static str>> = std::sync::Mutex::new(None);

/// Focus handle the recording wrapper keeps. It is created once against the
/// settings window's context and reused for whichever row is recording.
static RECORD_HANDLE: OnceLock<FocusHandle> = OnceLock::new();

fn recording_action() -> Option<&'static str> {
    RECORDING.lock().ok()?.clone()
}

fn begin_recording(action: &'static str) {
    if let Ok(mut state) = RECORDING.lock() {
        *state = Some(action);
    }
    if let Ok(mut state) = CONFLICT.lock() {
        *state = None;
    }
}

fn end_recording() {
    if let Ok(mut state) = RECORDING.lock() {
        *state = None;
    }
}

fn set_conflict(action: Option<&'static str>) {
    if let Ok(mut state) = CONFLICT.lock() {
        *state = action;
    }
}

fn conflict_action() -> Option<&'static str> {
    CONFLICT.lock().ok()?.clone()
}

/// One row as the settings search matches it: label, description and the
/// language-neutral chord. Kept for the shared list test and the search index.
pub struct ShortcutEntry {
    pub keys: String,
    pub label: String,
    pub description: String,
}

/// The default bindings, bilingual. The live page reads the current overrides
/// from `settings.shortcuts`; this free list is the default snapshot.
pub(in crate::settings_window) fn shortcuts_entries(lang: Language) -> Vec<ShortcutEntry> {
    let overrides = BTreeMap::new();
    let zh = lang == Language::Chinese;
    shortcuts::entries(zh, &overrides)
        .into_iter()
        .map(|entry| ShortcutEntry {
            keys: entry.keys,
            label: entry.label,
            description: entry.description,
        })
        .collect()
}

impl SettingsWindow {
    /// The Shortcuts page: every registered binding, with a click-to-record
    /// button, a per-row reset, a reset-all, and conflict detection. Bindings
    /// persist to `settings.shortcuts` through the normal settings save path.
    pub(in crate::settings_window) fn shortcuts_page(
        &self,
        theme: &Theme,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let overrides = self.app.read(cx).settings.shortcuts.clone();
        let entries = shortcuts::entries(lang == Language::Chinese, &overrides);
        let zh = lang == Language::Chinese;

        let handle = RECORD_HANDLE.get().cloned().unwrap_or_else(|| {
            let handle = cx.focus_handle();
            let _ = RECORD_HANDLE.set(handle.clone());
            handle
        });

        let mut rows: Vec<AnyElement> = Vec::with_capacity(entries.len() + 1);

        // Reset all: back every binding to its default chord.
        rows.push(
            row(
                &i18n::tr(lang, "All shortcuts"),
                &i18n::tr(lang, "Restore every shortcut to its default binding"),
                Button::new("shortcuts-reset-all")
                    .label(i18n::tr(lang, "Reset All"))
                    .ghost()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.app.update(cx, |view, cx| {
                            shortcuts::reset_all(&mut view.settings.shortcuts);
                            view.settings.save();
                            cx.notify();
                        });
                        end_recording();
                        set_conflict(None);
                        cx.notify();
                    }))
                    .into_any_element(),
                theme,
            ),
        );

        for entry in entries {
            let action = entry.action;
            let recordable = entry.recordable;
            let recording = recording_action() == Some(action);
            let conflict = conflict_action();
            let conflict_note = conflict
                .and_then(shortcuts::meta)
                .map(|meta| {
                    let name = if zh { meta.zh_label } else { meta.en_label };
                    format!("{}: {}", i18n::tr(lang, "In use by"), name)
                });

            let button_label = if recording {
                i18n::tr(lang, "Press a key…").to_string()
            } else {
                entry.keys.clone()
            };

            let record_button = Button::new(SharedString::from(format!("shortcut-{action}")))
                .label(button_label)
                .ghost()
                .disabled(!recordable)
                .on_click(cx.listener(move |_this, _, window, cx| {
                    if recording {
                        end_recording();
                    } else {
                        begin_recording(action);
                    }
                    if let Some(handle) = RECORD_HANDLE.get() {
                        window.focus(handle, cx);
                    }
                    cx.notify();
                }));

            let mut control = h_flex().gap(px(8.)).items_center();
            control = control.child(record_button);

            if entry.custom && recordable {
                let reset = Button::new(SharedString::from(format!("shortcut-reset-{action}")))
                    .label(i18n::tr(lang, "Reset"))
                    .ghost()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.app.update(cx, |view, cx| {
                            shortcuts::clear_binding(&mut view.settings.shortcuts, action);
                            view.settings.save();
                            cx.notify();
                        });
                        set_conflict(None);
                        cx.notify();
                    }));
                control = control.child(reset);
            }

            let detail = match &conflict_note {
                Some(note) => note.clone(),
                None => entry.description.clone(),
            };

            let mut row_element = row(
                &entry.label,
                &detail,
                control.into_any_element(),
                theme,
            );

            // While this row is recording, the control rail itself takes focus
            // and swallows the next keystroke. Buttons do not keep focus on
            // click, so the focused handle is what routes the event here.
            if recording {
                row_element = div()
                    .track_focus(&handle)
                    .on_key_down(cx.listener(
                        move |this: &mut SettingsWindow, event: &KeyDownEvent, _window, cx| {
                            record_key(this, event, cx);
                        },
                    ))
                    .child(row_element)
                    .into_any_element();
            }

            rows.push(row_element);
        }

        let footer = div()
            .px(px(4.))
            .pt(px(8.))
            .text_size(px(12.))
            .text_color(theme.muted_foreground)
            .child(i18n::tr(
                lang,
                "Shortcuts only respond while this window is in focus.",
            ));

        v_flex()
            .w_full()
            .gap(px(12.))
            .child(card(rows, theme))
            .child(footer)
            .into_any_element()
    }
}

/// Captures the next keystroke for the action currently being recorded, checks
/// it for a clash with another binding, and persists it if it is free.
fn record_key(
    this: &mut SettingsWindow,
    event: &KeyDownEvent,
    cx: &mut Context<SettingsWindow>,
) {
    let Some(action) = recording_action() else {
        return;
    };
    let key = event.keystroke.key.as_str();
    // A lone modifier press is not a chord yet; wait for the key itself.
    if shortcuts::is_modifier_only(key) {
        return;
    }
    // Escape is reserved: it closes panels (and this settings window) and must
    // not be rebound from here.
    if !shortcuts::recordable(key) {
        end_recording();
        cx.notify();
        return;
    }

    let mods = event.keystroke.modifiers;
    let chord = shortcuts::Chord::from_parts(
        key,
        mods.control,
        mods.alt,
        mods.shift,
        mods.platform,
    );

    let overrides = this.app.read(cx).settings.shortcuts.clone();
    if let Some(other) = shortcuts::conflict_for(&overrides, &chord, action) {
        // The chord is already bound to another action: refuse it and keep the
        // previous binding for this one.
        set_conflict(Some(other));
        end_recording();
        cx.notify();
        return;
    }

    this.app.update(cx, |view, cx| {
        shortcuts::write_binding(&mut view.settings.shortcuts, action, &chord);
        view.settings.save();
        cx.notify();
    });
    set_conflict(None);
    end_recording();
    cx.stop_propagation();
    cx.notify();
}

#[cfg(test)]
mod tests {
    // Explicit imports: a glob here would pull the GPUI prelude's own `test`
    // attribute into scope and make `#[test]` expand into itself.
    use super::{
        begin_recording, end_recording, recording_action, shortcuts_entries, Language,
    };
    use crate::shortcuts;

    #[test]
    fn entries_match_registry_defaults() {
        let en = shortcuts_entries(Language::English);
        let zh = shortcuts_entries(Language::Chinese);
        assert_eq!(en.len(), zh.len());
        assert!(en.len() >= 10);
        assert!(en.iter().all(|e| !e.label.is_empty() && !e.description.is_empty()));
        assert!(zh.iter().all(|e| !e.label.is_empty() && !e.description.is_empty()));
        assert_eq!(
            en.iter().map(|e| e.keys.as_str()).collect::<Vec<_>>(),
            zh.iter().map(|e| e.keys.as_str()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn recording_state_roundtrips() {
        end_recording();
        assert!(recording_action().is_none());
        begin_recording(shortcuts::ACTION_LIKE_CURRENT);
        assert_eq!(recording_action(), Some(shortcuts::ACTION_LIKE_CURRENT));
        end_recording();
        assert!(recording_action().is_none());
    }
}
