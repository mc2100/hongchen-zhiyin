//! Now Playing: the track large, its words or what plays next beside it, and
//! the controls under them, as `ui_nowplaying.go` draws it: the cover sails out
//! of the bar into a column on the left, the lyrics or the queue keep the room
//! beside it, and the tabs sit over both.

use crate::home;
use crate::i18n;
use crate::player_bar;
use crate::settings::{Language, PlayerStyle, StageStyle};
use crate::{AppView, TOP_BAR_HEIGHT};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{
    ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem,
};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use jiyin_lyrics::Line;
use jiyin_player::{Player, Repeat, Snapshot};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// A white that shows as much as it should over Now Playing's dark ground.
fn white(alpha: f32) -> Hsla {
    Hsla::from(Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: alpha,
    })
}

/// The app's color, brought towards white as MyGo draws the accent it takes
/// from a cover.
fn lighten(color: Hsla, amount: f32) -> Hsla {
    let rgb = color.to_rgb();
    Hsla::from(Rgba {
        r: rgb.r + (1.0 - rgb.r) * amount,
        g: rgb.g + (1.0 - rgb.g) * amount,
        b: rgb.b + (1.0 - rgb.b) * amount,
        a: 1.0,
    })
}

/// How many rings make the glare under the pointer on the cover.
pub(crate) const GLARE_RINGS: usize = 12;

/// The rings that make the cover's glare under the pointer, from the outer
/// edge in: each one's radius and how much light it adds, as `glareShader`
/// in `ui_cover.go` draws a light with a bright core and a soft falloff.
pub(crate) fn glare_rings(
    size: f32,
    core: f32,
    sigma: f32,
    alpha: f32,
) -> [(f32, f32); GLARE_RINGS] {
    let mut rings = [(0.0, 0.0); GLARE_RINGS];
    let outer = (core + sigma * 2.4).min(size.max(core + 1.0));
    let mut prev = 0.0f32;
    for (i, ring) in rings.iter_mut().enumerate() {
        let f = 1.0 - i as f32 / (GLARE_RINGS as f32 - 1.0);
        let r = core + (outer - core) * f;
        let d = (r - core).max(0.0);
        let want = alpha * (-(d * d) / (2.0 * sigma * sigma)).exp();
        let step = ((want - prev) / (1.0 - prev).max(1e-3)).clamp(0.0, 1.0);
        *ring = (r, step);
        prev = want;
    }
    rings
}

/// Now Playing's backdrop for the fog experiment, as `settings.Fog` asks: the
/// cover's deep and rich colors wash the room, and soft blobs of its glow
/// drift up through them as the song plays, fading as they rise.
fn fog_backdrop(deep: Hsla, rich: Hsla, glow: Hsla, phase: f32) -> AnyElement {
    // The room fills a fixed size for these gradients to drift in; the
    // window is 1196x788 at its usual size, and the blobs are positioned by
    // ratio so any room works.
    let mut stack = div()
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
        .bg(linear_gradient(
            110.,
            linear_color_stop(Hsla { a: 0.88, ..deep }, 0.),
            linear_color_stop(Hsla { a: 0.55, ..rich }, 1.),
        ));
    for i in 0..7 {
        let seed = i as f32;
        let x = 0.5 + 0.44 * (phase * (0.09 + seed * 0.021) + seed * 1.7).sin();
        let rise = (phase * (0.045 + seed * 0.011) + seed * 0.37).rem_euclid(1.);
        let y = 1.08 - 1.02 * rise;
        let color = if i % 3 == 0 { glow } else { rich };
        let radius = (0.20 + 0.045 * (seed % 4.)) * (0.75 + 0.35 * rise);
        let fade = (1. - rise).powf(1.4);
        // Fractions of the window; the window is about 1.52 times as wide as
        // it is tall, so the same circle is that much taller in its height.
        let radius_w = 0.16 * (0.20 + 0.045 * (seed % 4.)) * (0.75 + 0.35 * rise) * 2.0;
        let radius_h = radius_w * 1.52;
        stack = stack.child(
            img(crate::sprites::fog(color))
                .absolute()
                .left(relative(x - radius_w))
                .top(relative(y - radius_h))
                .w(relative(radius_w * 2.0))
                .h(relative(radius_h * 2.0))
                .opacity((0.26 * fade).clamp(0.0, 1.0)),
        );
    }
    stack.into_any_element()
}

/// Now Playing's backdrop, as `backdrop` in `backdrop.go` paints it: a deep
/// gradient of the cover's main color, lighter at the top, with the cover
/// itself faintly through it. It stays still, painted once a song.
fn cover_backdrop(image: Option<&str>) -> AnyElement {
    let (deep, rich, glow) = crate::home::daily_palette(image);
    let top = lighten(deep, 0.14);
    let bottom = Hsla {
        l: (deep.l * 0.55).max(0.03),
        ..deep
    };
    let mut stack = div()
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
        .bg(linear_gradient(
            180.,
            linear_color_stop(top, 0.),
            linear_color_stop(bottom, 1.),
        ));
    if let Some(url) = image.filter(|url| !url.is_empty()) {
        stack = stack.child(
            img(crate::artwork(url, 600))
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size_full()
                .object_fit(ObjectFit::Cover)
                .opacity(0.14),
        );
    }
    stack
        .child(
            div()
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size_full()
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(Hsla { a: 0.30, ..deep }, 0.),
                    linear_color_stop(Hsla { a: 0.82, ..rich }, 1.),
                )),
        )
        .child(
            // A broad glow behind it all, darker at the corners: lightest
            // around the upper middle, in the cover's glow color.
            div()
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size_full()
                .bg(linear_gradient(
                    130.,
                    linear_color_stop(Hsla { a: 0.10, ..glow }, 0.),
                    linear_color_stop(Hsla { a: 0.0, ..glow }, 0.7),
                )),
        )
        .into_any_element()
}

/// The room the cover and the pane beside it keep together in, at most.
const NP_MAX_WIDTH: f32 = 1280.;
/// How tall the row of tabs is.
const NP_TABS_HEIGHT: f32 = 28.;
/// How far under the strip along the top the cover starts, at the least, and
/// the pane beside it: clear of the tabs over them.
const NP_COVER_TOP: f32 = NP_TABS_HEIGHT + 22.;
/// How much room the cover gives the controls under it: the cover is the
/// window's height less this, and the column the cover and the pane.
const NP_COVER_ROOM: f32 = 436.;
/// The room between the cover's column and the pane beside it.
const NP_GAP: f32 = 72.;

/// Which pane Now Playing shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum NowPane {
    #[default]
    Lyrics,
    Stage,
    Queue,
    Wall,
    /// What an episode is about, in place of its lyrics: `paneShow` in
    /// `ui_nowplaying.go`.
    Show,
    /// What listeners say of the song or episode: `paneComments` in
    /// `ui_nowplaying.go`.
    Comments,
}

pub fn render(view: &mut AppView, window: &mut Window, cx: &mut Context<AppView>) -> AnyElement {
    let theme = cx.theme().clone();
    // Now Playing is its own room, dark whatever the pages are, as MyGo
    // draws it over the window.
    let mut dark = theme.clone();
    let ink = Hsla::from(Rgba {
        r: 0x0b as f32 / 255.0,
        g: 0x0b as f32 / 255.0,
        b: 0x0d as f32 / 255.0,
        a: 1.0,
    });
    dark.background = ink;
    dark.foreground = white(1.0);
    dark.muted = white(0.10);
    dark.muted_foreground = white(0.6);
    dark.border = white(0.08);
    let snapshot = view.player.snapshot();
    let player = view.player.clone();
    let lang = view.lang;
    let size = window.viewport_size();
    let width = f32::from(size.width);
    let height = f32::from(size.height);
    // The cover and the pane keep together in the middle of a wide window.
    let pad_x = ((width - NP_MAX_WIDTH) / 2.).max(72.);
    let side = (width * 0.36).min(440.);
    let cover = side.min(height - NP_COVER_ROOM).max(120.);
    // The column is as wide as the cover, but wide enough for the controls.
    let side = cover.max(280.);
    let image = snapshot
        .track
        .as_ref()
        .and_then(|track| track.album.image_url.clone())
        .filter(|url| !url.is_empty());

    // Leaving the wall forgets the song it brought into view, so opening it
    // again finds the one playing.
    if view.now_pane != NowPane::Wall {
        view.wall_at = None;
    }

    // An episode shows what it is about in place of its lyrics or the stage,
    // as `normalizePane` in `ui_nowplaying.go` keeps it.
    let episode = snapshot
        .track
        .as_ref()
        .is_some_and(|track| track.show_id.as_deref().is_some_and(|id| !id.is_empty()));
    if episode {
        if matches!(view.now_pane, NowPane::Lyrics | NowPane::Stage) {
            view.now_pane = NowPane::Show;
        } else if view.now_pane == NowPane::Wall {
            view.now_pane = NowPane::Queue;
        }
    } else if view.now_pane == NowPane::Show {
        view.now_pane = view.lyrics_pane_chosen();
    }
    let can_comments = snapshot
        .track
        .as_ref()
        .is_some_and(|track| view.track_can(track, "comments"));
    if view.now_pane == NowPane::Comments && !can_comments {
        view.now_pane = NowPane::Queue;
    }
    // Keep the comments loaded for what plays, as a tab shows their count.
    if let Some(track) = snapshot.track.as_ref() {
        view.comments_for(track, window, cx);
    }
    let comment_count = view.comment_tab_count();

    let body = match view.now_pane {
        NowPane::Stage => stage(view, &snapshot, &player, &dark, lang, width, cx),
        NowPane::Wall => wall(
            view, &snapshot, &player, &dark, lang, width, height, window, cx,
        ),
        NowPane::Lyrics | NowPane::Queue | NowPane::Show | NowPane::Comments => body(
            view, &snapshot, &player, &dark, lang, image, cover, side, pad_x, height, window, cx,
        ),
    };

    let tabs = h_flex()
        .absolute()
        .top(px(TOP_BAR_HEIGHT))
        .left(px(pad_x))
        .right(px(pad_x))
        .h(px(NP_TABS_HEIGHT))
        .gap(px(6.))
        .items_center()
        .opacity(view.np_reveal)
        .child(pane_tabs(episode, can_comments, comment_count, view, cx))
        .when(view.now_pane == NowPane::Stage, |row| {
            row.child(div().flex_1()).child(stage_style_button(view, cx))
        });

    // How long another song's backdrop takes to fade in, as `backdropFade`
    // in `backdrop.go` holds it.
    const BACKDROP_FADE: f32 = 0.7;
    let mut old_backdrop: Option<AnyElement> = None;
    let background = if view.settings.fog_backdrop && snapshot.track.is_some() {
        view.backdrop_key = None;
        view.backdrop_before = None;
        view.backdrop_fade_at = None;
        let image = snapshot
            .track
            .as_ref()
            .and_then(|track| track.album.image_url.clone());
        let (deep, rich, glow) = crate::home::daily_palette(image.as_deref());
        let phase = if snapshot.playing {
            snapshot.position.as_secs_f32()
        } else {
            0.0
        };
        fog_backdrop(deep, rich, glow, phase)
    } else if snapshot.track.is_some() {
        let image = snapshot
            .track
            .as_ref()
            .and_then(|track| track.album.image_url.clone());
        let key = image.clone().unwrap_or_default();
        match &view.backdrop_key {
            Some(prev) if *prev == key => {}
            Some(prev) => {
                view.backdrop_before = Some(prev.clone());
                view.backdrop_fade_at = Some(std::time::Instant::now());
                view.backdrop_key = Some(key);
            }
            None => {
                view.backdrop_key = Some(key);
                view.backdrop_before = None;
                view.backdrop_fade_at = None;
            }
        }
        if let (Some(at), Some(before)) = (view.backdrop_fade_at, view.backdrop_before.clone()) {
            let t = at.elapsed().as_secs_f32() / BACKDROP_FADE;
            if t < 1.0 {
                // Eased out, as the last one fades away.
                let opacity = (1.0 - t).powi(3);
                let old_image = if before.is_empty() {
                    None
                } else {
                    Some(before.as_str())
                };
                old_backdrop = Some(
                    div()
                        .absolute()
                        .top(px(0.))
                        .left(px(0.))
                        .size_full()
                        .opacity(opacity)
                        .child(cover_backdrop(old_image))
                        .into_any_element(),
                );
            } else {
                view.backdrop_fade_at = None;
                view.backdrop_before = None;
            }
        }
        cover_backdrop(image.as_deref())
    } else {
        div()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .bg(ink)
            .into_any_element()
    };

    // It slides up from below the window as it opens and back down as it
    // closes; growing from the cover, it opens out of the cover in the
    // player bar instead; pulled down, it follows the pointer, as
    // `nowPlayingLayer` in `ui_nowplaying.go` has it.
    let t = view.now_t.clamp(0.0, 1.0);
    let reduce = cx.reduce_motion();
    let grow = view.settings.grow_from_cover;
    let (card_ink, bloom) = np_bloom(t, grow, reduce);
    let (left, top, w, h, radius) = if reduce {
        // With Reduce Motion on it fades in place, as `npStill` in
        // `ui_nowplaying.go` keeps it.
        (0., 0., width, height, 0.)
    } else if grow {
        let from_x = crate::SIDEBAR_WIDTH + 16.;
        let from_y = height - (crate::PLAYER_BAR_HEIGHT + 48.) / 2.;
        let from_size = 48.;
        let k = 1.0 - t;
        let pulled = (view.now_pull / 120.).clamp(0.0, 1.0);
        (
            from_x * k,
            from_y * k + view.now_pull,
            width + (from_size - width) * k,
            height + (from_size - height) * k,
            10. * k + 28. * pulled,
        )
    } else {
        (0., (1.0 - t) * height + view.now_pull, width, height, 0.)
    };
    let (inner_left, inner_top) = if grow && !reduce {
        (-left, -top)
    } else {
        (0., 0.)
    };
    div()
        .id("now-playing")
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(w))
        .h(px(h))
        .rounded(px(radius))
        .overflow_hidden()
        .opacity(if reduce { t } else { 1.0 })
        .bg(ink.opacity(card_ink))
        .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
            view.set_np_pointer(*hovered, cx);
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, event: &MouseDownEvent, _, _| {
                if !view.now_playing {
                    return;
                }
                let y = f32::from(event.position.y);
                view.now_pull_start = Some(y);
                view.now_held = false;
                view.now_pull_v = 0.0;
                view.now_pull_last = Some((std::time::Instant::now(), y));
            }),
        )
        .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, cx| {
            if !event.dragging() {
                return;
            }
            let Some(start) = view.now_pull_start else {
                return;
            };
            let y = f32::from(event.position.y);
            let dy = y - start;
            if !view.now_held && dy.abs() < 3.0 {
                return;
            }
            view.now_held = true;
            // Pulled up, it gives less and less.
            view.now_pull = if dy >= 0.0 { dy } else { dy * 0.35 };
            let now = std::time::Instant::now();
            if let Some((at, last_y)) = view.now_pull_last {
                let dt = now.duration_since(at).as_secs_f32();
                if dt > 0.001 {
                    view.now_pull_v = (y - last_y) / dt;
                }
            }
            view.now_pull_last = Some((now, y));
            cx.notify();
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|view, _: &MouseUpEvent, window, cx| {
                let Some(_) = view.now_pull_start.take() else {
                    return;
                };
                let held = view.now_held;
                view.now_held = false;
                if held && view.now_playing {
                    let height = f32::from(window.viewport_size().height);
                    let pull = view.now_pull;
                    let velocity = view.now_pull_v;
                    if pull > height * 0.2 || (pull > 24.0 && velocity > 700.0) {
                        view.now_playing = false;
                    }
                }
                view.now_pull_v = 0.0;
                if held {
                    view.start_now_animation(cx);
                    cx.notify();
                }
            }),
        )
        .child(
            div()
                .absolute()
                .left(px(inner_left))
                .top(px(inner_top))
                .w(px(width))
                .h(px(height))
                .opacity(bloom)
                .child(background)
                .children(old_backdrop),
        )
        .child(
            div()
                .absolute()
                .left(px(inner_left))
                .top(px(inner_top))
                .w(px(width))
                .h(px(height))
                .child(
            v_flex()
                .size_full()
                .child(
                    // The top strip drags the window; the chevron closes the
                    // view, centered over it as MyGo draws it. The window
                    // buttons take the strip's right end rather than float
                    // over it, so a click there is theirs, not the dragging.
                    h_flex()
                        .h(px(TOP_BAR_HEIGHT))
                        .flex_shrink_0()
                        .items_center()
                        .child(
                            // As wide as the buttons on the right, so the
                            // chevron stays over the middle of the window.
                            div()
                                .w(px(46. * 3.))
                                .h_full()
                                .window_control_area(WindowControlArea::Drag),
                        )
                        .child(
                            div()
                                .flex_1()
                                .h_full()
                                .window_control_area(WindowControlArea::Drag),
                        )
                        .child(
                            div()
                                .id("np-close")
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(32.))
                                .rounded_full()
                                .cursor_pointer()
                                .opacity(view.np_reveal)
                                .hover(move |this| this.bg(white(0.12)))
                                .child(
                                    Icon::new(IconName::ChevronDown)
                                        .size(px(22.))
                                        .text_color(white(0.7)),
                                )
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.now_playing = false;
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .flex_1()
                                .h_full()
                                .window_control_area(WindowControlArea::Drag),
                        )
                        .children(crate::app_view::window_controls(window, &dark, cx)),
                )
                .child(body),
                )
                .child(tabs),
            )
        .into_any_element()
}

