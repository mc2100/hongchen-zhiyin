//! Render entry points and window bodies for the floating overlay.

use super::*;

pub(super) fn overlay_options(settings: &FloatingSettings, cx: &mut App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(window_bounds_from_settings(settings, cx))),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        app_owns_titlebar_drag: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..WindowOptions::default()
    }
}


pub(super) fn hotzone_options(settings: &FloatingSettings, cx: &mut App) -> WindowOptions {
    // The unlock icon always sits in the exact centre of the toolbar band.
    let hot_size = 44.0_f32;
    let b = window_bounds_from_settings(settings, cx);
    let (ax, ay) = toolbar_unlock_anchor(settings);
    let x = f32::from(b.origin.x) + ax - hot_size / 2.0;
    let y = f32::from(b.origin.y) + ay - hot_size / 2.0;
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(x), px(y)),
            size: size(px(hot_size), px(hot_size)),
        })),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        app_owns_titlebar_drag: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..WindowOptions::default()
    }
}


pub(super) fn toolbar_button<F>(
    id: &'static str,
    size: f32,
    icon: IconName,
    rotate_half: bool,
    color: Hsla,
    active: bool,
    on_click: F,
    cx: &mut Context<FloatingLyrics>,
) -> AnyElement
where
    F: Fn(&mut FloatingLyrics, &ClickEvent, &mut Window, &mut Context<FloatingLyrics>) + 'static,
{
    let icon_px = (size * 0.6).clamp(6.0, 14.0);
    let mut glyph = Icon::new(icon).size(px(icon_px)).text_color(color);
    if rotate_half {
        glyph = glyph.rotate(radians(std::f32::consts::PI));
    }
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px((size * 0.25).clamp(2.0, 6.0)))
        .cursor_pointer()
        .when(active, |d| d.bg(rgba(0xFFFFFF33)))
        .hover(|d| d.bg(rgba(0xFFFFFF22)))
        .child(glyph)
        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.stop_propagation()))
        .on_click(cx.listener(on_click))
        .into_any_element()
}


/// A thick progress or volume bar that runs the full length of the toolbar.
/// Horizontal fills left to right; vertical fills bottom to top. Only rendered
/// (and interactive) while the toolbar is visible. Every visual style is
/// drawn natively on one canvas; hit-testing stays unchanged.
pub(super) fn slider_bar(
    id: &'static str,
    kind: BarKind,
    vertical: bool,
    ratio: f32,
    style: FloatingSettings,
    fg: Hsla,
    time: f32,
    energy: f32,
    playing: bool,
    window_dragging: Rc<Cell<bool>>,
    bar_drag: Rc<RefCell<Option<BarDrag>>>,
    drag_live: Rc<RefCell<Option<DragLive>>>,
    cx: &mut Context<FloatingLyrics>,
) -> AnyElement
{
    let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
    // The canvas owns visual thickness + reserved effect padding, so glows,
    // ripples, thumbs and bubbles are never clipped by the window edge.
    let thick = bar_total_cross(&style, kind);
    let b1 = bounds.clone();
    let drag_1 = bar_drag.clone();
    let live_1 = drag_live.clone();
    let ratio = ratio.clamp(0.0, 1.0);
    let bounds_for_paint = bounds.clone();
    let paint_style = style.clone();
    div()
        .id(id)
        .relative()
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .when(vertical, |d| d.h_full().w(px(thick)))
        .when(!vertical, |d| d.w_full().h(px(thick)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                if window_dragging.get() {
                    return;
                }
                if let Some(area) = b1.get() {
                    // Capture this bar for the entire press-drag-release
                    // gesture. OS mouse capture + root handlers + ticker
                    // polling keep feeding this exact bar even when the
                    // pointer crosses the other bar, the lyrics or leaves the
                    // overlay until the button is finally released.
                    if let Some(hwnd) = window_hwnd(window) {
                        jiyin_platform::capture_floating_mouse(hwnd);
                    }
                    *drag_1.borrow_mut() = Some(BarDrag { kind, bounds: area, vertical });
                    this.gesture = None;
                    let r = ratio_in_axis(event.position, area, vertical);
                    // Store the local preview ratio immediately; the bar repaints
                    // from this live value. The player commit goes through the
                    // throttled apply_bar_drag path, not on this press.
                    *live_1.borrow_mut() = Some(DragLive {
                        kind,
                        live: r,
                        pending: r,
                        last_committed: r,
                        last_at: Instant::now(),
                        committed: false,
                        released: false,
                        released_at: None,
                    });
                    this.last_activity = Instant::now();
                    cx.notify();
                }
            }),
        )
        .child(
            canvas(
                move |area, _, _| bounds_for_paint.set(Some(area)),
                move |area, _, window, _| {
                    paint_bar(window, area, id, kind, vertical, ratio, &paint_style, fg, time, energy, playing);
                },
            )
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full(),
        )
        .into_any_element()
}

/// The overlay itself: lyrics, two-state background, border, border-side
/// toolbar, full-length progress and volume bars, and the corner resize grip.
pub struct FloatingLyrics {
    pub(super) app: Entity<AppView>,
    pub(super) hwnd: Option<isize>,
    pub(super) settings: FloatingSettings,
    pub(super) hovered: bool,
    pub(super) hide_at: Option<Instant>,
    /// Last moment the pointer/drag interacted with the unlocked overlay,
    /// used by the optional auto-relock countdown.
    pub(super) last_activity: Instant,
    /// Monotonic clock for decorative motion (colour flow, liquid, waves).
    /// Uses wall time so effects keep moving while paused & hovered instead of
    /// freezing on a static song position.
    pub(super) anim_epoch: Instant,
    pub(super) last_signature: Option<(u64, bool, bool, usize, u64, i64, u32, u64)>,
    pub(super) last_native: (bool, u8, f32, f32, f32, bool),
    pub(super) last_raise: Instant,
    pub(super) hide_hot_until: Instant,
    pub(super) gesture: Option<Gesture>,
    /// Shared with the bar widgets: true while the whole window is being
    /// moved/resized from a corner or the root, so bars ignore stray moves.
    pub(super) window_dragging: Rc<Cell<bool>>,
    /// Active captured progress/volume drag; rooted in FloatingLyrics so root
    /// move/up events keep updating the same bar until release.
    pub(super) bar_drag: Rc<RefCell<Option<BarDrag>>>,
    /// Live drag state: local preview ratio + throttled commit bookkeeping for
    /// the active bar drag (final value flushed on release).
    pub(super) drag_live: Rc<RefCell<Option<DragLive>>>,
    pub(super) _ticker: Task<()>,
    pub(super) _app: Subscription,
}


