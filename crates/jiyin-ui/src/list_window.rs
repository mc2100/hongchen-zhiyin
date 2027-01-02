//! Windows long uniform lists: only the rows in (or near) the view are built,
//! with spacers above and below keeping the list's height what the scroll
//! handle expects. Without this, a playlist of 900 songs built every row's
//! element tree (and asked for every cover) on each render, taking hundreds
//! of milliseconds and tens of megabytes for rows nobody sees.
//!
//! The list's top in the scroll content is learned from a zero-size
//! [`Probe`] element placed at the top of the list; `range` turns that into
//! the visible row range using the scroll offset and the scroll viewport.

use std::{
    cell::RefCell,
    collections::HashMap,
    panic::Location,
};

use gpui_kit::*;

thread_local! {
    /// Last measured top of each list, in unscrolled window coordinates.
    static TOPS: RefCell<HashMap<String, f32>> = RefCell::new(HashMap::new());
}

fn remember(token: &str, top: f32) {
    TOPS.with(|tops| {
        tops.borrow_mut().insert(token.to_owned(), top);
    });
}

fn recall(token: &str) -> Option<f32> {
    TOPS.with(|tops| tops.borrow().get(token).copied())
}

/// The row range to build for a list, with `overscan` rows on each side.
/// `lead` is the space between the probed top and the first row's top
/// (padding the probe cannot see). Returns `(start, end)`. Before the list's
/// top has been measured, the top screenful is built.
#[allow(clippy::too_many_arguments)]
pub fn range(
    token: &str,
    scroll_offset_y: f32,
    viewport_origin_y: f32,
    viewport_height: f32,
    row_height: f32,
    total: usize,
    overscan: usize,
    lead: f32,
) -> (usize, usize) {
    if total == 0 || row_height <= 0. {
        return (0, 0);
    }
    let vh = if viewport_height > 0. {
        viewport_height
    } else {
        760.
    };
    let Some(top) = recall(token) else {
        let rows = ((vh - lead) / row_height).ceil() as usize + overscan * 2 + 1;
        return (0, total.min(rows.max(1)));
    };
    // `top` already carries the window origin of the scroll viewport, so the
    // visible band in the same unscrolled coordinates starts at the
    // viewport's origin minus the scroll offset (which is negative when
    // scrolled down).
    let first_row = top + lead;
    let visible_top = viewport_origin_y - scroll_offset_y;
    let first = ((visible_top - first_row) / row_height).floor() as i64 - overscan as i64;
    let last = ((visible_top + vh - first_row) / row_height).ceil() as i64 + overscan as i64;
    let start = first.max(0) as usize;
    let end = (last.max(0) as usize).min(total);
    if end <= start {
        let start = start.min(total.saturating_sub(1));
        return (start, (start + 1).min(total));
    }
    (start, end)
}

/// A zero-size element pinned to all four edges of its (relatively
/// positioned) parent that records the parent's top in the scroll content.
pub struct Probe {
    token: String,
}

impl Probe {
    pub fn new(token: impl Into<String>) -> Self {
        Self {
            token: token.into(),
        }
    }
}

impl Element for Probe {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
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
        style.inset = gpui::Edges {
            top: px(0.).into(),
            right: px(0.).into(),
            bottom: px(0.).into(),
            left: px(0.).into(),
        };
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        _: &mut App,
    ) {
        // Inside a composited scroll layer the scroll offset is carried by
        // the layer, not by the prepaint bounds, so removing any element
        // offset leaves the list's place in the scroll content.
        let unscrolled = bounds.origin.y - window.element_offset().y;
        remember(&self.token, f32::from(unscrolled));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        _: &mut Window,
        _: &mut App,
    ) {
    }
}


#[cfg(test)]
mod tests {
    // Import the list helpers explicitly: a glob `use super::*` would pull in the
    // Kit's `test` macro and shadow Rust's built-in `#[test]`.
    use super::{range, remember};

    #[test]
    fn range_is_empty_when_there_are_no_rows_or_no_row_height() {
        assert_eq!(range("lw-empty", 0.0, 0.0, 800.0, 40.0, 0, 2, 0.0), (0, 0));
        assert_eq!(range("lw-noheight", 0.0, 0.0, 800.0, 0.0, 10, 2, 0.0), (0, 0));
    }

    #[test]
    fn range_builds_the_first_screenful_before_the_top_is_measured() {
        // A fresh token has no recorded top: the first viewportful is built,
        // clamped to the total.
        let (start, end) = range("lw-fresh", 0.0, 0.0, 200.0, 40.0, 5, 1, 0.0);
        assert_eq!(start, 0);
        assert!(end >= 1 && end <= 5);
        // A tiny total is clamped to that total.
        let (start, end) = range("lw-fresh2", 0.0, 0.0, 200.0, 40.0, 2, 3, 0.0);
        assert_eq!((start, end), (0, 2));
    }

    #[test]
    fn range_windows_the_visible_band_with_overscan() {
        // Record the list's top in unscrolled window coordinates.
        remember("lw-known", 0.0);
        // Viewport spans y=0..200; rows 40 px tall, two rows of overscan.
        let (start, end) = range("lw-known", 0.0, 0.0, 200.0, 40.0, 20, 2, 0.0);
        assert_eq!(start, 0);
        assert!(end >= 5 && end <= 20);
        // Scrolled 400 px down (offset negative in the unscrolled coordinate):
        // the visible band slides forward, still clamped to the total.
        let (start, end) = range("lw-known", -400.0, 0.0, 200.0, 40.0, 20, 2, 0.0);
        assert!(start >= 5);
        assert!(end > start && end <= 20);
    }

    #[test]
    fn range_keeps_a_single_row_when_the_band_is_degenerate() {
        remember("lw-degen", 100_000.0);
        let (start, end) = range("lw-degen", 0.0, 0.0, 200.0, 40.0, 5, 2, 0.0);
        assert!(end > start);
        assert!(start < 5);
        assert!(end <= 5);
    }
}