//! The content pane: the page the route names, as the source answered it.
//! Sections of songs play; cards open the page of what they show.

use crate::settings::Language;
use crate::{
    clock, detail, search, AppView, PageData, Route, PAGE_PAD, PLAYER_BAR_HEIGHT, TOP_BAR_HEIGHT,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::ContextMenuExt;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use jiyin_core::{Album, Browse, Section, Track};
use jiyin_player::Player;

/// A heart as `iconHeart` in `icons.go` draws it, and its fill.
pub(crate) const HEART: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M19 14c1.5-1.5 3-3.2 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.8 0-3 .5-4.5 2-1.5-1.5-2.7-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4 3 5.5l7 7z"/></svg>"#;
pub(crate) const HEART_FILLED: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><path d="M19 14c1.5-1.5 3-3.2 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.8 0-3 .5-4.5 2-1.5-1.5-2.7-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4 3 5.5l7 7z"/></svg>"#;

/// The heart that likes a song, as `likeButton` in `ui_like.go` draws it: a
/// round button, the heart in `color` until the source says it is liked, then
/// filled in the accent's. A source that cannot like it draws none.
pub(crate) fn like_button(
    id: impl Into<SharedString>,
    track: &Track,
    size: f32,
    color: Hsla,
    view: &AppView,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> Option<AnyElement> {
    if !view.can_like(track) {
        return None;
    }
    let liked = view.is_liked(track);
    let (heart, ink) = if liked {
        (HEART_FILLED, theme.accent)
    } else {
        (HEART, color)
    };
    let label = if liked {
        view.t("Unlike")
    } else {
        view.t("Like")
    };
    let burst = view
        .like_burst
        .as_ref()
        .filter(|(song, _)| *song == track.id)
        .map(|(_, started)| started.elapsed());
    let burst_layer: Option<AnyElement> = match burst {
        Some(elapsed) if elapsed < std::time::Duration::from_millis(750) => {
            let extra = size * 1.1;
            let extent = size + 16. + 2. * extra;
            let t = elapsed.as_secs_f32() / 0.75;
            let accent = theme.accent;
            Some(
                canvas(
                    |_, _, _| {},
                    move |area, _, window, _| {
                        draw_like_burst(window, area, size, t, accent);
                    },
                )
                .absolute()
                .top(px(-extra))
                .left(px(-extra))
                .size(px(extent))
                .into_any_element(),
            )
        }
        _ => None,
    };
    let track = track.clone();
    let mut button = div()
        .id(id.into())
        .relative()
        .size(px(size + 16.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .aria_label(label)
        // A grey that shows over what is under it, as `roundButton` in
        // `ui_kit.go` draws the pointer over one.
        .hover(|button| {
            button.bg(Hsla::from(Rgba {
                r: 0.5,
                g: 0.5,
                b: 0.5,
                a: 0.14,
            }))
        })
        .on_click(cx.listener(move |view, _, _, cx| {
            cx.stop_propagation();
            if !view.is_liked(&track) {
                view.like_burst = Some((track.id.clone(), std::time::Instant::now()));
            }
            view.toggle_like(&track, cx);
        }))
        .child(Icon::default().data(heart).size(px(size)).text_color(ink));
    if let Some(layer) = burst_layer {
        button = button.child(layer);
    }
    Some(button.into_any_element())
}

/// The burst a heart gives when it is liked, as `drawBurst` in
/// `ui_like.go` draws it: a ring swelling out from the heart and thinning
/// away in the first half, and two rings of seven confetti dots flying out,
/// slowing, shrinking and fading, the inner one a little behind and turned.
pub(crate) fn draw_like_burst(
    window: &mut Window,
    area: Bounds<Pixels>,
    size: f32,
    t: f32,
    accent: Hsla,
) {
    if !(0. ..1.).contains(&t) {
        return;
    }
    const BURST_COLORS: [(u32, u32, u32); 6] = [
        (0xff, 0x4d, 0x6d),
        (0xff, 0x9f, 0x1c),
        (0xff, 0xd1, 0x66),
        (0xc7, 0x7d, 0xff),
        (0x4c, 0xc9, 0xf0),
        (0xff, 0x70, 0xa6),
    ];
    let cx = f32::from(area.origin.x) + f32::from(area.size.width) / 2.;
    let cy = f32::from(area.origin.y) + f32::from(area.size.height) / 2.;
    let out = |x: f32| 1. - (1. - x).powi(3);
    let rt = t * 2.;
    if rt < 1. {
        let radius = size * (0.35 + 0.65 * out(rt));
        let width = size * 0.22 * (1. - rt);
        crate::now_playing::stroke_circle(
            window,
            cx,
            cy,
            radius,
            width,
            Hsla {
                a: 0.9 * (1. - rt),
                ..accent
            },
        );
    }
    for ring in 0..2 {
        let lag = ring as f32 * 0.08;
        let mut pt = (t - 0.12 - lag) / (0.88 - lag);
        if pt <= 0. {
            continue;
        }
        pt = pt.min(1.);
        const N: usize = 7;
        let dist = size * (0.55 + (1.15 - 0.25 * ring as f32) * out(pt));
        let dot = size * (0.16 - 0.04 * ring as f32) * (1. - pt * pt);
        let alpha = 1. - pt * pt;
        for i in 0..N {
            let angle = (i as f32 / N as f32 + ring as f32 * 0.5 / N as f32 - 0.25)
                * std::f32::consts::TAU;
            let x = cx + dist * angle.cos();
            let y = cy + dist * angle.sin();
            let (r, g, b) = BURST_COLORS[(i + ring * 3) % BURST_COLORS.len()];
            crate::now_playing::fill_circle(
                window,
                x,
                y,
                dot,
                Hsla::from(Rgba {
                    r: r as f32 / 255.,
                    g: g as f32 / 255.,
                    b: b as f32 / 255.,
                    a: alpha,
                }),
            );
        }
    }
}

/// A song's artists as `artistLinks` in `ui_artist.go` draws them: each a link
/// to their page in `color`, brightening to `hover`, with the album after them
/// as a link of its own when `album` is set, and plain text where the source
/// has no page. A click closes Now Playing and opens the page.
#[allow(clippy::too_many_arguments)]
pub(crate) fn artist_links(
    id: &str,
    track: &Track,
    size: f32,
    color: Hsla,
    hover: Hsla,
    album: bool,
    view: &AppView,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let can_artist = view.sources[view.active].can("artist");
    let can_album = view.sources[view.active].can("album");
    let mut parts: Vec<AnyElement> = Vec::new();
    for (at, artist) in track.artists.iter().enumerate() {
        if at > 0 {
            parts.push(
                div()
                    .text_size(px(size))
                    .text_color(color)
                    .child(", ")
                    .into_any_element(),
            );
        }
        if can_artist && !artist.id.is_empty() {
            let route = Route::Artist(artist.id.clone());
            parts.push(
                div()
                    .id(SharedString::from(format!("{id}-artist-{at}")))
                    .cursor_pointer()
                    .text_size(px(size))
                    .text_color(color)
                    .hover(move |line| line.text_color(hover))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        cx.stop_propagation();
                        view.now_playing = false;
                        view.go(route.clone(), cx);
                    }))
                    .child(artist.name.clone())
                    .into_any_element(),
            );
        } else {
            parts.push(
                div()
                    .text_size(px(size))
                    .text_color(color)
                    .child(artist.name.clone())
                    .into_any_element(),
            );
        }
    }
    if album && !track.album.name.is_empty() {
        if !track.artists.is_empty() {
            parts.push(
                div()
                    .text_size(px(size))
                    .text_color(color)
                    .child(" — ")
                    .into_any_element(),
            );
        }
        if can_album && !track.album.id.is_empty() {
            let route = Route::Album(track.album.id.clone());
            parts.push(
                div()
                    .id(SharedString::from(format!("{id}-album")))
                    .cursor_pointer()
                    .text_size(px(size))
                    .text_color(color)
                    .hover(move |line| line.text_color(hover))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        cx.stop_propagation();
                        view.now_playing = false;
                        view.go(route.clone(), cx);
                    }))
                    .child(track.album.name.clone())
                    .into_any_element(),
            );
        } else {
            parts.push(
                div()
                    .text_size(px(size))
                    .text_color(color)
                    .child(track.album.name.clone())
                    .into_any_element(),
            );
        }
    }
    h_flex()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .children(parts)
        .into_any_element()
}

