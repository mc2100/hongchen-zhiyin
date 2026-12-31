//! The app's window: MyGo Music's main view on GPUI Kit.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gpui_kit::*;

/// Counts what the process holds on the heap, only when asked to
/// (`JIYIN_MEM=1`), so a memory report is a measurement and not a guess.
/// Copies straight to the system allocator otherwise: one relaxed load.
struct TrackedAllocator;

static TRACK_HEAP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LIVE_BYTES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static PEAK_BYTES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn note_alloc(size: usize) {
    use std::sync::atomic::Ordering;
    let live = LIVE_BYTES.fetch_add(size, Ordering::Relaxed) + size;
    if live > PEAK_BYTES.load(Ordering::Relaxed) {
        PEAK_BYTES.fetch_max(live, Ordering::Relaxed);
    }
}

unsafe impl std::alloc::GlobalAlloc for TrackedAllocator {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        let pointer = unsafe { std::alloc::System.alloc(layout) };
        if !pointer.is_null() && TRACK_HEAP.load(std::sync::atomic::Ordering::Relaxed) {
            note_alloc(layout.size());
        }
        pointer
    }
    unsafe fn alloc_zeroed(&self, layout: std::alloc::Layout) -> *mut u8 {
        let pointer = unsafe { std::alloc::System.alloc_zeroed(layout) };
        if !pointer.is_null() && TRACK_HEAP.load(std::sync::atomic::Ordering::Relaxed) {
            note_alloc(layout.size());
        }
        pointer
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: std::alloc::Layout) {
        unsafe { std::alloc::System.dealloc(pointer, layout) };
        if TRACK_HEAP.load(std::sync::atomic::Ordering::Relaxed) {
            LIVE_BYTES.fetch_sub(layout.size(), std::sync::atomic::Ordering::Relaxed);
        }
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: std::alloc::Layout, new_size: usize) -> *mut u8 {
        use std::sync::atomic::Ordering;
        let out = unsafe { std::alloc::System.realloc(pointer, layout, new_size) };
        if !out.is_null() && TRACK_HEAP.load(Ordering::Relaxed) {
            if new_size >= layout.size() {
                note_alloc(new_size - layout.size());
            } else {
                LIVE_BYTES.fetch_sub(layout.size() - new_size, Ordering::Relaxed);
            }
        }
        out
    }
}

#[global_allocator]
static ALLOCATOR: TrackedAllocator = TrackedAllocator;

