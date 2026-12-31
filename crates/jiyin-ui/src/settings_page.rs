//! The settings page: what the listener chose, as `ui_settings.go` shows it.
//! A source brings settings of its own, which is how a plugin asks for what
//! it needs, such as the server it reads from.

use crate::app_view::SettingEdit;
use crate::home::heading;
use crate::settings::{
    Appearance, Language, PlayerStyle, Quality, SettingControl, CACHE_LIMITS,
};
use crate::AppView;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_core::{Info, Setting};

pub(crate) fn render(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let mut children: Vec<AnyElement> = vec![
        heading(Some(view.t("Settings").into()), None, theme, view.lang),
        section(
            view.t("Appearance"),
            view.t("Light, dark, or whatever the system is set to."),
            h_flex()
                .gap_2()
                .children(Appearance::ALL.map(|appearance| choice(view, appearance, cx)))
                .into_any_element(),
            theme,
        ),
        section(
            view.t("Language"),
            view.t("The language the app speaks."),
            h_flex()
                .gap_2()
                .children(Language::ALL.map(|language| language_choice(view, language, cx)))
                .into_any_element(),
            theme,
        ),
        section(
            view.t("Now Playing Style"),
            view.t("Show the song playing as its cover, or as a record or a cassette turning as it plays"),
            h_flex()
                .gap_2()
                .children(PlayerStyle::ALL.map(|style| player_style_choice(view, style, cx)))
                .into_any_element(),
            theme,
        ),
        section(
            view.t("Quality"),
            view.t("What's asked of plugins that have a choice, from the next song on"),
            h_flex()
                .gap_2()
                .children(Quality::ALL.map(|quality| quality_choice(view, quality, cx)))
                .into_any_element(),
            theme,
        ),
        {
            let on = view.settings.normalize;
            section(
                view.t("Even Out Loudness"),
                view.t("Adjust each song's volume by what its plugin measured of it, for them to sound as loud as each other"),
                Button::new("normalize")
                    .label(if on { view.t("On") } else { view.t("Off") })
                    .when(on, |button| button.primary())
                    .when(!on, |button| button.ghost())
                    .on_click(cx.listener(move |view, _, _, cx| view.set_normalize(!on, cx)))
                    .into_any_element(),
                theme,
            )
        },
    ];
    // Only a source that has comments has quiet parts to fill with them.
    if view
        .sources
        .iter()
        .any(|source| source.can("comments"))
    {
        let on = view.settings.hot_comments;
        children.push(section(
            view.t("Top Comments in Quiet Parts"),
            view.t("In intros, breaks and outros, a song's top comments show in place of the lyrics."),
            Button::new("hot-comments")
                .label(if on { view.t("On") } else { view.t("Off") })
                .when(on, |button| button.primary())
                .when(!on, |button| button.ghost())
                .on_click(cx.listener(move |view, _, _, cx| view.set_hot_comments(!on, cx)))
                .into_any_element(),
            theme,
        ));
    }
    {
        let on = view.settings.smoke;
        children.push(section(
            view.t("Smoke on the Progress Bar"),
            view.t("The progress bar turns into a light trailing smoke, moving with the music. Uses a little more power."),
            Button::new("smoke")
                .label(if on { view.t("On") } else { view.t("Off") })
                .when(on, |button| button.primary())
                .when(!on, |button| button.ghost())
                .on_click(cx.listener(move |view, _, _, cx| view.set_smoke(!on, cx)))
                .into_any_element(),
            theme,
        ));
    }
    {
        let on = view.settings.fog_backdrop;
        children.push(section(
            view.t("Fog Backdrop"),
            view.t("Now Playing's backdrop turns into fog in the cover's colors, rising with the bass. Still being polished; uses a little more power."),
            Button::new("fog-backdrop")
                .label(if on { view.t("On") } else { view.t("Off") })
                .when(on, |button| button.primary())
                .when(!on, |button| button.ghost())
                .on_click(cx.listener(move |view, _, _, cx| view.set_fog_backdrop(!on, cx)))
                .into_any_element(),
            theme,
        ));
    }
    {
        let on = view.settings.grow_from_cover;
        children.push(section(
            view.t("Grow From the Cover"),
            view.t("Now Playing opens out of the cover in the player bar and shrinks back into it, rather than sliding up from the bottom"),
            Button::new("grow-from-cover")
                .label(if on { view.t("On") } else { view.t("Off") })
                .when(on, |button| button.primary())
                .when(!on, |button| button.ghost())
                .on_click(cx.listener(move |view, _, _, cx| view.set_grow_from_cover(!on, cx)))
                .into_any_element(),
            theme,
        ));
    }
    if !view.settings_error.is_empty() {
        children.push(
            div()
                .text_sm()
                .text_color(theme.danger)
                .child(view.settings_error.clone())
                .into_any_element(),
        );
    }
    children.push(section(
        view.t("Song Cache"),
        &crate::i18n::cache_help(view.lang, view.cache_used),
        h_flex()
            .gap_2()
            .children(CACHE_LIMITS.map(|(mb, label)| {
                cache_choice(view, mb, crate::i18n::tr(view.lang, label), cx)
            }))
            .into_any_element(),
        theme,
    ));
    let used = view.cache_used.unwrap_or(0) > 0;
    children.push(section(
        view.t("Clear the Cache"),
        view.t("Delete all the songs kept here"),
        Button::new("clear-cache")
            .label(view.t("Clear"))
            .ghost()
            .disabled(!used)
            .on_click(cx.listener(|view, _, _, cx| view.clear_cache(cx)))
            .into_any_element(),
        theme,
    ));
    // What each source needs, in the source's own words, translated by it.
    for index in 0..view.sources.len() {
        let info = &view.infos[index];
        if info.settings.is_empty() {
            continue;
        }
        children.push(source_block(view, index, info, theme, cx));
    }
    v_flex().gap_8().children(children).into_any_element()
}