pub fn render(view: &mut AppView, window: &mut Window, cx: &mut Context<AppView>) -> AnyElement {
    let theme = cx.theme().clone();
    let width = crate::content_width(window);
    let mut children: Vec<AnyElement> = Vec::new();
    // The settings and the plugins come from the app, not from a source.
    if view.route == Route::Settings {
        children.push(crate::settings_page::render(view, &theme, cx));
    } else if view.route == Route::Plugins {
        children.push(crate::plugins::render(view, window, &theme, cx));
    }
    match &view.page {
        Some(PageData::Browse(page)) => {
            browse_children(page, view, width, &theme, cx, &mut children)
        }
        Some(PageData::Album(page)) => children.push(detail::album(page, view, width, &theme, cx)),
        Some(PageData::Artist(page)) => {
            children.push(detail::artist(page, view, width, &theme, cx))
        }
        Some(PageData::Playlist(page)) => {
            children.push(detail::playlist(page, view, width, &theme, cx))
        }
        Some(PageData::Search(result)) => {
            children.push(search::render(result, view, width, &theme, cx))
        }
        Some(PageData::SavedAlbums(page)) => {
            children.push(detail::saved_albums(page, view, width, &theme, cx))
        }
        Some(PageData::Liked(page)) => {
            children.push(detail::liked(page, view, width, &theme, cx))
        }
        Some(PageData::Shows(page)) => {
            children.push(detail::shows(page, view, width, &theme, cx))
        }
        Some(PageData::Show(page)) => {
            children.push(detail::show(page, view, width, &theme, cx))
        }
        Some(PageData::Stations(stations)) => {
            children.push(detail::stations(stations, view, width, &theme, cx))
        }
        None if view.loading => {
            children.push(crate::skeleton::page(
                view,
                window,
                width,
                &theme,
                cx.reduce_motion(),
            ))
        }
        None if !view.error.is_empty() => {
            children.push(centered(&view.error, true, view, &theme, cx))
        }
        None => {}
    }
    let (pad_x, bottom_pad) = page_insets(&view.route);
    scroll_page(children, &view.page_scroll, pad_x, bottom_pad, cx)
}

/// The horizontal padding and the room left under the content, as the page
/// in `ui_*.go` that draws the route sets them: the card pages (plugins,
/// podcasts, radio) inset by the whole `pagePad` themselves, the list pages
/// leave 12 of it to their rows and end 32 above the player bar, while Home
/// ends 48 above it.
fn page_insets(route: &Route) -> (f32, f32) {
    match route {
        Route::Plugins | Route::Shows | Route::Stations => (PAGE_PAD, PLAYER_BAR_HEIGHT + 48.),
        Route::Home => (PAGE_PAD - 12., PLAYER_BAR_HEIGHT + 48.),
        _ => (PAGE_PAD - 12., PLAYER_BAR_HEIGHT + 32.),
    }
}

fn scroll_page(
    children: Vec<AnyElement>,
    handle: &ScrollHandle,
    pad_x: f32,
    bottom_pad: f32,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let scroller = v_flex()
        .id("page-scroll")
        .size_full()
        // A page insets its content by 12 within the page's padding, as
        // `browseRows` in `ui_browse.go` does: a list's rows carry that 12
        // themselves, and the room under the bars is the page's alone.
        .px(px(pad_x))
        // The strip and the player float over the page, which scrolls under
        // them: its content starts below the one and ends above the other.
        .pt(px(TOP_BAR_HEIGHT + 12.))
        .pb(px(bottom_pad))
        .children(children)
        .track_scroll(handle)
        .on_scroll(cx.listener(|view, _: &ScrollEvent, window, cx| {
            view.on_page_scrolled(window, cx)
        }))
        .overflow_y_scroll();
    div()
        .relative()
        // The page panel around this is a block, where `flex_1` does
        // nothing: the box has to fill the panel outright so the area that
        // scrolls gets the height of the window, not of its content, and
        // the bar laid over it stops at the player bar.
        .size_full()
        .min_w_0()
        .min_h_0()
        .child(scroller)
        // `ScrollbarInsets(style.Pad(top, 0, bottom, 0))`: the bar runs
        // from under the top strip to above the player bar.
        .child(crate::scrollbar::vertical(
            "page-scroll-bar",
            handle,
            crate::scrollbar::BarInsets::new(TOP_BAR_HEIGHT, PLAYER_BAR_HEIGHT, 0.),
        ))
        .into_any_element()
}

fn browse_children(
    page: &Browse,
    view: &AppView,
    width: f32,
    theme: &Theme,
    cx: &mut Context<AppView>,
    children: &mut Vec<AnyElement>,
) {
    let title = page
        .title
        .as_deref()
        .map(|title| crate::i18n::source_text(view.lang, title));
    let subtitle = page
        .subtitle
        .as_deref()
        .map(|subtitle| crate::i18n::source_text(view.lang, subtitle));
    // Home says the day and hello to the listener, as `homeHello` in
    // `ui_pages.go` does, in place of a title.
    if view.route == Route::Home {
        children.push(home_hello(view, theme));
    } else {
        children.push(browse_header(
            title,
            subtitle,
            page.image_url.as_deref(),
            page.description.as_deref(),
            view.lang,
            theme,
        ));
    }
    for (index, section) in page.sections.iter().enumerate() {
        // The first section of Home, when it has songs, is the card that
        // leads it, as `browseLayout` in `ui_browse.go` lays it out: its
        // title is on the card and its songs are the card's picks, and
        // whatever else the section has follows it untitled.
        if view.route == Route::Home && index == 0 && !section.tracks.is_empty() {
            let has_rest = !section.albums.is_empty()
                || !section.artists.is_empty()
                || !section.playlists.is_empty()
                || !section.shows.is_empty()
                || !section.stations.is_empty()
                || !section.links.is_empty()
                || section.empty.is_some();
            children.push(feature_card(section, has_rest, view, width, theme, cx));
            if has_rest {
                children.push(section_view(section, false, true, view, width, theme, cx));
            }
            continue;
        }
        children.push(section_view(section, index == 0, false, view, width, theme, cx));
    }
    if page.sections.is_empty() {
        // Home with nothing to show is the way in to the source, as
        // `emptyHome` in `ui_pages.go` stands.
        if view.route == Route::Home {
            children.push(empty_home(view, theme, cx));
        } else {
            children.push(
                div()
                    .px(px(12.))
                    .child(notice(view.t("Nothing here yet."), theme))
                    .into_any_element(),
            );
        }
    }
}

