//! The page of a search: what was looked for, the kinds it can look for, and
//! what it found, as `ui_search.go` shows it.

use crate::home::{album_card, card, card_rows, clickable, notice, track_list};
use crate::{i18n, AppView, Route};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::*;
use gpui_kit::*;
use jiyin_core::{SearchKind, SearchResult};

pub fn render(
    result: &SearchResult,
    view: &AppView,
    width: f32,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let Route::Search { query, kind } = &view.route else {
        return notice(view.t("Nothing found"), theme);
    };
    let kind = *kind;
    let source = &view.sources[view.active];
    let mut kinds: Vec<(SearchKind, &'static str)> = vec![(SearchKind::Tracks, view.t("Songs"))];
    if source.can("artist") {
        kinds.push((SearchKind::Artists, view.t("Artists")));
    }
    if source.can("album") {
        kinds.push((SearchKind::Albums, view.t("Albums")));
    }
    if source.can("playlist") {
        kinds.push((SearchKind::Playlists, view.t("Playlists")));
    }
    if source.can("show") {
        kinds.push((SearchKind::Shows, view.t("Podcasts")));
    }

    let mut children: Vec<AnyElement> = Vec::new();
    children.push(crate::home::heading(
        Some(format!("“{query}”")),
        Some(if kind == SearchKind::Tracks && !result.tracks.is_empty() {
            format!(
                "{} · {}",
                view.t("Search"),
                i18n::song_count(view.lang, result.tracks.len())
            )
        } else {
            view.t("Search").to_string()
        }),
        theme,
        view.lang,
    ));
    if kinds.len() > 1 {
        let tabs: Vec<Button> = kinds
            .iter()
            .map(|(candidate, label)| {
                let route = Route::Search {
                    query: query.clone(),
                    kind: *candidate,
                };
                Button::new(SharedString::from(format!("kind-{}", candidate.as_str())))
                    .ghost()
                    .label(*label)
                    .toggled(*candidate == kind)
                    .on_click(cx.listener(move |view, _, _, cx| view.show(route.clone(), cx)))
            })
            .collect();
        children.push(
            h_flex()
                .gap_1()
                .mb(px(18.))
                .children(tabs)
                .into_any_element(),
        );
    }

    let found: AnyElement = match kind {
        SearchKind::Tracks => {
            if result.tracks.is_empty() {
                notice(view.t("Nothing found"), theme)
            } else {
                track_list(
                    &result.tracks,
                    "",
                    true,
                    width > 820.,
                    view,
                    &view.player,
                    theme,
                    cx,
                )
            }
        }
        SearchKind::Artists => {
            if result.artists.is_empty() {
                notice(view.t("Nothing found"), theme)
            } else {
                let columns = crate::columns(width, 132.);
                let size = crate::card_width(width, columns);
                let cards: Vec<AnyElement> = result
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
                card_rows(cards, columns, size)
            }
        }
        SearchKind::Albums => {
            if result.albums.is_empty() {
                notice(view.t("Nothing found"), theme)
            } else {
                let columns = crate::columns(width, 156.);
                let size = crate::card_width(width, columns);
                let cards: Vec<AnyElement> = result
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
                card_rows(cards, columns, size)
            }
        }
        SearchKind::Playlists => {
            if result.playlists.is_empty() {
                notice(view.t("Nothing found"), theme)
            } else {
                let columns = crate::columns(width, 156.);
                let size = crate::card_width(width, columns);
                let cards: Vec<AnyElement> = result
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
                card_rows(cards, columns, size)
            }
        }
        SearchKind::Shows => {
            if result.shows.is_empty() {
                notice(view.t("Nothing found"), theme)
            } else {
                let columns = crate::columns(width, 156.);
                let size = crate::card_width(width, columns);
                let cards: Vec<AnyElement> = result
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
                card_rows(cards, columns, size)
            }
        }
    };
    children.push(found);
    children.push(foot(result, view, theme, cx));
    v_flex().children(children).into_any_element()
}

/// Ends a search's list as `pageFoot` in `ui_kit.go` does: the page after is
/// asked for once the foot shows, saying how it is coming along otherwise.
/// The page is not laid out as it scrolls, so the ask is the foot's button.
fn foot(
    result: &SearchResult,
    view: &AppView,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let message: AnyElement = if view.search_loading {
        div()
            .text_size(px(12.5))
            .text_color(theme.muted_foreground)
            .child(view.t("Loading…"))
            .into_any_element()
    } else if !view.search_error.is_empty() {
        h_flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(theme.muted_foreground)
                    .child(view.search_error.clone()),
            )
            .child(
                Button::new("search-retry")
                    .ghost()
                    .label(view.t("Retry"))
                    .on_click(cx.listener(|view, _, _, cx| view.load_more_search(cx))),
            )
            .into_any_element()
    } else if result.more {
        Button::new("search-more")
            .text()
            .label(view.t("Load more"))
            .on_click(cx.listener(|view, _, _, cx| view.load_more_search(cx)))
            .into_any_element()
    } else {
        return div().into_any_element();
    };
    div()
        .h(px(56.))
        .flex()
        .items_center()
        .justify_center()
        .px(px(12.))
        .child(message)
        .into_any_element()
}