fn main() {
    if std::env::var_os("JIYIN_MEM").is_some() {
        TRACK_HEAP.store(true, std::sync::atomic::Ordering::Relaxed);
        std::thread::Builder::new()
            .name("jiyin-mem-report".into())
            .spawn(|| loop {
                std::thread::sleep(std::time::Duration::from_secs(3));
                use std::sync::atomic::Ordering;
                eprintln!(
                    "[mem] heap live={:.1}MB peak={:.1}MB",
                    LIVE_BYTES.load(Ordering::Relaxed) as f64 / (1024.0 * 1024.0),
                    PEAK_BYTES.load(Ordering::Relaxed) as f64 / (1024.0 * 1024.0)
                );
            })
            .ok();
    }
    let boot = std::time::Instant::now();
    macro_rules! mark {
        ($label:expr) => {
            eprintln!("[boot] {:>5}ms {}", boot.elapsed().as_millis(), $label)
        };
    }
    mark!("enter");
    // A plugin asks to open a page in the listener's browser through the same
    // shell the app itself would.
    jiyin_plugin::set_open_url(|url| jiyin_platform::open_url(&url));
    let data_dir = jiyin_platform::data_dir();
    // `<app> mcp`: an agent's bridge to the running app, speaking MCP on
    // stdin and stdout, before anything touches the window or the single
    // instance lock.
    if std::env::args().skip(1).any(|arg| arg == "mcp") {
        std::process::exit(jiyin_ui::agents::run_bridge(&data_dir));
    }
    let initial_link = jiyin_platform::link_from_args();
    // Another copy already runs: this one leaves before touching anything,
    // handing over the link it was started with, if it has one.
    let Some(_instance) = jiyin_platform::single_instance() else {
        if let Some(link) = initial_link {
            jiyin_platform::forward_link(&link);
        }
        return;
    };
    // An update downloaded in the background takes effect as the app opens,
    // as automatic downloads do: its installer runs in its place.
    if let Some(installer) = jiyin_ui::take_pending_update(&data_dir.join("updates")) {
        let _ = jiyin_platform::open_path(&installer);
        return;
    }
    // The app's links are declared with the desktop, and taken from the
    // arguments and any copy started after this one, as `mygo.App` does with
    // its scheme.
    jiyin_platform::register_url_scheme(jiyin_platform::LINK_SCHEME);
    mark!("scheme registered");
    let (link_tx, link_rx) = std::sync::mpsc::channel();
    if let Some(link) = initial_link {
        let _ = link_tx.send(link);
    }
    let _links = jiyin_platform::receive_links(move |link| {
        let _ = link_tx.send(link);
    });
    let app = jiyin_app::App::load(data_dir.join("plugins"), data_dir.clone());
    mark!("app loaded");
    let sources = app.sources.clone();
    let player = app.player.clone();
    // Coding agents reach the app on a loopback port, as `startAgents` in
    // `agents.go` opens it; their window calls arrive on the ticker.
    let (agent_tx, agent_rx) = std::sync::mpsc::channel();
    let agents = jiyin_ui::agents::start(
        player.clone(),
        sources.clone(),
        data_dir.clone(),
        agent_tx,
    );
    let agent_rx = std::sync::Mutex::new(Some(agent_rx));
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            // Where playback is goes with the app as it quits.
            let quit_player = player.clone();
            let quit_path = data_dir.join("session.json");
            std::mem::forget(cx.on_app_quit(move |_| {
                jiyin_ui::save_session(&quit_player, &quit_path);
                async {}
            }));
            // The window has no title bar of the desktop's: the page draws
            // the window's buttons along its top, within the interface, as
            // MyGo does.
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(
                    None,
                    size(px(1180.), px(780.)),
                    cx,
                )),
                window_min_size: Some(size(px(880.), px(580.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("红尘之音".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                app_owns_titlebar_drag: true,
                // The main window is created in transparent composition from
                // the start: switching DWM appearance at runtime cleared the
                // GPUI surface to white for several frames when the heavy
                // stage was revealed. Normal pages paint their own opaque
                // theme background over it; only the stage viewport leaves
                // the root unpainted so the WebView2 host shows through.
                window_background: WindowBackgroundAppearance::Transparent,
                ..WindowOptions::default()
            };
            let opened = gpui_kit::open_window(options, cx, {
                let sources = sources.clone();
                let player = player.clone();
                let data_dir = data_dir.clone();
                let agents = agents.clone();
                let agent_rx = agent_rx.lock().ok().and_then(|mut rx| rx.take());
                move |window, cx| {
                    let handle = window_handle(window);
                    // The window shows the app's own icon, which the
                    // executable carries.
                    if let Some(handle) = handle {
                        jiyin_platform::set_window_icon(handle);
                        // Keep the main window undecorated for its whole life:
                        // entering the heavy stage then never swaps WS_CAPTION/
                        // WS_THICKFRAME for WS_POPUP, so the client rect cannot
                        // jump or flash. Custom resize hit-testing and global
                        // rounded corners are handled by the platform layer.
                        jiyin_platform::watch_stage_window(handle);
                        jiyin_platform::set_stage_borderless(handle, true);
                    }
                    mark!("window closure");
                    let view = cx.new(|cx| {
                        jiyin_ui::AppView::new(
                            sources.clone(),
                            player.clone(),
                            data_dir.clone(),
                            jiyin_platform::system_language(),
                            agents,
                            agent_rx,
                            window,
                            cx,
                        )
                    });
                    mark!("view created");
                    // Restore the desktop floating lyrics if it was left on.
                    view.update(cx, |view, cx| jiyin_ui::startup_floating(view, cx));
                    #[cfg(debug_assertions)]
                    if std::env::var_os("JIYIN_OPEN_SETTINGS").is_some() {
                        view.update(cx, |view, cx| view.open_settings(cx));
                    }
                    // The system's Now Playing shows what plays, and its
                    // buttons drive the player. Where the desktop gives the
                    // app no card, the keyboard's own keys drive it instead.
                    let card = handle.and_then(|handle| {
                        jiyin_platform::NowPlaying::new(handle, {
                            let player = player.clone();
                            move |key| match key {
                                jiyin_platform::MediaKey::PlayPause => player.toggle_play(),
                                jiyin_platform::MediaKey::Next => player.next(),
                                jiyin_platform::MediaKey::Previous => player.prev(),
                            }
                        })
                    });
                    match card {
                        Some(mut card) => {
                            let player = player.clone();
                            // Follows what plays from off the UI thread, twice
                            // a second.
                            std::thread::Builder::new()
                                .name("jiyin-now-playing".into())
                                .spawn(move || loop {
                                    std::thread::sleep(std::time::Duration::from_millis(500));
                                    let snapshot = player.snapshot();
                                    let track = snapshot.track.as_ref();
                                    card.show(&jiyin_platform::NowPlayingInfo {
                                        active: track.is_some(),
                                        title: track.map(|t| t.name.clone()).unwrap_or_default(),
                                        artist: track
                                            .map(|t| t.artist_names())
                                            .unwrap_or_default(),
                                        album: track
                                            .map(|t| t.album.name.clone())
                                            .unwrap_or_default(),
                                        playing: snapshot.playing,
                                        position: snapshot.position,
                                        duration: snapshot.duration,
                                    });
                                })
                                .ok();
                        }
                        None => {
                            // Held for the app's life, which is the process's.
                            let player = player.clone();
                            std::mem::forget(jiyin_platform::media_keys(move |key| match key {
                                jiyin_platform::MediaKey::PlayPause => player.toggle_play(),
                                jiyin_platform::MediaKey::Next => player.next(),
                                jiyin_platform::MediaKey::Previous => player.prev(),
                            }));
                        }
                    }
                    // The tray keeps the app within reach: closing the window
                    // puts it away, and the icon brings it back.
                    if let Some(handle) = handle {
                        let (tray_tx, tray_rx) = std::sync::mpsc::channel();
                        let labels =
                            jiyin_ui::tray_labels(&data_dir, jiyin_platform::system_language());
                        if let Some(tray) =
                            jiyin_platform::tray_with_labels(
                                move |event| {
                                    let _ = tray_tx.send(event);
                                },
                                labels,
                            )
                        {
                            jiyin_platform::hide_on_close(handle);
                            let player = player.clone();
                            let view = view.downgrade();
                            cx.spawn(async move |cx| {
                                // Held for the app's life, which is this task's.
                                let _tray = tray;
                                loop {
                                    cx.background_executor()
                                        .timer(std::time::Duration::from_millis(150))
                                        .await;
                                    while let Ok(event) = tray_rx.try_recv() {
                                        match event {
                                            jiyin_platform::TrayEvent::Open => {
                                                jiyin_platform::show_window(handle)
                                            }
                                            jiyin_platform::TrayEvent::PlayPause => {
                                                player.toggle_play()
                                            }
                                            jiyin_platform::TrayEvent::Next => player.next(),
                                            jiyin_platform::TrayEvent::Previous => player.prev(),
                                            jiyin_platform::TrayEvent::Like => {
                                                let _ = view.update(cx, |view, cx| {
                                                    view.like_current(cx)
                                                });
                                            }
                                            jiyin_platform::TrayEvent::Settings => {
                                                let _ = view.update(cx, |view, cx| {
                                                    view.open_settings(cx)
                                                });
                                            }
                                            jiyin_platform::TrayEvent::ToggleFloating => {
                                                let _ = view.update(cx, |view, cx| {
                                                    view.toggle_floating_enabled(cx)
                                                });
                                            }
                                            jiyin_platform::TrayEvent::CheckUpdates => {
                                                jiyin_platform::show_window(handle);
                                                let _ = view.update(cx, |view, cx| {
                                                    view.check_updates(true, cx)
                                                });
                                            }
                                            jiyin_platform::TrayEvent::Quit => {
                                                cx.update(|app| app.quit());
                                                return;
                                            }
                                        }
                                    }
                                }
                            })
                            .detach();
                        }
                    }
                    // Links handed to the running app open the Plugins page
                    // with the repository asked about, bringing the window
                    // forward as `showMain` and `openLink` do.
                    let link_view = view.downgrade();
                    cx.spawn(async move |cx| loop {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(150))
                            .await;
                        while let Ok(link) = link_rx.try_recv() {
                            if let Some(handle) = handle {
                                jiyin_platform::show_window(handle);
                            }
                            let _ = link_view.update_in(cx, |view, window, cx| {
                                view.open_link(&link, window, cx)
                            });
                        }
                    })
                    .detach();
                    mark!("closures set up");
                    view
                }
            });
            cx.spawn(async move |_| {
                if let Err(error) = opened.await {
                    eprintln!("Failed to open the window: {error:?}");
                }
            })
            .detach();
        });
}

/// The window's handle as the desktop knows it, for the system's Now Playing.
#[cfg(windows)]
fn window_handle(window: &gpui_kit::Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    // `Window` has a handle of the app's own, so the desktop's is asked for
    // by its trait.
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

#[cfg(not(windows))]
fn window_handle(_window: &gpui_kit::Window) -> Option<isize> {
    None
}
