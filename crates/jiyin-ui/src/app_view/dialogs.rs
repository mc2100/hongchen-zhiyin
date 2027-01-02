use super::*;

/// The dialog asking for a playlist's name: a new one's, or the new name of
/// the playlist `rename`, with the song to add to a new one if `add` is set.
#[derive(Clone)]
pub(crate) struct NamingDialog {
    pub(crate) rename: Option<String>,
    pub(crate) add: Option<Track>,
    pub(crate) busy: bool,
}


/// The dialog asking whether to delete one of the listener's playlists.
#[derive(Clone)]
pub(crate) struct DeletingDialog {
    pub(crate) id: String,
    pub(crate) name: String,
}


/// Signing in to a source, which does it its own way, in the listener's
/// browser or wherever, which can take minutes.
#[derive(Clone, Default)]
pub(crate) struct SignInDialog {
    pub(crate) source: usize,
    pub(crate) waiting: bool,
    /// Once waiting has lasted the settle time, or the source sent a prompt:
    /// a sign-in that answers at once does not flash its wait.
    pub(crate) settled: bool,
    pub(crate) err: String,
    pub(crate) prompt: SignInPrompt,
    pub(crate) gen: u64,
}


/// The dialog asking for a playlist's name, as `playlistNameDialog` in
/// `ui_playlistedit.go` draws it: a panel over a dimmed window.
pub(crate) fn naming_dialog(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let Some(naming) = view.naming.clone() else {
        return div().into_any_element();
    };
    let title = if naming.rename.is_some() {
        view.t("Rename Playlist")
    } else {
        view.t("New Playlist")
    };
    let label = view.t("Playlist Name");
    let cancel = view.t("Cancel");
    let submit = if naming.rename.is_some() {
        view.t("Save")
    } else if naming.busy {
        view.t("Creating…")
    } else {
        view.t("Create")
    };
    let blank = view.naming_input.read(cx).value().trim().is_empty();
    let disabled = blank || naming.busy;
    let panel = v_flex()
        .id("playlist-name")
        .w(px(360.))
        .p(px(24.))
        .gap(px(16.))
        .rounded(px(18.))
        .bg(theme.background)
        .border_1()
        .border_color(theme.border)
        .shadow(vec![
            BoxShadow::new(px(0.), px(24.), crate::sidebar::ink(0, 0, 0, 0.4))
                .blur_radius(px(60.))
                .spread_radius(px(-12.)),
        ])
        .occlude()
        .capture_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                view.close_naming(cx);
                cx.stop_propagation();
            }
        }))
        .child(
            div()
                .text_size(px(17.))
                .font_bold()
                .text_color(theme.foreground)
                .child(title),
        )
        .child(
            v_flex()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_medium()
                        .text_color(theme.muted_foreground)
                        .child(label),
                )
                .child(
                    div().h(px(32.)).w_full().rounded(px(8.)).border_1()
                        .border_color(theme.border).bg(theme.muted)
                        .flex().items_center().px(px(8.))
                        .child(
                            Input::new(&view.naming_input)
                                .appearance(false)
                                .bordered(false)
                                .focus_bordered(false)
                                .w_full()
                                .text_size(px(14.)),
                        ),
                ),
        )
        .child(
            h_flex()
                .justify_end()
                .gap(px(10.))
                .mt(px(2.))
                .child(dialog_button(
                    "playlist-name-cancel",
                    cancel,
                    false,
                    false,
                    theme,
                    cx,
                    |view, cx| view.close_naming(cx),
                ))
                .child(dialog_button(
                    "playlist-name-submit",
                    submit,
                    true,
                    disabled,
                    theme,
                    cx,
                    |view, cx| view.submit_playlist_name(cx),
                )),
        );
    div()
        .id("dialog-backdrop")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(crate::sidebar::ink(0, 0, 0, 0.35))
        .occlude()
        .child(panel)
        .into_any_element()
}


