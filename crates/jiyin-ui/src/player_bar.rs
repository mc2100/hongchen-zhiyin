//! The player bar: what is playing, the controls, the progress through it and
//! the volume. The bar is scrubbed by pressing or dragging on it.

use crate::{clock, home, i18n, AppView, PLAYER_BAR_HEIGHT};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_player::{Repeat, Snapshot};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

pub fn render(view: &AppView, cx: &mut Context<AppView>) -> Div {
    let theme = cx.theme().clone();
    let snapshot = view.player.snapshot();
    let entity = cx.entity();
    let popup = if view.volume_open {
        match (view.volume_bounds, view.player_bar_bounds) {
            (Some(button), Some(bar)) => {
                let left = f32::from(button.origin.x - bar.origin.x)
                    + f32::from(button.size.width) / 2.0
                    - 26.0;
                let button_top = f32::from(button.origin.y - bar.origin.y);
                let bottom = f32::from(bar.size.height) - button_top + 10.0;
                Some(volume_popover(
                    snapshot.volume,
                    view.volume_pressed,
                    &theme,
                    left,
                    bottom,
                    view.t("Volume"),
                    cx,
                ))
            }
            _ => None,
        }
    } else {
        None
    };
    v_flex()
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
            entity.update(cx, |view, _| view.player_bar_bounds = Some(bounds));
        })
        .child(
            h_flex()
                .h_full()
                .gap(px(20.))
                .items_center()
                .child(
                    h_flex()
                        .flex_1()
                        .min_w(px(150.))
                        .gap(px(4.))
                        .items_center()
                        .child(
                            div()
                                .id("open-now-playing")
                                .flex_1()
                                .min_w_0()
                                .cursor_pointer()
                                .aria_label(view.t("Open Now Playing"))
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.show_now_playing();
                                    cx.notify();
                                }))
                                .child(track_info(&snapshot, &theme, view, cx)),
                        )
                        .children(snapshot.track.as_ref().and_then(|track| {
                            home::like_button(
                                "like-bar",
                                track,
                                16.,
                                theme.muted_foreground,
                                view,
                                &theme,
                                cx,
                            )
                        })),
                )
                .child(
                    v_flex()
                        .w(px(440.))
                        .flex_shrink(1.0)
                        .min_w(px(300.))
                        .justify_center()
                        .gap_1()
                        .child(transport(&snapshot, view))
                        .child(progress(view, &snapshot, &theme, view.settings.smoke, cx)),
                )
                .child(right_controls(&snapshot, view, &theme, cx)),
        )
        .when(view.volume_open, |bar| bar.child(volume_dismiss(cx)))
        .when_some(popup, |bar, popup| bar.child(popup))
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

fn control_button(
    id: &'static str,
    icon: IconName,
    player: jiyin_player::Player,
    action: impl Fn(&jiyin_player::Player) + 'static,
) -> Button {
    Button::new(id)
        .ghost()
        .icon(icon)
        .on_click(move |_, _, _| action(&player))
}

/// The row of controls, as MyGo orders them: shuffle, previous, play, next,
/// repeat.
fn transport(snapshot: &Snapshot, view: &AppView) -> AnyElement {
    let repeat_icon = match snapshot.repeat {
        Repeat::Off => IconName::RepeatOff,
        Repeat::All => IconName::Repeat,
        Repeat::One => IconName::Repeat1,
    };
    let toggle_player = view.player.clone();
    let shuffle_player = view.player.clone();
    let repeat_player = view.player.clone();
    let shuffle_label = view.t("Shuffle");
    let previous_label = view.t("Previous");
    let play_label = if snapshot.playing {
        view.t("Pause")
    } else {
        view.t("Play")
    };
    let next_label = view.t("Next");
    let repeat_label = view.t("Change Repeat Mode");
    h_flex()
        .justify_center()
        .items_center()
        .gap_1()
        .child(
            Button::new("shuffle")
                .ghost()
                .icon(IconName::Shuffle)
                .toggled(snapshot.shuffle)
                .tooltip(shuffle_label)
                .accessibility_label(shuffle_label)
                .on_click(move |_, _, _| shuffle_player.toggle_shuffle()),
        )
        .child(
            control_button(
                "prev",
                IconName::SkipBack,
                view.player.clone(),
                |player| player.prev(),
            )
            .tooltip(previous_label)
            .accessibility_label(previous_label),
        )
        .child(
            Button::new("toggle")
                .primary()
                .icon(if snapshot.playing {
                    IconName::Pause
                } else {
                    IconName::Play
                })
                .tooltip(play_label)
                .accessibility_label(play_label)
                .on_click(move |_, _, _| toggle_player.toggle_play()),
        )
        .child(
            control_button(
                "next",
                IconName::SkipForward,
                view.player.clone(),
                |player| player.next(),
            )
            .tooltip(next_label)
            .accessibility_label(next_label),
        )
        .child(
            Button::new("repeat")
                .ghost()
                .icon(repeat_icon)
                .toggled(snapshot.repeat != Repeat::Off)
                .tooltip(repeat_label)
                .accessibility_label(repeat_label)
                .on_click(move |_, _, _| repeat_player.cycle_repeat()),
        )
        .into_any_element()
}

