//! The pages of an album, an artist and a playlist: a cover, what the source
//! says of it, and what it lists, as `ui_album.go`, `ui_artist.go` and
//! `ui_pages.go` draw them.

use crate::home::{album_card, card_rows, clickable, like_button, notice, track_list};
use crate::{i18n, AppView};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_core::{
    Album, AlbumList, AlbumPage, ArtistPage, Page, Playlist, Show, ShowPage, Station, Track,
};

/// The width of a page's cover and of an artist's round photo.
const COVER: f32 = 212.0;

pub fn album(
    page: &AlbumPage,
    view: &AppView,
    _width: f32,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let album = &page.album;
    let mut about: Vec<String> = Vec::new();
    if let Some(released) = album.released.as_deref().filter(|date| !date.is_empty()) {
        about.push(released.to_string());
    }
    about.push(i18n::song_count(view.lang, page.tracks.len()));
    let about = about.join(" · ");
    // As `albumHeader` in `ui_album.go` puts it beside the play buttons.
    let save = view.sources[view.active].can("saveAlbum").then(|| {
        let saved = album.saved;
        let ink = theme.foreground;
        let hover = theme.muted_foreground.opacity(0.12);
        pill(
            "album-save",
            if saved { IconName::Check } else { IconName::Plus },
            if saved {
                view.t("Saved")
            } else {
                i18n::save_to_library(view.lang)
            },
            ink,
            hover,
            cx,
            AppView::toggle_album_saved,
        )
    });
    let mut children: Vec<AnyElement> = Vec::new();
    children.push(detail_header(
        view.t("Album"),
        &album.name,
        album.image_url.as_deref(),
        false,
        Some(album_credits(album, view, theme, cx)),
        &about,
        None,
        save,
        &page.tracks,
        26.,
        view,
        theme,
    ));
    if page.tracks.is_empty() {
        children.push(notice(view.t("No songs"), theme));
    } else {
        // An album's page has no column of the album its songs are on.
        children.push(track_list(
            &page.tracks,
            "",
            false,
            false,
            view,
            &view.player,
            theme,
            cx,
        ));
    }
    v_flex().children(children).into_any_element()
}

pub fn artist(
    page: &ArtistPage,
    view: &AppView,
    width: f32,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let artist = &page.artist;
    let mut about: Vec<String> = Vec::new();
    if !page.tracks.is_empty() {
        about.push(i18n::song_count(view.lang, page.tracks.len()));
    }
    if !page.albums.is_empty() {
        about.push(i18n::album_count(view.lang, page.albums.len()));
    }
    let about = about.join(" · ");
    let tab = if page.tracks.is_empty() {
        1
    } else if page.albums.is_empty() {
        0
    } else {
        view.artist_tab.min(1)
    };
    // As `artistHeader` in `ui_artist.go` puts it beside the play buttons.
    let follow = view.sources[view.active].can("followArtist").then(|| {
        let following = artist.following;
        let ink = theme.foreground;
        let hover = theme.muted_foreground.opacity(0.12);
        pill(
            "artist-follow",
            if following {
                IconName::Check
            } else {
                IconName::Plus
            },
            if following {
                view.t("Following")
            } else {
                view.t("Follow")
            },
            ink,
            hover,
            cx,
            AppView::toggle_follow,
        )
    });
    let mut children: Vec<AnyElement> = Vec::new();
    children.push(detail_header(
        view.t("Artist"),
        &artist.name,
        artist.image_url.as_deref(),
        true,
        None,
        &about,
        None,
        follow,
        &page.tracks,
        8.,
        view,
        theme,
    ));
    // What the artist's page lists, and, when there is a choice, which of
    // the two: as MyGo heads the list rather than the header.
    let songs = Button::new("tab-songs")
        .ghost()
        .label(view.t("Songs"))
        .toggled(tab == 0)
        .on_click(cx.listener(|view, _, _, cx| {
            view.artist_tab = 0;
            cx.notify();
        }));
    let albums = Button::new("tab-albums")
        .ghost()
        .label(view.t("Albums"))
        .toggled(tab == 1)
        .on_click(cx.listener(|view, _, _, cx| {
            view.artist_tab = 1;
            cx.notify();
        }));
    let mut list_heading = h_flex()
        .items_center()
        .gap_2()
        .mt(px(34.))
        .mb(px(14.))
        .child(
            div()
                .text_size(px(19.))
                .font_bold()
                .text_color(theme.foreground)
                .child(if tab == 1 {
                    view.t("Albums")
                } else {
                    view.t("Songs")
                }),
        );
    if !page.tracks.is_empty() && !page.albums.is_empty() {
        list_heading = list_heading.child(div().flex_1()).child(
            h_flex()
                .gap_1()
                .rounded(theme.radius)
                .bg(theme.muted)
                .p(px(2.))
                .child(songs)
                .child(albums),
        );
    }
    children.push(list_heading.into_any_element());
    if tab == 1 {
        if page.albums.is_empty() {
            children.push(notice(view.t("No albums"), theme));
        } else {
            let columns = crate::columns(width, 156.);
            let size = crate::card_width(width, columns);
            let cards: Vec<AnyElement> = page
                .albums
                .iter()
                .map(|album| {
                    clickable(
                        format!("album-{}", album.id),
                        crate::Route::Album(album.id.clone()),
                        album_card(album, size, false, theme),
                        cx,
                    )
                })
                .collect();
            children.push(crate::home::card_rows(cards, columns, size));
        }
    } else if page.tracks.is_empty() {
        children.push(notice(view.t("No songs"), theme));
    } else {
        children.push(track_list(
            &page.tracks,
            "",
            true,
            width > 820.,
            view,
            &view.player,
            theme,
            cx,
        ));
    }
    v_flex().children(children).into_any_element()
}

