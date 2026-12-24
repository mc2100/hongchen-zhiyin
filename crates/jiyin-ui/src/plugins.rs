//! The plugins page: the plugins installed, each with what it asks of the
//! listener, and for the local source the folders it looks in, as
//! `ui_plugins.go` draws them.

use crate::app_view::PluginCheck;
use crate::settings_page::setting_row;
use crate::{i18n, AppView};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use jiyin_core::Info;

/// How big the square at the start of a plugin's card is, as
/// `pluginTileSize` in `ui_plugins.go` holds it.
const TILE: f32 = 40.;

pub(crate) fn render(
    view: &mut AppView,
    window: &mut Window,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    // As `pluginsPage` in `ui_plugins.go`: the heading, the tab capsule and the
    // install button on one row, 12 apart and 18 over the list.
    let seg_width = if view.lang == crate::settings::Language::Chinese {
        66.
    } else {
        94.
    };
    let mut children: Vec<AnyElement> = vec![h_flex()
        .w_full()
        .items_center()
        .gap(px(12.))
        .mb(px(18.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(30.))
                .font_bold()
                .text_color(theme.foreground)
                .child(view.t("Plugins")),
        )
        .child(
            h_flex()
                .h(px(24.))
                .p(px(2.))
                .rounded(px(6.))
                .bg(if theme.background.l < 0.5 {
                    crate::sidebar::ink(255, 255, 255, 0.08)
                } else {
                    crate::sidebar::ink(0, 0, 0, 0.06)
                })
                .child(plugins_tab(view, "Installed", false, seg_width, theme, cx))
                .child(plugins_tab(view, "Community", true, seg_width, theme, cx)),
        )
        .child(div().ml(px(-8.)).child(install_menu(view, cx)))
        .into_any_element()];
    if view.plugins_community {
        children.push(community(view, theme, cx));
        return v_flex().gap(px(12.)).children(children).into_any_element();
    }
    for index in 0..view.sources.len() {
        let info = &view.infos[index];
        let marked = view.plugin_marked.as_deref() == Some(info.id.as_str());
        if info.id == "local" {
            children.push(local_card(view, index, theme, cx));
        } else {
            let anchor = if marked {
                Some(view.plugin_scroll_anchor.clone())
            } else {
                None
            };
            children.push(plugin_card(view, index, info, theme, marked, anchor, cx));
        }
    }
    if view.plugin_reveal
        && view
            .plugin_marked
            .as_ref()
            .is_some_and(|id| view.infos.iter().any(|info| &info.id == id))
    {
        view.plugin_scroll_anchor.scroll_to(window, cx);
        view.plugin_reveal = false;
    }
    v_flex().gap(px(12.)).children(children).into_any_element()
}

