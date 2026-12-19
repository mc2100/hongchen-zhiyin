//! The plugins page: the plugins installed, each with what it asks of the
//! listener, and for the local source the folders it looks in, as
//! `ui_plugins.go` draws them.

use crate::home::heading;
use crate::settings_page::setting_row;
use crate::{i18n, AppView};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_core::Info;

/// How big the square at the start of a plugin's card is, as
/// `pluginTileSize` in `ui_plugins.go` holds it.
const TILE: f32 = 40.;

pub(crate) fn render(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let mut children: Vec<AnyElement> = vec![heading(
        Some(view.t("Plugins").to_string()),
        None,
        theme,
        view.lang,
    )];
    for index in 0..view.sources.len() {
        let info = &view.infos[index];
        if info.id == "local" {
            children.push(local_card(view, index, theme, cx));
        } else {
            children.push(plugin_card(view, index, info, theme, cx));
        }
    }
    v_flex().gap(px(12.)).children(children).into_any_element()
}

/// A card: in its head, its tile, what's said of it, and its controls at the
/// end; and under a hairline, the body, lined up with what's said.
fn card(
    theme: &Theme,
    tile: AnyElement,
    about: Vec<AnyElement>,
    controls: Vec<AnyElement>,
    body: Vec<AnyElement>,
) -> AnyElement {
    v_flex()
        .w_full()
        .rounded(px(14.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.background)
        .child(
            h_flex()
                .px(px(16.))
                .py(px(14.))
                .gap(px(12.))
                .items_center()
                .child(tile)
                .child(v_flex().flex_1().min_w_0().gap(px(3.)).children(about))
                .child(
                    h_flex()
                        .gap(px(8.))
                        .items_center()
                        .flex_shrink_0()
                        .children(controls),
                ),
        )
        .when(!body.is_empty(), |card| {
            card.child(div().h(px(1.)).w_full().bg(theme.border))
                .child(
                    v_flex()
                        .px(px(16.))
                        .pt(px(14.))
                        .pb(px(16.))
                        .gap(px(14.))
                        .children(body),
                )
        })
        .into_any_element()
}

/// The local source: how much music it found, the folders it looks in, each
/// to take away, and what it found.
fn local_card(
    view: &AppView,
    index: usize,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let source = &view.sources[index];
    let folders = source.music_folders();
    let scanning = source.scanning() || view.scanning_music_at(index);
    let lang = view.lang;
    let tile = div()
        .size(px(TILE))
        .flex_shrink_0()
        .rounded(px(10.))
        .bg(theme.primary)
        .flex()
        .items_center()
        .justify_center()
        .child(
            Icon::new(IconName::Music)
                .size(px(20.))
                .text_color(white()),
        )
        .into_any_element();
    let status = if scanning {
        view.t("Looking for music…").to_string()
    } else if folders.is_empty() {
        view.t("Add the folders where your music lives").to_string()
    } else {
        i18n::songs_found(lang, source.music_count())
    };
    let about = vec![
        div()
            .truncate()
            .text_size(px(14.5))
            .font_semibold()
            .text_color(theme.foreground)
            .child(view.t("Local Files"))
            .into_any_element(),
        div()
            .truncate()
            .text_size(px(12.))
            .text_color(theme.muted_foreground)
            .child(format!("{} · {status}", view.t("Built-in")))
            .into_any_element(),
    ];
    let mut controls: Vec<AnyElement> = Vec::new();
    if !folders.is_empty() {
        controls.push(
            Button::new("local-rescan")
                .label(view.t("Rescan"))
                .ghost()
                .disabled(scanning)
                .on_click(cx.listener(move |view, _, _, cx| view.rescan_music(index, cx)))
                .into_any_element(),
        );
    }
    controls.push(
        Button::new("local-add-folder")
            .label(view.t("Add Folder…"))
            .ghost()
            .on_click(cx.listener(move |view, _, _, cx| view.add_music_for(index, cx)))
            .into_any_element(),
    );
    let mut body: Vec<AnyElement> = Vec::new();
    if !folders.is_empty() {
        let rows: Vec<AnyElement> = folders
            .iter()
            .enumerate()
            .map(|(at, dir)| {
                let remove = i18n::remove_folder(lang, dir);
                let path = dir.clone();
                let hover = theme.muted;
                h_flex()
                    .id(SharedString::from(format!("folder-{at}-{dir}")))
                    .h(px(36.))
                    .px(px(8.))
                    .gap(px(10.))
                    .items_center()
                    .rounded(px(8.))
                    .hover(move |row| row.bg(hover))
                    .child(
                        Icon::new(IconName::Folder)
                            .size(px(15.))
                            .text_color(theme.muted_foreground),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.5))
                            .text_color(theme.foreground)
                            .child(dir.clone()),
                    )
                    .child(
                        Button::new(SharedString::from(format!("folder-remove-{at}")))
                            .ghost()
                            .icon(Icon::new(IconName::X).size(px(13.)))
                            .tooltip(remove.clone())
                            .accessibility_label(remove)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.remove_music_folder(index, path.clone(), cx)
                            })),
                    )
                    .into_any_element()
            })
            .collect();
        body.push(v_flex().w_full().gap(px(2.)).children(rows).into_any_element());
    }
    card(theme, tile, about, controls, body)
}

