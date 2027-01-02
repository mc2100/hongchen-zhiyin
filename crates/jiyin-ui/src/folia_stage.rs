//! Hybrid heavy stage runtime: the untouched Folia web renderer hosted in a
//! child WebView2 window, driven by local OBS-compatible SSE events.
//!
//! Light stage remains the app's native GPUI stage. This module is started
//! only when the listener explicitly enabled the downloaded `stage-folia`
//! component and the Now Playing -> Stage page is visible; leaving that page,
//! minimizing or switching heavy off kills the host process and stops the
//! local server (nothing stays mounted).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug)]
pub enum FoliaAction {
    Leave,
    TogglePlay,
    Next,
    Prev,
}

#[derive(Clone, Debug, Default)]
pub struct FoliaPatch {
    pub mode: Option<String>,
    pub background: Option<String>,
    pub scale: Option<f32>,
    pub animation: Option<String>,
    pub translation: Option<bool>,
    pub font: Option<String>,
}

pub fn window_minimized(hwnd: isize) -> bool {
    if hwnd == 0 { return false; }
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn IsIconic(hwnd: isize) -> i32;
        }
        unsafe { IsIconic(hwnd) != 0 }
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        false
    }
}

struct Shared {
    shutdown: AtomicBool,
    config: Mutex<String>,
    config_version: AtomicU64,
    clock: Mutex<String>,
    audio: Mutex<String>,
    /// Bumped whenever a config/clock/audio payload actually changes. The SSE
    /// writer waits on `wake` instead of polling every 60 ms, so a pause or
    /// seek reaches Folia in the same frame as the click (the old 60 ms sleep
    /// added up to ~2 frames of late picture).
    rev: Mutex<u64>,
    wake: Condvar,
    actions: Mutex<Vec<FoliaAction>>,
    patches: Mutex<Vec<FoliaPatch>>,
    hud: Mutex<String>,
    custom_bg: Mutex<Option<(PathBuf, String)>>,
    /// Comma-joined mod ids required by the currently selected style. `None`
    /// until the host has applied its settings; `Some("")` means a builtin
    /// style that needs no community mods.
    stage_mod_ids: Mutex<Option<String>>,
    token: String,
    root: PathBuf,
}

struct Server {
    shared: Arc<Shared>,
    join: Option<JoinHandle<()>>,
    pub port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::SeqCst);
        self.shared.wake.notify_all();
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

/// Folia's accepted lyric render scales (the `Ge` list in the Folia bundle).
/// Any other value is silently dropped by Folia itself and falls back to 1,
/// so the Rust side snaps to the nearest preset before asking for a reload.
pub const QUALITY_SCALES: [f32; 5] = [0.5, 0.75, 1.0, 1.5, 2.0];

/// Default antialias when the requested value is not one Folia accepts.
pub const QUALITY_AA_DEFAULT: &str = "auto";

/// Snap a requested render scale to the nearest Folia-accepted preset.
/// Non-finite / out-of-range values fall back to the 1.0 preset.
pub fn normalize_quality_scale(scale: f32) -> f32 {
    if scale.is_nan() || scale <= 0.0 {
        return 1.0;
    }
    if scale.is_infinite() {
        return 2.0;
    }
    let mut best = QUALITY_SCALES[0];
    let mut best_d = (scale - best).abs();
    for &s in QUALITY_SCALES.iter().skip(1) {
        let d = (scale - s).abs();
        if d < best_d {
            best = s;
            best_d = d;
        }
    }
    best
}

/// The next lower accepted scale preset below `cur` (same fps/aa). If `cur`
/// is already the lowest preset it is returned unchanged so callers never
/// loop on an impossible fallback.
pub fn previous_quality_preset(mut cur: QualityKey) -> QualityKey {
    let mut lower: Option<f32> = None;
    for &s in QUALITY_SCALES.iter() {
        if s < cur.scale - 0.0001 {
            lower = Some(s);
        }
    }
    if let Some(s) = lower {
        cur.scale = s;
    }
    cur
}

/// Normalize an antialias choice to Folia's accepted `auto`/`on`/`off` set.
pub fn normalize_quality_aa(aa: &str) -> &'static str {
    match aa {
        "on" => "on",
        "off" => "off",
        _ => QUALITY_AA_DEFAULT,
    }
}

/// One committed quality triple: frame rate, lyric render scale, antialias.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QualityKey {
    pub fps: u32,
    pub scale: f32,
    pub aa: &'static str,
}

impl QualityKey {
    /// Normalize a raw requested triple into a Folia-safe key.
    pub fn normalize(fps: u32, scale: f32, aa: &str) -> Self {
        Self {
            fps: fps.clamp(10, 60),
            scale: normalize_quality_scale(scale),
            aa: normalize_quality_aa(aa),
        }
    }

    /// The built-in fallback used when no last-good quality exists yet.
    pub fn default_key() -> Self {
        Self { fps: 30, scale: 1.0, aa: QUALITY_AA_DEFAULT }
    }
}

/// Outcome of consulting the quality guard when a new quality arrives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum QualityRequest {
    /// Already running this quality; do nothing.
    Noop,
    /// A reload with this exact quality is already in flight; do not resend.
    AlreadyPending,
    /// Dispatch a quality reload to the host now.
    Dispatch,
}

/// Outcome of a per-tick quality check: the in-flight reload either painted
/// successfully, timed out / lost its WebGL context, or is still pending.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum QualityVerdict {
    /// No reload in flight, or still waiting for the next confirmation tick.
    Pending,
    /// The pending quality painted a real frame: it is now the last-good.
    Committed,
    /// The pending quality failed; roll back to `fallback`.
    Fallback { fallback: QualityKey },
}

/// Pure, WebView2-independent fallback state machine for Folia quality
/// changes. The runtime feeds it page-ready/frame/context-loss observations;
/// it decides when to commit a new quality and when to roll back.
///
/// Invariants:
/// * A fallback never targets `None` or the same bad value that just failed.
/// * While a reload is pending, repeated identical requests are suppressed so
///   the host is not asked to reload every tick.
#[derive(Clone, Debug)]
pub struct QualityGuard {
    committed: Option<QualityKey>,
    last_good: Option<QualityKey>,
    /// The confirmed-good quality before the current commit, kept so a context
    /// loss discovered *after* a seemingly successful reload can roll back.
    previous_good: Option<QualityKey>,
    pending: Option<QualityKey>,
    pending_since: Option<Instant>,
    /// A quality that already failed and was rolled back. The same value is
    /// not re-dispatched every tick, even though the raw setting still holds
    /// it; only a genuinely different setting gets a fresh reload.
    rejected: Option<QualityKey>,
    timeout: Duration,
}

impl Default for QualityGuard {
    fn default() -> Self {
        Self {
            committed: None,
            last_good: None,
            previous_good: None,
            pending: None,
            pending_since: None,
            rejected: None,
            timeout: Duration::from_secs(5),
        }
    }
}

impl QualityGuard {
    #[allow(dead_code)]
    pub fn with_timeout(timeout: Duration) -> Self {
        let mut g = Self::default();
        g.timeout = timeout;
        g
    }

    /// Record that the running host is now showing `key` (used at boot).
    pub fn mark_committed(&mut self, key: QualityKey) {
        self.committed = Some(key);
        self.last_good = Some(key);
        self.pending = None;
        self.pending_since = None;
    }

    /// Register a requested quality change. Returns what the runtime should do.
    pub fn request(&mut self, next: QualityKey, now: Instant) -> QualityRequest {
        if self.pending.is_some() {
            return if self.pending == Some(next) {
                QualityRequest::AlreadyPending
            } else {
                // A newer request supersedes the earlier in-flight one; treat it
                // as a fresh dispatch so the newest setting wins the reload.
                self.pending = Some(next);
                self.pending_since = Some(now);
                self.rejected = None;
                QualityRequest::Dispatch
            };
        }
        if self.committed == Some(next) || self.rejected == Some(next) {
            return QualityRequest::Noop;
        }
        self.pending = Some(next);
        self.pending_since = Some(now);
        self.rejected = None;
        QualityRequest::Dispatch
    }

    /// Per-tick evaluation. `ready` is true when the host reports a fresh
    /// page-ready and frame heartbeat after the reload; `context_lost` marks
    /// a WebGL/WebGPU context loss detected by the page.
    pub fn evaluate(&mut self, now: Instant, ready: bool, context_lost: bool) -> QualityVerdict {
        let Some(pending) = self.pending else {
            // A context loss can surface after a reload already looked ready
            // (GPU allocation fails a little later). Roll back one preset to
            // the previous good quality / next lower scale and redraw.
            if context_lost {
                if let Some(cur) = self.committed {
                    let prev = self
                        .previous_good
                        .filter(|g| *g != cur && g.scale < cur.scale - 0.0001)
                        .unwrap_or_else(|| previous_quality_preset(cur));
                    if prev != cur {
                        self.rejected = Some(cur);
                        self.committed = Some(prev);
                        self.last_good = Some(prev);
                        self.previous_good = Some(prev);
                        return QualityVerdict::Fallback { fallback: prev };
                    }
                }
            }
            return QualityVerdict::Pending;
        };
        if ready && !context_lost {
            if self.committed != Some(pending) {
                self.previous_good = self.committed;
            }
            self.committed = Some(pending);
            self.last_good = Some(pending);
            self.pending = None;
            self.pending_since = None;
            self.rejected = None;
            return QualityVerdict::Committed;
        }
        let elapsed = self.pending_since.map(|t| now.saturating_duration_since(t));
        let timed_out = elapsed.is_some_and(|e| e >= self.timeout);
        if context_lost || timed_out {
            // Roll back to the last confirmed-good quality. Never fall back to
            // the pending value that just failed, and never to an unset target.
            let fallback = self
                .last_good
                .or(self.committed)
                .filter(|g| *g != pending)
                .unwrap_or_else(QualityKey::default_key);
            self.committed = Some(fallback);
            self.last_good = Some(fallback);
            self.previous_good = Some(fallback);
            self.pending = None;
            self.pending_since = None;
            // Remember the failed value so the next ticks do not ask the host
            // to reload back into it every frame; a different setting may.
            self.rejected = Some(pending);
            return QualityVerdict::Fallback { fallback };
        }
        QualityVerdict::Pending
    }

    /// The quality currently committed to the running host (if any).
    pub fn committed(&self) -> Option<QualityKey> {
        self.committed
    }

    /// The quality currently awaiting confirmation, if a reload is in flight.
    #[allow(dead_code)]
    pub fn pending(&self) -> Option<QualityKey> {
        self.pending
    }

    /// An asynchronous page navigation (style mod switch, not a quality
    /// change) is about to replace the document. Any pending quality-reload
    /// confirmation belonged to the old page and its timer must not expire
    /// against the new page's (possibly slower) community-mod boot. Keep the
    /// committed/last-good values so the next tick can simply re-request the
    /// desired quality against the fresh document.
    pub fn note_external_navigation(&mut self) {
        self.pending = None;
        self.pending_since = None;
    }
}

/// Pure lifecycle decision for whether the heavy-stage host may be mounted this
/// tick. An explicit user entry (Stage pane or a pending Stage switch) always
/// overrides the prewarm suppression; suppression only ever blocks proactive
/// background prewarming, never an intentional entry.
pub fn stage_host_allowed(
    heavy_enabled: bool,
    window_visible: bool,
    now_playing_open: bool,
    wants_stage: bool,
    prewarm_enabled: bool,
    prewarm_suppressed: bool,
) -> bool {
    if !heavy_enabled || !window_visible {
        return false;
    }
    if wants_stage && now_playing_open {
        return true;
    }
    prewarm_enabled && !prewarm_suppressed
}