impl FloatingLyrics {
    pub fn new(app: Entity<AppView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = app.read(cx).settings.floating.clone();
        let observed = cx.observe(&app, |this, app, cx| {
            let next = app.read(cx).settings.floating.clone();
            // The main window notifies on every playback/animation tick. Only
            // rebuild this overlay when its own settings actually changed;
            // playback progress is driven by the ticker below, so unrelated
            // main-window repaints no longer force a full floating repaint.
            if next == this.settings {
                return;
            }
            // Arming/changing auto-relock or toggling the lock must restart the
            // idle countdown; otherwise the pre-existing idle time (accumulated
            // while the feature was off) would lock it immediately.
            if next.locked != this.settings.locked
                || next.auto_relock_seconds != this.settings.auto_relock_seconds
            {
                this.last_activity = Instant::now();
            }
            this.settings = next;
            this.apply_native(cx);
            cx.notify();
        });
        let ticker = cx.spawn(async move |this, cx| {
            let mut interval = Duration::from_millis(160);
            loop {
                let alive = this
                    .update(cx, |this, cx| {
                        this.apply_native(cx);
                        if let Some(t) = this.hide_at {
                            if Instant::now() >= t {
                                this.hide_at = None;
                                cx.notify();
                            }
                        }
                        this.poll_gesture(cx);
                        this.poll_bar_drag(cx);
                        if this.hovered || this.gesture.is_some() || this.bar_drag.borrow().is_some() || this.window_dragging.get() {
                            this.last_activity = Instant::now();
                        }
                        // Optional auto-relock: once the overlay has been left
                        // untouched for the configured seconds, lock it back to
                        // click-through without touching the saved position.
                        if !this.settings.locked
                            && this.settings.auto_relock_seconds > 0
                            && !this.hovered
                            && this.gesture.is_none()
                            && this.bar_drag.borrow().is_none()
                            && !this.window_dragging.get()
                            && this.last_activity.elapsed()
                                >= Duration::from_secs(this.settings.auto_relock_seconds as u64)
                        {
                            this.hide_at = None;
                            let app = this.app.clone();
                            let _ = app.update(cx, |view, cx| {
                                view.update_floating(cx, |s| {
                                    if s.auto_relock_seconds > 0 {
                                        s.locked = true;
                                    }
                                });
                            });
                        }
                        this.maybe_auto_size(cx);
                        let (playing, pos_ms, ready, line_count, track_hash) = {
                            let app = this.app.read(cx);
                            let snap = app.player.snapshot();
                            // 只在签名里放曲目 ID 的哈希（u64），避免每帧 format! 分配 String。
                            let track_hash = snap
                                .track
                                .as_ref()
                                .map(|t| {
                                    // 直接对 TrackId 做 Hash，不再每帧 format!/分配。
                                    use std::hash::{Hash, Hasher};
                                    let mut h = std::collections::hash_map::DefaultHasher::new();
                                    t.id.hash(&mut h);
                                    h.finish()
                                })
                                .unwrap_or(0);
                            (
                                snap.playing,
                                snap.position.as_millis() as u64,
                                snap.ready,
                                snap.lyrics.as_ref().map(|l| l.len()).unwrap_or(0),
                                track_hash,
                            )
                        };
                        let rhythm_always_on = this.settings.rhythm_enabled && playing;
                        let anim_tick = if rhythm_always_on
                            || (this.toolbar_visible()
                                && (this.settings.rhythm_enabled
                                    || this.settings.bar_style != FloatingBarStyle::Solid
                                    || this.settings.volume_style != FloatingBarStyle::Solid
                                    || this.settings.bar_beat
                                    || this.settings.bar_rhythm))
                        {
                            (std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_millis() as u64)
                                .unwrap_or(0))
                                / 33
                        } else {
                            0
                        };
                        // 没有逐帧动画（律动/非纯色条/节拍等）且不是 Progress 连续填充时，
// 把位置量化到 100ms 再放进签名：悬浮条未悬停时仍按 60fps 轮询，
// 但只有真正变化（换行/逐字填充/进度秒跳）才重绘整窗。
                        let smooth_needed = anim_tick != 0
                            || this.settings.karaoke == FloatingKaraoke::Progress;
                        let sig_pos = if smooth_needed { pos_ms } else { pos_ms / 100 * 100 };
                        let sig = (
                            sig_pos,
                            playing,
                            ready,
                            line_count,
                            track_hash,
                            this.settings.calibration_ms,
                            this.settings.fps,
                            anim_tick,
                        );
                        if Some(sig) != this.last_signature {
                            this.last_signature = Some(sig);
                            cx.notify();
                        }
                        let fps = this.settings.fps.clamp(15, 60) as u64;
                        interval = if this.bar_drag.borrow().is_some() {
                            // Bar drag: poll at ~60 ms-free redraw rate so the
                            // live preview follows the pointer; the player seek/
                            // volume commit is still throttled in apply_bar_drag.
                            Duration::from_millis(16)
                        } else if this.gesture.is_some() {
                            Duration::from_millis(16)
                        } else if playing {
                            if smooth_needed {
                                Duration::from_millis((1000 / fps).max(16))
                            } else {
                                Duration::from_millis(100)
                            }
                        } else {
                            Duration::from_millis(160)
                        };
                    })
                    .is_ok();
                if !alive {
                    break;
                }
                cx.background_executor().timer(interval).await;
            }
        });
        Self {
            app,
            hwnd: window_hwnd(window),
            settings,
            hovered: false,
            hide_at: None,
            last_activity: Instant::now(),
            anim_epoch: Instant::now(),
            last_signature: None,
            last_native: (false, 255, 0.0, 0.0, 0.0, false),
            last_raise: Instant::now(),
            hide_hot_until: Instant::now(),
            gesture: None,
            window_dragging: Rc::new(Cell::new(false)),
            bar_drag: Rc::new(RefCell::new(None)),
            drag_live: Rc::new(RefCell::new(None)),
            _ticker: ticker,
            _app: observed,
        }
    }

    pub(super) fn native_handles(&self, cx: &mut Context<Self>) -> (Option<isize>, Option<isize>) {
        let app = self.app.read(cx);
        (
            app.floating.overlay_hwnd.or(self.hwnd),
            app.floating.unlock_hwnd,
        )
    }

    pub(super) fn toolbar_visible(&self) -> bool {
        if self.settings.locked {
            return false;
        }
        self.hovered
            || self.gesture.is_some()
            || self.bar_drag.borrow().is_some()
            || self.hide_at.is_some_and(|t| Instant::now() < t)
    }

    /// Applies the drag ratio. The local preview (`live`) updates on every call
    /// so the bar follows the pointer; the actual player commit (seek/volume)
    /// is throttled to ~10/s while the pointer moves. `force` (release) flushes
    /// the final exact value once. Volume updates the player + in-memory setting
    /// without saving while dragging; only the final release commit persists.
    pub(super) fn apply_bar_drag(&self, drag: BarDrag, position: Point<Pixels>, force: bool, cx: &mut Context<Self>) {
        let r = ratio_in_axis(position, drag.bounds, drag.vertical).clamp(0.0, 1.0);
        let mut live = self.drag_live.borrow_mut();
        let Some(st) = live.as_mut() else {
            return;
        };
        // Always keep the local preview ratio up to date, even when the player
        // commit is throttled; the bar fills/thumbs/wave paint from `live`.
        st.live = r;
        st.pending = r;
        let due = !st.committed || st.last_at.elapsed() >= Duration::from_millis(90);
        let changed = (r - st.last_committed).abs() >= 0.012;
        if force || (due && (changed || st.pending != st.last_committed)) {
            let app = self.app.clone();
            let _ = app.update(cx, |view, cx| match drag.kind {
                BarKind::Progress => {
                    let d = view.player.snapshot().duration;
                    view.player
                        .seek(Duration::from_secs_f64(d.as_secs_f64() * r as f64));
                }
                BarKind::Volume => {
                    if force {
                        // Final release commit: persist exactly once, even if
                        // this value equals the last in-memory live preview.
                        view.set_volume_persist(r, cx);
                    } else {
                        // Live drag: player + memory only, no disk save.
                        view.player.set_volume(r);
                        view.settings.volume = r;
                    }
                }
                BarKind::Rhythm => {}
            });
            st.last_committed = r;
            st.pending = r;
            st.last_at = Instant::now();
            st.committed = true;
        }
        // Every pointer move / poll tick repaints the overlay immediately from
        // the live ratio (do not wait for the ticker signature, which stays
        // constant while paused on a static style).
        cx.notify();
    }

    /// Live preview ratio for the given bar, or None when the snapshot already
    /// caught up (or the short post-release grace expired). Keeps the bar pinned
    /// to the pointer until the async seek/volume lands, then lets it fall back
    /// to the snapshot without bouncing back.
    pub(super) fn bar_live_ratio(&self, kind: BarKind, snapshot: &jiyin_player::Snapshot) -> Option<f32> {
        let st = self.drag_live.borrow();
        let st = st.as_ref()?;
        if st.kind != kind {
            return None;
        }
        let snap = match kind {
            BarKind::Progress => {
                let d = snapshot.duration.as_secs_f64().max(0.05);
                (snapshot.position.as_secs_f64() / d) as f32
            }
            BarKind::Volume => snapshot.volume,
            BarKind::Rhythm => return None,
        };
        if (snap - st.live).abs() <= 0.02 {
            return None;
        }
        if st.released
            && st
                .released_at
                .map(|t| t.elapsed() >= Duration::from_millis(500))
                .unwrap_or(false)
        {
            return None;
        }
        Some(st.live)
    }

    /// Polls the real OS pointer while a bar drag is captured. GPUI hit testing
    /// stops delivering moves once the pointer leaves the overlay window, and a
    /// release outside would otherwise never arrive. Reading the button and
    /// cursor directly keeps the ORIGINAL bar owned by the gesture until the
    /// user actually releases the mouse, even across the other bar or outside.
    pub(super) fn poll_bar_drag(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.bar_drag.borrow().as_ref().copied() else {
            return;
        };
        let down = jiyin_platform::primary_mouse_button_down();
        let local = self.bar_screen_point();
        if down {
            if let Some(pt) = local {
                self.apply_bar_drag(drag, pt, false, cx);
                self.last_activity = Instant::now();
            }
            return;
        }
        self.finish_bar_drag(local, cx);
    }

    /// Releases the captured bar drag: force-commits the final exact value once,
    /// then marks the live state released (the local preview lingers only until
    /// the snapshot catches up). The original bar keeps the gesture until release.
    pub(super) fn finish_bar_drag(&mut self, position: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let Some(drag) = self.bar_drag.borrow_mut().take() else {
            return;
        };
        jiyin_platform::release_floating_mouse();
        if let Some(pt) = position {
            self.apply_bar_drag(drag, pt, true, cx);
        }
        let mut live = self.drag_live.borrow_mut();
        if let Some(st) = live.as_mut() {
            st.released = true;
            st.released_at = Some(Instant::now());
        }
        self.last_activity = Instant::now();
        cx.notify();    }

    /// Live cursor position converted from physical screen pixels into logical
    /// coordinates relative to the overlay window (the space bar bounds use).
    pub(super) fn bar_screen_point(&self) -> Option<Point<Pixels>> {
        let hwnd = self.hwnd?;
        let (cx0, cy0) = jiyin_platform::cursor_screen_pos()?;
        let (l, t, pw, _ph) = jiyin_platform::floating_window_rect(hwnd)?;
        let (_, _, lw, _lh) = jiyin_platform::floating_window_rect_logical(hwnd)?;
        if pw <= 0 || lw <= 0.0 {
            return None;
        }
        let s = lw / pw as f32;
        Some(point(px((cx0 - l) as f32 * s), px((cy0 - t) as f32 * s)))
    }

    /// While auto-size is on, keep the native window hugging the current
    /// lyrics: just the text plus the configured padding / breathing room and
    /// the reserved toolbar + bars bands on the outside.
    pub(super) fn maybe_auto_size(&mut self, _cx: &mut Context<Self>) {
        // Removed: the lyric box is a fixed frame chosen by the user. Earlier
        // versions resized/moved the whole window to hug the lyrics, which made
        // the box jump around whenever a longer line appeared. Overflow is now
        // handled inside the fixed box (per-row shrink or in-row scroll).
    }
    pub(super) fn apply_native(&mut self, cx: &mut Context<Self>) {
        let (overlay, unlock) = self.native_handles(cx);
        let locked = self.settings.locked;
        let level = self.settings.topmost.level();
        // Fixed centred unlock icon: 44 logical px, pinned to the centre of the
        // toolbar band (same slot as when the toolbar is visible).
        let (ax, ay) = toolbar_unlock_anchor(&self.settings);
        let key = (locked, level, ax, ay, 44.0_f32, unlock.is_some());
        let changed = self.last_native != key || overlay.is_none();
        if changed {
            self.last_native = key;
            self.last_raise = Instant::now();
            self.hide_hot_until =
                Instant::now() + if locked { Duration::from_millis(0) } else { Duration::from_millis(2500) };
            if let Some(overlay) = overlay {
                jiyin_platform::style_floating_window(overlay, locked, level);
                if let Some(unlock) = unlock {
                    jiyin_platform::style_floating_window(unlock, false, 0);
                    jiyin_platform::place_floating_hotzone(overlay, unlock, ax, ay, 44.0, locked);
                }
            }
            return;
        }
        let Some(overlay) = overlay else {
            return;
        };
        if !locked {
            if let Some(unlock) = unlock {
                // GPUI may present the freshly opened / just-rendered hot
                // window once more right after we hid it; keep it hidden for
                // a short settling window so it can never intercept clicks
                // while unlocked.
                if Instant::now() < self.hide_hot_until {
                    jiyin_platform::place_floating_hotzone(overlay, unlock, ax, ay, 44.0, false);
                }
            }
        }
        let every = match level {
            2 => Duration::from_millis(400),
            1 => Duration::from_millis(1500),
            _ => Duration::from_secs(3600),
        };
        if level > 0 && self.last_raise.elapsed() >= every {
            self.last_raise = Instant::now();
            jiyin_platform::style_floating_window(overlay, locked, level);
        }
        if locked {
            if let Some(unlock) = unlock {
                // Always re-place the unlock icon AFTER any overlay raise so
                // it stays on top of the lyrics (no z-order flicker) and glued
                // to the toolbar centre while the overlay is resized/dragged.
                jiyin_platform::place_floating_hotzone(overlay, unlock, ax, ay, 44.0, true);
            }
        }
    }

    pub(super) fn begin_gesture(&mut self, kind: GestureKind, _event: &MouseDownEvent, _window: &mut Window) {
        let Some(hwnd) = self.hwnd else {
            return;
        };
        let Some(rect) = jiyin_platform::floating_window_rect(hwnd) else {
            return;
        };
        let Some(cursor) = jiyin_platform::cursor_screen_pos() else {
            return;
        };
        // Capture the pointer: resizing outward sends moves/up outside the
        // window rect, and without capture GPUI would never see them.
        jiyin_platform::capture_floating_mouse(hwnd);
        self.hide_at = None;
        self.last_activity = Instant::now();
        self.window_dragging.set(true);
        self.gesture = Some(Gesture {
            kind,
            start_cursor: cursor,
            start_rect: rect,
        });
    }

    /// Persists the native window rect after a drag/resize, converted back to
    /// logical desktop units with the window's DPI.
    pub(super) fn persist_bounds(&mut self, cx: &mut Context<Self>) {
        let Some(hwnd) = self.hwnd else {
            return;
        };
        let Some((x, y, w, h)) = jiyin_platform::floating_window_rect_logical(hwnd) else {
            return;
        };
        let app = self.app.clone();
        let _ = app.update(cx, |view, cx| {
            let f = &mut view.settings.floating;
            let changed = (f.x - x).abs() > 0.5
                || (f.y - y).abs() > 0.5
                || (f.width - w).abs() > 0.5
                || (f.height - h).abs() > 0.5
                || !f.position_set;
            if changed {
                let size_changed =
                    (w - f.width).abs() > 2.0 || (h - f.height).abs() > 2.0;
                f.x = x;
                f.y = y;
                f.width = w.max(80.0);
                f.height = h.max(46.0);
                f.position_set = true;
                if size_changed {
                    // A manual corner drag switches the window to a custom
                    // size; "Reset Size" returns to hugging the lyrics. A pure
                    // move (or a stray click) keeps auto-fit active.
                    f.auto_size = false;
                }
                view.settings.save();
                cx.notify();
            }
        });
    }

    pub(super) fn finish_gesture(&mut self, cx: &mut Context<Self>) {
        if self.gesture.take().is_some() {
            jiyin_platform::release_floating_mouse();
            self.window_dragging.set(false);
            self.last_activity = Instant::now();
            self.persist_bounds(cx);
            if !self.hovered && !self.settings.locked {
                self.hide_at = Some(
                    Instant::now()
                        + Duration::from_millis(self.settings.hover_hide_delay_ms as u64),
                );
            }
            cx.notify();
        }
    }

    /// Drags or resizes the frameless popup by moving the native window
    /// directly: GPUI's start_window_move/start_window_resize are no-ops on
    /// Windows, so the gesture is tracked in physical screen pixels.
    pub(super) fn update_gesture(&mut self, event: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(g) = self.gesture else {
            return;
        };
        if !event.dragging() {
            self.finish_gesture(cx);
            return;
        }
        let Some((cx0, cy0)) = jiyin_platform::cursor_screen_pos() else {
            return;
        };
        let Some(hwnd) = self.hwnd else {
            return;
        };
        let dx = cx0 - g.start_cursor.0;
        let dy = cy0 - g.start_cursor.1;
        apply_floating_gesture(hwnd, g.kind, g.start_rect, dx, dy);
    }

    /// Polls the pointer while a move/resize gesture is active. GPUI hit-tests
    /// mouse moves against elements in window coordinates, so once a resize
    /// drags outside the window rect its element listeners stop firing; the
    /// ticker reads the real cursor and button state instead, keeping the
    /// gesture smooth and delivering the final bounds even outside the window.
    pub(super) fn poll_gesture(&mut self, cx: &mut Context<Self>) {
        let Some(g) = self.gesture else {
            return;
        };
        if !jiyin_platform::primary_mouse_button_down() {
            self.finish_gesture(cx);
            return;
        }
        let Some((cx0, cy0)) = jiyin_platform::cursor_screen_pos() else {
            return;
        };
        let Some(hwnd) = self.hwnd else {
            return;
        };
        let dx = cx0 - g.start_cursor.0;
        let dy = cy0 - g.start_cursor.1;
        if dx == 0 && dy == 0 {
            return;
        }
        apply_floating_gesture(hwnd, g.kind, g.start_rect, dx, dy);
    }
    pub(super) fn lyrics_view(&self, snapshot: &jiyin_player::Snapshot, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let f = &self.settings;
        let lang = self.app.read(cx).lang;
        let zh = lang == Language::Chinese;
        let pos_ms = (snapshot.position.as_millis() as i64 + f.calibration_ms).max(0) as u64;
        let pos = Duration::from_millis(pos_ms);
        let lines: &[Line] = snapshot.lyrics.as_ref().map(|l| l.as_slice()).unwrap_or(&[]);
        let current = jiyin_lyrics::index(lines, pos);
        let played = color(&f.played_color, f.played_opacity, [255, 255, 255, 255]);
        let unplayed = color(&f.unplayed_color, f.unplayed_opacity, [200, 208, 220, 255]);
        let translation_fg = color(&f.unplayed_color, (f.unplayed_opacity + 0.25).min(0.95), [220, 224, 232, 255]);

        if lines.is_empty() {
            let placeholder = if !snapshot.ready {
                if zh { "正在载入歌词…" } else { "Loading lyrics…" }
            } else if snapshot.track.is_some() {
                if zh { "暂无歌词" } else { "No lyrics" }
            } else if zh {
                "在红尘之音中播放歌曲即可显示桌面歌词"
            } else {
                "Play a song in Hongchen Zhiyin to see desktop lyrics"
            };
            let vertical = f.orientation == FloatingOrientation::Vertical;
            // 占位提示同样要参与横竖排几何与阴影：先按内容框算出能放下的字号，
            // 再统一展开成单字格，竖排逐字成列、横排逐字成行，阴影复用同一套
            // 单字格中心缩放算法。
            let tb = toolbar_metrics(f, vertical);
            let reserved = tb.thickness + bars_total(f);
            let inner_w = (f.width - if vertical { reserved } else { 0.0 }).max(20.0);
            let inner_h = (f.height - if vertical { 0.0 } else { reserved }).max(12.0);
            let eff_pad_x = f.padding_x.min((inner_w * 0.09).max(2.0)).max(0.0) + floating_shadow_extent(f);
            let eff_pad_y = f.padding_y.min((inner_h * 0.08).max(2.0)).max(0.0) + floating_shadow_extent(f);
            let content_w = (inner_w - eff_pad_x * 2.0 - 4.0).max(16.0);
            let content_h = (inner_h - eff_pad_y * 2.0 - 4.0).max(8.0);
            let base_size = (f.font_size * 0.62).max(8.0);
            let n_chars = placeholder.chars().count().max(1) as f32;
            let ls = f.letter_spacing / 100.0;
            let ph_size = if vertical {
                let denom = (n_chars * 1.12 + (n_chars - 1.0) * ls).max(1.0);
                base_size
                    .min(content_h / denom)
                    .min(content_w / 1.12)
                    .max(5.0)
            } else {
                let units = advance_units(&placeholder).max(1.0);
                let denom = (units + (n_chars - 1.0) * ls).max(0.5);
                base_size
                    .min(content_w / denom)
                    .min(content_h / 1.12)
                    .max(5.0)
            };
            let glyphs = vec![Glyph {
                text: placeholder.to_string(),
                fill: 0.0,
                adv: 0.0,
            }];
            let glyphs = expand_glyphs(glyphs, ph_size, f, window, vertical);
            return v_flex()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .w_full()
                .items_center()
                .justify_center()
                .child(layered_text(&glyphs, f, ph_size, played, unplayed, vertical))
                .into_any_element();
        }

        // Keep the whole page of slot lines fixed until EVERY line on the page has
        // finished singing, then replace the page with the next N lines.
        let want = f.lines.clamp(1, 6) as usize;
        let all: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| !l.text.trim().is_empty())
            .map(|(i, _)| i)
            .collect();
        let active_space = if current < 0 {
            0
        } else {
            all.iter()
                .position(|i| *i >= current as usize)
                .unwrap_or(all.len().saturating_sub(1))
        };
        // Page-turn mode (default): keep the whole page of visible lines fixed
        // until EVERY line on that page has finished singing, then swap in the
        // next N lines. Line mode (switch off) shifts one line at a time.
        let page_start = if f.lyric_page_turn {
            (active_space / want.max(1)) * want.max(1)
        } else {
            active_space
        };
        let shown: Vec<usize> = all.into_iter().skip(page_start).take(want).collect();
        if shown.is_empty() {
            return div().flex_1().into_any_element();
        }

        let vertical = f.orientation == FloatingOrientation::Vertical;

        // Auto-fit: shrink the rendered font only when the visible lines would
        // not fit the content box (long lyric lines, vertical columns, or a
        // window the user has resized down). Normal lines keep the chosen size.
        // The lyric box is the fixed baseline: the toolbar/bars/rhythm band is
        // always reserved, even while hidden, so hover never resizes/moves it.
        let tb = toolbar_metrics(f, vertical);
        let reserved = tb.thickness + bars_total(f);
        let inner_w = (f.width - if vertical { reserved } else { 0.0 }).max(20.0);
        let inner_h = (f.height - if vertical { 0.0 } else { reserved }).max(12.0);
        // In very small windows the padding shrinks first so the lyrics keep
        // as much room as possible; normal/large windows keep the configured
        // padding untouched.
        let eff_pad_x = f.padding_x.min((inner_w * 0.09).max(2.0)).max(0.0) + floating_shadow_extent(&f);
        let eff_pad_y = f.padding_y.min((inner_h * 0.08).max(2.0)).max(0.0) + floating_shadow_extent(&f);
        let content_w = (inner_w - eff_pad_x * 2.0 - 4.0).max(16.0);
        let content_h = (inner_h - eff_pad_y * 2.0 - 4.0).max(8.0);
        let fs = f.font_size.max(6.0);
        let spacing = f.letter_spacing_px(fs).max(0.0);
        let n_slots = shown.len();
        let gap = f.line_spacing_px(fs).max(0.0);
        let global_align: u8 = match f.align {
            FloatingAlign::Start => 0,
            FloatingAlign::Center => 1,
            FloatingAlign::End => 2,
        };
        let line_chars: Vec<usize> = shown
            .iter()
            .map(|i| lines[*i].text.chars().count().max(1))
            .collect();
        let line_units: Vec<f32> = shown
            .iter()
            .map(|i| {
                lines[*i]
                    .text
                    .chars()
                    .map(|c| if c.is_ascii() { 0.56 } else { 1.0 })
                    .sum::<f32>()
                    .max(1.0)
            })
            .collect();
        let raw_w_at = |i: usize, size: f32| -> f32 {
            let sp = f.letter_spacing_px(size).max(0.0);
            line_units[i] * size + sp * (line_chars[i].saturating_sub(1)) as f32
        };
        let raw_h_at = |i: usize, size: f32| -> f32 {
            let sp = f.letter_spacing_px(size).max(0.0);
            line_chars[i] as f32 * size * 1.12 + sp * (line_chars[i].saturating_sub(1)) as f32
        };
        let shrink_mode = f.lyric_fit_mode == FloatingLyricFit::Shrink;
        // THE LYRIC BOX NEVER CHANGES. Each row/column adapts on its own:
        //  • Shrink: only the row that does not fit gets a smaller font size;
        //    rows that already fit keep the chosen font size.
        //  • Scroll: the font size is kept and the overflowing row scrolls
        //    inside the fixed box over that line's own duration, at a speed
        //    derived from its own overflow distance.
        let mut sizes = vec![fs; n_slots];
        // 对照翻译会在原文之外多占一行（横排）或一列（竖排）。总高度/宽度
        // 适配必须把译文尺寸算进去，否则一个固定的窗口里译文会顶出歌词区，
        // 最下面一行（译文/注音）的阴影被窗口/裁剪边界切成一条直线。
        let trans_in_slot = |i: usize| -> bool {
            f.show_translation
                && f.translation_mode == TranslationMode::Bilingual
                && !lines[shown[i]].translation.trim().is_empty()
        };
        let slot_h = |i: usize, s: f32| -> f32 {
            let t = if trans_in_slot(i) { ((s * 0.55).max(8.0)) * 1.12 + 2.0 } else { 0.0 };
            s * 1.20 + t
        };
        let slot_w = |i: usize, s: f32| -> f32 {
            let t = if trans_in_slot(i) { ((s * 0.5).max(8.0)) * 1.12 + 3.0 } else { 0.0 };
            s * 1.12 + t
        };
        if !vertical {
            if shrink_mode {
                for i in 0..n_slots {
                    let w = raw_w_at(i, fs);
                    if w > content_w {
                        sizes[i] = (fs * content_w / w).max(5.0);
                    }
                }
            }
            let total_h: f32 = (0..n_slots).map(|i| slot_h(i, sizes[i])).sum::<f32>()
                + gap * (n_slots.saturating_sub(1)) as f32;
            if total_h > content_h {
                let avail = (content_h - gap * (n_slots.saturating_sub(1)) as f32).max(8.0);
                let natural: f32 = (0..n_slots).map(|i| slot_h(i, sizes[i])).sum::<f32>().max(1.0);
                let k = avail / natural;
                for s in &mut sizes {
                    *s = (*s * k).max(4.0);
                }
            }
        } else {
            if shrink_mode {
                for i in 0..n_slots {
                    let h = raw_h_at(i, fs);
                    if h > content_h {
                        sizes[i] = (fs * content_h / h).max(5.0);
                    }
                }
            }
            let total_w: f32 = (0..n_slots).map(|i| slot_w(i, sizes[i])).sum::<f32>()
                + gap * (n_slots.saturating_sub(1)) as f32;
            if total_w > content_w {
                let avail = (content_w - gap * (n_slots.saturating_sub(1)) as f32).max(8.0);
                let natural: f32 = (0..n_slots).map(|i| slot_w(i, sizes[i])).sum::<f32>().max(1.0);
                let k = avail / natural;
                for s in &mut sizes {
                    *s = (*s * k).max(4.0);
                }
            }
        }

        // 行距/列距按实际渲染字号计算（百分比），自适应缩字后仍保持比例。
        let gap = f
            .line_spacing_px(sizes.iter().copied().sum::<f32>() / n_slots.max(1) as f32)
            .max(0.0);
        let mut slots: Vec<AnyElement> = Vec::with_capacity(want);
        for (slot_index, line_index) in shown.iter().enumerate() {
            let line = &lines[*line_index];
            let active = current >= 0 && *line_index == current as usize;
            // Already sung lines (before the current one) keep the played
            // highlight by default; when the setting is on they instead take
            // the configured `read_prev_color` text colour (no veil).
            let read = current >= 0 && *line_index < current as usize;
            let has_translation = f.show_translation && !line.translation.trim().is_empty();
            let replace = has_translation && f.translation_mode == TranslationMode::Replace;
            let line_size = sizes[slot_index];
            let (off_x, off_y) = f.slot_offset_px(slot_index, line_size);
            let mut glyphs = glyphs_for_line(
                line,
                pos,
                active,
                f.karaoke,
                f.karaoke_fallback,
                vertical,
                replace.then_some(line.translation.trim()),
            );
            if read {
                for g in glyphs.iter_mut() {
                    g.fill = 1.0;
                }
            }
            // 统一成单字格并实测每个字的自然宽度（主文字与阴影同一几何）。
            let glyphs = expand_glyphs(glyphs, line_size, f, window, vertical);
            // Already-finished lines keep the played highlight by default. When
            // `dim_read_lines` is on they use the configured `read_prev_color`
            // text colour instead (no covering veil; shadow/stroke keep stacking
            // on their own colours).
            let read_fg = color(&f.read_prev_color, 1.0, [255, 255, 255, 255]);
            let main_fg = if read && f.dim_read_lines { read_fg } else { played };
            let main = layered_text(&glyphs, f, line_size, main_fg, unplayed, vertical);
            // 竖排时主歌词是一列，翻译也必须是竖列、并排放在主列旁边；
            // 横排时翻译在主句下方。之前无论方向都塞进 v_flex 且传 false，
            // 导致竖排下翻译被横着排成一行。
            let mut trans: Option<AnyElement> = None;
            if has_translation && !replace {
                let raw_tr = line.translation.trim();
                let smooth = f.karaoke == FloatingKaraoke::Progress;
                let whole_line = f.karaoke == FloatingKaraoke::Line
                    || (f.karaoke == FloatingKaraoke::Even
                        && f.karaoke_fallback == FloatingKaraokeFallback::Line);
                let fraction: f32 = if read {
                    1.0
                } else if active && pos >= line.at {
                    let total = line.end.saturating_sub(line.at).as_secs_f64().max(0.05);
                    ((pos.saturating_sub(line.at).as_secs_f64() / total).clamp(0.0, 1.0)) as f32
                } else {
                    0.0
                };
                // 进度严格跟随原句卡拉OK模式：
                //  · 进度条式（Progress）：平滑连续填充（横排整句从左到右裁切，
                //    竖排逐字平滑推进，与主歌词同一算法）；
                //  · 整行（Line / Even+行兜底）：整句同时变色，不做逐字跳动；
                //  · 逐字（Even）：按原句比例离散逐字点亮。
                let tr_ratio = if whole_line { fraction.max(if fraction > 0.0 { 1.0 } else { 0.0 }) } else { fraction };
                let fill_for = |i: usize, n: usize| -> f32 {
                    if whole_line {
                        if tr_ratio > 0.0 { 1.0 } else { 0.0 }
                    } else if smooth {
                        (tr_ratio * n as f32 - i as f32).clamp(0.0, 1.0)
                    } else if tr_ratio * n as f32 > i as f32 + 1e-6 {
                        1.0
                    } else {
                        0.0
                    }
                };
                // 译文一律逐字 Glyph（横竖排都一样）：主文字和阴影共用同一组
                // 单字格，阴影必然逐字围绕自身中心缩放；进度填充规则再由
                // fill_for 按卡拉OK模式决定（Progress 平滑 / 整行 / 逐字）。
                let chars: Vec<char> = raw_tr
                    .chars()
                    .filter(|c| !vertical || !c.is_whitespace())
                    .collect();
                let n = chars.len().max(1);
                let tg: Vec<Glyph> = chars
                    .into_iter()
                    .enumerate()
                    .map(|(i, c)| Glyph {
                        text: c.to_string(),
                        fill: fill_for(i, n),
                        adv: 0.0,
                    })
                    .collect();
                let tsize = if vertical {
                    let base = (line_size * 0.5).max(8.0);
                    let n = tg.len().max(1) as f32;
                    // 竖排翻译列也不能比歌词框高：把字间距也计入总高后按可用
                    // 高度直接算上限，否则正字间距会把译文列顶出歌词框、底部
                    // 阴影/字形被窗口裁剪。
                    let text_h = content_h / (1.0 + spacing.max(0.0) * (n - 1.0) / (n * 1.12));
                    let fit_h = text_h.max(8.0) / (n * 1.12);
                    base.min(fit_h).max(5.0)
                } else {
                    (line_size * 0.55).max(8.0)
                };
                let tg = expand_glyphs(tg, tsize, f, window, vertical);
                // 颜色开关：开 = 跟原句一致（播放色/未播放色/已读上一句色，
                // 且随进度填充）；关 = 固定译文色。
                let tr_fg = if read && f.dim_read_lines { read_fg } else { translation_fg };
                let (tr_played, tr_unplayed) = if f.translation_follow_colors {
                    (main_fg, unplayed)
                } else {
                    (tr_fg, tr_fg)
                };
                trans = Some(layered_text(&tg, f, tsize, tr_played, tr_unplayed, vertical));
            }
            // Whole-line phonetic reading (pinyin / romaji / IPA). Rendered as a
            // small annotation line under the translation; it never mutates timing
            // and falls back to an empty annotation when the channel is off.
            let raw_reading: String = line
                .phonetic
                .iter()
                .filter(|p| !p.reading.is_empty())
                .map(|p| p.reading.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let mut pron: Option<AnyElement> = None;
            if f.show_pronunciation && !raw_reading.trim().is_empty() {
                let chars: Vec<char> = raw_reading
                    .chars()
                    .filter(|c| !vertical || !c.is_whitespace())
                    .collect();
                let pg: Vec<Glyph> = chars
                    .into_iter()
                    .map(|c| Glyph { text: c.to_string(), fill: 1.0, adv: 0.0 })
                    .collect();
                let psize = if vertical {
                    (line_size * 0.4).max(7.0)
                } else {
                    (line_size * 0.42).max(7.0)
                };
                let pg = expand_glyphs(pg, psize, f, window, vertical);
                let pr_fg = if read && f.dim_read_lines { read_fg } else { translation_fg };
                pron = Some(layered_text(&pg, f, psize, pr_fg, pr_fg, vertical));
            }
            let mut stack = if vertical {
                // 竖排：主列与译文列并排，按设置对齐两者的顶部/居中/底部。
                let mut row = h_flex().gap(px(3.0)).child(main);
                row = match f.translation_align {
                    crate::settings::TranslationAlign::Top => row.items_start(),
                    crate::settings::TranslationAlign::Bottom => row.items_end(),
                    crate::settings::TranslationAlign::Center => row.items_center(),
                };
                row
            } else {
                v_flex().items_center().gap(px(1.0)).child(main)
            };
            if let Some(tr) = trans {
                stack = stack.child(tr);
            }
            if let Some(pr) = pron {
                stack = stack.child(pr);
            }
            let stack_el: AnyElement = stack.into_any_element();

            // Per-line progress inside its own line duration, used by Scroll.
            let line_dur = lines
                .get(line_index + 1)
                .map(|nx| nx.at.saturating_sub(line.at))
                .unwrap_or_else(|| snapshot.duration.saturating_sub(line.at));
            let dur_ms = (line_dur.as_millis() as f32).max(500.0);
            let line_elapsed = pos.saturating_sub(line.at).as_millis() as f32;
            let line_prog = (line_elapsed / dur_ms).clamp(0.0, 1.0);

            // Scroll mode wraps an overflowing row in a fixed-size viewport and slides
            // the content from its first glyph to its last glyph. 滚动是兜底：
            // 沿滚动轴的槽位偏移被忽略（偏移只会把开头的字裁掉、叠加后永远看不全），
            // 保证先完整看到第一个字，再一路滚到最后一个字。
            // 只有横排滚动兜底才需要真实整形宽度；缩放模式/竖排不调用整形，
            // 避免每帧无谓的文本测量开销（结果带 512 条缓存）。
            let line_w = if !vertical && !shrink_mode {
                measure_line_width(&line.text, line_size, spacing, f, window)
                    .max(raw_w_at(slot_index, line_size))
            } else {
                raw_w_at(slot_index, line_size)
            };
            let h_scroll = !vertical && !shrink_mode && line_w > content_w + 0.5;
            let v_scroll = vertical && !shrink_mode && raw_h_at(slot_index, line_size) > content_h + 0.5;
            let clip_ext = floating_shadow_extent(&f).max(1.0);
            let mut content: AnyElement = if h_scroll {
                let overflow = (line_w - content_w).max(0.0);
                // 兜底优先级最高：正在唱的行从首字完整可见滚到末字完整可见；
                // 唱完的上一句停在末尾（让整句最后一个字保持完整可见），而不是弹回开头。
                let slide = if active {
                    overflow * line_prog
                } else if read {
                    overflow
                } else {
                    0.0
                };
                // overflow_hidden 会同时裁剪两轴：给垂直方向留出阴影外扩的
                // padding（负 margin 抵消布局占位），避免横排译文/正文的上下
                // 阴影被滚动视口切成一条直线。
                div()
                    .w(px(content_w))
                    .overflow_hidden()
                    .py(px(clip_ext))
                    .my(px(-clip_ext))
                    .flex_shrink_0()
                    .child(div().relative().left(px(-slide)).flex_shrink_0().child(stack_el))
                    .into_any_element()
            } else if v_scroll {
                let overflow = raw_h_at(slot_index, line_size) - content_h;
                let slide = if active {
                    overflow * line_prog
                } else if read {
                    overflow
                } else {
                    0.0
                };
                // 竖排滚动只应裁剪上下方向：左右留出阴影外扩 padding，避免
                // 主列/译文列两侧的阴影与字形被视口边缘裁断、看起来撞在相邻列上。
                div()
                    .h(px(content_h))
                    .overflow_hidden()
                    .px(px(clip_ext))
                    .mx(px(-clip_ext))
                    .flex_shrink_0()
                    .child(div().relative().top(px(-slide)).flex_shrink_0().child(stack_el))
                    .into_any_element()
            } else {
                stack_el
            };
            let _ = &mut content;

            // 1) One global alignment for every slot. Per-slot X/Y offsets
            // below are applied on top of it. (Legacy `slot_aligns` values are
            // intentionally ignored so they can no longer conflict with the
            // Alignment row in settings.)
            let av = global_align;
            // Offset sign: positive = up/left, negative = down/right, so the
            // X offset is flipped against the layout's left-anchored positive axis.
            // 滚动兜底时忽略沿滚动轴的偏移，只保留横向（另一轴）偏移。
            let (slot_off_x, slot_off_y) = if h_scroll {
                (0.0, off_y)
            } else if v_scroll {
                (off_x, 0.0)
            } else {
                (off_x, off_y)
            };
            let slotted = div().relative().left(px(-slot_off_x)).top(px(-slot_off_y)).child(content);
            let aligned: AnyElement = if vertical {
                let mut col = div().h_full().flex().flex_col();
                col = match av {
                    0 => col.justify_start(),
                    2 => col.justify_end(),
                    _ => col.justify_center(),
                };
                col.child(slotted).into_any_element()
            } else {
                let mut row = div().w_full().flex().flex_row();
                row = match av {
                    0 => row.justify_start(),
                    2 => row.justify_end(),
                    _ => row.justify_center(),
                };
                row.child(slotted).into_any_element()
            };
            slots.push(aligned);
        }

        if vertical {
            h_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .justify_center()
                .items_stretch()
                .flex_row_reverse()
                .gap(px(gap))
                .children(slots)
                .into_any_element()
        } else {
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .justify_center()
                .items_stretch()
                .gap(px(gap))
                .children(slots)
                .into_any_element()
        }
    }
}