/// What Home says with nothing to show: the local source looking through or
/// asking for a folder of music, a source that needs signing in asking for
/// that, and any other saying there is nothing yet, with a search hint.
fn empty_home(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let index = view.active;
    let info = view.infos.get(index);
    let source = view.sources.get(index);
    let local = info.is_some_and(|info| info.id == "local");
    let folders = source.map(|source| source.music_folders()).unwrap_or_default();
    let icon = if local { IconName::Folder } else { IconName::Music };
    let column = v_flex()
        .flex_1()
        .min_h(px(420.))
        .w_full()
        .items_center()
        .justify_center()
        .gap(px(10.))
        .py(px(40.))
        .child(
            div()
                .size(px(72.))
                .mb(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(20.))
                .bg(theme.muted)
                .child(
                    Icon::new(icon)
                        .size(px(32.))
                        .text_color(theme.muted_foreground),
                ),
        );
    let heading = |text: String| {
        div()
            .text_size(px(22.))
            .font_bold()
            .text_color(theme.foreground)
            .child(text)
    };
    let column = if local && view.scanning_music_at(index) {
        column
            .child(heading(view.t("Looking for music…").to_string()))
            .child(
                div()
                    .text_size(px(13.5))
                    .text_color(theme.muted_foreground)
                    .text_center()
                    .child(view.t("Songs will show here as they're found.")),
            )
    } else if local {
        let (title, subtitle) = if folders.is_empty() {
            (
                "Add a music folder",
                "Choose where your music lives, and it will all be here: MP3, FLAC, Ogg, WAV and M4A files, with their tags, covers and lyrics.",
            )
        } else {
            (
                "No music found",
                "There are no music files in the folders you chose. Try another.",
            )
        };
        column
            .child(heading(view.t(title).to_string()))
            .child(
                div()
                    .max_w(px(420.))
                    .text_center()
                    .text_size(px(13.5))
                    .line_height(px(19.6))
                    .text_color(theme.muted_foreground)
                    .child(view.t(subtitle)),
            )
            .child(
                div().mt(px(10.)).child(
                    Button::new("add-folder")
                        .primary()
                        .icon(IconName::Plus)
                        .label(view.t("Add a Music Folder"))
                        .on_click(cx.listener(|view, _, _, cx| view.add_music(cx))),
                ),
            )
    } else if view.signed_out() {
        let name = info.map(|info| info.name.clone()).unwrap_or_default();
        column
            .child(heading(crate::i18n::sign_in_to(view.lang, &name)))
            .child(
                div().mt(px(10.)).child(
                    Button::new("sign-in")
                        .primary()
                        .icon(IconName::User)
                        .label(view.t("Sign In"))
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.prompt_sign_in(view.active, cx)
                        })),
                ),
            )
    } else {
        let can_search = source.is_some_and(|source| source.can("search"));
        column
            .child(heading(view.t("Nothing here yet").to_string()))
            .when(can_search, |column| {
                column.child(
                    div()
                        .text_size(px(13.5))
                        .text_color(theme.muted_foreground)
                        .child(view.t("Search for something to play.")),
                )
            })
    };
    column.into_any_element()
}

/// The day of the week and a hello to the listener, by their name when one is
/// signed in, as `homeHello` in `ui_pages.go` draws it.
fn home_hello(view: &AppView, theme: &Theme) -> AnyElement {
    let now = jiyin_platform::local_time();
    let date = crate::i18n::today(view.lang, now.month, now.day, now.weekday);
    let hello = crate::i18n::greeting(view.lang, now.hour);
    let hello = match view.accounts.get(view.active).and_then(|account| account.as_ref()) {
        Some(account) if !account.name.is_empty() => format!("{hello}, {}", account.name),
        _ => hello.to_string(),
    };
    v_flex()
        .gap(px(4.))
        .mb(px(18.))
        .child(
            div()
                .text_size(px(12.))
                .font_semibold()
                .text_color(theme.muted_foreground)
                .child(date),
        )
        .child(
            div()
                .text_size(px(30.))
                .font_bold()
                .text_color(theme.foreground)
                .child(hello),
        )
        .into_any_element()
}

pub(crate) fn heading(
    title: Option<String>,
    subtitle: Option<String>,
    theme: &Theme,
    language: Language,
) -> AnyElement {
    v_flex()
        .gap(px(4.))
        .mb(px(18.))
        .children(subtitle.map(|subtitle| {
            div()
                .text_size(px(12.))
                .font_semibold()
                .text_color(theme.muted_foreground)
                .child(subtitle)
        }))
        .child(
            div()
                .text_size(px(30.))
                .font_bold()
                .text_color(theme.foreground)
                .child(title.unwrap_or_else(|| crate::i18n::tr(language, "Home").to_string())),
        )
        .into_any_element()
}

/// Heads a page the source made up, as `browseHeader` in `ui_browse.go` does:
/// its title, and what it says of it a line to a line. With a picture, it is
/// of someone, and headed as an artist's page is.
fn browse_header(
    title: Option<String>,
    subtitle: Option<String>,
    image: Option<&str>,
    description: Option<&str>,
    language: Language,
    theme: &Theme,
) -> AnyElement {
    let lines: Vec<String> = description
        .unwrap_or("")
        .lines()
        .map(|line| crate::i18n::source_text(language, line.trim()))
        .filter(|line| !line.is_empty())
        .collect();
    let title = title.unwrap_or_else(|| crate::i18n::tr(language, "Home").to_string());
    let Some(url) = image.filter(|url| !url.is_empty()) else {
        if lines.is_empty() {
            return div()
                .px(px(12.))
                .child(heading(Some(title), subtitle, theme, language))
                .into_any_element();
        }
        return v_flex()
            .px(px(12.))
            .gap(px(4.))
            .mb(px(18.))
            .children(subtitle.map(|subtitle| {
                div()
                    .text_size(px(12.))
                    .font_semibold()
                    .text_color(theme.muted_foreground)
                    .child(subtitle)
            }))
            .child(
                div()
                    .text_size(px(30.))
                    .font_bold()
                    .text_color(theme.foreground)
                    .child(title),
            )
            .children(description_lines(lines, theme))
            .into_any_element();
    };
    // As far below as an artist's sections are: its first title keeps none of
    // its own.
    h_flex()
        .px(px(12.))
        .gap(px(28.))
        .items_end()
        .mb(px(34.))
        .child(
            div()
                .size(px(212.))
                .flex_shrink_0()
                .rounded_full()
                .shadow_lg()
                .child(crate::lazy::art(
                    "artist-header",
                    url,
                    480,
                    crate::lazy::ArtSize::Square(212.),
                    |src| img(src).size_full().rounded_full().into_any_element(),
                )),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(8.))
                .children(subtitle.map(|subtitle| {
                    div()
                        .text_size(px(12.))
                        .font_semibold()
                        .text_color(theme.primary)
                        .child(subtitle)
                }))
                .child(
                    div()
                        .line_clamp(2)
                        .line_height(px(36.))
                        .text_size(px(30.))
                        .font_bold()
                        .text_color(theme.foreground)
                        .child(title),
                )
                .children(description_lines(lines, theme)),
        )
        .into_any_element()
}

fn description_lines(lines: Vec<String>, theme: &Theme) -> Vec<AnyElement> {
    lines
        .into_iter()
        .enumerate()
        .map(|(index, line)| {
            div()
                .when(index == 0, |line| line.mt(px(2.)))
                .line_clamp(2)
                .line_height(px(18.85))
                .text_size(px(13.))
                .text_color(theme.muted_foreground)
                .child(line)
                .into_any_element()
        })
        .collect()
}

/// A white that shows over the feature card, whatever its cover's colors.
fn daily_white(alpha: f32) -> Hsla {
    Hsla::from(Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: alpha,
    })
}