#[derive(Default)]
pub struct FoliaStageRuntime {
    server: Option<Server>,
    host: Option<crate::folia_embedded::EmbeddedHost>,
    parent_hwnd: isize,
    error: Option<String>,
    cfg_key: u64,
    cfg_ready: bool,
    /// Quality currently applied to the running host (normalized, committed).
    quality: Option<QualityKey>,
    /// Fallback state machine for quality changes: tracks the in-flight
    /// reload, the last confirmed-good quality and any required rollback.
    quality_guard: QualityGuard,
    /// Comma-joined mod ids the running page needs for its current style.
    mod_key: String,
    mod_key_init: bool,
    /// First time the host reported itself visible. The main window stays
    /// opaque until WebView2 has had time to composite its real Folia frame
    /// behind it, so uncovering never exposes the white default surface.
    shown_since: std::cell::Cell<Option<std::time::Instant>>,
}

impl FoliaStageRuntime {
    pub fn is_active(&self) -> bool {
        self.host.is_some() && self.server.is_some()
    }

    /// True when the embedded host has acknowledged that it is visible with a
    /// valid rect. The main window only switches transparent after this, so
    /// the desktop can never flash through while WebView2 is still starting.
    pub fn host_shown(&self) -> bool {
        if !self.is_active() || !self.host.as_ref().is_some_and(|h| h.shown()) {
            self.shown_since.set(None);
            return false;
        }
        let first = match self.shown_since.get() {
            Some(t) => t,
            None => {
                let now = std::time::Instant::now();
                self.shown_since.set(Some(now));
                now
            }
        };
        // WebView2 already reported a real painted DOM/canvas frame (`jiyin-ready`)
        // before `shown` flips; a short 1.0 s settle lets the compositor present
        // it behind our opaque window, so first entry is fast and still never
        // exposes the white default surface. Returning from another pane uses
        // the parked host and skips this wait entirely.
        // `shown` now only flips after Chromium delivered a real rAF paint
        // heartbeat following ShowWindow, so a short settle is enough.
        first.elapsed() >= std::time::Duration::from_millis(400)
    }

    /// HWND of the running embedded host once it has announced itself. The
    /// main window uses it to mirror the host on WM_MOVE/WM_SIZE synchronously.
    pub fn host_hwnd(&mut self) -> isize {
        if !self.is_active() {
            return 0;
        }
        self.host.as_mut().map(|h| h.hwnd()).unwrap_or(0)
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    #[allow(dead_code)] // 舞台组件是否已安装，供舞台商店/状态展示复用
    pub fn is_installed(&self) -> bool {
        crate::style_pack::component_available("stage-folia")
    }

    /// Detects a host thread that failed or exited, tears down the local
    /// server, and records the reason. Returns false in that case.
    pub fn ensure_alive(&mut self) -> bool {
        let Some(host) = self.host.as_mut() else {
            return false;
        };
        if host.is_alive() {
            return true;
        }
        let msg = host
            .error()
            .unwrap_or("Folia 舞台宿主已退出（请确认 WebView2 Runtime 可用，或重新安装组件）")
            .to_string();
        self.host = None;
        if let Some(server) = self.server.take() {
            drop(server);
        }
        self.error = Some(msg);
        false
    }

    /// Starts the local server + WebView2 host for the installed component.
    pub fn start(&mut self, parent_hwnd: isize, fps: u32, render_scale: f32, antialias: &str) -> Result<(), String> {
        if self.is_active() {
            return Ok(());
        }
        self.stop();
        let dir = crate::style_pack::component_dir("stage-folia")
            .ok_or_else(|| "Folia 舞台组件未安装".to_string())?;
        let loader = dir.join("WebView2Loader.dll");
        let web_root = dir.join("folia");
        if !loader.is_file() || !web_root.join("index.html").is_file() {
            let msg = "Folia 舞台组件不完整（缺少 WebView2Loader.dll 或 folia/index.html）".to_string();
            self.error = Some(msg.clone());
            return Err(msg);
        }
        if parent_hwnd == 0 {
            let msg = "主窗口句柄不可用".to_string();
            self.error = Some(msg.clone());
            return Err(msg);
        }
        let mut bound = None;
        for candidate in 39127u16..=39167u16 {
            if let Ok(l) = TcpListener::bind(("127.0.0.1", candidate)) {
                bound = Some(l);
                break;
            }
        }
        // A stable localhost port keeps WebView2's HTTP cache / origin storage
        // warm between mounts, which noticeably shortens the next Folia start.
        let listener = match bound {
            Some(l) => l,
            None => TcpListener::bind("127.0.0.1:0").map_err(|e| format!("启动本地舞台服务失败: {e}"))?,
        };
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let _ = listener.set_nonblocking(true);
        let token = format!("{:x}", now_ms() ^ (std::process::id() as u64) << 17);
        let shared = Arc::new(Shared {
            shutdown: AtomicBool::new(false),
            config: Mutex::new(String::new()),
            config_version: AtomicU64::new(0),
            clock: Mutex::new("{\"currentTime\":0,\"duration\":0,\"playerState\":\"IDLE\",\"sentAtMs\":0,\"playbackRate\":1}".into()),
            audio: Mutex::new("{\"audioPower\":0,\"bands\":{\"bass\":0,\"lowMid\":0,\"mid\":0,\"vocal\":0,\"treble\":0},\"spectrum\":[],\"sentAtMs\":0}".into()),
            rev: Mutex::new(0),
            wake: Condvar::new(),
            actions: Mutex::new(Vec::new()),
            patches: Mutex::new(Vec::new()),
            hud: Mutex::new("{}".into()),
            custom_bg: Mutex::new(None),
            stage_mod_ids: Mutex::new(None),
            token: token.clone(),
            root: web_root,
        });
        let srv_shared = shared.clone();
        // Non-blocking accept loop; each request runs on a small detached
        // thread so an open SSE stream never blocks assets or HUD feedback.
        let join = std::thread::Builder::new()
            .name("jiyin-folia-http".into())
            .spawn(move || {
                while !srv_shared.shutdown.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let s = srv_shared.clone();
                            let _ = std::thread::Builder::new()
                                .name("jiyin-folia-conn".into())
                                .spawn(move || handle_conn(stream, s));
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(15));
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(25)),
                    }
                }
            })
            .map_err(|e| format!("启动舞台服务线程失败: {e}"))?;
        self.server = Some(Server { shared, join: Some(join), port });
        let initial = QualityKey::normalize(fps, render_scale, antialias);
        let fps = initial.fps;
        let scale = initial.scale;
        let aa = initial.aa;
        let url = format!("http://127.0.0.1:{port}/index.html?obs=1&token={token}&scale={scale:.3}&aa={aa}");
        // The embedded host window fills the whole main client area and sits
        // directly below the transparent main window; the original GPUI Now
        // Playing chrome floats above it. Jiyin sends the exact logical rect
        // through shared memory whenever layout, DPI or animation changes.
        jiyin_platform::set_stage_host_window(0);
        // Keep the WebView2 profile outside the component folder so
        // uninstalling/replacing the component never races with locked cache
        // files. The folder has no manifest.json so refresh() ignores it.
        let data_dir = crate::style_pack::install_dir().join(".stage-folia-webview2");
        match crate::folia_embedded::EmbeddedHost::spawn(parent_hwnd, url, data_dir, &dir, fps) {
            Ok(host) => {
                self.parent_hwnd = parent_hwnd;
                self.host = Some(host);
                self.error = None;
                self.quality = Some(initial);
                self.quality_guard.mark_committed(initial);
                Ok(())
            }
            Err(e) => {
                let msg = format!("启动 Folia WebView2 舞台失败: {e}");
                self.error = Some(msg.clone());
                self.stop();
                Err(msg)
            }
        }
    }

    /// Applies frame-rate / render resolution / antialias changes to the running
