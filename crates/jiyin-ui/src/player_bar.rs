//! The player bar: what is playing, the controls, the progress through it and
//! the volume.
//!
//! The bar is an independent child [`Entity`] ([`PlayerBarView`]). The owning
//! `AppView` pushes a read-only [`PlayerBarSnapshot`] into it outside draw and
//! marks only this child dirty; every click/drag writes back through a
//! [`UiMessage`]. The child keeps its own temporary interaction state (volume
//! popover open/bounds/pressed, player-bar bounds) and never reads `AppView`
//! directly. Pure layout/palette helpers stay as free functions for the other
//! Now Playing seek bars to reuse.

use crate::app_view::contract::{PlayerBarSnapshot, UiMessage};
use crate::home::{HEART, HEART_FILLED};
use crate::tokens::{FONT_BODY_SM, FONT_CAPTION, FONT_META, RADIUS_2, RADIUS_3, SPACE_3};
use crate::{clock, i18n, AppView, PLAYER_BAR_HEIGHT};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_core::Track;
use jiyin_player::{Repeat, Snapshot};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use crate::settings::Language;

/// 将打包的 `0xRRGGBBAA` 语义色转成 gpui 的 `Hsla`。
fn semantic_hsla(packed: u32) -> Hsla {
    let (r, g, b, a) = crate::unpack_rgba(packed);
    Hsla::from(Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: a as f32 / 255.0,
    })
}

/// 播放栏右侧纯图标按钮的配色（R4-4）：激活态为主色图标 + 主色浅底，
/// 未激活为次级文字色、透明底。纯函数，只决定取哪个语义色，便于单测。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BarButtonPalette {
    /// 图标色（打包 `0xRRGGBBAA`，激活为强调色文字，未激活为次级文字）。
    icon: u32,
    /// 浅底色（打包色，未激活为 `None`：透明底）。
    bg: Option<u32>,
    /// 悬停底色（打包 `0xRRGGBBAA`）：未激活用 `state_hover`，激活用 `state_pressed`。
    hover: u32,
}

fn bar_button_palette(active: bool, dark: bool) -> BarButtonPalette {
    let semantic = if dark {
        &crate::DARK_SEMANTIC
    } else {
        &crate::LIGHT_SEMANTIC
    };
    if active {
        BarButtonPalette {
            icon: semantic.accent_text,
            bg: Some(semantic.state_selected),
            hover: semantic.state_pressed,
        }
    } else {
        BarButtonPalette {
            icon: semantic.text_secondary,
            bg: None,
            hover: semantic.state_hover,
        }
    }
}

/// 弹层面板配色：底色取卡片面语义色（surface2），描边取分隔线（border）；
/// 文字沿用前景色，对比度由语义 token 保证。纯函数，只决定取哪个语义色，便于单测。
/// 返回打包 `0xRRGGBBAA` 的 (fill, edge)。
fn panel_palette(dark: bool) -> (u32, u32) {
    let semantic = if dark {
        &crate::DARK_SEMANTIC
    } else {
        &crate::LIGHT_SEMANTIC
    };
    (semantic.surface2, semantic.border)
}

/// 进度时间气泡配色：底色 / 描边复用同一套弹层语义 token。
fn bubble_palette(dark: bool) -> (u32, u32) {
    panel_palette(dark)
}

// ---------------------------------------------------------------------------
// Independent child entity
// ---------------------------------------------------------------------------

/// The player-bar child entity. Owns only temporary interaction state; all
/// visible data comes from the latest [`PlayerBarSnapshot`].
pub(crate) struct PlayerBarView {
    snapshot: Option<PlayerBarSnapshot>,
    parent: WeakEntity<AppView>,
    /// Whether the speaker popover is open (child-local).
    volume_open: bool,
    /// Whether the pointer holds the volume slider's knob (child-local).
    volume_pressed: bool,
    /// Where the speaker button was laid out (child-local, for popover anchor).
    volume_bounds: Option<Bounds<Pixels>>,
    /// Where the whole bar was laid out (child-local, for popover anchor).
    player_bar_bounds: Option<Bounds<Pixels>>,
}

impl PlayerBarView {
    pub(crate) fn new(parent: WeakEntity<AppView>) -> Self {
        Self {
            snapshot: None,
            parent,
            volume_open: false,
            volume_pressed: false,
            volume_bounds: None,
            player_bar_bounds: None,
        }
    }

    /// Pushes the newest read-only snapshot in. Called outside draw by the
    /// parent ticker / dispatch path; marks only this child dirty when anything
    /// visible changed.
    pub(crate) fn sync(&mut self, next: PlayerBarSnapshot, cx: &mut Context<Self>) {
        let changed = match &self.snapshot {
            None => true,
            Some(old) => snapshot_changed(old, &next),
        };
        self.snapshot = Some(next);
        if changed {
            cx.notify();
        }
    }

    fn render_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(bar) = self.snapshot.as_ref() else {
            return div().into_any_element();
        };
        let theme = cx.theme().clone();
        let snapshot = &bar.player;

        let popup = if self.volume_open {
            match (self.volume_bounds, self.player_bar_bounds) {
                (Some(button), Some(bar_bounds)) => {
                    let left = f32::from(button.origin.x - bar_bounds.origin.x)
                        + f32::from(button.size.width) / 2.0
                        - 26.0;
                    let button_top = f32::from(button.origin.y - bar_bounds.origin.y);
                    let bottom = f32::from(bar_bounds.size.height) - button_top + 10.0;
                    Some(volume_popover(
                        snapshot.volume,
                        self.volume_pressed,
        &theme,
                        left,
                        bottom,
                        i18n::tr(bar.lang, "Volume"),
                        self,
                        cx,
                    ))
                }
                _ => None,
            }
        } else {
            None
        };