pub fn playlist(
    page: &Playlist,
    view: &AppView,
    width: f32,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let mut about: Vec<String> = Vec::new();
    if let Some(owner) = page.owner.as_deref().filter(|owner| !owner.is_empty()) {
        about.push(owner.to_string());
    }
    about.push(i18n::song_count(view.lang, page.tracks.len()));
    let about = about.join(" · ");
    // As `playlistHeader` in `ui_pages.go` puts it beside the play buttons.
    let save = view.savable(page).then(|| {
        let saved = view.is_saved(page);
        let ink = theme.foreground;
        let hover = theme.muted_foreground.opacity(0.12);
        let playlist = page.clone();
        pill(
            "playlist-save",
            if saved { IconName::Check } else { IconName::Plus },
            if saved {
                view.t("Saved")
            } else {
                i18n::save_to_library(view.lang)
            },
            ink,
            hover,
            cx,
            move |view, cx| view.toggle_saved(playlist.clone(), cx),
        )
    });
    // The listener's own playlist can be renamed or deleted from its head, as
    // `playlistHeader` in `ui_pages.go` offers.
    let can_rename = view.sources[view.active].can("renamePlaylist");
    let can_delete = view.sources[view.active].can("deletePlaylist");
    let more = (view.editable(&page.id) && (can_rename || can_delete)).then(|| {
        let label = view.t("More");
        let menu = crate::sidebar::playlist_menu(page, view, cx);
        Button::new("playlist-more")
            .custom(
                ButtonCustomVariant::new(cx)
                    .foreground(theme.muted_foreground)
                    .hover(theme.muted_foreground.opacity(0.12))
                    .active(theme.muted_foreground.opacity(0.12)),
            )
            .icon(Icon::new(IconName::Ellipsis).size(px(18.)))
            .rounded_full()
            .tooltip(label)
            .accessibility_label(label)
            .dropdown_menu_with_anchor(Anchor::BottomRight, menu)
            .into_any_element()
    });
    let has_action = save.is_some() || more.is_some();
    let action = has_action.then(|| {
        h_flex()
            .gap(px(10.))
            .items_center()
            .children(save)
            .children(more)
            .into_any_element()
    });
    let mut children: Vec<AnyElement> = Vec::new();
    let cover = view.playlist_cover(page);
    children.push(detail_header(
        view.t("Playlist"),
        &page.name,
        cover.as_deref(),
        false,
        None,
        &about,
        page.description.as_deref(),
        action,
        &page.tracks,
        26.,
        view,
        theme,
    ));
    if page.tracks.is_empty() {
        children.push(notice(view.t("Songs you like will show here"), theme));
    } else {
        children.push(track_list(
            &page.tracks,
            &page.id,
            true,
            width > 820.,
            view,
            &view.player,
            theme,
            cx,
        ));
    }
    v_flex().children(children).into_any_element()
}