/// The dialog asking about a plugin on its way in, as `installDialog` in
/// `plugin_install.go` draws it: one downloaded or read and not yet allowed,
/// with where it came from and what it asks for; a field to type a GitHub
/// repository in; or one from this computer being opened.
pub(crate) fn plugin_detail_dialog(
    view: &AppView,
    window: &mut Window,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let Some(detail) = view.plugin_detail.clone() else {
        return div().into_any_element();
    };
    let zh = view.lang == Language::Chinese;
    let installed = match detail.kind {
        1 => view.sources.iter().any(|source| {
            source
                .origin_repo()
                .is_some_and(|repo| repo.eq_ignore_ascii_case(&detail.repo))
                || source.info().id.eq_ignore_ascii_case(&detail.id)
                || detail.repo.ends_with(&format!("/{}", source.info().id))
        }),
        2 => crate::style_pack::is_installed(&detail.id),
        4 => crate::style_pack::is_installed(&detail.id),
        _ => crate::folia_mods::installed_mods().iter().any(|m| m.id == detail.id),
    };
    let busy = match detail.kind {
        1 => view.plugin_installing.is_some(),
        2 => view.pack_busy.as_deref() == Some(detail.id.as_str()),
        4 => view.pack_busy.as_deref() == Some(detail.id.as_str()),
        _ => view.folia_mod_busy.as_deref() == Some(detail.id.as_str()),
    };
    let mut panel = v_flex()
        .id("plugin-detail")
        .w(px(560.))
        .max_h(px(720.))
        .p(px(24.))
        .gap(px(12.))
        .rounded(px(18.))
        .bg(theme.background)
        .border_1()
        .border_color(theme.border)
        .shadow(vec![
            BoxShadow::new(px(0.), px(24.), crate::sidebar::ink(0, 0, 0, 0.4))
                .blur_radius(px(60.))
                .spread_radius(px(-12.)),
        ])
        .occlude()
        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.stop_propagation()))
        .capture_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                view.plugin_detail = None;
                cx.notify();
                cx.stop_propagation();
            }
        }));
    if !detail.cover.is_empty() {
        // Panel is 560 wide with 24 padding on each side: 512 logical px.
        // Pass the real drawn size × DPI; `artwork` then applies the global
        // cover-quality percentage and the shared lazy/thumbnail pipeline.
        panel = panel.child(
            div()
                .w_full()
                .h(px(210.))
                .flex_shrink_0()
                .rounded(px(12.))
                .overflow_hidden()
                .bg(theme.muted)
                .child({
                    let dpi = window.scale_factor();
                    let requested = ((512. * dpi.max(1.0)).ceil() as u32).clamp(24, 2048);
                    crate::lazy::art(
                        "plugin-detail-cover",
                        &detail.cover,
                        requested,
                        crate::lazy::ArtSize::Full,
                        |src| {
                            img(src)
                                .size_full()
                                .object_fit(ObjectFit::Cover)
                                .into_any_element()
                        },
                    )
                }),
        );
    }
    let kind_label = match detail.kind {
        1 => if zh { "音源 / 脚本插件" } else { "Audio / Script plugin" },
        2 => if zh { "美化插件" } else { "Beautify plugin" },
        4 => if zh { "舞台组件" } else { "Stage runtime component" },
        _ => if zh { "舞台样式插件" } else { "Stage style mod" },
    };
    let meta = if detail.version.trim().is_empty() {
        format!("{} · {}", kind_label, detail.author)
    } else {
        format!("{} · {} · v{}", kind_label, detail.author, detail.version)
    };
    panel = panel.child(
        v_flex()
            .w_full()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(19.))
                    .font_bold()
                    .text_color(theme.foreground)
                    .child(detail.name.clone()),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(theme.muted_foreground)
                    .child(meta),
            ),
    );
    let description = if detail.description.trim().is_empty() {
        if zh { "暂无简介".to_string() } else { "No description".to_string() }
    } else {
        detail.description.clone()
    };
    panel = panel.child(
        div()
            .id("plugin-detail-description")
            .w_full()
            .max_h(px(250.))
            .overflow_y_scroll()
            .child(
                div()
                    .w_full()
                    .text_size(px(13.5))
                    .line_height(relative(1.6))
                    .text_color(theme.foreground)
                    .child(description),
            ),
    );
    if !detail.links.is_empty() {
        let mut links_col = v_flex().w_full().gap(px(5.));
        for (label, url) in detail.links.clone() {
            if url.trim().is_empty() {
                continue;
            }
            let target = url.clone();
            links_col = links_col.child(
                h_flex()
                    .id(SharedString::from(format!("plugin-detail-link-{}", label)))
                    .w_full()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.75))
                    .on_click(move |_, _, _| {
                        let _ = jiyin_platform::open_url(&target);
                    })
                    .child(
                        div()
                            .flex_shrink_0()
                            .px(px(7.))
                            .py(px(2.))
                            .rounded(px(5.))
                            .bg(theme.muted)
                            .text_size(px(11.5))
                            .text_color(theme.muted_foreground)
                            .child(label),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.5))
                            .text_color(theme.primary)
                            .child(url),
                    ),
            );
        }
        panel = panel.child(
            v_flex()
                .w_full()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_semibold()
                        .text_color(theme.muted_foreground)
                        .child(if zh { "链接" } else { "Links" }),
                )
                .child(links_col),
        );
    }
    let mut buttons = h_flex().w_full().justify_end().gap(px(10.)).mt(px(4.));
    buttons = buttons.child(
        Button::new("plugin-detail-cancel")
            .label(SharedString::from(if zh { "关闭" } else { "Close" }))
            .ghost()
            .on_click(cx.listener(|view, _, _, cx| {
                view.plugin_detail = None;
                cx.notify();
            })),
    );
    if installed {
        buttons = buttons.child(
            div()
                .h(px(36.))
                .px(px(18.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme.muted)
                .text_size(px(14.))
                .font_semibold()
                .text_color(theme.muted_foreground)
                .child(if zh { "已安装" } else { "Installed" }),
        );
    } else {
        let kind = detail.kind;
        let id = detail.id.clone();
        let repo = detail.repo.clone();
        let label = if busy {
            if zh { "下载中…" } else { "Downloading…" }
        } else if zh {
            "安装"
        } else {
            "Install"
        };
        buttons = buttons.child(
            Button::new("plugin-detail-install")
                .label(SharedString::from(label))
                .primary()
                .disabled(busy)
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.plugin_detail = None;
                    match kind {
                        1 => view.install_plugin(&repo, window, cx),
                        2 => view.pack_download(&id, cx),
                        4 => view.pack_download(&id, cx),
                        _ => view.folia_mod_install(id.clone(), cx),
                    }
                })),
        );
    }
    panel = panel.child(buttons);
    div()
        .id("plugin-detail-backdrop")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(crate::sidebar::ink(0, 0, 0, 0.35))
        .occlude()
        .on_click(cx.listener(|view, _, _, cx| {
            view.plugin_detail = None;
            cx.notify();
        }))
        .child(panel)
        .into_any_element()
}


