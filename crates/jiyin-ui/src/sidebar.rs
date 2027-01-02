//! The sidebar: the source switcher, the search field, the source's
//! navigation, the listener's playlists and the account. The measurements
//! follow `ui_main.go` and `ui_account.go`.

use crate::{i18n, AppView, Route, SIDEBAR_WIDTH};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_core::{NavItem, Playlist};

pub fn render(view: &AppView, cx: &mut Context<AppView>) -> Div {
    let theme = cx.theme().clone();
    let mut items: Vec<AnyElement> = navigation(view)
        .into_iter()
        .filter_map(|nav| {
            let route = route_of(view, &nav)?;
            Some(nav_row(view, &nav, route, &theme, cx))
        })
        .collect();
    // What was last searched for keeps its way back, as MyGo keeps it.
    if let Some(route) = &view.last_search {
        items.push(search_row(route.clone(), view, &theme, cx));
    }
    // The listener's playlists, as MyGo lists them under the navigation.
    let mine: Vec<&Playlist> = view.playlists.iter().filter(|list| list.mine).collect();
    let saved: Vec<&Playlist> = view.playlists.iter().filter(|list| !list.mine).collect();
    let can_create = view.sources[view.active].can("createPlaylist");
    if !mine.is_empty() || can_create {
        items.extend(playlist_list(
            "mine",
            view.t("My Playlists"),
            mine,
            view.mine_collapsed,
            can_create,
            view,
            &theme,
            cx,
        ));
    }
    if !saved.is_empty() {
        items.extend(playlist_list(
            "saved",
            view.t("Saved Playlists"),
            saved,
            view.saved_collapsed,
            false,
            view,
            &theme,
            cx,
        ));
    }
    // The sources there is a choice between. The switcher at the top of the
    // sidebar is a line of text, not a list, and only shows once there is
    // another, as `sourceSwitcher` in `ui_main.go` decides.
    let sources: Vec<(usize, String)> = view
        .infos
        .iter()
        .enumerate()
        .filter(|(index, _)| view.plugin_enabled(*index))
        .map(|(index, info)| (index, info.name.clone()))
        .collect();
    // The navigation scrolls as Go's `sidebar` scrolls it: the scroll box
    // reaches 6 past the padding on either side (`Margin(0, -6)`,
    // `Padding(0, 6)`), so the bar it lays along its right edge sits in
    // that gutter, clear of the rows.
    // Every row keeps its own height when the playlists run past the sidebar:
    // the list scrolls rather than squeezing the navigation and the rows
    // above it, as Go's ScrollView keeps its children's sizes.
    let items: Vec<AnyElement> = items
        .into_iter()
        .map(|item| div().flex_shrink_0().child(item).into_any_element())
        .collect();
    let scroller = v_flex()
        .id("sidebar-nav")
        .size_full()
        .min_h_0()
        .gap_1()
        .pl(px(6.))
        .pr(px(crate::scrollbar::GUTTER))
        .children(items)
        .track_scroll(&view.nav_scroll)
        .overflow_y_scroll();
    let navigation_list = div()
        .relative()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .mx(px(-6.))
        .child(scroller)
        .child(crate::scrollbar::vertical(
            "sidebar-nav-bar",
            &view.nav_scroll,
            crate::scrollbar::BarInsets::default(),
        ))
        .into_any_element();

    // The list under the search field, once there is something to list and
    // the field is drawn where the last frame left it.
    let query = view.search.read(cx).value().trim().to_string();
    let show_list =
        view.search_open && (!query.is_empty() || !view.settings.search_history.is_empty());
    let popup = if show_list {
        view.search_bounds
            .map(|bounds| deferred(search_popup(view, &query, bounds, &theme, cx)))
    } else {
        None
    };

    let mut top: Vec<AnyElement> = Vec::new();
    if sources.len() > 1 {
        top.push(source_switcher(view, &sources, &theme, cx));
    }
    // The search field keeps 14 below it before the navigation starts, as
    // `searchField` in `ui_suggest.go` sets its margin.
    top.push(
        div()
            .mb(px(14.))
            .child(search_field(view, &theme, cx))
            .into_any_element(),
    );

    // The sources to pick from, drawn over the rest of the sidebar once the
    // switcher is open so the navigation and the account never cover it.
    let menu = if view.source_open && sources.len() > 1 {
        view.source_bounds
            .map(|bounds| deferred(source_menu(view, &sources, bounds, &theme, cx)))
    } else {
        None
    };

    // The sidebar has no border of its own and no strip above it: the search
    // field sits at the top, under the switcher once there is one, and the
    // window moves by the strip over the pages.
    v_flex()
        .relative()
        .w(px(SIDEBAR_WIDTH))
        .h_full()
        .flex_shrink_0()
        .bg(theme.sidebar)
        .px(px(14.))
        .pt(px(14.))
        .pb(px(14.))
        .gap(px(4.))
        .children(top)
        .child(navigation_list)
        .child(plugins_row(view, &theme, cx))
        .child(settings_row(view, &theme, cx))
        .child(
            v_flex()
                .relative()
                .gap(px(4.))
                .child(account_row(view, &theme, cx))
                .when(view.account_open && view.account().is_some(), |footer| {
                    footer.child(account_menu(view, &theme, cx))
                }),
        )
        .when_some(menu, |root, menu| root.child(menu))
        .when_some(popup, |root, popup| root.child(popup))
}

