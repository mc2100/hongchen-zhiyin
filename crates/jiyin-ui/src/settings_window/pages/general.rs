use super::*;

impl SettingsWindow {
    /// Uses what was typed into the cover field: a percentage from 10 to 200,
    /// ignoring anything else; text is put back to what is in force.
    pub(in crate::settings_window) fn commit_cover_input(
        &mut self,
        input: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw = input.read(cx).value().to_string();
        let trimmed = raw.trim().trim_end_matches('%').trim();
        let current = self.app.read(cx).settings.cover_scale;
        if let Ok(percent) = trimmed.parse::<u32>() {
            let percent = crate::settings::clamp_cover_scale(percent);
            let app = self.app.clone();
            app.update(cx, |view, cx| view.set_cover_scale(percent, cx));
            input.update(cx, |state, cx| {
                state.set_value(percent.to_string(), window, cx)
            });
        } else {
            input.update(cx, |state, cx| {
                state.set_value(current.to_string(), window, cx)
            });
        }
        self.cover_custom_open = false;
        cx.notify();
    }
    /// Picks the typeface for `which` from the fonts installed in Windows.
    pub(in crate::settings_window) fn font_family_control(
        &self,
        which: &'static str,
        current: String,
        lang: Language,
        _theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown = if current.is_empty() {
            i18n::tr(lang, "System").to_string()
        } else {
            current
        };
        // Keep the pill from pushing the row wider than its card.
        let shown: String = if shown.chars().count() > 26 {
            let mut cut: String = shown.chars().take(25).collect();
            cut.push('…');
            cut
        } else {
            shown
        };
        Button::new(SharedString::from(format!("font-open-{which}")))
            .label(SharedString::from(shown))
            .ghost()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.font_picker = Some(which);
                this.font_filter
                    .update(cx, |state, cx| state.set_value("", window, cx));
                cx.notify();
            }))
            .into_any_element()
    }
    /// The three weight pills (light, regular, bold) for one of the three
    /// places. Picking one saves it, pushes it into the theme/slots and
    /// repaints both this window and the main window at once.
    pub(in crate::settings_window) fn weight_control(&self, which: &'static str, weight: u16, cx: &mut Context<Self>) -> AnyElement {
        let weight = crate::settings::clamp_font_weight(weight);
        let lang = self.app.read(cx).lang;
        let tiers = [
            (crate::settings::FONT_WEIGHT_LIGHT, i18n::tr(lang, "Light Weight")),
            (crate::settings::FONT_WEIGHT_REGULAR, i18n::tr(lang, "Regular Weight")),
            (crate::settings::FONT_WEIGHT_BOLD, i18n::tr(lang, "Bold Weight")),
        ];
        let choices: Vec<AnyElement> = tiers
            .into_iter()
            .map(|(choice, label)| {
                let selected = weight == choice;
                let app = self.app.clone();
                Button::new(SharedString::from(format!("font-weight-{which}-{choice}")))
                    .label(SharedString::from(label))
                    .when(selected, |button| button.primary())
                    .when(!selected, |button| button.ghost())
                    .on_click(cx.listener(move |_, _, _, cx| {
                        app.update(cx, |view, cx| view.set_font_weight(which, choice, cx));
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        h_flex().gap(px(4.)).children(choices).into_any_element()
    }
    /// The dialog that lists the installed fonts, with a filter field and a
    /// way back to the system font. Clicking the dimmed area closes it.
    pub(in crate::settings_window) fn font_picker_overlay(
        &self,
        which: &'static str,
        theme: &Theme,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (current, ui_choice) = {
            let app = self.app.read(cx);
            let current = match which {
                "lyrics" => app.settings.lyrics_font.clone(),
                "stage" => app.settings.stage_font.clone(),
                "floating" => app.settings.floating.font_family.clone(),
                "heavy" => app.settings.floating.heavy_stage_font.clone(),
                _ => app.settings.ui_font.clone(),
            };
            (current, app.lang)
        };
        let title = match which {
            "lyrics" => i18n::tr(lang, "Lyrics Font"),
            "stage" => i18n::tr(lang, "Stage Font"),
            "floating" => i18n::tr(lang, "Floating Lyrics Font"),
            "heavy" => i18n::tr(lang, "Heavy Stage Lyrics Font"),
            _ => i18n::tr(lang, "Interface Font"),
        };
        let query = self.font_filter.read(cx).value().trim().to_lowercase();
        let fonts: Vec<String> = crate::fonts::installed(cx)
            .into_iter()
            .filter(|name| query.is_empty() || name.to_lowercase().contains(&query))
            .collect();
        let mut rows: Vec<AnyElement> = Vec::with_capacity(fonts.len() + 1);
        let app = self.app.clone();
        rows.push(
            div()
                .id("font-pick-system")
                .h_flex()
                .w_full()
                .px(px(12.))
                .py(px(8.))
                .gap(px(8.))
                .items_center()
                .rounded(px(7.))
                .cursor_pointer()
                .when(current.is_empty(), |row| row.bg(theme.muted))
                .when(!current.is_empty(), |row| row.hover(|row| row.bg(theme.muted)))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme.foreground)
                        .child(i18n::tr(lang, "System")),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme.muted_foreground)
                        .child(i18n::tr(ui_choice, "Windows UI font")),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let app = this.app.clone();
                    if which == "floating" {
                        app.update(cx, |view, cx| {
                            view.update_floating(cx, |s| s.font_family = String::new())
                        });
                    } else if which == "heavy" {
                        app.update(cx, |view, cx| {
                            view.update_floating(cx, |s| s.heavy_stage_font = String::new())
                        });
                    } else {
                        app.update(cx, |view, cx| view.set_font_family(which, String::new(), cx));
                    }
                    this.font_picker = None;
                    cx.notify();
                }))
                .into_any_element(),
        );
        for (index, name) in fonts.into_iter().enumerate() {
            let selected = current == name;
            let picked = name.clone();
            let app = app.clone();
            rows.push(
                div()
                    .id(("font-pick", index))
                    .h_flex()
                    .w_full()
                    .px(px(12.))
                    .py(px(8.))
                    .items_center()
                    .rounded(px(7.))
                    .cursor_pointer()
                    .when(selected, |row| row.bg(theme.muted))
                    .when(!selected, |row| row.hover(|row| row.bg(theme.muted)))
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(theme.foreground)
                            .font_family(name.clone())
                            .child(name),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if which == "floating" {
                            let picked = picked.clone();
                            app.update(cx, |view, cx| {
                                view.update_floating(cx, |s| s.font_family = picked.clone())
                            });
                        } else if which == "heavy" {
                            let picked = picked.clone();
                            app.update(cx, |view, cx| {
                                view.update_floating(cx, |s| s.heavy_stage_font = picked.clone())
                            });
                        } else {
                            app.update(cx, |view, cx| {
                                view.set_font_family(which, picked.clone(), cx)
                            });
                        }
                        this.font_picker = None;
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        div()
            .id("font-picker-backdrop")
            .absolute()
            .inset_0()
            .bg(gpui::Hsla::from(gpui::Rgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.35,
            }))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.font_picker = None;
                    cx.notify();
                }),
            )
            .child(
                v_flex()
                    .w(px(380.))
                    .max_h(px(520.))
                    .gap(px(10.))
                    .p(px(14.))
                    .rounded(px(12.))
                    .bg(theme.background)
                    .border_1()
                    .border_color(theme.border)
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_bold()
                                    .text_color(theme.foreground)
                                    .child(format!("{} · {}", i18n::tr(lang, "Pick a Font"), title)),
                            )
                            .child(
                                div()
                                    .id("font-picker-close")
                                    .size(px(22.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(6.))
                                    .cursor_pointer()
                                    .hover(|b| b.bg(theme.muted))
                                    .child(
                                        Icon::new(IconName::X)
                                            .size(px(13.))
                                            .text_color(theme.muted_foreground),
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.font_picker = None;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.muted)
                            .px(px(6.))
                            .child(
                                Input::new(&self.font_filter)
                                    .appearance(false)
                                    .bordered(false)
                                    .focus_bordered(false)
                                    .text_size(px(13.))
                                    .w_full(),
                            ),
                    )
                    .child(
                        v_flex()
                            .id("font-picker-list")
                            .w_full()
                            .flex_1()
                            .min_h_0()
                            .gap(px(1.))
                            .overflow_y_scroll()
                            .children(rows),
                    ),
            )
            .into_any_element()
    }
}
