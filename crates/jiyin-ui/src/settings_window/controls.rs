use super::*;

/// The window's close button: the only one MyGo leaves its settings window.
pub(in crate::settings_window) fn close_button(theme: &Theme, cx: &mut Context<SettingsWindow>) -> AnyElement {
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
pub(in crate::settings_window) fn group(title: &str, card: AnyElement, theme: &Theme) -> AnyElement {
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
pub(in crate::settings_window) fn card(rows: Vec<AnyElement>, theme: &Theme) -> AnyElement {
    v_flex()
        .w_full()
        .flex_shrink_0()
        .rounded(px(12.))
        .border_1()
        .border_color(theme.border)
        .overflow_hidden()
        .children(rows)
        .into_any_element()
}

/// Width reserved for the control column on every settings row. It is fixed
/// on purpose, not tuned per control: the description column keeps the same
/// width whether the control shows a button, a switch, or an input.
pub(in crate::settings_window) const CONTROL_RAIL_WIDTH: f32 = 304.;

/// One setting: what it is, what it means, and the control for it.
pub(in crate::settings_window) fn row(label: &str, detail: &str, control: AnyElement, theme: &Theme) -> AnyElement {
    h_flex()
        .w_full()
        .flex_shrink_0()
        .min_h(px(56.))
        .px(px(16.))
        .py(px(14.))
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
        .child(
            // Every row's control lives in a fixed-size rail. Controls that
            // morph between two layouts (a button becoming an input, a switch
            // changing labels) must never change the width available to the
            // description column: otherwise the text rewraps and the whole
            // card jumps down the moment the control is opened.
            h_flex()
                .w(px(CONTROL_RAIL_WIDTH))
                .min_h(px(32.))
                .flex_shrink_0()
                .items_center()
                .justify_end()
                .child(control),
        )
        .into_any_element()
}

/// A cache size in MB as a short editable GB value: "2", "3.5".
pub(in crate::settings_window) fn cache_gb_text(mb: u64) -> String {
    let gb = mb as f32 / 1024.0;
    let mut text = format!("{gb:.2}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if text.is_empty() {
        "0".into()
    } else {
        text
    }
}

/// How a custom cache size reads on its pill: whole GB when it divides
/// evenly, otherwise the exact MB value.
pub(in crate::settings_window) fn cache_size_text(mb: u64) -> String {
    if mb >= 1024 && mb % 1024 == 0 {
        format!("{} GB", mb / 1024)
    } else {
        format!("{mb} MB")
    }
}

/// A fixed-width centered numeric/short text field: the one shared control
/// behind every floating-page number box and every playback-background input.
pub(in crate::settings_window) fn flat_input_box(input: &Entity<InputState>, width: f32, theme: &Theme) -> AnyElement {
    div()
        .w(px(width))
        .flex_shrink_0()
        .child(flat_field(
            Input::new(input).w_full().text_align(TextAlign::Center),
            theme,
        ))
        .into_any_element()
}

/// A flat input field matching the settings search box: rounded muted well,
/// no inner border, and no focus ring. All text fields in the app share this
/// look instead of drawing a red ring around the caret.
pub(in crate::settings_window) fn flat_field(input: Input, theme: &Theme) -> AnyElement {
    div()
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
            input
                .appearance(false)
                .bordered(false)
                .focus_bordered(false)
                .w_full()
                .text_size(px(13.)),
        )
        .into_any_element()
}

/// The one switch used across settings, built on gpui-kit's native `Switch`:
/// a real sliding thumb with a spring from the kit's motion tokens. It is
/// controlled: the callback receives the requested state and the owner saves
/// it, then the observing window redraws with the new checked value.
pub(in crate::settings_window) fn native_switch(
    id: SharedString,
    checked: bool,
    disabled: bool,
    theme: &Theme,
    app: Entity<AppView>,
    on_change: impl Fn(&mut AppView, bool, &mut Context<AppView>) + 'static,
) -> AnyElement {
    Switch::new(id)
        .checked(checked)
        .disabled(disabled)
        .color(theme.primary)
        .on_change(move |next, _window, cx| {
            let next = *next;
            app.update(cx, |view, cx| on_change(view, next, cx));
        })
        .into_any_element()
}
