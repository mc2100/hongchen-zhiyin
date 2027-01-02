//! Native desktop floating lyrics overlay: a small, always-on-top,
//! click-through-when-locked window drawn by GPUI's D3D11 renderer.
//!
//! Everything in this file is lightweight and always part of the app. Heavy
//! capabilities (translation models, pronunciation dictionaries, Folia
//! effects, WebView2) are settings-gated and live in their own modules; while
//! their switches are off they create no threads, no requests and no windows.


use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_lyrics::Line;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::settings::{
    parse_hex_rgba, BarKind, FloatingAlign, FloatingBarColorMode, FloatingBarStyle, FloatingKaraoke,
    FloatingKaraokeFallback, FloatingLyricFit, FloatingOrientation, FloatingRhythmStyle, FloatingSettings,
    FloatingToolbarSide, Language, TranslationMode,
};
use crate::floating_art::{self, JellyColors, JellyTuning};
use crate::floating_params as fp;
use crate::AppView;


mod geometry;
mod paint;
mod gesture;
mod render;

use geometry::*;
use paint::*;
use gesture::*;
use render::*;

/// Returns the raw Win32 handle of a GPUI window, if it is a Win32 window.
pub(crate) fn window_hwnd(window: &Window) -> Option<isize> {
    let handle = <Window as HasWindowHandle>::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
        _ => None,
    }
}


/// 小容量 LRU：缓存整形过的行宽/字宽，容量满时淘汰最久未用的条目，而不是
/// 整表 `clear()`。整表清空会让之后一整轮歌词全部重新 `shape_line`，在长句、
/// 竖排切换或字号频繁变化时造成可见的重复整形抖动。
struct LruMap<K: Eq + std::hash::Hash + Clone, V> {
    map: HashMap<K, (V, u64)>,
    seq: u64,
    cap: usize,
}

impl<K: Eq + std::hash::Hash + Clone, V> LruMap<K, V> {
    fn new(cap: usize) -> Self {
        Self {
            map: HashMap::new(),
            seq: 0,
            cap,
        }
    }

    /// 命中时把条目标记为最近使用；未命中返回 `None`。
    fn get(&mut self, key: &K) -> Option<&V> {
        let (value, ts) = self.map.get_mut(key)?;
        self.seq += 1;
        *ts = self.seq;
        Some(value)
    }

    /// 写入或更新；容量满时先淘汰时间戳最小（最久未用）的条目。
    fn insert(&mut self, key: K, value: V) {
        if self.map.contains_key(&key) {
            self.seq += 1;
            self.map.insert(key, (value, self.seq));
            return;
        }
        if self.map.len() >= self.cap {
            let victim = self
                .map
                .iter()
                .min_by_key(|(_, (_, ts))| *ts)
                .map(|(k, _)| k.clone());
            if let Some(victim) = victim {
                self.map.remove(&victim);
            }
        }
        self.seq += 1;
        self.map.insert(key, (value, self.seq));
    }
}


pub fn startup_floating(view: &mut AppView, cx: &mut Context<AppView>) {
    if view.settings.floating.enabled {
        view.open_floating_windows(cx);
    }
}


impl AppView {
    /// Mutates the floating settings, saves them, and opens/closes/syncs the
    /// native windows as needed. Called from the overlay toolbar, hotzone and
    /// settings page so every entry point shares one path.
    pub fn toggle_floating_enabled(&mut self, cx: &mut Context<Self>) {
        self.update_floating(cx, |s| {
            s.enabled = !s.enabled;
        });
    }