/// A smooth 0-to-1 ramp between `a` and `b`.
pub(crate) fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    if b <= a {
        return if x >= b { 1.0 } else { 0.0 };
    }
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The card's own ink and its backdrop as Now Playing opens: growing out of
/// the bar's cover, near the bar it is only the cover, the rest gone clear,
/// as `nowPlayingLayer` in `ui_nowplaying.go` has it.
pub(crate) fn np_bloom(t: f32, grow: bool, reduce: bool) -> (f32, f32) {
    if t < 1.0 && grow && !reduce {
        (smoothstep(0.0, 0.35, t), smoothstep(0.05, 0.55, t))
    } else {
        (1.0, 1.0)
    }
}

/// The page proper: the cover and what plays under it on the left, the words
/// or the queue beside it.
#[allow(clippy::too_many_arguments)]
fn body(
    view: &mut AppView,
    snapshot: &Snapshot,
    player: &Player,
    theme: &Theme,
    lang: Language,
    image: Option<String>,
    cover_size: f32,
    side: f32,
    pad_x: f32,
    height: f32,
    window: &mut Window,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let track = snapshot.track.as_ref();
    let title = track
        .map(|track| track.name.clone())
        .unwrap_or_else(|| i18n::tr(lang, "Not Playing").into());
    let credits: AnyElement = match track {
        Some(track) => home::artist_links(
            "np-credits",
            track,
            15.,
            white(0.6),
            white(1.0),
            true,
            view,
            cx,
        ),
        None => div().into_any_element(),
    };
    let position =
        player_bar::shown_position(snapshot.position, snapshot.duration, view.scrub);
    let remaining = snapshot.duration.saturating_sub(position);
    let accent = lighten(theme.primary, 0.35);
    let player_style = view.settings.player_style;
    let cover_offset = view
        .cover_drag
        .map(|drag| drag.offset)
        .or_else(|| view.cover_spring.map(|(offset, _)| offset))
        .unwrap_or_else(|| {
            swipe_offset(view.cover_swipe, cover_size) + view.cover_enter * cover_size
        });
    let status = if snapshot.loading {
        i18n::tr(lang, "Buffering…").to_string()
    } else {
        format!("-{}", crate::clock(remaining.as_millis() as i64))
    };

    let t = if cx.reduce_motion() { 1.0 } else { view.now_t };
    let (title_opacity, title_lift) = rise_at(t, 1.0);
    let (bar_opacity, bar_lift) = rise_at(t, 2.0);
    let (controls_opacity, controls_lift) = rise_at(t, 3.0);
    let (volume_opacity, volume_lift) = rise_at(t, 4.0);
    let column = v_flex()
        .w(px(side))
        .h_full()
        .flex_shrink_0()
        .justify_center()
        .child(drag_cover(
            cover_box(image, cover_size, theme, player_style, snapshot),
            cover_size,
            cover_offset,
            view.cover_shine,
            view.cover_pointer,
            player_style,
            i18n::tr(lang, "Album Cover"),
            cx,
        ))
        .child(
            h_flex()
                .relative()
                .top(px(title_lift))
                .opacity(title_opacity)
                .w_full()
                .mt(px(36.))
                .mb(px(18.))
                .gap(px(8.))
                .items_center()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(4.))
                        .children(
                            (!snapshot.radio.is_empty())
                                .then(|| radio_chip(snapshot, lang, cx)),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(22.))
                                .font_bold()
                                .text_color(white(1.0))
                                .child(title),
                        )
                        .child(credits),
                )
                .children(track.and_then(|track| {
                    home::like_button(
                        "like-now-playing",
                        track,
                        22.,
                        white(0.7),
                        view,
                        theme,
                        cx,
                    )
                }))
                .children(track.map(|track| {
                    crate::song_menu::more_button(
                        "np-menu",
                        track,
                        22.,
                        white(0.7),
                        white(0.12),
                        view,
                        cx,
                    )
                })),
        )
        .child(
            div()
                .relative()
                .top(px(bar_lift))
                .opacity(bar_opacity)
                .child(scrubber(view, snapshot, 16., accent, view.settings.smoke, cx)),
        )
        .child(
            h_flex()
                .relative()
                .top(px(bar_lift))
                .opacity(bar_opacity)
                .w_full()
                .h(px(16.))
                .items_center()
                .child(
                    div()
                        .text_size(px(11.))
                        .font_features(crate::tabular())
                        .text_color(white(0.5))
                        .child(crate::clock(position.as_millis() as i64)),
                )
                .child(div().flex_1())
                .children(
                    is_lossless(snapshot.stream.as_ref()).then(|| quality_badge(lang)),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(white(0.5))
                        .child(status),
                ),
        )
        .child(
            div()
                .relative()
                .top(px(controls_lift))
                .opacity(controls_opacity)
                .w_full()
                .mt(px(14.))
                .mb(px(18.))
                .child(controls(snapshot, player, accent, 28.)),
        )
        .child(
            div()
                .relative()
                .top(px(volume_lift))
                .opacity(volume_opacity)
                .child(volume_row(snapshot, view, cx)),
        );

    let pane = v_flex()
        .relative()
        .top(px(bar_lift))
        .opacity(bar_opacity)
        .flex_1()
        .min_w_0()
        .min_h_0()
        // The pane starts where the cover does as tall as its room, below the
        // tabs, which come and go over it.
        .child(div().h(px(NP_COVER_TOP)).flex_shrink_0())
        .child(match view.now_pane {
            NowPane::Lyrics => lyrics_pane(view, snapshot, lang, height, window, cx),
            NowPane::Show => show_pane(snapshot, lang, view),
            NowPane::Comments => comments_pane(view, theme, lang, cx),
            _ => queue(snapshot, player, lang, view, window, cx),
        });

    h_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .px(px(pad_x))
        .pb(px(44.))
        .gap(px(NP_GAP))
        .items_stretch()
        .child(column)
        .child(pane)
        .into_any_element()
}

/// What letting go of the cover does: go to the next song or the one before,
/// or spring back where it was, as `letSwipeGo` and the cover's drag in
/// `ui_cover.go` decide it.
pub(crate) enum CoverRelease {
    Next,
    Prev,
    Settle,
}

/// What a cover dragged `offset` and let go at `velocity` (pixels a second)
/// does for a cover `size` across, as `ui_cover.go` reads a drag or a flick.
pub(crate) fn cover_release(offset: f32, velocity: f32, size: f32) -> CoverRelease {
    let size = size.max(1.0);
    let flick = velocity.abs() >= size * 2.4;
    if offset <= -size * 0.4 || (flick && velocity < 0.0 && offset <= -size * 0.12) {
        CoverRelease::Next
    } else if offset >= size * 0.4 || (flick && velocity > 0.0 && offset >= size * 0.12) {
        CoverRelease::Prev
    } else {
        CoverRelease::Settle
    }
}

/// How far a swipe of `swipe` pixels moves the cover of `size` across, held
/// back past half its width as `rubber` in `ui_cover.go` holds it.
pub(crate) fn swipe_offset(swipe: f32, size: f32) -> f32 {
    let size = size.max(1.0);
    let edge = size * 0.5;
    if swipe.abs() <= edge {
        swipe
    } else {
        swipe.signum() * (edge + (swipe.abs() - edge) * 0.3)
    }
}

/// What letting a swipe go does, as `letSwipeGo` in `ui_cover.go` decides:
/// a swipe past three tenths of the cover's width changes the song.
pub(crate) fn swipe_release(swipe: f32, size: f32) -> CoverRelease {
    let size = size.max(1.0);
    if swipe <= -size * 0.3 {
        CoverRelease::Next
    } else if swipe >= size * 0.3 {
        CoverRelease::Prev
    } else {
        CoverRelease::Settle
    }
}

/// How far the nth part of Now Playing has faded and lifted into place as
/// it opens, as `npRise` in `ui_nowplaying.go` staggers them: each starts a
/// little after the one before and comes up over four tenths of the way.
pub(crate) fn rise_at(t: f32, n: f32) -> (f32, f32) {
    let t = t.clamp(0.0, 1.0);
    if t >= 1.0 {
        return (1.0, 0.0);
    }
    let from = 0.3 + 0.07 * n;
    let x = ((t - from) / 0.4).clamp(0.0, 1.0);
    let k = x * x * (3.0 - 2.0 * x);
    (k, 24.0 * (1.0 - k))
}

/// One 16 ms step of the fade `reveal` in `ui_nowplaying.go` takes over
/// 200 ms as the pointer enters or leaves Now Playing.
pub(crate) fn reveal_step(value: f32, target: f32, dt: f32) -> f32 {
    let step = dt.clamp(0.0, 0.032) / 0.2;
    if value < target {
        (value + step).min(target)
    } else {
        (value - step).max(target)
    }
}

/// One step of a cover sliding in to rest from a fraction of its width
/// away, under `coverSlide`'s spring, resting exactly once it is all but
/// there.
pub(crate) fn slide_step(value: f32, velocity: f32, dt: f32) -> (f32, f32) {
    let dt = dt.clamp(0.0, 0.032);
    let accel = -220.0 * value - 20.0 * velocity;
    let velocity = velocity + accel * dt;
    let value = value + velocity * dt;
    if value.abs() < 0.002 && velocity.abs() < 0.02 {
        (0.0, 0.0)
    } else {
        (value, velocity)
    }
}

/// One step of a cover springing back to rest, under `coverSwing`'s pull
/// and damping, resting exactly once it is all but there.
pub(crate) fn settle_step(offset: f32, velocity: f32, dt: f32) -> (f32, f32) {
    let dt = dt.clamp(0.0, 0.032);
    let accel = -180.0 * offset - 18.0 * velocity;
    let velocity = velocity + accel * dt;
    let offset = offset + velocity * dt;
    if offset.abs() < 0.5 && velocity.abs() < 8.0 {
        (0.0, 0.0)
    } else {
        (offset, velocity)
    }
}

/// The cover under the pointer: dragged across, it swings as it goes, and
/// flung past two fifths of its width it changes the song, to the left for
/// the next and to the right for the one before, as `npCover` in
/// `ui_cover.go` does.
fn drag_cover(
    inner: AnyElement,
    size: f32,
    offset: f32,
    shine: f32,
    pointer: (f32, f32),
    style: PlayerStyle,
    label: &'static str,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let glare = (shine > 0.01 && style == PlayerStyle::Cover).then(|| {
        // A soft pool of light under the pointer rather than a stack of
        // circles: a radial gradient whose core and gaussian falloff match
        // `glareShader` in `ui_cover.go`.
        let outer = size * (0.16 + 0.225 * 2.4);
        let left = size * pointer.0 - outer;
        let top = size * pointer.1 - outer;
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .rounded(px(16.))
            .overflow_hidden()
            .child(
                img(crate::sprites::glare())
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .size(px(outer * 2.0))
                    .opacity((0.30 * shine).clamp(0.0, 1.0)),
            )
    });
    let entity = cx.entity();
    div()
        .id("np-cover")
        .relative()
        .size(px(size))
        .flex_shrink_0()
        .cursor_pointer()
        .aria_label(label)
        .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
            view.set_cover_hover(*hovered, cx);
        }))
        .on_prepaint(move |bounds, _, cx| {
            entity.update(cx, |view, _| view.cover_origin = Some(bounds.origin));
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                view.cover_spring_gen += 1;
                view.cover_spring = None;
                view.cover_swipe_gen += 1;
                view.cover_swipe = 0.0;
                view.cover_drag = Some(crate::app_view::CoverDrag {
                    start: f32::from(event.position.x),
                    offset: 0.0,
                    velocity: 0.0,
                    last_offset: 0.0,
                    last: std::time::Instant::now(),
                });
                cx.notify();
            }),
        )
        .on_mouse_move(cx.listener(move |view, event: &MouseMoveEvent, _, cx| {
            if !event.dragging() {
                // The glare follows the pointer across the cover, as `gx`
                // and `gy` in `ui_cover.go` do.
                if let Some(origin) = view.cover_origin {
                    let x = (f32::from(event.position.x - origin.x) / size).clamp(0.0, 1.0);
                    let y = (f32::from(event.position.y - origin.y) / size).clamp(0.0, 1.0);
                    if (view.cover_pointer.0 - x).abs() > 0.002
                        || (view.cover_pointer.1 - y).abs() > 0.002
                    {
                        view.cover_pointer = (x, y);
                        cx.notify();
                    }
                }
                return;
            }
            let Some(drag) = view.cover_drag.as_mut() else {
                return;
            };
            let delta = f32::from(event.position.x) - drag.start;
            let limit = size * 1.5;
            let offset = delta.clamp(-limit, limit);
            let now = std::time::Instant::now();
            let dt = now.duration_since(drag.last).as_secs_f32();
            if dt > 0.0005 {
                drag.velocity = (offset - drag.last_offset) / dt;
                drag.last = now;
                drag.last_offset = offset;
            }
            drag.offset = offset;
            if delta <= -size * 0.4 {
                view.cover_drag = None;
                view.player.next();
            } else if delta >= size * 0.4 {
                view.cover_drag = None;
                view.player.prev();
            }
            cx.notify();
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |view, _: &MouseUpEvent, _, cx| {
                let Some(drag) = view.cover_drag.take() else {
                    return;
                };
                match cover_release(drag.offset, drag.velocity, size) {
                    CoverRelease::Next => {
                        view.player.next();
                        view.cover_spring = None;
                        cx.notify();
                    }
                    CoverRelease::Prev => {
                        view.player.prev();
                        view.cover_spring = None;
                        cx.notify();
                    }
                    CoverRelease::Settle => {
                        view.settle_cover(drag.offset, drag.velocity, cx.reduce_motion(), cx);
                    }
                }
            }),
        )
        .on_scroll(cx.listener(move |view, event: &ScrollEvent, _, cx| {
            if view.cover_drag.is_some() {
                return;
            }
            let ScrollDelta::Pixels(delta) = event.delta else {
                return;
            };
            let dx = f32::from(delta.x);
            let dy = f32::from(delta.y);
            if dx == 0.0 || (view.cover_swipe == 0.0 && dx.abs() <= dy.abs()) {
                return;
            }
            let next = view.cover_swipe - dx;
            view.swipe_cover(next, size, cx);
        }))
        .child(
            div()
                .relative()
                .left(px(offset))
                .opacity(1.0 - 0.6 * (offset.abs() / size).min(1.0))
                .child(inner)
                .children(glare),
        )
        .into_any_element()
}

/// The cover, or the same room dark while it loads; or the retro player the
/// settings ask for, as `retroPlayer` in `ui_retro.go` draws it.
fn cover_box(
    image: Option<String>,
    size: f32,
    _theme: &Theme,
    style: PlayerStyle,
    snapshot: &Snapshot,
) -> AnyElement {
    match style {
        PlayerStyle::Cover => match image {
            Some(url) => img(crate::artwork(&url, 600))
                .size(px(size))
                .rounded(px(16.))
                .into_any_element(),
            // While the cover loads, or when there is none: a dark diagonal
            // gradient with a note, as the `missingFn` box in `ui_cover.go`
            // draws it.
            None => div()
                .size(px(size))
                .flex_shrink_0()
                .rounded(px(16.))
                .border(px(1.))
                .border_color(white(0.07))
                .bg(linear_gradient(
                    160.,
                    linear_color_stop(Hsla::from(rgb(0x54545c)), 0.),
                    linear_color_stop(Hsla::from(rgb(0x26262c)), 1.),
                ))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(IconName::Music)
                        .size(px(size * 0.3))
                        .text_color(white(0.32)),
                )
                .into_any_element(),
        },
        PlayerStyle::Vinyl => vinyl_cover(image, size, snapshot),
        PlayerStyle::Cassette => {
            let title = snapshot
                .track
                .as_ref()
                .map(|track| track.name.clone())
                .unwrap_or_default();
            cassette_cover(image, &title, size, snapshot.position)
        }
    }
}

/// A record turning on a turntable, its label the cover: the tonearm lies on
/// it while music plays, at the edge as a song starts and nearing the label
/// as it ends, and rests beside it while paused, as `turntable` in
/// `ui_retro.go` draws it.
fn vinyl_cover(image: Option<String>, size: f32, snapshot: &Snapshot) -> AnyElement {
    let disc = size * 0.84;
    let label = disc * 0.42;
    let spin = (snapshot.position.as_secs_f32() * 200.0) % 360.0;
    let duration = snapshot.duration.as_secs_f32();
    let progress = if duration > 0.0 {
        (snapshot.position.as_secs_f32() / duration).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let art = match image {
        Some(url) => img(crate::artwork(&url, 600))
            .size(px(label))
            .rounded_full()
            .into_any_element(),
        None => div()
            .size(px(label))
            .rounded_full()
            .bg(white(0.18))
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::Music)
                    .size(px(label * 0.4))
                    .text_color(white(0.45)),
            )
            .into_any_element(),
    };
    let grooves = canvas(
        |_, _, _| {},
        move |area, _, window, _| {
            let width = f32::from(area.size.width);
            let height = f32::from(area.size.height);
            let cx = f32::from(area.origin.x) + width / 2.;
            let cy = f32::from(area.origin.y) + height / 2.;
            let r = width.min(height) / 2.;
            for f in [0.52, 0.60, 0.68, 0.76, 0.84, 0.92] {
                stroke_circle(window, cx, cy, r * f, 1.0, white(0.055));
            }
            // The light falling across the record, turning with it.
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
                    window.paint_path(path, white(0.045));
                }
            }
            // A mark on the label, turning with it.
            let angle = (spin + 37.0).to_radians();
            let reach = r * 0.42 * 0.86;
            stroke_line(
                window,
                cx + reach * 0.25 * angle.cos(),
                cy + reach * 0.25 * angle.sin(),
                cx + reach * angle.cos(),
                cy + reach * angle.sin(),
                1.5,
                white(0.22),
            );
        },
    );
    div()
        .relative()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(16.))
        .overflow_hidden()
        .bg(linear_gradient(
            140.,
            linear_color_stop(crate::sidebar::ink(0x28, 0x28, 0x2e, 1.0), 0.),
            linear_color_stop(crate::sidebar::ink(0x0e, 0x0e, 0x11, 1.0), 1.),
        ))
        .border_1()
        .border_color(white(0.08))
        .shadow(vec![BoxShadow::new(px(0.), px(24.), crate::sidebar::ink(0, 0, 0, 0.55))
            .blur_radius(px(48.))
            .spread_radius(px(-10.))])
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .relative()
                .size(px(disc))
                .rounded_full()
                .bg(crate::sidebar::ink(0x09, 0x09, 0x0b, 1.0))
                .border_1()
                .border_color(white(0.10))
                .shadow(vec![BoxShadow::new(px(0.), px(8.), crate::sidebar::ink(0, 0, 0, 0.5))
                    .blur_radius(px(24.))])
                .flex()
                .items_center()
                .justify_center()
                .child(art)
                .child(grooves.absolute().top(px(0.)).left(px(0.)).size_full()),
        )
        .child(tonearm_canvas(snapshot.playing, progress))
        .into_any_element()
}

