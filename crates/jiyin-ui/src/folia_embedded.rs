//! Embedded Folia WebView2 host.
//!
//! The original Folia renderer runs in a WebView2 window created on a
//! dedicated thread inside `jiyin.exe` itself. Keeping the host in-process:
//!   * makes Task Manager group all WebView2 helper processes under Jiyin's
//!     own app group (no separate `folia-host.exe` process/window group);
//!   * removes the extra process, the rect/hwnd files and the per-tick disk
//!     polling from the hot path;
//!   * still keeps the exact same architecture: a borderless tool window
//!     parked directly below Jiyin's transparent main window, with Folia
//!     rendering once through its GPU WebView2 compositor (DWM composites the
//!     two layers; there is no second video decode or CPU readback).

use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

struct Desired {
    visible: bool,
    /// Keep the already-painted WebView2 window visible behind the opaque
    /// main window, but pause its requestAnimationFrame loop. Used while the
    /// user is on Lyrics/other panes (warm cache) so hopping back to Stage is
    /// instant and never re-shows a blank white host window.
    parked: bool,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    scale: f32,
    /// Fill the main window's whole client area (used for main-page prewarm
    /// before Now Playing has ever measured its own stage viewport).
    fill_client: bool,
}

impl Default for Desired {
    fn default() -> Self {
        Self { visible: false, parked: false, x: 0.0, y: 0.0, w: 0.0, h: 0.0, scale: 1.0, fill_client: false }
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use tao::event::{Event, StartCause, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
    use tao::platform::run_return::EventLoopExtRunReturn;
    use tao::platform::windows::{EventLoopBuilderExtWindows, WindowBuilderExtWindows};
    use tao::window::WindowBuilder;
    use wry::dpi::{PhysicalPosition, PhysicalSize};
    use wry::raw_window_handle::HasWindowHandle;
    use wry::{Rect, WebContext, WebViewBuilder, WebViewBuilderExtWindows};

    pub(super) enum HostEvent {
        Sync,
        Stop,
        SetFps(u32),
        SetQuality { scale: f32, antialias: String },
        SetChromeHidden(bool),
        ReloadPage,
        /// The freshly navigated document reported `jiyin-ready`.
        PageReady,
        FrameTimeout,
    }

    pub(super) type HostEventProxy = EventLoopProxy<HostEvent>;

    pub(super) struct Ready {
        pub hwnd: isize,
        pub proxy: EventLoopProxy<HostEvent>,
    }

    #[repr(C)]
    struct RECT {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct POINT {
        x: i32,
        y: i32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn IsWindow(hwnd: isize) -> i32;
        fn IsIconic(hwnd: isize) -> i32;
        fn GetClientRect(hwnd: isize, rect: *mut RECT) -> i32;
        fn ClientToScreen(hwnd: isize, point: *mut POINT) -> i32;
        fn GetWindowLongPtrW(hwnd: isize, index: i32) -> isize;
        fn SetWindowLongPtrW(hwnd: isize, index: i32, value: isize) -> isize;
        fn SetWindowPos(
            hwnd: isize,
            after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
        fn GetWindow(hwnd: isize, cmd: u32) -> isize;
        fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
        fn PostMessageW(hwnd: isize, msg: u32, w: usize, l: isize) -> i32;
        fn SetClassLongPtrW(hwnd: isize, index: i32, value: isize) -> isize;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateSolidBrush(color: u32) -> isize;
    }

    static HOST_BRUSH: std::sync::OnceLock<isize> = std::sync::OnceLock::new();

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
    }

    fn preload_loader(dir: &Path) -> Result<(), String> {
        let dll = dir.join("WebView2Loader.dll");
        if !dll.is_file() {
            return Err("Folia 舞台组件不完整（缺少 WebView2Loader.dll）".into());
        }
        let wide: Vec<u16> = dll.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let module = unsafe { LoadLibraryW(wide.as_ptr()) };
        if module.is_null() {
            return Err("加载 WebView2Loader.dll 失败（请确认 WebView2 Runtime 可用）".into());
        }
        Ok(())
    }

    const SNAPSHOT_JS: &str = r#"
(function(){
  var KEY = 'jiyin_reload_snapshot_v1';
  function reveal() {
    var ov = window.__jiyinReloadOverlay;
    if (!ov) return;
    window.__jiyinReloadOverlay = null;
    try {
      ov.remove();
    } catch(e) { try { if (ov.parentNode) ov.parentNode.removeChild(ov); } catch(e2){} }
  }
  window.__jiyinRevealNewPage = reveal;
  // Restore the frozen frame of the previous page while the new style boots.
  try {
    var saved = sessionStorage.getItem(KEY);
    if (saved && saved.length > 64) {
      sessionStorage.removeItem(KEY);
      var ov = document.createElement('iframe');
      ov.id = 'jiyin-reload-snapshot';
      // Static snapshot: no scripts, no same-origin privileges.
      ov.setAttribute('sandbox', '');
      ov.setAttribute('aria-hidden', 'true');
      ov.style.cssText = 'position:fixed;inset:0;width:100vw;height:100vh;border:0;z-index:2147483647;pointer-events:none;background:#08080e;opacity:1;';
      // CRITICAL: the init script runs at document-start, before the HTML
      // parser has created <html>/<body>. Appending an element directly to
      // `document` (the old fallback) makes the parser abort and leaves the
      // new document with no root, so Folia/React never mounts and every
      // switched style stays black/white. Keep the iframe detached until the
      // parser has created a real element host, then attach it under <body>
      // (never under Document itself).
      var attachTimer = null;
      var attachObs = null;
      function attach() {
        if (window.__jiyinReloadOverlay !== ov) {
          if (attachTimer !== null) { clearInterval(attachTimer); attachTimer = null; }
          if (attachObs) { try { attachObs.disconnect(); } catch(e) {} attachObs = null; }
          try { document.removeEventListener('DOMContentLoaded', attach); } catch(e) {}
          return true;
        }
        var host = document.body || document.documentElement;
        if (!host || host.nodeType !== 1) return false;
        try {
          if (ov.parentNode !== host) host.appendChild(ov);
        } catch(e) { return false; }
        if (attachTimer !== null) { clearInterval(attachTimer); attachTimer = null; }
        if (attachObs) { try { attachObs.disconnect(); } catch(e) {} attachObs = null; }
        try { document.removeEventListener('DOMContentLoaded', attach); } catch(e) {}
        return true;
      }
      window.__jiyinReloadOverlay = ov;
      ov.srcdoc = saved;
      if (!attach()) {
        try {
          attachObs = new MutationObserver(function() { attach(); });
          attachObs.observe(document, { childList: true, subtree: true });
        } catch(e) { attachObs = null; }
        attachTimer = setInterval(attach, 16);
        document.addEventListener('DOMContentLoaded', attach);
      }
      // Safety: never trap the view behind the snapshot if boot is slow.
      setTimeout(reveal, 5000);
      // Second watchdog: if the overlay somehow survived the new page's
      // ready marker, remove it once more so it can never permanently cover
      // the stage.
      setTimeout(function() { try { reveal(); } catch(e) {} }, 8000);
    } else if (saved) {
      sessionStorage.removeItem(KEY);
    }
  } catch(e) {}
  window.__jiyinCaptureSnapshot = function() {
    try {
      var clone = document.documentElement.cloneNode(true);
      var live = document.querySelectorAll('canvas');
      var copy = clone.querySelectorAll('canvas');
      function canvasFallback(canvasCopy, liveCanvas) {
        try {
          var cs = liveCanvas.style;
          var box = document.createElement('div');
          box.setAttribute('data-jiyin-snapshot-canvas-fallback', '1');
          box.style.cssText = 'left:' + (cs.left || '0') + ';top:' + (cs.top || '0') + ';' +
            'width:' + (cs.width || '100%') + ';height:' + (cs.height || '100%') + ';' +
            'position:' + (cs.position && cs.position !== 'static' ? cs.position : 'absolute') + ';' +
            'background:linear-gradient(160deg,#13131c,#08080e 70%);pointer-events:none;';
          if (liveCanvas.className) box.className = liveCanvas.className;
          if (canvasCopy.parentNode) canvasCopy.parentNode.replaceChild(box, canvasCopy);
        } catch(e) {
          try { if (canvasCopy.parentNode) canvasCopy.parentNode.removeChild(canvasCopy); } catch(e2) {}
        }
      }
      for (var i = 0; i < live.length && i < copy.length; i++) {
        try {
          var w = live[i].width || 0, h = live[i].height || 0;
          if (w < 2 || h < 2) {
            canvasFallback(copy[i], live[i]);
            continue;
          }
          var url = '';
          try { url = live[i].toDataURL('image/png'); } catch (drawErr) { url = ''; }
          if (!url || url.length < 64 || url.length > 2500000) {
            canvasFallback(copy[i], live[i]);
            continue;
          }
          var img = document.createElement('img');
          img.src = url;
          var cs = live[i].style;
          img.style.cssText = 'left:' + (cs.left || '0') + ';top:' + (cs.top || '0') + ';' +
            'width:' + (cs.width || '100%') + ';height:' + (cs.height || '100%') + ';' +
            'position:' + (cs.position && cs.position !== 'static' ? cs.position : 'absolute') + ';' +
            'object-fit:' + (cs.objectFit || 'fill') + ';display:block;';
          if (live[i].className) img.className = live[i].className;
          copy[i].parentNode.replaceChild(img, copy[i]);
        } catch(e) {
          canvasFallback(copy[i], live[i]);
        }
      }
      // Strip everything executable from the frozen copy: script elements,
      // nested frames, event-handler attributes and javascript: URLs. The
      // overlay iframe is sandboxed without allow-scripts, so any leftover
      // executable markup only produces console errors (and could otherwise
      // run if the sandbox attribute were ever dropped).
      var drop = clone.querySelectorAll('script,noscript,iframe,frame,frameset,object,embed,meta[http-equiv="refresh" i]');
      for (var j = 0; j < drop.length; j++) {
        try { drop[j].remove(); } catch(e) { try { drop[j].parentNode.removeChild(drop[j]); } catch(e2) {} }
      }
      var all = [clone].concat(Array.prototype.slice.call(clone.querySelectorAll('*')));
      for (var n = 0; n < all.length; n++) {
        var attrs = all[n] && all[n].attributes;
        if (!attrs) continue;
        for (var k = attrs.length - 1; k >= 0; k--) {
          var name = attrs[k].name.toLowerCase();
          var value = String(attrs[k].value || '').replace(/[\u0000-\u0020]+/g, '').toLowerCase();
          if (name.indexOf('on') === 0 || name === 'srcdoc' || value.indexOf('javascript:') === 0) {
            try { all[n].removeAttribute(attrs[k].name); } catch(e) {}
          }
        }
      }
      var html = '<!doctype html>' + clone.outerHTML;
      if (html.length > 4200000) return;
      sessionStorage.setItem(KEY, html);
    } catch(e) {}
  };
})();
"#;

    fn page_init_script(fps: u32) -> String {
        // Runs before Folia's own bundle. It:
        // 1. applies Jiyin's render resolution / antialias choice through
        //    Folia's native `lyric_render_quality` storage key,
        // 2. installs a transparent requestAnimationFrame cap that can be
        //    changed live without reloading the page,
        // 3. tells Rust when the stage has actually painted its first frame,
        //    so the main window never turns transparent over a loading label.
        let fps = fps.clamp(10, 60);
        format!(
            r#"(function(){{
  try {{ {mods_bridge} }} catch (e) {{}}
  try {{
    // Folia only honors the discrete scale presets below; any other value is
    // silently dropped to 1 by the bundle. Snap here so the persisted quality
    // matches what Folia actually renders.
    var JIYIN_SCALES = [0.5, 0.75, 1, 1.5, 2];
    window.__jiyinSnapScale = function(v) {{
      v = parseFloat(v);
      if (!isFinite(v) || v <= 0) return 1;
      var best = 1, bd = Infinity;
      for (var i = 0; i < JIYIN_SCALES.length; i++) {{
        var d = Math.abs(v - JIYIN_SCALES[i]);
        if (d < bd) {{ bd = d; best = JIYIN_SCALES[i]; }}
      }}
      return best;
    }};
    var p = new URLSearchParams(window.location.search);
    var scale = window.__jiyinSnapScale(p.get('scale'));
    var aa = p.get('aa') || 'auto';
    if (['auto','on','off'].indexOf(aa) < 0) aa = 'auto';
    localStorage.setItem('lyric_render_quality', JSON.stringify({{ scale: scale, antialias: aa }}));
    localStorage.setItem('visualizer_frame_rate', 'off');
  }} catch (e) {{}}
  try {{
    window.__jiyinFps = {fps};
    var nativeRaf = window.requestAnimationFrame.bind(window);
    var nativeCaf = window.cancelAnimationFrame.bind(window);
    var callbacks = new Map();
    var nextId = 1;
    var nativeId = null;
    var lastTs = 0;
    function schedule() {{
      if (window.__jiyinActive === false) return;
      if (nativeId !== null || callbacks.size === 0) return;
      nativeId = nativeRaf(tick);
    }}
    function tick(ts) {{
      nativeId = null;
      if (window.__jiyinActive === false) return;
      var cap = Number(window.__jiyinFps) || 60;
      if (cap > 0 && cap < 60) {{
        var interval = 1000 / cap - 0.75;
        if (lastTs && ts - lastTs < interval) {{ schedule(); return; }}
      }}
      lastTs = ts;
      var ids = Array.from(callbacks.keys());
      for (var i = 0; i < ids.length; i++) {{
        var cb = callbacks.get(ids[i]);
        if (!cb) continue;
        callbacks.delete(ids[i]);
        try {{ cb(ts); }} catch (err) {{ setTimeout(function() {{ throw err; }}, 0); }}
      }}
      schedule();
    }}
    window.requestAnimationFrame = function(cb) {{
      var id = nextId++;
      callbacks.set(id, cb);
      schedule();
      return id;
    }};
    window.cancelAnimationFrame = function(id) {{
      callbacks.delete(id);
      if (callbacks.size === 0 && nativeId !== null) {{ nativeCaf(nativeId); nativeId = null; }}
    }};
    window.__jiyinActive = true;
    window.__jiyinSetActive = function(on) {{
      on = !!on;
      if (window.__jiyinActive === on) return;
      window.__jiyinActive = on;
      if (on) {{ lastTs = 0; schedule(); }}
      else if (nativeId !== null) {{ nativeCaf(nativeId); nativeId = null; }}
    }};
    window.__jiyinSetFps = function(v) {{ window.__jiyinFps = Number(v) || 60; }};
    // Real post-show paint heartbeat: uses the native rAF directly (even when
    // the stage is parked/paused) and posts after several frames so the Rust
    // side knows Chromium has actually produced a frame on the mapped host.
    window.__jiyinPingFrames = function() {{
      var n = 0;
      function step() {{
        n++;
        if (n >= 5) {{
          try {{ if (window.ipc && window.ipc.postMessage) window.ipc.postMessage('jiyin-frame'); }} catch (e) {{}}
          return;
        }}
        nativeRaf(step);
      }}
      nativeRaf(step);
    }};
    // Watch WebGL/WebGPU canvases for context loss. A lost context usually
    // leaves the Folia canvas permanently black; reporting it lets Rust roll
    // the render scale back to the last good preset instead of sitting on a
    // black stage. New canvases are picked up by a short poll.
    window.__jiyinBindCanvas = function(cv) {{
      if (!cv || cv.__jiyinCtxBound) return;
      cv.__jiyinCtxBound = true;
      cv.addEventListener('webglcontextlost', function(e) {{
        try {{ e.preventDefault(); }} catch (x) {{}}
        try {{ if (window.ipc && window.ipc.postMessage) window.ipc.postMessage('jiyin-context-lost'); }} catch (x) {{}}
      }});
      cv.addEventListener('webglcontextrestored', function() {{
        try {{ if (window.ipc && window.ipc.postMessage) window.ipc.postMessage('jiyin-context-restored'); }} catch (x) {{}}
      }});
    }};
    window.__jiyinScanCanvases = function() {{
      try {{
        var cvs = document.querySelectorAll('canvas');
        for (var i = 0; i < cvs.length; i++) window.__jiyinBindCanvas(cvs[i]);
      }} catch (e) {{}}
    }};
    setInterval(window.__jiyinScanCanvases, 1000);
    document.addEventListener('DOMContentLoaded', window.__jiyinScanCanvases);
    // Sync the bottom subtitle overlay with Jiyin's native chrome: when the
    // GPUI top tabs / transport bar are visible the Folia subtitle rows float
    // just above the player bar (never underneath it); when all UI fades away
    // they sink to the bottom edge. Uses margin-bottom so the layer's own
    // framer-motion bottom value and its glow compositing stay untouched.
    window.__jiyinChromeHidden = false;
    window.__jiyinEnforceSubtitle = function() {{
      try {{
        var px = window.__jiyinChromeHidden ? '18px' : '112px';
        var rows = document.querySelectorAll('[data-subtitle-track]');
        for (var i = 0; i < rows.length; i++) {{
          var w = rows[i];
          while (w && w !== document.body) {{
            if (w.classList && w.classList.contains('absolute') && w.classList.contains('left-0') && w.classList.contains('right-0') && w.classList.contains('text-center')) break;
            w = w.parentElement;
          }}
          if (w && w !== document.body) {{
            w.style.setProperty('bottom', px, 'important');
            w.style.setProperty('opacity', '1', 'important');
            w.style.setProperty('visibility', 'visible', 'important');
            w.style.setProperty('display', 'block', 'important');
          }}
        }}
      }} catch (e) {{}}
    }};
    window.__jiyinApplyChrome = function(hidden) {{
      try {{
        window.__jiyinChromeHidden = !!hidden;
        var st = document.getElementById('jiyin-chrome-css');
        if (!st) {{
          st = document.createElement('style');
          st.id = 'jiyin-chrome-css';
          st.textContent = 'div.absolute.left-0.right-0.text-center:has([data-subtitle-track]){{bottom:var(--jiyin-ui-lift,32px) !important;margin-bottom:0 !important;opacity:1 !important;visibility:visible !important;display:block !important;transition:bottom .26s cubic-bezier(.22,.61,.36,1);}}';
          (document.head || document.documentElement).appendChild(st);
        }}
        document.documentElement.style.setProperty('--jiyin-ui-lift', hidden ? '18px' : '112px');
        try {{ document.documentElement.classList.toggle('jiyin-chrome-hidden', !!hidden); }} catch (e) {{}}
        window.__jiyinEnforceSubtitle();
      }} catch (e) {{}}
    }};
    try {{ if (!window.__jiyinSubtitleTimer) window.__jiyinSubtitleTimer = setInterval(function() {{ if (window.__jiyinChromeHidden) window.__jiyinEnforceSubtitle(); }}, 300); }} catch (e) {{}}
    window.__jiyinSetChromeHidden = function(hidden) {{
      hidden = !!hidden;
      try {{ localStorage.setItem('jiyin_chrome_hidden', hidden ? '1' : '0'); }} catch (e) {{}}
      window.__jiyinApplyChrome(hidden);
    }};
    try {{
      var ch = localStorage.getItem('jiyin_chrome_hidden');
      window.__jiyinApplyChrome(ch === '1');
    }} catch (e) {{ window.__jiyinApplyChrome(false); }}
    window.__jiyinSetQuality = function(s, aa) {{
      try {{
        try {{ if (window.__jiyinCaptureSnapshot) window.__jiyinCaptureSnapshot(); }} catch (e) {{}}
        var snapped = (typeof window.__jiyinSnapScale === 'function') ? window.__jiyinSnapScale(s) : Number(s) || 1;
        if (['auto','on','off'].indexOf(aa) < 0) aa = 'auto';
        var u = new URL(window.location.href);
        u.searchParams.set('scale', String(snapped));
        u.searchParams.set('aa', String(aa));
        window.location.replace(u.toString());
      }} catch (e) {{}}
    }};
  }} catch (e) {{}}
  try {{
    function brand() {{
      try {{ if (document.title !== '红尘之音舞台') document.title = '红尘之音舞台'; }} catch (e) {{}}
      try {{
        if (!document.querySelector('link[rel="icon"]')) {{
          var l = document.createElement('link');
          l.rel = 'icon';
          l.href = 'data:image/svg+xml,' + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" rx="16" fill=\'#12131c\'/><path d="M42 14v25a8 8 0 1 1-4-7V22l-14 3v20a8 8 0 1 1-4-7V20z" fill=\'#8fd3ff\'/></svg>');
          (document.head || document.documentElement).appendChild(l);
        }}
      }} catch (e) {{}}
    }}
    brand();
    var brandTimer = setInterval(brand, 500);
    setTimeout(brand, 120);
    setTimeout(brand, 800);
  }} catch (e) {{}}
  try {{
    // Paint the WebView surface dark before Folia's CSS/React bundle arrives,
    // so a transient first frame can never flash the WebView2 default white.
    function darken() {{
      try {{
        var de = document.documentElement;
        if (de) de.style.backgroundColor = '#08080e';
        if (document.body) document.body.style.backgroundColor = '#08080e';
        if (!document.getElementById('jiyin-dark-bg')) {{
          var st = document.createElement('style');
          st.id = 'jiyin-dark-bg';
          st.textContent = 'html,body{{background-color:#08080e !important;}}';
          (document.head || de).appendChild(st);
        }}
      }} catch (e) {{}}
    }}
    darken();
    setTimeout(darken, 0);
    setTimeout(darken, 100);
  }} catch (e) {{}}
  try {{
    var startedAt = performance.now();
    var sent = false;
    function sendReady() {{
      try {{ if (window.ipc && window.ipc.postMessage) window.ipc.postMessage('jiyin-ready'); }} catch (e) {{}}
    }}
    function post() {{
      if (sent) return;
      sent = true;
      // Wait two animation frames (plus a short fallback timer in case the
      // host is still hidden/throttled) so the first real composited frame is
      // already on the WebView surface before the main window goes alpha.
      var done = false;
      function go() {{
        if (done) return;
        done = true;
        sendReady();
        try {{ if (window.__jiyinRevealNewPage) window.__jiyinRevealNewPage(); }} catch (e) {{}}
        setTimeout(function() {{
          try {{ if (window.__jiyinPingFrames) window.__jiyinPingFrames(); }} catch (e) {{}}
        }}, 80);
      }}
      try {{ requestAnimationFrame(function() {{ requestAnimationFrame(go); }}); }} catch (e) {{}}
      setTimeout(go, 140);
    }}
    var okFrames = 0;
    function ready() {{
      var root = document.getElementById('root');
      if (!root) return false;
      var txt = (root.textContent || '');
      if (txt.indexOf('Connecting to Folia') >= 0 || txt.indexOf('Waiting for Folia playback') >= 0) return false;
      var rect = root.getBoundingClientRect();
      if (rect.width < 2 || rect.height < 2) return false;
      // Folia's boot splash is removed once React + CSS have mounted. Waiting
      // for it keeps the native stage visible until the real visuals exist.
      if (document.getElementById('app-splash')) return false;
      var cv = root.querySelector('canvas');
      if (cv) {{
        var cr = cv.getBoundingClientRect();
        if (cr.width >= 32 && cr.height >= 32) return true;
      }}
      var media = root.querySelector('video, picture, img');
      if (media) {{
        var mr = media.getBoundingClientRect();
        if (mr.width >= 32 && mr.height >= 32) return true;
      }}
      // Fallback for styles that draw purely with DOM/SVG: only after the
      // bundle has clearly mounted (never on the early empty root).
      if (performance.now() - startedAt > 1800 && txt.trim().length > 0
          && root.querySelectorAll('[class]').length > 3) return true;
      return false;
    }}
    function check() {{
      if (sent) return;
      if (ready()) {{
        okFrames++;
        if (okFrames >= 2) {{ post(); return; }}
      }} else {{
        okFrames = 0;
      }}
    }}
    var timer = setInterval(check, 16);
    document.addEventListener('DOMContentLoaded', check);
    if (document.readyState !== 'loading') check();
    setTimeout(function() {{ clearInterval(timer); post(); }}, 4500);
  }} catch (e) {{}}
  try {{ {snapshot_js} }} catch (e) {{}}
}})();"#,
            mods_bridge = crate::folia_mods::bridge_script(),
            snapshot_js = SNAPSHOT_JS
        )
    }