        let bar_weak = cx.entity().downgrade();
        let root = v_flex()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(PLAYER_BAR_HEIGHT))
            .flex_shrink_0()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.background)
            .px(px(20.))
            // The bar floats over the page: clicks on it belong to it, never to a
            // song row scrolling underneath.
            .occlude()
            .on_prepaint(move |bounds, _, cx| {
                let bar_weak = bar_weak.clone();
                cx.defer(move |cx| {
                    bar_weak.update(cx, |bar, cx| { bar.player_bar_bounds = Some(bounds); cx.notify(); }).ok();
                });
            })
            .child(
                h_flex()
                    .h_full()
                    .gap(px(20.))
                    .items_center()
                    .child(self.left_column(bar, &theme, cx))
                    .child(self.transport_column(bar, &theme, cx))
                    .child(self.right_controls(bar, &theme, cx)),
            );
        let root = root.when(self.volume_open, |bar| bar.child(volume_dismiss(cx)));
        root.when_some(popup, |bar, popup| bar.child(popup))
            .into_any_element()
    }

    /// Left column: the open-Now Playing track summary, plus the heart.
    fn left_column(
        &self,
        bar: &PlayerBarSnapshot,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let now_playing_tip = SharedString::from(tooltip_with_shortcut(
            i18n::tr(bar.lang, "Open Now Playing"),
            crate::shortcuts::ACTION_TOGGLE_NOW_PLAYING,
            bar,
        ));
        let this = self.parent.clone();
        let open = div()
            .id("open-now-playing")
            .flex_1()
            .min_w_0()
            .cursor_pointer()
            .aria_label(i18n::tr(bar.lang, "Open Now Playing"))
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(now_playing_tip.clone()).build(window, cx)
            })
            .on_click(cx.listener(move |_, _, _, cx| {
                this.update(cx, |view, cx| view.dispatch_ui_message(UiMessage::OpenNowPlaying, cx))
                    .ok();
            }))
            .child(self.track_info(bar, theme, cx));
        let heart = bar
            .player
            .track
            .as_ref()
            .and_then(|_| like_button_bar(bar, theme, &self.parent, cx));
        h_flex()
            .flex_1()
            .min_w(px(150.))
            .gap(px(4.))
            .items_center()
            .child(open)
            .children(heart)
            .into_any_element()
    }

    /// Middle column: transport row and seek bar.
    fn transport_column(
        &self,
        bar: &PlayerBarSnapshot,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        v_flex()
            .w(px(440.))
            .flex_shrink(1.0)
            .min_w(px(300.))
            .justify_center()
            .gap_1()
            .child(self.transport(bar, cx))
            .child(progress_bar(bar, theme, self, cx))
            .into_any_element()
    }

    /// The row of controls, as MyGo orders them: shuffle, previous, play, next,
    /// repeat.
    fn transport(&self, bar: &PlayerBarSnapshot, cx: &mut Context<Self>) -> AnyElement {
        let snapshot = &bar.player;
        let repeat_icon = match snapshot.repeat {
            Repeat::Off => IconName::RepeatOff,
            Repeat::All => IconName::Repeat,
            Repeat::One => IconName::Repeat1,
        };
        let lang = bar.lang;
        let shuffle_label = SharedString::from(i18n::tr(lang, "Shuffle"));
        let previous_label = SharedString::from(tooltip_with_shortcut(
            i18n::tr(lang, "Previous"),
            crate::shortcuts::ACTION_PREV_TRACK,
            bar,
        ));
        let play_label = SharedString::from(tooltip_with_shortcut(
            if snapshot.playing {
                i18n::tr(lang, "Pause")
            } else {
                i18n::tr(lang, "Play")
            },
            crate::shortcuts::ACTION_TOGGLE_PLAY,
            bar,
        ));
        let next_label = SharedString::from(tooltip_with_shortcut(
            i18n::tr(lang, "Next"),
            crate::shortcuts::ACTION_NEXT_TRACK,
            bar,
        ));
        let repeat_label = SharedString::from(i18n::tr(lang, "Change Repeat Mode"));
        h_flex()
            .justify_center()
            .items_center()
            .gap_1()
            .child(self.transport_button(
                "shuffle",
                IconName::Shuffle,
                snapshot.shuffle,
                shuffle_label,
                UiMessage::ToggleShuffle,
                cx,
            ))
            .child(self.transport_button(
                "prev",
                IconName::SkipBack,
                false,
                previous_label,
                UiMessage::Previous,
                cx,
            ))
            .child({
                let this = self.parent.clone();
                Button::new("toggle")
                    .primary()
                    .icon(if snapshot.playing {
                        IconName::Pause
                    } else {
                        IconName::Play
                    })
                    .tooltip(play_label.clone())
                    .accessibility_label(play_label)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        this.update(cx, |view, cx| {
                            view.dispatch_ui_message(UiMessage::TogglePlay, cx)
                        })
                        .ok();
                    }))
            })
            .child(self.transport_button(
                "next",
                IconName::SkipForward,
                false,
                next_label,
                UiMessage::Next,
                cx,
            ))
            .child(self.transport_button(
                "repeat",
                repeat_icon,
                snapshot.repeat != Repeat::Off,
                repeat_label,
                UiMessage::CycleRepeat,
                cx,
            ))
            .into_any_element()
    }

    fn transport_button(
        &self,
        id: &'static str,
        icon: IconName,
        toggled: bool,
        label: SharedString,
        message: UiMessage,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let this = self.parent.clone();
        Button::new(id)
            .ghost()
            .icon(icon)
            .toggled(toggled)
            .tooltip(label.clone())
            .accessibility_label(label)
            .on_click(cx.listener(move |_, _, _, cx| {
                this.update(cx, |view, cx| view.dispatch_ui_message(message.clone(), cx))
                    .ok();
            }))
            .into_any_element()
    }

    fn track_info(
        &self,
        bar: &PlayerBarSnapshot,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let snapshot = &bar.player;
        let language = bar.lang;
        let Some(track) = snapshot.track.as_ref() else {
            return h_flex()
                .w_full()
                .gap(px(SPACE_3))
                .items_center()
                .child(
                    div()
                        .size(px(48.))
                        .flex_shrink_0()
                        .rounded(px(RADIUS_2))
                        .bg(theme.muted)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(IconName::Music)
                                .size(px(18.))
                                .text_color(theme.muted_foreground),
                        ),
                )
                .child(
                    div()
                        .text_size(px(FONT_BODY_SM))
                        .text_color(theme.muted_foreground)
                        .child(i18n::tr(language, "Not Playing")),
                );
        };
        let picture = match track
            .album
            .image_url
            .as_deref()
            .filter(|url| !url.is_empty())
        {
            Some(url) => crate::lazy::art(
                "player-bar",
                url,
                96,
                crate::lazy::ArtSize::Square(48.),
                |src| img(src).size_full().rounded(px(RADIUS_2)).into_any_element(),
            ),
            None => div()
                .size(px(48.))
                .rounded(px(RADIUS_2))
                .bg(theme.muted)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(IconName::Music)
                        .size(px(18.))
                        .text_color(theme.muted_foreground),
                )
                .into_any_element(),
        };
        let cover_opacity = mini_cover_opacity(bar.now_t, bar.grow_from_cover, bar.reduce_motion);
        let cover = div()
            .id("bar-cover")
            .group("bar-cover")
            .relative()
            .flex_shrink_0()
            .size(px(48.))
            .opacity(cover_opacity)
            .rounded(px(RADIUS_2))
            .shadow(vec![
                BoxShadow::new(px(0.), px(2.), crate::sidebar::ink(0, 0, 0, 0.14))
                    .blur_radius(px(8.))
                    .spread_radius(px(0.)),
            ])
            .child(picture)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded(px(RADIUS_2))
                    .bg(crate::sidebar::ink(0, 0, 0, 0.35))
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(0.)
                    .group_hover("bar-cover", |overlay| overlay.opacity(1.))
                    .child(
                        Icon::new(IconName::ChevronUp)
                            .size(px(18.))
                            .text_color(Hsla::from(rgb(0xffffff))),
                    ),
            );
        let subtitle: AnyElement = if snapshot.loading {
            div()
                .truncate()
                .text_size(px(FONT_META))
                .text_color(theme.muted_foreground)
                .child(i18n::tr(language, "Buffering…").to_string())
                .into_any_element()
        } else if !snapshot.error.is_empty() {
            div()
                .truncate()
                .text_size(px(FONT_META))
                .text_color(theme.primary)
                .child(i18n::player_error(language, &snapshot.error))
                .into_any_element()
        } else {
            artist_links_bar(track, bar, theme.muted_foreground, theme.foreground, &self.parent, cx)
        };
        h_flex()
            .w_full()
            .gap(px(SPACE_3))
            .items_center()
            .child(cover)
            .child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .gap(px(3.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(FONT_BODY_SM))
                            .font_semibold()
                            .text_color(theme.foreground)
                            .child(track.name.clone()),
                    )
                    .child(subtitle),
            )
    }

    /// Right column: lyrics, queue, floating-lyrics toggle and volume.
    fn right_controls(
        &self,
        bar: &PlayerBarSnapshot,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let snapshot = &bar.player;
        let dark = theme.background.l < 0.5;
        let has_track = snapshot.track.is_some();

        let lyrics_label = if snapshot
            .track
            .as_ref()
            .and_then(|track| track.show_id.as_deref())
            .is_some_and(|show| !show.is_empty())
        {
            i18n::tr(bar.lang, "About This Episode")
        } else {
            i18n::tr(bar.lang, "Lyrics")
        };
        // 队列 / 悬浮歌词 / 音量目前没有注册独立快捷键，tooltip 不带快捷键
        // 后缀，不编造按键；歌词按钮的 tooltip 同样只显示 i18n 文案。
        let lyrics_tip = lyrics_label.to_string();
        let queue_label = i18n::tr(bar.lang, "Queue").to_string();
        let floating_on = bar.floating_enabled;
        let floating_label = i18n::tr(bar.lang, "Floating Lyrics").to_string();
        let floating_icon = if floating_on {
            IconName::Captions
        } else {
            IconName::CaptionsOff
        };

        let lyrics_active = bar.now_playing_open;
        let floating_palette = bar_button_palette(floating_on, dark);

        let lyrics_parent = self.parent.clone();
        let queue_parent = self.parent.clone();
        let floating_parent = self.parent.clone();
        h_flex()
            .flex_1()
            .flex_shrink(0.0)
            .justify_end()
            .items_center()
            .gap(px(4.))
            .child(
                right_control_inner(
                    "bar-lyrics",
                    IconName::AudioLines,
                    bar_button_palette(lyrics_active, dark),
                    lyrics_tip,
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    if has_track {
                        lyrics_parent
                            .update(cx, |view, cx| view.dispatch_ui_message(UiMessage::OpenLyricsPane, cx))
                            .ok();
                    }
                })),
            )
            .child(
                right_control_inner(
                    "bar-queue",
                    IconName::ListMusic,
                    bar_button_palette(false, dark),
                    queue_label,
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    if has_track {
                        queue_parent
                            .update(cx, |view, cx| view.dispatch_ui_message(UiMessage::OpenQueuePane, cx))
                            .ok();
                    }
                })),
            )
            .child(
                right_control_inner(
                    "bar-floating-lyrics",
                    floating_icon,
                    floating_palette,
                    floating_label,
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    floating_parent
                        .update(cx, |view, cx| view.dispatch_ui_message(UiMessage::ToggleFloatingLyrics, cx))
                        .ok();
                })),
            )
            .child(volume_button(snapshot.volume, bar.lang, self, theme, cx))
    }
}