/// The line atop the sidebar that opens the list of sources, as
/// `sourceSwitcher` in `ui_main.go` draws it: one line of text in the muted
/// ink with a pair of chevrons, and the hover and open colors of a button.
fn source_switcher(
    view: &AppView,
    sources: &[(usize, String)],
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    assert!(sources.len() > 1);
    let open = view.source_open;
    let theme = theme.clone();
    let sem = if theme_is_dark(&theme) {
        &crate::DARK_SEMANTIC
    } else {
        &crate::LIGHT_SEMANTIC
    };
    let hover = semantic_hsla(sem.state_hover);
    let open_bg = semantic_hsla(sem.state_pressed);
    let entity = cx.entity();
    let current = view
        .infos
        .get(view.active)
        .map(|info| info.name.clone())
        .unwrap_or_default();
    div()
        .id("source")
        .h_flex()
        .h(px(24.))
        .px(px(7.))
        .gap(px(4.))
        .items_center()
        .rounded(px(7.))
        .ml(px(-7.))
        .max_w(px(SIDEBAR_WIDTH - 28.))
        .cursor_pointer()
        .when(open, |row| row.bg(open_bg))
        .hover(move |row| row.bg(hover))
        .text_color(if open {
            theme.foreground
        } else {
            theme.muted_foreground
        })
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(12.5))
                .font_semibold()
                .child(current),
        )
        .child(
            Icon::new(IconName::ChevronsUpDown)
                .size(px(11.))
                .flex_shrink_0()
                .text_color(theme.muted_foreground.opacity(0.52)),
        )
        .on_prepaint(move |bounds, _, cx| {
            entity.update(cx, |view, _| view.source_bounds = Some(bounds));
        })
        .on_click(cx.listener(|view, _, _, cx| {
            view.source_open = !view.source_open;
            cx.notify();
        }))
        .into_any_element()
}

/// The list the switcher drops: every source on a row 30 tall with a check by
/// the active one, on a popover panel that may run past the sidebar's right
/// edge, as `sourceSwitcher` in `ui_main.go` draws it.
fn source_menu(
    view: &AppView,
    sources: &[(usize, String)],
    bounds: Bounds<Pixels>,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let theme = theme.clone();
    let sem = if theme_is_dark(&theme) {
        &crate::DARK_SEMANTIC
    } else {
        &crate::LIGHT_SEMANTIC
    };
    let (fill, edge) = popover_palette(theme_is_dark(&theme));
    let fill = semantic_hsla(fill);
    let edge = semantic_hsla(edge);
    let hover = semantic_hsla(sem.state_pressed);
    let mut rows: Vec<AnyElement> = Vec::new();
    for (index, name) in sources {
        let active = *index == view.active;
        let pick = *index;
        let check = theme.foreground;
        let text = theme.foreground;
        rows.push(
            h_flex()
                .id(("source-option", *index))
                .h(px(30.))
                .px(px(8.))
                .gap(px(8.))
                .items_center()
                .rounded(px(7.))
                .cursor_pointer()
                .hover(move |row| row.bg(hover))
                .child(
                    Icon::new(IconName::Check)
                        .size(px(14.))
                        .flex_shrink_0()
                        .text_color(if active {
                            check
                        } else {
                            check.opacity(0.)
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .text_size(px(13.))
                        .text_color(text)
                        .child(name.clone()),
                )
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.source_open = false;
                    view.set_source(pick, cx);
                }))
                .into_any_element(),
        );
    }
    v_flex()
        .absolute()
        .left(bounds.origin.x)
        .top(bounds.bottom() + px(6.))
        .min_w(px(180.))
        .max_w(px(SIDEBAR_WIDTH + 60.))
        .p(px(5.))
        .gap(px(1.))
        .rounded(px(12.))
        .bg(fill)
        .border_1()
        .border_color(edge)
        .shadow(vec![
            BoxShadow::new(px(0.), px(8.), ink(0, 0, 0, 0.2))
                .blur_radius(px(24.))
                .spread_radius(px(-4.)),
        ])
        .occlude()
        .children(rows)
        .into_any_element()
}
fn search_field(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let query = view.search.read(cx).value().trim().to_string();
    let clearable = !query.is_empty() || view.last_search.is_some();
    let entity = cx.entity();
    div()
        .id("search-field")
        .relative()
        .h(px(32.))
        .rounded(px(9.))
        .border_1()
        .flex()
        .items_center()
        .bg(theme.muted)
        .border_color(theme.border)
        // The field is where the list under it is anchored.
        .on_prepaint(move |bounds, _, cx| {
            entity.update(cx, |view, _| view.search_bounds = Some(bounds));
        })
        // The arrow keys walk the list while it is open; Enter takes what
        // they brought to, as MyGo's combobox does.
        .capture_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
            if !view.search_open {
                return;
            }
            let query = view.search.read(cx).value().trim().to_string();
            let keys = search_choice_keys(view, &query);
            match event.keystroke.key.as_str() {
                "down" if !keys.is_empty() => {
                    view.search_highlight = Some(match view.search_highlight {
                        Some(index) if index + 1 < keys.len() => index + 1,
                        Some(_) => 0,
                        None => 0,
                    });
                    cx.notify();
                    cx.stop_propagation();
                }
                "up" if !keys.is_empty() => {
                    view.search_highlight = Some(match view.search_highlight {
                        Some(0) | None => keys.len() - 1,
                        Some(index) => index - 1,
                    });
                    cx.notify();
                    cx.stop_propagation();
                }
                "enter" => {
                    if let Some(key) = view.search_highlight.and_then(|index| keys.get(index)) {
                        view.choose_search(key, window, cx);
                        cx.stop_propagation();
                    }
                }
                "escape" => {
                    view.search_open = false;
                    view.search_highlight = None;
                    cx.notify();
                    cx.stop_propagation();
                }
                _ => {}
            }
        }))
        .child(
            Input::new(&view.search)
                .appearance(false)
                .bordered(false)
                .focus_bordered(false)
                .pl(px(31.))
                .pr(px(if clearable { 28. } else { 10. }))
                .text_size(px(13.))
                .w_full(),
        )
        .child(
            Icon::new(IconName::Search)
                .size(px(14.))
                .text_color(theme.muted_foreground)
                .absolute()
                .left(px(10.))
                .top(px(8.)),
        )
        .when(clearable, |field| {
            field.child(clear_search_button(theme, cx))
        })
        .into_any_element()
}