    fn apply_desired(
        parent: isize,
        hwnd: isize,
        webview: &wry::WebView,
        shared: &Mutex<Desired>,
        hidden: &mut bool,
        page_active: &mut bool,
        last_rect: &mut Option<(i32, i32, i32, i32)>,
        last_size: &mut Option<(i32, i32)>,
        shown: &AtomicBool,
        window_shown: &AtomicBool,
        _page_ready: &AtomicBool,
        frame_ready: &AtomicBool,
    ) -> bool {
        let desired = {
            let guard = shared.lock().unwrap_or_else(|e| e.into_inner());
            Desired {
                visible: guard.visible,
                parked: guard.parked,
                x: guard.x,
                y: guard.y,
                w: guard.w,
                h: guard.h,
                scale: guard.scale,
                fill_client: guard.fill_client,
            }
        };
        let set_page_active = |webview: &wry::WebView, state: &mut bool, on: bool| {
            if *state == on {
                return;
            }
            *state = on;
            let js = if on {
                "window.__jiyinSetActive && window.__jiyinSetActive(true)"
            } else {
                "window.__jiyinSetActive && window.__jiyinSetActive(false)"
            };
            let _ = webview.evaluate_script(js);
        };
        unsafe {
            if IsWindow(parent) == 0 {
                return false;
            }
            if IsIconic(parent) != 0 || !desired.visible || (!desired.fill_client && (desired.w <= 1.0 || desired.h <= 1.0)) {
                if !*hidden {
                    set_page_active(webview, page_active, false);
                    ShowWindow(hwnd, 0);
                    *hidden = true;
                    window_shown.store(false, Ordering::Release);
                    shown.store(false, Ordering::Release);
                    frame_ready.store(false, Ordering::Release);
                }
                return true;
            }
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if GetClientRect(parent, &mut rc) == 0 {
                return true;
            }
            let cw = (rc.right - rc.left).max(1);
            let ch = (rc.bottom - rc.top).max(1);
            let mut origin = POINT { x: 0, y: 0 };
            let _ = ClientToScreen(parent, &mut origin);
            let scale = desired.scale.clamp(0.25, 4.0);
            let (px, py, pw, ph) = if desired.fill_client {
                (0, 0, cw, ch)
            } else {
                (
                    (desired.x.max(0.0) * scale).round() as i32,
                    (desired.y.max(0.0) * scale).round() as i32,
                    (desired.w.max(0.0) * scale).round() as i32,
                    (desired.h.max(0.0) * scale).round() as i32,
                )
            };
            let x0 = px.clamp(0, cw.saturating_sub(1));
            let y0 = py.clamp(0, ch.saturating_sub(1));
            let x1 = (px + pw).clamp(x0 + 1, cw);
            let y1 = (py + ph).clamp(y0 + 1, ch);
            let (w0, h0) = ((x1 - x0).max(1), (y1 - y0).max(1));
            let target = (origin.x + x0, origin.y + y0, w0, h0);
            if *last_rect != Some(target) {
                *last_rect = Some(target);
                let flags = 0x0010 | 0x0200 | if *hidden { 0x0040 } else { 0 };
                SetWindowPos(hwnd, parent, target.0, target.1, target.2, target.3, flags);
            }
            if *last_size != Some((w0, h0)) {
                *last_size = Some((w0, h0));
                let _ = webview.set_bounds(Rect {
                    position: PhysicalPosition::new(0, 0).into(),
                    size: PhysicalSize::new(w0 as u32, h0 as u32).into(),
                });
            }
            if *hidden {
                // SWP_SHOWWINDOW without activating, directly below main.
                SetWindowPos(hwnd, parent, target.0, target.1, target.2, target.3, 0x0010 | 0x0200 | 0x0040);
                // Showing a window re-inserts it in the active z-order band.
                // If main is currently topmost/active, the host can end up in
                // front of main for a few frames (WebView2's white default
                // surface covering the whole UI). Raise main first, then put
                // the host immediately behind it in the same message.
                SetWindowPos(parent, 0, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010);
                SetWindowPos(hwnd, parent, target.0, target.1, target.2, target.3, 0x0010 | 0x0200);
                *hidden = false;
                window_shown.store(true, Ordering::Release);
                // Do not trust "page loaded" alone: require a real
                // requestAnimationFrame heartbeat delivered AFTER this host
                // window was shown, so the main window never uncovers a
                // not-yet-composited (white) WebView2 surface.
                shown.store(false, Ordering::Release);
                frame_ready.store(false, Ordering::Release);
                let _ = webview.evaluate_script(
                    "window.__jiyinPingFrames && window.__jiyinPingFrames()",
                );
            } else if GetWindow(parent, 2) != hwnd {
                // Only re-anchor when the host actually slipped out from under
                // the main window, instead of resetting z-order every tick.
                SetWindowPos(parent, 0, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010);
                SetWindowPos(hwnd, parent, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010 | 0x0200);
            }
            // Parked = keep the painted host window visible behind the opaque
            // main window, but freeze its rAF loop (zero GPU/CPU work). This
            // replaces hiding on Lyrics/other panes: returning to Stage just
            // clears alpha over an already-painted frame, with no white flash.
            set_page_active(webview, page_active, !desired.parked);
        }
        true
    }