pub(crate) fn plugin_install_dialog(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let lang = view.lang;
    let cancel = view.t("Cancel");
    let busy = view.plugin_installing.is_some();
    let heading = |text: String| {
        div()
            .text_size(px(17.))
            .font_bold()
            .text_color(theme.foreground)
            .child(text)
    };
    let notice = |text: String| {
        div()
            .text_size(px(13.))
            .line_height(px(19.))
            .text_color(theme.muted_foreground)
            .child(text)
    };
    let mut panel = v_flex()
        .id("plugin-install")
        .w(px(380.))
        .p(px(24.))
        .gap(px(10.))
        .rounded(px(18.))
        .bg(theme.background)
        .border_1()
        .border_color(theme.border)
        .shadow(vec![
            BoxShadow::new(px(0.), px(24.), crate::sidebar::ink(0, 0, 0, 0.4))
                .blur_radius(px(60.))
                .spread_radius(px(-12.)),
        ])
        .occlude()
        .capture_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                view.close_plugin_dialog(cx);
                cx.stop_propagation();
            }
        }));
    // The button that lets the plugin in, where the dialog has one: what it
    // says, whether it is disabled, and what it does.
    type DialogAction = fn(&mut AppView, &mut Context<AppView>);
    let mut confirm: Option<(String, bool, DialogAction)> = None;
    if let Some(pending) = &view.plugins.plugin_pending {
        let name = pending.manifest.info.name.clone();
        panel = panel
            .child(heading(i18n::install_question(lang, &name, &pending.version)))
            .child(notice(i18n::install_from(lang, &pending.from())));
        let permissions = &pending.manifest.permissions;
        let reach = if permissions.network.iter().any(|host| host == "*") {
            view.t("Can reach any website").to_string()
        } else if !permissions.network.is_empty() {
            i18n::can_reach(lang, &permissions.network.join(", "))
        } else {
            view.t("Asks for no network").to_string()
        };
        panel = panel.child(notice(reach));
        if !permissions.process.is_empty() {
            panel = panel.child(notice(i18n::programs_warning(lang, &permissions.process.0)));
        }
        confirm = Some((
            i18n::install_plugin(lang, &name),
            busy,
            |view: &mut AppView, cx: &mut Context<AppView>| view.confirm_install(cx),
        ));
    } else if view.plugins.plugin_dialog_github {
        let description =
            view.t("A repository with a plugin, as owner/repo or its address on GitHub");
        let repo = view.plugin_repo.read(cx).value().trim().to_string();
        let disabled = busy || repo.is_empty();
        let action = if busy {
            view.t("Downloading…")
        } else {
            view.t("Install")
        };
        panel = panel
            .child(heading(view.t("Install from GitHub").to_string()))
            .child(notice(description.to_string()))
            .child(
                div().h(px(32.)).w_full().rounded(px(8.)).border_1()
                    .border_color(theme.border).bg(theme.muted)
                    .flex().items_center().px(px(8.))
                    .child(
                        Input::new(&view.plugin_repo)
                            .appearance(false)
                            .bordered(false)
                            .focus_bordered(false)
                            .w_full()
                            .text_size(px(14.)),
                    ),
            );
        confirm = Some((
            action.to_string(),
            disabled,
            |view: &mut AppView, cx: &mut Context<AppView>| view.submit_plugin_repo(cx),
        ));
    } else {
        // One from this computer on its way in, or what went wrong with it.
        panel = panel.child(heading(view.t("Install a Plugin").to_string()));
        if busy {
            panel = panel.child(notice(view.t("Opening the plugin…").to_string()));
        }
    }
    if !view.plugins.plugin_install_error.is_empty() {
        panel = panel.child(
            div()
                .text_size(px(12.5))
                .line_height(px(17.5))
                .text_color(theme.primary)
                .child(view.plugins.plugin_install_error.clone()),
        );
    }
    let mut buttons = h_flex()
        .justify_end()
        .gap(px(10.))
        .mt(px(8.))
        .child(dialog_button(
            "plugin-install-cancel",
            cancel,
            false,
            false,
            theme,
            cx,
            |view, cx| view.close_plugin_dialog(cx),
        ));
    if let Some((label, disabled, act)) = confirm {
        buttons = buttons.child(dialog_button(
            "plugin-install-submit",
            label,
            true,
            disabled,
            theme,
            cx,
            act,
        ));
    }
    div()
        .id("dialog-backdrop")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(crate::sidebar::ink(0, 0, 0, 0.35))
        .occlude()
        .child(panel.child(buttons))
        .into_any_element()
}


