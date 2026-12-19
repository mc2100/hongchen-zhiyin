//! The settings in a window of their own, as `ui_settings.go` opens them: the
//! pages down the left, the chosen page beside it, and the page's rows in a
//! card. The window is the app's: what is chosen here is what the app keeps,
//! and the app's own settings are read to draw it.

use crate::app_view::SettingEdit;
use crate::i18n;
use crate::settings::{Appearance, Language, SettingControl};
use crate::AppView;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;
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
    if !secondary || alt {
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

/// A page of the settings window.
struct Page {
    /// The source this page sets up, and `None` for the app's own settings.
    source: Option<usize>,
    title: String,
    rows: Vec<RowData>,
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
}

impl SettingsWindow {
    pub fn new(app: Entity<AppView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let observed = cx.observe(&app, |_, _, cx| cx.notify());
        let lang = app.read(cx).lang;
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::tr(lang, "Search"))
        });
        let subscription = cx.subscribe_in(
            &search,
            window,
            |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        );
        Self {
            app,
            page: 0,
            search,
            _search: subscription,
            _app: observed,
        }
    }

    /// The pages the window offers: the app's own settings, then each source
    /// that asks for any.
    fn pages(&self, cx: &Context<Self>) -> Vec<Page> {
        let app = self.app.read(cx);
        let lang = app.lang;
        let mut pages = vec![Page {
            source: None,
            title: i18n::tr(lang, "General").to_string(),
            rows: Vec::new(),
        }];
        for (index, info) in app.infos.iter().enumerate() {
            if info.settings.is_empty() {
                continue;
            }
            pages.push(Page {
                source: Some(index),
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
}

impl Render for SettingsWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let lang = self.app.read(cx).lang;
        let pages = self.pages(cx);
        self.page = self.page.min(pages.len().saturating_sub(1));
        let page = self.page;
        let query = self.search.read(cx).value().trim().to_lowercase();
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
                let icon = if item.source.is_some() {
                    IconName::Music
                } else {
                    IconName::Settings
                };
                let theme = theme.clone();
                div()
                    .id(("settings-page", index))
                    .h_flex()
                    .w_full()
                    .h(px(32.))
                    .px(px(9.))
                    .gap(px(9.))
                    .items_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(selected, |row| row.bg(theme.muted))
                    .when(!selected, |row| row.hover(|row| row.bg(theme.muted)))
                    .child(
                        Icon::new(icon)
                            .size(px(15.))
                            .text_color(if selected {
                                theme.primary
                            } else {
                                theme.muted_foreground
                            }),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.))
                            .font_medium()
                            .text_color(theme.foreground)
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
        } else if page == 0 {
            self.general(&theme, lang, cx)
        } else {
            self.source_page(&pages[page], &theme, lang, cx)
        };
        let settings_error = self.app.read(cx).settings_error.clone();

        h_flex()
            .size_full()
            .bg(theme.background)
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
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        // The page's title in the strip the window buttons
                        // leave, which moves the window where nothing else
                        // does.
                        h_flex()
                            .h(px(crate::TOP_BAR_HEIGHT))
                            .w_full()
                            .flex_shrink_0()
                            .items_center()
                            .pl(px(28.))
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
                        v_flex()
                            .id("settings-page")
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .px(px(28.))
                            .pt(px(24.))
                            .pb(px(32.))
                            .gap(px(8.))
                            .overflow_y_scrollbar()
                            .child(card)
                            .children((!settings_error.is_empty()).then(|| {
                                div()
                                    .text_size(px(13.))
                                    .text_color(theme.danger)
                                    .child(settings_error.clone())
                            })),
                    ),
            )
    }
}

