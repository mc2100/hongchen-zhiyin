//! A song's menu: what can be done with it, behind its three dots or a right
//! click on its row, as `ui_songmenu.go` builds it.

use crate::settings::Language;
use crate::{i18n, AppView, PageData, Route};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_kit::component::input::InputState;
use gpui_kit::component::menu::{DropdownMenu, PopupMenu, PopupMenuItem};
use gpui_kit::component::Icon;
use gpui_kit::*;
use jiyin_core::Track;
use jiyin_player::Player;

/// Where a song is in the editable playlist its page shows, and how many
/// songs that playlist has.
#[derive(Clone)]
struct Editing {
    at: Option<usize>,
    len: usize,
}

/// What a song's menu offers, as it was when the menu was drawn.
#[derive(Clone)]
pub(crate) struct SongMenu {
    track: Track,
    /// Put it next or last in the queue: not when it is the song playing or
    /// one that cannot play.
    queue: bool,
    can_artist: bool,
    can_album: bool,
    can_show: bool,
    can_download: bool,
    can_add: bool,
    /// Make a new playlist for it, from the Add to Playlist submenu.
    can_create: bool,
    /// The listener's playlists it can be added to, by ID and name, but the
    /// one its page already lists it in.
    add_targets: Vec<(String, String)>,
    editing: Option<Editing>,
    can_remove: bool,
    can_move: bool,
    lang: Language,
    player: Player,
    naming_input: Entity<InputState>,
    view: WeakEntity<AppView>,
}

impl SongMenu {
    pub(crate) fn new(
        track: &Track,
        pid: &str,
        view: &AppView,
        cx: &mut Context<AppView>,
    ) -> Self {
        let snapshot = view.player.snapshot();
        let current = snapshot.track.as_deref();
        let queue = !track.unavailable
            && current.is_none_or(|cur| {
                !(cur.id == track.id && cur.source == track.source)
            });
        let source = &view.sources[view.active];
        let can_add = source.can("addToPlaylist");
        let add_targets: Vec<(String, String)> = if can_add {
            view.playlists
                .iter()
                .filter(|playlist| playlist.mine && !playlist.fixed && playlist.id != pid)
                .map(|playlist| (playlist.id.clone(), playlist.name.clone()))
                .collect()
        } else {
            Vec::new()
        };
        let editing = if !pid.is_empty() && view.editable(pid) {
            match &view.page {
                Some(PageData::Playlist(page)) if page.id == pid => Some(Editing {
                    at: page.tracks.iter().position(|song| song.id == track.id),
                    len: page.tracks.len(),
                }),
                _ => None,
            }
        } else {
            None
        };
        let can_remove = editing.is_some() && source.can("removeFromPlaylist");
        let can_move = editing.is_some() && source.can("movePlaylistTrack");
        let can_create = can_add && source.can("createPlaylist");
        Self {
            track: track.clone(),
            queue,
            can_artist: source.can("artist"),
            can_album: source.can("album"),
            can_show: source.can("show"),
            can_download: view.can_download(track),
            can_add,
            can_create,
            add_targets,
            editing,
            can_remove,
            can_move,
            lang: view.lang,
            player: view.player.clone(),
            naming_input: view.naming_input.clone(),
            view: cx.entity().downgrade(),
        }
    }