/// Asking whether to remove a plugin, as `confirmRemovePlugin` in
/// `plugin_install.go` asks it.
pub(crate) fn deleting_plugin_dialog(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let name = view
        .plugins.deleting_plugin
        .as_ref()
        .map(|(_, name)| name.clone())
        .unwrap_or_default();
    let title = i18n::remove_plugin_question(view.lang, &name);
    let detail =
        view.t("Its folder moves to the Trash. Its settings stay, in case you install it again.");
    let cancel = view.t("Cancel");
    let remove = view.t("Remove");
    let panel = v_flex()
        .id("remove-plugin")
        .w(px(360.))
        .p(px(24.))
        .gap(px(10.))
        .rounded(px(18.))
        .bg(theme.background)
        .border_1()
        .border_color(theme.border)
        .shadow(vec![
            BoxShadow::new(px(0.), px(24.), crate::sidebar::ink(0, 0, 0, 0.4))
                .blur_radius(px(60.))
                .spread_radius(px(-12.)),
        ])
        .occlude()
        .capture_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                view.close_remove_plugin(cx);
                cx.stop_propagation();
            }
        }))
        .child(
            div()
                .text_size(px(17.))
                .font_bold()
                .text_color(theme.foreground)
                .child(title),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_color(theme.muted_foreground)
                .child(detail),
        )
        .child(
            h_flex()
                .justify_end()
                .gap(px(10.))
                .mt(px(8.))
                .child(dialog_button(
                    "remove-plugin-cancel",
                    cancel,
                    false,
                    false,
                    theme,
                    cx,
                    |view, cx| view.close_remove_plugin(cx),
                ))
                .child(dialog_button(
                    "remove-plugin-confirm",
                    remove,
                    true,
                    false,
                    theme,
                    cx,
                    |view, cx| view.confirm_remove_plugin(cx),
                )),
        );
    // Like the other dialogs, a dimmed sheet over the whole window with the
    // panel in the middle instead of a row inside the layout that shoves the
    // player bar around.
    div()
        .id("dialog-backdrop")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(crate::sidebar::ink(0, 0, 0, 0.35))
        .occlude()
        .child(panel)
        .into_any_element()
}


