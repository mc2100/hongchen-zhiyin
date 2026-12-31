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
    render_shop(view, window, theme, cx)
}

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
fn community(
    view: &AppView,
    window: &mut Window,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let mut children: Vec<AnyElement> = Vec::new();
    // The description and the search field sit on one row 18 above the
    // cards (`Margin(0, 0, 18, 0)` in `communityPlugins`).
    children.push(
        h_flex()
            .w_full()
            .gap(px(16.))
            .items_center()
            .mb(px(18.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.))
                    .line_height(relative(1.45))
                    .text_color(theme.muted_foreground)
                    .child(view.t(
                        "Plugins made by others bring music from more places. Install only those you trust.",
                    )),
            )
            .child(community_search(view, theme, cx))
            .into_any_element(),
    );
    // `style.Columns(Repeat(a.columns(260), Fr(1))), GapX(16), GapY(16)`:
    // the columns share the row evenly, as the source lays them out.
    let content = crate::content_width(window);
    let inner = (content - 2. * crate::PAGE_PAD).max(0.);
    let cols = crate::columns(content, 260.);
    let card_w = ((inner - 16. * (cols as f32 - 1.)) / cols as f32).max(96.);
    if view.community_loading && view.community_listings.is_empty() {
        // `case 0`: six bones 150 high, laid out as the cards are.
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut row: Vec<AnyElement> = Vec::with_capacity(cols);
        for index in 0..6 {
            row.push(
                div()
                    .w(px(card_w))
                    .h(px(150.))
                    .flex_shrink_0()
                    .rounded(px(14.))
                    .bg(theme.muted)
                    .into_any_element(),
            );
            if row.len() == cols || index == 5 {
                rows.push(
                    h_flex()
                        .w_full()
                        .gap(px(16.))
                        .children(row.drain(..))
                        .into_any_element(),
                );
            }
        }
        children.push(v_flex().w_full().gap(px(16.)).children(rows).into_any_element());
    } else if view.community_listings.is_empty() && !view.community_error.is_empty() {
        // `case 1`: what went wrong, 13 and muted in the middle, with Retry.
        children.push(
            v_flex()
                .w_full()
                .items_center()
                .gap(px(12.))
                .py(px(40.))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme.muted_foreground)
                        .child(view.community_error.clone()),
                )
                .child(
                    Button::new("community-retry")
                        .label(view.t("Retry"))
                        .on_click(cx.listener(|view, _, _, cx| view.load_community(true, cx))),
                )
                .into_any_element(),
        );
    } else if view.community_listings.is_empty() {
        // `case 3` and `case 4`: nothing found for what was searched, or none.
        let empty = if view.community_query.is_empty() {
            view.t("No plugins yet").to_string()
        } else {
            view.t("No plugins found for “%s”")
                .replace("%s", &view.community_query)
        };
        children.push(
            div()
                .py(px(40.))
                .self_center()
                .text_size(px(13.))
                .text_color(theme.muted_foreground)
                .child(empty)
                .into_any_element(),
        );
    } else {
        // `case 5`: the cards in the grid, then `pageFoot`.
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut row: Vec<AnyElement> = Vec::with_capacity(cols);
        for listing in &view.community_listings {
            row.push(listing_card(view, listing, card_w, theme, cx));
            if row.len() == cols {
                rows.push(
                    h_flex()
                        .w_full()
                        .gap(px(16.))
                        .children(row.drain(..))
                        .into_any_element(),
                );
            }
        }
        if !row.is_empty() {
            rows.push(
                h_flex()
                    .w_full()
                    .gap(px(16.))
                    .children(row.drain(..))
                    .into_any_element(),
            );
        }
        children.push(v_flex().w_full().gap(px(16.)).children(rows).into_any_element());
        // One row 56 high in the middle, 12 apart: the loading word, or
        // what went wrong with Retry; in view it asks for the next page.
        let mut foot: Vec<AnyElement> = Vec::new();
        if view.community_loading {
            foot.push(
                div()
                    .text_size(px(12.5))
                    .text_color(theme.muted_foreground)
                    .child(view.t("Loading…"))
                    .into_any_element(),
            );
        } else if !view.community_error.is_empty() {
            foot.push(
                div()
                    .text_size(px(12.5))
                    .text_color(theme.muted_foreground)
                    .child(view.community_error.clone())
                    .into_any_element(),
            );
            foot.push(
                Button::new("community-more-retry")
                    .label(view.t("Retry"))
                    .on_click(cx.listener(|view, _, _, cx| view.load_community(false, cx)))
                    .into_any_element(),
            );
        }
        children.push(
            h_flex()
                .id("community-foot")
                .w_full()
                .h(px(56.))
                .gap(px(12.))
                .items_center()
                .justify_center()
                .children(foot)
                .into_any_element(),
        );
    }
    v_flex().w_full().children(children).into_any_element()
}

/// The field that searches the plugins on GitHub as Enter is pressed, as
/// `communitySearch` in `ui_plugins.go` draws it: 240 by 30, round 8, one
/// border, a magnifier inside at 9 and the clear button at the end.
fn community_search(
    view: &AppView,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let query = view.community_search.read(cx).value().to_string();
    let clearable = !query.is_empty();
    let dark = theme.background.l < 0.5;
    let faint = if dark {
        crate::sidebar::ink(255, 255, 255, 0.3)
    } else {
        crate::sidebar::ink(0, 0, 0, 0.3)
    };
    let field = h_flex()
        .relative()
        .w(px(240.))
        .h(px(30.))
        .flex_shrink_0()
        .rounded(px(8.))
        .border_1()
        .bg(theme.muted)
        .border_color(theme.border)
        .child(
            Input::new(&view.community_search)
                .appearance(false)
                .cleanable(false)
                .h_full()
                .w_full()
                .pl(px(29.))
                .pr(px(if clearable { 28. } else { 10. }))
                .text_size(px(13.)),
        )
        .child(
            // The magnifier, 13 by 13 at 9 from the left and 8.5 from the top.
            div().absolute().left(px(9.)).top(px(8.5)).child(
                Icon::new(IconName::Search)
                    .size(px(13.))
                    .text_color(theme.muted_foreground),
            ),
        )
        .when(clearable, |field| {
            // The clear button: 22 by 22 at the end, 4 in; its round is 14
            // by 14, faint until hovered and muted then, the X cut out of
            // it in the field's color.
            field.child(
                div()
                    .id("community-clear")
                    .group("community-clear")
                    .absolute()
                    .right(px(4.))
                    .top(px(4.))
                    .size(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|view, _, window, cx| {
                            // Emptied, the field's own Change reloads the
                            // whole list, as it does when it is emptied by hand.
                            view.community_search.update(cx, |state, cx| {
                                state.set_value("", window, cx)
                            });
                            cx.stop_propagation();
                        }),
                    )
                    .child(
                        div()
                            .size(px(14.))
                            .rounded(px(7.))
                            .bg(faint)
                            .group_hover("community-clear", move |style| {
                                style.bg(theme.muted_foreground)
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                Icon::new(IconName::X)
                                    .size(px(8.))
                                    .text_color(theme.background),
                            ),
                    ),
            )
        });
    field.into_any_element()
}