impl Render for FloatingLyrics {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (snapshot, _lang) = {
            let app = self.app.read(cx);
            (app.player.snapshot(), app.lang)
        };
        let f = self.settings.clone();
        let vertical = f.orientation == FloatingOrientation::Vertical;
        let toolbar_visible = self.toolbar_visible();
        let interactive = toolbar_visible;
        let tb = toolbar_metrics(&f, vertical);
        let bg = if interactive {
            color(&f.bg_interactive, f.bg_interactive_opacity, [0, 0, 0, 255])
        } else {
            color(&f.bg_idle, f.bg_idle_opacity, [0, 0, 0, 255])
        };
        let border = color(&f.border_color, 0.95, [255, 255, 255, 255]);
        let fg = color(&f.played_color, f.played_opacity, [255, 255, 255, 255]);
        let dim = rgba(0xFFFFFFB0).into();
        let app = self.app.clone();

        // Effective toolbar side: horizontal allows Top/Bottom, vertical
        // allows Left/Right. Progress sits next to the toolbar, volume on the
        // opposite edge; both are full-length narrow bars inside the lyrics
        // content block and never cover the lyrics.
        let side = if vertical {
            if f.toolbar_side == FloatingToolbarSide::Right {
                FloatingToolbarSide::Right
            } else {
                FloatingToolbarSide::Left
            }
        } else if f.toolbar_side == FloatingToolbarSide::Bottom {
            FloatingToolbarSide::Bottom
        } else {
            FloatingToolbarSide::Top
        };