    pub(crate) fn update_floating(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut FloatingSettings),
    ) {
        edit(&mut self.settings.floating);
        self.settings.floating = self.settings.floating.clone().sanitized();
        self.settings.save();
        // Whole-window corner preference is global, not tied to the heavy
        // stage; apply it immediately even if the main window is currently
        // covered by the settings window.
        jiyin_platform::set_stage_round(self.main_hwnd, self.settings.floating.window_round_corners);
        if self.settings.floating.enabled {
            if self.floating.overlay.is_none() && !self.floating.opening {
                self.open_floating_windows(cx);
            } else {
                self.sync_floating_native(cx);
            }
        } else {
            self.close_floating_windows(cx);
        }
        cx.notify();
    }

    /// Puts the overlay back near the bottom-centre of the primary display.
    pub(crate) fn reset_floating_position(&mut self, cx: &mut Context<Self>) {
        let vertical = self.settings.floating.orientation == FloatingOrientation::Vertical;
        let (w, h) = (self.settings.floating.width, self.settings.floating.height);
        let (mut x, mut y) = (640.0_f32, 640.0_f32);
        if let Some(display) = cx.primary_display() {
            let b = display.visible_bounds();
            let dw = f32::from(b.size.width);
            let dh = f32::from(b.size.height);
            x = f32::from(b.origin.x) + (dw - w).max(0.0) / 2.0;
            y = f32::from(b.origin.y)
                + if vertical {
                    (dh - h - 80.0).max(20.0)
                } else {
                    (dh * 0.76).min((dh - h - 24.0).max(24.0)).max(0.0)
                };
        }
        // Position only: size is governed by auto-fit or the last corner drag.
        self.update_floating(cx, |s| {
            s.x = x;
            s.y = y;
            s.position_set = true;
        });
    }

    /// "Reset Size": turn auto-fit back on and immediately hug the lyrics
    /// again, keeping the visual centre/bottom anchored.
    pub(crate) fn reset_floating_size(&mut self, cx: &mut Context<Self>) {
        let snap = self.player.snapshot();
        self.update_floating(cx, |s| {
            s.auto_size = false;
            let (w, h) = desired_floating_size(&snap, s);
            let (w, h) = (w.max(80.0), h.max(46.0));
            if s.position_set {
                s.x -= (w - s.width) / 2.0;
                s.y -= h - s.height;
            }
            s.width = w;
            s.height = h;
        });
    }
    #[allow(dead_code)]
    pub(crate) fn adjust_floating_font(&mut self, delta: f32, cx: &mut Context<Self>) {
        self.update_floating(cx, |s| s.font_size += delta);
    }

    #[allow(dead_code)]
    pub(crate) fn adjust_floating_calibration(&mut self, delta_ms: i64, cx: &mut Context<Self>) {
        self.update_floating(cx, |s| s.calibration_ms += delta_ms);
    }

    pub(crate) fn open_floating_windows(&mut self, cx: &mut Context<Self>) {
        if self.floating.overlay.is_some() || self.floating.opening {
            return;
        }
        self.floating.opening = true;
        let app = cx.entity();
        cx.defer(move |cx| {
            let settings = app.read(cx).settings.floating.clone().sanitized();
            let overlay_options = overlay_options(&settings, cx);
            let hot_options = hotzone_options(&settings, cx);
            let overlay_app = app.clone();
            let hot_app = app.clone();
            let hot_hwnd_cell = Rc::new(Cell::new(None::<isize>));
            let hot_hwnd_in = hot_hwnd_cell.clone();
            let overlay_hwnd_cell = Rc::new(Cell::new(None::<isize>));
            let overlay_hwnd_in = overlay_hwnd_cell.clone();
            // Open straight through GPUI rather than `gpui_kit::open_window`:
            // that helper wraps the view in a component Root which paints an
            // opaque theme background and window border, which would hide the
            // transparent pixels this overlay relies on.
            let opened_overlay = cx.open_window(overlay_options, move |window, cx| {
                overlay_hwnd_in.set(window_hwnd(window));
                cx.new(|cx| FloatingLyrics::new(overlay_app.clone(), window, cx))
            });
            let opened_hot = cx.open_window(hot_options, move |window, cx| {
                hot_hwnd_in.set(window_hwnd(window));
                cx.new(|cx| FloatingUnlock::new(hot_app.clone(), window, cx))
            });
            cx.spawn(async move |cx| {
                let overlay = opened_overlay.await.ok();
                let hot = opened_hot.await.ok();
                let hot_hwnd = hot_hwnd_cell.get();
                let overlay_hwnd = overlay_hwnd_cell.get();
                app.update(cx, |view, cx| {
                    view.floating.opening = false;
                    if !view.settings.floating.enabled {
                        // Turned off while the windows were still opening.
                        if let Some(handle) = overlay {
                            let _ = handle.update(cx, |_, window, _| window.remove_window());
                        }
                        if let Some(handle) = hot {
                            let _ = handle.update(cx, |_, window, _| window.remove_window());
                        }
                        view.floating.overlay = None;
                        view.floating.unlock = None;
                        view.floating.overlay_hwnd = None;
                        view.floating.unlock_hwnd = None;
                        return;
                    }
                    match (overlay, hot) {
                        (Some(overlay_handle), Some(hot_handle)) => {
                            view.floating.overlay = Some(overlay_handle.into());
                            view.floating.unlock = Some(hot_handle.into());
                            view.floating.overlay_hwnd = overlay_hwnd;
                            view.floating.unlock_hwnd = hot_hwnd;
                            view.sync_floating_native(cx);
                        }
                        (overlay, hot) => {
                            if let Some(handle) = overlay {
                                let _ = handle.update(cx, |_, window, _| window.remove_window());
                            }
                            if let Some(handle) = hot {
                                let _ = handle.update(cx, |_, window, _| window.remove_window());
                            }
                        }
                    }
                });
            })
            .detach();
        });
    }
    pub(crate) fn close_floating_windows(&mut self, cx: &mut Context<Self>) {
        // 工具栏 X 的点击正发生在悬浮窗自己的事件回调里，此时该 Entity 正在被
        // update（leased），直接 handle.update(remove_window) 会失败被静默忽略，
        // 表现为点 X 没反应。失败时推迟到本次事件结束后的下一帧再移除。
        if let Some(handle) = self.floating.unlock.take() {
            if handle.update(cx, |_, window, _| window.remove_window()).is_err() {
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                });
            }
        }
        if let Some(handle) = self.floating.overlay.take() {
            if handle.update(cx, |_, window, _| window.remove_window()).is_err() {
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                });
            }
        }
        self.floating.overlay_hwnd = None;
        self.floating.unlock_hwnd = None;
    }

    pub(crate) fn sync_floating_native(&mut self, cx: &mut Context<Self>) {
        let Some(overlay) = self.floating.overlay_hwnd else {
            return;
        };
        let (locked, topmost, position_set, mut x, mut y, w, h) = {
            let f = &self.settings.floating;
            (
                f.locked,
                f.topmost.level(),
                f.position_set,
                f.x,
                f.y,
                f.width,
                f.height,
            )
        };
        jiyin_platform::style_floating_window(overlay, locked, topmost);
        // Growing the overlay (orientation switch, more lines, larger font)
        // must apply the new size and never push it off the screen, even
        // when the user has not dragged it yet (`position_set == false`).
        // Switching horizontal <-> vertical therefore always re-bounds the
        // native window, not just the inner layout.
        if let Some(display) = cx.primary_display() {
            let b = display.visible_bounds();
            let ox = f32::from(b.origin.x);
            let oy = f32::from(b.origin.y);
            let bw = f32::from(b.size.width);
            let bh = f32::from(b.size.height);
            if !position_set {
                x = ox + (bw - w).max(0.0) / 2.0;
                y = oy + (bh * 0.76).min((bh - h - 24.0).max(24.0)).max(0.0);
            }
            let cx0 = x.clamp(ox, (ox + bw - w).max(ox));
            let cy0 = y.clamp(oy, (oy + bh - h).max(oy));
            if position_set && ((cx0 - x).abs() > 0.5 || (cy0 - y).abs() > 0.5) {
                x = cx0;
                y = cy0;
                self.settings.floating.x = x;
                self.settings.floating.y = y;
                self.settings.save();
            } else {
                x = cx0;
                y = cy0;
            }
        }
        jiyin_platform::set_floating_bounds_logical(overlay, x, y, w, h);
        if let Some(unlock) = self.floating.unlock_hwnd {
            jiyin_platform::style_floating_window(unlock, false, 0);
            let (ax, ay) = toolbar_unlock_anchor(&self.settings.floating);
            jiyin_platform::place_floating_hotzone(
                overlay,
                unlock,
                ax,
                ay,
                44.0,
                locked,
            );
        }
    }
}