/// A plugin on GitHub: who made it and what it does, a link to its
/// repository, and Install, or that it is, as `listingCard` in
/// `ui_plugins.go` draws it.
fn listing_card(
    view: &AppView,
    listing: &jiyin_plugin::Listing,
    width: f32,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let lang = view.lang;
    let installed = view.sources.iter().any(|source| {
        source
            .origin_repo()
            .is_some_and(|repo| repo.eq_ignore_ascii_case(&listing.repo))
    });
    // Busy only while the dialog's field still names this repository, as
    // `in.busy && strings.EqualFold(in.repo.Get(), repo)` reads in
    // `listingCard`.
    let busy = view.plugin_installing.is_some()
        && view
            .plugin_repo
            .read(cx)
            .value()
            .trim()
            .eq_ignore_ascii_case(&listing.repo);
    let name = if listing.name.is_empty() {
        listing.repo.clone()
    } else {
        listing.name.clone()
    };
    let description: String = {
        let tail = if listing.description.is_empty() {
            listing.repo.clone()
        } else {
            listing.description.clone()
        };
        // Cards are one fixed width; very long listings wrap badly or run
        // past the edge, so keep a readable couple of lines instead.
        let one_line = tail.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut cut: String = one_line.chars().take(110).collect();
        if one_line.chars().count() > 110 {
            cut.push('…');
        }
        cut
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
        // Clicking Install first opens the full-description detail panel; the
        // actual install button lives there, below the complete description
        // and link(s).
        let detail = crate::app_view::PluginDetail {
            kind: 1,
            id: listing.repo.clone(),
            name: name.clone(),
            author: listing.owner.clone(),
            version: String::new(),
            description: if listing.description.is_empty() {
                listing.repo.clone()
            } else {
                listing.description.clone()
            },
            links: vec![("GitHub".to_string(), listing.url.clone())],
            cover: String::new(),
            repo: listing.repo.clone(),
        };
        let entity = cx.entity().downgrade();
        // What it says is Install, or Downloading… while it goes;
        // `Label(Tf("Install %s", name))` names the button it is.
        let install_label = if busy {
            view.t("Downloading…")
        } else {
            view.t("Install")
        };
        // `url` was moved into the title link above; build the detail button
        // first and keep the tooltip label.
        Button::new(SharedString::from(format!("install:{}", listing.repo)))
            .label(install_label)
            .primary()
            .disabled(busy)
            .tooltip(label.clone())
            .accessibility_label(label)
            .on_click(move |_, _, cx| {
                let detail = detail.clone();
                let _ = entity.update(cx, |view, cx| {
                    view.plugin_detail = Some(detail);
                    cx.notify();
                });
            })
            .into_any_element()
    };
    v_flex()
        .w(px(width))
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
                .min_w_0()
                .min_h(px(35.))
                .line_clamp(2)
                .overflow_hidden()
                .line_height(relative(1.4))
                .text_size(px(12.5))
                .text_color(theme.muted_foreground)
                .child(description),
        )
        .child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(
                    Icon::new(IconName::Star)
                        .size(px(13.))
                        .text_color(theme.muted_foreground.opacity(0.55)),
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

/// 两行收拢的描述文字；内容较长时在下方给一个「…」按钮展开/收起。
/// 每个卡片用独立 key，展开一张不会影响其它卡片；默认全部收拢，避免文字
/// 撑破卡片或和旁边的控件重叠。
fn expandable_desc(
    text: String,
    key: String,
    view: &AppView,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let open = view.desc_expanded.as_deref() == Some(key.as_str());
    let long = text.chars().count() > 44 || text.contains('\n');
    let desc = div()
        .w_full()
        .min_w_0()
        .text_size(px(12.))
        .line_height(relative(1.45))
        .text_color(theme.muted_foreground)
        .when(!open, |d| d.line_clamp(2))
        .child(text);
    if !long {
        return desc.into_any_element();
    }
    let toggle_key = key.clone();
    let more = Button::new(SharedString::from(format!("desc-more-{key}")))
        .ghost()
        .label(SharedString::from(if open { "收起 ⌃" } else { "…" }))
        .tooltip(SharedString::from(if open { "收起描述" } else { "展开完整描述" }))
        .on_click(cx.listener(move |view, _, _, cx| {
            view.desc_expanded = if view.desc_expanded.as_deref() == Some(toggle_key.as_str()) {
                None
            } else {
                Some(toggle_key.clone())
            };
            cx.notify();
        }))
        .into_any_element();
    v_flex().w_full().min_w_0().gap(px(2.)).child(desc).child(h_flex().child(more)).into_any_element()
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
                        .line_height(relative(1.4))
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
                .line_height(relative(1.4))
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
                .line_height(relative(1.4))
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
                .w_full()
                .min_w_0()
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
                        .flex_1()
                        .min_w_0()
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


/// 折叠条：与设置页折叠分区同一套 UI（Chevron 图标 + 半粗灰标题，默认收起）。
/// section: 1 社区插件、2 美化在线列表、3 已安装·插件、4 已安装·美化插件。
fn fold_header(
    id: &'static str,
    label: &'static str,
    section: u8,
    folded: bool,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    h_flex()
        .id(id)
        .w_full()
        .items_center()
        .gap(px(6.))
        .py(px(4.))
        .cursor_pointer()
        .child(
            Icon::new(if folded {
                IconName::ChevronRight
            } else {
                IconName::ChevronDown
            })
            .size(px(14.))
            .text_color(theme.muted_foreground),
        )
        .child(
            div()
                .text_size(px(13.))
                .font_semibold()
                .text_color(theme.muted_foreground)
                .child(label),
        )
        .on_click(cx.listener(move |view, _, _, cx| match section {
            1 => view.toggle_community_fold(cx),
            2 => view.toggle_beautify_fold(cx),
            3 => view.toggle_installed_plugins_fold(cx),
            4 => view.toggle_installed_packs_fold(cx),
            5 => view.toggle_installed_stage_fold(cx),
            7 => view.toggle_beautify_rhythm_fold(cx),
            8 => view.toggle_beautify_bar_fold(cx),
            _ => view.toggle_installed_audio_fold(cx),
        }))
        .into_any_element()
}

/// 「已安装」页里的美化插件（样式包）卡片：直接复用普通插件卡片的 card() 布局
/// Style sub-plugins bundled inside the Folia stage pack. Each one follows the
/// same card conventions as top-level packs: ellipsis detail toggle + enable switch.
fn stage_style_children(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> Vec<AnyElement> {
    let zh = view.lang == crate::settings::Language::Chinese;
    const STYLES: [(&str, &str, &str, &str, &str); 19] = [
        ("classic", "Classic · Luminous", "经典 · 流光", "Glowing classic word-by-word lyrics.", "经典逐词发光歌词。"),
        ("sonnet", "Sonnet", "商籁", "Editorial typography with motion graphics and post effects.", "排版感动态图形与后期特效。"),
        ("tune", "Tune", "律动", "Retro synth scene synced to the beat.", "随节拍律动的复古合成器场景。"),
        ("still", "Still", "静帧", "Minimal still frame with a halo ring.", "极简静帧与光环。"),
        ("tempera", "Tempera", "蛋彩", "Layered painted glyphs with depth of field.", "带景深与色块的蛋彩字效。"),
        ("tilt", "Tilt", "倾斜", "Split and tilted lyric ribbons.", "拆分倾斜的歌词光带。"),
        ("partita", "Partita", "云阶", "Staggered stair-step layout.", "错落阶梯式排版。"),
        ("fume", "Fume", "烟雾", "Smoke plumes and camera drift.", "烟雾柱与镜头漂移。"),
        ("claddagh", "Claddagh", "克拉达", "Circular ring lyric arrangement.", "圆环歌词与聚焦缩放。"),
        ("monet", "Monet", "莫奈", "Painterly wash with portrait and audio bars.", "绘画笔触背景、画像与音频条。"),
        ("pendolo", "Pendolo", "钟摆", "Pendulum dial with watch-face mechanics.", "钟摆表盘与机械刻度。"),
        ("cappella", "Cappella", "卡佩拉", "Emoji bubbles and avatar reactions.", "情绪气泡与头像反应。"),
        ("diorama", "Diorama", "镜台", "3D diorama geometry and floating particles.", "三维镜台几何体与悬浮粒子。"),
        ("cadenza", "Cadenza", "华彩", "Flourished calligraphic beams and glow.", "花体光束与辉光。"),
        ("lumiere", "Lumière", "绘光", "Light-painted fog, motes and bloom.", "绘光雾气、光尘与泛光。"),
        ("hanabi", "Hanabi", "花火", "Fireworks bursting behind the lyrics.", "歌词后方绽放的烟花。"),
        ("machi", "Machi", "町景", "Night street scenes with depth of field.", "带景深的夜间街景。"),
        ("metaphor", "Metaphor", "隐喻", "Graphic halftone blobs and geometric motion.", "半调流体与几何动态。"),
        ("nebbia", "Nebbia", "雾笺", "Fogged glass handwriting with rain and snow.", "带雨雪的雾面玻璃手写字。"),
    ];
    let mut rows: Vec<AnyElement> = Vec::new();
    rows.push(div().text_size(px(12.)).font_semibold().text_color(theme.muted_foreground)
        .child(if zh { "舞台内样式扩展 · 已包含在舞台组件中" } else { "Stage style extensions · included with the stage pack" })
        .into_any_element());
    for (id, en, zh_name, desc_en, desc_zh) in STYLES {
        let on = crate::settings::heavy_style_on(&view.settings.floating, id);
        let name = if zh { zh_name } else { en };
        let desc = if zh { desc_zh } else { desc_en };
        let detail_open = view.stage_style_open.as_deref() == Some(id);
        let left = v_flex().flex_1().min_w_0().gap(px(2.))
            .child(h_flex().gap(px(6.)).items_center()
                .child(div().text_size(px(12.5)).text_color(theme.foreground).child(name.to_string()))
                .child(div().text_size(px(10.5)).text_color(theme.muted_foreground.opacity(0.7)).child(format!("{id} · v1.0.0"))))
            .when(detail_open, |v| v.child(div().text_size(px(11.)).text_color(theme.muted_foreground).child(desc.to_string())))
            .into_any_element();
        let id_more = id.to_string();
        let more = Button::new(SharedString::from(format!("stage-style-more-{id}")))
            .ghost()
            .icon(Icon::new(IconName::Ellipsis).size(px(14.)))
            .tooltip(if zh { "查看样式详情" } else { "Style details" })
            .on_click(cx.listener(move |view, _, _, cx| {
                view.stage_style_open = if view.stage_style_open.as_deref() == Some(id_more.as_str()) { None } else { Some(id_more.clone()) };
                cx.notify();
            }))
            .into_any_element();
        let id_sw = id.to_string();
        let sw_entity = cx.entity().downgrade();
        let switch = gpui_kit::component::switch::Switch::new(SharedString::from(format!("stage-style-switch-{id}")))
            .checked(on)
            .tooltip(if zh { "启用该样式" } else { "Enable style" })
            .on_click(move |next, _, cx| {
                let next = *next;
                let id_sw = id_sw.clone();
                let _ = sw_entity.update(cx, |view, cx| {
                    view.settings.floating.heavy_style_enabled.insert(id_sw.clone(), next);
                    if !next && view.settings.floating.heavy_stage_lyrics_style == id_sw {
                        view.settings.floating.heavy_stage_lyrics_style = crate::settings::heavy_first_style(&view.settings.floating);
                    }
                    view.settings.save();
                    cx.notify();
                });
            })
            .into_any_element();
        rows.push(h_flex().items_center().gap(px(6.)).py(px(3.)).child(left).child(more).child(switch).into_any_element());
    }
    // 已安装的 Folia 社区样式 / 调参插件统一纳入舞台大插件的子项管理：
    // 开关、详情（完整描述）与卸载都和其它样式子项使用同一行布局。
    let mods = crate::folia_mods::installed_mods();
    if !mods.is_empty() {
        rows.push(
            div()
                .mt(px(6.))
                .pt(px(6.))
                .text_size(px(12.))
                .font_semibold()
                .text_color(theme.muted_foreground)
                .child(if zh { "已安装的社区样式 / 调参插件" } else { "Installed community styles / tuning mods" })
                .into_any_element(),
        );
    }
    for m in mods {
        let name = m.name.clone();
        let desc = m.description.clone();
        let key = format!("mod:{}", m.id);
        let detail_open = view.stage_style_open.as_deref() == Some(key.as_str());
        let left = v_flex().flex_1().min_w_0().gap(px(2.))
            .child(h_flex().gap(px(6.)).items_center()
                .child(div().text_size(px(12.5)).text_color(theme.foreground).child(name))
                .child(div().text_size(px(10.5)).text_color(theme.muted_foreground.opacity(0.7)).child(format!("{} · v{}", m.id, m.version))))
            .when(detail_open, |v| {
                let del_id = m.id.clone();
                let weak = cx.entity().downgrade();
                v.child(div().w_full().min_w_0().text_size(px(11.)).line_height(relative(1.4)).text_color(theme.muted_foreground).child(desc))
                    .child(h_flex().mt(px(2.)).child(
                        Button::new(SharedString::from(format!("stage-mod-remove-{}", m.id)))
                            .ghost()
                            .label(SharedString::from(if zh { "卸载" } else { "Uninstall" }))
                            .on_click(move |_, _, cx| {
                                let id = del_id.clone();
                                let _ = weak.update(cx, |view, cx| view.folia_mod_remove(id, cx));
                            }),
                    ))
            })
            .into_any_element();
        let key_toggle = key.clone();
        let more = Button::new(SharedString::from(format!("stage-mod-more-{}", m.id)))
            .ghost()
            .icon(Icon::new(IconName::Ellipsis).size(px(14.)))
            .tooltip(if zh { "查看详情 / 卸载" } else { "Details / uninstall" })
            .on_click(cx.listener(move |view, _, _, cx| {
                view.stage_style_open = if view.stage_style_open.as_deref() == Some(key_toggle.as_str()) { None } else { Some(key_toggle.clone()) };
                cx.notify();
            }))
            .into_any_element();
        let sw_id = m.id.clone();
        let sw_entity = cx.entity().downgrade();
        let switch = gpui_kit::component::switch::Switch::new(SharedString::from(format!("stage-mod-switch-{}", m.id)))
            .checked(m.enabled)
            .tooltip(if zh { "启用该插件" } else { "Enable plugin" })
            .on_click(move |next, _, cx| {
                let next = *next;
                let id = sw_id.clone();
                let _ = sw_entity.update(cx, |view, cx| view.folia_mod_set_enabled(id, next, cx));
            })
            .into_any_element();
        rows.push(h_flex().items_center().gap(px(6.)).py(px(3.)).child(left).child(more).child(switch).into_any_element());
    }
    vec![v_flex().gap(px(2.)).pt(px(6.)).border_t(px(1.)).border_color(theme.border).children(rows).into_any_element()]
}

/// （字母图块 + 名称/版本 + 来源行 + 末尾「…」菜单 + 启用开关）。
fn installed_packs(view: &AppView, theme: &Theme, stage_only: bool, cx: &mut Context<AppView>) -> Vec<AnyElement> {
    use crate::style_pack;
    let zh = view.lang == crate::settings::Language::Chinese;
    let t = |en: &str, z: &str| if zh { z.to_string() } else { en.to_string() };
    let lang = view.lang;
    let mut out: Vec<AnyElement> = Vec::new();
    for pack in style_pack::CATALOG.iter().filter(|p| style_pack::is_installed(p.id) && (p.kind == "stage") == stage_only) {
        let enabled = style_pack::is_enabled(pack.id);
        let name = t(pack.name_en, pack.name_zh);
        let desc = t(pack.desc_en, pack.desc_zh);
        let kind = match pack.kind {
            "bar" => t("Bar Style", "条样式"),
            "rhythm" => t("Rhythm", "律动"),
            _ => t("Stage", "舞台"),
        };
        let tile = monogram(&name, pack.id);
        let about = vec![
            h_flex()
                .gap(px(6.))
                .items_baseline()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .text_size(px(14.5))
                        .font_semibold()
                        .text_color(theme.foreground)
                        .child(name),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(12.))
                        .text_color(theme.muted_foreground.opacity(0.7))
                        .child(format!("v{}", pack.version)),
                )
                .into_any_element(),
            div()
                .text_size(px(12.))
                .text_color(theme.muted_foreground)
                .child(format!("{} · {} · {}", pack.id, kind, pack.author))
                .into_any_element(),
            expandable_desc(desc, format!("pack:{}", pack.id), view, theme, cx),
        ];
        let weak = cx.entity().downgrade();
        let id = pack.id;
        let more_label = format!("{}…", t("More for", "更多：").trim_end_matches('：'));
        let remove_label = i18n::tr(lang, "Remove…");
        let upd_weak = cx.entity().downgrade();
        let upd_label = i18n::tr(lang, "Check for Updates");
        let folder_label = i18n::tr(lang, "Show Folder");
        let more = Button::new(SharedString::from(format!("pack-more-{id}")))
            .ghost()
            .icon(Icon::new(IconName::Ellipsis).size(px(16.)))
            .tooltip(more_label.clone())
            .accessibility_label(more_label)
            .dropdown_menu_with_anchor(Anchor::BottomRight, move |mut menu, _, _| {
                let update = upd_weak.clone();
                menu = menu.item(PopupMenuItem::new(upd_label).on_click(move |_, _, cx| {
                    let _ = update.update(cx, |view, cx| view.pack_download(id, cx));
                }));
                menu = menu.item(PopupMenuItem::new(folder_label).on_click(move |_, _, _| {
                    let _ = jiyin_platform::reveal(&crate::style_pack::install_dir());
                }));
                let remove = weak.clone();
                menu.separator().item(
                    PopupMenuItem::new(remove_label).on_click(move |_, _, cx| {
                        let _ = remove.update(cx, |view, cx| view.pack_remove(id, cx));
                    }),
                )
            })
            .into_any_element();
        let switch_label = format!("{} {}", t("Enable", "启用"), id);
        let sw_entity = cx.entity().downgrade();
        let switch = gpui_kit::component::switch::Switch::new(SharedString::from(format!("pack-enabled-{id}")))
            .checked(enabled)
            .tooltip(switch_label.clone())
            .accessibility_label(switch_label)
            .on_click(move |next, _, cx| {
                let _ = sw_entity.update(cx, |view, cx| view.pack_set_enabled(id, *next, cx));
            })
            .into_any_element();
        let body = if pack.id == "stage-folia" && enabled {
            stage_style_children(view, theme, cx)
        } else {
            Vec::new()
        };
        out.push(card(
            SharedString::from(format!("pack-card-{id}")),
            theme,
            tile,
            about,
            vec![more, switch],
            body,
            enabled,
            false,
            None,
        ));
    }
    out
}

fn render_shop(
    view: &mut AppView,
    window: &mut Window,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let zh = view.lang == crate::settings::Language::Chinese;
    let seg_width = if zh { 66. } else { 92. };
    let tabs: [(&'static str, &'static str, &'static str, u8); 5] = [
        ("plugins-tab-installed", "Installed", "已安装", 0),
        ("plugins-tab-audio", "Audio", "音源", 1),
        ("plugins-tab-beautify", "Beautify", "美化", 2),
        ("plugins-tab-stage", "Stage", "舞台", 3),
        ("plugins-tab-sound", "Sound", "音效", 4),
    ];
    let mut tab_row = h_flex()
        .h(px(24.))
        .p(px(2.))
        .rounded(px(6.))
        .bg(if theme.background.l < 0.5 {
            crate::sidebar::ink(255, 255, 255, 0.08)
        } else {
            crate::sidebar::ink(0, 0, 0, 0.06)
        });
    for (id, en, cn, tab) in tabs {
        tab_row = tab_row.child(shop_tab(view, id, if zh { cn } else { en }, tab, seg_width, theme, cx));
    }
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
        .child(tab_row)
        .child(div().ml(px(-8.)).child(install_menu(view, cx)))
        .into_any_element()];
    match view.plugins_tab {
        0 => children.push(installed_shop(view, window, theme, cx)),
        1 => children.push(online_audio(view, window, theme, cx)),
        2 => children.push(online_beautify(view, window, theme, cx)),
        3 => children.push(online_stage(view, window, theme, cx)),
        _ => children.push(online_sound(view, theme)),
    }
    v_flex().children(children).into_any_element()
}

fn shop_tab(
    view: &AppView,
    id: &'static str,
    label: &'static str,
    tab: u8,
    width: f32,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let selected = view.plugins_tab == tab;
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
        .id(id)
        .w(px(width))
        .h(px(20.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .cursor_pointer()
        .text_color(theme.foreground)
        .when(selected, |piece| {
            let piece = piece.bg(capsule);
            if dark {
                piece
            } else {
                piece.shadow(vec![
                    BoxShadow::new(px(0.), px(0.5), crate::sidebar::ink(0, 0, 0, 0.2))
                        .blur_radius(px(1.)),
                    BoxShadow::new(px(0.), px(1.), crate::sidebar::ink(0, 0, 0, 0.06))
                        .blur_radius(px(3.)),
                ])
            }
        })
        .when(!selected, |piece| {
            let hover = if dark {
                crate::sidebar::ink(255, 255, 255, 0.06)
            } else {
                crate::sidebar::ink(0, 0, 0, 0.04)
            };
            piece.hover(move |p| p.bg(hover)).active(move |p| p.bg(divider))
        })
        .on_click(cx.listener(move |view, _, _, cx| view.choose_plugins_tab_mode(tab, cx)))
        .child(div().text_size(px(13.)).child(label))
        .into_any_element()
}

fn installed_shop(
    view: &mut AppView,
    window: &mut Window,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let zh = view.lang == crate::settings::Language::Chinese;
    let mut children: Vec<AnyElement> = Vec::new();
    let mut cards: Vec<AnyElement> = Vec::new();
    for index in 0..view.sources.len() {
        let info = &view.infos[index];
        let marked = view.plugin_marked.as_deref() == Some(info.id.as_str());
        if info.id == "local" {
            cards.push(local_card(view, index, theme, cx));
        } else {
            let anchor = if marked { Some(view.plugin_scroll_anchor.clone()) } else { None };
            cards.push(plugin_card(view, index, info, theme, marked, anchor, cx));
        }
    }
    let mut packs = installed_packs(view, theme, false, cx);
    let mut stage_packs = installed_packs(view, theme, true, cx);
    if view.plugin_reveal {
        view.installed_plugins_folded = false;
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
    let empty_hint = |text: &'static str, theme: &Theme| -> AnyElement {
        div()
            .py(px(14.))
            .text_size(px(12.5))
            .text_color(theme.muted_foreground)
            .child(text)
            .into_any_element()
    };
    // 1. 音源与脚本
    children.push(fold_header(
        "fold-installed-plugins",
        if zh { "音源与脚本" } else { "Audio & Scripts" },
        3,
        view.installed_plugins_folded,
        theme,
        cx,
    ));
    if !view.installed_plugins_folded {
        if cards.is_empty() {
            children.push(empty_hint(if zh { "暂无已安装的音源或脚本插件" } else { "No audio or script plugins installed" }, theme));
        } else {
            children.push(v_flex().gap(px(12.)).mt(px(6.)).mb(px(10.)).children(cards).into_any_element());
        }
    }
    // 2. 美化
    children.push(fold_header(
        "fold-installed-packs",
        if zh { "美化" } else { "Beautify" },
        4,
        view.installed_packs_folded,
        theme,
        cx,
    ));
    if !view.installed_packs_folded {
        if packs.is_empty() {
            children.push(empty_hint(if zh { "暂无已安装的美化插件" } else { "No beautify plugins installed" }, theme));
        } else {
            children.push(v_flex().gap(px(12.)).mt(px(6.)).mb(px(10.)).children(packs.drain(..)).into_any_element());
        }
    }
    // 3. 舞台
    children.push(fold_header(
        "fold-installed-stage",
        if zh { "舞台" } else { "Stage" },
        5,
        view.installed_stage_folded,
        theme,
        cx,
    ));
    if !view.installed_stage_folded {
        if stage_packs.is_empty() {
            children.push(empty_hint(if zh { "暂无已安装的舞台插件" } else { "No stage plugins installed" }, theme));
        } else {
            children.push(v_flex().gap(px(12.)).mt(px(6.)).mb(px(10.)).children(stage_packs.drain(..)).into_any_element());
        }
    }
    // 4. 音效
    children.push(fold_header(
        "fold-installed-audio-effects",
        if zh { "音效" } else { "Sound" },
        6,
        view.installed_audio_folded,
        theme,
        cx,
    ));
    if !view.installed_audio_folded {
        children.push(empty_hint(
            if zh { "音效插件暂未开放，敬请期待" } else { "Sound effect plugins are not available yet" },
            theme,
        ));
    }
    v_flex().w_full().children(children).into_any_element()
}

fn source_manager(
    view: &AppView,
    tab: u8,
    builtin_en: Option<&'static str>,
    builtin_zh: Option<&'static str>,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let zh = view.lang == crate::settings::Language::Chinese;
    let custom: Vec<String> = match tab {
        1 => view.settings.plugin_sources_audio.clone(),
        2 => view.settings.plugin_sources_beautify.clone(),
        _ => view.settings.plugin_sources_stage.clone(),
    };
    let mut chips: Vec<AnyElement> = Vec::new();
    if let (Some(en), Some(cn)) = (builtin_en, builtin_zh) {
        chips.push(
            div()
                .h(px(26.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(5.))
                .rounded(px(7.))
                .bg(theme.muted)
                .border_1()
                .border_color(theme.border)
                .text_size(px(12.))
                .text_color(theme.foreground)
                .child(if zh { cn } else { en })
                .into_any_element(),
        );
    } else {
        chips.push(
            div()
                .h(px(26.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(7.))
                .bg(theme.muted)
                .text_size(px(12.))
                .text_color(theme.muted_foreground)
                .child(if zh { "内置社区：暂无" } else { "Built-in community: none yet" })
                .into_any_element(),
        );
    }
    for (index, url) in custom.iter().enumerate() {
        let shown = url
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_end_matches('/');
        let shown = if shown.chars().count() > 34 {
            format!("{}…", shown.chars().take(34).collect::<String>())
        } else {
            shown.to_string()
        };
        chips.push(
            h_flex()
                .h(px(26.))
                .gap(px(4.))
                .items_center()
                .rounded(px(7.))
                .bg(theme.muted)
                .border_1()
                .border_color(theme.border)
                .pl(px(9.))
                .pr(px(4.))
                .child(div().text_size(px(12.)).text_color(theme.foreground).child(shown))
                .child(
                    div()
                        .id(SharedString::from(format!("plugin-source-remove-{tab}-{index}")))
                        .size(px(18.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(9.))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.secondary_active))
                        .text_size(px(12.))
                        .text_color(theme.muted_foreground)
                        .child("×")
                        .on_click(cx.listener(move |view, _, _, cx| view.remove_plugin_source(tab, index, cx))),
                )
                .into_any_element(),
        );
    }
    let input = h_flex()
        .w(px(360.))
        .h(px(30.))
        .flex_shrink_0()
        .rounded(px(8.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.muted)
        .child(
            Input::new(&view.plugin_source_input)
                .appearance(false)
                .cleanable(false)
                .h_full()
                .w_full()
                .px(px(10.))
                .text_size(px(12.5)),
        );
    let mut col = v_flex().w_full().gap(px(8.)).mb(px(14.)).child(
        h_flex()
            .w_full()
            .gap(px(8.))
            .items_center()
            .flex_wrap()
            .child(
                div()
                    .text_size(px(12.5))
                    .font_semibold()
                    .text_color(theme.muted_foreground)
                    .child(if zh { "社区源" } else { "Communities" }),
            )
            .children(chips),
    );
    col = col.child(
        h_flex()
            .w_full()
            .gap(px(8.))
            .items_center()
            .child(input)
            .child(
                Button::new("plugin-source-add")
                    .label(SharedString::from(if zh { "添加社区" } else { "Add Community" }))
                    .ghost()
                    .on_click(cx.listener(|view, _, window, cx| view.add_plugin_source(window, cx))),
            ),
    );
    if !view.plugin_source_status.is_empty() {
        col = col.child(
            div()
                .w_full()
                .text_size(px(11.5))
                .line_height(relative(1.4))
                .text_color(theme.muted_foreground)
                .child(view.plugin_source_status.clone()),
        );
    }
    col.into_any_element()
}

pub(crate) fn shop_grid(window: &Window) -> (usize, f32) {
    let content = crate::content_width(window);
    let inner = (content - 2. * crate::PAGE_PAD).max(0.);
    let cols = crate::columns(content, 260.);
    let card_w = ((inner - 16. * (cols as f32 - 1.)) / cols as f32).max(96.);
    (cols, card_w)
}

fn shop_grid_rows(cards: Vec<AnyElement>, cols: usize) -> AnyElement {
    let mut rows: Vec<AnyElement> = Vec::new();
    let mut row: Vec<AnyElement> = Vec::with_capacity(cols);
    for card in cards {
        row.push(card);
        if row.len() == cols {
            rows.push(h_flex().w_full().gap(px(16.)).children(row.drain(..)).into_any_element());
        }
    }
    if !row.is_empty() {
        rows.push(h_flex().w_full().gap(px(16.)).children(row.drain(..)).into_any_element());
    }
    v_flex().w_full().gap(px(16.)).children(rows).into_any_element()
}

/// Online-shop cover: fetched and cached at the size it is actually drawn
/// (layout size × window scale factor), through the shared lazy viewport
/// loader and the global cover-quality percentage / thumbnail cache.
pub(crate) fn cover_image(
    key: &str,
    url: &str,
    width: f32,
    height: f32,
    dpi: f32,
    theme: &Theme,
) -> AnyElement {
    // Object-fit: cover → the longer side of the box is the needed image side.
    let requested = ((width.max(height) * dpi.max(1.0)).ceil() as u32).clamp(24, 2048);
    div()
        .w_full()
        .h(px(height))
        .flex_shrink_0()
        .rounded(px(10.))
        .overflow_hidden()
        .bg(theme.background)
        .child(crate::lazy::art(
            key,
            url,
            requested,
            crate::lazy::ArtSize::Full,
            |src| {
                img(src)
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .into_any_element()
            },
        ))
        .into_any_element()
}

fn online_audio(view: &mut AppView, window: &mut Window, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let manager = source_manager(
        view,
        1,
        Some("Built-in · MyGo Community (GitHub topic mygo-music-plugin)"),
        Some("内置 · MyGo 音源与脚本社区"),
        theme,
        cx,
    );
    let body = community(view, window, theme, cx);
    v_flex().w_full().child(manager).child(body).into_any_element()
}

fn online_sound(view: &AppView, theme: &Theme) -> AnyElement {
    let zh = view.lang == crate::settings::Language::Chinese;
    v_flex()
        .w_full()
        .items_center()
        .justify_center()
        .py(px(70.))
        .gap(px(8.))
        .child(
            div()
                .text_size(px(15.))
                .font_semibold()
                .text_color(theme.foreground)
                .child(if zh { "音效插件" } else { "Sound Effect Plugins" }),
        )
        .child(
            div()
                .text_size(px(12.5))
                .text_color(theme.muted_foreground)
                .child(if zh { "音效社区暂未开放，敬请期待" } else { "The sound community is not available yet" }),
        )
        .into_any_element()
}

fn beautify_shop_card(
    view: &AppView,
    pack: &crate::style_pack::RemotePack,
    width: f32,
    dpi: f32,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    use crate::style_pack;
    let zh = view.lang == crate::settings::Language::Chinese;
    let installed = style_pack::is_installed(&pack.id);
    let name = if zh && !pack.name_zh.is_empty() { pack.name_zh.clone() } else { pack.name.clone() };
    let full_desc = if zh && !pack.desc_zh.is_empty() { pack.desc_zh.clone() } else { pack.desc.clone() };
    let author = if pack.author.is_empty() { "—".to_string() } else { pack.author.clone() };
    let kind = match pack.kind.as_str() {
        "bar" => if zh { "条样式" } else { "Bar style" },
        "rhythm" => if zh { "律动" } else { "Rhythm" },
        "stage" => if zh { "舞台" } else { "Stage" },
        _ => if zh { "美化" } else { "Beautify" },
    };
    let description = expandable_desc(
        full_desc.clone(),
        format!("beautify:{}", pack.id),
        view,
        theme,
        cx,
    );
    let mut card = v_flex()
        .w(px(width))
        .flex_shrink_0()
        .gap(px(10.))
        .p(px(16.))
        .rounded(px(14.))
        .bg(theme.muted)
        .border(px(0.5))
        .border_color(theme.border);
    if !pack.cover.is_empty() {
        card = card.child(cover_image(
            &format!("shop-beautify-{}", pack.id),
            &pack.cover,
            (width - 32.).max(1.),
            118.,
            dpi,
            theme,
        ));
    }
    let mut links: Vec<(String, String)> = Vec::new();
    if !pack.link.is_empty() {
        links.push((if zh { "主页".into() } else { "Homepage".into() }, pack.link.clone()));
    }
    if let Some(src) = view.pack_source_map.get(&pack.id) {
        links.push((if zh { "来源" } else { "Source" }.into(), style_pack::download_url(src, &pack.id)));
    }
    let detail = crate::app_view::PluginDetail {
        kind: 2,
        id: pack.id.clone(),
        name: name.clone(),
        author: author.clone(),
        version: pack.version.clone(),
        description: full_desc,
        links,
        cover: pack.cover.clone(),
        repo: String::new(),
    };
    let action: AnyElement = if installed {
        div()
            .text_size(px(12.5))
            .font_medium()
            .text_color(theme.muted_foreground)
            .child(if zh { "已安装" } else { "Installed" })
            .into_any_element()
    } else {
        let e = cx.entity().downgrade();
        Button::new(SharedString::from(format!("beautify-install-{}", pack.id)))
            .label(SharedString::from(if zh { "安装" } else { "Install" }))
            .primary()
            .on_click(move |_, _, cx| {
                let detail = detail.clone();
                let _ = e.update(cx, |view, cx| {
                    view.plugin_detail = Some(detail);
                    cx.notify();
                });
            })
            .into_any_element()
    };
    card.child(
        h_flex()
            .gap(px(10.))
            .items_center()
            .child(monogram(&name, &pack.id))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(div().truncate().text_size(px(14.)).font_semibold().text_color(theme.foreground).child(name))
                    .child(div().truncate().text_size(px(12.)).text_color(theme.muted_foreground).child(format!("{} · {}", author, pack.id))),
            ),
    )
    .child(
        div()
            .w_full()
            .min_w_0()
            .min_h(px(48.))
            .child(description),
    )
    .child(
        h_flex()
            .gap(px(8.))
            .items_center()
            .child(div().flex_1().text_size(px(12.)).text_color(theme.muted_foreground).child(format!("{} · v{}", kind, pack.version)))
            .child(action),
    )
    .into_any_element()
}

fn online_beautify(view: &mut AppView, window: &mut Window, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let zh = view.lang == crate::settings::Language::Chinese;
    let manager = source_manager(
        view,
        2,
        Some("Built-in · GitHub Style Packs"),
        Some("内置 · GitHub 样式包社区"),
        theme,
        cx,
    );
    let mut col = v_flex().w_full().gap(px(4.)).child(manager);
    let empty_hint = |text: &'static str, theme: &Theme| -> AnyElement {
        div()
            .py(px(14.))
            .text_size(px(12.5))
            .text_color(theme.muted_foreground)
            .child(text)
            .into_any_element()
    };
    if view.beautify_loading && view.beautify_items.is_empty() {
        col = col.child(
            div().py(px(40.)).self_center().text_size(px(13.)).text_color(theme.muted_foreground)
                .child(if zh { "正在载入…" } else { "Loading…" }),
        );
    } else if view.beautify_items.is_empty() {
        // 在线列表为空（还没发布 / 地址暂时不可达）：只显示空白页提示，不在线下列出全部目录。
        col = col.child(
            v_flex().w_full().items_center().py(px(50.)).gap(px(6.))
                .child(div().text_size(px(13.5)).text_color(theme.muted_foreground)
                    .child(if zh { "暂无美化社区内容" } else { "No beautify community items yet" }))
                .child(div().text_size(px(12.)).text_color(theme.muted_foreground.opacity(0.8))
                    .child(if zh { "可在上方添加自定义美化社区链接（index.json 或下载地址）" } else { "Add a custom beautify community link above" })),
        );
    } else {
        let (cols, card_w) = shop_grid(window);
        let dpi = window.scale_factor();
        // 音乐律动与音量条 / 播放条分成两个独立折叠区，各用同一套卡片网格。
        let groups: [(&'static str, &'static str, &'static str, &'static str, &'static str, bool, u8); 2] = [
            (
                "fold-beautify-rhythm",
                "Music Rhythm",
                "音乐律动",
                "rhythm",
                "No rhythm plugins available",
                view.beautify_rhythm_folded,
                7,
            ),
            (
                "fold-beautify-bars",
                "Progress & Volume Bar Styles",
                "音量条 / 播放条",
                "bar",
                "No bar style plugins available",
                view.beautify_bar_folded,
                8,
            ),
        ];
        for (id, en, cn, kind, empty_en, folded, section) in groups {
            col = col.child(
                v_flex().w_full().mt(px(10.)).child(fold_header(
                    id,
                    if zh { cn } else { en },
                    section,
                    folded,
                    theme,
                    cx,
                )),
            );
            if folded {
                continue;
            }
            let cards: Vec<AnyElement> = view
                .beautify_items
                .iter()
                .filter(|pack| pack.kind == kind)
                .map(|pack| beautify_shop_card(view, pack, card_w, dpi, theme, cx))
                .collect();
            if cards.is_empty() {
                col = col.child(empty_hint(if zh { if kind == "rhythm" { "暂无律动插件" } else { "暂无条样式插件" } } else { empty_en }, theme));
            } else {
                col = col.child(div().mt(px(4.)).w_full().child(shop_grid_rows(cards, cols)));
            }
        }
    }
    if !view.pack_status.is_empty() {
        col = col.child(div().mt(px(10.)).text_size(px(12.)).text_color(theme.muted_foreground).child(view.pack_status.clone()));
    }
    col.into_any_element()
}

fn stage_shop_card(
    view: &AppView,
    entry: &crate::folia_mods::MarketEntry,
    width: f32,
    dpi: f32,
    installed: bool,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let zh = view.lang == crate::settings::Language::Chinese;
    let name = entry.name.clone();
    let author = if entry.author.is_empty() { "—".to_string() } else { entry.author.clone() };
    let full_desc = entry.description.clone();
    let description = expandable_desc(
        full_desc.clone(),
        format!("folia-market:{}", entry.id),
        view,
        theme,
        cx,
    );
    let mut links: Vec<(String, String)> = Vec::new();
    if !entry.download_url.is_empty() {
        links.push((if zh { "下载地址".into() } else { "Download".into() }, entry.download_url.clone()));
    }
    if !entry.preview_url.is_empty() {
        links.push((if zh { "封面 / 预览".into() } else { "Cover / Preview".into() }, entry.preview_url.clone()));
    }
    let detail = crate::app_view::PluginDetail {
        kind: 3,
        id: entry.id.clone(),
        name: name.clone(),
        author: author.clone(),
        version: entry.version.clone(),
        description: full_desc,
        links,
        cover: entry.preview_url.clone(),
        repo: String::new(),
    };
    let busy_this = view.folia_mod_busy.as_deref() == Some(entry.id.as_str());
    let action: AnyElement = if installed {
        div().text_size(px(12.5)).font_medium().text_color(theme.muted_foreground)
            .child(if zh { "已安装" } else { "Installed" }).into_any_element()
    } else {
        let e = cx.entity().downgrade();
        Button::new(SharedString::from(format!("stage-shop-install-{}", entry.id)))
            .label(SharedString::from(if busy_this {
                if zh { "下载中…" } else { "Downloading…" }
            } else if zh { "安装" } else { "Install" }))
            .primary()
            .disabled(view.folia_mod_busy.is_some())
            .on_click(move |_, _, cx| {
                let detail = detail.clone();
                let _ = e.update(cx, |view, cx| {
                    view.plugin_detail = Some(detail);
                    cx.notify();
                });
            })
            .into_any_element()
    };
    let mut card = v_flex()
        .w(px(width))
        .flex_shrink_0()
        .gap(px(10.))
        .p(px(16.))
        .rounded(px(14.))
        .bg(theme.muted)
        .border(px(0.5))
        .border_color(theme.border);
    if !entry.preview_url.is_empty() {
        card = card.child(cover_image(
            &format!("shop-stage-{}", entry.id),
            &entry.preview_url,
            (width - 32.).max(1.),
            128.,
            dpi,
            theme,
        ));
    }
    card.child(
        h_flex()
            .gap(px(10.))
            .items_center()
            .child(monogram(&name, &entry.id))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(div().truncate().text_size(px(14.)).font_semibold().text_color(theme.foreground).child(name))
                    .child(div().truncate().text_size(px(12.)).text_color(theme.muted_foreground)
                        .child(format!("{} · {} · v{}", author, entry.id, entry.version))),
            ),
    )
    .child(
        div()
            .w_full()
            .min_w_0()
            .min_h(px(48.))
            .child(description),
    )
    .child(
        h_flex()
            .gap(px(8.))
            .items_center()
            .child(div().flex_1().text_size(px(12.)).text_color(theme.muted_foreground)
                .child(format!("{} · v{}", if zh { "舞台样式" } else { "Stage style" }, entry.version)))
            .child(action),
    )
    .into_any_element()
}

/// 舞台页顶部的重型舞台运行时分发卡片：Folia 组件默认不内置，用户主动点
/// 安装后才从 GitHub 下载/解压到集中插件目录；已安装后的开关与卸载统一在
/// 「已安装 → 舞台」里管理。
fn stage_runtime_card(
    view: &AppView,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    use crate::style_pack;
    let zh = view.lang == crate::settings::Language::Chinese;
    let info = style_pack::CATALOG.iter().find(|p| p.id == "stage-folia");
    let installed = style_pack::is_installed("stage-folia");
    let enabled = style_pack::is_enabled("stage-folia");
    let name = info.map(|p| if zh { p.name_zh } else { p.name_en }).unwrap_or("Folia Stage");
    let desc = info.map(|p| if zh { p.desc_zh } else { p.desc_en }).unwrap_or("");
    let detail = crate::app_view::PluginDetail {
        kind: 4,
        id: "stage-folia".into(),
        name: name.into(),
        author: info.map(|p| p.author).unwrap_or("").into(),
        version: info.map(|p| p.version).unwrap_or("1.0.0").into(),
        description: desc.into(),
        links: vec![(
            if zh { "下载地址".into() } else { "Download".into() },
            style_pack::download_url("", "stage-folia"),
        )],
        cover: String::new(),
        repo: String::new(),
    };
    let status = if installed {
        if zh {
            if enabled { "已安装 · 已启用（在“已安装 → 舞台”中管理）" } else { "已安装 · 已停用（在“已安装 → 舞台”中管理）" }
        } else if enabled {
            "Installed · enabled (manage in Installed → Stage)"
        } else {
            "Installed · disabled (manage in Installed → Stage)"
        }
    } else if zh {
        "未安装 · 点击查看完整简介并下载"
    } else {
        "Not installed · open for full details and download"
    };
    let weak = cx.entity().downgrade();
    let button_label = if installed {
        if zh { "查看详情" } else { "Details" }
    } else if zh {
        "查看并安装"
    } else {
        "Details & Install"
    };
    let button = Button::new("stage-runtime-details")
        .label(SharedString::from(button_label))
        .when(!installed, |b| b.primary())
        .when(installed, |b| b.ghost())
        .on_click(move |_, _, cx| {
            let detail = detail.clone();
            let _ = weak.update(cx, |view, cx| {
                view.plugin_detail = Some(detail);
                cx.notify();
            });
        });
    v_flex()
        .w_full()
        .gap(px(10.))
        .p(px(16.))
        .mb(px(16.))
        .rounded(px(14.))
        .bg(theme.muted)
        .border(px(0.5))
        .border_color(theme.border)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap(px(12.))
                .child(monogram(name, "stage-folia"))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_semibold()
                                .text_color(theme.foreground)
                                .child(name.to_string()),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.muted_foreground)
                                .child(status),
                        ),
                )
                .child(button.into_any_element()),
        )
        .child(
            div()
                .w_full()
                .text_size(px(12.5))
                .line_height(relative(1.45))
                .text_color(theme.muted_foreground)
                .child(desc.to_string()),
        )
        .into_any_element()
}