/// The dialog asking whether to delete one of the listener's playlists, as
/// `deletePlaylistDialog` in `ui_playlistedit.go` draws it.
pub(crate) fn deleting_dialog(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let Some(deleting) = view.deleting.clone() else {
        return div().into_any_element();
    };
    let title = view.t("Delete Playlist");
    let message = i18n::delete_playlist_question(view.lang, &deleting.name);
    let cancel = view.t("Cancel");
    let confirm = view.t("Delete");
    let panel = v_flex()
        .id("playlist-delete")
        .w(px(360.))
        .p(px(24.))
        .gap(px(8.))
        .rounded(px(18.))
        .bg(theme.background)
        .border_1()
        .border_color(theme.border)
        .shadow(vec![
            BoxShadow::new(px(0.), px(24.), crate::sidebar::ink(0, 0, 0, 0.4))
                .blur_radius(px(60.))
                .spread_radius(px(-12.)),
        ])
        .occlude()
        .capture_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                view.close_deleting(cx);
                cx.stop_propagation();
            }
        }))
        .child(
            div()
                .text_size(px(17.))
                .font_bold()
                .text_color(theme.foreground)
                .child(title),
        )
        .child(
            div()
                .text_size(px(13.))
                .line_height(px(19.))
                .text_color(theme.muted_foreground)
                .child(message),
        )
        .child(
            h_flex()
                .justify_end()
                .gap(px(10.))
                .mt(px(8.))
                .child(dialog_button(
                    "playlist-delete-cancel",
                    cancel,
                    false,
                    false,
                    theme,
                    cx,
                    |view, cx| view.close_deleting(cx),
                ))
                .child(dialog_button(
                    "playlist-delete-submit",
                    confirm,
                    true,
                    false,
                    theme,
                    cx,
                    |view, cx| view.delete_chosen(cx),
                )),
        );
    div()
        .id("dialog-backdrop")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(crate::sidebar::ink(0, 0, 0, 0.35))
        .occlude()
        .child(panel)
        .into_any_element()
}