fn track_info(
    snapshot: &Snapshot,
    theme: &Theme,
    view: &AppView,
    cx: &mut Context<AppView>,
) -> Div {
    let language = view.lang;
    let Some(track) = snapshot.track.as_ref() else {
        return h_flex()
            .w_full()
            .gap(px(12.))
            .items_center()
            .child(
                div()
                    .size(px(48.))
                    .flex_shrink_0()
                    .rounded(px(8.))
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
                    .text_size(px(13.))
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
            |src| img(src).size_full().rounded(px(8.)).into_any_element(),
        ),
        None => div()
            .size(px(48.))
            .rounded(px(8.))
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
    let cover_opacity = mini_cover_opacity(
        view.now_t,
        view.settings.grow_from_cover,
        cx.reduce_motion(),
    );
    let cover = div()
        .id("bar-cover")
        .group("bar-cover")
        .relative()
        .flex_shrink_0()
        .size(px(48.))
        .opacity(cover_opacity)
        .rounded(px(8.))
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
                .rounded(px(8.))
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
            .text_size(px(12.))
            .text_color(theme.muted_foreground)
            .child(i18n::tr(language, "Buffering…").to_string())
            .into_any_element()
    } else if !snapshot.error.is_empty() {
        div()
            .truncate()
            .text_size(px(12.))
            .text_color(theme.primary)
            .child(i18n::player_error(language, &snapshot.error))
            .into_any_element()
    } else {
        home::artist_links(
            "bar-credits",
            track,
            12.,
            theme.muted_foreground,
            theme.foreground,
            false,
            view,
            cx,
        )
    };
    h_flex()
        .w_full()
        .gap(px(12.))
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
                        .text_size(px(13.5))
                        .font_semibold()
                        .text_color(theme.foreground)
                        .child(track.name.clone()),
                )
                .child(subtitle),
        )
}

pub(crate) fn progress(
    view: &AppView,
    snapshot: &Snapshot,
    theme: &Theme,
    smoke: bool,
    cx: &mut Context<AppView>,
) -> Div {
    progress_bars(
        view,
        "seek-track",
        snapshot,
        theme.muted,
        theme.primary,
        theme.muted_foreground,
        smoke,
        cx,
    )
}

