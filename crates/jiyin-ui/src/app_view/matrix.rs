use super::*;

/// Themes shown in the matrix: (dark?, i18n title key).
pub(crate) const MATRIX_THEMES: [(bool, &str); 2] = [(false, "Light theme"), (true, "Dark theme")];


/// Control kinds depicted in every state cell, in audit order.
pub(crate) const MATRIX_CONTROLS: [&str; 5] = ["Button", "Icon button", "List row", "Switch", "Input"];


/// The semantic token for a state's sample fill.
pub(crate) fn matrix_state_fill(theme: &crate::SemanticColors, state: ControlState) -> u32 {
    match state {
        ControlState::Default => theme.surface2,
        ControlState::Hover => theme.state_hover,
        ControlState::Pressed => theme.state_pressed,
        ControlState::Selected => theme.state_selected,
        ControlState::Disabled => theme.surface2,
        ControlState::Focus => theme.surface2,
    }
}


/// The semantic token for a state's sample text / icon color.
pub(crate) fn matrix_state_text(theme: &crate::SemanticColors, state: ControlState) -> u32 {
    match state {
        ControlState::Selected => theme.accent_text,
        ControlState::Disabled => theme.text_tertiary,
        _ => theme.text_primary,
    }
}


pub(crate) fn matrix_theme(dark: bool) -> &'static crate::SemanticColors {
    if dark {
        &crate::DARK_SEMANTIC
    } else {
        &crate::LIGHT_SEMANTIC
    }
}


/// The i18n display key for a control state. `ControlState::name()` returns the
/// lowercase semantic id (`"default"` …), while the registered bilingual keys use
/// capitalized display names; map them here so the single source stays the enum.
pub(crate) fn matrix_state_label_key(state: ControlState) -> &'static str {
    match state {
        ControlState::Default => "Normal",
        ControlState::Hover => "Hover",
        ControlState::Pressed => "Pressed",
        ControlState::Selected => "Selected",
        ControlState::Disabled => "Disabled",
        ControlState::Focus => "Focus",
    }
}


/// The dev-only state matrix page: six states × two themes, read-only.
pub(crate) fn render_state_matrix(
    view: &mut AppView,
    _window: &mut Window,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let lang = view.lang;
    let theme = cx.theme().clone();
    let sections: Vec<AnyElement> = MATRIX_THEMES
        .into_iter()
        .map(|(dark, title_key)| {
            let sem = matrix_theme(dark);
            let title = i18n::tr(lang, title_key);
            let columns: Vec<AnyElement> = ControlState::ALL
                .iter()
                .map(|&state| {
                    let fill = semantic_color(matrix_state_fill(sem, state));
                    let ink = semantic_color(matrix_state_text(sem, state));
                    let ring = semantic_color(sem.focus_ring);
                    let border = semantic_color(sem.border);
                    let surface1 = semantic_color(sem.surface1);
                    let state_label = i18n::tr(lang, matrix_state_label_key(state));
                    let samples: Vec<AnyElement> = MATRIX_CONTROLS
                        .into_iter()
                        .map(|control| {
                            let label = i18n::tr(lang, control);
                            match control {
                                "Button" => h_flex()
                                    .h(px(28.))
                                    .px(px(10.))
                                    .rounded(px(8.))
                                    .bg(fill)
                                    .text_color(ink)
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(12.))
                                    .child(label.to_string())
                                    .into_any_element(),
                                "Icon button" => div()
                                    .h(px(28.))
                                    .w(px(28.))
                                    .rounded(px(8.))
                                    .bg(fill)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        div()
                                            .h(px(10.))
                                            .w(px(10.))
                                            .rounded_full()
                                            .bg(ink),
                                    )
                                    .into_any_element(),
                                "List row" => h_flex()
                                    .h(px(28.))
                                    .px(px(8.))
                                    .w_full()
                                    .rounded(px(8.))
                                    .bg(fill)
                                    .text_color(ink)
                                    .items_center()
                                    .text_size(px(12.))
                                    .child(label.to_string())
                                    .into_any_element(),
                                "Switch" => h_flex()
                                    .h(px(16.))
                                    .w(px(30.))
                                    .rounded_full()
                                    .bg(fill)
                                    .items_center()
                                    .px(px(3.))
                                    .child(
                                        div()
                                            .h(px(10.))
                                            .w(px(10.))
                                            .rounded_full()
                                            .bg(ink),
                                    )
                                    .into_any_element(),
                                _ => h_flex()
                                    .h(px(28.))
                                    .px(px(8.))
                                    .w_full()
                                    .rounded(px(8.))
                                    .border_1()
                                    .border_color(border)
                                    .bg(surface1)
                                    .text_color(ink)
                                    .items_center()
                                    .text_size(px(12.))
                                    .child(label.to_string())
                                    .into_any_element(),
                            }
                        })
                        .collect();
                    let mut cell = v_flex().gap(px(8.)).w(px(156.)).min_w_0().p(px(8.));
                    // Focus state: the focus ring is drawn; fill stays unchanged.
                    cell = cell
                        .rounded(px(8.))
                        .when(state == ControlState::Focus, |c| c.border_1().border_color(ring))
                        .when(state != ControlState::Focus, |c| c.border_1().border_color(border));
                    cell = cell
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_medium()
                                .text_color(ink)
                                .child(state_label.to_string()),
                        )
                        .children(samples);
                    cell.into_any_element()
                })
                .collect();
            v_flex()
                .gap(px(10.))
                .child(
                    div()
                        .text_size(px(15.))
                        .font_bold()
                        .text_color(theme.foreground)
                        .child(title.to_string()),
                )
                .child(h_flex().gap(px(10.)).children(columns))
                .into_any_element()
        })
        .collect();

    let heading = i18n::tr(lang, "State Matrix (Dev)");
    let subtitle = i18n::tr(
        lang,
        "Read-only audit: six control states across light and dark themes; only reachable from the dev shortcut.",
    );
    div()
        .size_full()
        .child(
            div()
                .id("r4-state-matrix-scroll")
                .overflow_y_scroll()
                .child(
                    v_flex()
                        .pt(px(TOP_BAR_HEIGHT + 12.))
                        .pb(px(24.))
                        .px(px(24.))
                        .gap(px(18.))
                        .child(
                            v_flex()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .text_size(px(20.))
                                        .font_bold()
                                        .text_color(theme.foreground)
                                        .child(heading.to_string()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme.muted_foreground)
                                        .child(subtitle.to_string()),
                                ),
                        )
                        .children(sections),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::matrix_state_label_key;
    use crate::components::ControlState;
    use crate::i18n;
    use crate::settings::Language;

    #[test]
    fn state_matrix_labels_translate_in_chinese_and_keep_english() {
        let expected_zh = [
            (ControlState::Default, "默认"),
            (ControlState::Hover, "悬停"),
            (ControlState::Pressed, "按下"),
            (ControlState::Selected, "选中"),
            (ControlState::Disabled, "禁用"),
            (ControlState::Focus, "焦点"),
        ];
        assert_eq!(ControlState::ALL.len(), expected_zh.len());
        for (state, zh) in expected_zh {
            let key = matrix_state_label_key(state);
            // English: `tr` returns the English display key itself.
            assert_eq!(i18n::tr(Language::English, key), key);
            // Chinese: the resolved label differs from the English key and carries the expected Chinese.
            let zh_label = i18n::tr(Language::Chinese, key);
            assert_ne!(zh_label, key);
            assert!(zh_label.contains(zh), "expected {zh_label} to contain {zh}");
        }
    }
}