/// A color from its hue in degrees and saturation and lightness, 0 to 1.
fn daily_hsl(hue: f32, saturation: f32, lightness: f32) -> Hsla {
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

/// The feature card's colors for a cover, as `dailyColors` in `ui_daily.go`
/// makes them: a deep and a rich shade of its hue, and a bright one to glow,
/// with the app's red when there is no cover. The cover's tint is not read;
/// its address chooses the hue, so the same cover always wears the same card.
pub(crate) fn daily_palette(image: Option<&str>) -> (Hsla, Hsla, Hsla) {
    let hue = match image.filter(|url| !url.is_empty()) {
        Some(url) => {
            let mut hash: u32 = 2166136261;
            for byte in url.bytes() {
                hash ^= byte as u32;
                hash = hash.wrapping_mul(16777619);
            }
            (hash % 360) as f32
        }
        None => 356.,
    };
    let s = 0.62;
    (
        daily_hsl(hue, s, 0.24),
        daily_hsl(hue + 16., s * 0.9, 0.42),
        daily_hsl(hue + 32., s * 0.75, 0.7),
    )
}

/// Whether the feature card's songs are what plays, and whether they play
/// now, as `dailyPlaying` in `ui_daily.go` asks.
fn daily_playing(songs: &[Track], view: &AppView) -> (bool, bool) {
    let snapshot = view.player.snapshot();
    let ours = !songs.is_empty()
        && snapshot.queue.len() == songs.len()
        && snapshot.queue.first().map(|track| &track.id) == songs.first().map(|track| &track.id)
        && snapshot.queue.last().map(|track| &track.id) == songs.last().map(|track| &track.id);
    (ours, ours && snapshot.playing)
}

/// Where the first song of a list that can play is.
fn first_playable(tracks: &[Track]) -> usize {
    tracks
        .iter()
        .position(|track| !track.unavailable)
        .unwrap_or(0)
}

/// The first cover of a song list, if it has one.
fn daily_cover(songs: &[Track]) -> Option<String> {
    songs
        .first()
        .and_then(|track| track.album.image_url.clone())
        .filter(|url| !url.is_empty())
}

/// Steps the daily card's fanned covers toward `target` by `dt` seconds on
/// a spring of Go's shape (600 ms, a gentle bounce), returning the new
/// openness and speed, settled exactly once close enough.
pub(crate) fn fan_step(value: f32, velocity: f32, target: f32, dt: f32) -> (f32, f32) {
    let dt = dt.clamp(0.0, 0.032);
    let stiffness = 140.;
    let damping = 14.;
    let force = (target - value) * stiffness - velocity * damping;
    let next_velocity = velocity + force * dt;
    let next_value = (value + next_velocity * dt).clamp(-0.2, 1.3);
    if (target - next_value).abs() < 0.001 && next_velocity.abs() < 0.01 {
        return (target, 0.0);
    }
    (next_value, next_velocity)
}

/// The card that leads Home when its first section has songs, as `featureCard`
/// in `ui_daily.go` draws it: the songs' first cover in its colors, the day's
/// date set huge and faint behind them, the songs listed between on wide
/// pages, and the first three covers as a sleeve with its record peeking out
/// at the right.
fn feature_card(
    section: &Section,
    has_rest: bool,
    view: &AppView,
    width: f32,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    const HEIGHT: f32 = 212.;
    const RADIUS: f32 = 24.;
    const PAD_X: f32 = 32.;
    const STACK_WIDTH: f32 = 300.;
    const SLEEVE_LEFT: f32 = 64.;
    const SLEEVE_SIZE: f32 = 156.;
    const RECORD_SIZE: f32 = 146.;
    let songs = &section.tracks;
    let cover = daily_cover(songs);
    let (deep, rich, glow) = daily_palette(cover.as_deref());
    let inner = width - 2. * PAGE_PAD;
    let show_stack = inner >= 620.;
    let show_picks = inner >= 1040.;
    let show_day = inner >= 900.;
    let now = jiyin_platform::local_time();
    let date = crate::i18n::today(view.lang, now.month, now.day, now.weekday);
    let title = section
        .title
        .as_deref()
        .map(|title| crate::i18n::source_text(view.lang, title))
        .unwrap_or_else(|| crate::i18n::tr(view.lang, "Home").to_string());
    let mut names: Vec<String> = Vec::new();
    for track in songs {
        if let Some(artist) = track.artists.first() {
            if !artist.name.is_empty() && !names.contains(&artist.name) {
                names.push(artist.name.clone());
                if names.len() == 3 {
                    break;
                }
            }
        }
    }
    let artists = crate::i18n::daily_artists(view.lang, &names, songs.len());
    let (ours, playing) = daily_playing(songs, view);
    let snapshot = view.player.snapshot();
    let spin = if ours {
        (snapshot.position.as_secs_f32() * 200.0) % 360.0
    } else {
        0.0
    };
    let ripple = if ours && playing {
        (snapshot.position.as_secs_f32() * 18.0 / 6.0) % 18.0
    } else {
        0.0
    };
    // The record is tucked behind its sleeve; out while the card's songs
    // play, as `out` in `ui_daily.go` holds it.
    let out = if ours { 1.0 } else { 0.0 };
    let record_out = 30. + 46. * out;
    let sleeve_mid = SLEEVE_LEFT + SLEEVE_SIZE / 2.;
    let record_center = sleeve_mid + record_out;
    let backdrop = canvas(
        |_, _, _| {},
        move |area, _, window, _| {
            let w = f32::from(area.size.width);
            let h = f32::from(area.size.height);
            let ox = f32::from(area.origin.x);
            let oy = f32::from(area.origin.y);
            let cx = if show_stack {
                ox + w - PAD_X - STACK_WIDTH + record_center
            } else {
                ox + w - PAD_X - 120.
            };
            let cy = oy + h / 2.;
            // The glow behind the record.
            for (r, alpha) in [(150., 0.04), (110., 0.06), (76., 0.09)] {
                crate::now_playing::fill_circle(
                    window,
                    cx,
                    cy,
                    r,
                    Hsla { a: alpha, ..glow },
                );
            }
            // Grooves rippling out from the record, fainter as they go.
            let mut rr = RECORD_SIZE / 2. + 6. + ripple;
            while rr < w {
                let mut alpha = 0.05 * (1. - (rr - RECORD_SIZE / 2.) / (h * 1.6));
                if alpha <= 0.004 {
                    break;
                }
                alpha *= ((rr - RECORD_SIZE / 2. - 6.) / 18.).min(1.);
                crate::now_playing::stroke_circle(window, cx, cy, rr, 1.0, daily_white(alpha));
                rr += 18.;
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();

    let play_label = if ours {
        view.t("Resume")
    } else {
        view.t("Play")
    };
    let ink = crate::sidebar::ink(0x1d, 0x1d, 0x1f, 1.0);
    let play_group = SharedString::from("daily-play-group");
    // While the card's songs play, its icon is the equalizer and its label
    // says Playing; under the pointer, and when paused, it is the pause or
    // play mark and says how it acts, as `dailyPlayButton` in `ui_daily.go`
    // does.
    let play_glyph: AnyElement = if playing {
        div()
            .relative()
            .size(px(14.))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .group_hover(play_group.clone(), |bars| bars.opacity(0.))
                    .child(crate::bars::view(
                        view.daily_bars(),
                        14.,
                        13.,
                        theme.accent,
                    )),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(0.)
                    .group_hover(play_group.clone(), |icon| icon.opacity(1.))
                    .child(Icon::new(IconName::Pause).size(px(14.)).text_color(ink)),
            )
            .into_any_element()
    } else {
        div()
            .size(px(14.))
            .flex()
            .items_center()
            .justify_center()
            .child(Icon::new(IconName::Play).size(px(14.)).text_color(ink))
            .into_any_element()
    };
    let play_text: AnyElement = if playing {
        div()
            .relative()
            .child(
                div()
                    .group_hover(play_group.clone(), |label| label.opacity(0.))
                    .child(view.t("Playing")),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .opacity(0.)
                    .group_hover(play_group.clone(), |label| label.opacity(1.))
                    .child(view.t("Pause")),
            )
            .into_any_element()
    } else {
        div().child(play_label).into_any_element()
    };
    let queue = songs.clone();
    let play_index = first_playable(songs);
    let play_button = div()
        .id("daily-play")
        .group(play_group.clone())
        .h(px(38.))
        .min_w(px(112.))
        .px(px(20.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .cursor_pointer()
        .bg(daily_white(1.0))
        .hover(|button| button.bg(daily_white(0.92)))
        .shadow(vec![BoxShadow::new(px(0.), px(6.), crate::sidebar::ink(0, 0, 0, 0.35))
            .blur_radius(px(16.))
            .spread_radius(px(-6.))])
        .on_click(cx.listener(move |view, _, _, cx| {
            cx.stop_propagation();
            if ours {
                view.player.toggle_play();
            } else {
                view.player.play_track(queue.clone(), play_index);
            }
            cx.notify();
        }))
        .child(play_glyph)
        .child(
            div()
                .text_size(px(14.))
                .font_semibold()
                .text_color(ink)
                .child(play_text),
        );

    let left = v_flex()
        .flex_1()
        .min_w_0()
        .gap(px(6.))
        .child(
            div()
                .truncate()
                .text_size(px(12.))
                .font_semibold()
                .text_color(daily_white(0.66))
                .child(date),
        )
        .child(
            div()
                .truncate()
                .line_height(px(38.))
                .text_size(px(32.))
                .font_bold()
                .text_color(daily_white(1.0))
                .child(title),
        )
        .child(
            div()
                .truncate()
                .text_size(px(13.))
                .text_color(daily_white(0.8))
                .child(artists),
        )
        .child(
            h_flex()
                .mt(px(12.))
                .gap(px(10.))
                .items_center()
                .child(play_button)
                .when(view.signed_out(), |row| {
                    row.child(
                        div()
                            .id("daily-signin")
                            .h(px(38.))
                            .px(px(18.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .cursor_pointer()
                            .bg(daily_white(0.16))
                            .hover(|button| button.bg(daily_white(0.24)))
                            .on_click(cx.listener(|view, _, _, cx| {
                                cx.stop_propagation();
                                let index = view.active;
                                view.prompt_sign_in(index, cx);
                            }))
                            .child(Icon::new(IconName::User).size(px(15.)).text_color(daily_white(1.0)))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_semibold()
                                    .text_color(daily_white(1.0))
                                    .child(view.t("Sign In")),
                            ),
                    )
                }),
        );

    let mut row = h_flex()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .px(px(PAD_X))
        .gap(px(28.))
        .items_center()
        .child(left);

    if show_picks {
        let picks: Vec<AnyElement> = songs
            .iter()
            .take(3)
            .enumerate()
            .map(|(index, track)| {
                let current = ours
                    && snapshot
                        .track
                        .as_ref()
                        .is_some_and(|playing| playing.id == track.id && playing.source == track.source);
                let menu = crate::song_menu::SongMenu::new(track, "", view, cx);
                let queue = songs.clone();
                let artists = track
                    .artists
                    .iter()
                    .map(|artist| artist.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                h_flex()
                    .id(("daily-pick", index))
                    .w_full()
                    .gap(px(12.))
                    .px(px(12.))
                    .py(px(7.))
                    .rounded(px(12.))
                    .items_center()
                    .cursor_pointer()
                    .hover(|pick| pick.bg(daily_white(0.1)))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        cx.stop_propagation();
                        view.player.play_track(queue.clone(), index);
                        cx.notify();
                    }))
                    .context_menu(menu.open())
                    .child(
                        div()
                            .w(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(current, |cell| {
                                cell.child(
                                    Icon::new(IconName::Play)
                                        .size(px(11.))
                                        .text_color(daily_white(1.0)),
                                )
                            })
                            .when(!current, |cell| {
                                cell.child(
                                    div()
                                        .text_size(px(12.))
                                        .font_bold()
                                        .font_features(crate::tabular())
                                        .text_color(daily_white(0.45))
                                        .child(format!("{:02}", index + 1)),
                                )
                            }),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(1.))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(13.))
                                    .font_semibold()
                                    .text_color(daily_white(1.0))
                                    .child(track.name.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .text_color(daily_white(0.6))
                                    .child(artists),
                            ),
                    )
                    .into_any_element()
            })
            .collect();
        row = row.child(
            v_flex()
                .w(px(236.))
                .flex_shrink_0()
                .gap(px(2.))
                .children(picks),
        );
    }

    if show_stack {
        let mut stack: Vec<AnyElement> = Vec::new();
        let last = songs.len().saturating_sub(1).min(2);
        let fan = view.daily_fan.max(0.0);
        for i in (1..=last).rev() {
            let size = SLEEVE_SIZE - 18. * i as f32;
            let cover = daily_cover(std::slice::from_ref(&songs[i]));
            stack.push(
                div()
                    .absolute()
                    .left(px(SLEEVE_LEFT - 30. * i as f32 - 10. * i as f32 * fan))
                    .top(px((SLEEVE_SIZE - size) / 2. - 2. * fan))
                    .size(px(size))
                    .rounded(px(10.))
                    .opacity(1. - 0.12 * i as f32)
                    .shadow(vec![BoxShadow::new(px(0.), px(10.), crate::sidebar::ink(0, 0, 0, 0.45))
                        .blur_radius(px(22.))
                        .spread_radius(px(-6.))])
                    .child(match cover {
                        Some(url) => crate::lazy::art(
                            format!("daily-stack-{i}"),
                            &url,
                            320,
                            crate::lazy::ArtSize::Square(size),
                            |src| img(src).size_full().rounded(px(10.)).into_any_element(),
                        ),
                        None => div()
                            .size_full()
                            .rounded(px(10.))
                            .bg(daily_white(0.16))
                            .into_any_element(),
                    })
                    .into_any_element(),
            );
        }
        // The record, behind its sleeve, its grooves turning with the song.
        let grooves = canvas(
            |_, _, _| {},
            move |area, _, window, _| {
                let w = f32::from(area.size.width);
                let h = f32::from(area.size.height);
                let ox = f32::from(area.origin.x);
                let oy = f32::from(area.origin.y);
                let cx = ox + w / 2.;
                let cy = oy + h / 2.;
                let r = w.min(h) / 2.;
                for f in [0.56, 0.64, 0.72, 0.80, 0.88, 0.95] {
                    crate::now_playing::stroke_circle(window, cx, cy, r * f, 1.0, daily_white(0.06));
                }
                let start = spin.to_radians();
                for offset in [start, start + std::f32::consts::PI] {
                    let mut points = vec![point(px(cx), px(cy))];
                    for step in 0..=8 {
                        let angle = offset + 0.5 * step as f32 / 8.0;
                        points.push(point(
                            px(cx + r * angle.cos()),
                            px(cy + r * angle.sin()),
                        ));
                    }
                    let mut path = PathBuilder::fill();
                    path.add_polygon(&points, true);
                    if let Ok(path) = path.build() {
                        window.paint_path(path, daily_white(0.05));
                    }
                }
            },
        );
        let label_cover = daily_cover(std::slice::from_ref(&songs[0]));
        let label: AnyElement = match label_cover {
            Some(url) => div()
                .size(px(RECORD_SIZE * 0.42))
                .rounded_full()
                .overflow_hidden()
                .child(crate::lazy::art(
                    "daily-label",
                    &url,
                    240,
                    crate::lazy::ArtSize::Square(RECORD_SIZE * 0.42),
                    |src| img(src).size_full().rounded_full().into_any_element(),
                ))
                .into_any_element(),
            None => div()
                .size(px(RECORD_SIZE * 0.42))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(daily_white(0.16))
                .child(
                    Icon::new(IconName::Music)
                        .size(px(RECORD_SIZE * 0.16))
                        .text_color(daily_white(0.5)),
                )
                .into_any_element(),
        };
        stack.push(
            div()
                .absolute()
                .left(px(record_center - RECORD_SIZE / 2.))
                .top(px((SLEEVE_SIZE - RECORD_SIZE) / 2.))
                .size(px(RECORD_SIZE))
                .rounded_full()
                .bg(crate::sidebar::ink(0x0e, 0x0e, 0x10, 1.0))
                .border_1()
                .border_color(daily_white(0.06))
                .shadow(vec![BoxShadow::new(px(0.), px(8.), crate::sidebar::ink(0, 0, 0, 0.5))
                    .blur_radius(px(20.))
                    .spread_radius(px(-4.))])
                .flex()
                .items_center()
                .justify_center()
                .child(grooves.absolute().top_0().left_0().size_full())
                .child(label)
                .into_any_element(),
        );
        // The sleeve, the first cover, with light falling across its gloss.
        stack.push(
            div()
                .absolute()
                .left(px(SLEEVE_LEFT))
                .top(px(-3. * fan))
                .size(px(SLEEVE_SIZE))
                .rounded(px(12.))
                .shadow(vec![BoxShadow::new(px(0.), px(16.), crate::sidebar::ink(0, 0, 0, 0.5))
                    .blur_radius(px(30.))
                    .spread_radius(px(-8.))])
                .child(match &cover {
                    Some(url) => crate::lazy::art(
                        "daily-sleeve",
                        url,
                        320,
                        crate::lazy::ArtSize::Square(SLEEVE_SIZE),
                        |src| img(src).size_full().rounded(px(12.)).into_any_element(),
                    ),
                    None => div()
                        .size_full()
                        .rounded(px(12.))
                        .bg(daily_white(0.16))
                        .into_any_element(),
                })
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .rounded(px(12.))
                        .border_1()
                        .border_color(daily_white(0.14))
                        .bg(linear_gradient(
                            145.,
                            linear_color_stop(daily_white(0.22), 0.),
                            linear_color_stop(daily_white(0.0), 1.),
                        )),
                )
                .into_any_element(),
        );
        row = row.child(
            div()
                .relative()
                .w(px(STACK_WIDTH))
                .h(px(SLEEVE_SIZE))
                .flex_shrink_0()
                .children(stack),
        );
    }

    let mut card = div()
        .id("daily")
        .relative()
        .w_full()
        .h(px(HEIGHT))
        .flex_shrink_0()
        .rounded(px(RADIUS))
        .overflow_hidden()
        .border_1()
        .border_color(daily_white(0.08))
        .hover(|card| card.border_color(daily_white(0.18)))
        .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
            view.set_daily_hovered(*hovered, cx.reduce_motion(), cx);
        }))
        .bg(linear_gradient(
            100.,
            linear_color_stop(deep, 0.),
            linear_color_stop(rich, 1.),
        ))
        .shadow(vec![BoxShadow::new(px(0.), px(14.), crate::sidebar::ink(0, 0, 0, 0.4))
            .blur_radius(px(34.))
            .spread_radius(px(-14.))])
        // Deeper behind the words, at the left.
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .bg(linear_gradient(
                    90.,
                    linear_color_stop(Hsla { a: 0.85, ..deep }, 0.),
                    linear_color_stop(Hsla { a: 0., ..deep }, 1.),
                )),
        )
        .child(backdrop);
    if show_day {
        card = card.child(
            div()
                .absolute()
                .top(px(26.))
                .left(px(PAD_X + 300.))
                .line_height(px(220.))
                .text_size(px(220.))
                .font_bold()
                .text_color(daily_white(0.055))
                .child(now.day.to_string()),
        );
    }
    card = card.child(row);
    if let Some(page) = section.more_page.clone() {
        let route = Route::Browse(page);
        card = card
            .cursor_pointer()
            .on_click(cx.listener(move |view, _, _, cx| view.go(route.clone(), cx)));
    }
    div()
        .px(px(12.))
        .when(has_rest, |block| block.mb(px(28.)))
        .child(card)
        .into_any_element()
}