/// The turntable's tonearm, from its pivot: at rest beside the record while
/// paused, on it while playing, nearing the label as the song ends.
fn tonearm_canvas(playing: bool, progress: f32) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |area, _, window, _| {
            let s = f32::from(area.size.width);
            let ox = f32::from(area.origin.x);
            let oy = f32::from(area.origin.y);
            let pivot = (ox + s * 0.9, oy + s * 0.06);
            let length = s * 0.7;
            let angle = if playing {
                (18.0 + 16.0 * progress).to_radians()
            } else {
                (-15.0f32).to_radians()
            };
            let end = (
                pivot.0 - angle.sin() * length,
                pivot.1 + angle.cos() * length,
            );
            stroke_line(
                window,
                pivot.0,
                pivot.1,
                end.0,
                end.1,
                s * 0.016,
                white(0.55),
            );
            fill_circle(window, end.0, end.1, s * 0.045, white(0.72));
            fill_circle(window, pivot.0, pivot.1, s * 0.055, crate::sidebar::ink(0x2a, 0x2a, 0x30, 1.0));
            stroke_circle(window, pivot.0, pivot.1, s * 0.055, 1.5, white(0.28));
        },
    )
    .absolute()
    .top(px(0.))
    .left(px(0.))
    .size_full()
    .into_any_element()
}

/// A cassette's reels turning, the tape going from one to the other, as
/// `cassette` in `ui_retro.go` draws it.
fn cassette_cover(image: Option<String>, title: &str, size: f32, position: Duration) -> AnyElement {
    let body_w = size * 0.86;
    let body_h = size * 0.56;
    let label_w = body_w * 0.78;
    let label_h = body_h * 0.40;
    let window_w = body_w * 0.56;
    let window_h = body_h * 0.40;
    let spin = (position.as_secs_f32() * 150.0) % 360.0;
    let thumb = label_h * 0.68;
    let art = match image {
        Some(url) => img(crate::artwork(&url, 600))
            .size(px(thumb))
            .rounded(px(3.))
            .into_any_element(),
        None => div()
            .size(px(thumb))
            .rounded(px(3.))
            .bg(white(0.10))
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::Music)
                    .size(px(thumb * 0.5))
                    .text_color(white(0.4)),
            )
            .into_any_element(),
    };
    let reels = canvas(
        |_, _, _| {},
        move |area, _, window, _| {
            let width = f32::from(area.size.width);
            let height = f32::from(area.size.height);
            let ox = f32::from(area.origin.x);
            let oy = f32::from(area.origin.y);
            for (index, fraction) in [0.28f32, 0.72].into_iter().enumerate() {
                let cx = ox + width * fraction;
                let cy = oy + height * 0.5;
                let r = height * 0.36;
                fill_circle(window, cx, cy, r, white(0.07));
                stroke_circle(window, cx, cy, r * 0.52, 1.5, white(0.32));
                let base = (spin + index as f32 * 60.0).to_radians();
                for spoke in 0..3 {
                    let angle = base + spoke as f32 * std::f32::consts::TAU / 3.0;
                    stroke_line(
                        window,
                        cx + r * 0.2 * angle.cos(),
                        cy + r * 0.2 * angle.sin(),
                        cx + r * 0.52 * angle.cos(),
                        cy + r * 0.52 * angle.sin(),
                        1.5,
                        white(0.42),
                    );
                }
                fill_circle(window, cx, cy, r * 0.12, white(0.5));
            }
        },
    );
    div()
        .relative()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(16.))
        .overflow_hidden()
        .bg(linear_gradient(
            160.,
            linear_color_stop(crate::sidebar::ink(0x2a, 0x2a, 0x30, 1.0), 0.),
            linear_color_stop(crate::sidebar::ink(0x12, 0x12, 0x16, 1.0), 1.),
        ))
        .border_1()
        .border_color(white(0.08))
        .shadow(vec![BoxShadow::new(px(0.), px(24.), crate::sidebar::ink(0, 0, 0, 0.55))
            .blur_radius(px(48.))
            .spread_radius(px(-10.))])
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .relative()
                .w(px(body_w))
                .h(px(body_h))
                .rounded(px(10.))
                .bg(linear_gradient(
                    150.,
                    linear_color_stop(crate::sidebar::ink(0x44, 0x40, 0x3e, 1.0), 0.),
                    linear_color_stop(crate::sidebar::ink(0x24, 0x22, 0x23, 1.0), 1.),
                ))
                .border_1()
                .border_color(white(0.14))
                .shadow(vec![BoxShadow::new(px(0.), px(10.), crate::sidebar::ink(0, 0, 0, 0.45))
                    .blur_radius(px(22.))
                    .spread_radius(px(-6.))])
                .child(
                    h_flex()
                        .absolute()
                        .left(px((body_w - label_w) / 2.))
                        .top(px(body_h * 0.08))
                        .w(px(label_w))
                        .h(px(label_h))
                        .px(px(8.))
                        .gap(px(8.))
                        .items_center()
                        .rounded(px(4.))
                        .bg(white(0.07))
                        .border_1()
                        .border_color(white(0.10))
                        .child(art)
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px((body_h * 0.11).clamp(9., 14.)))
                                        .font_bold()
                                        .text_color(white(0.78))
                                        .child(title.to_string()),
                                )
                                .child(
                                    div()
                                        .text_size(px(9.))
                                        .text_color(white(0.35))
                                        .child("A · SP"),
                                ),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .left(px((body_w - window_w) / 2.))
                        .top(px(body_h * 0.56))
                        .w(px(window_w))
                        .h(px(window_h))
                        .rounded(px(8.))
                        .overflow_hidden()
                        .bg(crate::sidebar::ink(0x08, 0x08, 0x0a, 1.0))
                        .border_1()
                        .border_color(white(0.08))
                        .child(reels.absolute().top(px(0.)).left(px(0.)).size_full()),
                ),
        )
        .into_any_element()
}

/// Points around a circle, for paths the canvas paints.
fn circle_points(cx: f32, cy: f32, r: f32, segments: usize) -> Vec<Point<Pixels>> {
    (0..segments)
        .map(|index| {
            let angle = std::f32::consts::TAU * index as f32 / segments as f32;
            point(px(cx + r * angle.cos()), px(cy + r * angle.sin()))
        })
        .collect()
}

/// A stroked circle on a canvas.
pub(crate) fn stroke_circle(window: &mut Window, cx: f32, cy: f32, r: f32, width: f32, color: Hsla) {
    let mut path = PathBuilder::stroke(px(width));
    path.add_polygon(&circle_points(cx, cy, r, 48), true);
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// A filled circle on a canvas.
pub(crate) fn fill_circle(window: &mut Window, cx: f32, cy: f32, r: f32, color: Hsla) {
    let mut path = PathBuilder::fill();
    path.add_polygon(&circle_points(cx, cy, r, 48), true);
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// A stroked line on a canvas.
fn stroke_line(
    window: &mut Window,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    width: f32,
    color: Hsla,
) {
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(point(px(x1), px(y1)));
    path.line_to(point(px(x2), px(y2)));
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// The seek bar alone, as MyGo draws it on Now Playing: no clock beside it,
/// the times under it.
fn scrubber(
    view: &AppView,
    snapshot: &Snapshot,
    height: f32,
    accent: Hsla,
    smoke: bool,
    cx: &mut Context<AppView>,
) -> AnyElement {
    // The played part brightens towards the playhead's color.
    let fill = Hsla {
        a: 0.9,
        ..accent
    };
    player_bar::scrubber_on_dark(
        view,
        snapshot,
        height,
        white(0.18),
        fill,
        player_bar::smoking(smoke, snapshot),
        cx,
    )
    .into_any_element()
}

/// The transport: what plays before and after, and how it repeats.
fn controls(snapshot: &Snapshot, player: &Player, accent: Hsla, size: f32) -> AnyElement {
    let repeat_icon = match snapshot.repeat {
        Repeat::Off => IconName::RepeatOff,
        Repeat::All => IconName::Repeat,
        Repeat::One => IconName::Repeat1,
    };
    let shuffle_player = player.clone();
    let repeat_player = player.clone();
    let play_player = player.clone();
    let prev_player = player.clone();
    let next_player = player.clone();
    let gap = size * 0.5;
    let small = size * 0.62;
    let big = size * 0.85;
    let play_icon = size * 1.25;
    let hover = Hsla::from(Rgba {
        r: 0.5,
        g: 0.5,
        b: 0.5,
        a: 0.14,
    });
    h_flex()
        .w_full()
        .justify_center()
        .gap(px(gap))
        .items_center()
        .child(
            div()
                .id("np-shuffle")
                .flex()
                .items_center()
                .justify_center()
                .size(px(small + 16.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(IconName::Shuffle)
                        .size(px(small))
                        .text_color(if snapshot.shuffle { accent } else { white(0.45) }),
                )
                .on_click(move |_, _, _| shuffle_player.toggle_shuffle()),
        )
        .child(
            div()
                .id("np-prev")
                .flex()
                .items_center()
                .justify_center()
                .size(px(big + 16.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(IconName::SkipBack)
                        .size(px(big))
                        .text_color(white(1.0)),
                )
                .on_click(move |_, _, _| prev_player.prev()),
        )
        .child(
            div()
                .id("np-toggle")
                .flex()
                .items_center()
                .justify_center()
                .size(px(play_icon + 16.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(if snapshot.playing {
                        IconName::Pause
                    } else {
                        IconName::Play
                    })
                    .size(px(play_icon))
                    .text_color(white(1.0)),
                )
                .on_click(move |_, _, _| play_player.toggle_play()),
        )
        .child(
            div()
                .id("np-next")
                .flex()
                .items_center()
                .justify_center()
                .size(px(big + 16.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(IconName::SkipForward)
                        .size(px(big))
                        .text_color(white(1.0)),
                )
                .on_click(move |_, _, _| next_player.next()),
        )
        .child(
            div()
                .id("np-repeat")
                .flex()
                .items_center()
                .justify_center()
                .size(px(small + 16.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(repeat_icon)
                        .size(px(small))
                        .text_color(if snapshot.repeat != Repeat::Off {
                            accent
                        } else {
                            white(0.45)
                        }),
                )
                .on_click(move |_, _, _| repeat_player.cycle_repeat()),
        )
        .into_any_element()
}

/// The volume, centered under the transport: the speaker, which mutes, and a
/// slim slider.
fn volume_row(snapshot: &Snapshot, view: &mut AppView, cx: &mut Context<AppView>) -> AnyElement {
    let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
    let down_bounds = bounds.clone();
    let move_bounds = bounds.clone();
    let paint_bounds = bounds;
    let level = snapshot.volume;
    let mute_icon = if level <= 0.0 {
        IconName::VolumeOff
    } else {
        IconName::Volume2
    };
    let mute_label = crate::i18n::tr(view.lang, "Mute");
    let volume_label = crate::i18n::tr(view.lang, "Volume");
    h_flex()
        .w_full()
        .justify_center()
        .gap(px(4.))
        .items_center()
        .child(
            div()
                .id("np-mute")
                .flex()
                .items_center()
                .justify_center()
                .size(px(16.))
                .cursor_pointer()
                .aria_label(mute_label)
                .child(
                    Icon::new(mute_icon)
                        .size(px(16.))
                        .text_color(white(0.7)),
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    let current = view.player.snapshot().volume;
                    let next = if current > 0.0 {
                        view.muted_from = current;
                        0.0
                    } else {
                        view.muted_from.max(0.5)
                    };
                    view.set_volume(next, cx);
                })),
        )
        .child(
            div()
                .id("np-volume")
                .relative()
                .w(px(180.))
                .h(px(16.))
                .flex()
                .items_center()
                .cursor_pointer()
                .aria_label(volume_label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                        if let Some(area) = down_bounds.get() {
                            view.set_volume(ratio_at(event.position, area), cx);
                        }
                    }),
                )
                .on_mouse_move(cx.listener(move |view, event: &MouseMoveEvent, _, cx| {
                    if event.dragging() {
                        if let Some(area) = move_bounds.get() {
                            view.set_volume(ratio_at(event.position, area), cx);
                        }
                    }
                }))
                .child(
                    div()
                        .w_full()
                        .h(px(4.))
                        .rounded_full()
                        .bg(white(0.18))
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .bg(white(0.7))
                                .w(relative(level)),
                        ),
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
                ),
        )
        .into_any_element()
}

/// Where on a bar a pointer is, 0 to 1.
fn ratio_at(position: Point<Pixels>, area: Bounds<Pixels>) -> f32 {
    let width = f32::from(area.size.width);
    if width <= 0.0 {
        return 0.0;
    }
    ((f32::from(position.x) - f32::from(area.origin.x)) / width).clamp(0.0, 1.0)
}

/// The panes Now Playing has, in MyGo's order, as `npTabs` in
/// `ui_nowplaying.go` lists them: an episode has About and what plays next,
/// a song the words, the stage, what plays next and the wall.
pub(crate) fn panes(episode: bool, comments: bool) -> Vec<(NowPane, &'static str)> {
    let mut tabs = if episode {
        vec![(NowPane::Show, "About"), (NowPane::Queue, "Up Next")]
    } else {
        vec![
            (NowPane::Lyrics, "Lyrics"),
            (NowPane::Stage, "Stage"),
            (NowPane::Queue, "Up Next"),
            (NowPane::Wall, "Wall"),
        ]
    };
    if comments {
        tabs.push((NowPane::Comments, "Comments"));
    }
    tabs
}

/// The tabs over the panes, in the order `panes` gives them, the comments
/// carrying the count of what they hold.
fn pane_tabs(
    episode: bool,
    comments: bool,
    comment_count: i64,
    view: &AppView,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let lang = view.lang;
    let tabs: Vec<(NowPane, String)> = panes(episode, comments)
        .into_iter()
        .map(|(pane, key)| {
            let mut label = view.t(key).to_string();
            if pane == NowPane::Comments && comment_count > 0 {
                label.push(' ');
                label.push_str(&i18n::count_short(lang, comment_count));
            }
            (pane, label)
        })
        .collect();
    let hover = white(0.06);
    h_flex()
        .gap(px(6.))
        .items_center()
        .children(tabs.into_iter().enumerate().map(|(index, (pane, label))| {
            let selected = view.now_pane == pane;
            div()
                .id(("np-tab", index))
                .h(px(NP_TABS_HEIGHT))
                .px(px(14.))
                .flex()
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .when(selected, |tab| tab.bg(white(0.14)))
                .when(!selected, |tab| tab.hover(move |tab| tab.bg(hover)))
                .text_size(px(13.))
                .font_medium()
                .text_color(if selected { white(1.0) } else { white(0.55) })
                .child(label)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.choose_pane(pane, cx);
                }))
                .into_any_element()
        }))
        .into_any_element()
}

/// What an episode is about, in place of a song's lyrics, as `showPane` in
/// `ui_podcast.go` draws it.
fn show_pane(snapshot: &Snapshot, lang: Language, view: &AppView) -> AnyElement {
    let description = snapshot
        .track
        .as_ref()
        .and_then(|track| track.description.as_deref())
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| i18n::tr(lang, "This episode has no description").to_string());
    // `ui.ScrollView().Key(tr.ID).Style(style.Grow(1), style.Padding(4, 12, 48, 0))`.
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(
            v_flex()
                .id("np-show")
                .size_full()
                .pt(px(4.))
                .pr(px(12.))
                .pb(px(48.))
                .track_scroll(&view.show_scroll)
                .overflow_y_scroll()
                .child(
                    div()
                        .text_size(px(15.))
                        .line_height(px(25.5))
                        .text_color(white(0.75))
                        .child(description),
                ),
        )
        .child(
            crate::scrollbar::vertical(
                "np-show-bar",
                &view.show_scroll,
                crate::scrollbar::BarInsets::default(),
            )
            .on_dark(true),
        )
        .into_any_element()
}