/// A plugin: what it is, where it came from and who's signed in, and its
/// controls, in its head; and under it what it can reach and what it asks of
/// the listener.
fn plugin_card(
    view: &AppView,
    index: usize,
    info: &Info,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let source = &view.sources[index];
    let lang = view.lang;
    let tile = monogram(&info.name, &info.id);
    let mut name_row: Vec<AnyElement> = vec![div()
        .truncate()
        .text_size(px(14.5))
        .font_semibold()
        .text_color(theme.foreground)
        .child(info.name.clone())
        .into_any_element()];
    if let Some(version) = info.version.clone().filter(|v| !v.is_empty()) {
        name_row.push(
            div()
                .flex_shrink_0()
                .text_size(px(12.))
                .text_color(theme.muted_foreground.opacity(0.7))
                .child(version)
                .into_any_element(),
        );
    }
    let mut about: Vec<AnyElement> = vec![h_flex()
        .gap(px(6.))
        .items_baseline()
        .min_w_0()
        .children(name_row)
        .into_any_element()];
    // Where it came from, a link to its repository, and who's signed in.
    let repo = source.origin_repo();
    let signed_in = match view.accounts.get(index).and_then(|a| a.as_ref()) {
        Some(account) if source.can("account") && !view.account_unknown_at(index) => {
            Some(account.name.clone())
        }
        _ => None,
    };
    let mut from_line: Vec<AnyElement> = Vec::new();
    match repo.clone() {
        Some(repo) => {
            let url = format!("https://github.com/{repo}");
            let hover = theme.foreground;
            from_line.push(
                div()
                    .id(SharedString::from(format!("origin-{index}")))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(theme.muted_foreground)
                    .hover(move |link| link.text_color(hover))
                    .on_click(move |_, _, _| {
                        let _ = jiyin_platform::open_url(&url);
                    })
                    .child(repo)
                    .into_any_element(),
            );
        }
        None => from_line.push(
            div()
                .text_size(px(12.))
                .text_color(theme.muted_foreground)
                .child(view.t("From this computer"))
                .into_any_element(),
        ),
    }
    if let Some(name) = signed_in {
        if repo.is_some() {
            from_line.push(
                div()
                    .text_size(px(12.))
                    .text_color(theme.muted_foreground)
                    .child(" · ")
                    .into_any_element(),
            );
        }
        from_line.push(
            div()
                .truncate()
                .text_size(px(12.))
                .text_color(theme.muted_foreground)
                .child(i18n::signed_in_as(lang, &name))
                .into_any_element(),
        );
    }
    about.push(h_flex().min_w_0().children(from_line).into_any_element());

    let mut controls: Vec<AnyElement> = Vec::new();
    if source.can("signOut")
        && view
            .accounts
            .get(index)
            .and_then(|account| account.as_ref())
            .is_some()
    {
        controls.push(
            Button::new("plugin-sign-out")
                .label(view.t("Sign Out"))
                .ghost()
                .on_click(cx.listener(move |view, _, _, cx| view.sign_out_source(index, cx)))
                .into_any_element(),
        );
    } else if source.can("signIn") && !view.account_unknown_at(index) {
        controls.push(
            Button::new("plugin-sign-in")
                .label(view.t("Sign In"))
                .primary()
                .on_click(cx.listener(move |view, _, _, cx| view.prompt_sign_in(index, cx)))
                .into_any_element(),
        );
    }

    let mut body: Vec<AnyElement> = Vec::new();
    let permissions = source.permissions();
    let mut perms: Vec<AnyElement> = Vec::new();
    if !permissions.network.is_empty() {
        let reach = if permissions.network.iter().any(|host| host == "*") {
            view.t("Can reach any website").to_string()
        } else {
            i18n::can_reach(lang, &permissions.network.join(", "))
        };
        perms.push(
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(
                    Icon::new(IconName::Globe)
                        .size(px(14.))
                        .flex_shrink_0()
                        .text_color(theme.muted_foreground),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .line_height(px(17.5))
                        .text_color(theme.muted_foreground)
                        .child(reach),
                )
                .into_any_element(),
        );
    }
    if !permissions.process.is_empty() {
        if source.granted() {
            perms.push(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        Icon::new(IconName::Terminal)
                            .size(px(14.))
                            .flex_shrink_0()
                            .text_color(theme.muted_foreground),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.5))
                            .line_height(px(17.5))
                            .text_color(theme.muted_foreground)
                            .child(view.t("Allowed to start programs")),
                    )
                    .child(
                        Button::new("grant")
                            .label(view.t("Stop Allowing"))
                            .ghost()
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.grant_programs(index, false, cx)
                            })),
                    )
                    .into_any_element(),
            );
        } else {
            let accent = theme.primary;
            perms.push(
                h_flex()
                    .gap(px(10.))
                    .items_center()
                    .p(px(10.))
                    .px(px(12.))
                    .rounded(px(10.))
                    .bg(accent.opacity(0.08))
                    .border_1()
                    .border_color(accent.opacity(0.18))
                    .child(
                        Icon::new(IconName::Terminal)
                            .size(px(14.))
                            .flex_shrink_0()
                            .text_color(theme.foreground),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.5))
                            .line_height(px(17.5))
                            .text_color(theme.foreground)
                            .child(i18n::programs_warning(lang, &permissions.process)),
                    )
                    .child(
                        Button::new("grant")
                            .label(view.t("Allow Programs"))
                            .ghost()
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.grant_programs(index, true, cx)
                            })),
                    )
                    .into_any_element(),
            );
        }
    }
    if !perms.is_empty() {
        body.push(
            v_flex()
                .w_full()
                .gap(px(10.))
                .children(perms)
                .into_any_element(),
        );
    }
    if !info.settings.is_empty() {
        let rows: Vec<AnyElement> = info
            .settings
            .iter()
            .map(|setting| setting_row(view, index, setting, theme, cx))
            .collect();
        body.push(v_flex().w_full().children(rows).into_any_element());
    }
    card(theme, tile, about, controls, body)
}