fn section_view(
    section: &Section,
    first: bool,
    feature_section: bool,
    view: &AppView,
    width: f32,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let mut children: Vec<AnyElement> = Vec::new();
    if let Some(title) = section.title.as_ref().filter(|_| !feature_section) {
        let more = section.more_page.clone();
        children.push(
            h_flex()
                .items_center()
                .px(px(12.))
                .when(!first, |row| row.mt(px(34.)))
                .mb(px(14.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(19.))
                        .font_bold()
                        .text_color(theme.foreground)
                        .child(crate::i18n::source_text(view.lang, title)),
                )
                .children(more.map(|page| {
                    let route = Route::Browse(page);
                    Button::new(SharedString::from(format!("more-{title}")))
                        .text()
                        .label(view.t("See All"))
                        .on_click(cx.listener(move |view, _, _, cx| view.go(route.clone(), cx)))
                }))
                .into_any_element(),
        );
    }
    if !section.tracks.is_empty() && !feature_section {
        children.push(track_list(
            &section.tracks,
            "",
            true,
            width > 820.,
            view,
            &view.player,
            theme,
            cx,
        ));
    }
    if !section.albums.is_empty() {
        let columns = crate::columns(width, 156.);
        let size = crate::card_width(width, columns);
        let cards = section
            .albums
            .iter()
            .map(|album| {
                clickable(
                    format!("album-{}", album.id),
                    Route::Album(album.id.clone()),
                    album_card(album, size, true, theme),
                    cx,
                )
            })
            .collect();
        children.push(card_rows(cards, columns, size));
    }
    if !section.artists.is_empty() {
        let columns = crate::columns(width, 132.);
        let size = crate::card_width(width, columns);
        let cards = section
            .artists
            .iter()
            .map(|artist| {
                clickable(
                    format!("artist-{}", artist.id),
                    Route::Artist(artist.id.clone()),
                    card(
                        &artist.id,
                        artist.image_url.as_deref(),
                        &artist.name,
                        None,
                        size,
                        true,
                        theme,
                    ),
                    cx,
                )
            })
            .collect();
        children.push(card_rows(cards, columns, size));
    }
    if !section.playlists.is_empty() {
        let columns = crate::columns(width, 156.);
        let size = crate::card_width(width, columns);
        let cards = section
            .playlists
            .iter()
            .map(|playlist| {
                let image = view.playlist_cover(playlist);
                clickable(
                    format!("playlist-{}", playlist.id),
                    Route::Playlist(playlist.id.clone()),
                    card(
                        &playlist.id,
                        image.as_deref(),
                        &playlist.name,
                        playlist.owner.as_deref(),
                        size,
                        false,
                        theme,
                    ),
                    cx,
                )
            })
            .collect();
        children.push(card_rows(cards, columns, size));
    }
    if !section.shows.is_empty() {
        let columns = crate::columns(width, 156.);
        let size = crate::card_width(width, columns);
        let cards = section
            .shows
            .iter()
            .map(|show| {
                clickable(
                    format!("show-{}", show.id),
                    Route::Show(show.id.clone()),
                    card(
                        &show.id,
                        show.image_url.as_deref(),
                        &show.name,
                        show.publisher.as_deref(),
                        size,
                        false,
                        theme,
                    ),
                    cx,
                )
            })
            .collect();
        children.push(card_rows(cards, columns, size));
    }
    if !section.stations.is_empty() {
        let columns = crate::columns(width, 156.);
        let size = crate::card_width(width, columns);
        let cards = section
            .stations
            .iter()
            .map(|station| {
                let chosen = station.clone();
                div()
                    .id(SharedString::from(format!("station-{}", station.id)))
                    .cursor_pointer()
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.play_station(chosen.clone(), cx)
                    }))
                    .child(card(
                        &station.id,
                        station.image_url.as_deref(),
                        &station.name,
                        station.description.as_deref(),
                        size,
                        false,
                        theme,
                    ))
                    .into_any_element()
            })
            .collect();
        children.push(card_rows(cards, columns, size));
    }
    if !section.links.is_empty() {
        let columns = crate::columns(width, 156.);
        let size = crate::card_width(width, columns);
        let cards = section
            .links
            .iter()
            .map(|link| {
                let image = view.link_cover(link);
                clickable(
                    format!("link-{}", link.page),
                    Route::Browse(link.page.clone()),
                    card(
                        &link.page,
                        image.as_deref(),
                        &link.title,
                        link.subtitle.as_deref(),
                        size,
                        false,
                        theme,
                    ),
                    cx,
                )
            })
            .collect();
        children.push(card_rows(cards, columns, size));
    }
    if children.is_empty() {
        if let Some(empty) = &section.empty {
            children.push(
                div()
                    .px(px(12.))
                    .child(notice(empty, theme))
                    .into_any_element(),
            );
        }
    }
    v_flex().children(children).into_any_element()
}