#[cfg(test)]
mod floating_cache_tests {
    use super::LruMap;

    #[test]
    fn lru_keeps_entries_within_capacity() {
        let mut cache: LruMap<(u32, u32), f32> = LruMap::new(4);
        for i in 0..4 {
            cache.insert((i, 0), i as f32);
        }
        for i in 0..4 {
            assert_eq!(cache.get(&(i, 0)), Some(&(i as f32)));
        }
    }

    #[test]
    fn lru_evicts_oldest_on_overflow() {
        let mut cache: LruMap<(u32, u32), f32> = LruMap::new(4);
        for i in 0..4 {
            cache.insert((i, 0), i as f32);
        }
        // 第 5 条进入，最久未用的 (0,0) 被淘汰。
        cache.insert((4, 0), 4.0);
        assert!(cache.get(&(0, 0)).is_none());
        for i in 1..=4 {
            assert_eq!(cache.get(&(i, 0)), Some(&(i as f32)));
        }
    }

    #[test]
    fn lru_hit_refreshes_recency() {
        let mut cache: LruMap<(u32, u32), f32> = LruMap::new(4);
        for i in 0..4 {
            cache.insert((i, 0), i as f32);
        }
        // 重新访问 (0,0)，使其成为最近使用；再写入新条目时淘汰最久未用的 (1,0)。
        assert_eq!(cache.get(&(0, 0)), Some(&0.0));
        cache.insert((4, 0), 4.0);
        assert!(cache.get(&(1, 0)).is_none());
        assert_eq!(cache.get(&(0, 0)), Some(&0.0));
        for i in 2..=4 {
            assert_eq!(cache.get(&(i, 0)), Some(&(i as f32)));
        }
    }

    #[test]
    fn lru_update_refreshes_and_keeps_size() {
        let mut cache: LruMap<(u32, u32), f32> = LruMap::new(2);
        cache.insert((1, 0), 1.0);
        cache.insert((2, 0), 2.0);
        cache.insert((1, 0), 10.0);
        assert_eq!(cache.get(&(1, 0)), Some(&10.0));
        assert_eq!(cache.get(&(2, 0)), Some(&2.0));
        assert_eq!(cache.map.len(), 2);
    }
}
