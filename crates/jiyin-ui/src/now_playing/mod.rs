//! Now Playing: the track large, its words or what plays next beside it, and
//! the controls under them, as `ui_nowplaying.go` draws it: the cover sails out
//! of the bar into a column on the left, the lyrics or the queue keep the room
//! beside it, and the tabs sit over both.

use crate::home;
use crate::i18n;
use crate::player_bar;
use crate::settings::{hv_get, Language, PlayerStyle, StageStyle};
use crate::stage_effects::{StageFrame, StageLayers, StageStatus};
use crate::tokens::{
    FONT_BODY, FONT_BODY_SM, FONT_CAPTION, FONT_HERO, FONT_META, FONT_TITLE, RADIUS_1, RADIUS_2,
    RADIUS_3, RADIUS_4,
};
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
use std::time::{Duration, Instant};

mod comments;
mod info;
mod light_stage;
mod light_stage_view;
mod lyrics;
mod queue;

pub(crate) use comments::*;
pub(crate) use info::*;
pub(crate) use light_stage::*;
pub(crate) use light_stage_view::*;
pub(crate) use lyrics::*;
pub(crate) use queue::*;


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
    // Heavy stage also syncs at render time so toggling the switch in settings
    // reacts immediately; its chosen Folia backdrop fills the stage viewport.
    view.window_scale = window.scale_factor();
    // The heavy stage is a full-window Folia canvas parked directly beneath
    // this transparent window; the untouched Now Playing chrome floats above.
    view.stage_view_rect = Some((0.0, 0.0, width, height));
    let heavy_sync_hue = cx.theme().primary.h * 360.0;
    view.sync_heavy_stage(&snapshot, heavy_sync_hue, cx);
    // 舞台页已还原为 v0.1.0 备份里的原始样式：不再用重型舞台的独立背景覆盖
    // 播放页统一背景，避免舞台和歌词/歌词墙/评论区风格割裂。
    let heavy_selected = view.settings.floating.heavy_stage
        && crate::style_pack::stage_available();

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
        // In heavy mode the light native stage is not rendered at all. While
        // WebView2 starts (or re-enters the Stage tab), show Folia's own dark
        // canvas colour instead of flashing the light stage; once transparent
        // the main window shows the real Folia surface directly below it.
        NowPane::Stage if heavy_selected && view.main_transparent => {
            // The heavy stage keeps the exact same Now Playing layout as the
            // native stage: top bar + tabs above, and the original bottom
            // playback bar (scrubber, cover, transport, clock) as the last
            // flex child. Only the stage viewport itself is left empty so the
            // full-window Folia WebView2 canvas below shows through.
            // Until the host has painted (`main_transparent`), the native
            // light stage stays fully drawn underneath the opaque window, so
            // there is no dark placeholder / loading flash.
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .relative()
                .child(div().flex_1().min_h_0().w_full())
                .child(stage_bar(view, &snapshot, &player, &dark, cx))
                .into_any_element()
        }
        NowPane::Stage => stage(view, &snapshot, &player, &dark, lang, width, cx),
        NowPane::Wall => wall(
            view, &snapshot, &player, &dark, lang, width, height, window, cx,
        ),
        NowPane::Lyrics | NowPane::Queue | NowPane::Show | NowPane::Comments => body(
            view, &snapshot, &player, &dark, lang, image, cover, side, pad_x, height, window, cx,
        ),
    };

    let stage_ui_op = 1.0;
    let stage_glass = false;
    // With the heavy stage, the entire Now Playing chrome (top bar, window
    // buttons, tabs, transport bar) floats over the full-window Folia canvas
    // and fades out as one when the pointer leaves or goes idle.
    let heavy_chrome = view.main_transparent;
    let ui_reveal = if heavy_chrome { view.np_reveal } else { 1.0 };
    let tabs = h_flex()
        .relative()
        .absolute()
        .top(px(TOP_BAR_HEIGHT))
        .left(px(pad_x))
        .right(px(pad_x))
        .h(px(NP_TABS_HEIGHT))
        .gap(px(6.))
        .items_center()
        .opacity(view.np_reveal * stage_ui_op)
        .when(stage_glass && view.now_pane == NowPane::Stage, |r| {
            r.px(px(10.)).py(px(4.)).rounded(px(14.)).bg(rgba(0xFFFFFF14)).border(px(1.)).border_color(rgba(0xFFFFFF26))
        })
        .child(pane_tabs(episode, can_comments, comment_count, view, cx))
        .when(view.now_pane == NowPane::Stage, |row| {
            if heavy_selected {
                row.child(div().flex_1())
                    .child(heavy_bg_style_button(view, cx))
                    .child(heavy_lyric_style_button(view, cx))
                    .child(heavy_tune_button(view, height, window, cx))
                    .child(heavy_quality_button(view, cx))
                    .child(stage_mode_button(view, cx))
            } else {
                row.child(div().flex_1())
                    .child(stage_style_button(view, cx))
                    .child(stage_mode_button(view, cx))
            }
        });

    // The phase comes from the monotonic backdrop clock and the backdrop is
    // painted by the independent `LightStageView` child entity. Its snapshot
    // and dirty mark must be pushed OUTSIDE the parent render pass (the
    // display-frame callback does it before notifying AppView); a notify made
    // while the parent is being drawn is cleared at the end of that frame by
    // gpui-fast retained views, which would leave the child on the slow timer.
    view.light_stage_size = (width, height);
    let light_stage = view.light_stage_view.clone();
    let light_stage_covered = view.light_stage_covered();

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
        .when(!view.main_transparent, |d| d.bg(ink.opacity(card_ink)))
        .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
            view.set_np_pointer(*hovered, cx);
        }))
        // While the heavy stage chrome is faded out, a click only wakes the
        // UI instead of landing on an invisible tab or transport button.
        .capture_any_mouse_down(cx.listener(|view, _: &MouseDownEvent, _, cx| {
            if view.folia_stage_active() && view.np_reveal < 0.01 {
                view.np_move_at = Instant::now();
                view.np_reveal = 1.0;
                view.np_reveal_gen += 1;
                cx.notify();
                cx.stop_propagation();
            }
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, event: &MouseDownEvent, _, _| {
                if !view.now_playing {
                    return;
                }
                // The WebView2 host stays parked behind this opaque window
                // while the page is pulled, so the card follows the pointer
                // with the same dark surface and spring as the other panes.
                let y = f32::from(event.position.y);
                // Only the top strip pulls the page down, so clicks on the
                // comments, lyrics and cover never leave a stale drag behind.
                if y > TOP_BAR_HEIGHT + 12. {
                    return;
                }
                view.now_pull_start = Some(y);
                view.now_held = false;
                view.now_pull_v = 0.0;
                view.now_pull_last = Some((std::time::Instant::now(), y));
            }),
        )
        .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, window, cx| {
            if view.now_pull_start.is_none() && !view.now_held {
                return;
            }
            if !event.dragging() {
                // The button was let go where the mouse-up never reached us.
                release_now_pull(view, window, cx);
                return;
            }
            if view.scrub.is_some() {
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
            let height = f32::from(window.viewport_size().height);
            // Pulled up, it gives less and less; dragged down, it stops at
            // the window's bottom edge.
            let pull = if dy >= 0.0 { dy } else { dy * 0.35 };
            view.now_pull = pull.clamp(-height * 0.4, height);
            let now = std::time::Instant::now();
            if let Some((at, last_y)) = view.now_pull_last {
                let dt = now.duration_since(at).as_secs_f32();
                if dt > 0.001 {
                    view.now_pull_v = (y - last_y) / dt;
                }
            }
            view.now_pull_last = Some((now, y));
            // Dragging it most of the way down closes it right there, so it
            // can never stick at the bottom waiting for a release outside.
            if view.now_pull >= height * 0.38 {
                view.now_pull_start = None;
                view.now_held = false;
                view.now_pull_v = 0.0;
                view.now_playing = false;
                view.start_now_animation(cx);
            }
            cx.notify();
        }))
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|view, _: &MouseUpEvent, window, cx| {
                release_now_pull(view, window, cx);
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|view, _: &MouseUpEvent, window, cx| {
                release_now_pull(view, window, cx);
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
                .when(
                    !view.main_transparent && !light_stage_covered,
                    |d| d.child(light_stage),
                ),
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
                .opacity(ui_reveal)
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
                                .opacity(if heavy_chrome { 1.0 } else { view.np_reveal * stage_ui_op })
                                .when(stage_glass && view.now_pane == NowPane::Stage, |d| d.bg(rgba(0xFFFFFF12)))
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

        .on_mouse_move(cx.listener(|view, _: &MouseMoveEvent, _window, cx| {
            view.np_move_at = Instant::now();
            if view.np_reveal < 0.999 {
                view.np_reveal = 1.0;
                view.np_reveal_gen += 1;
                cx.notify();
            }
        }))        .into_any_element()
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
    _height: f32,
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
                        .text_size(px(FONT_CAPTION))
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
                        .text_size(px(FONT_CAPTION))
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
            NowPane::Lyrics => view.lyrics_pane_view.clone().into_any_element(),
            NowPane::Show => show_pane(snapshot, lang, view),
            NowPane::Comments => comments_pane(view, theme, lang, window, cx),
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
            let selected = view.now_pane == pane
                || (pane == NowPane::Stage && view.pending_heavy_stage);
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
                .text_size(px(FONT_BODY_SM))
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
                .pr(px(crate::scrollbar::GUTTER))
                .pb(px(48.))
                .track_scroll(&view.show_scroll)
                .overflow_y_scroll()
                .child(
                    div()
                        .text_size(px(FONT_BODY))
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


/// Ends a pull-down gesture once the pointer is released, wherever it is.
fn release_now_pull(view: &mut AppView, window: &Window, cx: &mut Context<AppView>) {
    if view.now_pull_start.take().is_none() && !view.now_held {
        return;
    }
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


#[cfg(test)]
mod tests {
    // Import helpers explicitly: a glob `use super::*` would pull in the Kit's
    // `test` macro and shadow Rust's built-in `#[test]`.
    use super::{
        cover_release, np_bloom, panes, ratio_at, reveal_step, rise_at, settle_step,
        slide_step, smoothstep, swipe_offset, swipe_release, CoverRelease, NowPane,
    };
    use gpui_kit::{point, px, size, Bounds};

    #[test]
    fn smoothstep_ramps_between_the_edges() {
        let cases: [(f32, f32, f32, f32); 6] = [
            (0.0, 1.0, -1.0, 0.0),
            (0.0, 1.0, 0.0, 0.0),
            (0.0, 1.0, 0.5, 0.5),
            (0.0, 1.0, 1.0, 1.0),
            (0.0, 1.0, 2.0, 1.0),
            // Degenerate equal edges: anything at/above b reads 1.
            (0.5, 0.5, 0.5, 1.0),
        ];
        for (a, b, x, want) in cases {
            assert!((smoothstep(a, b, x) - want).abs() < 1e-6, "smoothstep({a},{b},{x})");
        }
    }

    #[test]
    fn np_bloom_only_fades_when_growing_and_not_reduced() {
        let (ink, bloom) = np_bloom(0.2, true, false);
        assert!(ink > 0.0 && ink < 1.0);
        assert!(bloom > 0.0 && bloom < 1.0);
        // Reduce motion, already open, or non-growing keeps full opacity.
        assert_eq!(np_bloom(0.5, true, true), (1.0, 1.0));
        assert_eq!(np_bloom(0.5, false, false), (1.0, 1.0));
        assert_eq!(np_bloom(1.0, true, false), (1.0, 1.0));
    }

    #[test]
    fn cover_release_reads_offset_and_flick() {
        // CoverRelease carries no PartialEq/Debug, so match on the variant.
        let cases: [(f32, f32, f32, &str); 7] = [
            (-40.0, 0.0, 100.0, "next"),
            (40.0, 0.0, 100.0, "prev"),
            // A flick only counts once the offset also passes the small side.
            (-20.0, -300.0, 100.0, "next"),
            (20.0, 300.0, 100.0, "prev"),
            (-5.0, 0.0, 100.0, "settle"),
            (5.0, 0.0, 100.0, "settle"),
            (-5.0, -300.0, 100.0, "settle"),
        ];
        for (offset, velocity, size, want) in cases {
            let got = cover_release(offset, velocity, size);
            let ok = match want {
                "next" => matches!(got, CoverRelease::Next),
                "prev" => matches!(got, CoverRelease::Prev),
                _ => matches!(got, CoverRelease::Settle),
            };
            assert!(ok, "cover_release({offset},{velocity},{size})");
        }
    }

    #[test]
    fn swipe_offset_rubber_bands_past_the_edge() {
        // Inside half the size the swipe passes through unchanged.
        assert!((swipe_offset(10.0, 100.0) - 10.0).abs() < 1e-6);
        assert!((swipe_offset(-10.0, 100.0) - (-10.0)).abs() < 1e-6);
        // Beyond the edge, the excess eases to 30%.
        let out = swipe_offset(80.0, 100.0);
        assert!(out > 50.0 && out < 80.0);
        let neg = swipe_offset(-80.0, 100.0);
        assert!(neg < -50.0 && neg > -80.0);
    }

    #[test]
    fn swipe_release_past_thirty_percent_changes_song() {
        assert!(matches!(swipe_release(-31.0, 100.0), CoverRelease::Next));
        assert!(matches!(swipe_release(31.0, 100.0), CoverRelease::Prev));
        assert!(matches!(swipe_release(-29.0, 100.0), CoverRelease::Settle));
        assert!(matches!(swipe_release(29.0, 100.0), CoverRelease::Settle));
    }

    #[test]
    fn rise_at_staggers_the_parts_and_lands_at_one() {
        let (opacity, lift) = rise_at(1.0, 1.0);
        assert_eq!(opacity, 1.0);
        assert_eq!(lift, 0.0);
        let (early, _) = rise_at(0.0, 1.0);
        assert_eq!(early, 0.0);
        // A later part starts later but still reaches full opacity.
        let (first, _) = rise_at(0.6, 1.0);
        let (fourth, _) = rise_at(0.6, 4.0);
        assert!(first > fourth);
        let (late, _) = rise_at(0.999, 4.0);
        assert!(late > 0.99);
    }

    #[test]
    fn reveal_step_heads_toward_the_target_within_the_gap() {
        let step = 0.016 / 0.2;
        assert!((reveal_step(0.2, 0.8, 0.016) - (0.2 + step)).abs() < 1e-6);
        assert!((reveal_step(0.8, 0.2, 0.016) - (0.8 - step)).abs() < 1e-6);
        // Already at the target it stays put.
        assert_eq!(reveal_step(0.8, 0.8, 0.016), 0.8);
        // A single long step still only moves part of the way.
        let up = reveal_step(0.0, 1.0, 1.0);
        assert!(up > 0.0 && up < 1.0);
        let down = reveal_step(1.0, 0.0, 1.0);
        assert!(down > 0.0 && down < 1.0);
    }

    #[test]
    fn settle_and_slide_steps_rest_when_close_enough() {
        assert_eq!(settle_step(0.0, 0.0, 0.016), (0.0, 0.0));
        assert_eq!(slide_step(0.0, 0.0, 0.016), (0.0, 0.0));
        // A large offset still advances on the next step.
        let (o, v) = settle_step(10.0, 0.0, 0.016);
        assert!(o.abs() > 0.0 && v.abs() > 0.0);
    }

    #[test]
    fn ratio_at_clamps_to_the_bar() {
        let area = Bounds::new(point(px(10.), px(0.)), size(px(100.), px(20.)));
        assert!((ratio_at(point(px(30.), px(0.)), area) - 0.2).abs() < 1e-6);
        assert_eq!(ratio_at(point(px(-50.), px(0.)), area), 0.0);
        assert_eq!(ratio_at(point(px(200.), px(0.)), area), 1.0);
        // A zero-width bar reports 0 rather than dividing by zero.
        let zero = Bounds::new(point(px(0.), px(0.)), size(px(0.), px(20.)));
        assert_eq!(ratio_at(point(px(5.), px(0.)), zero), 0.0);
    }

    #[test]
    fn panes_follow_episode_and_comment_flags() {
        let song = panes(false, false);
        assert_eq!(song.len(), 4);
        assert!(song.iter().any(|(p, _)| *p == NowPane::Lyrics));
        let episode = panes(true, false);
        assert_eq!(episode.len(), 2);
        assert!(episode.iter().any(|(p, _)| *p == NowPane::Show));
        let with_comments = panes(false, true);
        assert!(with_comments.iter().any(|(p, _)| *p == NowPane::Comments));
        assert_eq!(with_comments.len(), 5);
    }
}