impl Render for PlayerBarView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_bar(cx)
    }
}

/// Whether two snapshots differ in anything the bar paints.
fn snapshot_changed(old: &PlayerBarSnapshot, next: &PlayerBarSnapshot) -> bool {
    old.lang != next.lang
        || old.now_t != next.now_t
        || old.grow_from_cover != next.grow_from_cover
        || old.reduce_motion != next.reduce_motion
        || old.smoke != next.smoke
        || old.bass != next.bass
        || old.floating_enabled != next.floating_enabled
        || old.now_playing_open != next.now_playing_open
        || old.now_pane != next.now_pane
        || old.lyrics_stage != next.lyrics_stage
        || old.scrub != next.scrub
        || old.can_like != next.can_like
        || old.liked != next.liked
        || old.like_burst != next.like_burst
        || old.can_artist != next.can_artist
        || old.can_album != next.can_album
        || old.shortcuts != next.shortcuts
        || !std::ptr::eq(
            Arc::as_ptr(&old.player),
            Arc::as_ptr(&next.player),
        )
}

/// Whether the player bar's cover shows: it is gone while Now Playing grows
/// out of it, as `mini-cover` in `ui_player.go` hides it, and stays when
/// Now Playing opens in place.
pub(crate) fn mini_cover_opacity(now_t: f32, grow: bool, reduce: bool) -> f32 {
    if now_t > 0.0 && grow && !reduce {
        0.0
    } else {
        1.0
    }
}

/// Whether a progress bar trails smoke now, as `smoking` in `ui_player.go`
/// asks: the smoke experiment is on and music plays.
pub(crate) fn smoking(smoke: bool, snapshot: &Snapshot) -> bool {
    smoke && snapshot.playing && !snapshot.loading
}

/// Whether a progress bar trails smoke now, as `smoking` in `ui_player.go`
/// asks: the smoke experiment is on and music plays.
pub(crate) fn smoke_enabled(smoke: bool, snapshot: &Snapshot, held: bool) -> bool {
    smoking(smoke, snapshot) && !held
}

// ---------------------------------------------------------------------------
// Heart button (bar-local, write-back through `UiMessage::ToggleLike`)
// ---------------------------------------------------------------------------

/// Appends the action's effective shortcut chord to a button tooltip when one
/// is bound. Reads the same registry/overrides as key dispatch, so a recorded
/// chord and the tooltip can never disagree.
fn tooltip_with_shortcut(base: &str, action: &str, bar: &PlayerBarSnapshot) -> String {
    let chord = crate::shortcuts::tooltip_for(action, &bar.shortcuts);
    if chord.is_empty() {
        base.to_string()
    } else {
        format!("{base} ({chord})")
    }
}