/// One of the Plugins page's tabs, to show it, as `segmented` in
/// `ui_plugins.go` draws them.
fn plugins_tab(
    view: &AppView,
    label: &'static str,
    community: bool,
    width: f32,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let selected = view.plugins_community == community;
    let dark = theme.background.l < 0.5;
    let capsule = if dark {
        crate::sidebar::ink(255, 255, 255, 0.24)
    } else {
        white()
    };
    let divider = if dark {
        crate::sidebar::ink(255, 255, 255, 0.13)
    } else {
        crate::sidebar::ink(0, 0, 0, 0.13)
    };
    div()
        .id(if community {
            "plugins-tab-community"
        } else {
            "plugins-tab-installed"
        })
        .w(px(width))
        .h(px(20.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .cursor_pointer()
        .text_color(theme.foreground)
        .when(selected, |tab| {
            let tab = tab.bg(capsule);
            if dark {
                tab
            } else {
                tab.shadow(vec![
                    BoxShadow::new(px(0.), px(0.5), crate::sidebar::ink(0, 0, 0, 0.2))
                        .blur_radius(px(1.)),
                    BoxShadow::new(px(0.), px(1.), crate::sidebar::ink(0, 0, 0, 0.06))
                        .blur_radius(px(3.)),
                ])
            }
        })
        .when(!selected, |tab| {
            let hover = if dark {
                crate::sidebar::ink(255, 255, 255, 0.06)
            } else {
                crate::sidebar::ink(0, 0, 0, 0.04)
            };
            tab.hover(move |tab| tab.bg(hover))
                .active(move |tab| tab.bg(divider))
        })
        .on_click(cx.listener(move |view, _, _, cx| view.choose_plugins_tab(community, cx)))
        .child(
            div()
                .text_size(px(13.))
                .child(view.t(label)),
        )
        .into_any_element()
}

/// The + by the Plugins page's heading: the ways to install one, as
/// `installMenu` in `plugin_install.go` draws it.
fn install_menu(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let lang = view.lang;
    let busy = view.plugin_installing.is_some();
    let weak = cx.entity().downgrade();
    let label = view.t("Install a Plugin");
    Button::new("install-menu")
        .ghost()
        .icon(Icon::new(IconName::Plus).size(px(16.)))
        .tooltip(label)
        .accessibility_label(label)
        .dropdown_menu_with_anchor(
            Anchor::BottomRight,
            move |mut menu, _, _| {
                let github = weak.clone();
                menu = menu.item(
                    PopupMenuItem::new(i18n::tr(lang, "From GitHub…"))
                        .disabled(busy)
                        .on_click(move |_, _, cx| {
                            let _ = github.update(cx, |view, cx| view.open_plugin_dialog(cx));
                        }),
                );
                let folder = weak.clone();
                menu = menu.item(
                    PopupMenuItem::new(i18n::tr(lang, "From a Folder…"))
                        .disabled(busy)
                        .on_click(move |_, _, cx| {
                            let _ = folder
                                .update(cx, |view, cx| view.install_plugin_from_folder(cx));
                        }),
                );
                let zip = weak.clone();
                menu = menu.item(
                    PopupMenuItem::new(i18n::tr(lang, "From a Zip…"))
                        .disabled(busy)
                        .on_click(move |_, _, cx| {
                            let _ =
                                zip.update(cx, |view, cx| view.install_plugin_from_zip(cx));
                        }),
                );
                let show = weak.clone();
                menu.separator().item(
                    PopupMenuItem::new(i18n::tr(lang, "Show Plugins Folder")).on_click(
                        move |_, _, cx| {
                            let _ = show.update(cx, |view, cx| view.show_plugins_folder(cx));
                        },
                    ),
                )
            },
        )
        .into_any_element()
}

/// The plugins the community publishes on GitHub: what a search finds, or
/// all of them, as cards to install each, more loading as asked, as
/// `communityPlugins` in `ui_plugins.go` draws them.
fn community(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let lang = view.lang;
    let query = view.community_search.read(cx).value().to_string();
    let mut children: Vec<AnyElement> = Vec::new();
    children.push(
        h_flex()
            .w_full()
            .gap(px(16.))
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.))
                    .text_color(theme.muted_foreground)
                    .child(view.t(
                        "Plugins made by others bring music from more places. Install only those you trust.",
                    )),
            )
            .child(
                h_flex()
                    .w(px(250.))
                    .flex_shrink_0()
                    .gap(px(4.))
                    .items_center()
                    .child(Input::new(&view.community_search).w_full())
                    .when(!query.is_empty(), |row| {
                        row.child(
                            Button::new("community-clear")
                                .ghost()
                                .icon(Icon::new(IconName::X).size(px(13.)))
                                .tooltip(view.t("Clear Search"))
                                .accessibility_label(view.t("Clear Search"))
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.community_search.update(cx, |state, cx| {
                                        state.set_value("", window, cx)
                                    });
                                    view.load_community(true, cx);
                                })),
                        )
                    }),
            )
            .into_any_element(),
    );
    if !view.plugin_install_error.is_empty() {
        children.push(
            div()
                .text_size(px(13.))
                .text_color(theme.danger)
                .child(view.plugin_install_error.clone())
                .into_any_element(),
        );
    }
    if view.community_loading && view.community_listings.is_empty() {
        let bones: Vec<AnyElement> = (0..6)
            .map(|_| {
                div()
                    .w(px(260.))
                    .h(px(150.))
                    .rounded(px(14.))
                    .bg(theme.muted)
                    .into_any_element()
            })
            .collect();
        children.push(
            h_flex()
                .w_full()
                .flex_wrap()
                .gap(px(16.))
                .children(bones)
                .into_any_element(),
        );
    } else if view.community_listings.is_empty() {
        let (title, detail) = if !view.community_error.is_empty() {
            (
                view.t("Couldn't load the plugins").to_string(),
                Some(view.community_error.clone()),
            )
        } else {
            (view.t("No plugins yet").to_string(), None)
        };
        children.push(
            v_flex()
                .w_full()
                .items_center()
                .gap(px(10.))
                .py(px(48.))
                .child(
                    div()
                        .text_size(px(15.))
                        .font_medium()
                        .text_color(theme.muted_foreground)
                        .child(title),
                )
                .children(detail.map(|detail| {
                    div()
                        .max_w(px(420.))
                        .text_center()
                        .text_size(px(12.5))
                        .text_color(theme.muted_foreground)
                        .child(detail)
                        .into_any_element()
                }))
                .when(!view.community_error.is_empty(), |block| {
                    block.child(
                        Button::new("community-retry")
                            .label(view.t("Retry"))
                            .on_click(cx.listener(|view, _, _, cx| view.load_community(true, cx))),
                    )
                })
                .into_any_element(),
        );
    } else {
        let cards: Vec<AnyElement> = view
            .community_listings
            .iter()
            .map(|listing| listing_card(view, listing, theme, cx))
            .collect();
        children.push(
            h_flex()
                .w_full()
                .flex_wrap()
                .gap(px(16.))
                .children(cards)
                .into_any_element(),
        );
        if !view.community_error.is_empty() {
            children.push(
                h_flex()
                    .gap(px(10.))
                    .items_center()
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(theme.danger)
                            .child(view.community_error.clone()),
                    )
                    .child(
                        Button::new("community-more-retry")
                            .label(view.t("Retry"))
                            .ghost()
                            .on_click(cx.listener(|view, _, _, cx| view.load_community(false, cx))),
                    )
                    .into_any_element(),
            );
        }
        if view.community_loading {
            children.push(
                div()
                    .text_size(px(13.))
                    .text_color(theme.muted_foreground)
                    .child(view.t("Loading…"))
                    .into_any_element(),
            );
        } else if view.community_more {
            children.push(
                Button::new("community-more")
                    .label(view.t("Load more"))
                    .ghost()
                    .on_click(cx.listener(|view, _, _, cx| view.load_community(false, cx)))
                    .into_any_element(),
            );
        }
        let _ = lang;
    }
    v_flex().w_full().gap(px(18.)).children(children).into_any_element()
}

