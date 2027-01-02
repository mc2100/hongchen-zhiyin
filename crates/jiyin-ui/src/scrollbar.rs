//! The bar a scroll area lays over itself, drawn as MyGo's scroll
//! containers draw theirs (`ui/scrollbar.go` in MyGo): a thumb 6 wide with
//! round ends, 3 in from the right of the box in a track 12 wide, shown
//! while the pointer is over the box or its thumb is held, hidden otherwise
//! unless the listener's always-on switch keeps it up; the track itself is
//! invisible; the thumb widens by 2 toward the content while held; a press
//! on the track pages toward the press.
//!
//! MyGo asks a container `e.hovers(id)` for the pointer; here the bar's
//! hitbox covers the whole box (behind nothing that blocks the mouse), so
//! `Hitbox::is_hovered` answers the same, and a press inside the right
//! 12 DIPs of the box pages or drags the thumb as there it would.

use std::{
    cell::Cell,
    panic::Location,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
};

use gpui_kit::base::{
    ScrollbarHandle as _, ScrollbarMode, ScrollbarMotion, ScrollbarStyles, ScrollbarTheme,
    Theme as BaseTheme,
};
use gpui_kit::component::*;
use gpui_kit::*;

/// How wide the bar's strip along the right edge of its box is: the 6 DIP
/// thumb with 3 DIP on either side, as MyGo's `TrackWidth` (thumb + 6).
pub const TRACK_WIDTH: f32 = 12.;
/// The right gutter every scroll area reserves so its bar (this overlay's
/// 12 DIP strip or GPUI's 16 DIP native scrollbar) never paints over rows,
/// buttons or inputs. Scroll content ends this far before the right edge.
pub const GUTTER: f32 = 20.;
/// The thumb's width at rest.
pub const THUMB_WIDTH: f32 = 6.;
/// The gap between the thumb and each end of the track.
const END_INSET: f32 = 2.;
/// The shortest the thumb gets.
const MIN_THUMB: f32 = 24.;
/// How much of the view a press on the track past the thumb pages by.
const PAGE_FACTOR: f32 = 0.9;

/// App-wide switch: when on, every self-drawn bar stays painted over a
/// scrollable area instead of waiting for the pointer or a drag. The app's
/// render / theme path keeps this in step with the saved setting.
static ALWAYS_VISIBLE: AtomicBool = AtomicBool::new(false);

/// Turns the always-on scrollbar switch on or off. Called from the settings /
/// theme path whenever the listener's choice changes.
pub fn set_always_visible(on: bool) {
    ALWAYS_VISIBLE.store(on, Ordering::Relaxed);
}

/// Whether the always-on switch is on.
pub fn always_visible() -> bool {
    ALWAYS_VISIBLE.load(Ordering::Relaxed)
}

/// Whether the bar is painted over an area. The area must scroll; once it
/// can, the bar shows while the always-on switch is on, the pointer is over
/// the box, or the thumb is held.
fn bar_visible(scrollable: bool, always: bool, hovered: bool, dragging: bool) -> bool {
    scrollable && (always || hovered || dragging)
}

/// Where the bar leaves room for bars that float over the box, as MyGo's
/// `ScrollView.ScrollbarInsets` does: a page starts its bar under the top
/// strip and ends it above the player bar.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct BarInsets {
    pub top: f32,
    pub bottom: f32,
    pub right: f32,
}

impl BarInsets {
    pub const fn new(top: f32, bottom: f32, right: f32) -> Self {
        Self { top, bottom, right }
    }
}

/// The bar of `handle`, laid over the box it is a child of (the element is
/// absolutely positioned and fills its parent), for the [`ScrollHandle`] of
/// the area that scrolls inside that parent.
pub fn vertical(
    id: impl Into<ElementId>,
    handle: &ScrollHandle,
    insets: BarInsets,
) -> ScrollbarOverlay {
    ScrollbarOverlay {
        id: id.into(),
        handle: handle.clone(),
        insets,
        on_dark: None,
    }
}

/// The scrollbar overlay element.
pub struct ScrollbarOverlay {
    id: ElementId,
    handle: ScrollHandle,
    insets: BarInsets,
    /// Draw the thumb light over a dark room whatever the app's theme is,
    /// for Now Playing, which is dark whatever the pages are.
    on_dark: Option<bool>,
}

impl ScrollbarOverlay {
    pub fn on_dark(mut self, dark: bool) -> Self {
        self.on_dark = Some(dark);
        self
    }
}

