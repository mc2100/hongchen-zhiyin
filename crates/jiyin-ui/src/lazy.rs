//! Viewport-aware cover loading shared by every page.
//!
//! Covers are only requested (and their decoded textures kept alive) while the
//! slot they belong to is close to the visible part of the window. A slot that
//! scrolls away falls back to the quiet placeholder, so switching pages,
//! opening a long playlist, or viewing a wall of hundreds of covers never
//! holds hundreds of textures at once. A cover that has just arrived fades in
//! over a couple of frames instead of popping in abruptly.

use crate::AppView;
use gpui_kit::component::*;
use gpui_kit::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

/// How far outside the window a cover may be before it starts loading, so it
/// is usually already there by the time it scrolls into view.
const MARGIN_X: f32 = 160.;
const MARGIN_Y: f32 = 300.;
/// Upper bound for remembered slots; a long session visiting many pages stays
/// tiny, and dropping the map only costs one placeholder frame.
const MAX_SLOTS: usize = 2048;

thread_local! {
    static NEAR: RefCell<HashMap<u64, bool>> = RefCell::new(HashMap::new());
    /// Whether a near slot's cover file exists, re-checked only when the
    /// artwork generation moves (a cover landed), so an animated page does
    /// not stat every cover's cache file on every frame.
    static READY: RefCell<HashMap<u64, bool>> = RefCell::new(HashMap::new());
    static READY_GEN: std::cell::Cell<u64> = const { std::cell::Cell::new(u64::MAX) };
    static VIEW: RefCell<Option<WeakEntity<AppView>>> = RefCell::new(None);
}

/// Which window's `cx.notify()` lazy slots should wake. Called on every render
/// of the main view so the weak handle always points at the live view.
pub(crate) fn bind_view(view: WeakEntity<AppView>) {
    VIEW.with(|slot| {
        *slot.borrow_mut() = Some(view);
    });
}

/// The size a cover occupies in the layout.
pub(crate) enum ArtSize {
    /// A square of this many logical pixels.
    Square(f32),
    /// Fill the parent (which is already sized and rounded).
    Full,
}

fn hash_slot(key: &str, url: &str, size: u32) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in key
        .as_bytes()
        .iter()
        .chain(std::iter::once(&0u8))
        .chain(url.as_bytes())
        .chain(std::iter::once(&0u8))
        .chain(size.to_le_bytes().iter())
    {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn is_near(bounds: Bounds<Pixels>, window: &Window) -> bool {
    let viewport = window.viewport_size();
    let vw = f32::from(viewport.width);
    let vh = f32::from(viewport.height);
    let x0 = f32::from(bounds.origin.x);
    let y0 = f32::from(bounds.origin.y);
    let x1 = x0 + f32::from(bounds.size.width);
    let y1 = y0 + f32::from(bounds.size.height);
    x1 >= -MARGIN_X && x0 <= vw + MARGIN_X && y1 >= -MARGIN_Y && y0 <= vh + MARGIN_Y
}

fn note_slot(hash: u64, near: bool, cx: &mut App) -> bool {
    let changed = NEAR.with(|map| {
        let mut map = map.borrow_mut();
        if map.len() > MAX_SLOTS {
            map.clear();
        }
        let old = map.insert(hash, near);
        old != Some(near)
    });
    if changed {
        // Wake the main view (so the next frame swaps in the cover), and ask
        // the window to draw one more frame regardless of whether that view
        // update could be taken while the frame is still being prepainted.
        // Without the unconditional refresh a still page (paused player) could
        // settle after the first placeholder frame and never ask for its
        // covers at all.
        let view = VIEW.with(|slot| slot.borrow().clone());
        if let Some(view) = view {
            let _ = view.update(cx, |_, cx| cx.notify());
        }
        cx.refresh_windows();
    }
    changed && near
}

/// A cover slot that loads only when near the viewport. `style` receives the
/// image source (a quiet note placeholder until the cover is on disk) and
/// should make the image fill this slot, e.g. `.size_full().rounded(px(8.))`.
///
/// `key` must be stable and unique per slot (not per URL): two different
/// slots showing the same cover are tracked independently.
pub(crate) fn art<F>(
    key: impl AsRef<str>,
    url: &str,
    size: u32,
    footprint: ArtSize,
    style: F,
) -> AnyElement
where
    F: FnOnce(ImageSource) -> AnyElement,
{
    let hash = hash_slot(key.as_ref(), url, size);
    let near = NEAR.with(|map| map.borrow().get(&hash).copied().unwrap_or(false));
    let generation = crate::artwork::generation();
    let ready = if !near || url.is_empty() {
        false
    } else {
        let stale = READY_GEN.with(|gen| {
            if gen.get() != generation {
                gen.set(generation);
                true
            } else {
                false
            }
        });
        READY.with(|ready| {
            let mut ready = ready.borrow_mut();
            if stale {
                ready.clear();
            }
            if let Some(&known) = ready.get(&hash) {
                return known;
            }
            let now_ready = crate::artwork::is_cached(url, size);
            if ready.len() > MAX_SLOTS {
                ready.clear();
            }
            ready.insert(hash, now_ready);
            now_ready
        })
    };
    let source = if near && !url.is_empty() {
        crate::artwork::artwork(url, size)
    } else {
        crate::artwork::placeholder_source()
    };
    let child = style(source);
    let slot = match footprint {
        ArtSize::Square(side) => div()
            .w(px(side))
            .h(px(side))
            .flex_shrink_0()
            .child(child),
        ArtSize::Full => div().size_full().child(child),
    };
    let url_for_paint = url.to_string();
    let slot = slot
        .id(("lazy-art", hash))
        .on_prepaint(move |bounds, window, cx| {
            let near = is_near(bounds, window);
            let started = note_slot(hash, near, cx);
            // Start the fetch right here on the first frame the slot is near,
            // instead of waiting for the next render to reach `artwork()`.
            if started && !url_for_paint.is_empty() {
                let _ = crate::artwork::artwork(&url_for_paint, size);
            }
        });
    if ready {
        // A one-shot opacity fade keyed by the slot: it plays once when the
        // cover lands (or when the slot comes back on screen) and then rests
        // at full opacity without scheduling more frames.
        slot.with_animation(
            ("lazy-art-fade", hash),
            Animation::new(Duration::from_millis(200))
                .with_easing(|t| 1. - (1. - t) * (1. - t)),
            |slot, progress| slot.opacity(progress),
        )
        .into_any_element()
    } else {
        slot.into_any_element()
    }
}