/// host: FPS is updated instantly through the browser-side RAF gate; render
/// scale and antialias ask Folia to reload with its native quality key.
///
/// The request goes through [`QualityGuard`]: a reload already in flight is
/// not re-sent every tick, and a failed quality is later rolled back by
/// [`Self::check_quality`] instead of leaving a black canvas behind.
    pub fn sync_quality(&mut self, fps: u32, render_scale: f32, antialias: &str) {
        let next = QualityKey::normalize(fps, render_scale, antialias);
        let now = std::time::Instant::now();
        let Some(host) = self.host.as_mut() else { return };
        // FPS is live-applied through the RAF gate and never reloads the page.
        host.set_fps(next.fps);
        let committed = self.quality_guard.committed().unwrap_or(next);
        let same_resolution = (committed.scale - next.scale).abs() <= 0.00001
            && committed.aa == next.aa;
        if same_resolution {
            // FPS-only changes are already live: never enter the pending
            // reload-confirmation state (no reload heartbeat would arrive and
            // a timeout would wrongly roll the resolution/FPS back).
            if self.quality_guard.pending().is_none() && committed != next {
                self.quality_guard.mark_committed(next);
                self.quality = Some(next);
            }
            return;
        }
        let verdict = self.quality_guard.request(next, now);
        if matches!(verdict, QualityRequest::Noop | QualityRequest::AlreadyPending) {
            return;
        }
        host.set_quality(next.scale, next.aa);
    }

    /// Per-tick fallback check for an in-flight quality reload. If the new page
    /// reports a fresh ready + frame heartbeat, the quality is committed. If
    /// the reload timed out or the page reports a WebGL context loss, the host
    /// is asked to reload back to the last confirmed-good quality (never the
    /// failed value, never an unset target). Returns the quality the host
    /// ended up on when a fallback was applied.
    pub fn check_quality(&mut self, now: std::time::Instant) -> Option<QualityKey> {
        let Some(host) = self.host.as_mut() else {
            self.quality_guard = QualityGuard::default();
            self.quality = None;
            return None;
        };
        let ready = host.page_ready() && host.frame_ready();
        let context_lost = host.context_lost();
        match self.quality_guard.evaluate(now, ready, context_lost) {
            QualityVerdict::Committed => {
                self.quality = self.quality_guard.committed();
                None
            }
            QualityVerdict::Fallback { fallback } => {
                self.quality = Some(fallback);
                host.set_fps(fallback.fps);
                host.set_quality(fallback.scale, fallback.aa);
                Some(fallback)
            }
            QualityVerdict::Pending => None,
        }
    }

    /// Tracks which community mods the current style needs. Returns true when
    /// the running page must be reloaded so `/jiyin-mod-list.json` serves the
    /// new mod set. Switching between two builtin styles that need no mods
    /// keeps the page as-is; entering a mod style or leaving one reloads so
    /// the old style mod is unloaded and memory is released. Two modes from
    /// the same community mod also reload: the new mode must be registered by
    /// a freshly booted mod bundle rather than relying on live config events.
    pub fn set_style_mods(&mut self, style: &str) -> bool {
        let mods_key = crate::folia_mods::mod_ids_for_style(style).join(",");
        if let Some(server) = self.server.as_ref() {
            *server.shared.stage_mod_ids.lock().unwrap_or_else(|e| e.into_inner()) = Some(mods_key.clone());
        }
        let key = stage_style_reload_key(style);
        if !self.mod_key_init {
            self.mod_key_init = true;
            self.mod_key = key;
            return false;
        }
        if self.mod_key == key {
            return false;
        }
        let old = std::mem::replace(&mut self.mod_key, key);
        self.mod_key != old
    }

    /// Reloads the embedded Folia page in place (dark background, no flash).
    pub fn reload_page(&mut self) {
        // A style reload replaces the whole document. Invalidate any pending
        // quality confirmation so its timeout cannot fire against this new
        // page and roll back a healthy preset.
        self.quality_guard.note_external_navigation();
        if let Some(host) = self.host.as_mut() {
            host.reload_page();
        }
    }

    pub fn stop(&mut self) {
        jiyin_platform::set_stage_host_window(0);
        if let Some(mut host) = self.host.take() {
            // Ask the embedded host thread's event loop to exit; tao drops the
            // WebView2 controller and tears down its helpers on this thread.
            host.stop();
        }
        // Stop the HTTP server only after the host has fully exited, so its
        // active SSE stream closes before the listener socket goes away.
        if let Some(server) = self.server.take() {
            drop(server);
        }
        self.parent_hwnd = 0;
        self.error = None;
        self.cfg_key = 0;
        self.cfg_ready = false;
        self.quality = None;
        self.quality_guard = QualityGuard::default();
        self.mod_key.clear();
        self.mod_key_init = false;
        self.shown_since.set(None);
    }

    /// Sends the stage viewport (logical pixels relative to the main window's
    /// client area) to the running host. `None` hides the host without
    /// killing it, which keeps pull-to-close/opening animations cheap and
    /// avoids tearing down WebView2 while the Now Playing layer moves.
    pub fn set_rect(&mut self, rect: Option<(f32, f32, f32, f32)>, scale: f32) {
        if !self.is_active() {
            return;
        }
        if let Some(host) = self.host.as_mut() {
            host.set_rect(rect, scale);
        }
    }

    /// Keeps the warm host visible behind the opaque main window but pauses
    /// its animation loop; used while another Now Playing pane is on screen.
    pub fn set_warm_rect(&mut self, rect: Option<(f32, f32, f32, f32)>, scale: f32) {
        if !self.is_active() {
            return;
        }
        if let Some(host) = self.host.as_mut() {
            host.set_warm_rect(rect, scale);
        }
    }

    /// Prewarm from the main interface (no Now Playing viewport measured yet):
    /// keep the host parked behind the opaque main window filling its client.
    pub fn set_warm_full(&mut self, scale: f32) {
        if !self.is_active() {
            return;
        }
        if let Some(host) = self.host.as_mut() {
            host.set_warm_full(scale);
        }
    }

    /// 同步主界面 UI 是否已隐藏，供 Folia 调整底部字幕/翻译行的落点。
    pub fn set_chrome_hidden(&mut self, hidden: bool) {
        if let Some(host) = self.host.as_mut() {
            host.set_chrome_hidden(hidden);
        }
    }

    /// True when `key` differs from the last config built for the running host.
    /// Lets the ticker skip cloning snapshot/settings and re-serializing the
    /// (potentially large) lyric config on every frame.
    pub fn config_changed(&self, key: u64) -> bool {
        !self.cfg_ready || self.cfg_key != key
    }

    /// Builds the config only when `key` changed. The built value is handed
    /// straight to `publish` (which owns the serialized copy in shared state),
    /// so we deliberately do not keep or clone a second full lyric JSON tree.
    pub fn config_for(&mut self, key: u64, build: impl FnOnce() -> serde_json::Value) -> serde_json::Value {
        self.cfg_key = key;
        self.cfg_ready = true;
        build()
    }

    pub fn publish(&self, config: Option<serde_json::Value>, clock: serde_json::Value, audio: serde_json::Value, hud: serde_json::Value) {
        let Some(server) = self.server.as_ref() else { return; };
        let s = &server.shared;
        let mut changed = false;
        if let Some(config) = config {
            let cfg = serde_json::to_string(&config).unwrap_or_default();
            let mut guard = s.config.lock().unwrap_or_else(|e| e.into_inner());
            if *guard != cfg {
                *guard = cfg;
                s.config_version.fetch_add(1, Ordering::SeqCst);
                changed = true;
            }
        }
        if let Ok(c) = serde_json::to_string(&clock) {
            let mut guard = s.clock.lock().unwrap_or_else(|e| e.into_inner());
            if *guard != c {
                *guard = c;
                changed = true;
            }
        }
        if let Ok(a) = serde_json::to_string(&audio) {
            let mut guard = s.audio.lock().unwrap_or_else(|e| e.into_inner());
            if *guard != a {
                *guard = a;
                changed = true;
            }
        }
        if let Ok(h) = serde_json::to_string(&hud) {
            let mut guard = s.hud.lock().unwrap_or_else(|e| e.into_inner());
            if *guard != h {
                *guard = h;
            }
        }
        if changed {
            *s.rev.lock().unwrap_or_else(|e| e.into_inner()) += 1;
            s.wake.notify_all();
        }
    }

    pub fn take_actions(&self) -> Vec<FoliaAction> {
        let Some(server) = self.server.as_ref() else { return Vec::new(); };
        std::mem::take(&mut *server.shared.actions.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn take_patches(&self) -> Vec<FoliaPatch> {
        let Some(server) = self.server.as_ref() else { return Vec::new(); };
        std::mem::take(&mut *server.shared.patches.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Serves the listener's own background picture to Folia's WebView2 from
    /// the same local origin as the stage (so no CORS / file:// restriction).
    pub fn set_custom_bg(&self, path: Option<PathBuf>) {
        let Some(server) = self.server.as_ref() else { return; };
        let value = path.and_then(|p| {
            if !p.is_file() {
                return None;
            }
            let mime = match p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
                "png" => "image/png",
                "webp" => "image/webp",
                "gif" => "image/gif",
                "bmp" => "image/bmp",
                "svg" => "image/svg+xml",
                _ => "image/jpeg",
            };
            Some((p, mime.to_string()))
        });
        *server.shared.custom_bg.lock().unwrap_or_else(|e| e.into_inner()) = value;
    }

    pub fn custom_bg_url(&self) -> Option<String> {
        let server = self.server.as_ref()?;
        Some(format!(
            "http://127.0.0.1:{}/stage/custom-bg?token={}",
            server.port, server.shared.token
        ))
    }
}

impl Drop for FoliaStageRuntime {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn handle_conn(mut stream: TcpStream, shared: Arc<Shared>) {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(600)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(600)));
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 2048];
    let header_end;
    loop {
        match stream.read(&mut tmp) {
            Ok(0) => return,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = find_bytes(&buf, b"\r\n\r\n") {
                    header_end = pos;
                    break;
                }
                if buf.len() > 64 * 1024 { return; }
            }
            Err(_) => return,
        }
    }
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.split("\r\n");
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    let path = target.split('?').next().unwrap_or("/");
    let query = target.split('?').nth(1).unwrap_or("");
    let mut content_length = 0usize;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse().unwrap_or(0);
            }
        }
    }
    let body_start = header_end + 4;
    let mut body = buf.get(body_start..).unwrap_or(&[]).to_vec();
    while body.len() < content_length.min(2 << 20) {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => body.extend_from_slice(&tmp[..n]),
            Err(_) => break,
        }
    }

    if path == "/obs/events" {
        let token_ok = query.split('&').any(|kv| kv == format!("token={}", shared.token));
        if !token_ok {
            let _ = write_all(&mut stream, b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n");
            return;
        }
        let _ = stream.set_write_timeout(Some(Duration::from_millis(2000)));
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\nAccess-Control-Allow-Origin: *\r\nX-Accel-Buffering: no\r\n\r\n"
        );
        if write_all(&mut stream, head.as_bytes()).is_err() { return; }
        let mut sent_version = u64::MAX;
        let mut sent_clock = String::new();
        let mut sent_audio = String::new();
        let mut last_rev = u64::MAX;
        while !shared.shutdown.load(Ordering::SeqCst) {
            let rev = *shared.rev.lock().unwrap_or_else(|e| e.into_inner());
            if rev != last_rev {
                last_rev = rev;
                let mut chunk = String::new();
                let ver = shared.config_version.load(Ordering::SeqCst);
                if ver != sent_version {
                    let cfg = shared.config.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    if !cfg.is_empty() {
                        chunk.push_str("event: config\ndata: ");
                        chunk.push_str(&cfg);
                        chunk.push_str("\n\n");
                        sent_version = ver;
                    }
                }
                let clock = shared.clock.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if clock != sent_clock {
                    chunk.push_str("event: clock\ndata: ");
                    chunk.push_str(&clock);
                    chunk.push_str("\n\n");
                    sent_clock = clock;
                }
                let audio = shared.audio.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if audio != sent_audio {
                    chunk.push_str("event: audio\ndata: ");
                    chunk.push_str(&audio);
                    chunk.push_str("\n\n");
                    sent_audio = audio;
                }
                if !chunk.is_empty() {
                    if stream.write_all(chunk.as_bytes()).is_err() { break; }
                    let _ = stream.flush();
                }
            }
            // Sleep until publish() bumps `rev` (or half a second passes to
            // notice server shutdown). No fixed 60 ms polling while idle.
            let guard = shared.rev.lock().unwrap_or_else(|e| e.into_inner());
            if *guard == last_rev && !shared.shutdown.load(Ordering::SeqCst) {
                let _ = shared.wake.wait_timeout(guard, Duration::from_millis(500));
            }
        }
        return;
    }

    if method == "POST" && path == "/stage/action" {
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
        let kind = value.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let action = match kind {
            "leave" | "close_heavy" => Some(FoliaAction::Leave),
            "toggle_play" | "play_pause" => Some(FoliaAction::TogglePlay),
            "next" => Some(FoliaAction::Next),
            "prev" => Some(FoliaAction::Prev),
            _ => None,
        };
        if let Some(a) = action {
            shared.actions.lock().unwrap_or_else(|e| e.into_inner()).push(a);
        }
        let _ = write_all(&mut stream, b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 11\r\n\r\n{\"ok\":true}");
        return;
    }

    if method == "POST" && path == "/stage/config" {
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
        let patch = FoliaPatch {
            mode: value.get("mode").and_then(|v| v.as_str()).map(|s| s.to_string()),
            background: value.get("background").and_then(|v| v.as_str()).map(|s| s.to_string()),
            scale: value.get("scale").and_then(|v| v.as_f64()).map(|v| v as f32),
            animation: value.get("animation").and_then(|v| v.as_str()).map(|s| s.to_string()),
            translation: value.get("translation").and_then(|v| v.as_bool()),
            font: value.get("font").and_then(|v| v.as_str()).map(|s| s.to_string()),
        };
        shared.patches.lock().unwrap_or_else(|e| e.into_inner()).push(patch);
        let _ = write_all(&mut stream, b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 11\r\n\r\n{\"ok\":true}");
        return;
    }

    if path == "/stage/hud-state" {
        let hud = shared.hud.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\n\r\n{}",
            hud.len(), hud
        );
        let _ = write_all(&mut stream, resp.as_bytes());
        return;
    }

    if path == "/stage/custom-bg" {
        let token_ok = query.split('&').any(|kv| kv == format!("token={}", shared.token));
        if !token_ok {
            let _ = write_all(&mut stream, b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n");
            return;
        }
        let bg = shared.custom_bg.lock().unwrap_or_else(|e| e.into_inner()).clone();
        match bg {
            Some((file, mime)) => match std::fs::read(&file) {
                Ok(bytes) => {
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
                        bytes.len()
                    );
                    let _ = write_all(&mut stream, head.as_bytes());
                    let _ = write_all(&mut stream, &bytes);
                }
                Err(_) => {
                    let _ = write_all(&mut stream, b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                }
            },
            None => {
                let _ = write_all(&mut stream, b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
            }
        }
        return;
    }

    if method != "GET" && method != "HEAD" {
        let _ = write_all(&mut stream, b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\n\r\n");
        return;
    }

    // Community Folia style mods: the injected `window.electron.mods` shim
    // reads this list synchronously before Folia boots, and each mod's client
    // entry (plus its relative modules/assets) is served from its folder.
    if path == "/jiyin-mod-params.json" || path == "/jiyin-mod-tunings.json" {
        let config_text = shared.config.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut out = serde_json::Map::new();
        let empty_f = std::collections::BTreeMap::new();
        let empty_s = std::collections::BTreeMap::new();
        if let Ok(mut cfg) = serde_json::from_str::<serde_json::Value>(&config_text) {
            // Be tolerant of a double-encoded payload; older builds cached the
            // config as a JSON string.
            if let Some(inner) = cfg.as_str() {
                if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(inner) { cfg = parsed; }
            }
            let mut style = cfg.get("visualizerMode").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let tunings: serde_json::Value = match cfg.get("visualizerTunings") {
                Some(serde_json::Value::String(s)) => serde_json::from_str(s).unwrap_or(serde_json::json!({})),
                Some(v) => v.clone(),
                None => serde_json::json!({}),
            };
            // Visualizer-style mods read their settings from Folium's param
            // store scope `visualizer:<mode id>` (e.g. `visualizer:lyric`).
            if style.starts_with("mod:") {
                if let Some(rest) = style.strip_prefix("mod:") {
                    if let Some((_mod_id, _viz_id)) = rest.split_once(':') {
                        let vals = tunings.get(&style).and_then(|v| v.as_object()).cloned().unwrap_or_default();
                        let scope_vals = if vals.is_empty() {
                            crate::folia_mods::mod_tuning_json(&style, &empty_f, &empty_s)
                                .and_then(|v| v.as_object().cloned()).unwrap_or_default()
                        } else { vals };
                        if !scope_vals.is_empty() {
                            out.insert(format!("visualizer:{rest}"), serde_json::Value::Object(scope_vals));
                        }
                    }
                }
            } else {
                // Tuning mods targeting a builtin style read from
                // `tuning:<tuning id>` (e.g. `tuning:sonnet-deep-tuning`).
                let obj = tunings.get(&style).and_then(|v| v.as_object()).cloned().unwrap_or_default();
                for (tid, defs) in crate::folia_mods::tuning_mods_for_style(&style) {
                    let mut scope_vals = serde_json::Map::new();
                    for d in defs {
                        let v = obj.get(&d.key).cloned().unwrap_or_else(|| match d.kind.as_str() {
                            "boolean" => serde_json::Value::Bool(d.default > 0.5),
                            "select" => {
                                let idx = d.default.round().max(0.0) as usize;
                                serde_json::Value::String(d.options.get(idx).map(|o| o.0.clone()).unwrap_or_else(|| d.default_str.clone()))
                            }
                            "color" | "text" => serde_json::Value::String(d.default_str.clone()),
                            _ => serde_json::Number::from_f64((d.default as f64 * 1e6).round() / 1e6).map(serde_json::Value::Number).unwrap_or(serde_json::Value::Null),
                        });
                        scope_vals.insert(d.key.clone(), v);
                    }
                    if !scope_vals.is_empty() {
                        out.insert(format!("tuning:{tid}"), serde_json::Value::Object(scope_vals));
                    }
                }
            }
            let _ = &mut style;
        }
        let bytes = serde_json::to_vec(&serde_json::Value::Object(out)).unwrap_or_else(|_| b"{}".to_vec());
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
            bytes.len()
        );
        let _ = write_all(&mut stream, head.as_bytes());
        if method == "GET" { let _ = write_all(&mut stream, &bytes); }
        return;
    }    if path == "/jiyin-mod-list.json" {
        // The WebView issues this request as soon as the page boots, often
        // before the host's first config frame has recorded the selected
        // style. Wait briefly for `stage_mod_ids` so the page receives the
        // on-demand mod list instead of an empty/all-mod fallback.
        let mut wanted: Option<String> = None;
        for _ in 0..400 {
            let current = shared.stage_mod_ids.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if current.is_some() {
                wanted = current;
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let mods = match wanted {
            Some(ids) => {
                if ids.is_empty() {
                    Vec::new()
                } else {
                    let wanted: Vec<&str> = ids.split(',').filter(|s| !s.is_empty()).collect();
                    crate::folia_mods::runtime_mods()
                        .into_iter()
                        .filter(|m| {
                            m.get("id")
                                .and_then(|v| v.as_str())
                                .map(|id| wanted.iter().any(|w| *w == id))
                                .unwrap_or(false)
                        })
                        .collect()
                }
            }
            // No style was applied within the grace window: keep the old
            // behavior so the page can still boot once config arrives.
            None => crate::folia_mods::runtime_mods(),
        };
        let bytes = serde_json::to_vec(&mods).unwrap_or_else(|_| b"[]".to_vec());
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
            bytes.len()
        );
        let _ = write_all(&mut stream, head.as_bytes());
        if method == "GET" { let _ = write_all(&mut stream, &bytes); }
        return;
    }
    if let Some(rest) = path.strip_prefix("/jiyin-mods/") {
        let decoded = percent_decode(rest);
        let mut parts = decoded.splitn(2, '/');
        let id = parts.next().unwrap_or("");
        let rel = parts.next().unwrap_or("");
        let id_ok = !id.is_empty() && id.len() <= 64
            && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
        if !id_ok || rel.is_empty() {
            let _ = write_all(&mut stream, b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
            return;
        }
        let mut clean = PathBuf::new();
        for part in rel.split('/') {
            if part.is_empty() || part == "." { continue; }
            if part == ".." || part.contains('\\') || part.contains(':') {
                let _ = write_all(&mut stream, b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n");
                return;
            }
            clean.push(part);
        }
        let file = crate::folia_mods::mods_dir().join(id).join(&clean);
        match std::fs::read(&file) {
            Ok(bytes) => {
                let bytes = crate::folia_mods::patch_served_mod_asset(&clean, bytes);
                let mime = match file.extension().and_then(|e| e.to_str()).unwrap_or("") {
                    "js" | "mjs" => "text/javascript; charset=utf-8",
                    "css" => "text/css; charset=utf-8",
                    "json" => "application/json",
                    "svg" => "image/svg+xml",
                    "png" => "image/png",
                    "jpg" | "jpeg" => "image/jpeg",
                    "webp" => "image/webp",
                    "gif" => "image/gif",
                    "woff" => "font/woff",
                    "woff2" => "font/woff2",
                    "ttf" => "font/ttf",
                    "otf" => "font/otf",
                    "wasm" => "application/wasm",
                    "mp3" => "audio/mpeg",
                    "wav" => "audio/wav",
                    "ogg" => "audio/ogg",
                    _ => "application/octet-stream",
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
                    bytes.len()
                );
                let _ = write_all(&mut stream, head.as_bytes());
                if method == "GET" { let _ = write_all(&mut stream, &bytes); }
            }
            Err(_) => {
                let _ = write_all(&mut stream, b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
            }
        }
        return;
    }
    let decoded = percent_decode(path);
    let rel = decoded.trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };
    // Block traversal.
    let mut clean = PathBuf::new();
    for part in rel.split('/') {
        if part.is_empty() || part == "." { continue; }
        if part == ".." || part.contains('\\') || part.contains(':') { 
            let _ = write_all(&mut stream, b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n");
            return;
        }
        clean.push(part);
    }
    let file = shared.root.join(&clean);
    match std::fs::read(&file) {
        Ok(bytes) => {
            let mime = match file.extension().and_then(|e| e.to_str()).unwrap_or("") {
                "html" => "text/html; charset=utf-8",
                "js" | "mjs" => "text/javascript; charset=utf-8",
                "css" => "text/css; charset=utf-8",
                "json" => "application/json",
                "svg" => "image/svg+xml",
                "png" => "image/png",
                "jpg" | "jpeg" => "image/jpeg",
                "webp" => "image/webp",
                "gif" => "image/gif",
                "woff" => "font/woff",
                "woff2" => "font/woff2",
                "ttf" => "font/ttf",
                "otf" => "font/otf",
                "wasm" => "application/wasm",
                "mp3" => "audio/mpeg",
                "wav" => "audio/wav",
                "ogg" => "audio/ogg",
                _ => "application/octet-stream",
            };
            let cache = if rel == "index.html" { "no-store" } else { "public, max-age=3600" };
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: {cache}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
                bytes.len()
            );
            let _ = write_all(&mut stream, head.as_bytes());
            if method == "GET" { let _ = write_all(&mut stream, &bytes); }
        }
        Err(_) => {
            let _ = write_all(&mut stream, b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        }
    }
}

fn write_all(stream: &mut TcpStream, mut bytes: &[u8]) -> std::io::Result<()> {
    while !bytes.is_empty() {
        let n = stream.write(bytes)?;
        if n == 0 { return Err(std::io::ErrorKind::WriteZero.into()); }
        bytes = &bytes[n..];
    }
    Ok(())
}

fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&input[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Cheap change key: rebuilding config (with all lyric lines and words) only
/// happens when the track, lyric set, rendering settings, language or hue
/// actually changes. The clock/audio stream runs independently at ~60 ms.
/// Cached size of the listener's custom stage background. `config_key` runs on
/// every ticker frame; hitting the filesystem each frame is wasteful, while a
/// short TTL still notices a picture being replaced.
fn cached_custom_bg_len(path: &str) -> u64 {
    if path.is_empty() {
        return 0;
    }
    static CACHE: std::sync::OnceLock<Mutex<Option<(String, u64, Instant)>>> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((cached_path, len, checked)) = guard.as_ref() {
        if cached_path == path && checked.elapsed() < Duration::from_secs(2) {
            return *len;
        }
    }
    let len = std::fs::metadata(path).ok().map(|m| m.len()).unwrap_or(0);
    *guard = Some((path.to_string(), len, Instant::now()));
    len
}

pub fn config_key(
    snapshot: &jiyin_player::Snapshot,
    settings: &crate::settings::Settings,
    accent_hue: f32,
    zh: bool,
) -> u64 {
    let f = &settings.floating;
    let track = snapshot.track.as_ref().map(|t| t.id.as_str()).unwrap_or("");
    let lyrics_ptr = snapshot.lyrics.as_ref().map(|l| std::sync::Arc::as_ptr(l) as usize).unwrap_or(0);
    let cover = snapshot.track.as_ref().and_then(|t| t.album.image_url.as_deref()).unwrap_or("");
    let hue = (accent_hue.rem_euclid(360.0) * 10.0).round() as i32;
    let bg_meta = cached_custom_bg_len(f.heavy_stage_bg_custom.trim());
    thread_local! {
        static KEY_BUF: std::cell::RefCell<String> = std::cell::RefCell::new(String::with_capacity(2048));
    }
    KEY_BUF.with(|cell| {
        let mut buf = cell.borrow_mut();
        buf.clear();
        use std::fmt::Write as _;
        // Reuse one thread-local buffer and hash it: the previous version
        // allocated a new ~1 KB String on every ticker frame.
        let _ = write!(
            &mut *buf,
        "{track}|{lyrics_ptr}|{cover}|{hue}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{:?}|{:?}",
        zh as u8,
        f.heavy_stage_lyrics_style, f.heavy_stage_style,
        f.heavy_stage_scale, f.heavy_stage_animation,
        f.heavy_stage_translation as u8, f.heavy_stage_font,
        snapshot.track.as_ref().map(|t| t.name.as_str()).unwrap_or(""),
        f.heavy_stage_subtitle_scale, f.heavy_stage_visual_opacity,
        f.heavy_stage_overlay_bg as u8, f.heavy_stage_overlay_opacity,
        f.heavy_stage_upcoming_blur as u8, f.heavy_stage_harmony as u8,
        f.heavy_stage_static as u8, f.heavy_stage_cover_color as u8,
        f.heavy_stage_bg_opacity, f.heavy_stage_bg_vignette as u8,
        f.heavy_stage_bg_geometry as u8, f.heavy_stage_bg_source,
        f.heavy_stage_bg_custom.trim(), bg_meta,
        f.heavy_stage_monet_blur, f.heavy_stage_monet_overlay,
        f.heavy_stage_monet_drift as u8, f.heavy_stage_monet_streaks as u8,
        f.heavy_stage_nomand_effect, f.heavy_stage_nomand_dither,
        f.heavy_stage_nomand_overlay as u8, f.heavy_stage_nomand_overlay_opacity,
        f.heavy_stage_latent_mode, f.heavy_stage_latent_overlay as u8,
        f.heavy_stage_latent_overlay_opacity,
        f.heavy_claddagh_focus_scale, f.heavy_claddagh_radius_scale,
        f.heavy_claddagh_ellipse_tilt, f.heavy_claddagh_axis_line as u8,
        f.heavy_claddagh_spacing, f.heavy_claddagh_pos_x, f.heavy_claddagh_pos_y,
        f.heavy_claddagh_translation as u8, f.heavy_claddagh_translation_scale,
        f.heavy_claddagh_translation_spacing,
        f.heavy_classic_word_rotation as u8, f.heavy_classic_breath_float,
        f.heavy_classic_legacy_layout as u8, f.heavy_classic_word_spacing,
        f.heavy_classic_avoid_overlap as u8, f.heavy_classic_handwriting as u8,
        f.heavy_cadenza_font_scale, f.heavy_cadenza_width_ratio, f.heavy_cadenza_motion,
        f.heavy_cadenza_glow, f.heavy_cadenza_beam, f.heavy_cadenza_handwriting as u8,
        f.heavy_partita_guide_lines as u8, f.heavy_partita_semantic as u8,
        f.heavy_partita_stagger_min, f.heavy_partita_stagger_max,
        f.heavy_partita_avoid_overlap as u8, f.heavy_partita_handwriting as u8,
        f.heavy_fume_hide_symbols as u8, f.heavy_fume_disable_geo_bg as u8,
        f.heavy_fume_bg_object_opacity, f.heavy_fume_text_hold, f.heavy_fume_camera_mode,
        f.heavy_fume_camera_speed, f.heavy_fume_glow, f.heavy_fume_hero_scale,
        f.heavy_fume_handwriting as u8,
        f.heavy_cappella_emo_messages as u8, f.heavy_cappella_emoji_source,
        f.heavy_cappella_avatar_source,
        f.heavy_tilt_split, f.heavy_tilt_style, f.heavy_tilt_color_scheme,
        f.heavy_tune_character, f.heavy_tune_scene, f.heavy_tune_keyword_colors as u8,
        f.heavy_pendolo_arc_radius, f.heavy_pendolo_arc_angle,
        f.heavy_pendolo_center_x, f.heavy_pendolo_center_y,
        f.heavy_pendolo_tick_snappiness, f.heavy_pendolo_active_scale,
        f.heavy_pendolo_gear_decor, f.heavy_pendolo_center_gradient as u8,
        f.heavy_pendolo_cover_watchface as u8, f.heavy_pendolo_line_glow as u8,
        f.heavy_pendolo_mirror_layout as u8, f.heavy_pendolo_tilt_deg,
        f.heavy_pendolo_tilt_axis_deg, f.heavy_pendolo_parallax_depth,
        f.heavy_pendolo_hub_view as u8, f.heavy_pendolo_hub_view_height,
        f.heavy_pendolo_hub_view_back,
        f.heavy_stage_params,
        f.heavy_stage_text_params,
    );
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        std::hash::Hash::hash(&*buf, &mut hasher);
        use std::hash::Hasher as _;
        hasher.finish()
    })
}

/// Builds the static Folia OBS browser-source `config` payload.
pub fn build_config(
    snapshot: &jiyin_player::Snapshot,
    settings: &crate::settings::Settings,
    accent_hue: f32,
    zh: bool,
    custom_bg_url: Option<&str>,
) -> serde_json::Value {
    let f = &settings.floating;
    let (h, s, l) = (accent_hue.rem_euclid(360.0) / 360.0, 0.72, 0.62);
    let primary = hsl_hex(h, s, l);
    let accent = hsl_hex((h + 0.10).fract(), 0.78, 0.72);
    let secondary = hsl_hex((h + 0.85).fract(), 0.55, 0.76);
    let animation = match f.heavy_stage_animation.as_str() {
        "calm" => "calm",
        "chaotic" => "chaotic",
        _ => "normal",
    };
    let font = f.heavy_stage_font.trim();
    let theme = serde_json::json!({
        "name": "Hongchen Zhiyin",
        "backgroundColor": "#0B0C14",
        "primaryColor": primary,
        "accentColor": accent,
        "secondaryColor": secondary,
        "fontStyle": "sans",
        "fontFamily": if font.is_empty() { serde_json::Value::Null } else { serde_json::Value::String(font.to_string()) },
        "animationIntensity": animation,
    });

    let lines_json: Option<Vec<serde_json::Value>> = snapshot.lyrics.as_ref().map(|lines| {
        lines.iter().map(|line| {
            let start = line.at.as_secs_f64();
            let mut end = line.end.as_secs_f64();
            if !end.is_finite() || end <= start { end = start + 5.0; }
            let full = line.text.trim().to_string();
            let words: Vec<serde_json::Value> = if !line.words.is_empty() {
                line.words.iter().filter(|w| !w.text.is_empty()).map(|w| {
                    let ws = w.start.as_secs_f64();
                    let mut we = w.end.as_secs_f64();
                    if !we.is_finite() || we <= ws { we = ws + 0.22; }
                    serde_json::json!({ "text": w.text, "startTime": ws, "endTime": we })
                }).collect()
            } else {
                let chars: Vec<char> = full.chars().collect();
                if chars.is_empty() { Vec::new() } else {
                    let span = (end - start).max(0.3);
                    let step = span / chars.len() as f64;
                    chars.iter().enumerate().map(|(i, ch)| {
                        let ws = start + step * i as f64;
                        let mut s = String::new();
                        s.push(*ch);
                        serde_json::json!({ "text": s, "startTime": ws, "endTime": ws + step })
                    }).collect()
                }
            };
            let mut v = serde_json::json!({
                "startTime": start,
                "endTime": end,
                "fullText": if full.is_empty() { line.text.clone() } else { full },
                "words": words,
            });
            if !line.translation.trim().is_empty() {
                v["translation"] = serde_json::Value::String(line.translation.trim().to_string());
            }
            v
        }).collect()
    });
    let lyrics = lines_json.map(|lines| serde_json::json!({
        "lines": lines,
        "title": snapshot.track.as_ref().map(|t| t.name.clone()).unwrap_or_default(),
        "artist": snapshot.track.as_ref().map(|t| t.artist_names()).unwrap_or_default(),
        "isWordByWord": true,
    }));

    let track = snapshot.track.as_ref();
    let song = track.map(|t| serde_json::json!({ "id": t.id, "name": t.name }));
    let cover = track.and_then(|t| t.album.image_url.clone());
    let show_tr = f.heavy_stage_translation;
    let bg_custom = f.heavy_stage_bg_custom.trim();
    let use_custom = f.heavy_stage_bg_source == "custom" && !bg_custom.is_empty();
    let bg_source = if use_custom { "uploaded-global" } else { "cover-derived" };
    let custom_image = if use_custom {
        match custom_bg_url {
            Some(url) => {
                let name = std::path::Path::new(bg_custom)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("background");
                serde_json::json!({ "id": "jiyin-bg", "name": name, "url": url })
            }
            None => serde_json::Value::Null,
        }
    } else {
        serde_json::Value::Null
    };
    let hv = |m: &str, k: &str| crate::settings::hv_get(&f.heavy_stage_params, m, k);
    let hvs = |m: &str, k: &str| crate::settings::hv_str(&f.heavy_stage_params, m, k);
    let monet_tuning = serde_json::json!({
        "backgroundSource": bg_source,
        "backgroundLayout": "full-overlay",
        "backgroundBlurPx": f.heavy_stage_monet_blur,
        "backgroundOverlayOpacity": f.heavy_stage_monet_overlay,
        "backgroundGrayscale": 0.0,
        "backgroundSaturation": 1.05,
        "backgroundWash": 0.34,
        "backgroundHalfPaneOffsetX": 0.0,
        "backgroundWashColorMode": "theme",
        "backgroundWashCustomColor": "#8fb7ff",
        "backgroundDriftEnabled": f.heavy_stage_monet_drift,
        "backgroundDriftStrength": 0.5,
        "backgroundStreaksEnabled": f.heavy_stage_monet_streaks,
    });
    let nomand_tuning = serde_json::json!({
        "imageSource": bg_source,
        "effect": f.heavy_stage_nomand_effect,
        "ditheringType": f.heavy_stage_nomand_dither,
        "size": 3.0,
        "colorSteps": 4,
        "originalColors": false,
        "inverted": false,
        "flutedGlassSize": 0.5,
        "flutedGlassDistortion": 0.5,
        "flutedGlassBlur": 0.08,
        "paperTextureContrast": 0.32,
        "paperTextureRoughness": 0.42,
        "paperTextureFiber": 0.3,
        "halftoneDotsSize": 0.5,
        "halftoneDotsRadius": 1.25,
        "halftoneDotsContrast": 0.4,
        "halftoneDotsOriginalColors": false,
        "halftoneDotsInverted": false,
        "lensDistortionSpread": 0.45,
        "lensDistortionBulge": 0.3,
        "lensDistortionDispersion": 0.65,
        "asciiScale": 2.5,
        "asciiMotion": 0.1,
        "asciiOriginalColors": true,
        "asciiInverted": false,
        "overlayEnabled": f.heavy_stage_nomand_overlay,
        "overlayOpacity": f.heavy_stage_nomand_overlay_opacity,
    });
    let latent_tuning = serde_json::json!({
        "displayMode": f.heavy_stage_latent_mode,
        "colorSource": "cover-theme",
        "dynamicOnlyInPlayer": true,
        "enhancedBeatResponse": true,
        "ditheringSpeed": 0.1,
        "ditheringAudioSpeed": 1.2,
        "ditheringSize": 2.5,
        "ditheringOpacity": 0.55,
        "meshSpeed": 0.3,
        "meshAudioSpeed": 2.0,
        "meshDistortion": 0.8,
        "meshSwirl": 0.1,
        "overlayEnabled": f.heavy_stage_latent_overlay,
        "overlayOpacity": f.heavy_stage_latent_overlay_opacity,
    });
    let mut visualizer_tunings = serde_json::json!({
        "claddagh": {
            "focusScaleRatio": f.heavy_claddagh_focus_scale,
            "radiusScale": f.heavy_claddagh_radius_scale,
            "ellipseTiltDeg": f.heavy_claddagh_ellipse_tilt,
            "showAxisLine": f.heavy_claddagh_axis_line,
            "letterSpacingOffset": f.heavy_claddagh_spacing,
            "positionX": f.heavy_claddagh_pos_x,
            "positionY": f.heavy_claddagh_pos_y,
            "showTranslation": f.heavy_claddagh_translation,
            "translationScale": f.heavy_claddagh_translation_scale,
            "translationLetterSpacingOffset": f.heavy_claddagh_translation_spacing,
        },
        "classic": {
            "enableWordRotation": f.heavy_classic_word_rotation,
            "breathingFloatMultiplier": f.heavy_classic_breath_float,
            "useLegacyLayout": f.heavy_classic_legacy_layout,
            "wordSpacing": f.heavy_classic_word_spacing,
            "avoidOverlap": f.heavy_classic_avoid_overlap,
            "handwriting": f.heavy_classic_handwriting,
        },
        "cadenza": {
            "render": { "scale": "global", "antialias": "global" },
            "fontScale": f.heavy_cadenza_font_scale,
            "widthRatio": f.heavy_cadenza_width_ratio,
            "motionAmount": f.heavy_cadenza_motion,
            "glowIntensity": f.heavy_cadenza_glow,
            "beamIntensity": f.heavy_cadenza_beam,
            "handwriting": f.heavy_cadenza_handwriting,
        },
        "partita": {
            "showGuideLines": f.heavy_partita_guide_lines,
            "useSemanticLayout": f.heavy_partita_semantic,
            "staggerMin": f.heavy_partita_stagger_min,
            "staggerMax": f.heavy_partita_stagger_max,
            "avoidOverlap": f.heavy_partita_avoid_overlap,
            "handwriting": f.heavy_partita_handwriting,
        },
        "fume": {
            "render": { "scale": "global", "antialias": "global" },
            "hidePrintSymbols": f.heavy_fume_hide_symbols,
            "disableGeometricBackground": f.heavy_fume_disable_geo_bg,
            "backgroundObjectOpacity": f.heavy_fume_bg_object_opacity,
            "textHoldRatio": f.heavy_fume_text_hold,
            "cameraTrackingMode": f.heavy_fume_camera_mode,
            "cameraSpeed": f.heavy_fume_camera_speed,
            "glowIntensity": f.heavy_fume_glow,
            "heroScale": f.heavy_fume_hero_scale,
            "handwriting": f.heavy_fume_handwriting,
        },
        "cappella": {
            "showEmoMessages": f.heavy_cappella_emo_messages,
            "emojiPackSource": f.heavy_cappella_emoji_source,
            "avatarSource": f.heavy_cappella_avatar_source,
        },
        "tilt": {
            "splitProbability": f.heavy_tilt_split,
            "tiltStyleProbability": f.heavy_tilt_style,
            "colorScheme": f.heavy_tilt_color_scheme,
        },
        "tune": {
            "character": f.heavy_tune_character,
            "scene": f.heavy_tune_scene,
            "keywordColors": f.heavy_tune_keyword_colors,
        },
        "pendolo": {
            "render": { "scale": "global", "antialias": "global" },
            "arcRadius": f.heavy_pendolo_arc_radius,
            "arcAngleDeg": f.heavy_pendolo_arc_angle,
            "wheelCenterX": f.heavy_pendolo_center_x,
            "wheelCenterY": f.heavy_pendolo_center_y,
            "tickSnappiness": f.heavy_pendolo_tick_snappiness,
            "activeScale": f.heavy_pendolo_active_scale,
            "showGearDecor": f.heavy_pendolo_gear_decor,
            "showCenterGradient": f.heavy_pendolo_center_gradient,
            "showCoverOnWatchFace": f.heavy_pendolo_cover_watchface,
            "enableLineGlow": f.heavy_pendolo_line_glow,
            "mirrorLayout": f.heavy_pendolo_mirror_layout,
            "tiltDeg": f.heavy_pendolo_tilt_deg,
            "tiltAxisDeg": f.heavy_pendolo_tilt_axis_deg,
            "parallaxDepth": f.heavy_pendolo_parallax_depth,
            "hubView": f.heavy_pendolo_hub_view,
            "hubViewHeight": f.heavy_pendolo_hub_view_height,
            "hubViewBack": f.heavy_pendolo_hub_view_back,
        },
    });
    if let Some(dst) = visualizer_tunings.as_object_mut() {
        let chunks = [serde_json::json!({
        "sonnet": {
            "render": { "scale": "global", "antialias": "global" },
            "cameraIntensity": hv("sonnet", "cameraIntensity"),
            "typographyMotion": hv("sonnet", "typographyMotion"),
            "mgDensity": hv("sonnet", "mgDensity"),
            "showOnlyText": hv("sonnet", "showOnlyText") > 0.5,
            "showGuide": hv("sonnet", "showGuide") > 0.5,
            "showBackgroundMg": hv("sonnet", "showBackgroundMg") > 0.5,
            "showFixedGeo": hv("sonnet", "showFixedGeo") > 0.5,
            "showGiantDecorativeText": hv("sonnet", "showGiantDecorativeText") > 0.5,
            "showBackgroundDecor": hv("sonnet", "showBackgroundDecor") > 0.5,
            "enableTransitions": hv("sonnet", "enableTransitions") > 0.5,
            "outerFrameMode": hvs("sonnet", "outerFrameMode"),
            "textureResolution": hv("sonnet", "textureResolution"),
            "postProcessEnabled": hv("sonnet", "postProcessEnabled") > 0.5,
            "postProcessGrain": hv("sonnet", "postProcessGrain"),
            "postProcessContrast": hv("sonnet", "postProcessContrast"),
            "postProcessRgbShift": hv("sonnet", "postProcessRgbShift"),
            "postProcessHalftone": hv("sonnet", "postProcessHalftone"),
            "postProcessVignette": hv("sonnet", "postProcessVignette"),
            "postProcessLensDistortion": hv("sonnet", "postProcessLensDistortion"),
            "postProcessLensDispersion": hv("sonnet", "postProcessLensDispersion")
        },
        "tempera": {
            "render": { "scale": "global", "antialias": "global" },
            "cameraIntensity": hv("tempera", "cameraIntensity"),
            "glyphMotion": hv("tempera", "glyphMotion"),
            "wholeLineLyrics": hv("tempera", "wholeLineLyrics") > 0.5,
            "glyphSettleStretch": hv("tempera", "glyphSettleStretch"),
            "depthOfField": hv("tempera", "depthOfField"),
            "depthPan": hv("tempera", "depthPan"),
            "glyphDepth": hv("tempera", "glyphDepth"),
            "colorMode": hvs("tempera", "colorMode"),
            "showBlocks": hv("tempera", "showBlocks") > 0.5,
            "showDecor": hv("tempera", "showDecor") > 0.5,
            "showCornerMarks": hv("tempera", "showCornerMarks") > 0.5,
            "textInversion": hv("tempera", "textInversion") > 0.5,
            "layerImages": [],
            "layerImageDepth": hvs("tempera", "layerImageDepth"),
            "layerImageFrequency": hv("tempera", "layerImageFrequency"),
            "enableTransitions": hv("tempera", "enableTransitions") > 0.5,
            "textureResolution": hv("tempera", "textureResolution"),
            "postProcessEnabled": hv("tempera", "postProcessEnabled") > 0.5,
            "postProcessTextureCompression": hv("tempera", "postProcessTextureCompression") > 0.5,
            "postProcessGrain": hv("tempera", "postProcessGrain"),
            "postProcessContrast": hv("tempera", "postProcessContrast"),
            "postProcessRgbShift": hv("tempera", "postProcessRgbShift"),
            "postProcessVignette": hv("tempera", "postProcessVignette"),
            "postProcessLensDistortion": hv("tempera", "postProcessLensDistortion")
        },
        "lumiere": {
            "render": { "scale": "global", "antialias": "global" },
            "lightIntensity": hv("lumiere", "lightIntensity"),
            "audioResponse": hv("lumiere", "audioResponse"),
            "fogDensity": hv("lumiere", "fogDensity"),
            "darkField": hv("lumiere", "darkField"),
            "moteAmount": hv("lumiere", "moteAmount"),
            "bloom": hv("lumiere", "bloom"),
            "textBloom": hv("lumiere", "textBloom"),
            "unlitOpacity": hv("lumiere", "unlitOpacity"),
            "windowNeighbors": hv("lumiere", "windowNeighbors"),
            "decay": hv("lumiere", "decay"),
            "echo": hv("lumiere", "echo"),
            "fogOctaves": 5,
            "lineArt": hv("lumiere", "lineArt") > 0.5,
            "frontBokeh": hv("lumiere", "frontBokeh") > 0.5,
            "trails": hv("lumiere", "trails") > 0.5,
            "hideTrails": hv("lumiere", "hideTrails") > 0.5,
            "seamlessTransitions": hv("lumiere", "seamlessTransitions") > 0.5,
            "overlayFrame": hv("lumiere", "overlayFrame") > 0.5,
            "textOnly": hv("lumiere", "textOnly") > 0.5,
            "keywordColors": hv("lumiere", "keywordColors") > 0.5,
            "themeIcons": hv("lumiere", "themeIcons") > 0.5,
            "themeColorMix": hv("lumiere", "themeColorMix"),
            "renderQuality": "full"
        },
        }), serde_json::json!({
        "monet": {
            "render": { "scale": "global", "antialias": "global" },
            "keywordColoringEnabled": hv("monet", "keywordColoringEnabled") > 0.5,
            "showDescription": hv("monet", "showDescription") > 0.5,
            "descriptionVisibility": hvs("monet", "descriptionVisibility"),
            "showPortraitDragHanger": true,
            "portraitHangerVisibility": hvs("monet", "portraitHangerVisibility"),
            "showAudioVisualization": hv("monet", "showAudioVisualization") > 0.5,
            "audioStyle": hvs("monet", "audioStyle"),
            "fontScale": hv("monet", "fontScale"),
            "portraitSource": hvs("monet", "portraitSource"),
            "portraitOffsetX": hv("monet", "portraitOffsetX"),
            "portraitStyle": hvs("monet", "portraitStyle"),
            "mirrorLayout": hv("monet", "mirrorLayout") > 0.5,
            "customDescription": ""
        },
        "diorama": {
            "render": { "scale": "global", "antialias": "global" },
            "cameraSpeed": hv("diorama", "cameraSpeed"),
            "motionAmount": hv("diorama", "motionAmount"),
            "audioReactivity": hv("diorama", "audioReactivity"),
            "geometryVisibility": {
                "enabled": hv("diorama", "geometryEnabled") > 0.5,
                "mode": "clouds",
                "strands": hv("diorama", "geometryStrands") > 0.5,
                "blobs": hv("diorama", "geometryBlobs") > 0.5,
                "ribbons": hv("diorama", "geometryRibbons") > 0.5,
                "rings": hv("diorama", "geometryRings") > 0.5
            },
            "particleDensity": hv("diorama", "particleDensity"),
            "particleScale": hv("diorama", "particleScale"),
            "particleGlowEnabled": hv("diorama", "particleGlowEnabled") > 0.5,
            "particleGlowIntensity": hv("diorama", "particleGlowIntensity"),
            "showParticles": hv("diorama", "showParticles") > 0.5,
            "backgroundParticleCircumference": hv("diorama", "backgroundParticleCircumference"),
            "backgroundParticleRadial": hv("diorama", "backgroundParticleRadial"),
            "glowEnabled": hv("diorama", "glowEnabled") > 0.5,
            "glowIntensity": hv("diorama", "glowIntensity"),
            "soulEnabled": hv("diorama", "soulEnabled") > 0.5,
            "soulIntensity": hv("diorama", "soulIntensity"),
            "soulActiveEnabled": hv("diorama", "soulActiveEnabled") > 0.5,
            "gradientEnabled": hv("diorama", "gradientEnabled") > 0.5,
            "gradientIntensity": hv("diorama", "gradientIntensity"),
            "keywordColoringEnabled": hv("diorama", "keywordColoringEnabled") > 0.5
        },
        "hanabi": {
            "render": { "scale": "global", "antialias": "global" },
            "colorMode": hvs("hanabi", "colorMode"),
            "sparkAmount": hv("hanabi", "sparkAmount"),
            "ornamentAmount": hv("hanabi", "ornamentAmount"),
            "textMotion": hv("hanabi", "textMotion"),
            "blockOpacity": hv("hanabi", "blockOpacity"),
            "riseSpeed": hv("hanabi", "riseSpeed"),
            "spin": hv("hanabi", "spin"),
            "ambient": hv("hanabi", "ambient"),
            "glow": hv("hanabi", "glow"),
            "bloom": hv("hanabi", "bloom"),
            "chorusBloom": hv("hanabi", "chorusBloom"),
            "launches": hv("hanabi", "launches") > 0.5,
            "overlayFrame": hv("hanabi", "overlayFrame") > 0.5,
            "textOnly": hv("hanabi", "textOnly") > 0.5,
            "sky": hv("hanabi", "sky"),
            "collage": hv("hanabi", "collage"),
            "renderQuality": "full"
        },
        }), serde_json::json!({
        "machi": {
            "scene": hvs("machi", "scene"),
            "timeOfDay": hvs("machi", "timeOfDay"),
            "weather": hvs("machi", "weather"),
            "camera": hvs("machi", "camera"),
            "views": {
                "konbini": { "azimuth": 0.0, "elevation": 0.0, "zoom": 1.0, "panX": 0.0, "panZ": 0.0 },
                "station": { "azimuth": 0.0, "elevation": 0.0, "zoom": 1.0, "panX": 0.0, "panZ": 0.0 },
                "kowloon": { "azimuth": 0.0, "elevation": 0.0, "zoom": 1.0, "panX": 0.0, "panZ": 0.0 }
            },
            "motion": hv("machi", "motion") > 0.5,
            "motionSpeed": hv("machi", "motionSpeed"),
            "aperture": hv("machi", "aperture"),
            "dof": hv("machi", "dof"),
            "dofRange": hv("machi", "dofRange"),
            "tiltShift": hv("machi", "tiltShift"),
            "focus": hvs("machi", "focus"),
            "focusOffset": hv("machi", "focusOffset"),
            "simulatedBeat": hv("machi", "simulatedBeat") > 0.5,
            "quality": { "renderScale": "global", "antialias": "global", "shadows": "high", "reflections": "high", "glow": true, "adaptive": true, "revision": 2 }
        },
        "metaphor": {
            "render": { "scale": "global", "antialias": "global" },
            "cutPace": hv("metaphor", "cutPace"),
            "cameraMotion": hv("metaphor", "cameraMotion"),
            "flow": hv("metaphor", "flow"),
            "blobs": hv("metaphor", "blobs"),
            "halftone": hv("metaphor", "halftone"),
            "grain": hv("metaphor", "grain"),
            "negative": hv("metaphor", "negative") > 0.5,
            "flip": hv("metaphor", "flip") > 0.5,
            "keywordColors": hv("metaphor", "keywordColors") > 0.5,
            "transitions": hv("metaphor", "transitions") > 0.5
        },
        "nebbia": {
            "render": { "scale": "global", "antialias": "global" },
            "appear": ["write", "fade"],
            "fade": ["fog"],
            "layouts": ["center", "left", "right", "lower", "upper", "diagonal", "scatter", "column"],
            "behind": hvs("nebbia", "behind"),
            "glass": hvs("nebbia", "glass"),
            "scenery": ["skyline", "lamps", "tower", "bridge", "train", "signs", "rain"],
            "rain": hvs("nebbia", "rain"),
            "credits": hv("nebbia", "credits") > 0.5,
            "jitter": hv("nebbia", "jitter"),
            "warp": hv("nebbia", "warp"),
            "mist": hv("nebbia", "mist"),
            "hold": hv("nebbia", "hold"),
            "refog": hv("nebbia", "refog"),
            "strokeWidth": hv("nebbia", "strokeWidth"),
            "writeSpeed": hv("nebbia", "writeSpeed"),
            "doodle": hv("nebbia", "doodle"),
            "busSpeed": hv("nebbia", "busSpeed"),
            "neon": hv("nebbia", "neon"),
            "spot": hv("nebbia", "spot"),
            "spotX": hv("nebbia", "spotX"),
            "rainHit": hv("nebbia", "rainHit"),
            "rainBig": hv("nebbia", "rainBig"),
            "bump": hv("nebbia", "bump"),
            "jellies": hv("nebbia", "jellies"),
            "jellySize": hv("nebbia", "jellySize"),
            "bubbles": hv("nebbia", "bubbles"),
            "dew": hv("nebbia", "dew"),
            "dewSize": hv("nebbia", "dewSize"),
            "dewGlint": hv("nebbia", "dewGlint"),
            "snow": hv("nebbia", "snow"),
            "snowSize": hv("nebbia", "snowSize"),
            "snowMelt": hv("nebbia", "snowMelt"),
            "snowGroundMelt": hv("nebbia", "snowGroundMelt"),
            "snowGroundLight": hv("nebbia", "snowGroundLight")
        },
        })];
        for chunk in chunks { if let Some(m) = chunk.as_object() { for (k, v) in m { dst.insert(k.clone(), v.clone()); } } }
    }
    // Community Folia visualizer mods read their own descriptor-backed
    // settings from visualizerTunings under the prefixed mode id.
    if let Some(mt) = crate::folia_mods::mod_tuning_json(f.heavy_stage_lyrics_style.as_str(), &f.heavy_stage_params, &f.heavy_stage_text_params) {
        if let Some(dst) = visualizer_tunings.as_object_mut() {
            dst.insert(f.heavy_stage_lyrics_style.clone(), mt);
        }
    }
    // Tuning mods attached to a builtin style (e.g. K3Panel -> sonnet) write
    // their multiplier keys into that style's existing tuning object.
    let tuning_mod_values = crate::folia_mods::tuning_mod_values(&f.heavy_stage_lyrics_style, &f.heavy_stage_params);
    if !tuning_mod_values.is_empty() {
        if let Some(dst) = visualizer_tunings.as_object_mut() {
            let style_key = f.heavy_stage_lyrics_style.clone();
            if !dst.contains_key(&style_key) {
                dst.insert(style_key.clone(), serde_json::json!({}));
            }
            if let Some(obj) = dst.get_mut(&style_key).and_then(|v| v.as_object_mut()) {
                for (k, v) in tuning_mod_values {
                    obj.insert(k, v);
                }
            }
        }
    }
    serde_json::json!({
        "activePlaybackContext": "main",
        "stageSource": null,
        "hasTrack": track.is_some(),
        "song": song,
        "songArtist": track.map(|t| t.artist_names()),
        "songAlbum": track.map(|t| t.album.name.clone()),
        "coverUrl": cover,
        "lyrics": lyrics,
        "theme": theme,
        "subtitleTheme": theme,
        "isDaylight": false,
        "visualizerMode": f.heavy_stage_lyrics_style,
        "visualizerTunings": visualizer_tunings,
        "background": {
            "mode": f.heavy_stage_style,
            "transparent": false,
            "common": {
                "useCoverColorBg": f.heavy_stage_cover_color,
                "opacity": f.heavy_stage_bg_opacity,
                "disableGeometricBackground": !f.heavy_stage_bg_geometry,
                "disableVignette": !f.heavy_stage_bg_vignette
            },
            "customImage": custom_image,
            "monet": { "tuning": monet_tuning },
            "nomand": { "tuning": nomand_tuning },
            "latent": { "tuning": latent_tuning }
        },
        "lyricsFontScale": (f.heavy_stage_scale * 0.86).clamp(0.5, 2.2),
        "subtitleFontScale": f.heavy_stage_subtitle_scale,
        "visualizerOpacity": f.heavy_stage_visual_opacity,
        "subtitleOverlayOpacity": f.heavy_stage_overlay_opacity,
        "subtitleOverlayBackground": f.heavy_stage_overlay_bg,
        "subtitleUpcomingLyricsBlur": f.heavy_stage_upcoming_blur,
        "showHarmonySubtitle": f.heavy_stage_harmony,
        "harmonySubtitleBackground": f.heavy_stage_harmony && f.heavy_stage_overlay_bg,
        "staticMode": f.heavy_stage_static,
        "hideTranslationSubtitle": !show_tr,
        "showSubtitleTranslation": show_tr,
        "subtitleContentMode": if show_tr { "translation" } else { "none" },
        "seed": track.map(|t| t.id.clone()).unwrap_or_else(|| "jiyin".into()),
        "nowPlayingCard": null,
        "language": if zh { "zh" } else { "en" },
        // Constant: real state changes are detected by config_key instead of
        // a moving timestamp (otherwise config would be re-sent every frame).
        "updatedAt": 1,
    })
}

/// Builds the frequently sent clock/audio payloads and the lightweight HUD
/// state. All are O(1) per tick; the heavy config above is cached separately.
pub fn build_telemetry(
    snapshot: &jiyin_player::Snapshot,
    settings: &crate::settings::Settings,
    zh: bool,
    levels: ([f32; jiyin_player::BANDS], bool),
) -> (serde_json::Value, serde_json::Value, serde_json::Value) {
    let f = &settings.floating;
    let now = now_ms();
    // While paused the clock and audio payloads stay byte-identical (zero
    // timestamp, zero levels), so publish() skips waking the SSE writer and
    // the idle WebView2 costs neither HTTP traffic nor parsing.
    let stamp = if snapshot.playing { now } else { 0 };
    let track = snapshot.track.as_ref();
    let pos = snapshot.position.as_secs_f64();
    let dur = snapshot.duration.as_secs_f64();
    let pstate = if snapshot.playing { "PLAYING" } else if track.is_some() { "PAUSED" } else { "IDLE" };
    let clock = serde_json::json!({
        "currentTime": pos,
        "duration": dur,
        "playerState": pstate,
        "sentAtMs": stamp,
        "playbackRate": 1.0,
        "lyricOffsetMs": f.calibration_ms as f64,
    });

    let (bands, active) = levels;
    let avg = |range: std::ops::Range<usize>| -> f64 {
        let mut sum = 0.0f32;
        let mut count = 0usize;
        for i in range {
            if let Some(v) = bands.get(i) {
                sum += *v;
                count += 1;
            }
        }
        if count == 0 { 0.0 } else { (sum / count as f32) as f64 }
    };
    let bass = avg(0..4);
    let low_mid = avg(4..10);
    let mid = avg(10..17);
    let vocal = avg(17..20);
    let treble = avg(20..24);
    let power = if active { (bands.iter().sum::<f32>() / bands.len().max(1) as f32) as f64 } else { 0.0 };
    let spectrum: Vec<u8> = if active {
        bands.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8).collect()
    } else { Vec::new() };
    let audio = serde_json::json!({
        "audioPower": power,
        "bands": { "bass": bass, "lowMid": low_mid, "mid": mid, "vocal": vocal, "treble": treble },
        "spectrum": spectrum,
        "sentAtMs": stamp,
    });

    let hud = serde_json::json!({
        "zh": zh,
        "mode": f.heavy_stage_lyrics_style,
        "background": f.heavy_stage_style,
        "scale": f.heavy_stage_scale,
        "animation": f.heavy_stage_animation,
        "translation": f.heavy_stage_translation,
        "font": f.heavy_stage_font,
        "playing": snapshot.playing,
        "title": track.map(|t| t.name.clone()).unwrap_or_default(),
        "artist": track.map(|t| t.artist_names()).unwrap_or_default(),
        "position": snapshot.position.as_millis() as u64,
        "duration": snapshot.duration.as_millis() as u64,
    });
    (clock, audio, hud)
}

fn hsl_hex(h: f32, s: f32, l: f32) -> String {
    let h = h.rem_euclid(1.0) * 6.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r1, g1, b1) = if h < 1.0 { (c, x, 0.0) } else if h < 2.0 { (x, c, 0.0) }
        else if h < 3.0 { (0.0, c, x) } else if h < 4.0 { (0.0, x, c) }
        else if h < 5.0 { (x, 0.0, c) } else { (c, 0.0, x) };
    let m = l - c / 2.0;
    let to = |v: f32| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02X}{:02X}{:02X}", to(r1), to(g1), to(b1))
}

/// Key deciding when `set_style_mods` must reload the page.
///
/// Builtin styles key by their needed tuning-mod ids only, so switching
/// between builtin visualizers stays a live SSE config update. Community mod
/// styles key by the full mode id as well: two modes from the same mod need a
/// fresh document so the newly selected mode is registered by a freshly
/// booted mod bundle instead of relying on in-place config handling.
fn stage_style_reload_key(style: &str) -> String {
    let mods = crate::folia_mods::mod_ids_for_style(style).join(",");
    stage_style_reload_key_from_parts(style, &mods)
}

fn stage_style_reload_key_from_parts(style: &str, mods: &str) -> String {
    if style.starts_with("mod:") {
        format!("{mods}\u{1f}{style}")
    } else {
        mods.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn normalize_scale_snaps_to_folia_presets() {
        assert_eq!(normalize_quality_scale(0.5), 0.5);
        assert_eq!(normalize_quality_scale(0.75), 0.75);
        assert_eq!(normalize_quality_scale(1.0), 1.0);
        assert_eq!(normalize_quality_scale(1.5), 1.5);
        assert_eq!(normalize_quality_scale(2.0), 2.0);
        // Arbitrary values snap to the nearest accepted preset.
        assert_eq!(normalize_quality_scale(0.6), 0.5);
        assert_eq!(normalize_quality_scale(1.2), 1.0);
        assert_eq!(normalize_quality_scale(1.8), 2.0);
        // Invalid / non-finite values fall back to the 1.0 preset.
        assert_eq!(normalize_quality_scale(f32::NAN), 1.0);
        assert_eq!(normalize_quality_scale(-1.0), 1.0);
        assert_eq!(normalize_quality_scale(f32::INFINITY), 2.0);
    }

    #[test]
    fn normalize_aa_only_accepts_folia_set() {
        assert_eq!(normalize_quality_aa("on"), "on");
        assert_eq!(normalize_quality_aa("off"), "off");
        assert_eq!(normalize_quality_aa("auto"), "auto");
        assert_eq!(normalize_quality_aa("weird"), "auto");
        assert_eq!(normalize_quality_aa(""), "auto");
    }

    #[test]
    fn quality_guard_commits_pending_once_page_paints() {
        let t0 = Instant::now();
        let mut g = QualityGuard::with_timeout(Duration::from_secs(5));
        let good = QualityKey { fps: 30, scale: 1.0, aa: "auto" };
        g.mark_committed(good);
        let next = QualityKey { fps: 30, scale: 1.5, aa: "on" };
        assert_eq!(g.request(next, t0), QualityRequest::Dispatch);
        // Still pending: the identical request must not re-dispatch.
        assert_eq!(g.request(next, t0), QualityRequest::AlreadyPending);
        // No paint heartbeat yet: still pending.
        assert_eq!(g.evaluate(t0, false, false), QualityVerdict::Pending);
        // Fresh ready + frame heartbeat: committed and remembered as last good.
        assert_eq!(
            g.evaluate(t0 + Duration::from_millis(300), true, false),
            QualityVerdict::Committed
        );
        assert_eq!(g.committed(), Some(next));
        assert_eq!(g.pending(), None);
        // Requesting the already-committed key is a noop.
        assert_eq!(g.request(next, t0), QualityRequest::Noop);
    }

    #[test]
    fn quality_guard_times_out_back_to_last_good() {
        let t0 = Instant::now();
        let mut g = QualityGuard::with_timeout(Duration::from_secs(5));
        let good = QualityKey { fps: 30, scale: 1.0, aa: "auto" };
        g.mark_committed(good);
        let bad = QualityKey { fps: 30, scale: 2.0, aa: "off" };
        assert_eq!(g.request(bad, t0), QualityRequest::Dispatch);
        // Before the timeout, no ready frame: still pending.
        assert_eq!(
            g.evaluate(t0 + Duration::from_secs(2), false, false),
            QualityVerdict::Pending
        );
        // After the timeout without a frame: roll back to last good, never the
        // failed value.
        match g.evaluate(t0 + Duration::from_secs(6), false, false) {
            QualityVerdict::Fallback { fallback } => assert_eq!(fallback, good),
            other => panic!("expected fallback, got {other:?}"),
        }
        assert_eq!(g.committed(), Some(good));
        assert_eq!(g.pending(), None);
    }

    #[test]
    fn quality_guard_context_loss_falls_back_and_never_targets_bad() {
        let t0 = Instant::now();
        let mut g = QualityGuard::with_timeout(Duration::from_secs(5));
        let good = QualityKey { fps: 30, scale: 0.75, aa: "auto" };
        g.mark_committed(good);
        let bad = QualityKey { fps: 30, scale: 2.0, aa: "on" };
        g.request(bad, t0);
        // Context loss is reported immediately: fall back even before timeout.
        match g.evaluate(t0 + Duration::from_millis(100), false, true) {
            QualityVerdict::Fallback { fallback } => assert_ne!(fallback, bad),
            other => panic!("expected fallback, got {other:?}"),
        }
        assert_eq!(g.committed(), Some(good));
    }

    #[test]
    fn quality_guard_without_last_good_falls_back_to_default() {
        let t0 = Instant::now();
        let mut g = QualityGuard::with_timeout(Duration::from_secs(5));
        let bad = QualityKey { fps: 60, scale: 2.0, aa: "off" };
        g.request(bad, t0);
        match g.evaluate(t0 + Duration::from_secs(6), false, false) {
            QualityVerdict::Fallback { fallback } => {
                assert_eq!(fallback, QualityKey::default_key());
                assert_ne!(fallback, bad);
            }
            other => panic!("expected fallback, got {other:?}"),
        }
    }

    #[test]
    fn quality_guard_rejected_value_is_not_redispatched() {
        let t0 = Instant::now();
        let mut g = QualityGuard::with_timeout(Duration::from_secs(5));
        let good = QualityKey { fps: 30, scale: 1.0, aa: "auto" };
        g.mark_committed(good);
        let bad = QualityKey { fps: 30, scale: 2.0, aa: "off" };
        g.request(bad, t0);
        let _ = g.evaluate(t0 + Duration::from_secs(6), false, false);
        // The failed value still arrives from settings every tick, but must
        // not trigger another reload.
        assert_eq!(g.request(bad, t0), QualityRequest::Noop);
        // A genuinely different quality still dispatches.
        let other = QualityKey { fps: 30, scale: 0.75, aa: "auto" };
        assert_eq!(g.request(other, t0), QualityRequest::Dispatch);
    }

    #[test]
    fn quality_guard_context_loss_after_commit_steps_back_one_preset() {
        let t0 = Instant::now();
        let mut g = QualityGuard::with_timeout(Duration::from_secs(5));
        let good = QualityKey { fps: 30, scale: 1.0, aa: "auto" };
        g.mark_committed(good);
        let high = QualityKey { fps: 30, scale: 1.5, aa: "auto" };
        assert_eq!(g.request(high, t0), QualityRequest::Dispatch);
        // The new page reports ready, so the guard commits 1.5…
        assert_eq!(
            g.evaluate(t0 + Duration::from_millis(200), true, false),
            QualityVerdict::Committed
        );
        // …but a moment later its WebGL context is lost (no pending reload).
        // It must still roll back to the previous good quality and redraw.
        match g.evaluate(t0 + Duration::from_millis(900), true, true) {
            QualityVerdict::Fallback { fallback } => assert_eq!(fallback, good),
            other => panic!("expected post-commit fallback, got {other:?}"),
        }
        assert_eq!(g.committed(), Some(good));
        // Raw settings still carry the failed 1.5; it must not be re-applied.
        assert_eq!(g.request(high, t0), QualityRequest::Noop);
    }

    #[test]
    fn previous_quality_preset_walks_down_without_looping_at_lowest() {
        let k = |scale| QualityKey { fps: 30, scale, aa: "auto" };
        assert_eq!(previous_quality_preset(k(2.0)).scale, 1.5);
        assert_eq!(previous_quality_preset(k(1.5)).scale, 1.0);
        assert_eq!(previous_quality_preset(k(1.0)).scale, 0.75);
        assert_eq!(previous_quality_preset(k(0.75)).scale, 0.5);
        assert_eq!(previous_quality_preset(k(0.5)).scale, 0.5);
    }

    #[test]
    fn quality_guard_newer_request_supersedes_pending() {
        let t0 = Instant::now();
        let mut g = QualityGuard::default();
        let first = QualityKey { fps: 30, scale: 1.5, aa: "auto" };
        let second = QualityKey { fps: 30, scale: 0.75, aa: "auto" };
        assert_eq!(g.request(first, t0), QualityRequest::Dispatch);
        assert_eq!(g.request(second, t0), QualityRequest::Dispatch);
        assert_eq!(g.pending(), Some(second));
    }

    #[test]
    fn host_allowed_decision_respects_suppression_and_entry() {
        // Prewarm enabled, not suppressed, main interface: allowed.
        assert!(stage_host_allowed(true, true, false, false, true, false));
        // Suppressed: background prewarm is blocked.
        assert!(!stage_host_allowed(true, true, false, false, true, true));
        // Suppression never blocks an explicit Stage entry.
        assert!(stage_host_allowed(true, true, true, true, true, true));
        // Heavy disabled: blocked even on an explicit entry.
        assert!(!stage_host_allowed(false, true, true, true, true, true));
        // Window hidden: blocked.
        assert!(!stage_host_allowed(true, false, true, true, true, false));
        // Prewarm off: only the explicit entry may mount the host.
        assert!(!stage_host_allowed(true, true, false, false, false, false));
        assert!(stage_host_allowed(true, true, true, true, false, true));
    }

    #[test]
    fn external_navigation_clears_pending_quality_timer_but_keeps_committed() {
        let t0 = Instant::now();
        let mut g = QualityGuard::with_timeout(Duration::from_secs(5));
        let good = QualityKey { fps: 30, scale: 1.0, aa: "auto" };
        let high = QualityKey { fps: 30, scale: 1.5, aa: "auto" };
        g.mark_committed(good);
        assert_eq!(g.request(high, t0), QualityRequest::Dispatch);
        assert_eq!(g.pending(), Some(high));

        // A style switch replaces the document while the quality reload is
        // pending. Its old timer must be discarded, not expired against the
        // new page's slower community-mod boot.
        g.note_external_navigation();
        assert_eq!(g.pending(), None);
        assert_eq!(g.committed(), Some(good));
        // Long after the old 5s deadline, without a new request there is no
        // phantom fallback reload.
        assert_eq!(
            g.evaluate(t0 + Duration::from_secs(10), false, false),
            QualityVerdict::Pending
        );
        assert_eq!(g.committed(), Some(good));
        // The settings still ask for `high`; the next tick re-requests it with
        // a fresh timer and commits once the fresh page really paints.
        let t1 = t0 + Duration::from_secs(10);
        assert_eq!(g.request(high, t1), QualityRequest::Dispatch);
        assert_eq!(g.pending(), Some(high));
        assert_eq!(
            g.evaluate(t1 + Duration::from_millis(300), true, false),
            QualityVerdict::Committed
        );
        assert_eq!(g.committed(), Some(high));
    }

    #[test]
    fn same_mod_different_mode_switches_reload_but_builtin_styles_stay_live() {
        // Different modes owned by one community mod must reload: the fresh
        // document re-registers the mod bundle and enters the new mode.
        let a = stage_style_reload_key_from_parts("mod:lizi-001-particles:stage", "lizi-001-particles");
        let b = stage_style_reload_key_from_parts("mod:lizi-001-particles:snow", "lizi-001-particles");
        assert_ne!(a, b);
        assert_eq!(
            a,
            stage_style_reload_key_from_parts("mod:lizi-001-particles:stage", "lizi-001-particles")
        );
        let builtin = stage_style_reload_key_from_parts("latent", "");
        assert_eq!(builtin, stage_style_reload_key_from_parts("monet", ""));
        assert_ne!(builtin, a);
        // Builtin styles with the same tuning-mod set stay on the live SSE
        // config path; a changed tuning-mod set changes the mods key.
        assert_eq!(
            stage_style_reload_key_from_parts("latent", "tune-a"),
            stage_style_reload_key_from_parts("monet", "tune-a")
        );
        assert_ne!(
            stage_style_reload_key_from_parts("latent", "tune-a"),
            stage_style_reload_key_from_parts("latent", "tune-b")
        );
    }
}



