//! Mouse gesture, drag and hit-testing for the floating overlay.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum GestureKind {
    Move,
    ResizeTL,
    ResizeTR,
    ResizeBL,
    ResizeBR,
}


#[derive(Clone, Copy)]
pub(super) struct Gesture {
    pub(super) kind: GestureKind,
    pub(super) start_cursor: (i32, i32),
    pub(super) start_rect: (i32, i32, i32, i32),
}


/// One captured pointer-drag session on a value bar. While it is active the
/// same bar keeps receiving updates even when the pointer leaves its own
/// bounds (crosses the lyrics or the other bar), until the button is released.
#[derive(Clone, Copy)]
pub(super) struct BarDrag {
    pub(super) kind: BarKind,
    pub(super) bounds: Bounds<Pixels>,
    pub(super) vertical: bool,
}


/// Live state for an in-progress progress/volume drag. `live` is the current
/// pointer ratio and drives the bar's fill/thumb/wave every frame without
/// waiting for the throttled player commit; `pending` is the latest not-yet-
/// committed ratio, flushed on release. Seeking/setting volume on every
/// pointer move floods the player and repaints the whole overlay, so commits
/// are merged to ~10/s while dragging.
#[derive(Clone, Copy)]
pub(super) struct DragLive {
    pub(super) kind: BarKind,
    pub(super) live: f32,
    pub(super) pending: f32,
    pub(super) last_committed: f32,
    pub(super) last_at: Instant,
    pub(super) committed: bool,
    pub(super) released: bool,
    pub(super) released_at: Option<Instant>,
}


pub(super) fn ratio_in_axis(position: Point<Pixels>, area: Bounds<Pixels>, vertical: bool) -> f32 {
    let (origin, length, value, invert) = if vertical {
        (
            f32::from(area.origin.y),
            f32::from(area.size.height),
            f32::from(position.y),
            true,
        )
    } else {
        (
            f32::from(area.origin.x),
            f32::from(area.size.width),
            f32::from(position.x),
            false,
        )
    };
    if length <= 0.0 {
        return 0.0;
    }
    let r = ((value - origin) / length).clamp(0.0, 1.0);
    // Horizontal bars grow left -> right; vertical bars grow bottom -> top,
    // so both bars share the same visual starting point.
    if invert { 1.0 - r } else { r }
}


pub(super) fn resize_corner(
    id: &'static str,
    kind: GestureKind,
    top: bool,
    bottom: bool,
    left: bool,
    right: bool,
    cx: &mut Context<FloatingLyrics>,
) -> AnyElement {
    div()
        .id(id)
        .absolute()
        .w(px(14.))
        .h(px(14.))
        .when(top, |d| d.top(px(0.)))
        .when(bottom, |d| d.bottom(px(0.)))
        .when(left, |d| d.left(px(0.)))
        .when(right, |d| d.right(px(0.)))
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                if this.settings.locked {
                    return;
                }
                cx.stop_propagation();
                this.begin_gesture(kind, event, window);
            }),
        )
        .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
            this.update_gesture(event, window, cx);
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _event: &MouseUpEvent, _window, cx| {
                this.finish_gesture(cx);
            }),
        )
        .into_any_element()
}

#[allow(dead_code)]
pub(super) fn ratio_in(position: Point<Pixels>, area: Bounds<Pixels>) -> f32 {
    let width = f32::from(area.size.width);
    if width <= 0.0 {
        return 0.0;
    }
    ((f32::from(position.x) - f32::from(area.origin.x)) / width).clamp(0.0, 1.0)
}


pub(super) fn apply_floating_gesture(
    hwnd: isize,
    kind: GestureKind,
    start_rect: (i32, i32, i32, i32),
    dx: i32,
    dy: i32,
) {
    let (x0, y0, w0, h0) = start_rect;
    let min_w = 80;
    let min_h = 46;
    let (x, y, w, h) = match kind {
        GestureKind::Move => (x0 + dx, y0 + dy, w0, h0),
        GestureKind::ResizeBR => (x0, y0, (w0 + dx).max(min_w), (h0 + dy).max(min_h)),
        GestureKind::ResizeBL => {
            let w = (w0 - dx).max(min_w);
            (x0 + (w0 - w), y0, w, (h0 + dy).max(min_h))
        }
        GestureKind::ResizeTR => {
            let h = (h0 - dy).max(min_h);
            (x0, y0 + (h0 - h), (w0 + dx).max(min_w), h)
        }
        GestureKind::ResizeTL => {
            let w = (w0 - dx).max(min_w);
            let h = (h0 - dy).max(min_h);
            (x0 + (w0 - w), y0 + (h0 - h), w, h)
        }
    };
    jiyin_platform::move_floating_window(hwnd, x, y, w, h);
}