/// One appearance, to take or to see is already taken.
fn choice(view: &AppView, appearance: Appearance, cx: &mut Context<AppView>) -> AnyElement {
    let selected = view.settings.appearance == appearance;
    Button::new(SharedString::from(format!(
        "appearance-{}",
        appearance.name()
    )))
    .label(crate::i18n::tr(view.lang, appearance.name()))
    .when(selected, |button| button.primary())
    .when(!selected, |button| button.ghost())
    .on_click(cx.listener(move |view, _, window, cx| {
        view.set_appearance(appearance, window, cx)
    }))
    .into_any_element()
}

/// One language, to take or to see is already taken.
fn language_choice(view: &AppView, language: Language, cx: &mut Context<AppView>) -> AnyElement {
    let selected = view.settings.language == language;
    Button::new(SharedString::from(format!(
        "language-{}",
        language.name(Language::English)
    )))
    .label(language.name(view.lang))
    .when(selected, |button| button.primary())
    .when(!selected, |button| button.ghost())
    .on_click(
        cx.listener(move |view, _, window, cx| view.set_language(language, window, cx)),
    )
    .into_any_element()
}

/// One player style, to take or to see is already taken.
fn player_style_choice(view: &AppView, style: PlayerStyle, cx: &mut Context<AppView>) -> AnyElement {
    let selected = view.settings.player_style == style;
    Button::new(SharedString::from(format!(
        "player-style-{}",
        style.name()
    )))
    .label(crate::i18n::tr(view.lang, style.name()))
    .when(selected, |button| button.primary())
    .when(!selected, |button| button.ghost())
    .on_click(cx.listener(move |view, _, _, cx| view.set_player_style(style, cx)))
    .into_any_element()
}

/// One quality, to take or to see is already taken.
fn quality_choice(view: &AppView, quality: Quality, cx: &mut Context<AppView>) -> AnyElement {
    let selected = view.settings.quality == quality;
    Button::new(SharedString::from(format!("quality-{}", quality.level())))
        .label(crate::i18n::tr(view.lang, quality.name()))
        .when(selected, |button| button.primary())
        .when(!selected, |button| button.ghost())
        .on_click(cx.listener(move |view, _, _, cx| view.set_quality(quality, cx)))
        .into_any_element()
}

/// One size the song cache may take, to take or to see is already taken.
fn cache_choice(view: &AppView, mb: u64, label: &'static str, cx: &mut Context<AppView>) -> AnyElement {
    let selected = view.settings.cache_mb == mb;
    Button::new(SharedString::from(format!("cache-{mb}")))
        .label(label)
        .when(selected, |button| button.primary())
        .when(!selected, |button| button.ghost())
        .on_click(cx.listener(move |view, _, _, cx| view.set_cache_limit(mb, cx)))
        .into_any_element()
}

/// A source's settings, under its name.
fn source_block(
    view: &AppView,
    index: usize,
    info: &Info,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let rows: Vec<AnyElement> = info
        .settings
        .iter()
        .map(|setting| setting_row(view, index, setting, theme, cx))
        .collect();
    v_flex()
        .gap_3()
        .child(
            div()
                .text_size(px(19.))
                .font_bold()
                .text_color(theme.foreground)
                .child(info.name.clone()),
        )
        .children(rows)
        .into_any_element()
}