        let lyrics = self.lyrics_view(&snapshot, window, cx);

        // ---- Toolbar: compact icon-only strip, separate layout block ------
        let toolbar: Option<AnyElement> = toolbar_visible.then(|| {
            let mut buttons: Vec<AnyElement> = Vec::with_capacity(13);
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-prev",
                tb.btn,
                IconName::Play,
                true,
                dim,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, _| view.player.prev());
                },
                cx,
            ));
            let playing = snapshot.playing;
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-play",
                tb.btn,
                if playing { IconName::Pause } else { IconName::Play },
                false,
                fg,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, _| view.player.toggle_play());
                },
                cx,
            ));
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-next",
                tb.btn,
                IconName::Play,
                false,
                dim,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, _| view.player.next());
                },
                cx,
            ));
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-lock",
                tb.btn,
                IconName::LockOpen,
                false,
                fg,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, cx| {
                        view.update_floating(cx, |s| {
                            s.locked = true;
                        })
                    });
                },
                cx,
            ));
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-close",
                tb.btn,
                IconName::X,
                false,
                dim,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, cx| {
                        view.update_floating(cx, |s| {
                            s.enabled = false;
                        })
                    });
                },
                cx,
            ));
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-settings",
                tb.btn,
                IconName::Settings,
                false,
                dim,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, cx| view.open_settings(cx));
                },
                cx,
            ));
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-translate",
                tb.btn,
                IconName::Languages,
                false,
                if f.show_translation { fg } else { dim },
                f.show_translation,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, cx| {
                        view.update_floating(cx, |s| {
                            s.show_translation = !s.show_translation;
                        })
                    });
                },
                cx,
            ));
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-scheme",
                tb.btn,
                IconName::Palette,
                false,
                dim,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, cx| {
                        view.update_floating(cx, |s| {
                            s.cycle_scheme();
                        })
                    });
                },
                cx,
            ));
            let a = app.clone();
            // Toggle horizontal/vertical layout, mirroring the settings-page
            // action: dimensions, auto-size and toolbar side follow the same
            // rules. The icon shows the current layout shape (rows / columns).
            let orient_is_vertical = f.orientation == FloatingOrientation::Vertical;
            buttons.push(toolbar_button(
                "floating-orient",
                tb.btn,
                if orient_is_vertical { IconName::Columns2 } else { IconName::Rows2 },
                false,
                dim,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, cx| {
                        view.update_floating(cx, |s| {
                            let new = if s.orientation == FloatingOrientation::Horizontal {
                                FloatingOrientation::Vertical
                            } else {
                                FloatingOrientation::Horizontal
                            };
                            // 横排 / 竖排各是一套独立预设，整套参数互换。
                            s.switch_orientation_profile(new);
                        })
                    });
                },
                cx,
            ));
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-font-bigger",
                tb.btn,
                IconName::AArrowUp,
                false,
                dim,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, cx| {
                        view.update_floating(cx, |s| s.font_size += 2.0)
                    });
                },
                cx,
            ));
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-font-smaller",
                tb.btn,
                IconName::AArrowDown,
                false,
                dim,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, cx| {
                        view.update_floating(cx, |s| s.font_size -= 2.0)
                    });
                },
                cx,
            ));
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-cal-fwd",
                tb.btn,
                IconName::ClockArrowUp,
                false,
                dim,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, cx| {
                        view.update_floating(cx, |s| s.calibration_ms += 500)
                    });
                },
                cx,
            ));
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-cal-back",
                tb.btn,
                IconName::ClockArrowDown,
                false,
                dim,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, cx| {
                        view.update_floating(cx, |s| s.calibration_ms -= 500)
                    });
                },
                cx,
            ));

            let per_line = tb.per_line;
            let bar_bg = rgba(0x000000B8);
            if vertical {
                let mut bar = div()
                    .id("floating-toolbar")
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .h_full()
                    .w(px(tb.thickness))
                    .px(px(4.))
                    .py(px(4.))
                    .gap(px(3.))
                    .rounded(px(8.))
                    .bg(bar_bg)
                    .opacity(if toolbar_visible { 1.0 } else { 0.0 });
                let total = buttons.len();
                let mut col = v_flex().h_full().justify_center().gap(px(3.)).items_center();
                for (i, button) in buttons.into_iter().enumerate() {
                    col = col.child(button);
                    if (i + 1) % per_line == 0 || i + 1 == total {
                        bar = bar.child(col);
                        col = v_flex().h_full().justify_center().gap(px(3.)).items_center();
                    }
                }
                bar.into_any_element()
            } else {
                let mut bar = div()
                    .id("floating-toolbar")
                    .flex()
                    .flex_col()
                    .flex_shrink_0()
                    .w_full()
                    .px(px(6.))
                    .py(px(4.))
                    .gap(px(3.))
                    .rounded(px(8.))
                    .bg(bar_bg)
                    .opacity(if toolbar_visible { 1.0 } else { 0.0 });
                let total = buttons.len();
                let mut row = h_flex().w_full().h(px(tb.btn)).justify_between().items_center();
                for (i, button) in buttons.into_iter().enumerate() {
                    row = row.child(button);
                    if (i + 1) % per_line == 0 || i + 1 == total {
                        bar = bar.child(row);
                        row = h_flex().w_full().h(px(tb.btn)).justify_between().items_center();
                    }
                }
                bar.into_any_element()
            }
        });

        // ---- Rhythm strip, value bars, toolbar and lyric box -------------
        // Visible: rhythm sits outermost, then the two value bars, then the
        // toolbar, then the lyric box (same shared start on all four sides).
        // Hidden: the value bars and toolbar vanish completely; the independent
        // rhythm strip stays on and takes over the toolbar's own band, so it
        // hugs the lyric box tightly instead of disappearing.
        let total_ms = snapshot.duration.as_millis() as i64;
        let pos_ms_i = pos_ms_for(&snapshot, &f) as i64;
        let prog_ratio_snap = if total_ms > 0 {
            (pos_ms_i.clamp(0, total_ms) as f32 / total_ms as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        // While dragging (and briefly after release until the async seek/volume
        // lands), paint the bar from the local live ratio instead of the snapshot,
        // so the fill/thumb/wave follows the pointer every frame.
        let prog_ratio = self
            .bar_live_ratio(BarKind::Progress, &snapshot)
            .unwrap_or(prog_ratio_snap);
        let vol_ratio = self
            .bar_live_ratio(BarKind::Volume, &snapshot)
            .unwrap_or(snapshot.volume);
        let pos_u64 = snapshot.position.as_millis() as u64;
        let host_beat = app
            .read(cx)
            .stage_frame(crate::stage_effects::StageLayers::LYRICS_ORNAMENT)
            .map(|frame| (frame.time, frame.energy));
        // Decorative motion runs on wall time so colour flow / liquid / waves keep
    // moving even while playback is paused (and never jumps with seeks).
    let anim_time = self.anim_epoch.elapsed().as_secs_f32();
        let anim_energy = host_beat
            .map(|(_, e)| e.clamp(0.0, 1.0))
            .unwrap_or_else(|| if f.bar_beat { beat_pulse(pos_u64, snapshot.playing) } else { 0.25 });
        let (levels, levels_live) = app.read(cx).player.levels();
        let rhythm_height = f.bar_spec(BarKind::Rhythm).thickness.max(4.0);
        let rhythm_on = rhythm_active(&f);
        // 暂停 / 未播放时不显示律动；开始播放才出现（占位保持，布局不跳动）。
        let rhythm_show = rhythm_on && snapshot.playing;
        // The rhythm strip always nests on the toolbar side of the window, so
        // its bars must be anchored on the edge that faces the toolbar
        // (Left/Top → right/bottom baseline, Right/Bottom → left/top baseline).
        let rhythm_baseline_high =
            matches!(f.toolbar_side, FloatingToolbarSide::Left | FloatingToolbarSide::Top);
        // Live rhythm strip on its own fixed band: a `rhythm_height` wide column
        // for vertical lyrics, a `rhythm_height` tall row for horizontal.
        let strip_inner = || -> AnyElement {
            let strip = rhythm_strip(
                &f,
                vertical,
                rhythm_baseline_high,
                levels,
                levels_live,
                snapshot.playing,
                fg,
                anim_time,
                anim_energy,
            );
            if vertical {
                div().flex_shrink_0().h_full().w(px(rhythm_height)).child(strip).into_any_element()
            } else {
                div().flex_shrink_0().w_full().h(px(rhythm_height)).child(strip).into_any_element()
            }
        };

        let rhythm_slot: AnyElement = if rhythm_on {
            if toolbar_visible && rhythm_show {
                strip_inner()
            } else if vertical {
                // Reserved placeholder keeps the lyric box at exactly the same
                // size/position whether the toolbar is shown or hidden.
                div().flex_shrink_0().h_full().w(px(rhythm_height)).into_any_element()
            } else {
                div().flex_shrink_0().w_full().h(px(rhythm_height)).into_any_element()
            }
        } else {
            div().into_any_element()
        };

        let bar_strip: AnyElement = if toolbar_visible {
            let progress = slider_bar(
                "floating-progress",
                BarKind::Progress,
                vertical,
                prog_ratio,
                f.clone(),
                fg,
                anim_time,
                anim_energy,
                snapshot.playing,
                self.window_dragging.clone(),
                self.bar_drag.clone(),
                self.drag_live.clone(),
                cx,
            );
            let volume = slider_bar(
                "floating-volume",
                BarKind::Volume,
                vertical,
                vol_ratio,
                f.clone(),
                fg,
                anim_time,
                anim_energy,
                snapshot.playing,
                self.window_dragging.clone(),
                self.bar_drag.clone(),
                self.drag_live.clone(),
                cx,
            );
            if vertical {
                div()
                    .flex()
                    .flex_row()
                    .justify_center()
                    .items_center()
                    .flex_shrink_0()
                    .h_full()
                    .w(px(bar_strip(&f)))
                    .gap(px(f.bar_gap.max(0.0)))
                    .child(progress)
                    .child(volume)
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .flex_shrink_0()
                    .w_full()
                    .h(px(bar_strip(&f)))
                    .gap(px(f.bar_gap.max(0.0)))
                    .child(progress)
                    .child(volume)
                    .into_any_element()
            }
        } else if vertical {
            // Same width as the live bar block, fully transparent/empty.
            div().flex_shrink_0().h_full().w(px(bar_strip(&f))).into_any_element()
        } else {
            div().flex_shrink_0().w_full().h(px(bar_strip(&f))).into_any_element()
        };

        let reserved_extra = tb.thickness + bars_total(&f);
        let reserved_w = if vertical { reserved_extra } else { 0.0 };
        let reserved_h = if vertical { 0.0 } else { reserved_extra };
        let inner_w = (f.width - reserved_w).max(20.0);
        let inner_h = (f.height - reserved_h).max(12.0);
        let eff_pad_x = f.padding_x.min((inner_w * 0.09).max(2.0)).max(0.0) + floating_shadow_extent(&f);
        let eff_pad_y = f.padding_y.min((inner_h * 0.08).max(2.0)).max(0.0) + floating_shadow_extent(&f);
        let lyrics_area = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .when(vertical, |d| d.h_full())
            .when(!vertical, |d| d.w_full())
            .px(px(eff_pad_x))
            .py(px(eff_pad_y))
            .when(f.locked, |d| d.justify_center())
            .child(lyrics)
            .into_any_element();

        // Static/interactive background and border cover ONLY the lyric box.
        let content = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .when(vertical, |d| d.h_full())
            .when(!vertical, |d| d.w_full())
            .bg(bg)
            .rounded(px(f.corner_radius))
            // 不裁剪子元素：歌词阴影/描边可以超出文字盒绘制（窗口尺寸已在
            // desired_floating_size 里预留外扩边距），否则最后一行向下阴影
            // 会被圆角容器底边截断。
            .when(f.container_border && f.border_width > 0.0, |d| {
                d.border(px(f.border_width)).border_color(border)
            })
            .child(lyrics_area)
            .into_any_element();

        let toolbar_slot: AnyElement = if let Some(tb_el) = toolbar {
            tb_el
        } else if rhythm_on && rhythm_show {
            // Toolbar hidden: the rhythm strip keeps running and takes over this
            // toolbar band, hugging the lyric box edge; the outer rhythm band
            // stays an empty placeholder, so the lyric box never moves/resizes.
            let strip = strip_inner();
            if vertical {
                let wrap = div()
                    .relative()
                    .flex_shrink_0()
                    .h_full()
                    .w(px(tb.thickness))
                    .flex_row()
                    .items_center();
                // Left band: strip hugs the content on its right edge; Right band:
                // hugs the content on its left edge.
                let wrap = if side == FloatingToolbarSide::Left {
                    wrap.justify_end()
                } else {
                    wrap.justify_start()
                };
                wrap.child(strip).into_any_element()
            } else {
                let wrap = div()
                    .relative()
                    .flex_shrink_0()
                    .w_full()
                    .h(px(tb.thickness))
                    .flex_col()
                    .items_center();
                // Top band: strip hugs the content on its bottom edge; Bottom
                // band: hugs the content on its top edge.
                let wrap = if side == FloatingToolbarSide::Top {
                    wrap.justify_end()
                } else {
                    wrap.justify_start()
                };
                wrap.child(strip).into_any_element()
            }
        } else if vertical {
            // Empty slot with exactly the live toolbar's width.
            div().flex_shrink_0().h_full().w(px(tb.thickness)).into_any_element()
        } else {
            div().flex_shrink_0().w_full().h(px(tb.thickness)).into_any_element()
        };

        // Unified, individually adjustable gaps: rhythm ↔ bars/toolbar
        // (`rhythm_gap`) and bars ↔ toolbar (`toolbar_gap`). Explicit spacer
        // children keep the reserved size and the painted layout identical,
        // so groups can never overlap or drift apart.
        let spacer = |gap: f32| -> AnyElement {
            if vertical {
                div().flex_shrink_0().h_full().w(px(gap.max(0.0))).into_any_element()
            } else {
                div().flex_shrink_0().w_full().h(px(gap.max(0.0))).into_any_element()
            }
        };
        let rhythm_spacer = if rhythm_on { spacer(f.rhythm_gap) } else { div().into_any_element() };
        let mut outer = div()
            .flex()
            .size_full()
            .when(vertical, |d| d.flex_row())
            .when(!vertical, |d| d.flex_col());
        // Always use the same slot tree: when the toolbar is hidden its slots
        // are zero-paint placeholders of identical size, so the lyric box is
        // the fixed baseline and the toolbar/bars/rhythm appear beside it
        // without ever moving or resizing the lyrics.
        match side {
            FloatingToolbarSide::Top | FloatingToolbarSide::Left => {
                outer = outer
                    .child(rhythm_slot)
                    .child(rhythm_spacer)
                    .child(bar_strip)
                    .child(spacer(f.toolbar_gap))
                    .child(toolbar_slot)
                    .child(content);
            }
            FloatingToolbarSide::Bottom | FloatingToolbarSide::Right => {
                outer = outer
                    .child(content)
                    .child(toolbar_slot)
                    .child(spacer(f.toolbar_gap))
                    .child(bar_strip)
                    .child(rhythm_spacer)
                    .child(rhythm_slot);
            }
        }
        let mut root = div()
            .id("floating-lyrics-root")
            .relative()
            .size_full()
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if *hovered {
                    this.hovered = true;
                    this.hide_at = None;
                    this.last_activity = Instant::now();
                    cx.notify();
                } else {
                    this.hovered = false;
                    this.hide_at = Some(
                        Instant::now()
                            + Duration::from_millis(this.settings.hover_hide_delay_ms as u64),
                    );
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, _| {
                    if !this.settings.locked && this.bar_drag.borrow().is_none() {
                        this.begin_gesture(GestureKind::Move, event, window);
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                // A captured bar drag owns the pointer until release: moving
                // onto the lyrics or across into the other bar keeps updating
                // the original bar (clamped), never starts a window drag.
                let drag = this.bar_drag.borrow().as_ref().copied();
                if let Some(drag) = drag {
                    cx.stop_propagation();
                    this.apply_bar_drag(drag, event.position, false, cx);
                    this.last_activity = Instant::now();
                    return;
                }
                this.update_gesture(event, window, cx);
            }))
            .capture_any_mouse_up(cx.listener(|this, event: &MouseUpEvent, _window, cx| {
                if this.bar_drag.borrow().is_some() {
                    cx.stop_propagation();
                    this.finish_bar_drag(Some(event.position), cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _event: &MouseUpEvent, _window, cx| {
                    if this.bar_drag.borrow().is_none() {
                        this.finish_gesture(cx);
                    }
                }),
            )
            .child(outer);

        // Four invisible corner hotspots let the window be resized like a
        // normal Windows window from any corner (no icon to grab). Dragging
        // turns auto-fit off; "Reset Size" in settings restores hugging.
        if !f.locked {
            root = root
                .child(resize_corner("floating-resize-tl", GestureKind::ResizeTL, true, false, true, false, cx))
                .child(resize_corner("floating-resize-tr", GestureKind::ResizeTR, true, false, false, true, cx))
                .child(resize_corner("floating-resize-bl", GestureKind::ResizeBL, false, true, true, false, cx))
                .child(resize_corner("floating-resize-br", GestureKind::ResizeBR, false, true, false, true, cx));
        }
        root
    }
}


/// The tiny unlock hotzone shown only while the overlay is locked. It is
/// invisible until the pointer enters it, then shows a lock button; clicking
/// unlocks the overlay.
pub struct FloatingUnlock {
    pub(super) app: Entity<AppView>,
    #[allow(dead_code)]
    pub(super) hwnd: Option<isize>,
    pub(super) hovered: bool,
    pub(super) _app: Subscription,
}


impl FloatingUnlock {
    pub fn new(app: Entity<AppView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let observed = cx.observe(&app, |_, _, cx| cx.notify());
        Self {
            app,
            hwnd: window_hwnd(window),
            hovered: false,
            _app: observed,
        }
    }
}


impl Render for FloatingUnlock {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (locked, bg_hex, bg_op) = {
            let f = &self.app.read(cx).settings.floating;
            (f.locked, f.bg_idle.clone(), f.bg_idle_opacity)
        };
        let app = self.app.clone();
        // The square backdrop is exactly the static (idle) background colour
        // and opacity, just big enough to sit behind the lock icon.
        let plate = color(&bg_hex, bg_op, [0, 0, 0, 255]);
        div()
            .id("floating-unlock-hotzone")
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if this.hovered != *hovered {
                    this.hovered = *hovered;
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .on_click(cx.listener(move |_, _, _, cx| {
                let _ = app.update(cx, |view, cx| {
                    view.update_floating(cx, |s| {
                        s.locked = false;
                    })
                });
            }))
            .when(locked && self.hovered, |d| {
                // Shown only while the pointer is near (inside the 44 px
                // hotzone); hidden otherwise. No circle, no text.
                let ink = rgba(0xFFFFFFFF);
                let shadow = rgba(0x000000C8);
                d.child(div()
                    .relative()
                    .w(px(18.))
                    .h(px(18.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(0.))
                    .bg(plate)
                    .children([(-1.5_f32, 0.0_f32), (1.5, 0.0), (0.0, -1.5), (0.0, 1.5), (1.0, 1.0)].into_iter().map(|(dx, dy)| {
                        div()
                            .absolute()
                            .left(px(dx))
                            .top(px(dy))
                            .child(Icon::new(IconName::Lock).size(px(16.)).text_color(shadow))
                    }))
                    .child(Icon::new(IconName::Lock).size(px(16.)).text_color(ink)))
            })
    }
}
// ---- AppView integration ---------------------------------------------------