/// The source's stations, as `stationsPage` and `radioCard` in `ui_radio.go`
/// draw them: the radio card over a station switch or a grid, whichever the
/// source has.
pub fn stations(
    stations: &[Station],
    view: &AppView,
    width: f32,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let on_dark = Hsla::from(Rgba {
        r: 1.,
        g: 1.,
        b: 1.,
        a: 1.,
    });
    let ink = Hsla::from(Rgba {
        r: 0x1d as f32 / 255.,
        g: 0x1d as f32 / 255.,
        b: 0x1f as f32 / 255.,
        a: 1.,
    });
    let card_bg = Hsla::from(Rgba {
        r: 0x23 as f32 / 255.,
        g: 0x23 as f32 / 255.,
        b: 0x28 as f32 / 255.,
        a: 1.,
    });
    let snapshot = view.player.snapshot();
    let source_id = view.infos[view.active].id.clone();
    let playing = crate::radio_parts(&snapshot.radio)
        .filter(|(source, _, _)| *source == source_id)
        .and_then(|(_, id, _)| stations.iter().position(|station| station.id == id));
    let selected = playing.unwrap_or_else(|| view.station_at.min(stations.len().saturating_sub(1)));
    let title = view.builtin_title("stations", "Radio");
    let switch = (stations.len() > 1 && stations.len() <= 4).then(|| {
        let mut group = h_flex()
            .gap_1()
            .rounded(px(10.))
            .bg(theme.muted)
            .p(px(2.));
        for (index, station) in stations.iter().enumerate() {
            let chosen = station.clone();
            group = group.child(
                Button::new(SharedString::from(format!("station-{index}")))
                    .ghost()
                    .label(station.name.clone())
                    .toggled(index == selected)
                    .on_click(
                        cx.listener(move |view, _, _, cx| {
                            view.choose_station(index, chosen.clone(), cx)
                        }),
                    ),
            );
        }
        group.into_any_element()
    });
    let mut children: Vec<AnyElement> = Vec::new();
    children.push(
        h_flex()
            .items_end()
            .child(
                div().flex_1().min_w_0().child(crate::home::heading(
                    Some(title),
                    (!stations.is_empty()).then(|| view.t("Music without end").to_string()),
                    theme,
                    view.lang,
                )),
            )
            .children(switch)
            .into_any_element(),
    );
    if stations.is_empty() {
        children.push(notice(view.t("No stations yet"), theme));
        return v_flex().children(children).into_any_element();
    }
    let station = &stations[selected];
    let radio_on = playing.is_some();
    let radio_label = crate::radio_parts(&snapshot.radio)
        .map(|(_, _, label)| label.to_string())
        .unwrap_or_else(|| station.name.clone());
    let cover_url = if radio_on {
        snapshot
            .track
            .as_ref()
            .and_then(|track| track.album.image_url.as_deref())
            .filter(|url| !url.is_empty())
    } else {
        station
            .image_url
            .as_deref()
            .filter(|url| !url.is_empty())
    };
    let artwork: AnyElement = match cover_url {
        Some(url) => crate::lazy::art(
            "radio-header",
            url,
            480,
            crate::lazy::ArtSize::Square(232.),
            |src| img(src).size_full().rounded(px(16.)).into_any_element(),
        ),
        None => div()
            .size(px(232.))
            .flex_shrink_0()
            .rounded(px(16.))
            .bg(on_dark.opacity(0.12))
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::Radio)
                    .size(px(64.))
                    .text_color(on_dark.opacity(0.85)),
            )
            .into_any_element(),
    };
    let mut info: Vec<AnyElement> = Vec::new();
    info.push(
        h_flex()
            .gap(px(6.))
            .items_center()
            .child(
                Icon::new(IconName::Radio)
                    .size(px(13.))
                    .text_color(on_dark.opacity(0.7)),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .font_semibold()
                    .text_color(on_dark.opacity(0.7))
                    .child(radio_label),
            )
            .into_any_element(),
    );
    if radio_on {
        if let Some(track) = snapshot.track.as_ref() {
            info.push(
                div()
                    .line_clamp(2)
                    .line_height(px(36.))
                    .text_size(px(30.))
                    .font_bold()
                    .text_color(on_dark)
                    .child(track.name.clone())
                    .into_any_element(),
            );
            if snapshot.loading {
                info.push(
                    div()
                        .text_size(px(14.))
                        .text_color(on_dark.opacity(0.7))
                        .child(view.t("Buffering…"))
                        .into_any_element(),
                );
            } else if !snapshot.error.is_empty() {
                info.push(
                    div()
                        .text_size(px(14.))
                        .text_color(on_dark.opacity(0.7))
                        .child(i18n::player_error(view.lang, &snapshot.error))
                        .into_any_element(),
                );
            } else {
                info.push(crate::home::artist_links(
                    "radio-artists",
                    track,
                    14.,
                    on_dark.opacity(0.7),
                    on_dark,
                    true,
                    view,
                    cx,
                ));
            }
            let mut controls = h_flex().mt(px(10.)).gap(px(14.)).items_center();
            if let Some(liked) = crate::home::like_button(
                "radio-like",
                track,
                20.,
                on_dark.opacity(0.8),
                view,
                theme,
                cx,
            ) {
                controls = controls.child(liked);
            }
            let playing_now = snapshot.playing;
            let player = view.player.clone();
            controls = controls.child(
                div()
                    .id("radio-play")
                    .size(px(52.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(on_dark)
                    .cursor_pointer()
                    .hover(|button| button.opacity(0.9))
                    .on_click(move |_, _, _| player.toggle_play())
                    .child(
                        Icon::new(if playing_now {
                            IconName::Pause
                        } else {
                            IconName::Play
                        })
                        .size(px(24.))
                        .text_color(ink),
                    ),
            );
            info.push(controls.into_any_element());
        } else {
            info.push(
                div()
                    .line_height(px(36.))
                    .text_size(px(30.))
                    .font_bold()
                    .text_color(on_dark)
                    .child(view.t("Hear something new"))
                    .into_any_element(),
            );
        }
    } else {
        info.push(
            div()
                .line_clamp(2)
                .line_height(px(36.))
                .text_size(px(30.))
                .font_bold()
                .text_color(on_dark)
                .child(view.t("Hear something new"))
                .into_any_element(),
        );
        let description = station
            .description
            .as_deref()
            .map(str::trim)
            .filter(|description| !description.is_empty())
            .unwrap_or_else(|| view.t("Music without end"));
        info.push(
            div()
                .line_clamp(2)
                .line_height(px(22.))
                .text_size(px(13.5))
                .text_color(on_dark.opacity(0.75))
                .child(description.to_string())
                .into_any_element(),
        );
        let tuning = !view.radio_starting.is_empty()
            && view.radio_starting == crate::radio_name(&source_id, &station.id, &station.name);
        let label = if tuning {
            view.t("Tuning in…")
        } else {
            view.t("Start Listening")
        };
        let chosen = station.clone();
        let start = h_flex()
            .id("radio-start")
            .h(px(44.))
            .px(px(20.))
            .gap(px(8.))
            .items_center()
            .rounded_full()
            .bg(on_dark)
            .text_color(ink)
            .cursor_pointer()
            .hover(|button| button.opacity(0.9))
            .on_click(cx.listener(move |view, _, _, cx| view.play_station(chosen.clone(), cx)))
            .child(Icon::new(IconName::Play).size(px(16.)))
            .child(
                div()
                    .text_size(px(13.5))
                    .font_semibold()
                    .child(label),
            );
        info.push(div().mt(px(10.)).child(start).into_any_element());
    }
    children.push(
        h_flex()
            .w_full()
            .h(px(320.))
            .items_center()
            .gap(px(40.))
            .rounded(px(24.))
            .bg(card_bg)
            .shadow_lg()
            .px(px(40.))
            .py(px(32.))
            .child(artwork)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.))
                    .children(info),
            )
            .into_any_element(),
    );
    if stations.len() > 4 {
        children.push(
            div()
                .px(px(12.))
                .mt(px(34.))
                .mb(px(14.))
                .text_size(px(19.))
                .font_bold()
                .text_color(theme.foreground)
                .child(view.t("Stations"))
                .into_any_element(),
        );
        let columns = crate::columns(width, 156.);
        let size = crate::card_width(width, columns);
        let cards: Vec<AnyElement> = stations
            .iter()
            .map(|station| {
                let chosen = station.clone();
                div()
                    .id(SharedString::from(format!("station-card-{}", station.id)))
                    .cursor_pointer()
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.play_station(chosen.clone(), cx)
                    }))
                    .child(crate::home::card(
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
    v_flex().children(children).into_any_element()
}

/// Lists the podcasts the listener subscribes to, a card each, as
/// `showsPage` in `ui_podcast.go` draws them.
pub fn shows(
    shows: &[Show],
    view: &AppView,
    width: f32,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let mut children: Vec<AnyElement> = Vec::new();
    children.push(
        div()
            .px(px(12.))
            .child(crate::home::heading(
                Some(view.builtin_title("shows", "Podcasts")),
                None,
                theme,
                view.lang,
            ))
            .into_any_element(),
    );
    if shows.is_empty() {
        children.push(
            div()
                .px(px(12.))
                .child(notice(
                    view.t("Podcasts you subscribe to will show here"),
                    theme,
                ))
                .into_any_element(),
        );
    } else {
        let columns = crate::columns(width, 150.);
        let size = crate::card_width(width, columns);
        let cards: Vec<AnyElement> = shows
            .iter()
            .map(|show| {
                clickable(
                    format!("show-{}", show.id),
                    crate::Route::Show(show.id.clone()),
                    crate::home::card(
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
    v_flex().children(children).into_any_element()
}

/// One podcast: its cover and what it is, with Play and Subscribe beside
/// them, and its episodes under it, as `showPage` in `ui_podcast.go` draws
/// them.
pub fn show(
    page: &ShowPage,
    view: &AppView,
    _width: f32,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let show = &page.show;
    let artwork = match show
        .image_url
        .as_deref()
        .filter(|url| !url.is_empty())
    {
        Some(url) => crate::lazy::art(
            format!("show-header-{}", show.name),
            url,
            480,
            crate::lazy::ArtSize::Full,
            |src| img(src).size_full().rounded(px(14.)).into_any_element(),
        ),
        None => div()
            .size_full()
            .rounded(px(14.))
            .bg(theme.muted)
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::Mic)
                    .size(px(56.))
                    .text_color(theme.muted_foreground),
            )
            .into_any_element(),
    };
    let mut about: Vec<AnyElement> = Vec::new();
    if let Some(publisher) = show
        .publisher
        .as_deref()
        .filter(|publisher| !publisher.is_empty())
    {
        let can_browse = view.sources[view.active].can("browse");
        match show
            .publisher_page
            .as_deref()
            .filter(|page| !page.is_empty() && can_browse)
        {
            Some(page) => {
                let route = crate::Route::Browse(page.to_string());
                about.push(
                    div()
                        .id("show-publisher")
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(theme.muted_foreground)
                        .hover(move |line| line.text_color(theme.foreground))
                        .on_click(cx.listener(move |view, _, _, cx| view.go(route.clone(), cx)))
                        .child(publisher.to_string())
                        .into_any_element(),
                );
            }
            None => about.push(
                div()
                    .text_size(px(13.))
                    .text_color(theme.muted_foreground)
                    .child(publisher.to_string())
                    .into_any_element(),
            ),
        }
        if show.episode_count > 0 {
            about.push(
                div()
                    .text_size(px(13.))
                    .text_color(theme.muted_foreground)
                    .child(" · ")
                    .into_any_element(),
            );
        }
    }
    if show.episode_count > 0 {
        about.push(
            div()
                .text_size(px(13.))
                .text_color(theme.muted_foreground)
                .child(i18n::episode_count(view.lang, show.episode_count as usize))
                .into_any_element(),
        );
    }
    let queue = page.episodes.clone();
    let start = crate::first_playable(&page.episodes);
    let player = view.player.clone();
    let play = Button::new("show-play")
        .primary()
        .icon(IconName::Play)
        .label(view.t("Play"))
        .on_click(move |_, _, _| player.play_queue(queue.clone(), start));
    let subscribe = view.sources[view.active].can("subscribeShow").then(|| {
        let subscribed = show.subscribed;
        let ink = theme.foreground;
        let hover = theme.muted_foreground.opacity(0.12);
        pill(
            "show-subscribe",
            if subscribed {
                IconName::Check
            } else {
                IconName::Plus
            },
            if subscribed {
                view.t("Subscribed")
            } else {
                view.t("Subscribe")
            },
            ink,
            hover,
            cx,
            AppView::toggle_subscribe,
        )
    });
    let header = h_flex()
        .gap(px(28.))
        .items_end()
        .pb(px(8.))
        .child(
            div()
                .size(px(COVER))
                .flex_shrink_0()
                .rounded(px(14.))
                .shadow_lg()
                .child(artwork),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_semibold()
                        .text_color(theme.primary)
                        .child(view.t("Podcast")),
                )
                .child(
                    div()
                        .line_clamp(2)
                        .line_height(px(36.))
                        .text_size(px(30.))
                        .font_bold()
                        .text_color(theme.foreground)
                        .child(show.name.clone()),
                )
                .child(
                    h_flex()
                        .min_w_0()
                        .overflow_hidden()
                        .children(about),
                )
                .children(
                    show.description
                        .as_deref()
                        .map(str::trim)
                        .filter(|desc| !desc.is_empty())
                        .map(|desc| {
                            div()
                                .mt(px(2.))
                                .line_clamp(2)
                                .line_height(px(18.))
                                .text_size(px(12.5))
                                .text_color(theme.muted_foreground)
                                .child(desc.replace('\n', " "))
                        }),
                )
                .child(
                    h_flex()
                        .mt(px(10.))
                        .gap(px(10.))
                        .items_center()
                        .child(play)
                        .children(subscribe),
                ),
        )
        .into_any_element();
    let mut children: Vec<AnyElement> = vec![header];
    children.push(
        div()
            .px(px(12.))
            .mt(px(34.))
            .mb(px(14.))
            .text_size(px(19.))
            .font_bold()
            .text_color(theme.foreground)
            .child(view.t("Episodes"))
            .into_any_element(),
    );
    if page.episodes.is_empty() {
        children.push(notice(view.t("No episodes yet"), theme));
    } else {
        children.push(episode_list(&page.episodes, show, view, theme, cx));
    }
    children.push(paged_foot(
        "episodes",
        page.more,
        view.episodes_loading,
        &view.episodes_error,
        view,
        theme,
        cx,
        AppView::load_more_episodes,
    ));
    v_flex().children(children).into_any_element()
}

/// An episode in its podcast's list, which a click plays, as `episodeRow`
/// in `ui_podcast.go` draws it.
fn episode_list(
    episodes: &[Track],
    show: &Show,
    view: &AppView,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let snapshot = view.player.snapshot();
    let playing = snapshot.track.as_deref();
    let queue = std::sync::Arc::new(episodes.to_vec());
    // Rows are a constant 60 high: only build the ones the page shows.
    const ROW_H: f32 = 60.;
    let total = episodes.len();
    let token = format!(
        "episodes:{}:{}",
        show.id,
        episodes.first().map(|track| track.id.as_str()).unwrap_or("")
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
        let track = &episodes[index];
        let current = playing
            .map(|playing| playing.id == track.id && playing.source == track.source)
            .unwrap_or(false);
        let queue = queue.clone();
        let player = view.player.clone();
        let group = SharedString::from(format!("episode-{index}"));
        let cover = track
            .album
            .image_url
            .as_deref()
            .filter(|url| !url.is_empty())
            .or_else(|| show.image_url.as_deref().filter(|url| !url.is_empty()));
        let artwork: AnyElement = match cover {
            Some(url) => crate::lazy::art(
                format!("episode-{}-{index}", show.name),
                url,
                96,
                crate::lazy::ArtSize::Square(40.),
                |src| img(src).size_full().rounded(px(6.)).into_any_element(),
            ),
            None => div()
                .size(px(40.))
                .flex_shrink_0()
                .rounded(px(6.))
                .bg(theme.muted)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(IconName::Mic)
                        .size(px(18.))
                        .text_color(theme.muted_foreground),
                )
                .into_any_element(),
        };
        let liked = view.is_liked(track);
        let menu = crate::song_menu::SongMenu::new(track, "", view, cx);
        rows.push(
            h_flex()
                .id(("episode", index))
                .group(group.clone())
                .w_full()
                .h(px(60.))
                .px(px(12.))
                .gap(px(14.))
                .items_center()
                .rounded(px(8.))
                .cursor_pointer()
                .when(current, |row| row.bg(theme.primary.opacity(0.08)))
                .when(!current, |row| row.hover(move |row| row.bg(theme.muted)))
                .when(track.unavailable, |row| row.opacity(0.42))
                .child(artwork)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if current {
                                    theme.primary
                                } else {
                                    theme.foreground
                                })
                                .child(track.name.clone()),
                        )
                        .children(
                            track
                                .published
                                .clone()
                                .filter(|date| !date.is_empty())
                                .map(|date| {
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme.muted_foreground)
                                        .child(date)
                                }),
                        ),
                )
                .when(current, |row| {
                    row.child(crate::bars::view(
                        view.row_bars(),
                        16.,
                        14.,
                        theme.primary,
                    ))
                })
                .child(
                    div()
                        .size(px(32.))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .opacity(if liked { 1. } else { 0. })
                        .when(!liked, |cell| {
                            cell.group_hover(group.clone(), |cell| cell.opacity(1.))
                        })
                        .children(like_button(
                            SharedString::from(format!("episode-like-{index}")),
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
                        .w(px(52.))
                        .text_size(px(12.))
                        .font_features(crate::tabular())
                        .text_color(theme.muted_foreground)
                        .text_right()
                        .child(crate::clock(track.duration)),
                )
                .on_click(move |_, _, _| player.play_track((*queue).clone(), index))
                .context_menu(menu.open())
                .into_any_element(),
        );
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

/// Lists the albums the listener saved, a card each, as `savedAlbumsPage` in
/// `ui_album.go` draws them, with the page after at its foot.
pub fn saved_albums(
    page: &AlbumList,
    view: &AppView,
    width: f32,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let mut children: Vec<AnyElement> = Vec::new();
    children.push(
        div()
            .px(px(12.))
            .child(crate::home::heading(
                Some(view.t("Saved Albums").to_string()),
                None,
                theme,
                view.lang,
            ))
            .into_any_element(),
    );
    if page.albums.is_empty() {
        children.push(
            div()
                .px(px(12.))
                .child(notice(view.t("Albums you save will show here"), theme))
                .into_any_element(),
        );
    } else {
        let columns = crate::columns(width, 156.);
        let size = crate::card_width(width, columns);
        let cards: Vec<AnyElement> = page
            .albums
            .iter()
            .map(|album| {
                clickable(
                    format!("album-{}", album.id),
                    crate::Route::Album(album.id.clone()),
                    album_card(album, size, true, theme),
                    cx,
                )
            })
            .collect();
        children.push(card_rows(cards, columns, size));
    }
    children.push(paged_foot(
        "saved-albums",
        page.more,
        view.saved_albums_loading,
        &view.saved_albums_error,
        view,
        theme,
        cx,
        AppView::load_more_saved_albums,
    ));
    v_flex().children(children).into_any_element()
}

/// Ends a list with more to come as `pageFoot` in `ui_kit.go` does: what is
/// on its way, why it did not come, or the button that asks for it.
#[allow(clippy::too_many_arguments)]
fn paged_foot(
    id: &'static str,
    more: bool,
    loading: bool,
    error: &str,
    view: &AppView,
    theme: &Theme,
    cx: &mut Context<AppView>,
    load_more: fn(&mut AppView, &mut Context<AppView>),
) -> AnyElement {
    let message: AnyElement = if loading {
        div()
            .text_size(px(12.5))
            .text_color(theme.muted_foreground)
            .child(view.t("Loading…"))
            .into_any_element()
    } else if !error.is_empty() {
        h_flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(theme.muted_foreground)
                    .child(error.to_string()),
            )
            .child(
                Button::new(SharedString::from(format!("{id}-retry")))
                    .ghost()
                    .label(view.t("Retry"))
                    .on_click(cx.listener(move |view, _, _, cx| load_more(view, cx))),
            )
            .into_any_element()
    } else if more {
        Button::new(SharedString::from(format!("{id}-more")))
            .text()
            .label(view.t("Load more"))
            .on_click(cx.listener(move |view, _, _, cx| load_more(view, cx)))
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

/// The songs the listener likes, as `likedPage` in `ui_pages.go` draws them:
/// the heart on its gradient over what is listed, the count and the play
/// buttons, with the page after at its foot.
pub fn liked(
    page: &Page,
    view: &AppView,
    width: f32,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let heart_ink = Hsla::from(Rgba {
        r: 1.,
        g: 1.,
        b: 1.,
        a: 1.,
    });
    // `style.Oklch(0.72, 0.17, 10)` and `style.Oklch(0.58, 0.22, 350)`.
    let from = Hsla::from(Rgba {
        r: 0xfb as f32 / 255.,
        g: 0x71 as f32 / 255.,
        b: 0x8c as f32 / 255.,
        a: 1.,
    });
    let to = Hsla::from(Rgba {
        r: 0xd0 as f32 / 255.,
        g: 0x26 as f32 / 255.,
        b: 0x8c as f32 / 255.,
        a: 1.,
    });
    let cover = div()
        .size(px(COVER))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(14.))
        .shadow_lg()
        .text_color(heart_ink)
        .bg(linear_gradient(
            135.,
            linear_color_stop(from, 0.),
            linear_color_stop(to, 1.),
        ))
        .child(
            Icon::default()
                .data(crate::home::HEART_FILLED)
                .size(px(84.)),
        );
    let playback = (!page.tracks.is_empty()).then(|| {
        h_flex()
            .mt(px(10.))
            .gap(px(10.))
            .child(play_buttons(&page.tracks, view))
            .into_any_element()
    });
    let header = h_flex()
        .gap(px(28.))
        .items_end()
        .pb(px(26.))
        .child(cover)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_semibold()
                        .text_color(theme.primary)
                        .child(view.t("Playlist")),
                )
                .child(
                    div()
                        .text_size(px(30.))
                        .font_bold()
                        .text_color(theme.foreground)
                        .child(view.t("Liked Songs")),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme.muted_foreground)
                        .child(i18n::song_count(view.lang, page.tracks.len())),
                )
                .children(playback),
        )
        .into_any_element();
    let mut children: Vec<AnyElement> = vec![header];
    if page.tracks.is_empty() {
        children.push(notice(view.t("Songs you like will show here"), theme));
    } else {
        children.push(track_list(
            &page.tracks,
            "",
            true,
            width > 820.,
            view,
            &view.player,
            theme,
            cx,
        ));
    }
    children.push(paged_foot(
        "liked",
        page.more,
        view.liked_loading,
        &view.liked_error,
        view,
        theme,
        cx,
        AppView::load_more_liked,
    ));
    v_flex().children(children).into_any_element()
}