/// A plugin's tile: the first letter of its name, on a color of its own,
/// which its ID chooses, as `monogram` in `ui_plugins.go` draws it.
fn monogram(name: &str, id: &str) -> AnyElement {
    let letter = name
        .trim()
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".to_string());
    let mut hash: u32 = 2_166_136_261;
    for byte in id.bytes() {
        hash ^= byte as u32;
        hash = hash.wrapping_mul(16_777_619);
    }
    let hue = (hash % 360) as f32;
    v_flex()
        .size(px(TILE))
        .flex_shrink_0()
        .rounded(px(10.))
        .items_center()
        .justify_center()
        .bg(hsl(hue, 0.55, 0.48))
        .child(
            div()
                .text_size(px(18.))
                .font_bold()
                .text_color(white())
                .child(letter),
        )
        .into_any_element()
}

fn white() -> Hsla {
    Hsla::from(Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    })
}

/// A color from its hue in degrees and saturation and lightness, 0 to 1.
fn hsl(hue: f32, saturation: f32, lightness: f32) -> Hsla {
    let chroma = (1. - (2. * lightness - 1.).abs()) * saturation;
    let sector = hue.rem_euclid(360.) / 60.;
    let x = chroma * (1. - (sector % 2. - 1.).abs());
    let (r, g, b) = match sector as u32 {
        0 => (chroma, x, 0.),
        1 => (x, chroma, 0.),
        2 => (0., chroma, x),
        3 => (0., x, chroma),
        4 => (x, 0., chroma),
        _ => (chroma, 0., x),
    };
    let m = lightness - chroma / 2.;
    Hsla::from(Rgba {
        r: r + m,
        g: g + m,
        b: b + m,
        a: 1.0,
    })
}