/// A plugin on GitHub: who made it and what it does, a link to its
/// repository, and Install, or that it is, as `listingCard` in
/// `ui_plugins.go` draws it.
fn listing_card(
    view: &AppView,
    listing: &jiyin_plugin::Listing,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let lang = view.lang;
    let installed = view.sources.iter().any(|source| {
        source
            .origin_repo()
            .is_some_and(|repo| repo.eq_ignore_ascii_case(&listing.repo))
    });
    let busy = view
        .plugin_installing
        .as_deref()
        .is_some_and(|repo| repo.eq_ignore_ascii_case(&listing.repo));
    let name = if listing.name.is_empty() {
        listing.repo.clone()
    } else {
        listing.name.clone()
    };
    let description = if listing.description.is_empty() {
        listing.repo.clone()
    } else {
        listing.description.clone()
    };
    let url = listing.url.clone();
    let label = i18n::install_plugin(lang, &name);
    let repo = listing.repo.clone();
    let action = if installed {
        h_flex()
            .gap(px(4.))
            .items_center()
            .child(
                Icon::new(IconName::Check)
                    .size(px(13.))
                    .text_color(theme.muted_foreground),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .font_medium()
                    .text_color(theme.muted_foreground)
                    .child(view.t("Installed")),
            )
            .into_any_element()
    } else {
        Button::new(SharedString::from(format!("install:{}", listing.repo)))
            .label(if busy {
                view.t("Downloading…")
            } else {
                label.as_str()
            })
            .when(!busy, |button| button.primary())
            .when(busy, |button| button.ghost())
            .disabled(busy)
            .tooltip(label.clone())
            .accessibility_label(label)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.install_plugin(&repo, cx);
            }))
            .into_any_element()
    };
    v_flex()
        .w(px(260.))
        .flex_shrink_0()
        .gap(px(10.))
        .p(px(16.))
        .rounded(px(14.))
        .bg(theme.muted)
        .border(px(0.5))
        .border_color(theme.border)
        .child(
            h_flex()
                .gap(px(10.))
                .items_center()
                .child(monogram(&name, &listing.repo))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .id(SharedString::from(format!("listing:{}", listing.repo)))
                                .truncate()
                                .text_size(px(14.))
                                .font_semibold()
                                .text_color(theme.foreground)
                                .cursor_pointer()
                                .hover(|text| text.opacity(0.75))
                                .on_click(move |_, _, _| {
                                    let _ = jiyin_platform::open_url(&url);
                                })
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(theme.muted_foreground)
                                .child(listing.owner.clone()),
                        ),
                ),
        )
        .child(
            div()
                .w_full()
                .min_h(px(36.))
                .line_clamp(2)
                .text_size(px(12.5))
                .text_color(theme.muted_foreground)
                .child(description),
        )
        .child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.muted_foreground)
                        .child("★"),
                )
                .child(
                    div()
                        .flex_1()
                        .text_size(px(12.))
                        .text_color(theme.muted_foreground)
                        .child(i18n::count_short(lang, listing.stars)),
                )
                .child(action),
        )
        .into_any_element()
}