/// The comments of what plays: a box to write one where the source takes
/// them, the list loading a page at a time, and its foot, as `commentsPane`
/// and `commentRow` in `ui_comments.go` draw them.
fn comments_pane(
    view: &mut AppView,
    theme: &Theme,
    lang: Language,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let source_index = view.comments.source;
    let source = view.sources.get(source_index);
    let can_post = source.is_some_and(|source| source.can("postComment"));
    let can_like = source.is_some_and(|source| source.can("likeComment"));
    let has_list = !view.comments.list.is_empty();
    let loading = view.comments.loading;
    let loaded = view.comments.loaded;
    let err = view.comments.err.clone();
    let more = view.comments.more;
    let posting = view.comments.posting;
    let mut column = v_flex().flex_1().min_h_0().w_full().pt(px(4.));
    if can_post {
        let draft_empty = view.comment_draft.read(cx).value().trim().is_empty();
        let disabled = draft_empty || posting;
        let input = Input::new(&view.comment_draft)
            .w_full()
            .text_size(px(13.5));
        let send = div()
            .id("comment-post")
            .h(px(32.))
            .px(px(14.))
            .flex_shrink_0()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(white(0.14))
            .text_color(white(1.0))
            .text_size(px(13.))
            .font_semibold()
            .when(disabled, |button| button.opacity(0.5))
            .when(!disabled, |button| {
                button
                    .cursor_pointer()
                    .hover(|button| button.bg(white(0.22)))
                    .on_click(cx.listener(|view, _, _, cx| view.post_comment(cx)))
            })
            .child(i18n::tr(lang, "Post"));
        column = column.child(
            h_flex()
                .w_full()
                .pb(px(8.))
                .pr(px(8.))
                .gap(px(8.))
                .items_center()
                .child(div().flex_1().min_w_0().child(input))
                .child(send),
        );
    }
    if has_list {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as i64)
            .unwrap_or(0);
        let mut rows: Vec<AnyElement> = view
            .comments
            .list
            .iter()
            .map(|comment| comment_row(comment, theme, lang, now_ms, can_like, cx))
            .collect();
        if loading {
            rows.extend(crate::skeleton::comments(2, cx.reduce_motion()));
        } else if !err.is_empty() {
            rows.push(
                h_flex()
                    .h(px(56.))
                    .items_center()
                    .justify_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(white(0.55))
                            .child(err.clone()),
                    )
                    .child(comments_pill(
                        "comments-retry",
                        lang,
                        "Retry",
                        cx,
                        |view, cx| view.load_comments(cx),
                    ))
                    .into_any_element(),
            );
        } else if more {
            rows.push(
                div()
                    .h(px(56.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(comments_pill(
                        "comments-more",
                        lang,
                        "Load more",
                        cx,
                        |view, cx| view.load_comments(cx),
                    ))
                    .into_any_element(),
            );
        } else {
            rows.push(
                div()
                    .h(px(48.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(white(0.35))
                    .child(i18n::tr(lang, "That's all the comments"))
                    .into_any_element(),
            );
        }
        column = column.child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(
                    v_flex()
                        .id("np-comments")
                        .size_full()
                        .gap(px(2.))
                        .pt(px(4.))
                        .pr(px(8.))
                        .pb(px(48.))
                        .track_scroll(&view.comments.scroll)
                        .overflow_y_scroll()
                        .children(rows),
                )
                .child(
                    crate::scrollbar::vertical(
                        "np-comments-bar",
                        &view.comments.scroll,
                        crate::scrollbar::BarInsets::default(),
                    )
                    .on_dark(true),
                ),
        );
    } else if loading || (!loaded && err.is_empty()) {
        column = column.child(
            v_flex()
                .id("np-comments-loading")
                .flex_1()
                .min_h_0()
                .w_full()
                .pt(px(4.))
                .pr(px(8.))
                .pb(px(48.))
                .overflow_y_scrollbar()
                .children(crate::skeleton::comments(6, cx.reduce_motion())),
        );
    } else if !err.is_empty() {
        column = column.child(
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .items_center()
                .justify_center()
                .gap(px(14.))
                .child(
                    div()
                        .text_size(px(15.))
                        .text_color(white(0.5))
                        .child(err.clone()),
                )
                .child(comments_pill(
                    "comments-retry-empty",
                    lang,
                    "Retry",
                    cx,
                    |view, cx| view.load_comments(cx),
                )),
        );
    } else {
        column = column.child(
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .items_center()
                .justify_center()
                .gap(px(14.))
                .child(
                    Icon::new(IconName::MessageCircle)
                        .size(px(40.))
                        .text_color(white(0.3)),
                )
                .child(
                    div()
                        .text_size(px(17.))
                        .font_semibold()
                        .text_color(white(0.45))
                        .child(i18n::tr(lang, "No comments yet")),
                ),
        );
    }
    column.into_any_element()
}

/// A pill button in the comments pane: Retry, or Load more.
fn comments_pill(
    id: &'static str,
    lang: Language,
    label: &'static str,
    cx: &mut Context<AppView>,
    act: fn(&mut AppView, &mut Context<AppView>),
) -> AnyElement {
    div()
        .id(id)
        .h(px(30.))
        .px(px(14.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .bg(white(0.14))
        .text_color(white(1.0))
        .text_size(px(12.5))
        .font_semibold()
        .cursor_pointer()
        .hover(|button| button.bg(white(0.22)))
        .on_click(cx.listener(move |view, _, _, cx| act(view, cx)))
        .child(i18n::tr(lang, label))
        .into_any_element()
}

/// One comment: who wrote it, what, when, and how many liked it, with a thumb
/// to like it too, as `commentRow` in `ui_comments.go` draws it.
fn comment_row(
    comment: &jiyin_core::Comment,
    theme: &Theme,
    lang: Language,
    now_ms: i64,
    can_like: bool,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let avatar = match comment
        .avatar_url
        .as_deref()
        .filter(|url| !url.is_empty())
    {
        Some(url) => img(crate::artwork(url, 96))
            .size(px(34.))
            .flex_shrink_0()
            .rounded_full()
            .into_any_element(),
        None => div()
            .size(px(34.))
            .flex_shrink_0()
            .rounded_full()
            .bg(white(0.1))
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::User)
                    .size(px(16.))
                    .text_color(white(0.45)),
            )
            .into_any_element(),
    };
    let liked_color = lighten(theme.primary, 0.35);
    let fg = if comment.liked {
        liked_color
    } else {
        white(0.42)
    };
    let likes = comment.likes;
    let like: Option<AnyElement> = if !can_like && likes <= 0 {
        None
    } else {
        let id = comment.id.clone();
        let hover = white(0.08);
        Some(
            h_flex()
                .id(SharedString::from(format!("comment-like-{}", comment.id)))
                .gap(px(4.))
                .items_center()
                .px(px(6.))
                .py(px(3.))
                .rounded_full()
                .when(can_like, |button| {
                    button
                        .cursor_pointer()
                        .hover(move |button| button.bg(hover))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.toggle_comment_like(id.clone(), cx);
                        }))
                })
                .when(!can_like, |button| button.opacity(0.6))
                .child(
                    Icon::new(IconName::ThumbsUp)
                        .size(px(13.))
                        .text_color(fg),
                )
                .when(likes > 0, |button| {
                    button.child(
                        div()
                            .text_size(px(12.))
                            .text_color(fg)
                            .child(i18n::count_short(lang, likes)),
                    )
                })
                .into_any_element(),
        )
    };
    h_flex()
        .w_full()
        .p(px(12.))
        .gap(px(12.))
        .items_start()
        .child(avatar)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(6.))
                .child(
                    h_flex()
                        .w_full()
                        .gap(px(8.))
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.))
                                .font_semibold()
                                .text_color(white(0.6))
                                .child(comment.author.clone()),
                        )
                        .children(like),
                )
                .child(
                    div()
                        .w_full()
                        .text_size(px(15.))
                        .line_height(px(23.))
                        .text_color(white(0.92))
                        .child(comment.text.clone()),
                )
                .when(comment.time > 0, |column| {
                    column.child(
                        div()
                            .text_size(px(11.5))
                            .text_color(white(0.38))
                            .child(i18n::ago(lang, comment.time, now_ms)),
                    )
                }),
        )
        .into_any_element()
}

/// Whether a stream is lossless, as `isLossless` in `ui_nowplaying.go` asks:
/// what its source says it is, or a format that has no loss to speak of.
fn is_lossless(stream: Option<&jiyin_core::Stream>) -> bool {
    stream.is_some_and(|stream| {
        stream.quality.as_deref() == Some("lossless")
            || stream.kind == "flac"
            || stream.kind == "wav"
    })
}

/// Marks a lossless stream, as it plays, as `qualityBadge` in
/// `ui_nowplaying.go` draws it.
fn quality_badge(lang: Language) -> AnyElement {
    let gold = Hsla::from(Rgba {
        r: 0xf5 as f32 / 255.0,
        g: 0xd5 as f32 / 255.0,
        b: 0x8a as f32 / 255.0,
        a: 1.0,
    });
    div()
        .px(px(6.))
        .py(px(1.))
        .rounded(px(4.))
        .border_1()
        .border_color(gold.opacity(0.55))
        .text_size(px(9.5))
        .font_weight(FontWeight::EXTRA_BOLD)
        .text_color(gold)
        .child(i18n::tr(lang, "Lossless"))
        .into_any_element()
}

/// The chip over what plays while the radio is on: the station's name, which
/// a click leaves, as `radioChip` in `ui_nowplaying.go` draws it.
fn radio_chip(snapshot: &Snapshot, lang: Language, cx: &mut Context<AppView>) -> AnyElement {
    let label = crate::radio_parts(&snapshot.radio)
        .map(|(_, _, label)| label.to_string())
        .unwrap_or_default();
    let leave = i18n::leave_radio(lang, &label);
    v_flex()
        .w_full()
        .items_start()
        .child(
            h_flex()
                .id("radio-chip")
                .aria_label(leave)
                .mb(px(2.))
                .px(px(8.))
                .py(px(3.))
                .gap(px(5.))
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .text_color(white(0.65))
                .hover(|chip| chip.bg(white(0.12)).text_color(white(0.9)))
                .on_click(cx.listener(|view, _, _, cx| view.exit_radio(cx)))
                .child(Icon::new(IconName::Radio).size(px(12.)))
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(label),
                )
                .child(Icon::new(IconName::X).size(px(11.))),
        )
        .into_any_element()
}

/// The words, all of them, scrolling under the tabs: the line sung lit, the
/// rest dim, a click on one seeking to it.
fn lyrics_pane(
    view: &mut AppView,
    snapshot: &Snapshot,
    lang: Language,
    height: f32,
    window: &Window,
    cx: &mut Context<AppView>,
) -> AnyElement {
    // A quiet part gives the pane to a hot comment, as `quietComment` in
    // `ui_quiet.go` does.
    if let Some(comment) = snapshot.track.as_ref().and_then(|track| {
        view.quiet_comment(
            track,
            snapshot.lyrics.as_ref().map(|lines| lines.as_slice()),
            snapshot.lyrics_loaded,
            snapshot.position,
        )
    }) {
        return v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .pt(px(24.))
            .pr(px(8.))
            .child(quiet_card(&comment, lang, 22., 640., cx))
            .into_any_element();
    }
    // While the lyrics are on their way, the lines stand in as blocks.
    if snapshot.track.is_some() && !snapshot.lyrics_loaded {
        return crate::skeleton::lyrics(cx.reduce_motion());
    }
    let Some(lines) = snapshot.lyrics.clone() else {
        return message(i18n::tr(lang, "Lyrics will show here."));
    };
    if lines.is_empty() {
        return message(i18n::tr(lang, "No lyrics. Enjoy the music."));
    }
    let at = usize::try_from(jiyin_lyrics::index(&lines, snapshot.position)).ok();
    // A new song starts its words over.
    let key = snapshot
        .track
        .as_ref()
        .map(|track| format!("{}\0{}", track.source.clone().unwrap_or_default(), track.id))
        .unwrap_or_default();
    if view.now_lyric_track != key {
        view.now_lyric_track = key;
        view.now_lyric_at = None;
        view.now_lyric_target = None;
        view.now_scroll.set_offset(Point {
            x: px(0.),
            y: px(0.),
        });
    }
    let player = view.player.clone();
    let rows: Vec<AnyElement> = lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            lyric_line(line, index, Some(index) == at, snapshot.position, &player)
        })
        .collect();
    // The lines are the scroll's own children, so it knows where each of
    // them lies, and can bring the one sung down.
    let scroll = v_flex()
        .id("np-lyrics")
        .size_full()
        .gap(px(6.))
        .overflow_y_scroll()
        .track_scroll(&view.now_scroll)
        .pr(px(8.))
        .pb(px(height * 0.5))
        .children(rows);
    // Bring the line sung a third of the way down, once it changed.
    if let Some(at) = at {
        if view.now_lyric_at != Some(at) {
            let bounds = view.now_scroll.bounds();
            if bounds.size.height > px(0.) {
                match view.now_scroll.bounds_for_item(at) {
                    Some(item) => {
                        let base = view.now_scroll.offset();
                        let max = view.now_scroll.max_offset().y;
                        // Both bounds and the item already carry the scroll offset, so their
                        // difference is where the line lies inside the scrolled
                        // content. Pull it up to a third of the way down the pane.
                        let top = item.origin.y - bounds.origin.y;
                        let y = (bounds.size.height * 0.3 - top).max(-max).min(px(0.));
                        if cx.reduce_motion() || !snapshot.playing {
                            view.now_scroll.set_offset(Point { x: base.x, y });
                            view.now_lyric_target = None;
                        } else {
                            view.now_lyric_target = Some(y.as_f32());
                            cx.notify();
                        }
                        view.now_lyric_at = Some(at);
                    }
                    // The lines are not laid out yet: the next frame finds
                    // where the one sung lies.
                    None => cx.defer_in(window, |_, _, cx| cx.notify()),
                }
            }
        }
    } else {
        view.now_lyric_at = None;
        view.now_lyric_target = None;
    }
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(scroll)
        .child(
            crate::scrollbar::vertical(
                "np-lyrics-bar",
                &view.now_scroll,
                crate::scrollbar::BarInsets::default(),
            )
            .on_dark(true),
        )
        .into_any_element()
}

/// One line of the words: sung lit and large, the rest dim, with its
/// translation under it.
fn lyric_line(
    line: &Line,
    index: usize,
    singing: bool,
    position: Duration,
    player: &Player,
) -> AnyElement {
    let seek_player = player.clone();
    let at = line.at;
    // The line being sung lights its words one by one as each is reached, as
    // `lyricsPane` in `ui_nowplaying.go` fills them in steps of a twentieth.
    let text: AnyElement = if singing && !line.words.is_empty() {
        let words: Vec<AnyElement> = line
            .words
            .iter()
            .map(|word| {
                let span = word
                    .end
                    .saturating_sub(word.start)
                    .as_secs_f32()
                    .max(0.05);
                let lit = ((position.as_secs_f64() - word.start.as_secs_f64()) as f32 / span)
                    .clamp(0.0, 1.0);
                let lit = (lit * 20.0).round() / 20.0;
                let alpha = 0.38 + 0.62 * lit;
                div()
                    .text_size(px(30.))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .line_height(px(37.5))
                    .text_color(white(alpha))
                    .child(word.text.clone())
                    .into_any_element()
            })
            .collect();
        h_flex()
            .w_full()
            .flex_wrap()
            .items_start()
            .children(words)
            .into_any_element()
    } else {
        div()
            .w_full()
            .text_size(px(30.))
            .font_weight(FontWeight::EXTRA_BOLD)
            .line_height(px(37.5))
            .text_color(if singing { white(1.0) } else { white(0.28) })
            .child(line.text.clone())
            .into_any_element()
    };
    v_flex()
        .id(("np-lyric", index))
        .w_full()
        .px(px(12.))
        .py(px(10.))
        .gap(px(6.))
        .rounded(px(12.))
        .cursor_pointer()
        .hover(move |line| line.bg(white(0.06)))
        .child(text)
        .children((!line.translation.is_empty()).then(|| {
            div()
                .w_full()
                .text_size(px(17.))
                .font_medium()
                .text_color(white(0.7))
                .child(line.translation.clone())
        }))
        .on_click(move |_, _, _| seek_player.seek(at))
        .into_any_element()
}

/// What Now Playing says with no words to show.
fn message(text: &'static str) -> AnyElement {
    v_flex()
        .flex_1()
        .w_full()
        .items_center()
        .justify_center()
        .child(
            div()
                .text_size(px(24.))
                .font_bold()
                .text_color(white(0.4))
                .child(text.to_string()),
        )
        .into_any_element()
}

/// The stage: the words over the whole pane, a line at a time as MyGo shows
/// them, the translation and the line coming next along the foot, and the
/// slim bar under them. A quiet part gives the words' place to a hot comment.
fn stage(
    view: &mut AppView,
    snapshot: &Snapshot,
    player: &Player,
    theme: &Theme,
    lang: Language,
    width: f32,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let style = view.settings.stage_style;
    let sparks = view.settings.stage_sparks;
    let accent = lighten(theme.primary, 0.3);
    let quiet = snapshot.track.as_ref().and_then(|track| {
        view.quiet_comment(
            track,
            snapshot.lyrics.as_ref().map(|lines| lines.as_slice()),
            snapshot.lyrics_loaded,
            snapshot.position,
        )
    });
    let words = match quiet {
        Some(comment) => {
            let size = (width * 0.045).clamp(36., 64.);
            let text = (size * 0.55).clamp(24., 34.);
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .items_center()
                .justify_center()
                .px(px(48.))
                .child(quiet_card(&comment, lang, text, (width * 0.6).min(760.), cx))
        }
        None => stage_words(snapshot, lang, width, style, sparks, accent, cx.reduce_motion()),
    };
    v_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(words)
        .child(stage_bar(view, snapshot, player, theme, cx))
        .into_any_element()
}