/// The dialog saying which source the listener signs in to while it waits for
/// them there, as `signInDialog` in `ui_account.go` draws it.
pub(crate) fn sign_in_dialog(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let Some(dialog) = view.sign_in.clone() else {
        return div().into_any_element();
    };
    let source_name = view
        .infos
        .get(dialog.source)
        .map(|info| info.name.clone())
        .unwrap_or_default();
    let title = i18n::sign_in_to(view.lang, &source_name);
    let has_prompt = dialog
        .prompt
        .text
        .as_deref()
        .is_some_and(|text| !text.is_empty())
        || dialog
            .prompt
            .qr
            .as_deref()
            .is_some_and(|qr| !qr.is_empty());
    // Before the settle time, a sign-in with nothing to show yet does not
    // flash its waiting text.
    let waiting = dialog.waiting && (dialog.settled || has_prompt);
    let text = if !dialog.err.is_empty() {
        dialog.err.clone()
    } else if waiting && dialog
        .prompt
        .text
        .as_deref()
        .is_some_and(|text| !text.is_empty())
    {
        dialog.prompt.text.clone().unwrap_or_default()
    } else if waiting {
        view.t("Waiting for you to finish signing in…").to_string()
    } else {
        view.t("You'll finish signing in with the plugin, on a page it opens.")
            .to_string()
    };
    let qr = if waiting && dialog.err.is_empty() {
        dialog
            .prompt
            .qr
            .as_deref()
            .filter(|qr| !qr.is_empty())
            .and_then(qr_matrix)
    } else {
        None
    };
    let cancel = view.t("Cancel");
    let submit = view.t("Sign In");
    let mut children: Vec<AnyElement> = vec![div()
        .text_size(px(17.))
        .font_bold()
        .text_color(theme.foreground)
        .child(title)
        .into_any_element()];
    children.push(
        div()
            .text_size(px(13.))
            .line_height(px(19.))
            .text_color(theme.muted_foreground)
            .child(text)
            .into_any_element(),
    );
    if let Some((width, bits)) = qr {
        let ink = colour(0x141416);
        let qr_box = canvas(
            |_, _, _| {},
            move |area, _, window, _| {
                let n = width as f32;
                let total = f32::from(area.size.width).min(f32::from(area.size.height));
                let pad = 14.0;
                let cell = (total - 2.0 * pad) / n;
                let x0 = f32::from(area.origin.x) + (f32::from(area.size.width) - cell * n) / 2.0;
                let y0 = f32::from(area.origin.y) + (f32::from(area.size.height) - cell * n) / 2.0;
                for y in 0..width {
                    for x in 0..width {
                        if bits[y * width + x] {
                            let bounds = Bounds::new(
                                point(px(x0 + x as f32 * cell), px(y0 + y as f32 * cell)),
                                size(px(cell + 0.3), px(cell + 0.3)),
                            );
                            window.paint_quad(fill(bounds, ink));
                        }
                    }
                }
            },
        )
        .size(px(208.));
        children.push(
            h_flex()
                .justify_center()
                .my(px(2.))
                .child(
                    div()
                        .size(px(208.))
                        .rounded(px(12.))
                        .bg(colour(0xffffff))
                        .child(qr_box),
                )
                .into_any_element(),
        );
    }
    children.push(
        h_flex()
            .justify_end()
            .gap(px(10.))
            .mt(px(8.))
            .child(dialog_button(
                "sign-in-cancel",
                cancel,
                false,
                false,
                theme,
                cx,
                |view, cx| view.close_sign_in(cx),
            ))
            .when(!waiting, |row| {
                row.child(dialog_button(
                    "sign-in-submit",
                    submit,
                    true,
                    false,
                    theme,
                    cx,
                    |view, cx| view.start_sign_in(cx),
                ))
            })
            .into_any_element(),
    );
    let panel = v_flex()
        .id("sign-in")
        .w(px(360.))
        .p(px(24.))
        .gap(px(10.))
        .rounded(px(18.))
        .bg(theme.background)
        .border_1()
        .border_color(theme.border)
        .shadow(vec![
            BoxShadow::new(px(0.), px(24.), crate::sidebar::ink(0, 0, 0, 0.4))
                .blur_radius(px(60.))
                .spread_radius(px(-12.)),
        ])
        .occlude()
        .capture_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                view.close_sign_in(cx);
                cx.stop_propagation();
            }
        }))
        .children(children);
    div()
        .id("dialog-backdrop")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(crate::sidebar::ink(0, 0, 0, 0.35))
        .occlude()
        .child(panel)
        .into_any_element()
}