/// The button that clears the search, as NSSearchField ends in one.
fn clear_search_button(theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let faint = theme.muted_foreground.opacity(0.52);
    let muted = theme.muted_foreground;
    let ink = theme.background;
    div()
        .id("clear-search")
        .absolute()
        .right(px(4.))
        .top(px(4.))
        .size(px(22.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_click(cx.listener(|view, _, window, cx| view.clear_search(window, cx)))
        .child(
            div()
                .size(px(14.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .bg(faint)
                .hover(move |circle| circle.bg(muted))
                .child(Icon::new(IconName::X).size(px(8.)).text_color(ink)),
        )
        .into_any_element()
}

/// The options the search list offers, by the key that chooses them, in the
/// order they are drawn.
pub(crate) fn search_choice_keys(view: &AppView, query: &str) -> Vec<String> {
    if query.is_empty() {
        if view.settings.search_history.is_empty() {
            return Vec::new();
        }
        let mut keys: Vec<String> = view
            .settings
            .search_history
            .iter()
            .map(|history| format!("history:{history}"))
            .collect();
        keys.push("clear".to_string());
        keys
    } else {
        let mut keys = vec!["query".to_string()];
        if view.suggest_query == query {
            keys.extend(
                view.suggestions
                    .iter()
                    .map(|suggestion| format!("suggest:{suggestion}")),
            );
        }
        keys
    }
}

/// The list under the search field: the searches before while it is empty,
/// and what the query may be after while it is not.
fn search_popup(
    view: &AppView,
    query: &str,
    bounds: Bounds<Pixels>,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let (fill, edge) = popover_palette(theme_is_dark(theme));
    let fill = semantic_hsla(fill);
    let edge = semantic_hsla(edge);
    let keys = search_choice_keys(view, query);
    let highlighted = view.search_highlight;
    let mut options: Vec<AnyElement> = Vec::new();
    if query.is_empty() {
        options.push(popup_header(view.t("Recent Searches"), theme));
        for (index, key) in keys.iter().enumerate() {
            if key == "clear" {
                options.push(popup_separator(edge));
            }
            let label = if key == "clear" {
                view.t("Clear Recent Searches").to_string()
            } else {
                key.strip_prefix("history:").unwrap_or(key).to_string()
            };
            options.push(popup_option(
                key.clone(),
                label,
                false,
                highlighted == Some(index),
                theme,
                cx,
            ));
        }
    } else {
        // The query first, which Enter searches as typed.
        options.push(popup_option(
            "query".to_string(),
            crate::i18n::search_for(view.lang, query),
            true,
            highlighted == Some(0),
            theme,
            cx,
        ));
        for (index, key) in keys.iter().enumerate().skip(1) {
            if index == 1 {
                options.push(popup_separator(edge));
            }
            let label = key
                .strip_prefix("suggest:")
                .unwrap_or(key)
                .to_string();
            options.push(popup_option(
                key.clone(),
                label,
                false,
                highlighted == Some(index),
                theme,
                cx,
            ));
        }
    }
    v_flex()
        .absolute()
        .left(bounds.origin.x)
        .top(bounds.bottom() + px(6.))
        .min_w(bounds.size.width)
        .max_w(px(SIDEBAR_WIDTH + 60.))
        .p(px(5.))
        .gap(px(1.))
        .rounded(px(12.))
        .bg(fill)
        .border_1()
        .border_color(edge)
        .shadow(vec![
            BoxShadow::new(px(0.), px(8.), ink(0, 0, 0, 0.2))
                .blur_radius(px(12.))
                .spread_radius(px(-4.)),
        ])
        .occlude()
        .children(options)
        .into_any_element()
}

fn popup_header(label: &'static str, theme: &Theme) -> AnyElement {
    div()
        .pt(px(4.))
        .pb(px(2.))
        .px(px(8.))
        .text_size(px(11.))
        .font_semibold()
        .text_color(theme.muted_foreground.opacity(0.52))
        .truncate()
        .child(label)
        .into_any_element()
}

fn popup_option(
    key: String,
    label: String,
    strong: bool,
    highlighted: bool,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let sem = if theme_is_dark(theme) {
        &crate::DARK_SEMANTIC
    } else {
        &crate::LIGHT_SEMANTIC
    };
    let press = semantic_hsla(sem.state_pressed);
    let text = theme.foreground;
    let click = key.clone();
    div()
        .id(SharedString::from(format!("search-option-{key}")))
        .h_flex()
        .h(px(26.))
        .px(px(8.))
        .rounded(px(6.))
        .items_center()
        .cursor_pointer()
        .when(highlighted, |row| row.bg(press))
        .hover(move |row| row.bg(press))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(13.))
                .when(strong, |label| label.font_medium())
                .text_color(text)
                .child(label),
        )
        .on_click(cx.listener(move |view, _, window, cx| {
            view.choose_search(&click, window, cx)
        }))
        .into_any_element()
}

fn popup_separator(edge: Hsla) -> AnyElement {
    div()
        .h(px(0.5))
        .my(px(4.))
        .mx(px(8.))
        .bg(edge)
        .into_any_element()
}

/// 弹层面板配色（纯函数，只决定取哪个语义色，便于单测）：底色取卡片面语义色
/// （surface2），描边取分隔线（border）；返回打包 `0xRRGGBBAA` 的 (fill, edge)。
fn popover_palette(dark: bool) -> (u32, u32) {
    let sem = if dark {
        &crate::DARK_SEMANTIC
    } else {
        &crate::LIGHT_SEMANTIC
    };
    (sem.surface2, sem.border)
}

/// A color from its parts, as `ui.RGBA` reads them.
pub(crate) fn ink(r: u32, g: u32, b: u32, a: f32) -> Hsla {
    Hsla::from(Rgba {
        r: r as f32 / 255.,
        g: g as f32 / 255.,
        b: b as f32 / 255.,
        a,
    })
}

// ---------------------------------------------------------------------------
// R4-3 侧栏导航行语义色：hover / 选中显式取语义 token，不再读旧 theme.muted /
// theme.secondary（它们已被映射成 surface2 卡片底，不再是 hover 色）。
// ---------------------------------------------------------------------------

/// 侧栏导航行配色（纯函数，只决定取哪个语义色，便于单测）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NavRowPalette {
    /// 底色（打包 0xRRGGBBAA；未选中为 `None`：透明底）。
    bg: Option<u32>,
    /// 图标色。
    icon: u32,
    /// 文字色。
    text: u32,
    /// 悬停底色。
    hover: u32,
}

fn nav_row_palette(selected: bool, dark: bool) -> NavRowPalette {
    let sem = if dark {
        &crate::DARK_SEMANTIC
    } else {
        &crate::LIGHT_SEMANTIC
    };
    if selected {
        NavRowPalette {
            bg: Some(sem.state_selected),
            icon: sem.accent_text,
            text: sem.text_primary,
            hover: sem.state_pressed,
        }
    } else {
        NavRowPalette {
            bg: None,
            icon: sem.text_secondary,
            text: sem.text_primary,
            hover: sem.state_hover,
        }
    }
}

/// 打包的 `0xRRGGBBAA` 语义色转成 gpui 的 `Hsla`。
fn semantic_hsla(packed: u32) -> Hsla {
    let (r, g, b, a) = crate::unpack_rgba(packed);
    Hsla::from(Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: a as f32 / 255.0,
    })
}