    /// The menu's items, as a builder for a context menu or a dropdown.
    pub(crate) fn open(
        self,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let SongMenu {
            track,
            queue,
            can_artist,
            can_album,
            can_show,
            can_download,
            can_add,
            can_create,
            add_targets,
            editing,
            can_remove,
            can_move,
            lang,
            player,
            naming_input,
            view,
        } = self;
        move |mut menu: PopupMenu, window: &mut Window, cx: &mut Context<PopupMenu>| {
            if queue {
                let next_player = player.clone();
                let next_track = track.clone();
                let next_view = view.clone();
                let next_message = i18n::tr(lang, "Playing next");
                menu = menu.item(
                    PopupMenuItem::new(next_message).on_click(move |_, _, cx| {
                        next_player.play_next(vec![next_track.clone()]);
                        let _ = next_view.update(cx, |view, cx| view.toast(next_message, cx));
                    }),
                );
                let queue_player = player.clone();
                let queue_track = track.clone();
                let queue_view = view.clone();
                let queue_message = i18n::tr(lang, "Add to Queue");
                let toast_message = i18n::tr(lang, "Added to the queue");
                menu = menu.item(
                    PopupMenuItem::new(queue_message).on_click(move |_, _, cx| {
                        queue_player.enqueue(vec![queue_track.clone()]);
                        let _ = queue_view.update(cx, |view, cx| view.toast(toast_message, cx));
                    }),
                );
                menu = menu.separator();
            }
            let title = track.name.clone();
            menu = menu.item(
                PopupMenuItem::new(i18n::tr(lang, "Copy Title")).on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(title.clone()));
                }),
            );
            let names = track.artist_names();
            if !names.is_empty() {
                let credits = format!("{} - {names}", track.name);
                menu = menu.item(
                    PopupMenuItem::new(i18n::tr(lang, "Copy Title and Artists")).on_click(
                        move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(credits.clone()));
                        },
                    ),
                );
            }
            if let Some(url) = track.url.clone().filter(|url| !url.is_empty()) {
                menu = menu.separator().item(
                    PopupMenuItem::new(i18n::tr(lang, "Copy Link")).on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                    }),
                );
            }
            if can_download {
                let download_view = view.clone();
                let download_track = track.clone();
                menu = menu.separator().item(
                    PopupMenuItem::new(i18n::tr(lang, "Download…")).on_click(
                        move |_, _, cx| {
                            let track = download_track.clone();
                            let _ = download_view.update(cx, |view, cx| view.download(track, cx));
                        },
                    ),
                );
            }
            let linked = (can_album && !track.album.id.is_empty())
                || (can_artist && track.artists.iter().any(|artist| !artist.id.is_empty()))
                || (can_show
                    && track
                        .show_id
                        .as_deref()
                        .is_some_and(|show| !show.is_empty()));
            if linked {
                menu = menu.separator();
            }
            if can_show {
                if let Some(show) = track
                    .show_id
                    .clone()
                    .filter(|show| !show.is_empty())
                {
                    let route = Route::Show(show);
                    let label = i18n::tr(lang, "Go to Podcast");
                    let view = view.clone();
                    menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                        let route = route.clone();
                        let _ = view.update(cx, |view, cx| {
                            view.now_playing = false;
                            view.go(route, cx);
                        });
                    }));
                }
            }
            for artist in &track.artists {
                if can_artist && !artist.id.is_empty() {
                    let route = Route::Artist(artist.id.clone());
                    let label = i18n::go_to_artist(lang, &artist.name);
                    let view = view.clone();
                    menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                        let route = route.clone();
                        let _ = view.update(cx, |view, cx| {
                            view.now_playing = false;
                            view.go(route, cx);
                        });
                    }));
                }
            }
            if can_album && !track.album.id.is_empty() && !track.album.name.is_empty() {
                let route = Route::Album(track.album.id.clone());
                let label = i18n::go_to_album(lang, &track.album.name);
                let view = view.clone();
                menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                    let route = route.clone();
                    let _ = view.update(cx, |view, cx| {
                        view.now_playing = false;
                        view.go(route, cx);
                    });
                }));
            }
            // Into the listener's playlists, and within the one its page
            // lists it in, as `playlistItems` in `ui_playlistedit.go` does.
            if can_add && (can_create || !add_targets.is_empty()) {
                menu = menu.separator();
                let targets = add_targets.clone();
                let track_id = track.id.clone();
                let add_track = track.clone();
                let new_view = view.clone();
                let input = naming_input.clone();
                let view = view.clone();
                menu = menu.submenu(
                    i18n::tr(lang, "Add to Playlist"),
                    window,
                    cx,
                    move |mut sub, _, _| {
                        if can_create {
                            let new_view = new_view.clone();
                            let input = input.clone();
                            let add_track = add_track.clone();
                            sub = sub.item(
                                PopupMenuItem::new(i18n::tr(lang, "New Playlist…")).on_click(
                                    move |_, window, cx| {
                                        let add_track = add_track.clone();
                                        let _ = new_view.update(cx, |view, cx| {
                                            view.open_new_playlist(Some(add_track), cx);
                                        });
                                        crate::app_view::focus_naming_input(
                                            &input, "", window, cx,
                                        );
                                    },
                                ),
                            );
                            if !targets.is_empty() {
                                sub = sub.separator();
                            }
                        }
                        for (pid, name) in &targets {
                            let view = view.clone();
                            let pid = pid.clone();
                            let track_id = track_id.clone();
                            sub = sub.item(PopupMenuItem::new(name.clone()).on_click(
                                move |_, _, cx| {
                                    let _ = view.update(cx, |view, cx| {
                                        view.add_to_playlist(pid.clone(), track_id.clone(), cx);
                                    });
                                },
                            ));
                        }
                        sub
                    },
                );
            }
            if let Some(edit) = &editing {
                if can_remove {
                    let track_id = track.id.clone();
                    let view = view.clone();
                    menu = menu.item(
                        PopupMenuItem::new(i18n::tr(lang, "Remove from Playlist")).on_click(
                            move |_, _, cx| {
                                let _ = view.update(cx, |view, cx| {
                                    view.remove_from_playlist(track_id.clone(), cx);
                                });
                            },
                        ),
                    );
                }
                if can_move {
                    if let Some(at) = edit.at {
                        if at > 0 {
                            let track_id = track.id.clone();
                            let view = view.clone();
                            menu = menu.item(
                                PopupMenuItem::new(i18n::tr(lang, "Move Up")).on_click(
                                    move |_, _, cx| {
                                        let _ = view.update(cx, |view, cx| {
                                            view.move_playlist_track(track_id.clone(), -1, cx);
                                        });
                                    },
                                ),
                            );
                        }
                        if at + 1 < edit.len {
                            let track_id = track.id.clone();
                            let view = view.clone();
                            menu = menu.item(
                                PopupMenuItem::new(i18n::tr(lang, "Move Down")).on_click(
                                    move |_, _, cx| {
                                        let _ = view.update(cx, |view, cx| {
                                            view.move_playlist_track(track_id.clone(), 1, cx);
                                        });
                                    },
                                ),
                            );
                        }
                    }
                }
            }
            menu
        }
    }
}

/// The three dots that open a song's menu, as `songMenu` draws them.
#[allow(clippy::too_many_arguments)]
pub(crate) fn more_button(
    id: impl Into<ElementId>,
    track: &Track,
    size: f32,
    color: Hsla,
    hover: Hsla,
    view: &AppView,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let menu = SongMenu::new(track, "", view, cx);
    let label = i18n::tr(view.lang, "More");
    Button::new(id)
        .custom(
            ButtonCustomVariant::new(cx)
                .foreground(color)
                .hover(hover)
                .active(hover),
        )
        .icon(Icon::new(IconName::Ellipsis).size(px(size)))
        .rounded_full()
        .tooltip(label)
        .accessibility_label(label)
        .dropdown_menu_with_anchor(Anchor::BottomRight, menu.open())
        .into_any_element()
}