/// The modules of a QR code, row by row, or nothing where what is to be shown
/// can't be encoded.
pub(crate) fn qr_matrix(text: &str) -> Option<(usize, Vec<bool>)> {
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M)
        .ok()?;
    let width = code.width();
    let colors = code.to_colors();
    let bits = colors
        .into_iter()
        .map(|color| color == qrcode::types::Color::Dark)
        .collect();
    Some((width, bits))
}


/// A pill button of a dialog, as `pillButton` in `ui_kit.go` draws one:
/// accent for what does the thing, subtle for what closes it.
pub(crate) fn dialog_button(
    id: &'static str,
    label: impl Into<SharedString>,
    primary: bool,
    disabled: bool,
    theme: &Theme,
    cx: &mut Context<AppView>,
    act: fn(&mut AppView, &mut Context<AppView>),
) -> AnyElement {
    let label: SharedString = label.into();
    let (bg, fg, hover) = if primary {
        (theme.primary, theme.primary_foreground, theme.primary_hover)
    } else {
        (theme.muted, theme.foreground, theme.secondary_active)
    };
    div()
        .id(id)
        .h(px(36.))
        .px(px(18.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(bg)
        .text_color(fg)
        .text_size(px(14.))
        .font_semibold()
        .when(disabled, |button| button.opacity(0.5))
        .when(!disabled, |button| {
            button
                .cursor_pointer()
                .hover(move |button| button.bg(hover))
                .on_click(cx.listener(move |view, _, _, cx| act(view, cx)))
        })
        .child(label)
        .into_any_element()
}


impl AppView {

    /// Asks for the name of a playlist to make, adding `add` to it if set, as
    /// `newPlaylist` in `ui_playlistedit.go` does.
    pub(crate) fn open_new_playlist(&mut self, add: Option<Track>, cx: &mut Context<Self>) {
        if !self.sources[self.active].can("createPlaylist") {
            return;
        }
        self.naming = Some(NamingDialog {
            rename: None,
            add,
            busy: false,
        });
        cx.notify();
    }


    /// Asks for a new name for the listener's playlist `id`, as `startRename`
    /// in `ui_playlistedit.go` does.
    pub(crate) fn start_rename(&mut self, id: String, cx: &mut Context<Self>) {
        if !self.editable(&id) {
            return;
        }
        self.naming = Some(NamingDialog {
            rename: Some(id),
            add: None,
            busy: false,
        });
        cx.notify();
    }


    /// Puts away the playlist name dialog.
    pub(crate) fn close_naming(&mut self, cx: &mut Context<Self>) {
        self.naming = None;
        cx.notify();
    }


    /// Makes the playlist named in the dialog, or renames one: at once in the
    /// app, as its source may refuse, when renaming, as `submitName` in
    /// `ui_playlistedit.go` does.
    pub(crate) fn submit_playlist_name(&mut self, cx: &mut Context<Self>) {
        let Some(naming) = self.naming.clone() else {
            return;
        };
        if naming.busy {
            return;
        }
        let name = self.naming_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        let source_index = self.active;
        let Some(source) = self.sources.get(source_index).cloned() else {
            return;
        };
        if let Some(id) = naming.rename {
            self.naming = None;
            let Some(index) = self
                .playlists
                .iter()
                .position(|playlist| playlist.id == id && playlist.mine && !playlist.fixed)
            else {
                cx.notify();
                return;
            };
            let old = self.playlists[index].name.clone();
            if old == name {
                cx.notify();
                return;
            }
            self.playlists[index].name = name.clone();
            if let Some(PageData::Playlist(page)) = &mut self.page {
                if page.id == id {
                    page.name = name.clone();
                    self.remember_page();
                }
            }
            cx.notify();
            cx.spawn(async move |this, cx| {
                let sent_id = id.clone();
                let sent_name = name.clone();
                let result = cx
                    .background_spawn(async move {
                        source.rename_playlist(&sent_id, &sent_name)
                    })
                    .await;
                this.update(cx, |view, cx| {
                    if let Err(error) = result {
                        if let Some(playlist) =
                            view.playlists.iter_mut().find(|playlist| playlist.id == id)
                        {
                            playlist.name = old.clone();
                        }
                        if let Some(PageData::Playlist(page)) = &mut view.page {
                            if page.id == id {
                                page.name = old.clone();
                                view.remember_page();
                            }
                        }
                        view.action_failed(
                            source_index,
                            error,
                            "Couldn't rename the playlist. Try again later.",
                            cx,
                        );
                    }
                })
                .ok();
            })
            .detach();
            return;
        }
        if let Some(naming) = &mut self.naming {
            naming.busy = true;
        }
        cx.notify();
        let add = naming.add;
        cx.spawn(async move |this, cx| {
            let sent_name = name.clone();
            let result = cx
                .background_spawn(async move { source.create_playlist(&sent_name) })
                .await;
            this.update(cx, |view, cx| {
                if let Some(naming) = &mut view.naming {
                    naming.busy = false;
                }
                match result {
                    Ok(mut playlist) => {
                        view.naming = None;
                        playlist.mine = true;
                        let pid = playlist.id.clone();
                        view.playlists.insert(0, playlist);
                        view.now_playing = false;
                        view.go(Route::Playlist(pid.clone()), cx);
                        if let Some(track) = add {
                            view.add_to_playlist(pid, track.id, cx);
                        }
                        cx.notify();
                    }
                    Err(error) => {
                        view.action_failed(
                            source_index,
                            error,
                            "Couldn't create the playlist. Try again later.",
                            cx,
                        );
                    }
                }
            })
            .ok();
        })
        .detach();
    }


    /// Asks whether to delete the listener's playlist `id`, as `confirmDelete`
    /// in `ui_playlistedit.go` does.
    pub(crate) fn confirm_delete(
        &mut self,
        id: String,
        name: String,
        cx: &mut Context<Self>,
    ) {
        self.deleting = Some(DeletingDialog { id, name });
        cx.notify();
    }


    /// Puts away the dialog asking whether to delete a playlist.
    pub(crate) fn close_deleting(&mut self, cx: &mut Context<Self>) {
        self.deleting = None;
        cx.notify();
    }


    /// Deletes the playlist the dialog asked about: at once from the sidebar,
    /// leaving its page, and then with its source, which may refuse: it comes
    /// back then, as `deleteChosen` in `ui_playlistedit.go` does.
    pub(crate) fn delete_chosen(&mut self, cx: &mut Context<Self>) {
        let Some(deleting) = self.deleting.take() else {
            return;
        };
        let source_index = self.active;
        let Some(source) = self.sources.get(source_index).cloned() else {
            cx.notify();
            return;
        };
        let Some(index) = self.playlists.iter().position(|playlist| {
            playlist.id == deleting.id && playlist.mine && !playlist.fixed
        }) else {
            cx.notify();
            return;
        };
        let removed = self.playlists.remove(index);
        let gone = |route: &Route| matches!(route, Route::Playlist(id) if *id == deleting.id);
        self.history.retain(|route| !gone(route));
        self.forward.retain(|route| !gone(route));
        if gone(&self.route) {
            let target = self.history.pop().unwrap_or(Route::Home);
            self.route = target;
            self.after_navigate(cx);
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let sent_id = deleting.id.clone();
            let result = cx
                .background_spawn(async move { source.delete_playlist(&sent_id) })
                .await;
            this.update(cx, |view, cx| {
                match result {
                    Ok(()) => {
                        let message = view.t("Playlist deleted");
                        view.toast(message, cx);
                    }
                    Err(error) => {
                        let at = index.min(view.playlists.len());
                        view.playlists.insert(at, removed);
                        view.action_failed(
                            source_index,
                            error,
                            "Couldn't delete the playlist. Try again later.",
                            cx,
                        );
                    }
                }
            })
            .ok();
        })
        .detach();
    }

}