fn like_button_bar(
    bar: &PlayerBarSnapshot,
    theme: &Theme,
    parent: &WeakEntity<AppView>,
    cx: &mut Context<PlayerBarView>,
) -> Option<AnyElement> {
    if !bar.can_like {
        return None;
    }
    let liked = bar.liked;
    let (heart, ink) = if liked {
        (HEART_FILLED, theme.accent)
    } else {
        (HEART, theme.muted_foreground)
    };
    let label = if liked {
        i18n::tr(bar.lang, "Unlike")
    } else {
        i18n::tr(bar.lang, "Like")
    };
    let burst_layer: Option<AnyElement> = match bar.like_burst {
        Some(elapsed) if elapsed < Duration::from_millis(750) => {
            let size = 16.;
            let extra = size * 1.1;
            let extent = size + 16. + 2. * extra;
            let t = elapsed.as_secs_f32() / 0.75;
            let accent = theme.accent;
            Some(
                canvas(
                    |_, _, _| {},
                    move |area, _, window, _| {
                        crate::home::draw_like_burst(window, area, size, t, accent);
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
    let parent = parent.clone();
    let like_tip = SharedString::from(tooltip_with_shortcut(
        label,
        crate::shortcuts::ACTION_LIKE_CURRENT,
        bar,
    ));
    let mut button = div()
        .id("like-bar")
        .relative()
        .size(px(32.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .aria_label(label)
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(like_tip.clone()).build(window, cx)
        })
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
        .on_click(cx.listener(move |_, _, _, cx| {
            parent.update(cx, |view, cx| {
                view.dispatch_ui_message(UiMessage::ToggleLike, cx)
            })
            .ok();
        }))
        .child(Icon::default().data(heart).size(px(16.)).text_color(ink));
    if let Some(layer) = burst_layer {
        button = button.child(layer);
    }
    Some(button.into_any_element())
}

/// The track's artists as clickable links in the bar; album links stay hidden
/// as the original bar did. Clicks write back through `UiMessage::OpenRoute`.
fn artist_links_bar(
    track: &Track,
    bar: &PlayerBarSnapshot,
    color: Hsla,
    hover: Hsla,
    parent: &WeakEntity<AppView>,
    cx: &mut Context<PlayerBarView>,
) -> AnyElement {
    let mut parts: Vec<AnyElement> = Vec::new();
    for (at, artist) in track.artists.iter().enumerate() {
        if at > 0 {
            parts.push(
                div()
                    .text_size(px(12.))
                    .text_color(color)
                    .child(", ")
                    .into_any_element(),
            );
        }
        if bar.can_artist && !artist.id.is_empty() {
            let route = crate::Route::Artist(artist.id.clone());
            let parent = parent.clone();
            parts.push(
                div()
                    .id(SharedString::from(format!("bar-credits-artist-{at}")))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(color)
                    .hover(move |line| line.text_color(hover))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        let route = route.clone();
                        parent.update(cx, |view, cx| {
                            view.dispatch_ui_message(UiMessage::OpenRoute(route), cx)
                        })
                        .ok();
                    }))
                    .child(artist.name.clone())
                    .into_any_element(),
            );
        } else {
            parts.push(
                div()
                    .text_size(px(12.))
                    .text_color(color)
                    .child(artist.name.clone())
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

// ---------------------------------------------------------------------------
// Seek bar (bar-local)
// ---------------------------------------------------------------------------

/// A seek bar with the two clocks, as the bottom bar draws it.
fn progress_bar(
    bar: &PlayerBarSnapshot,
    theme: &Theme,
    view: &PlayerBarView,
    cx: &mut Context<PlayerBarView>,
) -> Div {
    let snapshot = &bar.player;
    let held = bar.scrub.is_some();
    let smoking = smoke_enabled(bar.smoke, snapshot, held);
    let phase = snapshot.position.as_secs_f32();
    let total = snapshot.duration.as_millis() as i64;
    let shown = shown_position(snapshot.position, snapshot.duration, bar.scrub);
    let position = (shown.as_millis() as i64).min(total);
    let ratio = if total > 0 {
        position as f32 / total as f32
    } else {
        0.0
    };
    let downloaded = snapshot.downloaded.clamp(0.0, 1.0);
    let bass = bar.bass;
    let fill = div().h_full().rounded_full().w(relative(ratio));
    let fill = if smoking {
        fill.bg(linear_gradient(
            90.,
            linear_color_stop(Hsla { a: 0.3, ..theme.primary }, 0.),
            linear_color_stop(theme.primary, 1.),
        ))
    } else {
        fill.bg(theme.primary)
    };
    let duration = snapshot.duration;
    let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
    let down_bounds = bounds.clone();
    let move_bounds = bounds.clone();
    let bubble_bounds = bounds.clone();
    let paint_bounds = bounds;
    let group = SharedString::from("scrub-bar-group");
    let this = view.parent.clone();
    // R4-5: 拖动中紧贴滑块显示时间气泡；松手或取消后 `scrub` 置空，
    // 下一帧气泡自动消失，未拖动时不渲染。气泡绝对定位、不进布局流；seek
    // 仍只在松手时提交，拖动过程不提交。
    let bubble: Option<Div> = held.then(|| {
        let text = clock(position);
        let (fill_packed, edge_packed) = bubble_palette(theme.background.l < 0.5);
        let fill = semantic_hsla(fill_packed);
        let edge = semantic_hsla(edge_packed);
        let bw = bubble_width_for(&text);
        let mut bubble = div()
            .absolute()
            .top(px(-24.))
            .w(px(bw))
            .h(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(RADIUS_2))
            .bg(fill)
            .border(px(0.5))
            .border_color(edge)
            .shadow(vec![
                BoxShadow::new(px(0.), px(2.), crate::sidebar::ink(0, 0, 0, 0.18))
                    .blur_radius(px(6.))
                    .spread_radius(px(-2.)),
            ])
            .text_size(px(FONT_CAPTION))
            .font_medium()
            .font_features(crate::tabular())
            .text_color(theme.foreground)
            .child(text);
        match bubble_bounds.get() {
            Some(area) => {
                let width = f32::from(area.size.width);
                bubble = bubble.left(px(bubble_left_x(ratio * width, 0.0, width, bw)));
            }
            None => {
                bubble = bubble.left(relative(ratio)).ml(px(-bw / 2.0));
            }
        }
        bubble
    });
    let this_down = this.clone();
    let this_move = this.clone();
    let this_up = this.clone();
    let this_up_out = this.clone();
    let held_scrub = bar.scrub;
    h_flex()
        .w_full()
        .gap_2()
        .items_center()
        .child(
            div()
                .w(px(34.))
                .text_size(px(FONT_CAPTION))
                .font_features(crate::tabular())
                .text_color(theme.muted_foreground)
                .text_right()
                .child(clock(position)),
        )
        .child(
            div()
                .id("seek-track")
                .group(group.clone())
                .relative()
                .flex_1()
                .h(px(14.))
                .flex()
                .items_center()
                .cursor_pointer()
                .aria_label(i18n::tr(bar.lang, "Seek"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                        if let Some(area) = down_bounds.get() {
                            let ratio = ratio_at(event.position, area);
                            this_down
                                .update(cx, |view, cx| {
                                    view.dispatch_ui_message(UiMessage::Scrub(Some(ratio)), cx)
                                })
                                .ok();
                        }
                    }),
                )
                .on_mouse_move(cx.listener(move |_, event: &MouseMoveEvent, _, cx| {
                    if event.dragging() {
                        if let Some(area) = move_bounds.get() {
                            let ratio = ratio_at(event.position, area);
                            this_move
                                .update(cx, |view, cx| {
                                    view.dispatch_ui_message(UiMessage::Scrub(Some(ratio)), cx)
                                })
                                .ok();
                        }
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |_, _, _, cx| {
                        release_bar_scrub(&this_up, held_scrub, duration, cx);
                    }),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(move |_, _, _, cx| {
                        release_bar_scrub(&this_up_out, held_scrub, duration, cx);
                    }),
                )
                .child(
                    div()
                        .relative()
                        .w_full()
                        .h(px(4.))
                        .rounded_full()
                        .bg(theme.muted)
                        .group_hover(group.clone(), |bar| bar.h(px(6.)))
                        .when(held, |bar| bar.h(px(6.)))
                        .when(downloaded > 0.0 && downloaded < 1.0, |track| {
                            track.child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .h_full()
                                    .w(relative(downloaded))
                                    .rounded_full()
                                    .bg(theme.muted),
                            )
                        })
                        .child(fill),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(1.))
                        .left(relative(ratio))
                        .ml(px(-6.))
                        .size(px(12.))
                        .rounded_full()
                        .bg(theme.primary)
                        .opacity(0.)
                        .shadow(vec![
                            BoxShadow::new(px(0.), px(1.), crate::sidebar::ink(0, 0, 0, 0.3))
                                .blur_radius(px(3.))
                                .spread_radius(px(0.)),
                        ])
                        .group_hover(group, |knob| knob.opacity(1.))
                        .when(held, |knob| knob.opacity(1.)),
                )
                .when_some(bubble, |bar, bubble| bar.child(bubble))
                .when(smoking, |bar| {
                    bar.child(smoke_overlay(ratio, 14.0, phase, bass, theme.primary))
                })
                .child(
                    canvas(
                        move |area, _, _| {
                            paint_bounds.set(Some(area));
                            remember_scrub_area(area);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full(),
                ),
        )
        .child(
            div()
                .w(px(34.))
                .text_size(px(FONT_CAPTION))
                .font_features(crate::tabular())
                .text_color(theme.muted_foreground)
                .child(clock(total)),
        )
}

/// Ends the bar scrub: seeks once to the held ratio, then releases the shared
/// scrub state (the `Seek` dispatch clears it on the parent).
fn release_bar_scrub(
    parent: &WeakEntity<AppView>,
    held: Option<f32>,
    duration: Duration,
    cx: &mut Context<PlayerBarView>,
) {
    let Some(ratio) = held else {
        return;
    };
    if duration > Duration::ZERO {
        parent
            .update(cx, |view, cx| {
                view.dispatch_ui_message(UiMessage::Seek(seek_target(duration, ratio)), cx)
            })
            .ok();
    } else {
        parent
            .update(cx, |view, cx| {
                view.dispatch_ui_message(UiMessage::Scrub(None), cx)
            })
            .ok();
    }
}

/// Smoke trailing from a playhead at `(head_x, cy)` as the song has played
/// for `phase` seconds, as `drawSmoke` in `ui_player.go` draws it: wisps shed
/// one after another, each drifting back along the bar and rising, growing
/// and fading over its life, thicker as the music swells. Where a wisp is
/// follows from the song's position alone, so nothing is kept between frames.
fn smoke_overlay(ratio: f32, height: f32, phase: f32, bass: f32, color: Hsla) -> Div {
    const LIFE: f32 = 1.4;
    const WISPS: i32 = 24;
    let loud = bass.clamp(0.0, 1.0);
    let interval = LIFE / WISPS as f32;
    let first = (phase / interval).floor() as i32;
    let cy = height / 2.0;
    // Everything hangs off a zero-width anchor at the playhead, so the wisps
    // are placed in pixels relative to it and follow the song's position.
    let mut layer = div()
        .absolute()
        .top(px(0.))
        .left(relative(ratio))
        .w(px(0.))
        .h(px(height));
    // The glow of the playhead, swelling with the bass: a soft radial
    // gradient rather than stacked discs, so it fades evenly.
    let glow = 9.0 + 8.0 * bass;
    let glow_size = glow * 1.9;
    layer = layer.child(
        img(crate::sprites::glow(color))
            .absolute()
            .left(px(-glow_size))
            .top(px(cy - glow_size))
            .size(px(glow_size * 2.0))
            .opacity(0.16),
    );
    for j in 0..WISPS {
        let k = first - j;
        let age = phase - k as f32 * interval;
        if !(0. ..=LIFE).contains(&age) {
            continue;
        }
        let r = |o: f32| smoke_random(k as f32, o);
        // Quiet music sheds fewer of them.
        if r(5.) > 0.6 + 0.4 * loud {
            continue;
        }
        let f = age / LIFE;
        let dx = -age * (12. + 22. * r(1.));
        let dy = -age * (12. + 18. * r(2.))
            + ((age * (2.5 + 2. * r(3.)) + r(4.) * std::f32::consts::TAU).sin()) * 6. * f;
        let size = 3. + f * (12. + 10. * r(4.));
        let alpha = 0.5 * (1. - f).powf(1.4) * (0.75 + 0.5 * loud);
        if alpha < 0.01 {
            continue;
        }
        let radius = size * 1.5;
        layer = layer.child(
            img(crate::sprites::smoke(color))
                .absolute()
                .left(px(dx - radius))
                .top(px(cy + dy - radius))
                .size(px(radius * 2.0))
                .opacity((alpha * 1.4).clamp(0.0, 1.0)),
        );
    }
    let core = 4.0 * (1. + 0.25 * bass);
    layer.child(
        div()
            .absolute()
            .left(px(-core))
            .top(px(cy - core))
            .size(px(core * 2.0))
            .rounded_full()
            .bg(Hsla {
                a: 0.95,
                ..color
            }),
    )
}

/// A wisp's own number from its index `k` and what it is drawn for, as
/// `lineRandom` in `ui_player.go` gives every wisp its drift, curl and size.
fn smoke_random(k: f32, o: f32) -> f32 {
    let x = (k + 1.) * 12.9898 + o * 78.233;
    ((x.sin() * 43758.5453).fract()).abs()
}

thread_local! {
    /// Where the visible seek bar was last laid out. The root view uses it
    /// while a scrub is held, so dragging keeps following the pointer even
    /// after it leaves the slim 16 px strip of the bar.
    static SCRUB_AREA: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
}

fn remember_scrub_area(area: Bounds<Pixels>) {
    SCRUB_AREA.with(|slot| slot.set(Some(area)));
}

/// Where a pointer is on the visible seek bar, once one has been laid out.
pub(crate) fn scrub_ratio_at(position: Point<Pixels>) -> Option<f32> {
    SCRUB_AREA.with(|slot| slot.get()).map(|area| ratio_at(position, area))
}

/// Ends a scrub held from anywhere in the window, seeking once to where the
/// pointer last held it.
pub(crate) fn finish_scrub(view: &mut AppView, cx: &mut Context<AppView>) {
    if let Some(ratio) = view.scrub.take() {
        let duration = view.player.snapshot().duration;
        if duration > Duration::ZERO {
            view.dispatch_ui_message(
                crate::app_view::UiMessage::Seek(seek_target(duration, ratio)),
                cx,
            );
        }
        cx.notify();
    }
}

/// Where on a bar a pointer is, 0 to 1.
fn ratio_at(position: Point<Pixels>, area: Bounds<Pixels>) -> f32 {
    let width = f32::from(area.size.width);
    if width <= 0.0 {
        return 0.0;
    }
    ((f32::from(position.x) - f32::from(area.origin.x)) / width).clamp(0.0, 1.0)
}

/// 拖动气泡的估算宽度（px）：时钟字符串为 ASCII，按字符数加左右内边距估算，
/// 仅供边缘夹取使用；纯函数，便于单测。
fn bubble_width_for(text: &str) -> f32 {
    const DIGIT: f32 = 6.0;
    const PAD_X: f32 = 12.0;
    text.len() as f32 * DIGIT + PAD_X
}

/// 拖动气泡的左边缘（父容器内 px）：以滑块 `knob_x` 为中心对齐，再夹在
/// `[bar_left, bar_left + bar_width - bubble_width]` 范围内，靠近两端时气泡
/// 不溢出进度条。纯函数，便于单测。
pub(crate) fn bubble_left_x(
    knob_x: f32,
    bar_left: f32,
    bar_width: f32,
    bubble_width: f32,
) -> f32 {
    let ideal = knob_x - bubble_width / 2.0;
    let min = bar_left;
    let max = bar_left + (bar_width - bubble_width).max(0.0);
    ideal.clamp(min, max)
}

/// Where a bar let go at `ratio` seeks to: short of the very end by a
/// second, as `ui_player.go` keeps a scrub from playing the next song.
pub(crate) fn seek_target(duration: Duration, ratio: f32) -> Duration {
    let max = duration.saturating_sub(Duration::from_secs(1));
    let millis = duration.as_millis() as f32 * ratio.clamp(0., 1.);
    Duration::from_millis(millis as u64).min(max)
}

/// Where the bar shows the song playing: where the pointer holds the knob
/// while it scrubs, or where playback is.
pub(crate) fn shown_position(
    position: Duration,
    duration: Duration,
    scrub: Option<f32>,
) -> Duration {
    match scrub {
        Some(ratio) => {
            let millis = duration.as_millis() as f32 * ratio.clamp(0., 1.);
            Duration::from_millis(millis as u64)
        }
        None => position,
    }
}

// ---------------------------------------------------------------------------
// Volume
// ---------------------------------------------------------------------------

/// The speaker for a volume, as `volumeIcon` in `ui_player.go` picks it:
/// silent, low, or full.
fn volume_icon(volume: f32) -> IconName {
    if volume <= 0.0 {
        IconName::VolumeOff
    } else if volume < 0.4 {
        IconName::Volume1
    } else {
        IconName::Volume2
    }
}

/// How much one scroll turns the volume down, as `volumeScroll` in
/// `ui_player.go` reads it.
fn volume_scroll(event: &ScrollEvent) -> f32 {
    match event.delta {
        ScrollDelta::Pixels(delta) => f32::from(delta.y) / 400.0,
        ScrollDelta::Lines(delta) => {
            if delta.y > 0.0 {
                0.03
            } else if delta.y < 0.0 {
                -0.03
            } else {
                0.0
            }
        }
        ScrollDelta::Pages(_) => 0.0,
    }
}

fn volume_button(
    volume: f32,
    lang: Language,
    view: &PlayerBarView,
    theme: &Theme,
    cx: &mut Context<PlayerBarView>,
) -> AnyElement {
    let dark = theme.background.l < 0.5;
    let open = view.volume_open;
    let palette = bar_button_palette(open, dark);
    let icon_color = semantic_hsla(palette.icon);
    let bg = palette.bg.map(semantic_hsla);
    let hover = semantic_hsla(palette.hover);
    let label = i18n::tr(lang, "Volume");
    let tip = SharedString::from(label);
    let bar_prepaint = cx.entity().downgrade();
    let this_scroll = view.parent.clone();
    div()
        .id("volume-button-wrap")
        .relative()
        .size(px(28.))
        .child(
            div()
                .id("volume-button")
                .flex()
                .items_center()
                .justify_center()
                .size(px(28.))
                .rounded(px(RADIUS_2))
                .cursor_pointer()
                .when_some(bg, |el, bg| el.bg(bg))
                .when(bg.is_none(), |el| el.hover(move |this| this.bg(hover)))
                .aria_label(label)
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                })
                .on_prepaint(move |bounds, _, cx| {
                    let bar_prepaint = bar_prepaint.clone();
                    cx.defer(move |cx| {
                        bar_prepaint.update(cx, |bar, cx| { bar.volume_bounds = Some(bounds); cx.notify(); }).ok();
                    });
                })
                .on_click(cx.listener(move |bar, _, _, cx| {
                    bar.volume_open = !bar.volume_open;
                    cx.notify();
                }))
                .on_scroll(cx.listener(move |_, event: &ScrollEvent, _, cx| {
                    let current = volume;
                    let next = (current - volume_scroll(event)).clamp(0.0, 1.0);
                    if (next - current).abs() > f32::EPSILON {
                        this_scroll
                            .update(cx, |view, cx| view.dispatch_ui_message(UiMessage::SetVolume(next), cx))
                            .ok();
                    }
                }))
                .child(
                    Icon::new(volume_icon(volume))
                        .size(px(16.))
                        .text_color(icon_color),
                ),
        )
        .into_any_element()
}

/// A click anywhere while the speaker's popover is open puts it away.
fn volume_dismiss(cx: &mut Context<PlayerBarView>) -> AnyElement {
    div()
        .id("volume-dismiss")
        .absolute()
        .top(px(-2000.))
        .bottom(px(-2000.))
        .left(px(-2000.))
        .right(px(-2000.))
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |bar, _: &MouseDownEvent, _, cx| {
                bar.volume_open = false;
                bar.volume_bounds = None;
                bar.volume_pressed = false;
                cx.notify();
            }),
        )
        .into_any_element()
}

fn volume_popover(
    volume: f32,
    pressed: bool,
    theme: &Theme,
    left: f32,
    bottom: f32,
    label: &'static str,
    view: &PlayerBarView,
    cx: &mut Context<PlayerBarView>,
) -> AnyElement {
    let volume = volume.clamp(0.0, 1.0);
    let dark = theme.background.l < 0.5;
    let (fill, edge) = panel_palette(dark);
    let fill = semantic_hsla(fill);
    let edge = semantic_hsla(edge);
    let track_colour = if dark {
        crate::sidebar::ink(255, 255, 255, 0.16)
    } else {
        crate::sidebar::ink(0, 0, 0, 0.12)
    };
    let knob_colour = if pressed {
        // Pressed, the knob darkens a little, as `popKnobPressed` in
        // `ui_player.go` does.
        if dark {
            Hsla::from(rgb(0xdedede))
        } else {
            Hsla::from(rgb(0xf0f0f0))
        }
    } else if dark {
        Hsla::from(rgb(0xececec))
    } else {
        Hsla::from(rgb(0xffffff))
    };
    let accent = theme.primary;
    let muted = theme.muted_foreground;
    let percent = format!("{}%", (volume * 100.0 + 0.5).floor() as i32);

    let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
    let down_bounds = bounds.clone();
    let move_bounds = bounds.clone();
    let paint_bounds = bounds;
    let this = view.parent.clone();
    let this_move = this.clone();
    let this_scroll = this.clone();
    let slider = div()
        .id("volume-slider")
        .relative()
        .w(px(28.))
        .h(px(124.))
        .flex()
        .justify_center()
        .cursor_pointer()
        .aria_label(label)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |bar, event: &MouseDownEvent, _, cx| {
                bar.volume_pressed = true;
                if let Some(area) = down_bounds.get() {
                    this.update(cx, |view, cx| {
                        view.dispatch_ui_message(
                            UiMessage::SetVolume(volume_at(event.position.y, area)),
                            cx,
                        )
                    })
                    .ok();
                } else {
                    cx.notify();
                }
            }),
        )
        .on_mouse_move(cx.listener(move |_, event: &MouseMoveEvent, _, cx| {
            if event.dragging() {
                if let Some(area) = move_bounds.get() {
                    this_move
                        .update(cx, |view, cx| {
                            view.dispatch_ui_message(
                                UiMessage::SetVolume(volume_at(event.position.y, area)),
                                cx,
                            )
                        })
                        .ok();
                }
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |bar, _, _, cx| {
                if bar.volume_pressed {
                    bar.volume_pressed = false;
                }
                cx.notify();
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(move |bar, _, _, cx| {
                if bar.volume_pressed {
                    bar.volume_pressed = false;
                }
                cx.notify();
            }),
        )
        .on_scroll(cx.listener(move |_, event: &ScrollEvent, _, cx| {
            let current = volume;
            let next = (current - volume_scroll(event)).clamp(0.0, 1.0);
            if (next - current).abs() > f32::EPSILON {
                this_scroll
                    .update(cx, |view, cx| view.dispatch_ui_message(UiMessage::SetVolume(next), cx))
                    .ok();
            }
        }))
        .child(
            div()
                .absolute()
                .left(px(12.))
                .top(px(8.))
                .w(px(4.))
                .h(px(108.))
                .rounded_full()
                .bg(track_colour),
        )
        .child(
            div()
                .absolute()
                .left(px(12.))
                .bottom(px(8.))
                .w(px(4.))
                .h(px(104.0 * volume + 2.0))
                .rounded_full()
                .bg(accent),
        )
        .child(
            div()
                .absolute()
                .left(px(4.))
                .bottom(px(104.0 * volume))
                .size(px(20.))
                .rounded_full()
                .bg(knob_colour)
                .border(px(0.5))
                .border_color(crate::sidebar::ink(0, 0, 0, 0.08))
                .shadow(vec![
                    BoxShadow::new(px(0.), px(1.), crate::sidebar::ink(0, 0, 0, 0.3))
                        .blur_radius(px(1.5))
                        .spread_radius(px(0.5)),
                    BoxShadow::new(px(0.), px(1.), crate::sidebar::ink(0, 0, 0, 0.12))
                        .blur_radius(px(4.))
                        .spread_radius(px(0.)),
                ]),
        )
        .child(
            canvas(
                move |area, _, _| paint_bounds.set(Some(area)),
                |_, _, _, _| {},
            )
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full(),
        );

    v_flex()
        .id("volume-popover")
        .absolute()
        .left(px(left))
        .bottom(px(bottom))
        .w(px(52.))
        .pt(px(11.))
        .pb(px(12.))
        .gap(px(8.))
        .items_center()
        .rounded(px(RADIUS_3))
        .bg(fill)
        .border(px(0.5))
        .border_color(edge)
        .shadow(vec![
            BoxShadow::new(px(0.), px(8.), crate::sidebar::ink(0, 0, 0, 0.2))
                .blur_radius(px(24.))
                .spread_radius(px(-4.)),
        ])
        .occlude()
        .child(
            div()
                .text_size(px(FONT_CAPTION))
                .font_medium()
                .font_features(crate::tabular())
                .text_color(muted)
                .child(percent),
        )
        .child(slider)
        .child(
            canvas(
                |_, _, _| {},
                move |area, _, window, _| {
                    let centre = area.origin.x + area.size.width / 2.0;
                    let foot = area.origin.y + px(1.);
                    let mut tip = PathBuilder::fill();
                    tip.move_to(point(centre - px(8.), foot - px(0.75)));
                    tip.line_to(point(centre - px(1.2), foot + px(5.8)));
                    tip.curve_to(
                        point(centre + px(1.2), foot + px(5.8)),
                        point(centre, foot + px(7.)),
                    );
                    tip.line_to(point(centre + px(8.), foot - px(0.75)));
                    tip.close();
                    if let Ok(path) = tip.build() {
                        window.paint_path(path, fill);
                    }
                    let mut side = PathBuilder::stroke(px(0.5));
                    side.move_to(point(centre - px(8.), foot));
                    side.line_to(point(centre - px(1.2), foot + px(5.8)));
                    side.curve_to(
                        point(centre + px(1.2), foot + px(5.8)),
                        point(centre, foot + px(7.)),
                    );
                    side.line_to(point(centre + px(8.), foot));
                    if let Ok(path) = side.build() {
                        window.paint_path(path, edge);
                    }
                },
            )
            .absolute()
            .left(px(16.))
            .bottom(px(-7.))
            .w(px(20.))
            .h(px(8.)),
        )
        .into_any_element()
}

/// Where on the upright slider a pointer is, 0 at the foot to 1 at the top.
fn volume_at(y: Pixels, area: Bounds<Pixels>) -> f32 {
    let top = f32::from(area.origin.y) + 10.0;
    let foot = f32::from(area.origin.y) + f32::from(area.size.height) - 10.0;
    let span = foot - top;
    if span <= 0.0 {
        return 0.0;
    }
    let ratio = ((foot - f32::from(y)) / span).clamp(0.0, 1.0);
    (ratio * 100.0).round() / 100.0
}

// ---------------------------------------------------------------------------
// Reused dark seek bar (Now Playing)
// ---------------------------------------------------------------------------

/// A seek bar alone, as Now Playing draws it under the cover: no clock beside
/// it, the times in a row of their own.
pub(crate) fn scrubber_on_dark(
    view: &AppView,
    snapshot: &Snapshot,
    height: f32,
    track_colour: Hsla,
    fill_colour: Hsla,
    smoke: bool,
    cx: &mut Context<AppView>,
) -> Stateful<Div> {
    let held = view.scrub.is_some();
    let smoking = smoking(smoke, snapshot) && !held;
    let phase = snapshot.position.as_secs_f32();
    let total = snapshot.duration.as_millis() as i64;
    let shown = shown_position(snapshot.position, snapshot.duration, view.scrub);
    let ratio = if total > 0 {
        shown.as_millis() as f32 / total as f32
    } else {
        0.0
    };
    let downloaded = snapshot.downloaded.clamp(0.0, 1.0);
    let bass = view.smoke_bass();
    let fill = div().h_full().rounded_full().w(relative(ratio));
    let fill = if smoking {
        fill.bg(linear_gradient(
            90.,
            linear_color_stop(Hsla { a: 0.3, ..fill_colour }, 0.),
            linear_color_stop(fill_colour, 1.),
        ))
    } else {
        fill.bg(fill_colour)
    };
    let duration = snapshot.duration;
    let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
    let down_bounds = bounds.clone();
    let move_bounds = bounds.clone();
    let paint_bounds = bounds;
    let group = SharedString::from("np-scrub-group");
    div()
        .id("np-scrub")
        .group(group.clone())
        .relative()
        .w_full()
        .h(px(height))
        .flex()
        .items_center()
        .cursor_pointer()
        .aria_label(view.t("Seek"))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                // Dragging the bar must scrub, not start Now Playing's pane
                // swipe or pull-to-close gesture on the root under it.
                cx.stop_propagation();
                if let Some(area) = down_bounds.get() {
                    view.scrub = Some(ratio_at(event.position, area));
                    cx.notify();
                }
            }),
        )
        .on_mouse_move(cx.listener(move |view, event: &MouseMoveEvent, _, cx| {
            if event.dragging() {
                if let Some(area) = move_bounds.get() {
                    view.scrub = Some(ratio_at(event.position, area));
                    cx.notify();
                }
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |view, _, _, cx| release_scrub(view, duration, cx)),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(move |view, _, _, cx| release_scrub(view, duration, cx)),
        )
        .child(
            div()
                .relative()
                .w_full()
                .h(px(4.))
                .rounded_full()
                .bg(track_colour)
                .group_hover(group.clone(), |bar| bar.h(px(6.)))
                .when(held, |bar| bar.h(px(6.)))
                .when(downloaded > 0.0 && downloaded < 1.0, |track| {
                    track.child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .h_full()
                            .w(relative(downloaded))
                            .rounded_full()
                            .bg(track_colour),
                    )
                })
                .child(fill),
        )
        .child(
            div()
                .absolute()
                .top(px((height - 12.) / 2.))
                .left(relative(ratio))
                .ml(px(-6.))
                .size(px(12.))
                .rounded_full()
                .bg(fill_colour)
                .opacity(0.)
                .shadow(vec![
                    BoxShadow::new(px(0.), px(1.), crate::sidebar::ink(0, 0, 0, 0.3))
                        .blur_radius(px(3.))
                        .spread_radius(px(0.)),
                ])
                .group_hover(group, |knob| knob.opacity(1.))
                .when(held, |knob| knob.opacity(1.)),
        )
        .when(smoking, |bar| {
            bar.child(smoke_overlay(ratio, height, phase, bass, fill_colour))
        })
        .child(
            canvas(
                move |area, _, _| {
                    paint_bounds.set(Some(area));
                    remember_scrub_area(area);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full(),
        )
}

/// Lets go of a bar the pointer held: seeks once, where it was let go, as
/// `scrubState` in `ui_player.go` seeks on release rather than as it drags.
fn release_scrub(view: &mut AppView, duration: Duration, cx: &mut Context<AppView>) {
    if let Some(ratio) = view.scrub.take() {
        view.dispatch_ui_message(
            crate::app_view::UiMessage::Seek(seek_target(duration, ratio)),
            cx,
        );
        cx.notify();
    }
}

/// 播放栏右侧纯图标按钮的通用外壳（R4-4）：28×28、RADIUS_2 圆角；
/// 激活态为主色图标 + 主色浅底，未激活透明底；未激活时悬停给浅灰底；
/// tooltip 挂在原生元素上，点击事件由调用方在返回的 `Div` 上接 `.on_click`。
fn right_control_inner(
    id: &'static str,
    icon: IconName,
    palette: BarButtonPalette,
    label: String,
) -> Stateful<Div> {
    let icon_color = semantic_hsla(palette.icon);
    let bg = palette.bg.map(semantic_hsla);
    let hover = semantic_hsla(palette.hover);
    let tip = SharedString::from(label.as_str());
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded(px(RADIUS_2))
        .cursor_pointer()
        .when_some(bg, |el, bg| el.bg(bg))
        .when(bg.is_none(), |el| el.hover(move |this| this.bg(hover)))
        .aria_label(label)
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
        .child(Icon::new(icon).size(px(16.)).text_color(icon_color))
}

#[cfg(test)]
mod tests {
    #[test]
    fn bar_handlers_do_not_reenter_child_entity_for_self_updates() {
        // Volume/scrub handlers mutate PlayerBarView through the listener's
        // own `&mut self`; calling `WeakEntity<PlayerBarView>::update` from
        // inside that same listener double-leases the entity and aborts.
        // Geometry prepaint writes are deferred instead.
        let full = include_str!("player_bar.rs");
        let cut = full.find("mod tests").unwrap_or(full.len());
        let src = &full[..cut];
        assert!(!src.contains("bar_click.update(cx"));
        assert!(!src.contains("bar_down.update(cx"));
        assert!(!src.contains("bar_up.update(cx"));
        assert!(!src.contains("bar_up_out.update(cx"));
        assert!(src.contains("cx.listener(move |bar, _, _, cx| {"));
    }

    #[test]
    fn queue_button_stays_inactive_and_tooltip_carries_no_hardcoded_shortcut() {
        // Old implementation kept the queue button permanently inactive;
        // there is no "queue open" highlight state. The lyrics/queue/floating
        // tooltips are plain i18n labels, no fabricated `(Ctrl+L)` suffix.
        let full = include_str!("player_bar.rs");
        let cut = full.find("mod tests").unwrap_or(full.len());
        let src = &full[..cut];
        assert!(!src.contains("queue_active"));
        assert!(!src.contains("(Ctrl+L)"));
        assert!(!src.contains("Ctrl+L"));
    }
    use super::*;
    use std::prelude::v1::test;

    #[test]
    fn active_button_uses_accent_icon_and_selected_tint_both_themes() {
        for dark in [false, true] {
            let palette = bar_button_palette(true, dark);
            let semantic = if dark {
                &crate::DARK_SEMANTIC
            } else {
                &crate::LIGHT_SEMANTIC
            };
            assert_eq!(palette.icon, semantic.accent_text);
            assert_eq!(palette.bg, Some(semantic.state_selected));
            assert_eq!(palette.hover, semantic.state_pressed);
        }
    }

    #[test]
    fn inactive_button_is_transparent_with_secondary_text() {
        for dark in [false, true] {
            let palette = bar_button_palette(false, dark);
            let semantic = if dark {
                &crate::DARK_SEMANTIC
            } else {
                &crate::LIGHT_SEMANTIC
            };
            assert_eq!(palette.icon, semantic.text_secondary);
            assert_eq!(palette.bg, None);
            assert_eq!(palette.hover, semantic.state_hover);
        }
    }

    #[test]
    fn bubble_palette_uses_surface_and_border_tokens() {
        for dark in [false, true] {
            let semantic = if dark {
                &crate::DARK_SEMANTIC
            } else {
                &crate::LIGHT_SEMANTIC
            };
            let (fill, edge) = bubble_palette(dark);
            assert_eq!(fill, semantic.surface2);
            assert_eq!(edge, semantic.border);
        }
    }

    #[test]
    fn panel_palette_uses_surface_and_border_tokens() {
        for dark in [false, true] {
            let semantic = if dark {
                &crate::DARK_SEMANTIC
            } else {
                &crate::LIGHT_SEMANTIC
            };
            let (fill, edge) = panel_palette(dark);
            assert_eq!(fill, semantic.surface2);
            assert_eq!(edge, semantic.border);
        }
    }

    #[test]
    fn bubble_layout_centers_on_knob_when_inside_bar() {
        let left = bubble_left_x(100.0, 0.0, 200.0, 40.0);
        assert_eq!(left, 80.0);
    }

    #[test]
    fn bubble_layout_clamps_to_left_edge_near_start() {
        let left = bubble_left_x(5.0, 0.0, 200.0, 40.0);
        assert_eq!(left, 0.0);
    }

    #[test]
    fn bubble_layout_clamps_to_right_edge_near_end() {
        let left = bubble_left_x(199.0, 0.0, 200.0, 40.0);
        assert_eq!(left, 160.0);
    }

    #[test]
    fn bubble_width_grows_with_text_and_keeps_padding() {
        let short = bubble_width_for("0:00");
        let long = bubble_width_for("12:34:56");
        assert!(long > short);
        assert!(short >= 12.0);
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

    fn snapshot_one() -> PlayerBarSnapshot {
        PlayerBarSnapshot {
            player: Arc::new(Snapshot::default()),
            lang: crate::settings::Language::Chinese,
            now_t: 0.0,
            grow_from_cover: false,
            reduce_motion: false,
            smoke: false,
            bass: 0.0,
            floating_enabled: false,
            now_playing_open: false,
            now_pane: crate::now_playing::NowPane::default(),
            lyrics_stage: false,
            scrub: None,
            can_like: false,
            liked: false,
            like_burst: None,
            can_artist: false,
            can_album: false,
            shortcuts: Default::default(),
        }
    }

    #[test]
    fn snapshot_changed_detects_scalar_and_like_changes() {
        let a = snapshot_one();
        let mut c = snapshot_one();
        c.liked = true;
        c.bass = 0.5;
        assert!(snapshot_changed(&a, &c));
        let mut d = snapshot_one();
        d.floating_enabled = true;
        assert!(snapshot_changed(&a, &d));
    }

    #[test]
    fn snapshot_changed_follows_player_identity() {
        // Two independent `Snapshot` Arcs are different identities, so the
        // child treats the player as new (the zero-copy snapshot may be a
        // shared Arc).
        let a = snapshot_one();
        let b = snapshot_one();
        assert!(snapshot_changed(&a, &b));
        let same = a.player.clone();
        let c = PlayerBarSnapshot {
            player: same,
            shortcuts: a.shortcuts.clone(),
            ..snapshot_one()
        };
        assert!(!snapshot_changed(&a, &c));
    }
}