/// A card: in its head, its tile, what's said of it, and its controls at the
/// end; and under a hairline, the body, lined up with what's said.
fn card(
    id: SharedString,
    theme: &Theme,
    tile: AnyElement,
    about: Vec<AnyElement>,
    controls: Vec<AnyElement>,
    body: Vec<AnyElement>,
    enabled: bool,
    marked: bool,
    anchor: Option<ScrollAnchor>,
) -> AnyElement {
    v_flex()
        .id(id)
        .w_full()
        .rounded(px(14.))
        .border_1()
        .border_color(theme.border)
        .when(marked, |card| {
            card.border_color(theme.primary).shadow(vec![
                BoxShadow::new(px(0.), px(2.), crate::sidebar::ink(0, 0, 0, 0.03)),
                BoxShadow::new(px(0.), px(0.), theme.primary.opacity(0.18))
                    .blur_radius(px(2.))
                    .spread_radius(px(3.)),
            ])
        })
        .anchor_scroll(anchor)
        .bg(theme.background)
        .child(
            h_flex()
                .px(px(16.))
                .py(px(14.))
                .min_h(px(TILE + 28.))
                .gap(px(12.))
                .items_center()
                .child(
                    div()
                        .flex_shrink_0()
                        .when(!enabled, |tile| tile.opacity(0.5))
                        .child(tile),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.))
                        .when(!enabled, |about| about.opacity(0.5))
                        .children(about),
                )
                .child(
                    h_flex()
                        .gap(px(8.))
                        .items_center()
                        .flex_shrink_0()
                        .children(controls),
                ),
        )
        .when(!body.is_empty() && enabled, |card| {
            card.child(div().h(px(1.)).w_full().bg(theme.border))
                .child(
                    v_flex()
                        .pt(px(14.))
                        .pr(px(16.))
                        .pb(px(16.))
                        .pl(px(16. + TILE + 12.))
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
    card(
        SharedString::from(format!("plugin-card-{}", view.infos[index].id)),
        theme,
        tile,
        about,
        controls,
        body,
        true,
        false,
        None,
    )
}

/// A plugin: what it is, where it came from and who's signed in, and its
/// controls, in its head; and under it what it can reach and what it asks of
/// the listener.
fn plugin_card(
    view: &AppView,
    index: usize,
    info: &Info,
    theme: &Theme,
    marked: bool,
    anchor: Option<ScrollAnchor>,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let source = &view.sources[index];
    let lang = view.lang;
    let enabled = view.plugin_enabled(index);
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
    let id = info.id.clone();
    if enabled && view.needs_setup.get(index).copied().unwrap_or(false) {
        let reason = view.setup_reason.get(index).cloned().unwrap_or_default();
        let notice = if !reason.is_empty() {
            reason
        } else {
            let empty: Vec<String> = info
                .settings
                .iter()
                .filter(|setting| source.setting(&setting.key).trim().is_empty())
                .map(|setting| setting.label.clone())
                .collect();
            if !empty.is_empty() {
                i18n::fill_in_for_work(lang, &empty.join(", "))
            } else {
                i18n::needs_setup(lang, &info.name)
            }
        };
        about.push(
            h_flex()
                .gap(px(6.))
                .items_start()
                .mt(px(2.))
                .child(
                    div()
                        .size(px(6.))
                        .rounded(px(3.))
                        .flex_shrink_0()
                        .mt(px(5.))
                        .bg(theme.primary),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(1.4))
                        .text_color(theme.primary)
                        .child(notice),
                )
                .into_any_element(),
        );
    }
    if let Some(err) = view.plugin_update_errors.get(&id) {
        about.push(
            div()
                .text_size(px(12.))
                .line_height(px(1.4))
                .text_color(theme.danger)
                .child(err.clone())
                .into_any_element(),
        );
    } else if let Some(check) = view.plugin_checks.get(&id) {
        let (label, color) = match check {
            PluginCheck::Checking => (
                view.t("Checking for updates…"),
                theme.muted_foreground,
            ),
            PluginCheck::UpToDate => (view.t("Up to date"), theme.muted_foreground),
            PluginCheck::Failed => (view.t("Couldn't check for updates"), theme.danger),
        };
        about.push(
            div()
                .text_size(px(12.))
                .line_height(px(1.4))
                .text_color(color)
                .child(label)
                .into_any_element(),
        );
    }

    let mut controls: Vec<AnyElement> = Vec::new();
    let updating = view.plugin_updating.contains(&id);
    if let Some(version) = view.plugin_updates.get(&id).cloned() {
        let label = if updating {
            view.t("Updating…").to_string()
        } else {
            i18n::update_to(lang, &version)
        };
        controls.push(
            Button::new(SharedString::from(format!("plugin-update-{index}")))
                .label(label)
                .primary()
                .disabled(updating)
                .on_click(cx.listener(move |view, _, _, cx| view.update_plugin(index, cx)))
                .into_any_element(),
        );
    }
    if enabled
        && source.can("signOut")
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
    } else if enabled && source.can("signIn") && !view.account_unknown_at(index) {
        controls.push(
            Button::new("plugin-sign-in")
                .label(view.t("Sign In"))
                .primary()
                .on_click(cx.listener(move |view, _, _, cx| view.prompt_sign_in(index, cx)))
                .into_any_element(),
        );
    }
    let busy = view.plugin_checks.get(&id) == Some(&PluginCheck::Checking) || updating;
    let last = view.enabled_source_count() <= 1;
    let has_repo = repo.is_some();
    let more_label = i18n::more_for(lang, &info.name);
    let weak = cx.entity().downgrade();
    controls.push(
        Button::new(SharedString::from(format!("plugin-more-{index}")))
            .ghost()
            .icon(Icon::new(IconName::Ellipsis).size(px(16.)))
            .tooltip(more_label.clone())
            .accessibility_label(more_label)
            .dropdown_menu_with_anchor(Anchor::BottomRight, move |mut menu, _, _| {
                if has_repo {
                    let check = weak.clone();
                    menu = menu.item(
                        PopupMenuItem::new(i18n::tr(lang, "Check for Updates"))
                            .disabled(busy)
                            .on_click(move |_, _, cx| {
                                let _ = check.update(cx, |view, cx| {
                                    view.check_plugin_update(index, true, cx)
                                });
                            }),
                    );
                }
                let folder = weak.clone();
                menu = menu.item(
                    PopupMenuItem::new(i18n::tr(lang, "Show Folder")).on_click(move |_, _, cx| {
                        let _ =
                            folder.update(cx, |view, cx| view.show_plugin_folder(index, cx));
                    }),
                );
                let remove = weak.clone();
                menu.separator().item(
                    PopupMenuItem::new(i18n::tr(lang, "Remove…"))
                        .disabled(last || updating)
                        .on_click(move |_, _, cx| {
                            let _ =
                                remove.update(cx, |view, cx| view.ask_remove_plugin(index, cx));
                        }),
                )
            })
            .into_any_element(),
    );
    let switch_label = i18n::enable_plugin(lang, &info.name);
    let switch_entity = cx.entity().downgrade();
    controls.push(
        gpui_kit::component::switch::Switch::new(SharedString::from(format!("plugin-enabled-{index}")))
            .checked(enabled)
            .tooltip(switch_label.clone())
            .accessibility_label(switch_label)
            .disabled(enabled && last)
            .on_click(move |next, _, cx| {
                let _ = switch_entity.update(cx, |view, cx| {
                    view.set_plugin_enabled(index, *next, cx)
                });
            })
            .into_any_element(),
    );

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
    card(
        SharedString::from(format!("plugin-card-{id}")),
        theme,
        tile,
        about,
        controls,
        body,
        enabled,
        marked,
        anchor,
    )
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