#[derive(Clone, Copy, Default)]
struct BarState {
    /// The pointer is over the box.
    hovered: bool,
    /// The thumb is being dragged.
    dragging: bool,
    /// Where the pointer was when the drag started.
    drag_start: Pixels,
    /// How far the area was scrolled when the drag started.
    drag_from: Pixels,
}

/// Where things lie, worked out from the box and the handle each time they
/// are asked for, as MyGo works them out from the box, the view and the
/// content.
#[derive(Clone, Copy)]
struct Metrics {
    /// The bar's box: 12 wide at the right edge of the scroll area, between
    /// the insets.
    track: Bounds<Pixels>,
    /// Height of the scroll viewport.
    view: Pixels,
    /// How far the area can scroll.
    reach: Pixels,
    /// Length of the thumb.
    thumb_len: Pixels,
    /// Where the thumb starts, from the top of the track.
    thumb_start: Pixels,
    /// How far the thumb can travel along the track.
    travel: Pixels,
    /// The content is taller than the view.
    scrollable: bool,
}

fn metrics(bounds: Bounds<Pixels>, insets: BarInsets, handle: &ScrollHandle) -> Metrics {
    let view = bounds.size.height.max(px(0.));
    let content = handle.content_size().height;
    let reach = (content - view).max(px(0.));
    let track_h = (bounds.size.height - px(insets.top) - px(insets.bottom)).max(px(0.));
    let inner = (track_h - px(END_INSET) * 2.0).max(px(0.));
    let ratio = if content > px(0.) {
        (view / content).min(1.0)
    } else {
        1.0
    };
    let thumb_len = (inner * ratio).max(px(MIN_THUMB)).min(inner);
    let travel = (inner - thumb_len).max(px(0.));
    let scrolled = (-handle.offset().y).clamp(px(0.), reach);
    let frac = if reach > px(0.) {
        (f32::from(scrolled) / f32::from(reach)).clamp(0., 1.)
    } else {
        0.
    };
    let thumb_start = px(END_INSET) + travel * frac;
    let track = Bounds::new(
        point(
            bounds.origin.x + bounds.size.width - px(TRACK_WIDTH + insets.right),
            bounds.origin.y + px(insets.top),
        ),
        size(px(TRACK_WIDTH), track_h),
    );
    let scrollable = content > view + px(0.5) && view > px(0.) && track_h > px(0.);
    Metrics {
        track,
        view,
        reach,
        thumb_len,
        thumb_start,
        travel,
        scrollable,
    }
}

/// The thumb's color: MyGo's dark theme draws it white at 35%, its light
/// theme black at 32%.
fn thumb_color(dark: bool) -> Hsla {
    if dark {
        Hsla::from(Rgba {
            r: 1.,
            g: 1.,
            b: 1.,
            a: 0.35,
        })
    } else {
        Hsla::from(Rgba {
            r: 0.,
            g: 0.,
            b: 0.,
            a: 0.32,
        })
    }
}

pub struct PrepaintState {
    /// The box the bar lies over (its parent's bounds).
    bounds: Bounds<Pixels>,
    state: Rc<Cell<BarState>>,
}

impl Element for ScrollbarOverlay {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.position = Position::Absolute;
        // Pinned to all four edges of the parent so it lies over the whole
        // box instead of taking a place in the parent's flex flow after the
        // area that scrolls.
        style.inset = gpui::Edges {
            top: px(0.).into(),
            right: px(0.).into(),
            bottom: px(0.).into(),
            left: px(0.).into(),
        };
        // No size of its own: pinned to all four edges, it is exactly the
        // parent's box, as an `inset: 0` child is on the web.
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let state = window
            .use_state(cx, |_, _| Rc::new(Cell::new(BarState::default())))
            .read(cx)
            .clone();
        // Whether the pointer is over the box comes only from the move events
        // themselves (`MouseMove` / `MouseExit` below), whose position lies in
        // the box or not. Reading `window.mouse_position()` here would tie the
        // whole view to the pointer: the fast renderer would then rebuild the
        // entire tree on every mouse move, several milliseconds a frame just
        // to move the cursor. A view that appears under a still pointer shows
        // its bar on the next move.
        PrepaintState { bounds, state }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let bounds = prepaint.bounds;
        let state = prepaint.state.clone();
        let handle = self.handle.clone();
        let insets = self.insets;
        let on_dark = self.on_dark;
        let view_id = window.current_view();
        let geom = metrics(bounds, insets, &handle);
        let inner = state.get();
        let visible = bar_visible(
            geom.scrollable,
            always_visible(),
            inner.hovered,
            inner.dragging,
        );
        let dark = on_dark.unwrap_or_else(|| cx.theme().is_dark());