    pub(super) fn run(
        parent: isize,
        url: String,
        data_dir: std::path::PathBuf,
        component_dir: &Path,
        fps: u32,
        shared: Arc<Mutex<Desired>>,
        shown: Arc<AtomicBool>,
        page_ready: Arc<AtomicBool>,
        frame_ready: Arc<AtomicBool>,
        context_lost: Arc<AtomicBool>,
        stop: Arc<AtomicBool>,
        ready_tx: Sender<Result<Ready, String>>,
    ) {
        if let Err(err) = preload_loader(component_dir) {
            let _ = ready_tx.send(Err(err));
            return;
        }
        let event_loop = EventLoopBuilder::<HostEvent>::with_user_event()
            .with_any_thread(true)
            .with_dpi_aware(false)
            .build();
        let wb = WindowBuilder::new()
            .with_title("红尘之音舞台")
            .with_decorations(false)
            .with_resizable(false)
            .with_visible(false)
            .with_skip_taskbar(true)
            .with_undecorated_shadow(false)
            .with_inner_size(PhysicalSize::new(960u32, 600u32));
        let window = match wb.build(&event_loop) {
            Ok(w) => w,
            Err(e) => {
                let _ = ready_tx.send(Err(format!("创建舞台窗口失败: {e}")));
                return;
            }
        };
        let hwnd = match window.window_handle() {
            Ok(h) => match h.as_raw() {
                wry::raw_window_handle::RawWindowHandle::Win32(h) => h.hwnd.get() as isize,
                _ => {
                    let _ = ready_tx.send(Err("舞台窗口不是 Win32 窗口".into()));
                    return;
                }
            },
            Err(e) => {
                let _ = ready_tx.send(Err(format!("读取舞台窗口句柄失败: {e}")));
                return;
            }
        };
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, -20);
            let ex = (ex & !0x0004_0000 & !0x0000_0100) | 0x0000_0080 | 0x0800_0000;
            SetWindowLongPtrW(hwnd, -20, ex);
            // True borderless popup so the WebView child fills the exact window
            // rect with no invisible caption/border inset.
            SetWindowLongPtrW(hwnd, -16, 0x9600_0000);
            SetWindowPos(hwnd, 0, 0, 0, 1, 1, 0x0020 | 0x0004 | 0x0010);
            // Erase the host window with the same near-black as Folia's page
            // instead of the Win32 default white brush. Before the WebView2
            // compositor presents its first frame (and whenever the warm host
            // is re-shown) the uncovered HWND area used to flash white.
            let brush = *HOST_BRUSH.get_or_init(|| CreateSolidBrush(0x000E_0808));
            if brush != 0 {
                SetClassLongPtrW(hwnd, -10, brush);
            }
            ShowWindow(hwnd, 0);
        }
        let _ = std::fs::create_dir_all(&data_dir);
        let mut ctx = WebContext::new(Some(data_dir));
        let window_shown = Arc::new(AtomicBool::new(false));
        let page_ready_ipc = page_ready.clone();
        let window_shown_ipc = window_shown.clone();
        let frame_ready_ipc = frame_ready.clone();
        let context_lost_ipc = context_lost.clone();
        let shown_ipc = shown.clone();
        let stage_dbg = std::env::var("JIYIN_STAGE_DEBUG").ok().as_deref() == Some("1");
        let proxy = event_loop.create_proxy();
        let proxy_ipc = proxy.clone();
        let builder = WebViewBuilder::new_with_web_context(&mut ctx)
            .with_url(url)
            .with_devtools(true)
            .with_browser_accelerator_keys(false)
            .with_initialization_script(page_init_script(fps))
            .with_ipc_handler(move |req: wry::http::Request<String>| {
                let body = req.body().trim();
                if body == "jiyin-ready" {
                    page_ready_ipc.store(true, Ordering::Release);
                    // A new document (style/quality reload) starts with its
                    // JS rAF gate active. Tell the event loop so it replays
                    // the real parked/active state once the new page exists.
                    let _ = proxy_ipc.send_event(HostEvent::PageReady);
                } else if body == "jiyin-frame" {
                    frame_ready_ipc.store(true, Ordering::Release);
                } else if body == "jiyin-context-lost" {
                    context_lost_ipc.store(true, Ordering::Release);
                    return;
                } else if body == "jiyin-context-restored" {
                    context_lost_ipc.store(false, Ordering::Release);
                    return;
                } else {
                    return;
                }
                if window_shown_ipc.load(Ordering::Acquire)
                    && page_ready_ipc.load(Ordering::Acquire)
                    && frame_ready_ipc.load(Ordering::Acquire)
                {
                    shown_ipc.store(true, Ordering::Release);
                }
            })
            .with_additional_browser_args(format!("{}{}", if stage_dbg { "--remote-debugging-port=9222 " } else { "" }, "--autoplay-policy=no-user-gesture-required --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion,msEdgeTranslate,Translate,BackForwardCache,OptimizationHints,InterestFeedContentSuggestions --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows --disable-background-networking --disable-component-update --disable-domain-reliability --disable-sync --disable-component-extensions-with-background-pages --disable-client-side-phishing-detection --disable-default-apps --disable-breakpad --no-default-browser-check --metrics-recording-only --disable-extensions --disable-default-apps --disk-cache-size=33554432 --media-cache-size=4194304 --js-flags=--max-old-space-size=192 --enable-gpu-rasterization --ignore-gpu-blocklist --enable-zero-copy --enable-accelerated-2d-canvas --num-raster-threads=2"))
            .with_background_color((8, 8, 14, 255))
            .with_bounds(Rect {
                position: PhysicalPosition::new(0, 0).into(),
                size: PhysicalSize::new(1u32, 1u32).into(),
            });
        let webview = match builder.build(&window) {
            Ok(w) => w,
            Err(e) => {
                let _ = ready_tx.send(Err(format!("启动 WebView2 失败: {e}")));
                return;
            }
        };
        if ready_tx.send(Ok(Ready { hwnd, proxy: proxy.clone() })).is_err() {
            return;
        }
        if stop.load(Ordering::Acquire) {
            return;
        }
        let mut hidden = true;
        let mut page_active = false;
        let mut last_rect: Option<(i32, i32, i32, i32)> = None;
        let mut last_size: Option<(i32, i32)> = None;
        let shared_loop = shared.clone();
        let shown_loop = shown.clone();
        let stop_loop = stop.clone();
        let page_ready_loop = page_ready.clone();
        let window_shown_loop = window_shown.clone();
        let frame_ready_loop = frame_ready.clone();
        let mut event_loop = event_loop;
        // `EventLoop::run` calls process::exit when the loop ends, which would
        // kill the whole player when the stage is unmounted or switched. Use
        // run_return so only this host thread stops and WebView2 drops cleanly.
        let _exit_code = event_loop.run_return(move |event, _, control_flow| {
            *control_flow = ControlFlow::Wait;
            match event {
                Event::NewEvents(StartCause::Init) | Event::UserEvent(HostEvent::Sync) => {
                    if !apply_desired(
                        parent,
                        hwnd,
                        &webview,
                        &shared_loop,
                        &mut hidden,
                        &mut page_active,
                        &mut last_rect,
                        &mut last_size,
                        &shown_loop,
                        &window_shown_loop,
                        &page_ready_loop,
                        &frame_ready_loop,
                    ) {
                        *control_flow = ControlFlow::Exit;
                    }
                    if stop_loop.load(Ordering::Acquire) {
                        *control_flow = ControlFlow::Exit;
                    }
                    // Safety net: if Chromium's rAF heartbeat cannot fire for
                    // any reason, reveal after a bounded delay once the page
                    // itself reports ready (still never before page ready).
                    if window_shown_loop.load(Ordering::Acquire)
                        && page_ready_loop.load(Ordering::Acquire)
                        && !shown_loop.load(Ordering::Acquire)
                    {
                        let p = proxy.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(std::time::Duration::from_millis(900));
                            let _ = p.send_event(HostEvent::FrameTimeout);
                        });
                    }
                }
                Event::UserEvent(HostEvent::FrameTimeout) => {
                    if window_shown_loop.load(Ordering::Acquire)
                        && page_ready_loop.load(Ordering::Acquire)
                    {
                        shown_loop.store(true, Ordering::Release);
                    }
                }
                Event::UserEvent(HostEvent::Stop) => {
                    *control_flow = ControlFlow::Exit;
                }
                Event::UserEvent(HostEvent::SetFps(next)) => {
                    let js = format!("window.__jiyinSetFps && window.__jiyinSetFps({})", next.clamp(10, 60));
                    let _ = webview.evaluate_script(&js);
                }
                Event::UserEvent(HostEvent::SetQuality { scale, antialias }) => {
                    let aa = match antialias.as_str() {
                        "on" => "on",
                        "off" => "off",
                        _ => "auto",
                    };
                    // The reload below produces a fresh page: drop the old
                    // ready/frame/context flags so the quality guard in Rust
                    // waits for the NEW page to report, instead of trusting
                    // stale flags from the previous frame.
                    page_ready.store(false, Ordering::Release);
                    frame_ready.store(false, Ordering::Release);
                    context_lost.store(false, Ordering::Release);
                    // Keep `shown` true while Folia reloads in place at the same
                // origin: the main window stays transparent over a dark
                // WebView background instead of flashing the light stage.
                let js = format!(
                        "window.__jiyinSetQuality && window.__jiyinSetQuality({:.3}, \"{}\")",
                        scale.clamp(0.5, 2.0),
                        aa
                    );
                    let _ = webview.evaluate_script(&js);
                }
                Event::UserEvent(HostEvent::ReloadPage) => {
                    // Reload in place after a style switch needs a different
                    // community mod list. Keep `shown` true so the dark host
                    // stays revealed and never flashes white, and freeze the
                    // current rendered frame as an overlay the fresh page
                    // fades out once it has painted its first real frame.
                    page_ready.store(false, Ordering::Release);
                    frame_ready.store(false, Ordering::Release);
                    context_lost.store(false, Ordering::Release);
                    // The fresh document starts with `__jiyinActive = true`.
                    // Reset the host-side dedup bit so the next Sync re-sends
                    // the real parked/active state (otherwise a prewarmed
                    // parked host keeps its rAF loop running after a reload).
                    page_active = false;
                    let _ = webview.evaluate_script(
                        "try{if(window.__jiyinCaptureSnapshot)window.__jiyinCaptureSnapshot();}catch(e){};setTimeout(function(){window.location.reload();},60);",
                    );
                }
                Event::UserEvent(HostEvent::PageReady) => {
                    // New document finished booting: drop the dedup bit and
                    // replay the current desired active/parked state so a
                    // prewarmed parked host pauses its rAF loop again and an
                    // active host resumes it.
                    page_active = false;
                    let _ = proxy.send_event(HostEvent::Sync);
                }
                Event::UserEvent(HostEvent::SetChromeHidden(hidden)) => {
                    // Self-contained script (does not depend on any helper
                    // defined by the init script having survived a page
                    // reload): toggle a root class + inline styles on every
                    // subtitle wrapper. Class-based CSS cannot be overwritten
                    // by Framer Motion's per-frame inline updates.
                    let px = if hidden { "18px" } else { "112px" };
                    let fast = if hidden { "true" } else { "false" };
                    let js = format!(
                        r#"(function(h,p,f){{try{{var r=document.documentElement;if(h)r.classList.add('jiyin-chrome-hidden');else r.classList.remove('jiyin-chrome-hidden');r.style.setProperty('--jiyin-ui-lift',p);window.__jiyinChromeHidden=!!h;var st=document.getElementById('jiyin-chrome-css');if(!st){{st=document.createElement('style');st.id='jiyin-chrome-css';(document.head||r).appendChild(st);}}st.textContent='div.absolute.left-0.right-0.text-center.space-y-2.px-4.z-20.pointer-events-none{{margin-bottom:0 !important;opacity:1 !important;visibility:visible !important;display:block !important;transition:bottom .26s cubic-bezier(.22,.61,.36,1);}} html:not(.jiyin-chrome-hidden) div.absolute.left-0.right-0.text-center.space-y-2.px-4.z-20.pointer-events-none{{bottom:112px !important;}} html.jiyin-chrome-hidden div.absolute.left-0.right-0.text-center.space-y-2.px-4.z-20.pointer-events-none{{bottom:18px !important;}} html.jiyin-chrome-hidden div.absolute.left-0.right-0.text-center:has([data-subtitle-track]){{bottom:18px !important;opacity:1 !important;visibility:visible !important;display:block !important;}}';var ws=document.querySelectorAll('div.absolute.left-0.right-0.text-center.space-y-2.px-4.z-20.pointer-events-none');for(var j=0;j<ws.length;j++){{ws[j].style.setProperty('bottom',p,'important');ws[j].style.setProperty('opacity','1','important');ws[j].style.setProperty('visibility','visible','important');ws[j].style.setProperty('display','block','important');}}var rows=document.querySelectorAll('[data-subtitle-track]');for(var i=0;i<rows.length;i++){{var w=rows[i];while(w&&w!==document.body){{if(w.classList&&w.classList.contains('absolute')&&w.classList.contains('left-0')&&w.classList.contains('right-0'))break;w=w.parentElement;}}if(w&&w!==document.body){{w.style.setProperty('bottom',p,'important');w.style.setProperty('opacity','1','important');w.style.setProperty('visibility','visible','important');w.style.setProperty('display','block','important');}}}}if(!window.__jiyinSubtitleTimer)window.__jiyinSubtitleTimer=setInterval(function(){{if(window.__jiyinChromeHidden)window.__jiyinEnforceSubtitle&&window.__jiyinEnforceSubtitle();}},250);}}catch(e){{}}}})({}, '{}')"#,
                        fast, px
                    );
                    let _ = webview.evaluate_script(&js);
                    // Also update the page-side flag for the periodic guard.
                    let _ = webview.evaluate_script(&format!(
                        "window.__jiyinApplyChrome && window.__jiyinApplyChrome({})",
                        fast
                    ));
                }
                Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                    *control_flow = ControlFlow::Exit;
                }
                Event::WindowEvent { event: WindowEvent::Resized(size), .. } => {
                    let w = (size.width as i32).max(1);
                    let h = (size.height as i32).max(1);
                    if last_size != Some((w, h)) {
                        last_size = Some((w, h));
                        let _ = webview.set_bounds(Rect {
                            position: PhysicalPosition::new(0, 0).into(),
                            size: PhysicalSize::new(w as u32, h as u32).into(),
                        });
                    }
                }
                _ => {}
            }
        });
        shown.store(false, Ordering::Release);
    }

    pub(super) fn force_hide(hwnd: isize) {
        if hwnd != 0 && unsafe { IsWindow(hwnd) } != 0 {
            unsafe {
                let _ = ShowWindow(hwnd, 0);
            }
        }
    }

    pub(super) fn wake_or_close(proxy: Option<&EventLoopProxy<HostEvent>>, hwnd: isize, stop: bool) {
        if let Some(proxy) = proxy {
            let _ = proxy.send_event(if stop { HostEvent::Stop } else { HostEvent::Sync });
        } else if hwnd != 0 {
            unsafe {
                let _ = PostMessageW(hwnd, 0x0010, 0, 0);
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// The reload snapshot overlay must never be appended before the HTML
        /// parser has created <html>/<body>. Appending an element to the
        /// `Document` node at document-start empties the document tree and
        /// leaves Folia's fresh page unrooted (every style switch after the
        /// first went black/white).
        #[test]
        fn reload_snapshot_waits_for_a_real_element_host() {
            assert!(
                !SNAPSHOT_JS.contains("(document.documentElement || document).appendChild"),
                "must never append the snapshot overlay to the Document node"
            );
            assert!(SNAPSHOT_JS.contains("document.body || document.documentElement"));
            assert!(SNAPSHOT_JS.contains("host.nodeType !== 1"));
            assert!(SNAPSHOT_JS.contains("MutationObserver"));
            assert!(SNAPSHOT_JS.contains("attachObs.observe(document, { childList: true, subtree: true })"));
            assert!(SNAPSHOT_JS.contains("DOMContentLoaded"));
        }

        /// The frozen snapshot is static: no script/frame markup, inline
        /// handlers or javascript: URLs may survive into the sandboxed srcdoc.
        #[test]
        fn reload_snapshot_strips_executable_markup() {
            assert!(SNAPSHOT_JS.contains("script,noscript,iframe,frame,frameset,object,embed"));
            assert!(SNAPSHOT_JS.contains("name.indexOf('on') === 0"));
            assert!(SNAPSHOT_JS.contains("javascript:"));
            assert!(SNAPSHOT_JS.contains("name === 'srcdoc'"));
        }

        #[test]
        fn reload_snapshot_replaces_unreadable_canvas_with_a_placeholder() {
            assert!(SNAPSHOT_JS.contains("jiyin-snapshot-canvas-fallback"));
            assert!(SNAPSHOT_JS.contains("try { url = live[i].toDataURL('image/png'); } catch (drawErr)"));
            // A failed/oversized toDataURL must still swap out the cloned
            // <canvas> so the frozen frame does not show an empty hole.
            assert!(SNAPSHOT_JS.contains("canvasFallback(copy[i], live[i])"));
        }

        #[test]
        fn page_init_script_carries_the_snapshot_boot_guard() {
            let script = page_init_script(60);
            assert!(script.contains("jiyin_reload_snapshot_v1"));
            assert!(script.contains("MutationObserver"));
            assert!(!script.contains("(document.documentElement || document).appendChild"));
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub(super) enum HostEvent {
        Sync,
        Stop,
        SetChromeHidden(bool),
        ReloadPage,
    }
    pub(super) type HostEventProxy = ();
    pub(super) struct Ready {
        pub hwnd: isize,
    }
    pub(super) fn run(
        _parent: isize,
        _url: String,
        _data_dir: std::path::PathBuf,
        _component_dir: &Path,
        _fps: u32,
        _shared: Arc<Mutex<Desired>>,
        _shown: Arc<AtomicBool>,
        _page_ready: Arc<AtomicBool>,
        _frame_ready: Arc<AtomicBool>,
        _context_lost: Arc<AtomicBool>,
        _stop: Arc<AtomicBool>,
        ready_tx: Sender<Result<Ready, String>>,
    ) {
        let _ = ready_tx.send(Err("当前平台不支持嵌入式 WebView2 舞台".into()));
    }
}

pub struct EmbeddedHost {
    shared: Arc<Mutex<Desired>>,
    ready: Option<Receiver<Result<imp::Ready, String>>>,
    hwnd: isize,
    proxy: Option<imp::HostEventProxy>,
    shown: Arc<AtomicBool>,
    page_ready: Arc<AtomicBool>,
    frame_ready: Arc<AtomicBool>,
    context_lost: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    done: Option<Receiver<()>>,
    join: Option<JoinHandle<()>>,
    stop: Arc<AtomicBool>,
    last: DesiredKey,
    error: Option<String>,
    sync_sent: bool,
    fps: u32,
    chrome_hidden: Option<bool>,
}

#[derive(Clone, Copy, PartialEq)]
struct DesiredKey {
    visible: bool,
    parked: bool,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    scale: i32,
    fill_client: bool,
}

impl EmbeddedHost {
    pub fn spawn(
        parent: isize,
        url: String,
        data_dir: std::path::PathBuf,
        component_dir: &Path,
        fps: u32,
    ) -> Result<Self, String> {
        if parent == 0 {
            return Err("主窗口句柄不可用".into());
        }
        let fps = fps.clamp(10, 60);
        let shared = Arc::new(Mutex::new(Desired::default()));
        let shown = Arc::new(AtomicBool::new(false));
        let page_ready = Arc::new(AtomicBool::new(false));
        let frame_ready = Arc::new(AtomicBool::new(false));
        let context_lost = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicBool::new(true));
        let stop = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let shared_thread = shared.clone();
        let shown_thread = shown.clone();
        let page_thread = page_ready.clone();
        let frame_thread = frame_ready.clone();
        let lost_thread = context_lost.clone();
        let stop_thread = stop.clone();
        let alive_thread = alive.clone();
        let component = component_dir.to_path_buf();
        let join = std::thread::Builder::new()
            .name("jiyin-folia-host".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                let ready_err = ready_tx.clone();
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    imp::run(
                        parent,
                        url,
                        data_dir,
                        &component,
                        fps,
                        shared_thread,
                        shown_thread,
                        page_thread,
                        frame_thread,
                        lost_thread,
                        stop_thread,
                        ready_tx,
                    );
                }));
                if result.is_err() {
                    let _ = ready_err.send(Err("Folia 舞台宿主线程异常退出".into()));
                }
                alive_thread.store(false, Ordering::Release);
                let _ = done_tx.send(());
            })
            .map_err(|e| format!("启动嵌入式舞台线程失败: {e}"))?;
        Ok(Self {
            shared,
            ready: Some(ready_rx),
            hwnd: 0,
            proxy: None,
            shown,
            page_ready,
            frame_ready,
            context_lost,
            alive,
            done: Some(done_rx),
            join: Some(join),
            stop,
            last: DesiredKey { visible: false, parked: false, x: 0, y: 0, w: 0, h: 0, scale: 100, fill_client: false },
            error: None,
            sync_sent: false,
            fps,
            chrome_hidden: None,
        })
    }

    fn poll_ready(&mut self) -> bool {
        let mut newly_ready = false;
        if let Some(rx) = self.ready.as_ref() {
            match rx.try_recv() {
                Ok(Ok(ready)) => {
                    self.hwnd = ready.hwnd;
                    #[cfg(windows)]
                    {
                        self.proxy = Some(ready.proxy);
                    }
                    #[cfg(not(windows))]
                    {
                        let _ = ready.hwnd;
                    }
                    self.ready = None;
                    newly_ready = true;
                    if let Some(proxy) = self.proxy.as_ref() {
                        let _ = proxy.send_event(imp::HostEvent::Sync);
                    }
                }
                Ok(Err(err)) => {
                    self.error = Some(err);
                    self.ready = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    if self.alive.load(Ordering::Acquire) {
                        self.error = Some("Folia 舞台宿主未能启动".into());
                    } else if self.error.is_none() {
                        self.error = Some("Folia 舞台宿主已退出".into());
                    }
                    self.ready = None;
                }
            }
        }
        newly_ready
    }

    pub fn hwnd(&mut self) -> isize {
        self.poll_ready();
        self.hwnd
    }

    pub fn is_alive(&mut self) -> bool {
        self.poll_ready();
        if !self.alive.load(Ordering::Acquire) && self.error.is_none() {
            self.error = Some("Folia 舞台宿主已退出".into());
        }
        self.alive.load(Ordering::Acquire) && self.error.is_none()
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn shown(&self) -> bool {
        self.alive.load(Ordering::Acquire) && self.shown.load(Ordering::Acquire)
    }

    /// The page has finished booting and reported its ready marker after the
    /// most recent reload.
    pub fn page_ready(&self) -> bool {
        self.alive.load(Ordering::Acquire) && self.page_ready.load(Ordering::Acquire)
    }

    /// The page has delivered a real paint heartbeat after the most recent
    /// reload.
    pub fn frame_ready(&self) -> bool {
        self.alive.load(Ordering::Acquire) && self.frame_ready.load(Ordering::Acquire)
    }

    /// The running page reported a WebGL/WebGPU context loss.
    pub fn context_lost(&self) -> bool {
        self.alive.load(Ordering::Acquire) && self.context_lost.load(Ordering::Acquire)
    }

    /// Reloads the embedded page in place.
    pub fn reload_page(&mut self) {
        // A style reload also produces a fresh page: clear stale ready/lost
        // bits so the quality guard never mistakes the old page's state for
        // the reloaded one (e.g. a leftover context_lost forcing a downgrade).
        self.page_ready.store(false, Ordering::Release);
        self.frame_ready.store(false, Ordering::Release);
        self.context_lost.store(false, Ordering::Release);
        #[cfg(windows)]
        if let Some(proxy) = self.proxy.as_ref() {
            let _ = proxy.send_event(imp::HostEvent::ReloadPage);
        }
    }

    /// Updates the browser-side requestAnimationFrame ceiling live.
    pub fn set_fps(&mut self, fps: u32) {
        let fps = fps.clamp(10, 60);
        if fps == self.fps {
            return;
        }
        self.fps = fps;
        #[cfg(windows)]
        if let Some(proxy) = self.proxy.as_ref() {
            let _ = proxy.send_event(imp::HostEvent::SetFps(fps));
        }
    }

    /// Tells Folia whether Jiyin's native chrome is currently hidden so the
    /// bottom subtitle/translation rows can sit at the very bottom when the UI
    /// is away, and lift above the playback bar whenever the UI is shown.
    pub fn set_chrome_hidden(&mut self, hidden: bool) {
        #[cfg(windows)]
        {
            // Important: do not record the state before the event loop proxy
            // exists, otherwise the one-time initial call would be "cached"
            // and never actually sent once the page is alive.
            let Some(proxy) = self.proxy.as_ref() else { return; };
            if self.chrome_hidden == Some(hidden) {
                return;
            }
            self.chrome_hidden = Some(hidden);
            let _ = proxy.send_event(imp::HostEvent::SetChromeHidden(hidden));
        }
        #[cfg(not(windows))]
        let _ = hidden;
    }

    /// Applies a new Folia lyric render scale / antialias level. Folia reads
    /// these once when its store boots, so the page reloads in place under
    /// the opaque main window; `shown` clears until it reports ready again.
    pub fn set_quality(&mut self, scale: f32, antialias: &str) {
        // Reset synchronously before queueing the host event: the ticker calls
        // check_quality right after sync_quality, so fresh flags are required
        // or the old page's ready/frame bits would falsely commit the new
        // (possibly bad) quality before the reload even starts.
        self.page_ready.store(false, Ordering::Release);
        self.frame_ready.store(false, Ordering::Release);
        self.context_lost.store(false, Ordering::Release);
        #[cfg(windows)]
        if let Some(proxy) = self.proxy.as_ref() {
            let _ = proxy.send_event(imp::HostEvent::SetQuality {
                scale,
                antialias: antialias.to_string(),
            });
        }
        #[cfg(not(windows))]
        let _ = (scale, antialias);
    }

    pub fn set_rect(&mut self, rect: Option<(f32, f32, f32, f32)>, scale: f32) {
        self.apply_rect(rect, scale, false, false);
    }

    /// Warm-park variant of `set_rect`: keep the host window visible with
    /// its last painted frame at `rect` (behind the opaque main window), but
    /// pause its page animation loop. Zero GPU work, instant resume.
    pub fn set_warm_rect(&mut self, rect: Option<(f32, f32, f32, f32)>, scale: f32) {
        self.apply_rect(rect, scale, true, false);
    }

    /// Main-page prewarm: keep the painted host parked behind the opaque main
    /// window filling its whole client area (no measured stage viewport yet).
    pub fn set_warm_full(&mut self, scale: f32) {
        self.apply_rect(Some((0.0, 0.0, 1.0, 1.0)), scale, true, true);
    }

    fn apply_rect(&mut self, rect: Option<(f32, f32, f32, f32)>, scale: f32, parked: bool, fill_client: bool) {
        self.poll_ready();
        let (x, y, w, h) = rect.unwrap_or((0.0, 0.0, 0.0, 0.0));
        let scale = scale.clamp(0.25, 4.0);
        let visible = fill_client || (rect.is_some() && w > 1.0 && h > 1.0);
        let key = DesiredKey {
            visible,
            parked: visible && parked,
            x: (x.max(0.0) * 100.0) as i32,
            y: (y.max(0.0) * 100.0) as i32,
            w: (w.max(0.0) * 100.0) as i32,
            h: (h.max(0.0) * 100.0) as i32,
            scale: (scale * 1000.0) as i32,
            fill_client,
        };
        if key == self.last {
            // After the thread announces itself, make sure it receives the
            // current desired rectangle even when it did not change meanwhile.
            if self.hwnd != 0 && !self.sync_sent {
                self.sync_sent = true;
                #[cfg(windows)]
                if let Some(proxy) = self.proxy.as_ref() {
                    let _ = proxy.send_event(imp::HostEvent::Sync);
                }
            }
            return;
        }
        self.last = key;
        {
            let mut guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            *guard = Desired {
                visible: key.visible,
                parked: key.parked,
                x: x.max(0.0),
                y: y.max(0.0),
                w: w.max(0.0),
                h: h.max(0.0),
                scale,
                fill_client,
            };
        }
        self.sync_sent = true;
        #[cfg(windows)]
        if let Some(proxy) = self.proxy.as_ref() {
            let _ = proxy.send_event(imp::HostEvent::Sync);
        }
        #[cfg(not(windows))]
        let _ = &self.proxy;
    }

    /// Tears the host down without blocking the UI thread. WebView2 controller
    /// destruction can take hundreds of milliseconds; waiting for it froze
    /// every stage/lyrics/light switch. The host window is hidden at once and
    /// the browser teardown + thread join finish on a detached reaper thread.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        {
            let mut guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            guard.visible = false;
            guard.parked = false;
        }
        #[cfg(windows)]
        {
            imp::force_hide(self.hwnd);
            imp::wake_or_close(self.proxy.as_ref(), self.hwnd, true);
        }
        let done = self.done.take();
        if let Some(join) = self.join.take() {
            let _ = std::thread::Builder::new()
                .name("jiyin-folia-reap".into())
                .spawn(move || {
                    if let Some(done) = done {
                        let _ = done.recv_timeout(Duration::from_millis(4000));
                    }
                    let _ = join.join();
                });
        }
        self.hwnd = 0;
        self.proxy = None;
        self.shown.store(false, Ordering::Release);
    }
}

impl Drop for EmbeddedHost {
    fn drop(&mut self) {
        self.stop();
    }
}

