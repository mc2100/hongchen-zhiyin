//! A song's menu: what can be done with it, behind its three dots or a right
//! click on its row, as `ui_songmenu.go` builds it.

use crate::settings::Language;
use crate::{i18n, AppView, Route};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenu, PopupMenuItem};
use gpui_kit::component::Icon;
use gpui_kit::*;
use jiyin_core::Track;
use jiyin_player::Player;

/// What a song's menu offers, as it was when the menu was drawn.
#[derive(Clone)]
pub(crate) struct SongMenu {
    track: Track,
    /// Put it next or last in the queue: not when it is the song playing or
    /// one that cannot play.
    queue: bool,
    can_artist: bool,
    can_album: bool,
    lang: Language,
    player: Player,
    view: WeakEntity<AppView>,
}

impl SongMenu {
    pub(crate) fn new(track: &Track, view: &AppView, cx: &mut Context<AppView>) -> Self {
        let current = view.player.snapshot().track;
        let queue = !track.unavailable
            && current.as_ref().is_none_or(|cur| {
                !(cur.id == track.id && cur.source == track.source)
            });
        let source = &view.sources[view.active];
        Self {
            track: track.clone(),
            queue,
            can_artist: source.can("artist"),
            can_album: source.can("album"),
            lang: view.lang,
            player: view.player.clone(),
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
            lang,
            player,
            view,
        } = self;
        move |mut menu: PopupMenu, _, _| {
            if queue {
                let next_player = player.clone();
                let next_track = track.clone();
                menu = menu.item(
                    PopupMenuItem::new(i18n::tr(lang, "Play Next")).on_click(move |_, _, _| {
                        next_player.play_next(vec![next_track.clone()]);
                    }),
                );
                let queue_player = player.clone();
                let queue_track = track.clone();
                menu = menu.item(
                    PopupMenuItem::new(i18n::tr(lang, "Add to Queue")).on_click(
                        move |_, _, _| {
                            queue_player.enqueue(vec![queue_track.clone()]);
                        },
                    ),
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
            let linked = (can_album && !track.album.id.is_empty())
                || (can_artist && track.artists.iter().any(|artist| !artist.id.is_empty()));
            if linked {
                menu = menu.separator();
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
    let menu = SongMenu::new(track, view, cx);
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