/// A song's hot comment in a quiet part, as `quietCard` in `ui_quiet.go`
/// draws it: what it says, who said it and how liked it was; a click shows
/// the pane of comments.
fn quiet_card(
    comment: &jiyin_core::Comment,
    lang: Language,
    text_size: f32,
    max_width: f32,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let avatar = match comment
        .avatar_url
        .as_deref()
        .filter(|url| !url.is_empty())
    {
        Some(url) => img(crate::artwork(url, 96))
            .size(px(22.))
            .flex_shrink_0()
            .rounded_full()
            .into_any_element(),
        None => div()
            .size(px(22.))
            .flex_shrink_0()
            .rounded_full()
            .bg(white(0.14))
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::User)
                    .size(px(11.))
                    .text_color(white(0.55)),
            )
            .into_any_element(),
    };
    let line_height = (text_size * 1.45).round();
    v_flex()
        .id("quiet-comment")
        .w_full()
        .max_w(px(max_width))
        .p(px(14.))
        .gap(px(12.))
        .rounded(px(16.))
        .cursor_pointer()
        .hover(|card| card.bg(white(0.06)))
        .on_click(cx.listener(|view, _, _, cx| {
            view.now_pane = NowPane::Comments;
            cx.notify();
        }))
        .child(
            h_flex()
                .gap(px(7.))
                .items_center()
                .child(
                    Icon::new(IconName::MessageCircle)
                        .size(px(14.))
                        .text_color(white(0.5)),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_bold()
                        .text_color(white(0.5))
                        .child(i18n::tr(lang, "Top Comment")),
                ),
        )
        .child(
            div()
                .w_full()
                .text_size(px(text_size))
                .font_semibold()
                .line_height(px(line_height))
                .text_color(white(0.95))
                .child(comment.text.clone()),
        )
        .child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(avatar)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.))
                        .text_color(white(0.62))
                        .child(comment.author.clone()),
                )
                .when(comment.likes > 0, |row| {
                    row.child(
                        h_flex()
                            .gap(px(4.))
                            .items_center()
                            .child(
                                Icon::new(IconName::ThumbsUp)
                                    .size(px(13.))
                                    .text_color(white(0.45)),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(white(0.48))
                                    .child(i18n::count_short(lang, comment.likes)),
                            ),
                    )
                }),
        )
        .into_any_element()
}

/// The line sung, or the dots through a break, with the translation and the
/// line coming next along the foot.
fn stage_words(
    snapshot: &Snapshot,
    lang: Language,
    width: f32,
    style: StageStyle,
    sparks: bool,
    accent: Hsla,
    motion: bool,
) -> Div {
    let area = v_flex().flex_1().min_h_0().w_full();
    // While the lyrics are on their way, blocks stand in for the words.
    if snapshot.track.is_some() && !snapshot.lyrics_loaded {
        let font = (width * 0.045).clamp(36., 64.);
        return area
            .items_center()
            .justify_center()
            .child(crate::skeleton::stage_skeleton(font, width, motion));
    }
    let lines = snapshot.lyrics.as_ref().filter(|lines| !lines.is_empty());
    let Some(lines) = lines else {
        let loaded = snapshot.lyrics_loaded;
        return area.items_center().justify_center().child(
            div()
                .text_size(px(if loaded { 28. } else { 18. }))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(white(0.4))
                .child(if loaded {
                    i18n::tr(lang, "No lyrics. Enjoy the music.")
                } else {
                    i18n::tr(lang, "Lyrics will show here.")
                }),
        );
    };
    let position = snapshot.position;
    let current = usize::try_from(jiyin_lyrics::index(lines, position)).ok();
    let size = (width * 0.045).clamp(36., 64.);
    let breaking = match current {
        None => true,
        Some(index) => {
            index + 1 < lines.len()
                && position > lines[index].end + Duration::from_secs(1)
                && lines[index + 1].at.saturating_sub(lines[index].end)
                    > Duration::from_secs(4)
        }
    };
    let mut stage_box = v_flex().relative().flex_1().min_h_0().w_full();
    if let Some(index) = current {
        // The line before goes as the new one comes, over the first 0.4s of
        // the line, as `prevShown` in `ui_stage.go` keeps it.
        if index > 0 {
            let since = position
                .saturating_sub(lines[index].at)
                .as_secs_f32();
            if since < 0.4 {
                let fade = 1.0 - ease_out_cubic(since / 0.4);
                stage_box = stage_box.child(stage_layer(
                    &lines[index - 1],
                    style,
                    size,
                    position,
                    fade,
                    sparks,
                    accent,
                    true,
                ));
            }
        }
    }
    let main: AnyElement = if breaking {
        let (from, to) = match current {
            None => (Duration::ZERO, lines[0].at),
            Some(index) => (lines[index].end, lines[index + 1].at),
        };
        interlude(position, from, to).into_any_element()
    } else {
        stage_layer(
            &lines[current.unwrap()],
            style,
            size,
            position,
            1.0,
            sparks,
            accent,
            false,
        )
        .into_any_element()
    };
    stage_box = stage_box.child(main);
    let main = stage_box.into_any_element();
    let mut foot: Vec<AnyElement> = Vec::new();
    if let Some(index) = current {
        let line = &lines[index];
        if !line.translation.is_empty() {
            foot.push(
                div()
                    .truncate()
                    .text_size(px(18.))
                    .font_semibold()
                    .text_color(white(0.72))
                    .child(line.translation.clone())
                    .into_any_element(),
            );
        }
        if let Some(next) = lines.get(index + 1) {
            foot.push(
                div()
                    .truncate()
                    .text_size(px(14.))
                    .text_color(white(0.32))
                    .child(next.text.clone())
                    .into_any_element(),
            );
        }
    }
    area.child(main).when(!foot.is_empty(), |area| {
        area.child(
            v_flex()
                .w_full()
                .flex_shrink_0()
                .items_center()
                .gap(px(8.))
                .pb(px(24.))
                .children(foot),
        )
    })
}

/// The stage's style button: the name of the style showing, and the menu of
/// the others, as `stageStyleButton` in `ui_stage_styles.go` draws it.
fn stage_style_button(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let lang = view.lang;
    let active = view.settings.stage_style;
    let sparks = view.settings.stage_sparks;
    let current = i18n::tr(lang, active.name());
    let label = i18n::tr(lang, "Stage Style");
    let entity = cx.entity().downgrade();
    let menu = move |mut menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
        for style in StageStyle::ALL {
            let handle = entity.clone();
            menu = menu.item(
                PopupMenuItem::new(i18n::tr(lang, style.name()))
                    .checked(style == active)
                    .on_click(move |_, _, cx| {
                        let _ = handle.update(cx, |view, cx| {
                            if view.settings.stage_style != style {
                                view.settings.stage_style = style;
                                view.settings.save();
                                cx.notify();
                            }
                        });
                    }),
            );
        }
        // Whether the words throw sparks as they are sung, as the menu in
        // `stageStyleButton` in `ui_stage_styles.go` offers.
        let handle = entity.clone();
        menu = menu.separator().item(
            PopupMenuItem::new(i18n::tr(lang, "Sparks"))
                .checked(sparks)
                .on_click(move |_, _, cx| {
                    let _ = handle.update(cx, |view, cx| {
                        view.settings.stage_sparks = !view.settings.stage_sparks;
                        view.settings.save();
                        cx.notify();
                    });
                }),
        );
        menu
    };
    Button::new("stage-style")
        .custom(
            ButtonCustomVariant::new(cx)
                .foreground(white(0.55))
                .hover(white(0.06))
                .active(white(0.06)),
        )
        .rounded_full()
        .label(current)
        .icon(Icon::new(IconName::ChevronDown).size(px(12.)))
        .tooltip(label)
        .accessibility_label(label)
        .dropdown_menu_with_anchor(Anchor::TopRight, menu)
        .into_any_element()
}

/// The units a line breaks into on the stage, as `stageUnits` splits a line:
/// its timed words, or, for a line with none, its words or a run of Chinese
/// or Japanese in pieces of about four characters.
fn stage_units(line: &Line) -> Vec<String> {
    if !line.words.is_empty() {
        return line.words.iter().map(|word| word.text.clone()).collect();
    }
    let text = line.text.trim();
    if text.is_empty() {
        return Vec::new();
    }
    if text.contains(char::is_whitespace) {
        return text
            .split_whitespace()
            .map(|word| {
                let lead = word.chars().next();
                match lead {
                    Some(c) if c.is_ascii_alphanumeric() => format!("{word} "),
                    _ => word.to_string(),
                }
            })
            .collect();
    }
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= 6 {
        return vec![text.to_string()];
    }
    let pieces = (chars.len() + 3) / 4;
    let each = (chars.len() + pieces - 1) / pieces;
    chars
        .chunks(each)
        .map(|chunk| chunk.iter().collect())
        .collect()
}

/// The timed words of a line, owned so a canvas closure can carry them.
#[derive(Clone)]
struct StageWord {
    text: String,
    start: Duration,
    end: Duration,
}

#[derive(Clone)]
struct StageLine {
    at: Duration,
    end: Duration,
    words: Vec<StageWord>,
}

fn stage_line_data(line: &Line) -> StageLine {
    let words: Vec<StageWord> = if !line.words.is_empty() {
        line.words
            .iter()
            .map(|word| StageWord {
                text: word.text.clone(),
                start: word.start,
                end: word.end,
            })
            .collect()
    } else {
        let units = stage_units(line);
        let count = units.len().max(1);
        let span = line.end.saturating_sub(line.at);
        units
            .into_iter()
            .enumerate()
            .map(|(index, text)| {
                let start = line.at + span.mul_f32(index as f32 / count as f32);
                let end = line.at + span.mul_f32((index + 1) as f32 / count as f32);
                StageWord { text, start, end }
            })
            .collect()
    };
    StageLine {
        at: line.at,
        end: line.end,
        words,
    }
}

/// Where the stage canvas is, how large and where playback is.
#[derive(Clone, Copy)]
struct StageArea {
    ox: f32,
    oy: f32,
    width: f32,
    height: f32,
    size: f32,
    position: Duration,
    fade: f32,
    sparks: bool,
    accent: Hsla,
}

fn stage_layer(
    line: &Line,
    style: StageStyle,
    size: f32,
    position: Duration,
    fade: f32,
    sparks: bool,
    accent: Hsla,
    behind: bool,
) -> Div {
    let data = stage_line_data(line);
    let drawing = canvas(
        |_, _, _| {},
        move |area, _, window, cx| {
            let stage = StageArea {
                ox: f32::from(area.origin.x),
                oy: f32::from(area.origin.y),
                width: f32::from(area.size.width),
                height: f32::from(area.size.height),
                size,
                position,
                fade,
                sparks,
                accent,
            };
            match style {
                StageStyle::Flow => paint_flow(&stage, &data, window, cx),
                StageStyle::Steps => paint_steps(&stage, &data, window, cx),
                StageStyle::Tilt => paint_tilt(&stage, &data, window, cx),
            }
        },
    )
    .absolute()
    .top(px(0.))
    .left(px(0.))
    .size_full();
    let holder = div().relative().child(drawing);
    if behind {
        holder
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
    } else {
        holder.flex_1().min_h_0().w_full()
    }
}

/// A small number from 0 to 1, as `lineRandom` in `ui_stage.go` takes it.
fn line_random(seed: f64, offset: f64) -> f32 {
    let x = (seed + offset).sin() * 10000.0;
    (x - x.floor()) as f32
}

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn lerp_f(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = clamp01(t);
    1.0 - (1.0 - t).powi(3)
}

fn spring_step(t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    let e = (-10.0 * t).exp();
    1.0 - e * ((10.0 * t).cos() + (10.0 * t).sin())
}

fn font_of(weight: FontWeight, italic: bool) -> Font {
    let mut font = Font::default();
    font.weight = weight;
    if italic {
        font.style = FontStyle::Italic;
    }
    font
}

fn shape_text(
    text: &str,
    size: f32,
    weight: FontWeight,
    italic: bool,
    color: Hsla,
    window: &Window,
) -> ShapedLine {
    let run = TextRun {
        len: text.len(),
        font: font_of(weight, italic),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(text.to_string().into(), px(size), &[run], None)
}

/// Rasterizing stage glyphs at a larger size and drawing them back down
    /// through the same transform keeps words crisp at their biggest, gliding
    /// poses instead of blurring when a word swells up on screen. One ratio is
    /// used for every pass so layout and glow agree.
    const STAGE_SUPERSAMPLE: f32 = 1.75;

    fn measure_text(text: &str, size: f32, weight: FontWeight, italic: bool, window: &Window) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let key = (text.to_string(), size.to_bits(), format!("{weight:?}"), italic);
        let cached = STAGE_MEASURE.with(|cache| cache.borrow().get(&key).copied());
        if let Some(width) = cached {
            return width;
        }
        let width = f32::from(
            shape_text(text, size, weight, italic, white(1.0), window)
                .width(),
        );
        STAGE_MEASURE.with(|cache| {
            let mut cache = cache.borrow_mut();
            // The stage draws a handful of lines: keep the cache small and
            // drop it whole rather than let old songs pile up in it.
            if cache.len() > 4096 {
                cache.clear();
            }
            cache.insert(key, width);
        });
        width
    }

    thread_local! {
        static STAGE_MEASURE: std::cell::RefCell<std::collections::HashMap<(String, u32, String, bool), f32>> =
            std::cell::RefCell::new(std::collections::HashMap::new());
    }

    /// Lets go of everything the stage made for itself — the measured word
    /// widths and every cached layer — as the listener leaves the stage or
    /// minimizes the window. They are made again when the stage shows.
    pub(crate) fn release_stage_resources() {
        STAGE_MEASURE.with(|cache| {
            let mut cache = cache.borrow_mut();
            if !cache.is_empty() {
                cache.clear();
                cache.shrink_to_fit();
            }
        });
    }

fn scaled_point(x: f32, y: f32) -> Point<ScaledPixels> {
    Point {
        x: ScaledPixels(x),
        y: ScaledPixels(y),
    }
}

/// A transform that turns or scales about `origin` and puts it at `target`,
/// in the window's scaled pixels.
fn matrix_about(
    origin: (f32, f32),
    target: (f32, f32),
    rotate_deg: f32,
    scale: f32,
    sf: f32,
) -> TransformationMatrix {
    let angle = rotate_deg.to_radians();
    let (sin, cos) = (angle.sin(), angle.cos());
    let ox = origin.0 * sf;
    let oy = origin.1 * sf;
    let tx = target.0 * sf - (cos * scale * ox - sin * scale * oy);
    let ty = target.1 * sf - (sin * scale * ox + cos * scale * oy);
    TransformationMatrix {
        rotation_scale: [[cos * scale, -sin * scale], [sin * scale, cos * scale]],
        translation: [tx, ty],
    }
}

/// How long a word's sparks fly after it is sung, as `sparkTime` in
/// `ui_stage_styles.go` keeps it.
const SPARK_TIME: f32 = 0.6;