/// What a setting is, what it means, and the control for it.
pub(crate) fn setting_row(
    view: &AppView,
    index: usize,
    setting: &Setting,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let current = view.sources[index].setting(&setting.key);
    let kind = crate::settings::setting_control(setting, &current);
    let edit = view.setting_edit(index, &setting.key);
    let inner = match kind {
        SettingControl::Boolean => boolean_control(view, index, setting, &edit, cx),
        SettingControl::Select => select_control(view, index, setting, &edit, cx),
        SettingControl::Password | SettingControl::Text => text_control(view, index, setting, theme),
    };
    // A password is kept by its buttons, and any typed setting that failed to
    // save offers to try again or put it back, as `ui_source_settings.go`
    // shows its actions.
    let control = if kind == SettingControl::Password
        || (kind != SettingControl::Text && edit.failed)
    {
        v_flex()
            .w_full()
            .items_end()
            .gap_2()
            .child(inner)
            .child(typed_actions(view, index, setting, &edit, cx))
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
    if kind == SettingControl::Text || kind == SettingControl::Password {
        section_wide(&setting.label, &detail, control, theme)
    } else {
        section(&setting.label, &detail, control, theme)
    }
}

/// A text or password setting, in the field made for it.
fn text_control(view: &AppView, index: usize, setting: &Setting, theme: &Theme) -> AnyElement {
    match view.setting_input(index, &setting.key) {
        Some(input) => div()
            .h(px(32.))
            .w_full()
            .rounded(px(8.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.muted)
            .flex()
            .items_center()
            .px(px(8.))
            .child(
                Input::new(input)
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .w_full()
                    .text_size(px(13.)),
            )
            .into_any_element(),
        None => div().into_any_element(),
    }
}

/// Save changes and Discard changes for a typed setting: both wait while the
/// value is saving or matches what the source holds, unless the last save
/// failed.
fn typed_actions(
    view: &AppView,
    index: usize,
    setting: &Setting,
    edit: &SettingEdit,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let disabled = edit.saving || (!edit.failed && edit.value == edit.source);
    let key = setting.key.clone();
    let save_key = key.clone();
    h_flex()
        .gap_2()
        .child(
            Button::new(SharedString::from(format!("setting-{index}-{key}-save")))
                .label(view.t("Save changes"))
                .primary()
                .disabled(disabled)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.keep_typed_setting(index, &save_key, cx)
                }))
                .into_any_element(),
        )
        .child(
            Button::new(SharedString::from(format!("setting-{index}-{key}-discard")))
                .label(view.t("Discard changes"))
                .ghost()
                .disabled(disabled)
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.discard_typed_setting(index, &key, window, cx)
                }))
                .into_any_element(),
        )
        .into_any_element()
}

/// A setting that is on or off.
fn boolean_control(
    view: &AppView,
    index: usize,
    setting: &Setting,
    edit: &SettingEdit,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let key = setting.key.clone();
    let on = edit.value == "true";
    Button::new(SharedString::from(format!("setting-{index}-{key}")))
        .label(if on { view.t("On") } else { view.t("Off") })
        .when(on, |button| button.primary())
        .when(!on, |button| button.ghost())
        .disabled(edit.saving)
        .on_click(cx.listener(move |view, _, _, cx| {
            let value = if on { "false" } else { "true" };
            view.set_typed_setting(index, &key, value, cx)
        }))
        .into_any_element()
}

/// A setting chosen from its options, each shown by its own label; an
/// unlisted current value shows first as `Current value [x]`.
fn select_control(
    view: &AppView,
    index: usize,
    setting: &Setting,
    edit: &SettingEdit,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let key = setting.key.clone();
    let options: Vec<AnyElement> = crate::settings::select_choices(setting, &edit.value, view.lang)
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
                    button
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.set_typed_setting(index, &key, &value, cx)
                        }))
                        .into_any_element()
                }
                None => button.into_any_element(),
            }
        })
        .collect();
    h_flex().gap_1().flex_wrap().children(options).into_any_element()
}

/// A choice's name and what it means, with the control to take it.
fn section(title: &str, detail: &str, control: AnyElement, theme: &Theme) -> AnyElement {
    let hover = theme.muted;
    h_flex()
        .items_center()
        .gap_6()
        .px(px(14.))
        .py(px(12.))
        .rounded(px(10.))
        .hover(move |row| row.bg(hover))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_semibold()
                        .text_color(theme.foreground)
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.muted_foreground)
                        .child(detail.to_string()),
                ),
        )
        .child(div().flex_shrink_0().child(control))
        .into_any_element()
}

/// A typed setting gets the full width for its field: long notes, tokens and
/// URLs stay inside the card instead of being cut off at a 240px edge.
fn section_wide(title: &str, detail: &str, control: AnyElement, theme: &Theme) -> AnyElement {
    let hover = theme.muted;
    v_flex()
        .w_full()
        .min_w_0()
        .gap_1()
        .px(px(14.))
        .py(px(12.))
        .rounded(px(10.))
        .hover(move |row| row.bg(hover))
        .child(
            div()
                .text_size(px(13.5))
                .font_semibold()
                .text_color(theme.foreground)
                .child(title.to_string()),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_size(px(12.))
                .text_color(theme.muted_foreground)
                .child(detail.to_string()),
        )
        .child(div().w_full().min_w_0().mt(px(6.)).child(control))
        .into_any_element()
}