pub(crate) fn clickable(
    id: String,
    route: Route,
    child: AnyElement,
    cx: &mut Context<AppView>,
) -> AnyElement {
    div()
        .id(SharedString::from(id))
        .cursor_pointer()
        .on_click(cx.listener(move |view, _, _, cx| view.go(route.clone(), cx)))
        .child(child)
        .into_any_element()
}

/// The cards of a section, so many to a row as the page fits, the last row
/// keeping their columns whatever its number, as the grid in `ui_pages.go`
/// lays them out.
pub(crate) fn card_rows(cards: Vec<AnyElement>, columns: usize, size: Pixels) -> AnyElement {
    let mut rows: Vec<AnyElement> = Vec::new();
    let mut cards = cards.into_iter();
    loop {
        let mut row: Vec<AnyElement> = Vec::new();
        let mut filled = false;
        for _ in 0..columns {
            match cards.next() {
                Some(card) => {
                    row.push(card);
                    filled = true;
                }
                None => row.push(div().w(size).flex_shrink_0().into_any_element()),
            }
        }
        if !filled {
            break;
        }
        rows.push(h_flex().gap(px(20.)).children(row).into_any_element());
    }
    v_flex()
        .gap(px(28.))
        .px(px(12.))
        .children(rows)
        .into_any_element()
}