        if visible {
            // Held, the thumb widens 2 toward the content, staying put at
            // its outer edge, its round ends growing by one, as MyGo's
            // `ThumbStyle` does for `dragging`.
            let (x, width, radius) = if inner.dragging && px(THUMB_WIDTH + 2.) <= px(TRACK_WIDTH) {
                (
                    px((TRACK_WIDTH - THUMB_WIDTH) / 2. - 2.),
                    px(THUMB_WIDTH + 2.),
                    px(THUMB_WIDTH / 2. + 1.),
                )
            } else {
                (
                    px((TRACK_WIDTH - THUMB_WIDTH) / 2.),
                    px(THUMB_WIDTH),
                    px(THUMB_WIDTH / 2.),
                )
            };
            let thumb = Bounds::new(
                point(geom.track.origin.x + x, geom.track.origin.y + geom.thumb_start),
                size(width, geom.thumb_len),
            );
            window.paint_quad(fill(thumb, thumb_color(dark)).corner_radii(radius));
        }

        // The pointer entering or leaving the box raises or lowers the bar:
        // MyGo shows it while `e.hovers(id)`, without a fade.
        window.on_mouse_event({
            let state = state.clone();
            move |event: &MouseMoveEvent, phase, _, cx| {
                if !phase.bubble() {
                    return;
                }
                let mut inner = state.get();
                // A drag keeps the bar up wherever the pointer goes.
                if inner.dragging {
                    return;
                }
                let hovered = bounds.contains(&event.position);
                if inner.hovered != hovered {
                    inner.hovered = hovered;
                    state.set(inner);
                    cx.notify(view_id);
                }
            }
        });

        // The pointer leaving the window lowers the bar too (no move event
        // comes for the last stretch out of the window).
        window.on_mouse_event({
            let state = state.clone();
            move |_: &MouseExitEvent, phase, _, cx| {
                if !phase.bubble() {
                    return;
                }
                let mut inner = state.get();
                if inner.hovered && !inner.dragging {
                    inner.hovered = false;
                    state.set(inner);
                    cx.notify(view_id);
                }
            }
        });

        // Scrolling moves the thumb: the bar is a sibling of the area that
        // scrolls, so it repaints with it.
        window.on_mouse_event({
            let handle = handle.clone();
            move |event: &ScrollEvent, phase, _, cx| {
                if phase.bubble() && bounds.contains(&event.position) {
                    let _ = handle.offset();
                    cx.notify(view_id);
                }
            }
        });

        // A press on the bar: on the thumb it takes hold of it; on the track
        // it pages toward the press, as MyGo's pointer-down on a bar does.
        window.on_mouse_event({
            let state = state.clone();
            let handle = handle.clone();
            move |event: &MouseDownEvent, phase, window, cx| {
                if !phase.bubble() || event.button != MouseButton::Left {
                    return;
                }
                let geom = metrics(bounds, insets, &handle);
                if !geom.scrollable {
                    return;
                }
                let mut inner = state.get();
                if !(bounds.contains(&event.position) || inner.dragging) {
                    return;
                }
                if !geom.track.contains(&event.position) {
                    return;
                }
                // The bar has the press; nothing under it does.
                cx.stop_propagation();
                window.prevent_default();
                let along = event.position.y - geom.track.origin.y;
                let thumb_end = geom.thumb_start + geom.thumb_len;
                if along >= geom.thumb_start && along <= thumb_end {
                    inner.hovered = true;
                    inner.dragging = true;
                    inner.drag_start = event.position.y;
                    inner.drag_from = (-handle.offset().y).clamp(px(0.), geom.reach);
                    state.set(inner);
                    handle.start_drag();
                    cx.notify(view_id);
                } else {
                    let cur = (-handle.offset().y).clamp(px(0.), geom.reach);
                    let page = geom.view * PAGE_FACTOR;
                    let target = if along < geom.thumb_start {
                        (cur - page).max(px(0.))
                    } else {
                        (cur + page).min(geom.reach)
                    };
                    let off = handle.offset();
                    handle.set_offset(point(off.x, -target));
                    cx.notify(view_id);
                }
            }
        });