/// An album's artists, each a link to their page as `albumHeader` in
/// `ui_album.go` shows them.
fn album_credits(
    album: &Album,
    view: &AppView,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let can = view.sources[view.active].can("artist");
    let color = theme.muted_foreground;
    let hover = theme.foreground;
    let mut parts: Vec<AnyElement> = Vec::new();
    for (at, artist) in album.artists.iter().enumerate() {
        if at > 0 {
            parts.push(
                div()
                    .text_size(px(13.))
                    .text_color(color)
                    .child(", ")
                    .into_any_element(),
            );
        }
        if can && !artist.id.is_empty() {
            let id = artist.id.clone();
            parts.push(
                div()
                    .id(SharedString::from(format!("album-artist-{at}")))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(color)
                    .hover(move |line| line.text_color(hover))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.go(crate::Route::Artist(id.clone()), cx);
                    }))
                    .child(artist.name.clone())
                    .into_any_element(),
            );
        } else {
            parts.push(
                div()
                    .text_size(px(13.))
                    .text_color(color)
                    .child(artist.name.clone())
                    .into_any_element(),
            );
        }
    }
    h_flex()
        .min_w_0()
        .overflow_hidden()
        .children(parts)
        .into_any_element()
}

fn detail_header(
    kind: &str,
    title: &str,
    image: Option<&str>,
    round: bool,
    credits: Option<AnyElement>,
    about: &str,
    description: Option<&str>,
    action: Option<AnyElement>,
    tracks: &[Track],
    bottom: f32,
    view: &AppView,
    theme: &Theme,
) -> AnyElement {
    let artwork = match image {
        Some(url) if !url.is_empty() => crate::lazy::art(
            format!("detail-header-{kind}-{title}"),
            url,
            480,
            crate::lazy::ArtSize::Full,
            |src| {
                img(src)
                    .size_full()
                    .when(round, |picture| picture.rounded_full())
                    .when(!round, |picture| picture.rounded(px(14.)))
                    .into_any_element()
            },
        ),
        _ => div()
            .size_full()
            .when(round, |picture| picture.rounded_full())
            .when(!round, |picture| picture.rounded(px(14.)))
            .bg(theme.muted)
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(if round {
                    IconName::User
                } else {
                    IconName::Disc
                })
                .size(px(56.))
                .text_color(theme.muted_foreground),
            )
            .into_any_element(),
    };
    h_flex()
        .gap(px(28.))
        .items_end()
        .pb(px(bottom))
        .child(
            div()
                .size(px(COVER))
                .flex_shrink_0()
                .when(round, |cover| cover.rounded_full())
                .when(!round, |cover| cover.rounded(px(14.)))
                .shadow_lg()
                .child(artwork),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_semibold()
                        .text_color(theme.primary)
                        .child(kind.to_string()),
                )
                .child(
                    div()
                        .line_clamp(2)
                        .line_height(px(36.))
                        .text_size(px(30.))
                        .font_bold()
                        .text_color(theme.foreground)
                        .child(title.to_string()),
                )
                .children(credits)
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme.muted_foreground)
                        .child(about.to_string()),
                )
                .children(
                    description
                        .filter(|text| !text.trim().is_empty())
                        .map(|text| {
                            div()
                                .mt(px(2.))
                                .line_clamp(2)
                                .line_height(px(18.))
                                .text_size(px(12.5))
                                .text_color(theme.muted_foreground)
                                .child(text.replace('\n', " "))
                        }),
                )
                .child(
                    h_flex()
                        .mt(px(10.))
                        .gap(px(10.))
                        .items_center()
                        .child(play_buttons(tracks, view))
                        .children(action),
                ),
        )
        .into_any_element()
}