pub(crate) fn album_card(
    album: &Album,
    size: Pixels,
    credits: bool,
    theme: &Theme,
) -> AnyElement {
    let artists = album
        .artists
        .iter()
        .map(|artist| artist.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let mut meta: Vec<&str> = Vec::new();
    if credits && !artists.is_empty() {
        meta.push(&artists);
    }
    if let Some(released) = album.released.as_deref().filter(|year| year.len() >= 4) {
        meta.push(&released[..4]);
    }
    let meta = meta.join(" · ");
    card(
        &album.id,
        album.image_url.as_deref(),
        &album.name,
        Some(&meta),
        size,
        false,
        theme,
    )
}

/// A card of a row: its cover over its name and the line under it, as
/// `albumCard` and `coverCard` in `ui_pages.go` draw them. The cover lifts
/// under the pointer, and its own shadow with it.
pub(crate) fn card(
    id: &str,
    image: Option<&str>,
    title: &str,
    subtitle: Option<&str>,
    size: Pixels,
    round: bool,
    theme: &Theme,
) -> AnyElement {
    let group = SharedString::from(format!("card-{id}"));
    let artwork = match image {
        Some(url) if !url.is_empty() => crate::lazy::art(
            format!("card-{id}"),
            url,
            340,
            crate::lazy::ArtSize::Square(f32::from(size)),
            |src| {
                img(src)
                    .size_full()
                    .when(round, |picture| picture.rounded_full())
                    .when(!round, |picture| picture.rounded(px(10.)))
                    .into_any_element()
            },
        ),
        _ => div()
            .size_full()
            .when(round, |picture| picture.rounded_full())
            .when(!round, |picture| picture.rounded(px(10.)))
            .bg(theme.muted)
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::Disc)
                    .size(px(f32::from(size) * 0.2))
                    .text_color(theme.muted_foreground),
            )
            .into_any_element(),
    };
    let cover = div()
        .relative()
        .w(size)
        .h(size)
        .flex_shrink_0()
        .when(round, |cover| cover.rounded_full())
        .when(!round, |cover| cover.rounded(px(10.)))
        .shadow_sm()
        .group_hover(group.clone(), |cover| cover.top(px(-3.)).shadow_lg())
        .child(artwork);
    v_flex()
        .group(group)
        .w(size)
        .flex_shrink_0()
        .gap(px(10.))
        .child(cover)
        .child(
            div()
                .w_full()
                .line_clamp(2)
                .line_height(px(17.5))
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.foreground)
                .child(title.to_string()),
        )
        .children(
            subtitle
                .filter(|subtitle| !subtitle.is_empty())
                .map(|subtitle| {
                    div()
                        .w_full()
                        .truncate()
                        .mt(px(-6.))
                        .text_size(px(12.))
                        .text_color(theme.muted_foreground)
                        .child(subtitle.to_string())
                }),
        )
        .into_any_element()
}