/// 当前主题是否为深色（与播放栏同一判定：背景亮度低于 0.5）。
fn theme_is_dark(theme: &Theme) -> bool {
    theme.background.l < 0.5
}

/// The way back to what the last search found.
fn search_row(
    route: Route,
    view: &AppView,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let selected = view.route == route;
    let palette = nav_row_palette(selected, theme_is_dark(theme));
    let bg = palette.bg.map(semantic_hsla);
    let hover = semantic_hsla(palette.hover);
    let icon = semantic_hsla(palette.icon);
    let text = semantic_hsla(palette.text);
    // A selected item sits on the selected tint with its icon in the accent
    // and its text still in the primary ink, as `navItem` in `ui_main.go` draws it.
    div()
        .id("search-results")
        .h_flex()
        .w_full()
        .h(px(34.))
        .px(px(10.))
        .gap(px(10.))
        .items_center()
        .rounded(px(8.))
        .cursor_pointer()
        .when_some(bg, |row, bg| row.bg(bg))
        .hover(move |row| row.bg(hover))
        .text_size(px(13.5))
        .font_medium()
        .text_color(text)
        .child(Icon::new(IconName::Search).size(px(17.)).text_color(icon))
        .child(div().truncate().child(view.t("Search Results")))
        .on_click(cx.listener(move |view, _, _, cx| view.go(route.clone(), cx)))
        .into_any_element()
}

