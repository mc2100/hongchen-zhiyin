//! The content pane: the page the route names, as the source answered it.
//! Sections of songs play; cards open the page of what they show.

use crate::settings::Language;
use crate::{
    artwork, clock, detail, search, AppView, PageData, Route, PAGE_PAD, PLAYER_BAR_HEIGHT,
    TOP_BAR_HEIGHT,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::ContextMenuExt;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_core::{Album, Browse, Section, Track};
use jiyin_player::Player;

/// A heart as `iconHeart` in `icons.go` draws it, and its fill.
const HEART: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M19 14c1.5-1.5 3-3.2 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.8 0-3 .5-4.5 2-1.5-1.5-2.7-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4 3 5.5l7 7z"/></svg>"#;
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
    let track = track.clone();
    Some(
        div()
            .id(id.into())
            .size(px(size + 16.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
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
                view.toggle_like(&track, cx);
            }))
            .child(Icon::default().data(heart).size(px(size)).text_color(ink))
            .into_any_element(),
    )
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

pub fn render(view: &AppView, window: &Window, cx: &mut Context<AppView>) -> AnyElement {
    let theme = cx.theme().clone();
    let width = crate::content_width(window);
    let mut children: Vec<AnyElement> = Vec::new();
    // The settings and the plugins come from the app, not from a source.
    if view.route == Route::Settings {
        children.push(crate::settings_page::render(view, &theme, cx));
    } else if view.route == Route::Plugins {
        children.push(crate::plugins::render(view, &theme, cx));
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
            children.push(centered(view.t("Loading…"), false, view, &theme, cx))
        }
        None if !view.error.is_empty() => {
            children.push(centered(&view.error, true, view, &theme, cx))
        }
        None => {}
    }
    scroll_page(children)
}

fn scroll_page(children: Vec<AnyElement>) -> AnyElement {
    v_flex()
        .flex_1()
        .min_w_0()
        .min_h_0()
        // A page insets its content by 12 within the page's padding, as
        // `browseRows` in `ui_browse.go` does: a list's rows carry that 12
        // themselves, and the room under the bars is the page's alone.
        .px(px(PAGE_PAD - 12.))
        // The strip and the player float over the page, which scrolls under
        // them: its content starts below the one and ends above the other.
        .pt(px(TOP_BAR_HEIGHT + 8.))
        .pb(px(PLAYER_BAR_HEIGHT + 16.))
        .children(children)
        .overflow_y_scrollbar()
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
        children.push(section_view(section, index == 0, view, width, theme, cx));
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
                .child(img(crate::artwork(url)).size_full().rounded_full()),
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

fn section_view(
    section: &Section,
    first: bool,
    view: &AppView,
    width: f32,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let mut children: Vec<AnyElement> = Vec::new();
    if let Some(title) = &section.title {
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
    if !section.tracks.is_empty() {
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
                clickable(
                    format!("playlist-{}", playlist.id),
                    Route::Playlist(playlist.id.clone()),
                    card(
                        &playlist.id,
                        playlist.image_url.as_deref(),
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
                clickable(
                    format!("link-{}", link.page),
                    Route::Browse(link.page.clone()),
                    card(
                        &link.page,
                        link.image_url.as_deref(),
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
        Some(url) if !url.is_empty() => img(artwork(url))
            .size_full()
            .when(round, |picture| picture.rounded_full())
            .when(!round, |picture| picture.rounded(px(10.)))
            .into_any_element(),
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
    let playing = player.snapshot().track;
    let rows: Vec<AnyElement> = tracks
        .iter()
        .enumerate()
        .map(|(index, track)| {
            track_row(
                tracks,
                pid,
                index,
                track,
                covers,
                wide,
                playing.as_ref(),
                view,
                player,
                theme,
                cx,
            )
        })
        .collect();
    v_flex().children(rows).into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn track_row(
    tracks: &[Track],
    pid: &str,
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
    let queue = tracks.to_vec();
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
                .flex()
                .justify_center()
                .relative()
                .child(
                    div()
                        .text_size(px(13.))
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
                }),
        )
        .when(covers, |row| {
            row.child(match cover.as_deref().filter(|url| !url.is_empty()) {
                Some(url) => img(artwork(url))
                    .size(px(38.))
                    .rounded(px(6.))
                    .into_any_element(),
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
                .text_color(faint)
                .text_right()
                .child(clock(track.duration)),
        )
        .on_click(move |_, _, _| player.play_track(queue.clone(), index))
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