pub(crate) fn track_list(
    tracks: &[Track],
    pid: &str,
    covers: bool,
    wide: bool,
    view: &AppView,
    player: &Player,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let snapshot = player.snapshot();
    let playing = snapshot.track.as_deref();
    // Rows are a constant 54 high, so only the ones on screen are built:
    // a 900-song playlist would otherwise build 900 rows (with their covers,
    // menus and hover handlers) for the dozen rows the view shows.
    const ROW_H: f32 = 54.;
    let total = tracks.len();
    let token = format!(
        "page-tracks:{}:{}",
        pid,
        tracks.first().map(|track| track.id.as_str()).unwrap_or("")
    );
    let viewport = view.page_scroll.bounds();
    let (start, end) = crate::list_window::range(
        &token,
        f32::from(view.page_scroll.offset().y),
        f32::from(viewport.origin.y),
        f32::from(viewport.size.height),
        ROW_H,
        total,
        4,
        0.,
    );
    // One shared copy of the queue for every row to play from. Copying the
    // whole list inside each row made a long playlist (one with 900 songs)
    // take quadratic time and memory — hundreds of megabytes just to build
    // the page.
    let queue = std::sync::Arc::new(tracks.to_vec());
    let mut rows: Vec<AnyElement> = Vec::with_capacity(end - start + 3);
    rows.push(crate::list_window::Probe::new(token).into_any_element());
    if start > 0 {
        rows.push(
            div()
                .w_full()
                .h(px(start as f32 * ROW_H))
                .flex_shrink_0()
                .into_any_element(),
        );
    }
    for index in start..end {
        let track = &tracks[index];
        rows.push(track_row(
            pid,
            &queue,
            index,
            track,
            covers,
            wide,
            playing,
            view,
            player,
            theme,
            cx,
        ));
    }
    if end < total {
        rows.push(
            div()
                .w_full()
                .h(px((total - end) as f32 * ROW_H))
                .flex_shrink_0()
                .into_any_element(),
        );
    }
    v_flex().relative().children(rows).into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn track_row(
    pid: &str,
    queue: &std::sync::Arc<Vec<Track>>,
    index: usize,
    track: &Track,
    covers: bool,
    wide: bool,
    playing: Option<&Track>,
    view: &AppView,
    player: &Player,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let queue = queue.clone();
    let player = player.clone();
    let album = track.album.name.clone();
    let album_id = track.album.id.clone();
    let cover = track.album.image_url.clone();
    let hover = theme.muted;
    let can_artist = view.sources[view.active].can("artist");
    let can_album = view.sources[view.active].can("album");
    let album_link = (can_album && !album_id.is_empty()).then(|| album_id.clone());
    let credit_color = theme.muted_foreground;
    let credit_hover = theme.foreground;
    let group = SharedString::from(format!("track-row-{index}"));
    // A song's artists are links to their pages, as `artistLinks` in
    // `ui_artist.go` draws them, and so is the album beside them.
    let mut credits: Vec<AnyElement> = Vec::new();
    for (at, artist) in track.artists.iter().enumerate() {
        if at > 0 {
            credits.push(
                div()
                    .text_size(px(12.5))
                    .text_color(credit_color)
                    .child(", ")
                    .into_any_element(),
            );
        }
        if can_artist && !artist.id.is_empty() {
            let id = artist.id.clone();
            credits.push(
                div()
                    .id(SharedString::from(format!("credit-{index}-{at}")))
                    .cursor_pointer()
                    .text_size(px(12.5))
                    .text_color(credit_color)
                    .hover(move |line| line.text_color(credit_hover))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        cx.stop_propagation();
                        view.go(Route::Artist(id.clone()), cx);
                    }))
                    .child(artist.name.clone())
                    .into_any_element(),
            );
        } else {
            credits.push(
                div()
                    .text_size(px(12.5))
                    .text_color(credit_color)
                    .child(artist.name.clone())
                    .into_any_element(),
            );
        }
    }
    let current = playing
        .map(|playing| playing.id == track.id && playing.source == track.source)
        .unwrap_or(false);
    // Under the pointer its number gives way to a play mark, as `trackRow`
    // in `ui_pages.go` shows one.
    let show_play = !current && !track.unavailable;
    let name = if current {
        theme.primary
    } else {
        theme.foreground
    };
    let faint = theme.muted_foreground.opacity(0.52);
    let menu = crate::song_menu::SongMenu::new(track, pid, view, cx);
    h_flex()
        .id(("track", index))
        .group(group.clone())
        .w_full()
        .h(px(54.))
        .px(px(12.))
        .gap(px(14.))
        .items_center()
        .rounded(px(10.))
        .cursor_pointer()
        .when(current, |row| row.bg(theme.primary.opacity(0.09)))
        .when(!current, |row| row.hover(move |row| row.bg(hover)))
        .when(track.unavailable, |row| row.opacity(0.42))
        .child(
            div()
                .w(px(26.))
                .h(px(14.))
                .flex()
                .items_center()
                .justify_center()
                .relative()
                .when(current, |cell| {
                    cell.child(crate::bars::view(
                        view.row_bars(),
                        16.,
                        14.,
                        theme.primary,
                    ))
                })
                .when(!current, |cell| {
                    cell.child(
                        div()
                            .text_size(px(13.))
                            .font_features(crate::tabular())
                            .text_color(faint)
                            .when(show_play, |number| {
                                number.group_hover(group.clone(), |number| number.opacity(0.))
                            })
                            .child((index + 1).to_string()),
                    )
                    .when(show_play, |cell| {
                        cell.child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .right_0()
                                .bottom_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .opacity(0.)
                                .group_hover(group.clone(), |icon| icon.opacity(1.))
                                .child(
                                    Icon::new(IconName::Play)
                                        .size(px(13.))
                                        .text_color(theme.foreground),
                                ),
                        )
                    })
                }),
        )
        .when(covers, |row| {
            row.child(match cover.as_deref().filter(|url| !url.is_empty()) {
                Some(url) => crate::lazy::art(
                    format!("track-{pid}-{index}"),
                    url,
                    96,
                    crate::lazy::ArtSize::Square(38.),
                    |src| img(src).size_full().rounded(px(6.)).into_any_element(),
                ),
                None => div()
                    .size(px(38.))
                    .flex_shrink_0()
                    .rounded(px(6.))
                    .bg(theme.muted)
                    .into_any_element(),
            })
        })
        .child(
            v_flex()
                .flex_grow(3.)
                .flex_basis(px(0.))
                .min_w_0()
                .gap(px(3.))
                .child(
                    div()
                        .truncate()
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(name)
                        .child(track.name.clone()),
                )
                .child(
                    h_flex()
                        .min_w_0()
                        .overflow_hidden()
                        .children(credits),
                ),
        )
        .when(wide, |row| {
            row.child(
                div()
                    .id(("track-album", index))
                    .flex_grow(2.)
                    .flex_basis(px(0.))
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.5))
                    .text_color(theme.muted_foreground)
                    .when(album_link.is_some(), |cell| {
                        let id = album_link.clone().unwrap_or_default();
                        cell.cursor_pointer()
                            .hover(move |cell| cell.text_color(credit_hover))
                            .on_click(cx.listener(move |view, _, _, cx| {
                                cx.stop_propagation();
                                view.go(Route::Album(id.clone()), cx);
                            }))
                    })
                    .child(album),
            )
        })
        // A liked song's heart shows; the others' as the pointer is on them,
        // as `trackRow` in `ui_pages.go` shows them.
        .child(
            div()
                .size(px(32.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .opacity(if view.is_liked(track) { 1. } else { 0. })
                .when(!view.is_liked(track), |cell| {
                    cell.group_hover(group.clone(), |cell| cell.opacity(1.))
                })
                .children(like_button(
                    SharedString::from(format!("like-{index}")),
                    track,
                    15.,
                    theme.muted_foreground,
                    view,
                    theme,
                    cx,
                )),
        )
        .child(
            div()
                .w(px(44.))
                .text_size(px(12.5))
                .font_features(crate::tabular())
                .text_color(faint)
                .text_right()
                .child(clock(track.duration)),
        )
        .on_click(move |_, _, _| player.play_track((*queue).clone(), index))
        .context_menu(menu.open())
        .into_any_element()
}

/// Says a list has nothing in it, as `empty` in `ui_artist.go` does.
pub(crate) fn notice(message: &str, theme: &Theme) -> AnyElement {
    div()
        .py(px(40.))
        .w_full()
        .text_size(px(13.))
        .text_color(theme.muted_foreground)
        .text_center()
        .child(message.to_string())
        .into_any_element()
}

/// Centers what a page says in place of its content, with a way to try again,
/// as `centered` in `ui_main.go` does.
fn centered(
    message: &str,
    retry: bool,
    view: &AppView,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    v_flex()
        .flex_1()
        .min_h_0()
        .items_center()
        .justify_center()
        .gap(px(12.))
        .child(
            div()
                .max_w(px(520.))
                .text_center()
                .text_size(px(13.))
                .text_color(theme.muted_foreground)
                .child(message.to_string()),
        )
        .when(retry, |column| {
            column.child(
                Button::new("retry-page")
                    .label(view.t("Retry"))
                    .on_click(cx.listener(|view, _, _, cx| view.retry_page(cx))),
            )
        })
        .when(
            view.signed_out()
                && view
                    .needs_sign_in
                    .get(view.active)
                    .copied()
                    .unwrap_or(false),
            |column| {
                column.child(
                    Button::new("sign-in-remedy")
                        .primary()
                        .label(view.t("Sign In"))
                        .on_click(cx.listener(|view, _, _, cx| {
                            let index = view.active;
                            view.prompt_sign_in(index, cx);
                        })),
                )
            },
        )
        .into_any_element()
}