impl SettingsWindow {
    /// The field that finds settings across all the pages, atop the list.
    fn search_field(&self, theme: &Theme) -> AnyElement {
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

    /// The app's own settings: how it looks, and what it speaks.
    fn general(&self, theme: &Theme, lang: Language, cx: &mut Context<Self>) -> AnyElement {
        let (appearance, language) = {
            let app = self.app.read(cx);
            (app.settings.appearance, app.settings.language)
        };
        card(
            vec![
                row(
                    i18n::tr(lang, "Appearance"),
                    i18n::tr(lang, "Light, dark, or whatever the system is set to."),
                    self.appearance_control(theme, lang, appearance, cx),
                    theme,
                ),
                row(
                    i18n::tr(lang, "Language"),
                    i18n::tr(lang, "The language the app speaks."),
                    self.language_control(theme, lang, language, cx),
                    theme,
                ),
            ],
            theme,
        )
    }

    /// The choices of how the app looks.
    fn appearance_control(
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
    fn language_control(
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
    fn matches(query: &str, texts: &[&str]) -> bool {
        texts
            .iter()
            .any(|text| text.to_lowercase().contains(query))
    }

    /// Every setting the search finds, across all the pages, grouped under the
    /// name of its page, as `settingsGroup` in `ui_settings.go` draws them.
    fn results(
        &self,
        pages: &[Page],
        query: &str,
        theme: &Theme,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut groups: Vec<AnyElement> = Vec::new();
        let (appearance, language) = {
            let app = self.app.read(cx);
            (app.settings.appearance, app.settings.language)
        };
        let general = i18n::tr(lang, "General");
        let all_general = Self::matches(query, &[general]);
        let mut general_rows: Vec<AnyElement> = Vec::new();
        let appearance_label = i18n::tr(lang, "Appearance");
        let appearance_detail = i18n::tr(lang, "Light, dark, or whatever the system is set to.");
        if all_general || Self::matches(query, &[appearance_label, appearance_detail]) {
            general_rows.push(row(
                appearance_label,
                appearance_detail,
                self.appearance_control(theme, lang, appearance, cx),
                theme,
            ));
        }
        let language_label = i18n::tr(lang, "Language");
        let language_detail = i18n::tr(lang, "The language the app speaks.");
        if all_general || Self::matches(query, &[language_label, language_detail]) {
            general_rows.push(row(
                language_label,
                language_detail,
                self.language_control(theme, lang, language, cx),
                theme,
            ));
        }
        if !general_rows.is_empty() {
            groups.push(group(general, card(general_rows, theme), theme));
        }
        for item in pages.iter().skip(1) {
            let Some(index) = item.source else {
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
    fn appearance_button(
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
    fn language_button(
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
    fn source_page(
        &self,
        item: &Page,
        theme: &Theme,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(index) = item.source else {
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
    fn source_row(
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
                self.boolean_control(index, setting, &edit, lang, cx)
            }
            SettingControl::Select => self.select_control(index, setting, &edit, lang, cx),
            SettingControl::Password | SettingControl::Text => match &data.input {
                Some(input) => Input::new(input).w(px(240.)).into_any_element(),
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
    fn typed_actions(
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
    fn boolean_control(
        &self,
        index: usize,
        setting: &Setting,
        edit: &SettingEdit,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = setting.key.clone();
        let on = edit.value == "true";
        let app = self.app.clone();
        Button::new(SharedString::from(format!("setting-{index}-{key}")))
            .label(i18n::tr(lang, if on { "On" } else { "Off" }))
            .when(on, |button| button.primary())
            .when(!on, |button| button.ghost())
            .disabled(edit.saving)
            .on_click(cx.listener(move |_, _, _, cx| {
                let value = if on { "false" } else { "true" };
                app.update(cx, |view, cx| {
                    view.set_typed_setting(index, &key, value, cx)
                });
            }))
            .into_any_element()
    }

    /// A setting chosen from its options, each shown by its own label; an
    /// unlisted current value shows first as `Current value [x]`.
    fn select_control(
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

/// The window's close button: the only one MyGo leaves its settings window.
fn close_button(theme: &Theme, cx: &mut Context<SettingsWindow>) -> AnyElement {
    let hover = theme.muted;
    let foreground = theme.muted_foreground;
    div()
        .id("settings-close")
        .h_full()
        .w(px(46.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |this| this.bg(hover))
        .window_control_area(WindowControlArea::Close)
        .when(!cfg!(windows), |this| {
            this.on_click(cx.listener(|_, _, window, _| window.remove_window()))
        })
        .child(
            Icon::new(IconName::WindowClose)
                .size(px(12.))
                .text_color(foreground),
        )
        .into_any_element()
}

/// A page's rows found by a search, under the page's name.
fn group(title: &str, card: AnyElement, theme: &Theme) -> AnyElement {
    v_flex()
        .w_full()
        .gap(px(6.))
        .child(
            div()
                .px(px(4.))
                .mt(px(8.))
                .text_size(px(12.))
                .font_semibold()
                .text_color(theme.muted_foreground)
                .child(title.to_string()),
        )
        .child(card)
        .into_any_element()
}

/// A page's rows, in a card.
fn card(rows: Vec<AnyElement>, theme: &Theme) -> AnyElement {
    v_flex()
        .w_full()
        .rounded(px(12.))
        .border_1()
        .border_color(theme.border)
        .overflow_hidden()
        .children(rows)
        .into_any_element()
}

/// One setting: what it is, what it means, and the control for it.
fn row(label: &str, detail: &str, control: AnyElement, theme: &Theme) -> AnyElement {
    h_flex()
        .w_full()
        .min_h(px(48.))
        .px(px(16.))
        .py(px(12.))
        .gap(px(16.))
        .items_center()
        .border_b_1()
        .border_color(theme.border)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_medium()
                        .text_color(theme.foreground)
                        .child(label.to_string()),
                )
                .children((!detail.is_empty()).then(|| {
                    div()
                        .text_size(px(12.))
                        .text_color(theme.muted_foreground)
                        .child(detail.to_string())
                })),
        )
        .child(control)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{shortcut, SettingsWindow, Shortcut};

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
    }
}