fn paint_shaped(
    line: &ShapedLine,
    x: f32,
    y: f32,
    line_height: f32,
    matrix: Option<TransformationMatrix>,
    window: &mut Window,
    cx: &mut App,
) {
    match matrix {
        Some(matrix) => {
            let _ = line.paint_transformed(
                point(px(x), px(y)),
                px(line_height),
                TextAlign::Left,
                None,
                matrix,
                window,
                cx,
            );
        }
        None => {
            let _ = line.paint(
                point(px(x), px(y)),
                px(line_height),
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
    }
}

/// Sparks thrown off a word as it lands, as `stageSparks` in
/// `ui_stage_styles.go` draws them.
#[allow(clippy::too_many_arguments)]
fn paint_sparks(
    center_x: f32,
    center_y: f32,
    word_w: f32,
    word_h: f32,
    since: f32,
    last: bool,
    seed: f64,
    accent: Hsla,
    window: &mut Window,
) {
    if since < 0.0 || since >= SPARK_TIME {
        return;
    }
    let t = since / SPARK_TIME;
    let rays = if last { 16 } else { 9 };
    let reach = word_w.max(word_h) * 0.75 * if last { 1.6 } else { 1.0 };
    let out = 1.0 - (1.0 - t).powi(3);
    let fade = (1.0 - t).powi(2);
    let color = lighten(accent, 0.6 * (1.0 - t)).opacity(0.9 * fade);
    let line_w = 0.8 + 1.6 * (1.0 - t);
    for ray in 0..rays {
        let angle = std::f32::consts::TAU
            * (ray as f32 + line_random(seed, ray as f64) * 0.7)
            / rays as f32;
        let (dx, dy) = (angle.cos(), angle.sin());
        let edge = word_w / 2.0 * 0.7 * dx.abs() + word_h / 2.0 * 0.7 * dy.abs();
        let head = edge + reach * (0.55 + 0.45 * line_random(seed, ray as f64 + 50.0)) * out;
        let tail = edge.max(head - reach * 0.3 * (1.0 - t));
        let mut path = PathBuilder::stroke(px(line_w));
        path.move_to(point(
            px(center_x + dx * tail),
            px(center_y + dy * tail),
        ));
        path.line_to(point(
            px(center_x + dx * head),
            px(center_y + dy * head),
        ));
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }
}

/// Where a word of the stage sits and leans, as `wordShape` in
/// `ui_stage.go` has it.
#[derive(Clone, Copy)]
struct FlowShape {
    x: f32,
    y: f32,
    rotate: f32,
    scale: f32,
    drift: f32,
    margin: f32,
    last: bool,
}

fn space_words(shapes: &mut [FlowShape], widths: &[f32], gap: f32) {
    for i in 0..shapes.len() {
        let grow = widths[i] * (shapes[i].scale * 1.4 - 1.0) / 2.0;
        let mut next = 0.0;
        let mut toward = 0.0;
        if i + 1 < shapes.len() {
            next = widths[i + 1] * (shapes[i + 1].scale * 1.4 - 1.0) / 2.0;
            toward = shapes[i].x - shapes[i + 1].x;
        }
        shapes[i].margin = (2.0 * gap).max(grow + next + toward + gap);
    }
}

fn flow_shapes(line: &StageLine, f: f32, widths: &[f32]) -> Vec<FlowShape> {
    let seed = line.at.as_millis() as f64;
    let mut shapes: Vec<FlowShape> = (0..line.words.len())
        .map(|i| {
            let ws = seed + i as f64;
            FlowShape {
                x: (line_random(ws, 1.0) - 0.5) * 36.0,
                y: (line_random(ws, 2.0) - 0.5) * 36.0,
                rotate: (line_random(ws, 3.0) - 0.5) * 10.0,
                scale: 1.1 + line_random(ws, 4.0) * 0.2,
                drift: (line_random(ws, 5.0) - 0.5) * 10.0,
                margin: 0.0,
                last: false,
            }
        })
        .collect();
    space_words(&mut shapes, widths, f * 0.08);
    if let Some(last) = shapes.last_mut() {
        last.last = true;
    }
    shapes
}

struct WordPose {
    x: f32,
    y: f32,
    scale: f32,
    rotate: f32,
    opacity: f32,
    alpha: f32,
    glow: f32,
    since: f32,
}

/// How a word looks at `pos`, as `evalStageWord` in `ui_stage.go` works it
/// out: waiting small and off to a side, springing to its place and filling
/// with light as it is sung, then settling, dimming and drifting.
fn eval_word(word: &StageWord, shape: &FlowShape, pos: Duration) -> WordPose {
    let lookahead = Duration::from_millis(80);
    let start = word.start.saturating_sub(lookahead);
    let end = word.end.max(word.start + Duration::from_millis(150));
    let since = (pos.as_secs_f64() - start.as_secs_f64()) as f32;
    let after = (pos.as_secs_f64() - end.as_secs_f64()) as f32;
    let singing = (end.saturating_sub(word.start).as_secs_f32()).max(0.08);
    let mut x = shape.x + shape.y.sin() * 100.0;
    let mut y = shape.y + shape.x.cos() * 50.0;
    let mut scale = 0.5;
    let mut rotate = shape.rotate + 20.0;
    let mut opacity = 0.0;
    let mut alpha = 0.5;
    let mut glow = 0.0;
    if since > 0.0 {
        let e = spring_step(since);
        x = lerp_f(x, shape.x, e);
        y = lerp_f(y, shape.y, e);
        scale = lerp_f(0.5, shape.scale * 1.4, e);
        rotate = lerp_f(shape.rotate + 20.0, shape.rotate, e);
        opacity = clamp01(since / 0.1);
        alpha = lerp_f(0.5, 1.0, clamp01(since / singing));
        glow = clamp01(since / (0.3 * singing).max(0.08));
    }
    if after > 0.0 {
        let q = ease_out_cubic(after / 0.5);
        scale = lerp_f(shape.scale * 1.4, shape.scale, q);
        opacity = lerp_f(1.0, 0.82, q);
        rotate = shape.rotate + shape.drift * clamp01(after / 5.0);
        alpha = lerp_f(1.0, 0.5, ease_out_cubic(after / 0.8));
        glow = 1.0 - clamp01(after / 0.9);
    }
    WordPose {
        x,
        y,
        scale,
        rotate,
        opacity,
        alpha,
        glow,
        since,
    }
}

/// One line in the stage's Flow style, as `stageLine` and `stageWord` in
/// `ui_stage.go` draw it.
fn paint_flow(stage: &StageArea, line: &StageLine, window: &mut Window, cx: &mut App) {
    if line.words.is_empty() || stage.size <= 0.0 {
        return;
    }
    let f = stage.size;
    let weight = FontWeight::EXTRA_BOLD;
    let sf = window.scale_factor();
    let widths: Vec<f32> = line
        .words
        .iter()
        .map(|word| measure_text(&word.text, f, weight, false, window))
        .collect();
    let shapes = flow_shapes(line, f, &widths);
    let avail = stage.width * 0.8;
    let pad = stage.width * 0.1;
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut row: Vec<usize> = Vec::new();
    let mut row_width = 0.0f32;
    for i in 0..line.words.len() {
        let item = widths[i] + shapes[i].margin;
        if !row.is_empty() && row_width + item > avail && row_width > 0.0 {
            rows.push(std::mem::take(&mut row));
            row_width = 0.0;
        }
        row.push(i);
        row_width += item;
    }
    if !row.is_empty() {
        rows.push(row);
    }
    let row_h = f * 1.2;
    let total_h = rows.len() as f32 * row_h;
    let seed = line.at.as_millis() as i64;
    let justify = ((seed % 3) + 3) % 3;
    let lift = [-0.14f32, 0.0, 0.12][(((seed * 2) % 3 + 3) % 3) as usize];
    let start_y = stage.oy + (stage.height - total_h) / 2.0 + lift * stage.height;
    for (ri, indices) in rows.iter().enumerate() {
        let row_w: f32 = indices
            .iter()
            .map(|&i| widths[i] + shapes[i].margin)
            .sum();
        let row_x = match justify {
            0 => stage.ox + pad,
            1 => stage.ox + (stage.width - row_w) / 2.0,
            _ => stage.ox + stage.width - pad - row_w,
        };
        let top = start_y + ri as f32 * row_h;
        let mut cursor = row_x;
        for &i in indices {
            let word = &line.words[i];
            let shape = &shapes[i];
            let bx = cursor;
            cursor += widths[i] + shape.margin;
            let pose = eval_word(word, shape, stage.position);
            let opacity = pose.opacity * stage.fade;
            let w = widths[i];
            let center_x = bx + w / 2.0;
            let center_y = top + row_h / 2.0;
            if opacity > 0.002 {
                let q = STAGE_SUPERSAMPLE;
                // The word again in the accent, blurred around it as its glow.
                if pose.glow > 0.01 {
                    let glow_color = stage
                        .accent
                        .opacity((0.50 * pose.glow * opacity).clamp(0.0, 1.0));
                    let glow_line = shape_text(&word.text, f * q, weight, false, glow_color, window);
                    let matrix = matrix_about(
                        (center_x, center_y),
                        (center_x + pose.x, center_y + pose.y),
                        pose.rotate,
                        pose.scale / q,
                        sf,
                    );
                    let radius = f * 0.09;
                    for (dx, dy) in [
                        (-radius, 0.0),
                        (-radius * 0.707, -radius * 0.707),
                        (0.0, -radius),
                        (radius * 0.707, -radius * 0.707),
                        (radius, 0.0),
                        (radius * 0.707, radius * 0.707),
                        (0.0, radius),
                        (-radius * 0.707, radius * 0.707),
                    ] {
                        let halo = TransformationMatrix::unit()
                            .translate(scaled_point(dx * sf, dy * sf))
                            .compose(matrix);
                        // A finer ring has twice the samples; each one is
                        // lighter so the bloom keeps its strength.
                        paint_shaped(
                            &glow_line,
                            bx - w * (q - 1.0) / 2.0,
                            top - row_h * (q - 1.0) / 2.0,
                            row_h * q,
                            Some(halo),
                            window,
                            cx,
                        );
                    }
                }
                let alpha = (pose.alpha * opacity).clamp(0.0, 1.0);
                let body = shape_text(&word.text, f * q, weight, false, white(alpha), window);
                let matrix = matrix_about(
                    (center_x, center_y),
                    (center_x + pose.x, center_y + pose.y),
                    pose.rotate,
                    pose.scale / q,
                    sf,
                );
                paint_shaped(
                    &body,
                    bx - w * (q - 1.0) / 2.0,
                    top - row_h * (q - 1.0) / 2.0,
                    row_h * q,
                    Some(matrix),
                    window,
                    cx,
                );
            }
            if stage.sparks {
                paint_sparks(
                    center_x + pose.x,
                    center_y + pose.y,
                    w * pose.scale,
                    row_h * pose.scale,
                    pose.since,
                    shape.last,
                    word.start.as_millis() as f64,
                    stage.accent,
                    window,
                );
            }
        }
    }
}

/// Whether a character breaks a line on the stage: a space or punctuation.
fn is_mark(c: char) -> bool {
    c.is_whitespace()
        || c.is_ascii_punctuation()
        || matches!(
            c,
            '，' | '。'
                | '！'
                | '？'
                | '：'
                | '；'
                | '、'
                | '…'
                | '—'
                | '“'
                | '”'
                | '‘'
                | '’'
                | '（'
                | '）'
                | '《'
                | '》'
                | '·'
                | '「'
                | '」'
                | '『'
                | '』'
                | '〜'
                | '～'
                | '．'
        )
}

fn all_marks(text: &str) -> bool {
    !text.is_empty() && text.chars().all(is_mark)
}

/// The units a line breaks between on Steps and Tilt, as `stageUnits` in
/// `ui_stage_styles.go` splits it, as spans of words.
fn stage_unit_spans(words: &[StageWord]) -> Vec<(usize, usize)> {
    let mut units: Vec<(usize, usize)> = Vec::new();
    let mut from = 0usize;
    let mut push_phrase = |units: &mut Vec<(usize, usize)>, from: usize, to: usize| {
        let len = to - from;
        let mut n = (len + 3) / 4;
        if len <= 6 {
            n = 1;
        }
        for k in 0..n {
            units.push((
                from + len * k / n,
                from + len * (k + 1) / n,
            ));
        }
    };
    for (i, word) in words.iter().enumerate() {
        if i == from && !units.is_empty() && all_marks(&word.text) {
            if let Some(last) = units.last_mut() {
                last.1 = i + 1;
            }
            from = i + 1;
            continue;
        }
        let last = word.text.chars().last();
        let closes = i + 1 == words.len()
            || last.is_some_and(|c| is_mark(c) && !matches!(c, '\'' | '’' | '-'));
        if closes {
            push_phrase(&mut units, from, i + 1);
            from = i + 1;
        }
    }
    units
}

fn words_chars(words: &[StageWord]) -> usize {
    words
        .iter()
        .map(|word| word.text.trim().chars().count())
        .sum()
}

struct PartitaRow {
    from: usize,
    to: usize,
    x: f32,
    y: f32,
    scale: f32,
    left: bool,
}

/// A line broken into uneven staggered rows, as `partitaRows` in
/// `ui_stage_styles.go` breaks it.
fn partita_rows(line: &StageLine, units: &[(usize, usize)], h: f32) -> Vec<PartitaRow> {
    if units.is_empty() {
        return Vec::new();
    }
    let seed = line.at.as_millis() as f64 / 1000.0;
    let mut k = 0.0f64;
    let mut random = || {
        k += 1.0;
        line_random(seed, k)
    };
    let count = units
        .len()
        .min(((h * 0.65 / 100.0) as usize).max(1))
        .max(1);
    let mut rows = Vec::with_capacity(count);
    let mut left_count = units.len();
    let mut unit = 0usize;
    for i in 0..count {
        let mut n = left_count;
        if i < count - 1 {
            let avg = left_count as f32 / (count - i) as f32;
            let jitter = avg + (random() - 0.5) * avg;
            let upper = (avg * 1.5).ceil() as usize;
            n = upper.min((jitter.round() as usize).max(1));
        }
        n = n.max(1).min(left_count - (count - i - 1));
        let stagger = 20.0 + random() * 80.0;
        let scale = 0.8 + random() * 0.9;
        let left = i % 2 == 0;
        rows.push(PartitaRow {
            from: units[unit].0,
            to: units[unit + n - 1].1,
            x: if left { -stagger } else { stagger },
            y: (i as f32 - (count - 1) as f32 / 2.0) * 2.5,
            scale,
            left,
        });
        unit += n;
        left_count -= n;
    }
    rows
}

/// One line in the stage's Steps style, 云阶, as `partitaLine` in
/// `ui_stage_styles.go` draws it: staggered rows sliding in from their
/// guides, their words springing in as they are sung.
fn paint_steps(stage: &StageArea, line: &StageLine, window: &mut Window, cx: &mut App) {
    if line.words.is_empty() || stage.size <= 0.0 {
        return;
    }
    let sf = window.scale_factor();
    let units = stage_unit_spans(&line.words);
    let rows = partita_rows(line, &units, stage.height);
    if rows.is_empty() {
        return;
    }
    let weight = FontWeight::EXTRA_BOLD;
    let mut f = stage.size * 0.8;
    if words_chars(&line.words) > 40 {
        f *= 0.8;
    }
    let text_h = f * 1.2;
    let row_h = text_h + 6.0;
    let count = rows.len();
    let total_h = count as f32 * row_h;
    let stack_top = stage.oy + (stage.height - total_h) / 2.0;
    let center = (stage.ox + stage.width / 2.0, stage.oy + stage.height / 2.0);
    let grow = 1.0 + 0.05 * (1.0 - stage.fade);
    let lookahead = Duration::from_millis(80);
    for (ri, row) in rows.iter().enumerate() {
        let words = &line.words[row.from..row.to];
        if words.is_empty() {
            continue;
        }
        let seed = words[0].start.as_millis() as f64 / 1000.0;
        let widths: Vec<f32> = words
            .iter()
            .map(|word| measure_text(&word.text, f, weight, false, window))
            .collect();
        let mut shapes: Vec<FlowShape> = (0..words.len())
            .map(|i| {
                let ws = seed + i as f64 * 7.13;
                FlowShape {
                    x: (line_random(ws, 1.0) - 0.5) * 12.0,
                    y: (line_random(ws, 2.0) - 0.5) * 12.0,
                    rotate: (line_random(ws, 3.0) - 0.5) * 6.0,
                    scale: row.scale,
                    drift: (line_random(ws, 8.0) - 0.5) * 20.0,
                    margin: 0.0,
                    last: false,
                }
            })
            .collect();
        space_words(&mut shapes, &widths, f * 0.1);
        if let Some(last) = shapes.last_mut() {
            last.margin = 0.0;
            last.last = ri == count - 1;
        }
        let inner_w: f32 = widths
            .iter()
            .zip(shapes.iter())
            .map(|(w, s)| w + s.margin)
            .sum();
        let row_w = inner_w + 16.0;
        let first = &words[0];
        let last_word = &words[words.len() - 1];
        let since = (stage.position.as_secs_f64()
            - first.start.saturating_sub(lookahead).as_secs_f64()) as f32;
        let end_at = last_word
            .end
            .max(last_word.start + Duration::from_millis(150));
        let end = (stage.position.as_secs_f64() - end_at.as_secs_f64()) as f32;
        let side = if row.left { -40.0 } else { 40.0 };
        let mut vx = row.x + side;
        let mut vscale = 0.85f32;
        let mut vopacity = 0.0f32;
        if since > 0.0 {
            let e = spring_step(since);
            vx = lerp_f(row.x + side, row.x, e);
            vscale = lerp_f(0.85, 1.0, e);
            vopacity = clamp01(since / 0.1);
        }
        let guide = ease_out_cubic(since / 0.4);
        let (guide_color, guide_alpha) = if end > 0.0 {
            (white(1.0), 0.22)
        } else if since > 0.0 {
            (stage.accent, 1.0)
        } else {
            (white(1.0), 0.14)
        };
        let row_y0 = stack_top + ri as f32 * row_h + row_h / 2.0 + row.y;
        // Container grow about the stage's centre, then the row's own
        // translation and scale about its resting box.
        let r0 = (stage.ox + stage.width / 2.0, stack_top + ri as f32 * row_h + row_h / 2.0);
        let container = matrix_about(center, center, 0.0, grow, sf);
        let row_matrix = matrix_about(
            r0,
            (r0.0 + vx, r0.1 + row.y),
            0.0,
            vscale,
            sf,
        );
        let row_total = container.compose(row_matrix);
        // Where the row box ends up on screen, for its guide.
        let row_world_x = center.0 + grow * ((r0.0 + vx) - center.0);
        let row_world_y = center.1 + grow * ((row_y0) - center.1);
        let scale_world = vscale * grow;
        let half_w = row_w * scale_world / 2.0;
        let left_edge = row_world_x - half_w;
        let right_edge = row_world_x + half_w;
        let bottom = row_world_y + row_h * scale_world / 2.0;
        if guide > 0.0 {
            let color = guide_color.opacity((guide_alpha * guide).clamp(0.0, 1.0));
            if row.left {
                stroke_line(window, left_edge - 8.0, bottom + 16.0, left_edge - 8.0, bottom + 16.0 - 32.0 * guide, 1.0, color);
                stroke_line(window, left_edge - 16.0, bottom + 8.0, left_edge - 16.0 + (row_w + 36.0) * guide, bottom + 8.0, 1.0, color);
            } else {
                stroke_line(window, right_edge + 8.0, bottom + 16.0, right_edge + 8.0, bottom + 16.0 - 32.0 * guide, 1.0, color);
                stroke_line(window, right_edge + 16.0, bottom + 8.0, right_edge + 16.0 - (row_w + 36.0) * guide, bottom + 8.0, 1.0, color);
            }
        }
        let row_opacity = vopacity * stage.fade;
        let mut cursor = 0.0f32;
        let row_cx = r0.0;
        let row_cy = r0.1;
        for (wi, word) in words.iter().enumerate() {
            let shape = &shapes[wi];
            let w = widths[wi];
            let base_left = row_cx - row_w / 2.0 + 8.0 + cursor;
            cursor += w + shape.margin;
            let c0 = (base_left + w / 2.0, row_cy);
            let pose = eval_word(word, shape, stage.position);
            let opacity = pose.opacity * row_opacity;
            if opacity <= 0.002 {
                continue;
            }
            let q = STAGE_SUPERSAMPLE;
            let word_matrix = matrix_about(
                c0,
                (c0.0 + pose.x, c0.1 + pose.y),
                pose.rotate,
                pose.scale / q,
                sf,
            );
            let matrix = row_total.compose(word_matrix);
            let hq_x = c0.0 - w * q / 2.0;
            let hq_y = row_cy - text_h * q / 2.0;
            if pose.glow > 0.01 {
                let glow_color = stage
                    .accent
                    .opacity((0.50 * pose.glow * opacity).clamp(0.0, 1.0));
                let glow_line = shape_text(&word.text, f * q, weight, false, glow_color, window);
                let radius = f * 0.09;
                for (dx, dy) in [
                    (-radius, 0.0),
                    (-radius * 0.707, -radius * 0.707),
                    (0.0, -radius),
                    (radius * 0.707, -radius * 0.707),
                    (radius, 0.0),
                    (radius * 0.707, radius * 0.707),
                    (0.0, radius),
                    (-radius * 0.707, radius * 0.707),
                ] {
                    let halo = TransformationMatrix::unit()
                        .translate(scaled_point(dx * sf, dy * sf))
                        .compose(matrix);
                    paint_shaped(
                        &glow_line,
                        hq_x,
                        hq_y,
                        text_h * q,
                        Some(halo),
                        window,
                        cx,
                    );
                }
            }
            let body = shape_text(
                &word.text,
                f * q,
                weight,
                false,
                white((pose.alpha * opacity).clamp(0.0, 1.0)),
                window,
            );
            paint_shaped(
                &body,
                hq_x,
                hq_y,
                text_h * q,
                Some(matrix),
                window,
                cx,
            );
            if stage.sparks {
                let world_x = center.0 + grow * ((c0.0 + pose.x) - center.0);
                let world_y = center.1 + grow * ((c0.1 + pose.y) - center.1);
                paint_sparks(
                    world_x,
                    world_y,
                    w * pose.scale * scale_world,
                    text_h * pose.scale * scale_world,
                    pose.since,
                    shape.last,
                    word.start.as_millis() as f64,
                    stage.accent,
                    window,
                );
            }
        }
    }
}

#[derive(Clone, Copy)]
struct TiltPart {
    from: usize,
    to: usize,
    lean: bool,
    tail: bool,
}

/// A line broken into parts for Tilt, as `tiltParts` in
/// `ui_stage_styles.go` breaks it.
fn tilt_parts(
    line: &StageLine,
    units: &[(usize, usize)],
    fits: &mut dyn FnMut(&[TiltPart]) -> bool,
) -> Vec<TiltPart> {
    if units.is_empty() {
        return Vec::new();
    }
    let seed = line.at.as_millis() as f64 / 1000.0;
    let chars = words_chars(&line.words) as f32;
    let score = ((chars as f64 + 4.0).ln() / 24f64.ln())
        * (line_random(seed, 1.0) as f64 * 0.6 + 0.7)
        * 0.75;
    let mut n = 4usize;
    for (i, at) in [0.45f64, 1.05, 1.7].iter().enumerate() {
        if score < *at {
            n = i + 1;
            break;
        }
    }
    let mut parts: Vec<TiltPart>;
    loop {
        parts = split_parts(&line.words, units, n.min(units.len()));
        let mut lean: Vec<usize> = Vec::new();
        for i in 0..parts.len() {
            if line_random(seed, 100.0 + i as f64) < 0.35 {
                lean.push(i);
            }
        }
        if !lean.is_empty() {
            let pick = (line_random(seed, 200.0) * lean.len() as f32) as usize;
            let pick = pick.min(lean.len() - 1);
            parts[lean[pick]].lean = true;
        }
        if n >= 4 || n >= units.len() || fits(&parts) {
            break;
        }
        n += 1;
    }
    let k = parts.len();
    if k > 1 && !parts[k - 1].lean {
        let last = words_chars(&line.words[parts[k - 1].from..parts[k - 1].to]);
        let before = words_chars(&line.words[parts[k - 2].from..parts[k - 2].to]);
        parts[k - 1].tail = last <= 2 && last * 2 <= before;
    }
    parts
}

fn split_parts(words: &[StageWord], units: &[(usize, usize)], n: usize) -> Vec<TiltPart> {
    let total = words_chars(words) as f32;
    let mut before = vec![0.0f32; units.len() + 1];
    for (i, unit) in units.iter().enumerate() {
        before[i + 1] = before[i] + words_chars(&words[unit.0..unit.1]) as f32;
    }
    let mut parts = Vec::with_capacity(n);
    let mut from = 0usize;
    for k in 1..n {
        let mut at: Option<usize> = None;
        let mut best = 0.0f32;
        for cut in (from + 1)..=(units.len() - (n - k)) {
            let mut d = (before[cut] - total * k as f32 / n as f32).abs();
            if let Some(last_char) = words[units[cut - 1].1 - 1]
                .text
                .trim()
                .chars()
                .last()
            {
                if is_mark(last_char) && !last_char.is_whitespace() {
                    d -= total * 0.15;
                }
            }
            if at.is_none() || d < best {
                at = Some(cut);
                best = d;
            }
        }
        let cut = at.unwrap_or(from + 1);
        parts.push(TiltPart {
            from: units[from].0,
            to: units[cut - 1].1,
            lean: false,
            tail: false,
        });
        from = cut;
    }
    parts.push(TiltPart {
        from: units[from].0,
        to: units[units.len() - 1].1,
        lean: false,
        tail: false,
    });
    parts
}

const TILT_LEAD: Duration = Duration::from_millis(250);

fn tilt_weight_spacing(part: &TiltPart) -> (FontWeight, f32) {
    if part.lean {
        (FontWeight::LIGHT, 0.15)
    } else {
        (FontWeight::NORMAL, 0.08)
    }
}

fn tilt_text(line: &StageLine, part: &TiltPart) -> String {
    line.words[part.from..part.to]
        .iter()
        .map(|word| word.text.as_str())
        .collect::<String>()
        .trim()
        .to_string()
}

fn tilt_part_width(
    line: &StageLine,
    part: &TiltPart,
    size: f32,
    window: &Window,
) -> f32 {
    let (weight, spacing) = tilt_weight_spacing(part);
    let text = tilt_text(line, part);
    let base = measure_text(&text, size, weight, part.lean, window);
    base + text.chars().count() as f32 * size * spacing
}

/// One line in the stage's Tilt style, 倾诉, as `tiltLine` and
/// `tiltPartView` in `ui_stage_styles.go` draw it: a few large parts, one
/// leaning in the accent, their characters fading and swelling in turn.
fn paint_tilt(stage: &StageArea, line: &StageLine, window: &mut Window, cx: &mut App) {
    if line.words.is_empty() || stage.width <= 0.0 {
        return;
    }
    let sf = window.scale_factor();
    let units = stage_unit_spans(&line.words);
    if units.is_empty() {
        return;
    }
    let mut size = (stage.width * 0.06875).min(90.0);
    let avail = stage.width * 0.85;
    let widest = |parts: &[TiltPart], size: f32, window: &Window| -> f32 {
        parts
            .iter()
            .map(|part| tilt_part_width(line, part, size, window))
            .fold(0.0f32, f32::max)
    };
    let parts = tilt_parts(line, &units, &mut |parts| {
        widest(parts, size, window) <= avail
    });
    if parts.is_empty() {
        return;
    }
    let widest_now = widest(&parts, size, window);
    if widest_now > avail {
        size *= (avail / widest_now).max(0.5);
    }
    let line_dy = -12.0 * (1.0 - stage.fade);
    let center_x = stage.ox + stage.width / 2.0;
    let center_y = stage.oy + stage.height / 2.0;
    let gap = 14.0f32;
    struct PartLayout {
        part: TiltPart,
        row_h: f32,
        size: f32,
        center_y: f32,
    }
    let mut layouts: Vec<PartLayout> = Vec::new();
    let mut total_h = 0.0f32;
    for part in &parts {
        let mut part_size = size;
        if part.tail {
            part_size *= 1.18;
        }
        let line_height = if part.lean { 1.25 } else { 1.35 };
        let row_h = part_size * line_height;
        layouts.push(PartLayout {
            part: *part,
            row_h,
            size: part_size,
            center_y: 0.0,
        });
        total_h += row_h;
    }
    total_h += gap * (layouts.len().saturating_sub(1)) as f32;
    let mut cursor_y = center_y - total_h / 2.0;
    for layout in layouts.iter_mut() {
        layout.center_y = cursor_y + layout.row_h / 2.0;
        cursor_y += layout.row_h + gap;
    }
    let ease2 = |t: f32| -> f32 {
        let t = clamp01(t);
        1.0 - (1.0 - t) * (1.0 - t)
    };
    for layout in &layouts {
        let part = layout.part;
        let words = &line.words[part.from..part.to];
        if words.is_empty() {
            continue;
        }
        let weight = if part.lean {
            FontWeight::LIGHT
        } else {
            FontWeight::NORMAL
        };
        let size = layout.size;
        let (spacing, gap_w, pulse, stagger) = if part.lean {
            (0.15f32, 0.35f32, 0.18f32, 0.05f32)
        } else {
            (0.08f32, 0.25f32, 0.15f32, 0.04f32)
        };
        let since = (stage.position.as_secs_f64()
            - words[0]
                .start
                .saturating_sub(TILT_LEAD)
                .as_secs_f64()) as f32;
        let in_amount = if part.lean {
            ease2(since / 0.6)
        } else {
            ease2(since / 0.55)
        };
        let row_opacity = (in_amount * stage.fade).clamp(0.0, 1.0);
        if row_opacity <= 0.002 {
            continue;
        }
        let row_scale = if part.lean { 0.92 + 0.08 * in_amount } else { 1.0 };
        let row_dy = if part.lean {
            24.0 * (1.0 - in_amount)
        } else {
            20.0 * (1.0 - in_amount)
        };
        let row_cy = layout.center_y;
        let row_h = layout.row_h;
        let text_top = row_cy - row_h / 2.0;
        // Characters of the part, one cell each, spaces as gaps.
        struct Cell {
            ch: char,
            word: usize,
            start: Duration,
            each: Duration,
            char_k: usize,
            first_of_word: bool,
            last_of_word: bool,
        }
        let mut cells: Vec<Cell> = Vec::new();
        let mut k = 0usize;
        let mut cursor = 0.0f32;
        let mut pieces: Vec<(f32, Option<Cell>)> = Vec::new();
        for (wi, word) in words.iter().enumerate() {
            let text = word.text.trim_end().to_string();
            let n = text.chars().count().max(1);
            let each = word.end.saturating_sub(word.start) / n as u32;
            let mut i = 0usize;
            for ch in text.chars() {
                if ch.is_whitespace() {
                    pieces.push((size * gap_w, None));
                    cursor += size * gap_w;
                    i += 1;
                    continue;
                }
                let start = word.start + each * i as u32;
                let cell = Cell {
                    ch,
                    word: wi,
                    start,
                    each,
                    char_k: k,
                    first_of_word: i == 0,
                    last_of_word: wi + 1 == words.len() && i + 1 == n,
                };
                cells.push(Cell {
                    ch,
                    word: wi,
                    start,
                    each,
                    char_k: k,
                    first_of_word: i == 0,
                    last_of_word: wi + 1 == words.len() && i + 1 == n,
                });
                let w = measure_text(&ch.to_string(), size, weight, part.lean, window);
                pieces.push((w, Some(cell)));
                cursor += w + size * spacing;
                i += 1;
                k += 1;
            }
            if text != word.text && wi + 1 < words.len() {
                pieces.push((size * gap_w, None));
                cursor += size * gap_w;
            }
        }
        let row_w = cursor;
        let mut x = center_x - row_w / 2.0;
        for (w, cell) in pieces {
            let Some(cell) = cell else {
                x += w;
                continue;
            };
            let c0 = (x + w / 2.0, row_cy);
            let since_char = since - cell.char_k as f32 * stagger;
            let shown = ease2(since_char / 0.5);
            let alpha = (shown * row_opacity).clamp(0.0, 1.0);
            let start_secs = cell.start.as_secs_f64();
            let pos_secs = stage.position.as_secs_f64();
            let each_secs = cell.each.as_secs_f32();
            let d = each_secs.clamp(0.2, 0.9);
            let t = (pos_secs - start_secs) as f32;
            let swell = if t < 0.0 {
                0.0
            } else if t <= d {
                (t / d * std::f32::consts::PI).sin()
            } else {
                0.25 * clamp01((t - d) / (d * 1.2))
            };
            let char_scale = 1.0 + swell * pulse;
            let char_y = if part.lean {
                let base = size / 6.0 * (2.0 - shown);
                if cell.char_k % 2 == 0 {
                    -base
                } else {
                    base
                }
            } else {
                0.0
            };
            if alpha > 0.002 {
                let color = if part.lean {
                    stage.accent.opacity(alpha)
                } else {
                    white(alpha)
                };
                let q = STAGE_SUPERSAMPLE;
                let ch_line = shape_text(&cell.ch.to_string(), size * q, weight, part.lean, color, window);
                let line_matrix = matrix_about(
                    (center_x, row_cy),
                    (center_x, row_cy + line_dy),
                    0.0,
                    1.0,
                    sf,
                );
                let row_matrix = matrix_about(
                    (center_x, row_cy),
                    (center_x, row_cy + row_dy),
                    0.0,
                    row_scale,
                    sf,
                );
                let char_matrix = matrix_about(
                    c0,
                    (c0.0, c0.1 + char_y),
                    0.0,
                    char_scale / q,
                    sf,
                );
                let matrix = line_matrix.compose(row_matrix).compose(char_matrix);
                let origin_x = c0.0 - w * q / 2.0;
                let origin_y = row_cy - row_h * q / 2.0;
                paint_shaped(&ch_line, origin_x, origin_y, row_h * q, Some(matrix), window, cx);
            }
            if stage.sparks && cell.first_of_word {
                let word = &words[cell.word];
                let since_spark =
                    (pos_secs - word.start.as_secs_f64()) as f32;
                let world_x = center_x + row_scale * (c0.0 - center_x);
                let world_y = row_cy + row_dy + line_dy;
                paint_sparks(
                    world_x,
                    world_y,
                    w * row_scale,
                    row_h * row_scale,
                    since_spark,
                    cell.last_of_word,
                    word.start.as_millis() as f64,
                    stage.accent,
                    window,
                );
            }
            x += w + size * spacing;
        }
    }
}

/// Three dots breathing through a break, filling as the next line nears, as
/// `interlude` in `ui_stage.go` draws them.
fn interlude(position: Duration, from: Duration, to: Duration) -> Div {
    let span = to.saturating_sub(from).as_secs_f32().max(0.1);
    let progress = (position.saturating_sub(from).as_secs_f32() / span).clamp(0., 1.);
    let breath = 1.0 + 0.12 * (position.as_secs_f32() / 0.42).sin();
    let drawing = canvas(
        |_, _, _| {},
        move |area, _, window, _| {
            let cx = f32::from(area.origin.x) + f32::from(area.size.width) / 2.0;
            let cy = f32::from(area.origin.y) + f32::from(area.size.height) / 2.0;
            for index in 0..3 {
                let lit = (progress * 3.0 - index as f32).clamp(0.0, 1.0);
                crate::now_playing::fill_circle(
                    window,
                    cx + (index as f32 - 1.0) * 34.0,
                    cy,
                    8.0 * breath,
                    white(0.2 + 0.7 * lit),
                );
            }
        },
    )
    .absolute()
    .top(px(0.))
    .left(px(0.))
    .size_full();
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(drawing)
}

/// The slim bar along the foot of the stage: what plays, where it is, and the
/// controls.
fn stage_bar(
    view: &AppView,
    snapshot: &Snapshot,
    player: &Player,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let track = snapshot.track.as_ref();
    let title = track
        .map(|track| track.name.clone())
        .unwrap_or_else(|| "".to_string());
    let credits = match track {
        Some(track) => home::artist_links(
            "stage-credits",
            track,
            12.,
            white(0.55),
            white(1.0),
            false,
            view,
            cx,
        ),
        None => div().into_any_element(),
    };
    let image = track
        .and_then(|track| track.album.image_url.clone())
        .filter(|url| !url.is_empty());
    let picture = match image {
        Some(url) => img(crate::artwork(&url, 96))
            .size(px(44.))
            .rounded(px(8.))
            .into_any_element(),
        None => div()
            .size(px(44.))
            .flex_shrink_0()
            .rounded(px(8.))
            .bg(white(0.08))
            .into_any_element(),
    };
    let shown = player_bar::shown_position(snapshot.position, snapshot.duration, view.scrub);
    let time = format!(
        "{} / {}",
        crate::clock(shown.as_millis() as i64),
        crate::clock(snapshot.duration.as_millis() as i64)
    );
    v_flex()
        .w_full()
        .flex_shrink_0()
        .px(px(48.))
        .pb(px(28.))
        .gap(px(10.))
        .child(scrubber(
            view,
            snapshot,
            14.,
            lighten(theme.primary, 0.35),
            view.settings.smoke,
            cx,
        ))
        .child(
            h_flex()
                .w_full()
                .gap(px(14.))
                .items_center()
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(12.))
                        .items_center()
                        .child(picture)
                        .child(
                            v_flex()
                                .min_w_0()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(14.))
                                        .font_bold()
                                        .text_color(white(1.0))
                                        .child(title),
                                )
                                .child(credits),
                        )
                        .children(track.and_then(|track| {
                            home::like_button(
                                "stage-like",
                                track,
                                17.,
                                white(0.6),
                                view,
                                theme,
                                cx,
                            )
                        }))
                        .children(track.map(|track| {
                            crate::song_menu::more_button(
                                "stage-menu",
                                track,
                                17.,
                                white(0.6),
                                white(0.12),
                                view,
                                cx,
                            )
                        })),
                )
                .child(div().flex_shrink_0().child(controls(snapshot, player, white(1.0), 22.)))
                .child(
                    h_flex()
                        .flex_1()
                        .justify_end()
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_features(crate::tabular())
                                .text_color(white(0.5))
                                .child(time),
                        ),
                ),
        )
        .into_any_element()
}