/// Whether a progress bar trails smoke now, as `smoking` in `ui_player.go`
/// asks: the smoke experiment is on and music plays.
pub(crate) fn smoking(smoke: bool, snapshot: &Snapshot) -> bool {
    smoke && snapshot.playing && !snapshot.loading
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

fn progress_bars(
    view: &AppView,
    id: &'static str,
    snapshot: &Snapshot,
    track_colour: Hsla,
    fill_colour: Hsla,
    text_colour: Hsla,
    smoke: bool,
    cx: &mut Context<AppView>,
) -> Div {
    let held = view.scrub.is_some();
    let smoking = smoking(smoke, snapshot) && !held;
    let phase = snapshot.position.as_secs_f32();
    let total = snapshot.duration.as_millis() as i64;
    let shown = shown_position(snapshot.position, snapshot.duration, view.scrub);
    let position = (shown.as_millis() as i64).min(total);
    let ratio = if total > 0 {
        position as f32 / total as f32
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
    let group = SharedString::from(format!("scrub-{id}-group"));
    h_flex()
        .w_full()
        .gap_2()
        .items_center()
        .child(
            div()
                .w(px(34.))
                .text_size(px(10.5))
                .font_features(crate::tabular())
                .text_color(text_colour)
                .text_right()
                .child(clock(position)),
        )
        .child(
            div()
                .id(id)
                .group(group.clone())
                .relative()
                .flex_1()
                .h(px(14.))
                .flex()
                .items_center()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |view, event: &MouseDownEvent, _, cx| {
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
                        .top(px(1.))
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
                    bar.child(smoke_overlay(ratio, 14.0, phase, bass, fill_colour))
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
                .text_size(px(10.5))
                .font_features(crate::tabular())
                .text_color(text_colour)
                .child(clock(total)),
        )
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
            view.player.seek(seek_target(duration, ratio));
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

/// Lets go of a bar the pointer held: seeks once, where it was let go, as
/// `scrubState` in `ui_player.go` seeks on release rather than as it drags.
fn release_scrub(view: &mut AppView, duration: Duration, cx: &mut Context<AppView>) {
    if let Some(ratio) = view.scrub.take() {
        view.player.seek(seek_target(duration, ratio));
        cx.notify();
    }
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

fn right_controls(
    snapshot: &Snapshot,
    view: &AppView,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> Div {
    let muted = theme.muted_foreground;
    let hover = theme.muted;
    let lyrics_colour = if view.now_playing {
        theme.primary
    } else {
        muted
    };
    let has_track = snapshot.track.is_some();
    let lyrics_label = if snapshot
        .track
        .as_ref()
        .and_then(|track| track.show_id.as_deref())
        .is_some_and(|show| !show.is_empty())
    {
        view.t("About This Episode")
    } else {
        view.t("Lyrics")
    };
    let queue_label = view.t("Queue");
    let floating_on = view.settings.floating.enabled;
    let floating_label = view.t("Floating Lyrics");
    let floating_colour = if floating_on { theme.primary } else { muted };
    let floating_icon = if floating_on {
        IconName::Captions
    } else {
        IconName::CaptionsOff
    };
    h_flex()
        .flex_1()
        .flex_shrink(0.0)
        .justify_end()
        .items_center()
        .gap(px(4.))
        .child(
            div()
                .id("bar-lyrics")
                .flex()
                .items_center()
                .justify_center()
                .size(px(28.))
                .rounded(theme.radius)
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .aria_label(lyrics_label)
                .child(
                    Icon::new(IconName::AudioLines)
                        .size(px(16.))
                        .text_color(lyrics_colour),
                )
                .on_click(cx.listener(move |view, _, _, cx| {
                    if has_track {
                        view.show_now_playing();
                        view.now_pane = view.lyrics_pane_chosen();
                        cx.notify();
                    }
                })),
        )
        .child(
            div()
                .id("bar-queue")
                .flex()
                .items_center()
                .justify_center()
                .size(px(28.))
                .rounded(theme.radius)
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .aria_label(queue_label)
                .child(Icon::new(IconName::ListMusic).size(px(16.)).text_color(muted))
                .on_click(cx.listener(move |view, _, _, cx| {
                    if has_track {
                        view.show_now_playing();
                        view.now_pane = crate::now_playing::NowPane::Queue;
                        cx.notify();
                    }
                })),
        )
        .child(
            div()
                .id("bar-floating-lyrics")
                .flex()
                .items_center()
                .justify_center()
                .size(px(28.))
                .rounded(theme.radius)
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .aria_label(floating_label)
                .child(
                    Icon::new(floating_icon)
                        .size(px(16.))
                        .text_color(floating_colour),
                )
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.update_floating(cx, |s| s.enabled = !s.enabled);
                    cx.notify();
                })),
        )
        .child(volume_button(
            snapshot.volume,
            view.t("Volume"),
            theme,
            cx,
        ))
}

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

fn scroll_volume(view: &mut AppView, event: &ScrollEvent, cx: &mut Context<AppView>) {
    let current = view.player.snapshot().volume;
    let next = (current - volume_scroll(event)).clamp(0.0, 1.0);
    if (next - current).abs() > f32::EPSILON {
        view.set_volume(next, cx);
    }
}

fn volume_button(
    volume: f32,
    label: &'static str,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let hover = theme.muted;
    let icon_colour = theme.foreground.opacity(0.75);
    let entity = cx.entity();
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
                .rounded(theme.radius)
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .aria_label(label)
                .on_prepaint(move |bounds, _, cx| {
                    entity.update(cx, |view, _| view.volume_bounds = Some(bounds));
                })
                .on_click(cx.listener(|view, _, _, cx| {
                    view.volume_open = !view.volume_open;
                    cx.notify();
                }))
                .on_scroll(cx.listener(|view, event: &ScrollEvent, _, cx| {
                    scroll_volume(view, event, cx);
                    cx.notify();
                }))
                .child(
                    Icon::new(volume_icon(volume))
                        .size(px(16.))
                        .text_color(icon_colour),
                ),
        )
        .into_any_element()
}

/// A click anywhere while the speaker's popover is open puts it away.
fn volume_dismiss(cx: &mut Context<AppView>) -> AnyElement {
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
            cx.listener(|view, _: &MouseDownEvent, _, cx| {
                view.volume_open = false;
                view.volume_bounds = None;
                view.volume_pressed = false;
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
    cx: &mut Context<AppView>,
) -> AnyElement {
    let volume = volume.clamp(0.0, 1.0);
    let (fill, edge) = crate::sidebar::popover_colors(theme);
    let dark = theme.background.l < 0.5;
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
            cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                view.volume_pressed = true;
                if let Some(area) = down_bounds.get() {
                    view.set_volume(volume_at(event.position.y, area), cx);
                } else {
                    cx.notify();
                }
            }),
        )
        .on_mouse_move(cx.listener(move |view, event: &MouseMoveEvent, _, cx| {
            if event.dragging() {
                if let Some(area) = move_bounds.get() {
                    view.set_volume(volume_at(event.position.y, area), cx);
                }
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|view, _, _, cx| {
                if view.volume_pressed {
                    view.volume_pressed = false;
                    cx.notify();
                }
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|view, _, _, cx| {
                if view.volume_pressed {
                    view.volume_pressed = false;
                    cx.notify();
                }
            }),
        )
        .on_scroll(cx.listener(|view, event: &ScrollEvent, _, cx| {
            scroll_volume(view, event, cx);
            cx.notify();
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
        .rounded(px(12.))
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
                .text_size(px(11.))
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