/// The account row at the foot of the sidebar, as `accountRow` in
/// `ui_account.go` draws it: who is signed in to the source, with a menu of
/// their page, the settings and signing out; or a way to sign in. The standalone
/// settings shortcut lives in the footer navigation row next to Plugins.
fn account_row(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let name = view.infos[view.active].name.clone();
    let can_sign_in = view.sources[view.active].can("signIn");
    let sem = if theme_is_dark(theme) {
        &crate::DARK_SEMANTIC
    } else {
        &crate::LIGHT_SEMANTIC
    };
    let row_hover = semantic_hsla(sem.state_hover);
    let row_pressed = semantic_hsla(sem.state_pressed);
    // As tall as what takes its place, and no way to sign in to whoever may be.
    if view.account_unknown() {
        return h_flex()
            .id("account-unknown")
            .h(px(40.))
            .w_full()
            .px(px(8.))
            .gap(px(10.))
            .items_center()
            .child(div().size(px(26.)).flex_shrink_0().rounded_full().bg(theme.muted))
            .child(div().h(px(12.)).w(px(96.)).rounded(px(6.)).bg(theme.muted))
            .into_any_element();
    }
    if let Some(account) = view.account().cloned() {
        let open = view.account_open;
        return h_flex()
            .id("account")
            .h(px(40.))
            .w_full()
            .px(px(8.))
            .gap(px(10.))
            .items_center()
            .rounded(px(10.))
            .cursor_pointer()
            .when(open, |row| row.bg(row_pressed))
            .hover(move |row| row.bg(row_hover))
            .child(avatar(account.image_url.as_deref(), 26., theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .font_semibold()
                    .text_color(theme.sidebar_foreground)
                    .child(account.name.clone()),
            )
            .child(
                Icon::new(IconName::ChevronsUpDown)
                    .size(px(13.))
                    .text_color(theme.muted_foreground.opacity(0.52)),
            )
            .on_click(cx.listener(|view, _, _, cx| {
                view.account_open = !view.account_open;
                cx.notify();
            }))
            .into_any_element();
    }
    if can_sign_in {
        let label = i18n::sign_in_to(view.lang, &name);
        return h_flex()
            .id("account")
            .h(px(40.))
            .w_full()
            .px(px(8.))
            .gap(px(10.))
            .items_center()
            .rounded(px(10.))
            .cursor_pointer()
            .hover(move |row| row.bg(row_hover))
            .child(
                div()
                    .size(px(26.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(theme.secondary_active)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(IconName::User)
                            .size(px(14.))
                            .text_color(theme.muted_foreground),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .font_medium()
                    .text_color(theme.muted_foreground)
                    .child(label),
            )
            .on_click(cx.listener(|view, _, _, cx| {
                let index = view.active;
                view.prompt_sign_in(index, cx);
            }))
            .into_any_element();
    }
    // The settings shortcut lives in the always-visible footer row next to
    // Plugins now; the account area stays empty here rather than showing a
    // second, duplicate settings entry.
    div().into_any_element()
}

/// A listener's picture, round, or a face's room where there is none.
fn avatar(url: Option<&str>, size: f32, theme: &Theme) -> AnyElement {
    match url.filter(|url| !url.is_empty()) {
        Some(url) => crate::lazy::art(
            "sidebar-avatar",
            url,
            96,
            crate::lazy::ArtSize::Square(size),
            |src| img(src).size_full().rounded_full().into_any_element(),
        ),
        None => div()
            .size(px(size))
            .flex_shrink_0()
            .rounded_full()
            .bg(theme.secondary_active)
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::User)
                    .size(px(size * 0.5))
                    .text_color(theme.muted_foreground),
            )
            .into_any_element(),
    }
}

/// The menu that drops up from the account row, as `accountMenu` in
/// `ui_account.go` draws it: the listener's own page, the settings, then
/// signing out.
fn account_menu(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let Some(account) = view.account().cloned() else {
        return div().into_any_element();
    };
    let (fill, edge) = popover_palette(theme_is_dark(theme));
    let fill = semantic_hsla(fill);
    let edge = semantic_hsla(edge);
    let shortcut = if cfg!(target_os = "macos") {
        "⌘,"
    } else {
        "Ctrl+,"
    };
    let mut items: Vec<AnyElement> = Vec::new();
    if let Some(page) = account.page.clone().filter(|page| !page.is_empty()) {
        items.push(account_menu_item(
            "account-my-page",
            IconName::User,
            view.t("My Page"),
            "",
            theme,
            cx,
            Box::new(move |view, cx| view.open_my_page(page.clone(), cx)),
        ));
    }
    items.push(account_menu_item(
        "account-settings",
        IconName::Settings,
        view.t("Settings…"),
        shortcut,
        theme,
        cx,
        Box::new(|view, cx| {
            view.account_open = false;
            view.open_settings(cx);
        }),
    ));
    items.push(
        div()
            .h(px(0.5))
            .my(px(4.))
            .mx(px(8.))
            .bg(edge)
            .into_any_element(),
    );
    items.push(account_menu_item(
        "account-sign-out",
        IconName::LogOut,
        view.t("Sign Out"),
        "",
        theme,
        cx,
        Box::new(|view, cx| view.sign_out(cx)),
    ));
    v_flex()
        .id("account-menu")
        .absolute()
        .left(px(0.))
        .right(px(0.))
        .bottom(px(46.))
        .p(px(5.))
        .gap(px(1.))
        .rounded(px(12.))
        .bg(fill)
        .border_1()
        .border_color(edge)
        .shadow(vec![
            BoxShadow::new(px(0.), px(8.), ink(0, 0, 0, 0.2))
                .blur_radius(px(24.))
                .spread_radius(px(-4.)),
        ])
        .occlude()
        .children(items)
        .into_any_element()
}

type AccountAction = Box<dyn Fn(&mut AppView, &mut Context<AppView>)>;

/// An item of the account menu: an icon, its label, and the shortcut that
/// does the same, if any.
fn account_menu_item(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    shortcut: &'static str,
    theme: &Theme,
    cx: &mut Context<AppView>,
    act: AccountAction,
) -> AnyElement {
    let sem = if theme_is_dark(theme) {
        &crate::DARK_SEMANTIC
    } else {
        &crate::LIGHT_SEMANTIC
    };
    let hover = semantic_hsla(sem.state_pressed);
    let muted = theme.muted_foreground;
    let faint = theme.muted_foreground.opacity(0.52);
    let text = theme.foreground;
    h_flex()
        .id(id)
        .h(px(30.))
        .w_full()
        .px(px(8.))
        .gap(px(9.))
        .items_center()
        .rounded(px(7.))
        .cursor_pointer()
        .hover(move |row| row.bg(hover))
        .child(Icon::new(icon).size(px(15.)).text_color(muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(13.))
                .text_color(text)
                .child(label),
        )
        .when(!shortcut.is_empty(), |row| {
            row.child(
                div()
                    .text_size(px(12.))
                    .text_color(faint)
                    .child(shortcut),
            )
        })
        .on_click(cx.listener(move |view, _, _, cx| act(view, cx)))
        .into_any_element()
}

/// The way to the plugins, in the always-visible footer above the listener's
/// account, as `navItem(iconPlug, T("Plugins"), route{page: pagePlugins})`
/// in `ui_main.go` stands.
fn plugins_row(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let selected = view.route == Route::Plugins;
    let palette = nav_row_palette(selected, theme_is_dark(theme));
    let bg = palette.bg.map(semantic_hsla);
    let hover = semantic_hsla(palette.hover);
    let icon = semantic_hsla(palette.icon);
    let text = semantic_hsla(palette.text);
    let aria = view.t("Plugins").to_string();
    let tip = view.t("Plugins").to_string();
    div()
        .id("plugins")
        .h_flex()
        .w_full()
        .h(px(34.))
        .px(px(10.))
        .gap(px(10.))
        .items_center()
        .rounded(px(8.))
        .cursor_pointer()
        .when_some(bg, |row, bg| row.bg(bg))
        .hover(move |row| row.bg(hover))
        .text_size(px(13.5))
        .font_medium()
        .text_color(text)
        .aria_label(aria)
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
        .child(Icon::new(IconName::Plug).size(px(17.)).text_color(icon))
        .child(div().truncate().child(view.t("Plugins")))
        .on_click(cx.listener(|view, _, _, cx| view.go(Route::Plugins, cx)))
        .into_any_element()
}

/// The always-visible way to the settings, next to the plugins row in the
/// sidebar footer. The account menu keeps its own "Settings…" item; this row
/// is the bottom navigation entry, so its ElementId (`settings-nav`) does
/// not collide with the menu item's `account-settings`.
fn settings_row(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let selected = view.route == Route::Settings;
    let palette = nav_row_palette(selected, theme_is_dark(theme));
    let bg = palette.bg.map(semantic_hsla);
    let hover = semantic_hsla(palette.hover);
    let icon = semantic_hsla(palette.icon);
    let text = semantic_hsla(palette.text);
    // Ctrl+, / ⌘, is really registered in `AppView::handle_shortcut` (the
    // "," branch under the secondary modifier), so the tooltip may show it.
    let shortcut = if cfg!(target_os = "macos") { "⌘," } else { "Ctrl+," };
    let label = view.t("Settings");
    let aria = label.to_string();
    let tip = format!("{label} ({shortcut})");
    div()
        .id("settings-nav")
        .h_flex()
        .w_full()
        .h(px(34.))
        .px(px(10.))
        .gap(px(10.))
        .items_center()
        .rounded(px(8.))
        .cursor_pointer()
        .when_some(bg, |row, bg| row.bg(bg))
        .hover(move |row| row.bg(hover))
        .text_size(px(13.5))
        .font_medium()
        .text_color(text)
        .aria_label(aria)
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
        .child(Icon::new(IconName::Settings).size(px(17.)).text_color(icon))
        .child(div().truncate().child(label))
        .on_click(cx.listener(|view, _, _, cx| view.open_settings(cx)))
        .into_any_element()
}

fn nav_row(
    view: &AppView,
    nav: &NavItem,
    route: Route,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let selected = view.route == route;
    let title = if nav.title.is_empty() {
        route_title(view, &route).to_string()
    } else {
        crate::i18n::source_text(view.lang, &nav.title)
    };
    let icon = nav_icon(nav);
    let palette = nav_row_palette(selected, theme_is_dark(theme));
    let bg = palette.bg.map(semantic_hsla);
    let hover = semantic_hsla(palette.hover);
    let icon_color = semantic_hsla(palette.icon);
    let text = semantic_hsla(palette.text);
    let target = route.clone();
    div()
        .id(SharedString::from(format!("nav-{title}")))
        .h_flex()
        .w_full()
        .h(px(34.))
        .px(px(10.))
        .gap(px(10.))
        .items_center()
        .rounded(px(8.))
        .cursor_pointer()
        .when_some(bg, |row, bg| row.bg(bg))
        .hover(move |row| row.bg(hover))
        .text_size(px(13.5))
        .font_medium()
        .text_color(text)
        .child(Icon::new(icon).size(px(17.)).text_color(icon_color))
        .child(div().truncate().child(title))
        .on_click(cx.listener(move |view, _, _, cx| view.go(target.clone(), cx)))
        .into_any_element()
}

/// The listener's playlists under a heading that folds them away, as
/// `myPlaylists` in `ui_account.go` lists them.
fn playlist_list(
    id: &'static str,
    title: &'static str,
    lists: Vec<&Playlist>,
    collapsed: bool,
    can_create: bool,
    view: &AppView,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> Vec<AnyElement> {
    let faint = theme.muted_foreground.opacity(0.52);
    let sem = if theme_is_dark(theme) {
        &crate::DARK_SEMANTIC
    } else {
        &crate::LIGHT_SEMANTIC
    };
    let hover = semantic_hsla(sem.state_hover);
    let mut children: Vec<AnyElement> = Vec::new();
    children.push(
        div()
            .id(SharedString::from(format!("list-head-{id}")))
            .h_flex()
            .w_full()
            .mt(px(18.))
            .mb(px(6.))
            .px(px(4.))
            .h(px(26.))
            .gap(px(6.))
            .items_center()
            .rounded(px(6.))
            .cursor_pointer()
            .hover(move |row| row.bg(hover))
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_size(px(11.5))
                    .font_semibold()
                    .text_color(faint)
                    .child(title),
            )
            .when(can_create, |row| {
                row.child(
                    div()
                        .id("new-playlist")
                        .size(px(26.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(move |button| button.bg(hover))
                        .child(Icon::new(IconName::Plus).size(px(13.)).text_color(faint))
                        .on_click(cx.listener(|view, _, window, cx| {
                            cx.stop_propagation();
                            view.open_new_playlist(None, cx);
                            let input = view.naming_input.clone();
                            crate::app_view::focus_naming_input(&input, "", window, cx);
                        })),
                )
            })
            .child(
                Icon::new(if collapsed {
                    IconName::ChevronRight
                } else {
                    IconName::ChevronDown
                })
                .size(px(12.))
                .text_color(faint),
            )
            .on_click(cx.listener(move |view, _, _, cx| {
                if id == "mine" {
                    view.mine_collapsed = !view.mine_collapsed;
                } else {
                    view.saved_collapsed = !view.saved_collapsed;
                }
                cx.notify();
            }))
            .into_any_element(),
    );
    if collapsed {
        return children;
    }
    let can_rename = view.sources[view.active].can("renamePlaylist");
    let can_delete = view.sources[view.active].can("deletePlaylist");
    let can_save = view.sources[view.active].can("savePlaylist");
    for playlist in lists {
        let route = Route::Playlist(playlist.id.clone());
        let selected = view.route == route && !view.now_playing;
        let row_palette = nav_row_palette(selected, theme_is_dark(theme));
        let row_bg = row_palette.bg.map(semantic_hsla);
        let row_hover = semantic_hsla(row_palette.hover);
        let row_text = semantic_hsla(row_palette.text);
        let id = SharedString::from(format!("playlist-{id}-{}", playlist.id));
        let name = playlist.name.clone();
        let image = view.playlist_cover(playlist);
        let menu: Option<
            Box<dyn Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu>,
        > = if playlist.mine && !playlist.fixed && (can_rename || can_delete) {
            Some(Box::new(playlist_menu(playlist, view, cx)))
        } else if !playlist.mine && can_save {
            Some(Box::new(saved_menu(playlist, view, cx)))
        } else {
            None
        };
        let cover = match image.as_deref().filter(|url| !url.is_empty()) {
            Some(url) => crate::lazy::art(
                format!("sidebar-playlist-{}", playlist.id),
                url,
                96,
                crate::lazy::ArtSize::Square(22.),
                |src| img(src).size_full().rounded(px(5.)).into_any_element(),
            ),
            None => div()
                .size(px(22.))
                .flex_shrink_0()
                .rounded(px(5.))
                .bg(theme.muted)
                .into_any_element(),
        };
        let row = div()
            .id(id.clone())
            .h_flex()
            .w_full()
            .h(px(34.))
            .px(px(8.))
            .gap(px(10.))
            .items_center()
            .rounded(px(8.))
            .cursor_pointer()
            .when_some(row_bg, |row, row_bg| row.bg(row_bg))
            .hover(move |row| row.bg(row_hover))
            .text_size(px(13.))
            .text_color(row_text)
            .child(cover)
            .child(div().truncate().child(name))
            .on_click(cx.listener(move |view, _, _, cx| view.go(route.clone(), cx)));
        children.push(match menu {
            Some(menu) => row
                .context_menu(move |built, window, cx| menu(built, window, cx))
                .into_any_element(),
            None => row.into_any_element(),
        });
    }
    children
}

/// What can be done with a playlist of the listener's from the sidebar, as
/// `playlistMenu` in `ui_account.go` offers.
pub(crate) fn playlist_menu(
    playlist: &Playlist,
    view: &AppView,
    cx: &mut Context<AppView>,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    let source = &view.sources[view.active];
    let can_rename = source.can("renamePlaylist");
    let can_delete = source.can("deletePlaylist");
    let lang = view.lang;
    let id = playlist.id.clone();
    let name = playlist.name.clone();
    let weak = cx.entity().downgrade();
    let input: Entity<InputState> = view.naming_input.clone();
    move |mut menu: PopupMenu, _, _| {
        if can_rename {
            let weak = weak.clone();
            let id = id.clone();
            let name = name.clone();
            let input = input.clone();
            menu = menu.item(
                PopupMenuItem::new(i18n::tr(lang, "Rename…")).on_click(move |_, window, cx| {
                    let id = id.clone();
                    let _ = weak.update(cx, |view, cx| view.start_rename(id, cx));
                    crate::app_view::focus_naming_input(&input, &name, window, cx);
                }),
            );
        }
        if can_delete {
            if can_rename {
                menu = menu.separator();
            }
            let weak = weak.clone();
            let id = id.clone();
            let name = name.clone();
            menu = menu.item(
                PopupMenuItem::new(i18n::tr(lang, "Delete Playlist…")).on_click(
                    move |_, _, cx| {
                        let id = id.clone();
                        let name = name.clone();
                        let _ = weak.update(cx, |view, cx| view.confirm_delete(id, name, cx));
                    },
                ),
            );
        }
        menu
    }
}

/// What can be done with a playlist the listener saved from someone else,
/// from the sidebar, as `myPlaylists` in `ui_account.go` offers.
fn saved_menu(
    playlist: &Playlist,
    view: &AppView,
    cx: &mut Context<AppView>,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    let lang = view.lang;
    let playlist = playlist.clone();
    let weak = cx.entity().downgrade();
    move |menu: PopupMenu, _, _| {
        let playlist = playlist.clone();
        let weak = weak.clone();
        menu.item(
            PopupMenuItem::new(i18n::tr(lang, "Remove from Saved")).on_click(
                move |_, _, cx| {
                    let _ = weak.update(cx, |view, cx| view.toggle_saved(playlist.clone(), cx));
                },
            ),
        )
    }
}

/// The entries of the sidebar's navigation, as `sidebarItems` in `ui_main.go`
/// reads them: what the source says, or else an entry for each of the app's
/// pages it can do.
fn navigation(view: &AppView) -> Vec<NavItem> {
    let info = &view.infos[view.active];
    if !info.navigation.is_empty() {
        return info.navigation.clone();
    }
    let source = &view.sources[view.active];
    [
        ("home", ""),
        ("liked", "liked"),
        ("savedAlbums", "savedAlbums"),
        ("stations", "stations"),
        ("shows", "shows"),
    ]
    .into_iter()
    .filter(|(_, needs)| needs.is_empty() || source.can(needs))
    .map(|(builtin, _)| NavItem {
        builtin: Some(builtin.to_string()),
        ..NavItem::default()
    })
    .collect()
}

fn route_of(view: &AppView, nav: &NavItem) -> Option<Route> {
    let source = &view.sources[view.active];
    match nav.builtin.as_deref() {
        Some("home") => Some(Route::Home),
        Some("liked") => source.can("liked").then_some(Route::Liked),
        Some("savedAlbums") => source.can("savedAlbums").then_some(Route::SavedAlbums),
        Some("shows") => source.can("shows").then_some(Route::Shows),
        Some("stations") => source.can("stations").then_some(Route::Stations),
        Some(_) => None,
        // What a source makes up itself is a page of its own, which it browses.
        None => source
            .can("browse")
            .then(|| nav.page.clone().map(Route::Browse))
            .flatten(),
    }
}

fn route_title<'a>(view: &'a AppView, route: &'a Route) -> &'a str {
    match route {
        Route::Home => view.t("Home"),
        Route::Browse(page) => page.as_str(),
        Route::Liked => view.t("Liked Songs"),
        Route::SavedAlbums => view.t("Saved Albums"),
        Route::Shows => view.t("Podcasts"),
        Route::Show(_) => view.t("Podcast"),
        Route::Stations => view.t("Radio"),
        Route::Album(_) => view.t("Album"),
        Route::Artist(_) => view.t("Artist"),
        Route::Playlist(_) => view.t("Playlist"),
        Route::Search { .. } => view.t("Search Results"),
        Route::Settings => view.t("Settings"),
        Route::Plugins => view.t("Plugins"),
    }
}

fn nav_icon(nav: &NavItem) -> IconName {
    match nav.icon.as_deref() {
        Some("note") => IconName::Music,
        Some("album") => IconName::Disc,
        Some("artist") => IconName::User,
        Some("heart") => IconName::Heart,
        Some("radio") => IconName::Radio,
        Some("mic") => IconName::Mic,
        _ => match nav.builtin.as_deref() {
            Some("home") => IconName::House,
            Some("liked") => IconName::Heart,
            Some("savedAlbums") => IconName::Disc,
            Some("stations") => IconName::Radio,
            Some("shows") => IconName::Mic,
            _ => IconName::ListMusic,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    #[test]
    fn selected_row_uses_selected_tint_accent_icon_and_pressed_hover_both_themes() {
        for dark in [false, true] {
            let palette = nav_row_palette(true, dark);
            let sem = if dark {
                &crate::DARK_SEMANTIC
            } else {
                &crate::LIGHT_SEMANTIC
            };
            assert_eq!(palette.bg, Some(sem.state_selected));
            assert_eq!(palette.icon, sem.accent_text);
            assert_eq!(palette.text, sem.text_primary);
            assert_eq!(palette.hover, sem.state_pressed);
        }
    }

    #[test]
    fn inactive_row_is_transparent_with_secondary_icon_and_hover_tint() {
        for dark in [false, true] {
            let palette = nav_row_palette(false, dark);
            let sem = if dark {
                &crate::DARK_SEMANTIC
            } else {
                &crate::LIGHT_SEMANTIC
            };
            assert_eq!(palette.bg, None);
            assert_eq!(palette.icon, sem.text_secondary);
            assert_eq!(palette.text, sem.text_primary);
            assert_eq!(palette.hover, sem.state_hover);
        }
    }

    #[test]
    fn popover_palette_uses_surface_and_border_tokens() {
        for dark in [false, true] {
            let sem = if dark {
                &crate::DARK_SEMANTIC
            } else {
                &crate::LIGHT_SEMANTIC
            };
            let (fill, edge) = popover_palette(dark);
            assert_eq!(fill, sem.surface2);
            assert_eq!(edge, sem.border);
        }
    }

    #[test]
    fn semantic_color_roundtrips_to_hsla() {
        let packed = crate::LIGHT_SEMANTIC.accent_text;
        let hsla = semantic_hsla(packed);
        let (r, g, b, a) = crate::unpack_rgba(packed);
        let rgb = hsla.to_rgb();
        assert!((rgb.r - r as f32 / 255.0).abs() < 1e-6);
        assert!((rgb.g - g as f32 / 255.0).abs() < 1e-6);
        assert!((rgb.b - b as f32 / 255.0).abs() < 1e-6);
        assert!((hsla.a - a as f32 / 255.0).abs() < 1e-6);
    }
}