/// The wall's covers, the gaps between them, and how far one is from the
/// next, as MyGo lays them out.
const WALL_TILE: f32 = 112.;
const WALL_GAP: f32 = 14.;
const WALL_PITCH: f32 = WALL_TILE + WALL_GAP;

/// The wall: the song playing over every cover in the queue, which the
/// pointer moves every way.
#[allow(clippy::too_many_arguments)]
fn wall(
    view: &mut AppView,
    snapshot: &Snapshot,
    player: &Player,
    theme: &Theme,
    lang: Language,
    width: f32,
    height: f32,
    window: &Window,
    cx: &mut Context<AppView>,
) -> AnyElement {
    // The song starts under the tabs, which are over its left, and takes
    // a little under two fifths of the window.
    let song_height = (height * 0.36).clamp(200., 320.);
    let queue = snapshot.queue.len();
    let cols = wall_columns(queue, width);
    let rows = queue.div_ceil(cols);
    let plane_width = cols as f32 * WALL_PITCH - WALL_GAP;
    // A wall narrower than its room keeps in the middle; a wider one
    // starts at the same edge, and the pointer moves it on.
    let pad = ((width - plane_width) / 2.).max(48.);
    // While music plays the rows sway gently, side to side, neighbours
    // opposite ways, settling still when it stops, as `rowSway` in
    // `ui_wall.go` moves them.
    let phase = if snapshot.playing {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs_f32())
            .unwrap_or(0.0)
    } else {
        0.0
    };
    let mut lines: Vec<AnyElement> = Vec::with_capacity(rows);
    for row in 0..rows {
        let tiles: Vec<AnyElement> = (0..cols)
            .map(|col| row * cols + col)
            .take_while(|&index| index < queue)
            .map(|index| wall_tile(snapshot, index, player, cx))
            .collect();
        let sway = if snapshot.playing {
            36. * (phase * std::f32::consts::TAU / 14.
                + row as f32 * std::f32::consts::PI)
                .sin()
        } else {
            0.0
        };
        lines.push(
            h_flex()
                .relative()
                .left(px(sway))
                .flex_shrink_0()
                .gap(px(WALL_GAP))
                .children(tiles)
                .into_any_element(),
        );
    }
    let grid = v_flex()
        .id("np-wall")
        .flex_1()
        .min_h_0()
        .w_full()
        .gap(px(WALL_GAP))
        .items_start()
        .pt(px(36.))
        .pb(px(16.))
        .pl(px(pad))
        .pr(px(pad))
        .track_scroll(&view.wall_scroll)
        // The wall in `ui_wall.go` is a clipped plane with no bars: the
        // pointer and the wheel move it, and nothing is drawn over its covers.
        .overflow_x_scroll()
        .overflow_y_scroll()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, event: &MouseDownEvent, _, cx| {
                let offset = view.wall_scroll.offset();
                view.wall_drag = Some(crate::app_view::WallDrag {
                    start_x: f32::from(event.position.x),
                    start_y: f32::from(event.position.y),
                    origin_x: f32::from(offset.x),
                    origin_y: f32::from(offset.y),
                    moved: false,
                });
                view.wall_dragged = false;
                cx.notify();
            }),
        )
        .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, cx| {
            if !event.dragging() {
                return;
            }
            let Some(drag) = view.wall_drag else {
                return;
            };
            let dx = f32::from(event.position.x) - drag.start_x;
            let dy = f32::from(event.position.y) - drag.start_y;
            if !drag.moved && dx.abs() < 4. && dy.abs() < 4. {
                return;
            }
            if let Some(drag) = view.wall_drag.as_mut() {
                drag.moved = true;
            }
            let max = view.wall_scroll.max_offset();
            let x = (drag.origin_x + dx).clamp(f32::from(-max.x), 0.);
            let y = (drag.origin_y + dy).clamp(f32::from(-max.y), 0.);
            view.wall_scroll.set_offset(Point {
                x: px(x),
                y: px(y),
            });
            view.wall_dragged = true;
            cx.notify();
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|view, _: &MouseUpEvent, _, cx| {
                if let Some(drag) = view.wall_drag.take() {
                    if !drag.moved {
                        view.wall_dragged = false;
                    }
                    cx.notify();
                }
            }),
        )
        .children(lines);
    // The song the wall shows stays in the middle of it, and the next one
    // takes the last one's place.
    center_wall(view, snapshot, cols, window, cx);
    v_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .pt(px(NP_TABS_HEIGHT))
        .child(wall_song(view, snapshot, theme, lang, song_height, cx))
        .child(grid)
        .child(wall_bar(view, snapshot, player, theme, view.settings.smoke, cx))
        .into_any_element()
}