        // Dragging the thumb follows the pointer along the track.
        window.on_mouse_event({
            let state = state.clone();
            let handle = handle.clone();
            move |event: &MouseMoveEvent, phase, _, cx| {
                if !phase.bubble() {
                    return;
                }
                let inner = state.get();
                if !inner.dragging {
                    return;
                }
                cx.stop_propagation();
                if !event.dragging() {
                    return;
                }
                let geom = metrics(bounds, insets, &handle);
                if geom.travel <= px(0.) {
                    return;
                }
                let delta = event.position.y - inner.drag_start;
                let scrolled = (inner.drag_from + delta / geom.travel * geom.reach)
                    .clamp(px(0.), geom.reach);
                let off = handle.offset();
                let next = point(off.x, -scrolled);
                if next != off {
                    handle.set_offset(next);
                    cx.notify(view_id);
                }
            }
        });

        // Letting go ends the drag where the pointer was let go.
        window.on_mouse_event({
            let state = state.clone();
            let handle = handle.clone();
            move |event: &MouseUpEvent, phase, _, cx| {
                if !phase.bubble() || event.button != MouseButton::Left {
                    return;
                }
                let inner = state.get();
                if !inner.dragging {
                    return;
                }
                let geom = metrics(bounds, insets, &handle);
                if geom.travel > px(0.) {
                    let delta = event.position.y - inner.drag_start;
                    let scrolled = (inner.drag_from + delta / geom.travel * geom.reach)
                        .clamp(px(0.), geom.reach);
                    let off = handle.offset();
                    handle.set_offset(point(off.x, -scrolled));
                }
                handle.end_drag();
                let mut done = state.get();
                done.dragging = false;
                done.hovered = bounds.contains(&event.position);
                state.set(done);
                cx.notify(view_id);
            }
        });
    }
}

/// Styles the kit's own scrollbars (in dialogs and other kit drawers) as
/// MyGo draws its bars, so anything left of them matches the app's.
pub fn install_theme(cx: &mut App, dark: bool) {
    let color = thumb_color(dark);
    let track = |s: gpui_kit::base::ScrollbarTrackStyle| {
        s.bg(gpui::transparent_black())
            .border_color(gpui::transparent_black())
            .width(px(TRACK_WIDTH))
    };
    let thumb = |s: gpui_kit::base::ScrollbarThumbStyle| {
        s.bg(color)
            .width(px(THUMB_WIDTH))
            .inset(px((TRACK_WIDTH - THUMB_WIDTH) / 2.))
            .radius(px(THUMB_WIDTH / 2.))
            .min_length(px(MIN_THUMB))
    };
    let styles = ScrollbarStyles::default()
        .track(track)
        .track_hover(track)
        .track_active(track)
        .thumb(thumb)
        // Hovering the bar only colors it in MyGo, where Hover is Thumb;
        // so it keeps its width here too.
        .thumb_hover(thumb)
        .thumb_active(|s| {
            s.bg(color)
                .width(px(THUMB_WIDTH + 2.))
                .inset(px((TRACK_WIDTH - THUMB_WIDTH) / 2.))
                .radius(px(THUMB_WIDTH / 2. + 1.))
                .min_length(px(MIN_THUMB))
        });
    BaseTheme::global_mut(cx).scrollbar = ScrollbarTheme::new()
        .with_mode(ScrollbarMode::Hover)
        .with_motion(ScrollbarMotion::default())
        .with_styles(styles);
}

#[cfg(test)]
mod tests {
    // The module's `use super::*` re-exports the gpui Kit glob, which carries
    // GPUI's own `test` attribute macro under test-support. Re-import the
    // built-in one here so `#[test]` resolves to Rust's harness instead of
    // the Kit macro, which would expand itself into an endless recursion.
    use std::prelude::v1::test;

    use super::*;

    #[test]
    fn bar_is_never_painted_over_an_area_that_cannot_scroll() {
        // Not scrollable: hidden however the switch, hover and drag stand.
        for always in [false, true] {
            for hovered in [false, true] {
                for dragging in [false, true] {
                    assert!(!bar_visible(false, always, hovered, dragging));
                }
            }
        }
    }

    #[test]
    fn bar_follows_hover_or_drag_until_the_always_switch_is_on() {
        // Off: hover or a held thumb keeps it up, otherwise it hides.
        assert!(!bar_visible(true, false, false, false));
        assert!(bar_visible(true, false, true, false));
        assert!(bar_visible(true, false, false, true));
        // On: the bar stays up without hover or drag.
        assert!(bar_visible(true, true, false, false));
        assert!(bar_visible(true, true, true, false));
        assert!(bar_visible(true, true, false, true));
    }

    #[test]
    fn the_global_switch_round_trips_through_accessors() {
        let before = always_visible();
        set_always_visible(true);
        assert!(always_visible());
        set_always_visible(false);
        assert!(!always_visible());
        set_always_visible(before);
        assert_eq!(always_visible(), before);
    }
}