fn online_stage(view: &mut AppView, window: &mut Window, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let zh = view.lang == crate::settings::Language::Chinese;
    let manager = source_manager(
        view,
        3,
        Some("Built-in · Folia Community"),
        Some("内置 · Folia 舞台社区"),
        theme,
        cx,
    );
    let mut col = v_flex().w_full().child(manager);
    col = col.child(stage_runtime_card(view, theme, cx));
    if view.folia_market_loading && view.folia_market_items.is_empty() {
        col = col.child(
            div().py(px(40.)).self_center().text_size(px(13.)).text_color(theme.muted_foreground)
                .child(if zh { "正在载入…" } else { "Loading…" }),
        );
    } else if view.folia_market_items.is_empty() {
        col = col.child(
            v_flex().w_full().items_center().py(px(50.)).gap(px(6.))
                .child(div().text_size(px(13.5)).text_color(theme.muted_foreground)
                    .child(if zh { "暂无舞台样式插件" } else { "No stage style mods found" }))
                .child(div().text_size(px(12.)).text_color(theme.muted_foreground.opacity(0.8))
                    .child(if zh { "可在上方添加自定义舞台社区链接（catalog.json 或 GitHub 仓库）" } else { "Add a custom stage community link above" })),
        );
    } else {
        let (cols, card_w) = shop_grid(window);
        let dpi = window.scale_factor();
        let total = view.folia_market_items.len();
        view.stage_shop_cols = cols.max(1);
        // 首次加载或窗口很高时内容可能还没超出一屏，没有滚动事件可依赖；
        // 这里补足到出现滚动条为止，保证用户不会卡在“看得见但滚不动”的状态。
        if total > cols * view.stage_shop_rows.max(2)
            && f32::from(view.page_scroll.max_offset().y) <= 0.
            && view.page_scroll.bounds().size.height > px(0.)
        {
            view.stage_shop_rows = view.stage_shop_rows.saturating_add(2);
            cx.notify();
        }
        let limit = (cols * view.stage_shop_rows.max(2)).min(total);
        let installed_ids: std::collections::HashSet<String> =
            crate::folia_mods::installed_mods()
                .into_iter()
                .map(|m| m.id)
                .collect();
        let cards: Vec<AnyElement> = view
            .folia_market_items
            .iter()
            .take(limit)
            .map(|entry| {
                let installed = installed_ids.contains(&entry.id);
                stage_shop_card(view, entry, card_w, dpi, installed, theme, cx)
            })
            .collect();
        col = col.child(shop_grid_rows(cards, cols));
        if total > limit {
            let remaining = total - limit;
            col = col.child(
                h_flex()
                    .w_full()
                    .justify_center()
                    .pt(px(6.))
                    .pb(px(4.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.muted_foreground)
                            .child(if zh {
                                format!("继续向下滚动，自动加载更多（还有 {remaining} 个）")
                            } else {
                                format!("Scroll down to load more automatically ({remaining} left)")
                            }),
                    ),
            );
        }
    }
    if !view.folia_mod_status.is_empty() {
        col = col.child(div().mt(px(10.)).text_size(px(12.)).text_color(theme.muted_foreground).child(view.folia_mod_status.clone()));
    }
    col.into_any_element()
}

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