/// How many covers wide the wall is: as many as fit, or fewer for a short
/// queue, and wider than fits for a long one, as MyGo makes it.
fn wall_columns(count: usize, width: f32) -> usize {
    if count == 0 {
        return 1;
    }
    let fit = (((width - 2. * 48. + WALL_GAP) / WALL_PITCH).floor() as usize).max(1);
    let wanting = (count as f32 * 2.5).sqrt().ceil() as usize;
    count.min(fit).max(wanting).clamp(1, count)
}

/// The cover of the song playing in the queue, if any.
fn playing_index(snapshot: &Snapshot) -> Option<usize> {
    if snapshot.at < 0 {
        return None;
    }
    snapshot.order.get(snapshot.at as usize).copied()
}

/// Brings the cover playing to the middle of the wall, once for each song,
/// as near as the wall goes.
fn center_wall(
    view: &mut AppView,
    snapshot: &Snapshot,
    cols: usize,
    window: &Window,
    cx: &mut Context<AppView>,
) {
    let Some(track) = snapshot.track.as_ref() else {
        return;
    };
    let key = format!("{}\0{}", track.source.clone().unwrap_or_default(), track.id);
    if view.wall_at.as_deref() == Some(key.as_str()) {
        return;
    }
    let Some(index) = playing_index(snapshot) else {
        view.wall_at = Some(key);
        return;
    };
    let bounds = view.wall_scroll.bounds();
    if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
        cx.defer_in(window, |_, _, cx| cx.notify());
        return;
    }
    let row = index / cols;
    let Some(row_bounds) = view.wall_scroll.bounds_for_item(row) else {
        cx.defer_in(window, |_, _, cx| cx.notify());
        return;
    };
    let max = view.wall_scroll.max_offset();
    let base = view.wall_scroll.offset();
    let tile_x = row_bounds.origin.x + px((index % cols) as f32 * WALL_PITCH);
    let x = base.x + bounds.origin.x + bounds.size.width / 2. - tile_x - px(WALL_TILE / 2.);
    let y = base.y + bounds.origin.y + bounds.size.height / 2.
        - row_bounds.origin.y
        - px(WALL_TILE / 2.);
    view.wall_scroll.set_offset(Point {
        x: x.max(-max.x).min(px(0.)),
        y: y.max(-max.y).min(px(0.)),
    });
    view.wall_at = Some(key);
}

/// The song playing, over the wall: its cover, its name, and the line sung
/// with the one coming next.
fn wall_song(
    view: &AppView,
    snapshot: &Snapshot,
    theme: &Theme,
    lang: Language,
    height: f32,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let track = snapshot.track.as_ref();
    let title = track
        .map(|track| track.name.clone())
        .unwrap_or_else(|| i18n::tr(lang, "Not Playing").into());
    let credits = match track {
        Some(track) => home::artist_links(
            "wall-credits",
            track,
            14.,
            white(0.6),
            white(1.0),
            true,
            view,
            cx,
        ),
        None => div().into_any_element(),
    };
    let cover = height - 48.;
    let picture = track
        .and_then(|track| track.album.image_url.clone())
        .filter(|url| !url.is_empty())
        .map(|url| {
            img(crate::artwork(&url, 600))
                .size(px(cover))
                .rounded(px(16.))
                .into_any_element()
        })
        .unwrap_or_else(|| {
            div()
                .size(px(cover))
                .flex_shrink_0()
                .rounded(px(16.))
                .bg(white(0.08))
                .into_any_element()
        });
    let (sung, next) = snapshot
        .lyrics
        .as_ref()
        .filter(|lines| !lines.is_empty())
        .map(|lines| {
            let current = usize::try_from(jiyin_lyrics::index(lines, snapshot.position)).ok();
            match current {
                Some(index) => (
                    lines[index].text.clone(),
                    lines
                        .get(index + 1)
                        .map(|line| line.text.clone())
                        .unwrap_or_default(),
                ),
                None => (String::new(), String::new()),
            }
        })
        .unwrap_or_default();
    let mut column = v_flex()
        .w(px(440.))
        .flex_shrink(1.0)
        .min_w_0()
        .gap(px(4.))
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .gap(px(8.))
                .items_center()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(26.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(white(1.0))
                        .child(title),
                )
                .children(track.and_then(|track| {
                    home::like_button("wall-like", track, 20., white(0.7), view, theme, cx)
                }))
                .children(track.map(|track| {
                    crate::song_menu::more_button(
                        "wall-menu",
                        track,
                        20.,
                        white(0.7),
                        white(0.12),
                        view,
                        cx,
                    )
                })),
        )
        .child(credits);
    if !sung.is_empty() {
        column = column.child(
            div()
                .w_full()
                .mt(px(14.))
                .text_size(px(17.))
                .font_bold()
                .text_color(white(0.85))
                .child(sung),
        );
    }
    if !next.is_empty() {
        column = column.child(
            div()
                .truncate()
                .text_size(px(14.))
                .font_semibold()
                .text_color(white(0.38))
                .child(next),
        );
    }
    h_flex()
        .w_full()
        .h(px(height))
        .flex_shrink_0()
        .px(px(72.))
        .gap(px(36.))
        .justify_center()
        .items_center()
        .child(picture)
        .child(column)
        .into_any_element()
}

/// The controls along the foot of the wall: where the song is, the transport
/// between how far it has gone and how far it has left.
fn wall_bar(
    view: &AppView,
    snapshot: &Snapshot,
    player: &Player,
    theme: &Theme,
    smoke: bool,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let accent = lighten(theme.primary, 0.35);
    let position = player_bar::shown_position(snapshot.position, snapshot.duration, view.scrub);
    let remaining = snapshot.duration.saturating_sub(position);
    v_flex()
        .w_full()
        .flex_shrink_0()
        .px(px(48.))
        .pb(px(24.))
        .gap(px(10.))
        .child(scrubber(view, snapshot, 14., accent, smoke, cx))
        .child(
            h_flex()
                .w_full()
                .gap(px(14.))
                .items_center()
                .child(
                    h_flex().flex_1().min_w_0().child(
                        div()
                            .text_size(px(11.5))
                            .font_features(crate::tabular())
                            .text_color(white(0.5))
                            .child(crate::clock(position.as_millis() as i64)),
                    ),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .child(controls(snapshot, player, white(1.0), 22.)),
                )
                .child(
                    h_flex().flex_1().min_w_0().justify_end().child(
                        div()
                            .text_size(px(11.5))
                            .font_features(crate::tabular())
                            .text_color(white(0.5))
                            .child(format!("-{}", crate::clock(remaining.as_millis() as i64))),
                    ),
                ),
        )
        .into_any_element()
}

/// One cover on the wall: a click plays it, and the one playing is ringed.
fn wall_tile(
    snapshot: &Snapshot,
    index: usize,
    player: &Player,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let track = &snapshot.queue[index];
    let playing = playing_index(snapshot) == Some(index);
    let jump = !playing && !track.unavailable;
    let player = player.clone();
    let picture = match track
        .album
        .image_url
        .as_deref()
        .filter(|url| !url.is_empty())
    {
        Some(url) => img(crate::artwork(url, 400))
            .size(px(WALL_TILE))
            .rounded(px(12.))
            .into_any_element(),
        None => div()
            .size(px(WALL_TILE))
            .rounded(px(12.))
            .bg(white(0.08))
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::Music)
                    .size(px(28.))
                    .text_color(white(0.5)),
            )
            .into_any_element(),
    };
    div()
        .id(("np-wall-tile", index))
        .flex_shrink_0()
        .rounded(px(12.))
        .when(playing, |tile| tile.border_2().border_color(white(0.9)))
        .when(!playing, |tile| {
            tile.cursor_pointer().hover(|tile| tile.opacity(0.82))
        })
        .when(track.unavailable, |tile| tile.opacity(0.4))
        .child(picture)
        .on_click(cx.listener(move |view, _, _, cx| {
            // A tile let go of after the wall was dragged stays a pan.
            if view.wall_dragged {
                view.wall_dragged = false;
                return;
            }
            if jump {
                player.jump(index);
                cx.notify();
            }
        }))
        .into_any_element()
}

/// The whole queue in play order, the track playing marked among the others:
/// a click plays one there, and the list stays as it is.
fn queue(
    snapshot: &Snapshot,
    player: &Player,
    lang: Language,
    view: &mut AppView,
    window: &Window,
    cx: &mut Context<AppView>,
) -> AnyElement {
    if snapshot.order.is_empty() {
        view.queue_at = -1;
        return message(i18n::tr(lang, "Nothing queued yet."));
    }
    // Opened, it shows the track playing at its top; after, it follows it
    // as little as keeps it in view, as `queuePane` in `ui_nowplaying.go`
    // scrolls it. Rows are a constant pitch of 60 (58 high plus a 2 gap),
    // so where the playing track lies is arithmetic — the list is windowed
    // and the row may not be built.
    const TOP_PAD: f32 = 8.;
    const ROW_PITCH: f32 = 60.;
    const ROW_BODY: f32 = 58.;
    let total = snapshot.order.len();
    let at = snapshot.at;
    if at < 0 {
        view.queue_at = -1;
    } else if view.queue_at != at {
        let bounds = view.queue_scroll.bounds();
        if bounds.size.height > px(0.) {
            let reach = view.queue_scroll.max_offset().y;
            let expected = (total as f32 * ROW_PITCH + TOP_PAD + 40. - f32::from(bounds.size.height)).max(0.);
            if (f32::from(reach) - expected).abs() > 4. {
                // The content height has not caught up with the queue yet:
                // the next frame knows how far it can scroll.
                cx.defer_in(window, |_, _, cx| cx.notify());
            } else {
                let row_top = TOP_PAD + at as f32 * ROW_PITCH;
                let base = view.queue_scroll.offset();
                let cur = -f32::from(base.y);
                let view_h = f32::from(bounds.size.height);
                let target = if view.queue_at < 0 {
                    -(row_top - TOP_PAD)
                } else if row_top < cur {
                    -(row_top - TOP_PAD)
                } else if row_top + ROW_BODY > cur + view_h {
                    -(row_top + ROW_BODY + TOP_PAD - view_h)
                } else {
                    f32::from(base.y)
                };
                view.queue_scroll.set_offset(Point {
                    x: base.x,
                    y: px(target).max(-reach).min(px(0.)),
                });
                view.queue_at = at;
            }
        } else {
            cx.defer_in(window, |_, _, cx| cx.notify());
        }
    }
    let token = format!(
        "np-queue:{}",
        snapshot
            .order
            .first()
            .map(|&index| snapshot.queue[index].id.as_str())
            .unwrap_or("")
    );
    let viewport = view.queue_scroll.bounds();
    let (start, end) = crate::list_window::range(
        &token,
        f32::from(view.queue_scroll.offset().y),
        f32::from(viewport.origin.y),
        f32::from(viewport.size.height),
        ROW_PITCH,
        total,
        4,
        TOP_PAD,
    );
    let mut rows: Vec<AnyElement> = Vec::with_capacity(end - start + 3);
    rows.push(crate::list_window::Probe::new(token).into_any_element());
    if start > 0 {
        rows.push(
            div()
                .w_full()
                .h(px(TOP_PAD + start as f32 * ROW_PITCH))
                .flex_shrink_0()
                .into_any_element(),
        );
    } else {
        // The scroller's own top padding sits below the probe.
        rows.push(
            div()
                .w_full()
                .h(px(TOP_PAD))
                .flex_shrink_0()
                .into_any_element(),
        );
    }
    for row in start..end {
        let index = snapshot.order[row];
        rows.push(
            v_flex()
                .w_full()
                .h(px(ROW_PITCH))
                .pb(px(ROW_PITCH - ROW_BODY))
                .flex_shrink_0()
                .child(queue_row(snapshot, row, index, player, view, cx))
                .into_any_element(),
        );
    }
    if end < total {
        rows.push(
            div()
                .w_full()
                .h(px((total - end) as f32 * ROW_PITCH))
                .flex_shrink_0()
                .into_any_element(),
        );
    }
    let scroller = v_flex()
        .id("np-queue")
        .relative()
        .size_full()
        .pb(px(40.))
        .track_scroll(&view.queue_scroll)
        .children(rows)
        .overflow_y_scroll();
    div()
        .relative()
        .w_full()
        .flex_1()
        .min_h_0()
        .child(scroller)
        .child(
            crate::scrollbar::vertical(
                "np-queue-bar",
                &view.queue_scroll,
                crate::scrollbar::BarInsets::default(),
            )
            .on_dark(true),
        )
        .into_any_element()
}

fn queue_row(
    snapshot: &Snapshot,
    row: usize,
    index: usize,
    player: &Player,
    view: &AppView,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let track = &snapshot.queue[index];
    let playing = snapshot.at >= 0 && row == snapshot.at as usize;
    let jump = !playing && !track.unavailable;
    let player = player.clone();
    let hover = white(0.08);
    let cover = match track
        .album
        .image_url
        .as_deref()
        .filter(|url| !url.is_empty())
    {
        Some(url) => img(crate::artwork(url, 96))
            .size(px(42.))
            .rounded(px(7.))
            .into_any_element(),
        None => div()
            .size(px(42.))
            .flex_shrink_0()
            .rounded(px(7.))
            .bg(white(0.08))
            .into_any_element(),
    };
    let menu = crate::song_menu::SongMenu::new(track, "", view, cx);
    h_flex()
        .id(("np-queue-row", row))
        .w_full()
        .h(px(58.))
        .flex_shrink_0()
        .px(px(10.))
        .gap(px(14.))
        .items_center()
        .rounded(px(12.))
        .when(playing, |row| row.bg(white(0.12)))
        .when(!playing, |row| {
            row.cursor_pointer().hover(move |row| row.bg(hover))
        })
        .when(track.unavailable, |row| row.opacity(0.4))
        .child(cover)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(
                    div()
                        .truncate()
                        .text_size(px(14.))
                        .font_medium()
                        .text_color(white(1.0))
                        .child(track.name.clone()),
                )
                .child(home::artist_links(
                    &format!("queue-{row}-credits"),
                    track,
                    12.5,
                    white(0.55),
                    white(1.0),
                    false,
                    view,
                    cx,
                )),
        )
        .child(
            div()
                .text_size(px(12.))
                .font_features(crate::tabular())
                .text_color(white(0.4))
                .child(crate::clock(track.duration)),
        )
        .on_click(move |_, _, _| {
            if jump {
                player.jump(index);
            }
        })
        .context_menu(menu.open())
        .into_any_element()
}