/// A round button of MyGo's size that saves a playlist or an album, or
/// follows an artist, as `pillButton` in `ui_kit.go` draws one.
fn pill(
    id: &'static str,
    icon: IconName,
    label: &str,
    ink: Hsla,
    hover: Hsla,
    cx: &mut Context<AppView>,
    act: impl Fn(&mut AppView, &mut Context<AppView>) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .h(px(36.))
        .px(px(18.))
        .gap(px(8.))
        .rounded_full()
        .flex()
        .flex_shrink_0()
        .items_center()
        .bg(hover.opacity(0.5))
        .cursor_pointer()
        .hover(move |button| button.bg(hover))
        .child(Icon::new(icon).size(px(14.)).text_color(ink))
        .child(
            div()
                .text_size(px(14.))
                .font_semibold()
                .text_color(ink)
                .child(label.to_string()),
        )
        .on_click(cx.listener(move |view, _, _, cx| act(view, cx)))
        .into_any_element()
}

fn play_buttons(tracks: &[Track], view: &AppView) -> AnyElement {
    let queue = tracks.to_vec();
    let start = crate::first_playable(tracks);
    let play = view.player.clone();
    let shuffle_queue = tracks.to_vec();
    let shuffle = view.player.clone();
    h_flex()
        .gap(px(10.))
        .child(
            Button::new("page-play")
                .primary()
                .icon(IconName::Play)
                .label(view.t("Play"))
                .on_click(move |_, _, _| play.play_queue(queue.clone(), start)),
        )
        .child(
            Button::new("page-shuffle")
                .ghost()
                .icon(IconName::Shuffle)
                .label(view.t("Shuffle"))
                .on_click(move |_, _, _| shuffle.play_shuffled(shuffle_queue.clone())),
        )
        .into_any_element()
}
