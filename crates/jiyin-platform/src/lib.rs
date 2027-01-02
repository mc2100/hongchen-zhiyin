//! The desktop behind the app, mirrored from MyGo Music's platform glue.
//!
//! One copy of the app at a time is real now, and so is handing what the
//! listener asks for to the system: a page to their browser, a file or folder
//! to what opens it, and a file to its folder. The system's Now Playing shows
//! what plays, with its buttons coming back as media keys; where it cannot be
//! had, the keyboard's own keys stand in. The tray fills in with the rest of
//! M5.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// The one running copy of the app, held for as long as it runs: letting
/// the guard go frees the name for the next copy.
pub struct SingleInstance {
    #[cfg(windows)]
    handle: isize,
    #[cfg(not(windows))]
    _lock: Option<std::fs::File>,
}

/// Asks to be the one copy of the app. `None` when another copy already
/// runs, so this one leaves without touching anything else.
pub fn single_instance() -> Option<SingleInstance> {
    #[cfg(windows)]
    {
        // QA-only override: lets an automated test run a second isolated
        // instance beside the user's running player. Unset in normal use.
        let mutex_name = std::env::var("JIYIN_INSTANCE_NAME")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Local\\jiyin-single-instance".to_string());
        let name: Vec<u16> = mutex_name
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // The error before the call says nothing about what it finds.
        unsafe { mutex::SetLastError(0) };
        let handle = unsafe { mutex::CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if handle == 0 {
            // The name could not be asked for: run, rather than not at all.
            return Some(SingleInstance { handle: 0 });
        }
        if unsafe { mutex::GetLastError() } == mutex::ERROR_ALREADY_EXISTS {
            unsafe { mutex::CloseHandle(handle) };
            return None;
        }
        Some(SingleInstance { handle })
    }

    #[cfg(not(windows))]
    {
        use std::fs::OpenOptions;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(std::env::temp_dir().join("jiyin-single-instance.lock"))
            .ok();
        if let Some(file) = &lock {
            if file.try_lock().is_err() {
                return None;
            }
        }
        // Without a file to hold, the app still runs.
        Some(SingleInstance { _lock: lock })
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.handle != 0 {
            unsafe { mutex::CloseHandle(self.handle) };
        }
    }
}

#[cfg(windows)]
mod mutex {
    use std::ffi::c_void;

    /// The error that says the name was already asked for.
    pub const ERROR_ALREADY_EXISTS: u32 = 183;

    #[link(name = "kernel32")]
    extern "system" {
        pub fn CreateMutexW(
            attributes: *const c_void,
            initial_owner: i32,
            name: *const u16,
        ) -> isize;
        pub fn CloseHandle(handle: isize) -> i32;
        pub fn GetLastError() -> u32;
        pub fn SetLastError(error: u32);
    }
}

/// The scheme of the app's links, as `linkScheme` in `plugin_install.go` is
/// `mygo-music`, declared with the desktop when the app starts.
pub const LINK_SCHEME: &str = "mygo-music";

/// The link this copy of the app was started with, if any: the desktop hands
/// a link over as an argument on the command line, as `mygo.App.OnOpenURL`
/// takes it.
pub fn link_from_args() -> Option<String> {
    link_in_args(std::env::args().skip(1))
}

fn link_in_args(args: impl Iterator<Item = String>) -> Option<String> {
    let prefix = format!("{LINK_SCHEME}:");
    args.into_iter().find(|arg| {
        arg.get(..prefix.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(&prefix))
    })
}

/// Declares the app's link scheme with the desktop, so a `mygo-music://`
/// link opens the app, as `RegisterURLScheme` does for the development app.
pub fn register_url_scheme(scheme: &str) {
    #[cfg(windows)]
    {
        if let Err(error) = register_url_scheme_impl(scheme) {
            eprintln!("registering {scheme} links: {error}");
        }
    }
    #[cfg(not(windows))]
    let _ = scheme;
}

#[cfg(windows)]
fn register_url_scheme_impl(scheme: &str) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE,
        REG_OPTION_NON_VOLATILE, REG_SZ,
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }
    fn set_default(key: HKEY, text: &str) -> Result<(), String> {
        // The value with no name is the key's own.
        let data: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        let bytes =
            unsafe { std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2) };
        let result = unsafe { RegSetValueExW(key, PCWSTR::null(), None, REG_SZ, Some(bytes)) };
        if result != ERROR_SUCCESS {
            return Err(format!("setting a value failed ({result:?})"));
        }
        Ok(())
    }

    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let command = format!("\"{}\" \"%1\"", exe.display());
    let keys = [
        (
            format!("Software\\Classes\\{scheme}"),
            format!("URL:{scheme}"),
        ),
        (
            format!("Software\\Classes\\{scheme}\\URL Protocol"),
            String::new(),
        ),
        (
            format!("Software\\Classes\\{scheme}\\shell\\open\\command"),
            command,
        ),
    ];
    for (path, value) in keys {
        let path = wide(&path);
        let mut key = HKEY::default();
        let result = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(path.as_ptr()),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut key,
                None,
            )
        };
        if result != ERROR_SUCCESS {
            return Err(format!("opening {scheme}'s key failed ({result:?})"));
        }
        let set = set_default(key, &value);
        let _ = unsafe { RegCloseKey(key) };
        set?;
    }
    Ok(())
}

/// A copy of the app already running, listening for links another copy or the
/// desktop hands over, as `OnOpenURL` and `OnSecondInstance` in `app.go` do.
pub struct LinkListener {
    #[cfg(windows)]
    window: isize,
    #[cfg(windows)]
    thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(windows)]
impl Drop for LinkListener {
    fn drop(&mut self) {
        if self.window != 0 {
            unsafe { links::PostMessageW(self.window, links::WM_CLOSE, 0, 0) };
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Listens for links another copy of the app hands over, calling `handler` from
/// its own thread. None where the desktop has no way to pass one.
pub fn receive_links(handler: impl Fn(String) + Send + 'static) -> Option<LinkListener> {
    #[cfg(windows)]
    {
        return links::listen(Box::new(handler));
    }
    #[cfg(not(windows))]
    {
        let _ = handler;
        None
    }
}

/// Hands `raw` to the copy of the app already running, if it listens: what a
/// second copy started with a link does before it leaves. Answers whether it
/// was taken.
pub fn forward_link(raw: &str) -> bool {
    #[cfg(windows)]
    {
        return links::send(raw);
    }
    #[cfg(not(windows))]
    {
        let _ = raw;
        false
    }
}

#[cfg(windows)]
mod links {
    use super::LinkListener;
    use std::cell::RefCell;
    use std::ffi::c_void;

    pub(super) const WM_CLOSE: u32 = 0x0010;
    const WM_DESTROY: u32 = 0x0002;
    const WM_COPYDATA: u32 = 0x004A;
    /// What the copy data says it carries, so nothing else is taken for a link.
    const COPYDATA_MAGIC: usize = 0x4A4C_4E4B;
    const WINDOW_CLASS: &str = "jiyin-link-window";

    #[repr(C)]
    struct CopyDataStruct {
        magic: usize,
        size: u32,
        data: *const c_void,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Msg {
        window: isize,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        point: Point,
    }

    #[repr(C)]
    struct WndClassW {
        style: u32,
        class_proc: Option<unsafe extern "system" fn(isize, u32, usize, isize) -> isize>,
        class_extra: i32,
        window_extra: i32,
        instance: isize,
        icon: isize,
        cursor: isize,
        background: isize,
        menu_name: *const u16,
        class_name: *const u16,
    }

    extern "system" {
        fn RegisterClassW(class: *const WndClassW) -> u16;
        fn CreateWindowExW(
            ex_style: u32,
            class_name: *const u16,
            title: *const u16,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: isize,
            menu: isize,
            instance: isize,
            parameter: *const c_void,
        ) -> isize;
        fn DefWindowProcW(window: isize, message: u32, w_param: usize, l_param: isize) -> isize;
        fn DestroyWindow(window: isize) -> i32;
        fn PostQuitMessage(code: i32);
        pub(super) fn PostMessageW(
            window: isize,
            message: u32,
            w_param: usize,
            l_param: isize,
        ) -> i32;
        fn GetMessageW(message: *mut Msg, window: isize, first: u32, last: u32) -> i32;
        fn TranslateMessage(message: *const Msg) -> i32;
        fn DispatchMessageW(message: *const Msg) -> isize;
        fn FindWindowW(class_name: *const u16, window_name: *const u16) -> isize;
        fn SendMessageW(window: isize, message: u32, w_param: usize, l_param: isize) -> isize;
        fn GetModuleHandleW(name: *const u16) -> isize;
    }

    thread_local! {
        /// What to give each link to, set on the listener's thread.
        static HANDLER: RefCell<Option<Box<dyn Fn(String)>>> = const { RefCell::new(None) };
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    pub(super) fn listen(handler: Box<dyn Fn(String) + Send>) -> Option<LinkListener> {
        let (ready, built) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("jiyin-links".into())
            .spawn(move || {
                let handler: Box<dyn Fn(String)> = handler;
                HANDLER.with(|slot| *slot.borrow_mut() = Some(handler));
                let class_name = wide(WINDOW_CLASS);
                let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
                let class = WndClassW {
                    style: 0,
                    class_proc: Some(window_proc),
                    class_extra: 0,
                    window_extra: 0,
                    instance,
                    icon: 0,
                    cursor: 0,
                    background: 0,
                    menu_name: std::ptr::null(),
                    class_name: class_name.as_ptr(),
                };
                // A class already left behind by a listener ending is still ours.
                unsafe { RegisterClassW(&class) };
                let window = unsafe {
                    CreateWindowExW(
                        0,
                        class_name.as_ptr(),
                        wide("jiyin").as_ptr(),
                        0,
                        0,
                        0,
                        0,
                        0,
                        // A window never shown, only found to be handed a link.
                        0,
                        0,
                        instance,
                        std::ptr::null(),
                    )
                };
                if window == 0 {
                    let _ = ready.send(0);
                    return;
                }
                let _ = ready.send(window);
                let mut message = Msg::default();
                while unsafe { GetMessageW(&mut message, 0, 0, 0) } > 0 {
                    unsafe {
                        TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
            })
            .ok()?;
        let window = built.recv().unwrap_or(0);
        if window != 0 {
            Some(LinkListener {
                window,
                thread: Some(thread),
            })
        } else {
            let _ = thread.join();
            None
        }
    }

    pub(super) fn send(raw: &str) -> bool {
        if raw.is_empty() {
            return false;
        }
        let class_name = wide(WINDOW_CLASS);
        // The running copy may be a moment away from listening.
        let mut window = 0;
        for _ in 0..20 {
            window = unsafe { FindWindowW(class_name.as_ptr(), std::ptr::null()) };
            if window != 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        if window == 0 {
            return false;
        }
        let bytes = raw.as_bytes();
        let copy = CopyDataStruct {
            magic: COPYDATA_MAGIC,
            size: bytes.len() as u32,
            data: bytes.as_ptr() as *const c_void,
        };
        let result = unsafe {
            SendMessageW(
                window,
                WM_COPYDATA,
                0,
                &copy as *const CopyDataStruct as isize,
            )
        };
        result != 0
    }

    unsafe extern "system" fn window_proc(
        window: isize,
        message: u32,
        _w_param: usize,
        l_param: isize,
    ) -> isize {
        match message {
            WM_COPYDATA => {
                if l_param != 0 {
                    let copy = unsafe { &*(l_param as *const CopyDataStruct) };
                    if copy.magic == COPYDATA_MAGIC && !copy.data.is_null() && copy.size > 0 {
                        let bytes = unsafe {
                            std::slice::from_raw_parts(copy.data as *const u8, copy.size as usize)
                        };
                        let text = String::from_utf8_lossy(bytes).into_owned();
                        HANDLER.with(|slot| {
                            if let Some(handler) = slot.borrow().as_ref() {
                                handler(text);
                            }
                        });
                        return 1;
                    }
                }
                0
            }
            WM_CLOSE => {
                unsafe { DestroyWindow(window) };
                0
            }
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => unsafe { DefWindowProcW(window, message, _w_param, l_param) },
        }
    }
}

/// The app's data folder, such as `%APPDATA%\jiyin`.
pub fn data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("JIYIN_DATA_DIR") {
        return PathBuf::from(dir);
    }
    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("jiyin");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("jiyin");
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(data) = std::env::var("XDG_DATA_HOME") {
            return PathBuf::from(data).join("jiyin");
        }
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(".local").join("share").join("jiyin");
        }
    }
    PathBuf::from("jiyin-data")
}

/// Gives the process's unused working-set pages back to Windows, as when the
/// window is minimized and only playback stays in memory. A hint: Windows may
/// fault pages back in on demand.
#[cfg(windows)]
fn compact_process_heap() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetProcessHeap() -> *mut std::ffi::c_void;
        fn HeapCompact(heap: *mut std::ffi::c_void, flags: u32) -> usize;
    }
    unsafe {
        let _ = HeapCompact(GetProcessHeap(), 0);
    }
}

/// Coalesces the process heap's free blocks and releases their backing pages
/// to Windows, without paging out anything still in use.
#[cfg(windows)]
pub fn compact_heap() {
    compact_process_heap();
}

#[cfg(not(windows))]
pub fn compact_heap() {}

/// A short "ding" for when a song can't be played and the player moves on.
/// Played on its own thread so the UI and player never wait on the sound.
pub fn notify_beep() {
    #[cfg(windows)]
    {
        std::thread::Builder::new()
            .name("jiyin-beep".into())
            .spawn(|| unsafe {
                use windows::Win32::System::Diagnostics::Debug::MessageBeep;
                use windows::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK;
                let _ = MessageBeep(MB_ICONASTERISK);
            })
            .ok();
    }
}

/// Minimum gap between two working-set trims. Calls inside this window are
/// dropped: the OS calls are cheap, but repeating one right after another
/// thrashes freshly faulted pages back out again.
const TRIM_MIN_INTERVAL_MS: u64 = 5_000;

/// Pure throttle decision for a trim call.
///
/// `now_ms` and `last_ms` are ticks on the same monotonic clock. Returns
/// `Some(new_last)` when the call is due, and `None` when it should be dropped
/// as too soon. `last_ms == 0` means "never trimmed yet" and counts as due;
/// a clock that briefly runs backwards is recovered by saturating subtraction
/// instead of underflowing.
fn trim_decision(now_ms: u64, last_ms: u64, interval_ms: u64) -> Option<u64> {
    let fresh = last_ms == 0;
    if fresh || now_ms.saturating_sub(last_ms) >= interval_ms {
        Some(now_ms)
    } else {
        None
    }
}

/// Whether a trim call may run. Manual calls are always due; automatic calls
/// are gated by the throttle window.
fn trim_due(manual: bool, now_ms: u64, last_ms: u64, interval_ms: u64) -> bool {
    manual || trim_decision(now_ms, last_ms, interval_ms).is_some()
}

/// Shared implementation behind the automatic and manual trim entries.
///
/// `manual` bypasses the throttle window, but the last-call timestamp is still
/// recorded, so an automatic call right after a manual one is still throttled.
#[cfg(windows)]
fn trim_memory_inner(manual: bool) {
    static LAST_TRIM: AtomicU64 = AtomicU64::new(0);
    let now_ms = Instant::now().elapsed().as_millis() as u64;
    let last = LAST_TRIM.load(Ordering::Relaxed);
    if !trim_due(manual, now_ms, last, TRIM_MIN_INTERVAL_MS) {
        return;
    }
    // If another caller raced us and already recorded a later timestamp, that
    // call did the work; ours drops out.
    if LAST_TRIM
        .compare_exchange(last, now_ms, Ordering::Relaxed, Ordering::Relaxed)
        .is_err()
    {
        return;
    }
    use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    unsafe {
        // Coalesce free blocks in the process heap first: transient render
        // strings release their backing pages back to Windows, so the commit
        // charge shrinks as well as the working set.
        compact_process_heap();
        let process = GetCurrentProcess();
        let _ = SetProcessWorkingSetSize(process, usize::MAX, usize::MAX);
        let _ = EmptyWorkingSet(process);
    }
}

/// Gives the process's unused working-set pages back to the system when the
/// window is minimized.
///
/// # Call convention
///
/// This is the **automatic** entry: call it once per minimize (when the
/// window first hides). Do not call it on a timer: not on a paused/idle
/// countdown, not on a minimized periodic housekeeping loop. Pages fault back
/// in lazily on the next click or playback, so a repeated periodic trim only
/// thrashes the working set and adds a hard page-fault spike.
///
/// The call is idempotent and safe to invoke from any thread; rapid repeated
/// automatic calls (for example a double minimize event) are throttled
/// internally to at most once every [`TRIM_MIN_INTERVAL_MS`] milliseconds.
/// For a listener-triggered action, use [`trim_memory_manual`] instead, which
/// bypasses that throttle. On non-Windows targets this is a no-op.
#[cfg(windows)]
pub fn trim_memory() {
    trim_memory_inner(false);
}

/// Gives the process's unused working-set pages back to the system when the
/// listener asks for it manually (for example a "release memory" button).
///
/// Unlike [`trim_memory`], this bypasses the throttle window and runs the trim
/// right away. The last-call timestamp is still updated, so an automatic call
/// immediately afterwards stays throttled. The call is idempotent and safe to
/// invoke from any thread; on non-Windows targets this is a no-op.
#[cfg(windows)]
pub fn trim_memory_manual() {
    trim_memory_inner(true);
}

#[cfg(not(windows))]
pub fn trim_memory() {}

#[cfg(not(windows))]
pub fn trim_memory_manual() {}

/// Opens an address in whatever the desktop opens addresses with: the
/// listener's browser for a page, their mail app for `mailto:`, and so on.
/// This is what a plugin's `host.openURL` and a link in a view reach.
pub fn open_url(url: &str) -> Result<(), String> {
    let url = url.trim();
    if url.is_empty() {
        return Err("there is no address to open".into());
    }
    hand_off(std::ffi::OsStr::new(url))
}

/// Opens a file or folder in whatever the desktop opens it with: a song in
/// its player, a folder in the file manager, a picture in its viewer.
pub fn open_path(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("{} is not there", path.display()));
    }
    hand_off(path.as_os_str())
}

/// Shows a file in its folder, selected, as a file manager does. A folder is
/// opened rather than shown, as there is nothing selecting it would mean.
pub fn reveal(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("{} is not there", path.display()));
    }
    if path.is_dir() {
        return open_path(path);
    }
    reveal_in_folder(path)
}

/// Moves a folder to the desktop's Trash, recoverable, as `removePlugin` in
/// `plugin_install.go` does with `trashItem`.
pub fn move_to_trash(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    move_to_trash_impl(path)
}

#[cfg(windows)]
fn move_to_trash_impl(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::{
        SHFileOperationW, SHFILEOPSTRUCTW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI,
        FOF_SILENT, FO_DELETE,
    };
    let absolute = std::path::absolute(path).map_err(|e| e.to_string())?;
    // The shell takes a list of paths, ending in an empty one.
    let mut wide: Vec<u16> = absolute.as_os_str().encode_wide().collect();
    wide.extend([0, 0]);
    let flags = FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_NOERRORUI.0 | FOF_SILENT.0;
    let mut operation = SHFILEOPSTRUCTW {
        hwnd: HWND(std::ptr::null_mut()),
        wFunc: FO_DELETE,
        pFrom: PCWSTR(wide.as_ptr()),
        pTo: PCWSTR::null(),
        fFlags: flags as u16,
        fAnyOperationsAborted: Default::default(),
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: PCWSTR::null(),
    };
    let result = unsafe { SHFileOperationW(&mut operation) };
    if result != 0 {
        return Err(format!("moving to the Trash failed ({result})"));
    }
    if operation.fAnyOperationsAborted.as_bool() {
        return Err("moving to the Trash was aborted".into());
    }
    Ok(())
}

#[cfg(not(windows))]
fn move_to_trash_impl(path: &Path) -> Result<(), String> {
    std::fs::remove_dir_all(path).map_err(|e| e.to_string())
}

/// Asks the listener for folders to add, with the desktop's own picker.
/// Answers none if they close it, or if the desktop has none to show.
#[cfg(windows)]
pub fn pick_folders() -> Vec<String> {
    pick_paths("Add music folders", true, true, None)
}

/// Asks the listener for one folder, as picking a plugin's folder does.
#[cfg(windows)]
pub fn pick_folder(title: &str) -> Option<String> {
    pick_paths(title, true, false, None).into_iter().next()
}

/// Asks the listener for one file of the given extensions, such as a
/// plugin's zip archive, with the desktop's own picker.
#[cfg(windows)]
pub fn pick_file(title: &str, filter_name: &str, extensions: &[&str]) -> Option<String> {
    pick_paths(title, false, false, Some((filter_name, extensions)))
        .into_iter()
        .next()
}

#[cfg(windows)]
fn pick_paths(
    title: &str,
    folders: bool,
    multiple: bool,
    filter: Option<(&str, &[&str])>,
) -> Vec<String> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FileOpenDialog, IFileOpenDialog, FOS_ALLOWMULTISELECT, FOS_FORCEFILESYSTEM,
        FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
    };

    // SAFETY: the dialog lives on this thread's apartment, is released before
    // the apartment is, and every path it answers with is freed once copied.
    unsafe {
        let initialised = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let chosen = (|| -> windows::core::Result<Vec<String>> {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let mut options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM;
            if folders {
                options |= FOS_PICKFOLDERS;
            }
            if multiple {
                options |= FOS_ALLOWMULTISELECT;
            }
            dialog.SetOptions(options)?;
            dialog.SetTitle(&HSTRING::from(title))?;
            if let Some((name, extensions)) = filter {
                let name: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
                let pattern = extensions
                    .iter()
                    .map(|ext| format!("*.{ext}"))
                    .collect::<Vec<_>>()
                    .join(";");
                let pattern: Vec<u16> =
                    pattern.encode_utf16().chain(std::iter::once(0)).collect();
                let spec = COMDLG_FILTERSPEC {
                    pszName: PCWSTR(name.as_ptr()),
                    pszSpec: PCWSTR(pattern.as_ptr()),
                };
                dialog.SetFileTypes(&[spec])?;
            }
            if dialog.Show(None).is_err() {
                // Closing the picker is not a failure, only nothing chosen.
                return Ok(Vec::new());
            }
            let items = dialog.GetResults()?;
            let mut folders = Vec::new();
            for index in 0..items.GetCount()? {
                let item = items.GetItemAt(index)?;
                let shown = item.GetDisplayName(SIGDN_FILESYSPATH)?;
                if let Ok(text) = shown.to_string() {
                    folders.push(text);
                }
                CoTaskMemFree(Some(shown.0 as *const _));
            }
            Ok(folders)
        })();
        if initialised {
            CoUninitialize();
        }
        chosen.unwrap_or_default()
    }
}

#[cfg(not(windows))]
pub fn pick_folders() -> Vec<String> {
    Vec::new()
}

#[cfg(not(windows))]
pub fn pick_folder(_title: &str) -> Option<String> {
    None
}

#[cfg(not(windows))]
pub fn pick_file(_title: &str, _filter_name: &str, _extensions: &[&str]) -> Option<String> {
    None
}

/// The local time, as the desktop's clock shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    /// Sunday is 0, as `time.Weekday` counts in Go.
    pub weekday: u32,
    pub hour: u32,
    pub minute: u32,
}

/// The listener's local time now.
#[cfg(windows)]
pub fn local_time() -> LocalTime {
    #[repr(C)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    extern "system" {
        fn GetLocalTime(time: *mut SystemTime);
    }
    // SAFETY: GetLocalTime fills the SYSTEMTIME given.
    let now = unsafe {
        let mut now: SystemTime = std::mem::zeroed();
        GetLocalTime(&mut now);
        now
    };
    LocalTime {
        year: now.year as i32,
        month: now.month as u32,
        day: now.day as u32,
        weekday: now.day_of_week as u32,
        hour: now.hour as u32,
        minute: now.minute as u32,
    }
}

/// The listener's local time now, as UTC where the system does not say.
#[cfg(not(windows))]
pub fn local_time() -> LocalTime {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = seconds.div_euclid(86_400);
    let hour = (seconds.rem_euclid(86_400) / 3_600) as u32;
    let minute = (seconds.rem_euclid(3_600) / 60) as u32;
    // The civil date of a count of days since 1970-01-01.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = (y + if month <= 2 { 1 } else { 0 }) as i32;
    LocalTime {
        year,
        month,
        day,
        weekday: (days + 4).rem_euclid(7) as u32,
        hour,
        minute,
    }
}

/// Asks the listener where to save a file, suggesting `suggested` in their
/// Downloads folder, as `saveSongAs` in `download.go` does. Answers none if
/// they close the dialog.
#[cfg(windows)]
pub fn save_file(title: &str, suggested: &Path, button: &str) -> Option<PathBuf> {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        FileSaveDialog, IFileSaveDialog, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT,
        FOS_PATHMUSTEXIST, SIGDN_FILESYSPATH,
    };

    // SAFETY: the dialog lives on this thread's apartment, is released before
    // the apartment is, and the path it answers with is freed once copied.
    unsafe {
        let initialised = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let chosen = (|| -> windows::core::Result<Option<PathBuf>> {
            let dialog: IFileSaveDialog =
                CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
            let options = dialog.GetOptions()?;
            dialog.SetOptions(
                options | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST,
            )?;
            dialog.SetTitle(&HSTRING::from(title))?;
            dialog.SetOkButtonLabel(&HSTRING::from(button))?;
            if let Some(name) = suggested.file_name().and_then(|name| name.to_str()) {
                dialog.SetFileName(&HSTRING::from(name))?;
            }
            if let Some(folder) = suggested.parent() {
                let path = HSTRING::from(folder.to_string_lossy().as_ref());
                if let Ok(folder) =
                    windows::Win32::UI::Shell::SHCreateItemFromParsingName::<
                        _,
                        _,
                        windows::Win32::UI::Shell::IShellItem,
                    >(&path, None)
                {
                    let _ = dialog.SetFolder(&folder);
                }
            }
            if dialog.Show(None).is_err() {
                // Closing the dialog is not a failure, only nothing chosen.
                return Ok(None);
            }
            let item = dialog.GetResult()?;
            let shown = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let text = shown.to_string().ok();
            CoTaskMemFree(Some(shown.0 as *const _));
            Ok(text.map(PathBuf::from))
        })();
        if initialised {
            CoUninitialize();
        }
        chosen.ok().flatten()
    }
}

#[cfg(not(windows))]
pub fn save_file(_title: &str, _suggested: &Path, _button: &str) -> Option<PathBuf> {
    None
}

/// The listener's Downloads folder, where a saved file is suggested first.
pub fn downloads_dir() -> PathBuf {
    #[cfg(windows)]
    if let Ok(profile) = std::env::var("USERPROFILE") {
        return PathBuf::from(profile).join("Downloads");
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join("Downloads");
    }
    std::env::temp_dir()
}

/// Gives the window the icon the executable carries, for the task bar, the
/// switcher and everything else that asks the window what it looks like.
#[cfg(windows)]
pub fn set_window_icon(hwnd: isize) {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        LoadIconW, SendMessageW, ICON_BIG, ICON_SMALL, WM_SETICON,
    };
    // SAFETY: the window is the app's own, and the icon is a shared resource
    // that lives as long as the module.
    unsafe {
        // 1 is the icon the build script put in the executable.
        let Ok(icon) = LoadIconW(None, PCWSTR(1 as *const u16)) else {
            return;
        };
        let hwnd = HWND(hwnd as *mut core::ffi::c_void);
        for size in [ICON_BIG, ICON_SMALL] {
            SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(size as usize)),
                Some(LPARAM(icon.0 as isize)),
            );
        }
    }
}

#[cfg(not(windows))]
pub fn set_window_icon(_hwnd: isize) {}

/// The language the desktop speaks, as a two-letter tag: what the app uses
/// when the listener leaves the choice to the system.
#[cfg(windows)]
pub fn system_language() -> &'static str {
    use windows::Win32::Globalization::GetUserDefaultUILanguage;
    // The low byte is the primary language: 0x04 is Chinese, whose UI
    // language is written as 0x0804 or 0x0404 and so on.
    match unsafe { GetUserDefaultUILanguage() } & 0xff {
        0x04 => "zh",
        _ => "en",
    }
}

#[cfg(not(windows))]
pub fn system_language() -> &'static str {
    if std::env::var("LANG")
        .or_else(|_| std::env::var("LC_ALL"))
        .map(|tag| tag.to_ascii_lowercase().starts_with("zh"))
        .unwrap_or(false)
    {
        "zh"
    } else {
        "en"
    }
}

/// Hands a target to the system, without waiting for what opens it.
#[cfg(windows)]
fn hand_off(target: &std::ffi::OsStr) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            window: *mut std::ffi::c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> isize;
    }

    /// The little a call to the shell says instead of failing.
    const SW_SHOWNORMAL: i32 = 1;
    /// Everything up to this is an error code, not a handle.
    const FIRST_SUCCESS: isize = 32;

    let target: Vec<u16> = target.encode_wide().chain(Some(0)).collect();
    // SAFETY: `target` is a NUL-terminated string that outlives the call, and
    // the other arguments are the nulls the shell documents as "no more".
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            std::ptr::null(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result <= FIRST_SUCCESS {
        return Err(format!("the shell could not open it ({result})"));
    }
    Ok(())
}

#[cfg(not(windows))]
fn hand_off(target: &std::ffi::OsStr) -> Result<(), String> {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener)
        .arg(target)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("{opener}: {error}"))
}

/// Shows a file selected in its folder.
#[cfg(windows)]
fn reveal_in_folder(path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    // The switch and the quoted path are one argument to Explorer, which
    // takes the line as written rather than as Windows would quote it.
    std::process::Command::new("explorer")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("explorer: {error}"))
}

#[cfg(not(windows))]
fn reveal_in_folder(path: &Path) -> Result<(), String> {
    let mut command;
    if cfg!(target_os = "macos") {
        command = std::process::Command::new("open");
        command.arg("-R").arg(path);
    } else {
        // Linux file managers have no one way to select a file: showing the
        // folder it is in is what every desktop can do.
        command = std::process::Command::new("xdg-open");
        command.arg(path.parent().unwrap_or(path));
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("{error}"))
}

/// A key on the keyboard that plays music, wherever the listener is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKey {
    PlayPause,
    Next,
    Previous,
}

/// The media keys, held for as long as this lives: letting it go gives them
/// back to the desktop.
#[derive(Debug)]
pub struct MediaKeys {
    #[cfg(windows)]
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    #[cfg(windows)]
    thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(windows)]
impl Drop for MediaKeys {
    fn drop(&mut self) {
        self.stop
            .store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Takes the media keys for `handler`, which runs on a thread of its own.
/// `None` where the desktop does not give them up, or another app holds them:
/// the app still plays, just not from the keyboard's keys.
pub fn media_keys(handler: impl Fn(MediaKey) + Send + 'static) -> Option<MediaKeys> {
    #[cfg(windows)]
    {
        return keys::take(Box::new(handler));
    }
    #[cfg(not(windows))]
    {
        let _ = handler;
        None
    }
}

/// What the system's Now Playing shows of what plays, and where it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NowPlayingInfo {
    /// Whether anything plays at all: false clears the card.
    pub active: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// False while paused.
    pub playing: bool,
    pub position: std::time::Duration,
    pub duration: std::time::Duration,
}

/// The system's Now Playing card for one window: what plays shows there, and
/// the card's buttons come back as [`MediaKey`]s.
///
/// [`NowPlaying::new`] answers None where the desktop does not give the app a
/// card: playback goes on, just without one.
pub struct NowPlaying {
    #[cfg(windows)]
    session: card::Session,
}

impl NowPlaying {
    /// Takes the system's Now Playing for the window `handle`, with its
    /// buttons sent to `handler`.
    pub fn new(handle: isize, handler: impl Fn(MediaKey) + Send + 'static) -> Option<Self> {
        // Without a window there is nothing for the card to belong to.
        if handle == 0 {
            return None;
        }
        #[cfg(windows)]
        {
            let session = card::Session::attach(handle, Box::new(handler))?;
            return Some(Self { session });
        }
        #[cfg(not(windows))]
        {
            let _ = handler;
            None
        }
    }

    /// Shows `now` in the card, or clears it when nothing plays.
    pub fn show(&mut self, now: &NowPlayingInfo) {
        #[cfg(windows)]
        self.session.show(now);
        #[cfg(not(windows))]
        {
            let _ = now;
        }
    }
}

#[cfg(windows)]
mod card {
    use super::{MediaKey, NowPlayingInfo};
    use std::time::Duration;
    use windows::core::HSTRING;
    use windows::Foundation::{TimeSpan, TypedEventHandler};
    use windows::Media::{
        MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
        SystemMediaTransportControlsButton, SystemMediaTransportControlsButtonPressedEventArgs,
        SystemMediaTransportControlsTimelineProperties,
    };
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::WinRT::{
        RoInitialize, ISystemMediaTransportControlsInterop, RO_INIT_SINGLETHREADED,
    };

    /// The unit the system keeps time in: a hundred nanoseconds.
    fn ticks(time: Duration) -> i64 {
        (time.as_nanos() / 100) as i64
    }

    /// What the card says apart from where playback is, so the card is told
    /// again only when this changes.
    #[derive(PartialEq)]
    struct Caption {
        active: bool,
        title: String,
        artist: String,
        album: String,
    }

    pub(super) struct Session {
        controls: SystemMediaTransportControls,
        /// Made where WinRT was first asked for, so where playback moves it
        /// only needs to be filled in.
        timeline: Option<SystemMediaTransportControlsTimelineProperties>,
        caption: Option<Caption>,
    }

    impl Session {
        pub(super) fn attach(handle: isize, handler: Box<dyn Fn(MediaKey) + Send>) -> Option<Self> {
            // The UI thread may already have asked; asking again is harmless.
            unsafe {
                let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            }
            let interop: ISystemMediaTransportControlsInterop = windows::core::factory::<
                SystemMediaTransportControls,
                ISystemMediaTransportControlsInterop,
            >()
            .ok()?;
            let controls: SystemMediaTransportControls = unsafe {
                interop
                    .GetForWindow(HWND(handle as *mut core::ffi::c_void))
                    .ok()?
            };
            // What the app can do, and nothing it cannot.
            let _ = controls.SetIsEnabled(true);
            let _ = controls.SetIsPlayEnabled(true);
            let _ = controls.SetIsPauseEnabled(true);
            let _ = controls.SetIsNextEnabled(true);
            let _ = controls.SetIsPreviousEnabled(true);
            let _ = controls.SetIsStopEnabled(false);
            let pressed = TypedEventHandler::<
                SystemMediaTransportControls,
                SystemMediaTransportControlsButtonPressedEventArgs,
            >::new(move |_, args| {
                if let Some(args) = args.as_ref() {
                    if let Ok(button) = args.Button() {
                        let key = if button == SystemMediaTransportControlsButton::Play
                            || button == SystemMediaTransportControlsButton::Pause
                        {
                            Some(MediaKey::PlayPause)
                        } else if button == SystemMediaTransportControlsButton::Next {
                            Some(MediaKey::Next)
                        } else if button == SystemMediaTransportControlsButton::Previous {
                            Some(MediaKey::Previous)
                        } else {
                            None
                        };
                        if let Some(key) = key {
                            handler(key);
                        }
                    }
                }
                Ok(())
            });
            // The system holds the handler for as long as it is registered.
            let _ = controls.ButtonPressed(&pressed);
            Some(Self {
                controls,
                timeline: SystemMediaTransportControlsTimelineProperties::new().ok(),
                caption: None,
            })
        }

        pub(super) fn show(&mut self, now: &NowPlayingInfo) {
            let _ = self.controls.SetPlaybackStatus(if !now.active {
                MediaPlaybackStatus::Closed
            } else if now.playing {
                MediaPlaybackStatus::Playing
            } else {
                MediaPlaybackStatus::Paused
            });

            let caption = Caption {
                active: now.active,
                title: now.title.clone(),
                artist: now.artist.clone(),
                album: now.album.clone(),
            };
            if self.caption.as_ref() != Some(&caption) {
                self.caption = Some(caption);
                if let Ok(updater) = self.controls.DisplayUpdater() {
                    if now.active {
                        let _ = updater.SetType(MediaPlaybackType::Music);
                        if let Ok(music) = updater.MusicProperties() {
                            let _ = music.SetTitle(&HSTRING::from(now.title.as_str()));
                            let _ = music.SetArtist(&HSTRING::from(now.artist.as_str()));
                            let _ = music.SetAlbumTitle(&HSTRING::from(now.album.as_str()));
                        }
                    } else {
                        let _ = updater.ClearAll();
                    }
                    let _ = updater.Update();
                }
            }

            if now.active && now.duration > Duration::ZERO {
                if let Some(timeline) = &self.timeline {
                    let end = TimeSpan {
                        Duration: ticks(now.duration),
                    };
                    let _ = timeline.SetStartTime(TimeSpan { Duration: 0 });
                    let _ = timeline.SetEndTime(end);
                    let _ = timeline.SetMinSeekTime(TimeSpan { Duration: 0 });
                    let _ = timeline.SetMaxSeekTime(end);
                    let _ = timeline.SetPosition(TimeSpan {
                        Duration: ticks(now.position.min(now.duration)),
                    });
                    let _ = self.controls.UpdateTimelineProperties(timeline);
                }
            }
        }
    }
}

#[cfg(windows)]
mod keys {
    use super::{MediaKey, MediaKeys};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    const WM_HOTKEY: u32 = 0x0312;
    const PM_REMOVE: u32 = 0x0001;

    const VK_MEDIA_NEXT_TRACK: u32 = 0xB0;
    const VK_MEDIA_PREV_TRACK: u32 = 0xB1;
    const VK_MEDIA_PLAY_PAUSE: u32 = 0xB3;

    #[repr(C)]
    #[derive(Default)]
    struct Point {
        x: i32,
        y: i32,
    }

    /// The message a thread's queue hands over. It is `MSG`, which Windows
    /// leaves to the caller to declare.
    #[repr(C)]
    #[derive(Default)]
    struct Msg {
        window: isize,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        point: Point,
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterHotKey(window: isize, id: i32, modifiers: u32, key: u32) -> i32;
        fn UnregisterHotKey(window: isize, id: i32) -> i32;
        fn PeekMessageW(
            message: *mut Msg,
            window: isize,
            first: u32,
            last: u32,
            remove: u32,
        ) -> i32;
    }

    pub(super) fn take(handler: Box<dyn Fn(MediaKey) + Send>) -> Option<MediaKeys> {
        let stop = Arc::new(AtomicBool::new(false));
        let running = stop.clone();
        let (ready, taken) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("jiyin-media-keys".into())
            .spawn(move || {
                let wanted = [
                    (1, VK_MEDIA_PLAY_PAUSE, MediaKey::PlayPause),
                    (2, VK_MEDIA_NEXT_TRACK, MediaKey::Next),
                    (3, VK_MEDIA_PREV_TRACK, MediaKey::Previous),
                ];
                let mut held = Vec::new();
                for (id, key, action) in wanted {
                    // A key another app holds stays its own: the rest still work.
                    if unsafe { RegisterHotKey(0, id, 0, key) } != 0 {
                        held.push((id, action));
                    }
                }
                let _ = ready.send(!held.is_empty());
                if held.is_empty() {
                    return;
                }
                let mut message = Msg::default();
                while !running.load(Ordering::Relaxed) {
                    if unsafe { PeekMessageW(&mut message, 0, 0, 0, PM_REMOVE) } != 0 {
                        if message.message == WM_HOTKEY {
                            let id = message.w_param as i32;
                            if let Some((_, action)) =
                                held.iter().find(|(held_id, _)| *held_id == id)
                            {
                                handler(*action);
                            }
                        }
                    } else {
                        // Nothing to read: wait a moment rather than spin.
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                }
                for (id, _) in &held {
                    unsafe { UnregisterHotKey(0, *id) };
                }
            })
            .ok()?;
        if taken.recv().unwrap_or(false) {
            Some(MediaKeys {
                stop,
                thread: Some(thread),
            })
        } else {
            let _ = thread.join();
            None
        }
    }
}

/// What the listener picks from the tray: the app's own window, the player,
/// and leaving.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    /// Bring the window back, or show it if it was hidden.
    Open,
    PlayPause,
    Next,
    Previous,
    Like,
    Settings,
    ToggleFloating,
    CheckUpdates,
    Quit,
}

/// What the tray's menu says, in the listener's language.
#[derive(Debug, Clone)]
pub struct TrayLabels {
    pub open: String,
    pub play_pause: String,
    pub next: String,
    pub previous: String,
    pub like: String,
    pub settings: String,
    pub toggle_floating: String,
    pub check_updates: String,
    pub quit: String,
}

impl Default for TrayLabels {
    fn default() -> Self {
        Self {
            open: "Open".into(),
            play_pause: "Play/Pause".into(),
            next: "Next".into(),
            previous: "Previous".into(),
            like: "Like/Unlike".into(),
            settings: "Settings…".into(),
            toggle_floating: "Floating Lyrics".into(),
            check_updates: "Check for Updates…".into(),
            quit: "Quit".into(),
        }
    }
}

/// The app's icon by the clock, alive for as long as this lives: letting it
/// go takes the icon away and stops its thread.
pub struct Tray {
    #[cfg(windows)]
    window: isize,
    #[cfg(windows)]
    thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(windows)]
impl Drop for Tray {
    fn drop(&mut self) {
        if self.window != 0 {
            // The window's own close takes the icon down and ends the loop.
            unsafe { tray::PostMessageW(self.window, tray::WM_CLOSE, 0, 0) };
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Puts the app's icon by the clock, with what the listener picks sent to
/// `handler` from the tray's own thread. None where the desktop has no tray,
/// or would not take the icon: the app runs on, just without one.
pub fn tray(handler: impl Fn(TrayEvent) + Send + 'static) -> Option<Tray> {
    tray_with_labels(handler, TrayLabels::default())
}

/// Puts the app's icon by the clock, its menu saying `labels`.
pub fn tray_with_labels(
    handler: impl Fn(TrayEvent) + Send + 'static,
    labels: TrayLabels,
) -> Option<Tray> {
    #[cfg(windows)]
    {
        return tray::create(Box::new(handler), labels);
    }
    #[cfg(not(windows))]
    {
        let _ = handler;
        let _ = labels;
        None
    }
}

/// Gives the icon by the clock its menu anew, in another language, as
/// `refreshTray` in `tray.go` does.
pub fn set_tray_labels(labels: TrayLabels) {
    #[cfg(windows)]
    {
        tray::set_labels(labels);
    }
    #[cfg(not(windows))]
    let _ = labels;
}

/// Leaves the window running but out of sight when it is closed, as a player
/// does: the tray brings it back, and Quit is how the app really leaves.
pub fn hide_on_close(window: isize) {
    #[cfg(windows)]
    tray::hide_on_close(window);
    #[cfg(not(windows))]
    let _ = window;
}

/// Brings a window back to the listener, restoring it if it was small, and
/// gives it the keyboard's focus.
pub fn show_window(window: isize) {
    #[cfg(windows)]
    tray::show_window(window);
    #[cfg(not(windows))]
    let _ = window;
}

#[cfg(windows)]
mod tray {
    use super::{Tray, TrayEvent, TrayLabels};
    use std::cell::{Cell, RefCell};
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use std::sync::Mutex;

    pub(super) const WM_CLOSE: u32 = 0x0010;
    const WM_DESTROY: u32 = 0x0002;
    const WM_CONTEXTMENU: u32 = 0x007B;
    const WM_LBUTTONDBLCLK: u32 = 0x0203;
    const WM_RBUTTONUP: u32 = 0x0205;
    /// The message the shell sends the tray window for every click.
    const WM_TRAY: u32 = 0x8001;
    /// The message the app sends the tray window to give its menu new words.
    const WM_TRAY_LABELS: u32 = 0x8002;

    const NIM_ADD: u32 = 0;
    const NIM_DELETE: u32 = 2;

    const NIF_MESSAGE: u32 = 0x0001;
    const NIF_ICON: u32 = 0x0002;
    const NIF_TIP: u32 = 0x0004;

    const MF_STRING: u32 = 0x0000;
    const MF_SEPARATOR: u32 = 0x0800;
    const TPM_RETURNCMD: u32 = 0x0100;
    const TPM_NONOTIFY: u32 = 0x0080;
    const TPM_RIGHTBUTTON: u32 = 0x0002;

    const SW_HIDE: i32 = 0;
    const SW_RESTORE: i32 = 9;
    const IDI_APPLICATION: isize = 32512;

    /// What each pick from the menu means.
    const OPEN: usize = 1;
    const PLAY_PAUSE: usize = 2;
    const NEXT: usize = 3;
    const PREVIOUS: usize = 4;
    const LIKE: usize = 5;
    const SETTINGS: usize = 6;
    const CHECK_UPDATES: usize = 8;
    const QUIT: usize = 7;
    const FLOATING_LYRICS: usize = 9;

    #[repr(C)]
    #[derive(Default)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Msg {
        window: isize,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        point: Point,
    }

    #[repr(C)]
    struct WndClassW {
        style: u32,
        class_proc: Option<unsafe extern "system" fn(isize, u32, usize, isize) -> isize>,
        class_extra: i32,
        window_extra: i32,
        instance: isize,
        icon: isize,
        cursor: isize,
        background: isize,
        menu_name: *const u16,
        class_name: *const u16,
    }

    /// The tray's data, laid out as `NOTIFYICONDATAW` is.
    #[repr(C)]
    struct NotifyIconData {
        size: u32,
        window: isize,
        id: u32,
        flags: u32,
        callback_message: u32,
        icon: isize,
        tip: [u16; 128],
        state: u32,
        state_mask: u32,
        info: [u16; 256],
        timeout_or_version: u32,
        info_title: [u16; 64],
        info_flags: u32,
        guid_item: [u32; 4],
        balloon_icon: isize,
    }

    impl NotifyIconData {
        fn new(window: isize, icon: isize) -> Self {
            let mut tip = [0u16; 128];
            for (slot, letter) in tip.iter_mut().zip("红尘之音".encode_utf16()) {
                *slot = letter;
            }
            Self {
                size: std::mem::size_of::<Self>() as u32,
                window,
                id: 1,
                flags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                callback_message: WM_TRAY,
                icon,
                tip,
                state: 0,
                state_mask: 0,
                info: [0u16; 256],
                timeout_or_version: 0,
                info_title: [0u16; 64],
                info_flags: 0,
                guid_item: [0; 4],
                balloon_icon: 0,
            }
        }
    }

    type SubclassProc = unsafe extern "system" fn(isize, u32, usize, isize, usize, usize) -> isize;

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassW(class: *const WndClassW) -> u16;
        fn CreateWindowExW(
            ex_style: u32,
            class_name: *const u16,
            title: *const u16,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: isize,
            menu: isize,
            instance: isize,
            parameter: *const c_void,
        ) -> isize;
        fn DefWindowProcW(window: isize, message: u32, w_param: usize, l_param: isize) -> isize;
        fn DestroyWindow(window: isize) -> i32;
        fn PostQuitMessage(code: i32);
        pub(super) fn PostMessageW(
            window: isize,
            message: u32,
            w_param: usize,
            l_param: isize,
        ) -> i32;
        fn GetMessageW(message: *mut Msg, window: isize, first: u32, last: u32) -> i32;
        fn TranslateMessage(message: *const Msg) -> i32;
        fn DispatchMessageW(message: *const Msg) -> isize;
        fn CreatePopupMenu() -> isize;
        fn AppendMenuW(menu: isize, flags: u32, id: usize, text: *const u16) -> i32;
        fn TrackPopupMenu(
            menu: isize,
            flags: u32,
            x: i32,
            y: i32,
            reserved: i32,
            window: isize,
            area: *const c_void,
        ) -> i32;
        fn DestroyMenu(menu: isize) -> i32;
        fn SetForegroundWindow(window: isize) -> i32;
        fn GetCursorPos(point: *mut Point) -> i32;
        fn ShowWindow(window: isize, command: i32) -> i32;
        fn LoadIconW(instance: isize, name: *const u16) -> isize;
        fn DestroyIcon(icon: isize) -> i32;
    }

    #[link(name = "comctl32")]
    extern "system" {
        fn SetWindowSubclass(
            window: isize,
            proc: Option<SubclassProc>,
            id: usize,
            data: usize,
        ) -> i32;
        fn RemoveWindowSubclass(window: isize, proc: Option<SubclassProc>, id: usize) -> i32;
        fn DefSubclassProc(window: isize, message: u32, w_param: usize, l_param: isize) -> isize;
    }

    #[link(name = "shell32")]
    extern "system" {
        fn Shell_NotifyIconW(message: u32, data: *mut NotifyIconData) -> i32;
        fn ExtractIconW(instance: isize, path: *const u16, index: i32) -> isize;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> isize;
        fn GetModuleFileNameW(module: isize, name: *mut u16, size: u32) -> u32;
    }

    thread_local! {
        /// What to send the listener's pick to, set on the tray's thread.
        static HANDLER: RefCell<Option<Box<dyn Fn(TrayEvent)>>> = const { RefCell::new(None) };
        /// The icon taken from the app, to be given back when the tray goes.
        static ICON: Cell<isize> = const { Cell::new(0) };
        /// What the menu says, set on the tray's thread.
        static LABELS: RefCell<TrayLabels> = RefCell::new(TrayLabels {
            open: String::new(),
            play_pause: String::new(),
            next: String::new(),
            previous: String::new(),
            like: String::new(),
            settings: String::new(),
            toggle_floating: String::new(),
            check_updates: String::new(),
            quit: String::new(),
        });
    }

    /// The tray's window, for giving its menu new words from the app's thread.
    static WINDOW: AtomicIsize = AtomicIsize::new(0);
    /// What the menu should say next, left for the tray's thread to take.
    static NEXT_LABELS: Mutex<Option<TrayLabels>> = Mutex::new(None);

    /// Gives the menu, on its next click, the words of another language, as
    /// `refreshTray` in `tray.go` gives it a menu anew.
    pub(super) fn set_labels(labels: TrayLabels) {
        let window = WINDOW.load(Ordering::Acquire);
        if window == 0 {
            return;
        }
        if let Ok(mut pending) = NEXT_LABELS.lock() {
            *pending = Some(labels);
        }
        unsafe { PostMessageW(window, WM_TRAY_LABELS, 0, 0) };
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    fn send(event: TrayEvent) {
        HANDLER.with(|slot| {
            if let Some(handler) = slot.borrow().as_ref() {
                handler(event);
            }
        });
    }

    pub(super) fn create(handler: Box<dyn Fn(TrayEvent) + Send>, labels: TrayLabels) -> Option<Tray> {
        let (ready, built) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("jiyin-tray".into())
            .spawn(move || {
                // Kept as what the tray says, without the thread's bounds.
                let handler: Box<dyn Fn(TrayEvent)> = handler;
                HANDLER.with(|slot| *slot.borrow_mut() = Some(handler));
                LABELS.with(|slot| *slot.borrow_mut() = labels);
                let class_name = wide("jiyin-tray-window");
                let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
                let class = WndClassW {
                    style: 0,
                    class_proc: Some(window_proc),
                    class_extra: 0,
                    window_extra: 0,
                    instance,
                    icon: 0,
                    cursor: 0,
                    background: 0,
                    menu_name: std::ptr::null(),
                    class_name: class_name.as_ptr(),
                };
                // A class already registered by an earlier tray is still ours.
                unsafe { RegisterClassW(&class) };
                let window = unsafe {
                    CreateWindowExW(
                        0,
                        class_name.as_ptr(),
                        wide("jiyin").as_ptr(),
                        0,
                        0,
                        0,
                        0,
                        0,
                        // A window never shown: out of sight, but the shell
                        // still sends it the icon's clicks.
                        0,
                        0,
                        instance,
                        std::ptr::null(),
                    )
                };
                if window == 0 {
                    let _ = ready.send((false, 0));
                    return;
                }
                let icon = app_icon();
                ICON.with(|held| held.set(icon));
                let mut data = NotifyIconData::new(window, icon);
                let added = unsafe { Shell_NotifyIconW(NIM_ADD, &mut data) } != 0;
                if added {
                    WINDOW.store(window, Ordering::Release);
                }
                let _ = ready.send((added, window));
                if !added {
                    unsafe { DestroyWindow(window) };
                    return;
                }
                let mut message = Msg::default();
                while unsafe { GetMessageW(&mut message, 0, 0, 0) } > 0 {
                    unsafe {
                        TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
            })
            .ok()?;
        let (added, window) = built.recv().unwrap_or((false, 0));
        if added {
            Some(Tray {
                window,
                thread: Some(thread),
            })
        } else {
            let _ = thread.join();
            None
        }
    }

    /// The app's own icon, or the plain one the desktop gives every app.
    fn app_icon() -> isize {
        let mut path = [0u16; 260];
        let written =
            unsafe { GetModuleFileNameW(0, path.as_mut_ptr(), path.len() as u32) } as usize;
        if written > 0 && written < path.len() {
            let icon = unsafe { ExtractIconW(0, path.as_ptr(), 0) };
            if icon > 1 {
                return icon;
            }
        }
        unsafe { LoadIconW(0, IDI_APPLICATION as *const u16) }
    }

    unsafe extern "system" fn window_proc(
        window: isize,
        message: u32,
        w_param: usize,
        l_param: isize,
    ) -> isize {
        match message {
            WM_TRAY => {
                // The low word of the parameter is the click, as the shell
                // sends it.
                match (l_param as u32) & 0xFFFF {
                    WM_LBUTTONDBLCLK => send(TrayEvent::Open),
                    WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(window),
                    _ => {}
                }
                0
            }
            WM_TRAY_LABELS => {
                if let Ok(mut pending) = NEXT_LABELS.lock() {
                    if let Some(labels) = pending.take() {
                        LABELS.with(|slot| *slot.borrow_mut() = labels);
                    }
                }
                0
            }
            WM_CLOSE => {
                WINDOW.store(0, Ordering::Release);
                let mut data = NotifyIconData::new(window, 0);
                unsafe { Shell_NotifyIconW(NIM_DELETE, &mut data) };
                let icon = ICON.with(|held| held.replace(0));
                if icon != 0 {
                    unsafe { DestroyIcon(icon) };
                }
                unsafe { DestroyWindow(window) };
                0
            }
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => unsafe { DefWindowProcW(window, message, w_param, l_param) },
        }
    }

    /// Shows the menu where the pointer is, and acts on what is picked.
    fn show_menu(window: isize) {
        let mut point = Point { x: 0, y: 0 };
        unsafe { GetCursorPos(&mut point) };
        let menu = unsafe { CreatePopupMenu() };
        if menu == 0 {
            return;
        }
        let labels = LABELS.with(|slot| slot.borrow().clone());
        let open = wide(&labels.open);
        let play_pause = wide(&labels.play_pause);
        let next = wide(&labels.next);
        let previous = wide(&labels.previous);
        let like = wide(&labels.like);
        let settings = wide(&labels.settings);
        let toggle_floating = wide(&labels.toggle_floating);
        let check_updates = wide(&labels.check_updates);
        let quit = wide(&labels.quit);
        unsafe {
            AppendMenuW(menu, MF_STRING, OPEN, open.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            AppendMenuW(menu, MF_STRING, PLAY_PAUSE, play_pause.as_ptr());
            AppendMenuW(menu, MF_STRING, NEXT, next.as_ptr());
            AppendMenuW(menu, MF_STRING, PREVIOUS, previous.as_ptr());
            AppendMenuW(menu, MF_STRING, LIKE, like.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            AppendMenuW(menu, MF_STRING, SETTINGS, settings.as_ptr());
            AppendMenuW(menu, MF_STRING, FLOATING_LYRICS, toggle_floating.as_ptr());
            AppendMenuW(menu, MF_STRING, CHECK_UPDATES, check_updates.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            AppendMenuW(menu, MF_STRING, QUIT, quit.as_ptr());
            // Without the app in front, the menu stays up after a click
            // elsewhere.
            SetForegroundWindow(window);
        }
        let picked = unsafe {
            TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                point.x,
                point.y,
                0,
                window,
                std::ptr::null(),
            )
        };
        // The menu is the shell's while it is up; a stray message lets it
        // finish taking down.
        unsafe {
            PostMessageW(window, 0, 0, 0);
            DestroyMenu(menu);
        }
        match picked as usize {
            OPEN => send(TrayEvent::Open),
            PLAY_PAUSE => send(TrayEvent::PlayPause),
            NEXT => send(TrayEvent::Next),
            PREVIOUS => send(TrayEvent::Previous),
            LIKE => send(TrayEvent::Like),
            SETTINGS => send(TrayEvent::Settings),
            FLOATING_LYRICS => send(TrayEvent::ToggleFloating),
            CHECK_UPDATES => send(TrayEvent::CheckUpdates),
            QUIT => send(TrayEvent::Quit),
            _ => {}
        }
    }

    const WM_NCDESTROY: u32 = 0x0082;

    unsafe extern "system" fn close_subclass(
        window: isize,
        message: u32,
        w_param: usize,
        l_param: isize,
        _id: usize,
        _data: usize,
    ) -> isize {
        match message {
            WM_CLOSE => {
                // Closing puts the window away rather than ending the app.
                unsafe { ShowWindow(window, SW_HIDE) };
                0
            }
            WM_NCDESTROY => {
                unsafe {
                    RemoveWindowSubclass(window, Some(close_subclass), 1);
                    DefSubclassProc(window, message, w_param, l_param)
                }
            }
            _ => unsafe { DefSubclassProc(window, message, w_param, l_param) },
        }
    }

    pub(super) fn hide_on_close(window: isize) {
        if window != 0 {
            unsafe { SetWindowSubclass(window, Some(close_subclass), 1, 0) };
        }
    }

    pub(super) fn show_window(window: isize) {
        if window != 0 {
            unsafe {
                ShowWindow(window, SW_RESTORE);
                SetForegroundWindow(window);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_no_empty_address() {
        assert!(open_url("").is_err());
        assert!(open_url("   ").is_err());
    }

    #[test]
    fn opens_nothing_that_is_not_there() {
        let missing = std::env::temp_dir().join("jiyin-platform-nothing-is-here");
        assert!(open_path(&missing).is_err());
        assert!(reveal(&missing).is_err());
    }

    #[test]
    fn media_keys_are_held_and_given_back() {
        // Whether this desktop gives them up depends on what else runs; taking
        // them and letting them go must not hang either way.
        drop(media_keys(|_| {}));
    }

    #[test]
    fn a_card_needs_a_window() {
        // Zero is no window: there is no card to ask for.
        assert!(NowPlaying::new(0, |_| {}).is_none());
    }

    #[test]
    fn finds_a_link_among_the_arguments() {
        let args = ["--flag", "MYGO-MUSIC://install-plugin?repo=owner/repo"];
        assert_eq!(
            link_in_args(args.iter().map(|arg| arg.to_string())).as_deref(),
            Some("MYGO-MUSIC://install-plugin?repo=owner/repo")
        );
        assert!(link_in_args(std::iter::empty()).is_none());
        assert!(link_in_args(["https://example.com"].iter().map(|arg| arg.to_string())).is_none());
    }

    #[test]
    fn hiding_no_window_changes_nothing() {
        // Zero is no window: asking to hide or show one is answered with
        // nothing touched.
        hide_on_close(0);
        show_window(0);
    }

    #[test]
    fn trim_throttle_drops_recent_calls() {
        let interval = TRIM_MIN_INTERVAL_MS;
        // First call: no previous timestamp, due.
        assert_eq!(trim_decision(0, 0, interval), Some(0));
        assert_eq!(trim_decision(1_000, 0, interval), Some(1_000));
        // Within the interval after a real previous call: dropped.
        assert_eq!(trim_decision(1_000, 500, interval), None);
        assert_eq!(trim_decision(4_999, 0, interval), Some(4_999));
        // Exactly at / past the interval: due.
        assert_eq!(trim_decision(5_000, 0, interval), Some(5_000));
        assert_eq!(trim_decision(10_000, 5_000, interval), Some(10_000));
        // 4000 elapsed after the last call: still too soon.
        assert_eq!(trim_decision(9_000, 5_000, interval), None);
        // Clock briefly running backwards: saturating subtraction keeps it
        // dropped instead of underflowing.
        assert_eq!(trim_decision(4_999, 5_000, interval), None);
        assert_eq!(trim_decision(10, u64::MAX, interval), None);
    }

    #[test]
    fn trim_due_distinguishes_manual_from_automatic() {
        let interval = TRIM_MIN_INTERVAL_MS;
        // First automatic call with no previous timestamp: due.
        assert!(trim_due(false, 0, 0, interval));
        // Automatic call inside the window after a real previous call: dropped.
        assert!(!trim_due(false, 1_000, 500, interval));
        // Manual call inside that same window: still runs.
        assert!(trim_due(true, 1_000, 500, interval));
        // A manual call records its timestamp at 1000; the automatic call
        // right after it is still throttled away.
        assert!(!trim_due(false, 1_100, 1_000, interval));
        // Automatic call after the whole window has passed: due again.
        assert!(trim_due(false, 6_000, 1_000, interval));
    }
}

// ---- Floating lyrics overlay window helpers (Windows) -------------------

/// Styles a GPUI window as a borderless, transparent, non-activating topmost
/// overlay. Locked overlays add `WS_EX_TRANSPARENT` so mouse input falls
/// through to whatever is underneath. Must run on the UI thread.
#[cfg(windows)]
pub fn style_floating_window(hwnd: isize, locked: bool, _topmost_level: u8) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::*;
    if hwnd == 0 {
        return;
    }
    let h = HWND(hwnd as *mut core::ffi::c_void);
    unsafe {
        let old_style = GetWindowLongPtrW(h, GWL_STYLE) as u32;
        let remove = (WS_CAPTION.0 | WS_THICKFRAME.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0
            | WS_MAXIMIZEBOX.0 | WS_POPUPWINDOW.0 | WS_BORDER.0 | WS_DLGFRAME.0) as u32;
        let style = (old_style & !remove) | WS_POPUP.0 | WS_CLIPSIBLINGS.0 | WS_CLIPCHILDREN.0;
        SetWindowLongPtrW(h, GWL_STYLE, style as isize);

        let old_ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let remove_ex = (WS_EX_APPWINDOW.0 | WS_EX_WINDOWEDGE.0 | WS_EX_DLGMODALFRAME.0
            | WS_EX_CLIENTEDGE.0 | WS_EX_STATICEDGE.0 | WS_EX_TRANSPARENT.0) as u32;
        let mut ex = old_ex & !remove_ex;
        ex |= WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0 | WS_EX_NOACTIVATE.0;
        if locked {
            // Hit-testing answers HTTRANSPARENT: clicks, wheel and hover go to
            // the window underneath while the lyrics stay visible.
            ex |= WS_EX_TRANSPARENT.0;
        }
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex as isize);

        let topmost = HWND(-1isize as *mut core::ffi::c_void);
        let _ = SetWindowPos(
            h,
            Some(topmost),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
        );
    }
}

#[cfg(not(windows))]
pub fn style_floating_window(_hwnd: isize, _locked: bool, _topmost_level: u8) {}

/// Re-asserts topmost z-order without moving, resizing or taking focus.
#[cfg(windows)]
pub fn raise_floating_window(hwnd: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::*;
    if hwnd == 0 {
        return;
    }
    let h = HWND(hwnd as *mut core::ffi::c_void);
    let topmost = HWND(-1isize as *mut core::ffi::c_void);
    unsafe {
        let _ = SetWindowPos(
            h,
            Some(topmost),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }
}

#[cfg(not(windows))]
pub fn raise_floating_window(_hwnd: isize) {}

/// Makes a regular window ignore mouse input (Folia-style click-through).
/// Toggled off by the app's global Ctrl+Alt+P chord or when leaving the stage.
#[cfg(windows)]
pub fn set_window_click_through(hwnd: isize, on: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::*;
    if hwnd == 0 {
        return;
    }
    let h = HWND(hwnd as *mut core::ffi::c_void);
    unsafe {
        let old = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let next = if on { old | WS_EX_TRANSPARENT.0 } else { old & !WS_EX_TRANSPARENT.0 };
        if next != old {
            SetWindowLongPtrW(h, GWL_EXSTYLE, next as isize);
            let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        }
    }
}

#[cfg(not(windows))]
pub fn set_window_click_through(_hwnd: isize, _on: bool) {}

/// True while Ctrl+Alt+P is held anywhere on the desktop.
#[cfg(windows)]
pub fn click_through_combo_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU};
    unsafe {
        let ctrl = (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
        let alt = (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
        let p = (GetAsyncKeyState(0x50) as u16 & 0x8000) != 0;
        ctrl && alt && p
    }
}

#[cfg(not(windows))]
pub fn click_through_combo_down() -> bool {
    false
}

/// Shows or hides a window without activating it. Used for the small unlock
/// hotzone that only exists while the overlay is locked.
#[cfg(windows)]
pub fn show_floating_window(hwnd: isize, show: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::*;
    if hwnd == 0 {
        return;
    }
    unsafe {
        let _ = ShowWindow(
            HWND(hwnd as *mut core::ffi::c_void),
            if show { SW_SHOWNOACTIVATE } else { SW_HIDE },
        );
    }
}

#[cfg(not(windows))]
pub fn show_floating_window(_hwnd: isize, _show: bool) {}

/// Places the unlock hotzone centred on the hidden toolbar's band inside the
/// overlay (anchor is in logical overlay coordinates), scaled for the overlay's
/// DPI. Hidden while the overlay is unlocked.
#[cfg(windows)]
pub fn place_floating_hotzone(
    overlay: isize,
    hotzone: isize,
    anchor_x: f32,
    anchor_y: f32,
    logical_size: f32,
    visible: bool,
) {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::*;
    if hotzone == 0 {
        return;
    }
    let hot = HWND(hotzone as *mut core::ffi::c_void);
    if !visible || overlay == 0 {
        unsafe {
            let _ = ShowWindow(hot, SW_HIDE);
        }
        return;
    }
    let ov = HWND(overlay as *mut core::ffi::c_void);
    let mut rect = RECT::default();
    unsafe {
        if GetWindowRect(ov, &mut rect).is_err() {
            return;
        }
        let dpi = GetDpiForWindow(ov).max(96) as f32;
        let scale = dpi / 96.0;
        // The unlock icon always sits in the exact centre of the toolbar band,
        // so its screen position is predictable regardless of overlay size.
        let size = (logical_size * scale).round().clamp(16.0, 96.0) as i32;
        let centre_x = rect.left as f32 + anchor_x * scale;
        let centre_y = rect.top as f32 + anchor_y * scale;
        let x = (centre_x - size as f32 / 2.0).round() as i32;
        let y = (centre_y - size as f32 / 2.0).round() as i32;
        let topmost = HWND(-1isize as *mut core::ffi::c_void);
        let _ = SetWindowPos(
            hot,
            Some(topmost),
            x,
            y,
            size,
            size,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

#[cfg(not(windows))]
pub fn place_floating_hotzone(
    _overlay: isize,
    _hotzone: isize,
    _anchor_x: f32,
    _anchor_y: f32,
    _logical_size: f32,
    _visible: bool,
) {}

/// Resizes and/or moves an overlay in physical screen pixels.
#[cfg(windows)]
pub fn move_floating_window(hwnd: isize, x: i32, y: i32, w: i32, h: i32) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::*;
    if hwnd == 0 {
        return;
    }
    let hwnd = HWND(hwnd as *mut core::ffi::c_void);
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            x,
            y,
            w,
            h,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
        );
    }
}

#[cfg(not(windows))]
pub fn move_floating_window(_hwnd: isize, _x: i32, _y: i32, _w: i32, _h: i32) {}

/// Whether the primary mouse button is currently held (used by the floating
/// overlay's gesture poller so drags keep tracking outside the window rect).
#[cfg(windows)]
pub fn primary_mouse_button_down() -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn GetAsyncKeyState(key: i32) -> i16;
    }
    unsafe { (GetAsyncKeyState(0x01) as u16 & 0x8000) != 0 }
}

#[cfg(not(windows))]
pub fn primary_mouse_button_down() -> bool {
    false
}
/// While dragging/resizing a frameless overlay, capture the mouse so moves
/// and the button-up are still delivered after the pointer leaves the window.
#[cfg(windows)]
pub fn capture_floating_mouse(hwnd: isize) {
    #[link(name = "user32")]
    extern "system" {
        fn SetCapture(window: isize) -> isize;
    }
    if hwnd != 0 {
        unsafe {
            let _ = SetCapture(hwnd);
        }
    }
}

#[cfg(not(windows))]
pub fn capture_floating_mouse(_hwnd: isize) {}

#[cfg(windows)]
pub fn release_floating_mouse() {
    #[link(name = "user32")]
    extern "system" {
        fn ReleaseCapture() -> i32;
    }
    unsafe {
        let _ = ReleaseCapture();
    }
}

#[cfg(not(windows))]
pub fn release_floating_mouse() {}
/// The overlay's outer rect in physical screen pixels.
#[cfg(windows)]
pub fn floating_window_rect(hwnd: isize) -> Option<(i32, i32, i32, i32)> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    if hwnd == 0 {
        return None;
    }
    let mut rect = RECT::default();
    unsafe {
        GetWindowRect(HWND(hwnd as *mut core::ffi::c_void), &mut rect).ok()?;
    }
    Some((rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top))
}

#[cfg(not(windows))]
pub fn floating_window_rect(_hwnd: isize) -> Option<(i32, i32, i32, i32)> {
    None
}

/// Moves/resizes an overlay using logical (DPI-independent) coordinates,
/// scaling by the window's current DPI. Does nothing when the rect already
/// matches, so calling it from settings sync cannot fight a live drag.
#[cfg(windows)]
pub fn set_floating_bounds_logical(hwnd: isize, x: f32, y: f32, width: f32, height: f32) {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::*;
    if hwnd == 0 {
        return;
    }
    let h = HWND(hwnd as *mut core::ffi::c_void);
    unsafe {
        let dpi = GetDpiForWindow(h).max(96) as f32;
        let scale = dpi / 96.0;
        let px = (x * scale).round() as i32;
        let py = (y * scale).round() as i32;
        let pw = (width.max(48.0) * scale).round() as i32;
        let ph = (height.max(32.0) * scale).round() as i32;
        let mut rect = RECT::default();
        if GetWindowRect(h, &mut rect).is_ok() {
            let same = (rect.left - px).abs() <= 1
                && (rect.top - py).abs() <= 1
                && (rect.right - rect.left - pw).abs() <= 1
                && (rect.bottom - rect.top - ph).abs() <= 1;
            if same {
                return;
            }
        }
        let _ = SetWindowPos(
            h,
            None,
            px,
            py,
            pw,
            ph,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
        );
    }
}

#[cfg(not(windows))]
pub fn set_floating_bounds_logical(_hwnd: isize, _x: f32, _y: f32, _w: f32, _h: f32) {}

/// The pointer's position in physical screen pixels. Drag/resize gestures use
/// this instead of window-relative coordinates so moving the window cannot
/// feed back into the delta.
#[cfg(windows)]
pub fn cursor_screen_pos() -> Option<(i32, i32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p).ok()? };
    Some((p.x, p.y))
}

#[cfg(not(windows))]
pub fn cursor_screen_pos() -> Option<(i32, i32)> {
    None
}

/// The overlay's rect converted from physical pixels back to logical desktop
/// units using the window's current DPI (used to persist drag/resize).
#[cfg(windows)]
pub fn floating_window_rect_logical(hwnd: isize) -> Option<(f32, f32, f32, f32)> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    let (l, t, w, h) = floating_window_rect(hwnd)?;
    let dpi = unsafe { GetDpiForWindow(HWND(hwnd as *mut core::ffi::c_void)) }.max(96) as f32;
    let s = 96.0 / dpi;
    Some((l as f32 * s, t as f32 * s, w as f32 * s, h as f32 * s))
}

#[cfg(not(windows))]
pub fn floating_window_rect_logical(_hwnd: isize) -> Option<(f32, f32, f32, f32)> {
    None
}

// ---- Heavy Folia stage window integration --------------------------------
//
// The untouched Folia WebView2 host is a separate top-level window parked
// directly below Jiyin's main window. Two Win32 problems come from that
// arrangement and are solved here on the main window's message path:
//
// 1. Windows paints the non-client thick-frame of the GPUI main window white
//    around the transparent stage ("white border"). While the full-window
//    Folia canvas is active the main window is switched to a borderless
//    WS_POPUP (same outer rect, client fills the whole window); edge resizing,
//    caption dragging and work-area maximization are restored by hand below.
// 2. A separate host process used to follow the main window from a 10 ms
//    polling loop, one or more frames behind, which showed up as smearing and
//    stutter while dragging/resizing. We now mirror the host position from
//    WM_MOVE / WM_SIZE synchronously inside the same input message, so both
//    windows move in the same DWM composition frame.

#[cfg(windows)]
mod stage_window {
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

    const WM_ACTIVATE: u32 = 0x0006;
    const WM_MOVE: u32 = 0x0003;
    const WM_SIZE: u32 = 0x0005;
    const WM_WINDOWPOSCHANGING: u32 = 0x0046;
    const WM_ENTERSIZEMOVE: u32 = 0x0231;
    const WM_EXITSIZEMOVE: u32 = 0x0232;
    const WM_GETMINMAXINFO: u32 = 0x0024;
    const WM_NCDESTROY: u32 = 0x0082;
    const WM_NCHITTEST: u32 = 0x0084;
    const WM_SETICON: u32 = 0x0080;
    const HWND_TOP: isize = 0;

    const GWL_STYLE: i32 = -16;
    const GWL_EXSTYLE: i32 = -20;

    const WS_CAPTION: u32 = 0x00c0_0000;
    const WS_THICKFRAME: u32 = 0x0004_0000;
    const WS_SYSMENU: u32 = 0x0008_0000;
    const WS_MINIMIZEBOX: u32 = 0x0000_0080;
    const WS_MAXIMIZEBOX: u32 = 0x0000_0100;
    const WS_BORDER: u32 = 0x0080_0000;
    const WS_DLGFRAME: u32 = 0x0040_0000;
    const WS_POPUP: u32 = 0x8000_0000;

    const WS_EX_DLGMODALFRAME: u32 = 0x0000_0001;
    const WS_EX_WINDOWEDGE: u32 = 0x0000_0100;
    const WS_EX_CLIENTEDGE: u32 = 0x0000_0200;
    const WS_EX_STATICEDGE: u32 = 0x0002_0000;

    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_FRAMECHANGED: u32 = 0x0020;
    const SWP_NOOWNERZORDER: u32 = 0x0200;

    const HTLEFT: isize = 10;
    const HTRIGHT: isize = 11;
    const HTTOP: isize = 12;
    const HTTOPLEFT: isize = 13;
    const HTTOPRIGHT: isize = 14;
    const HTBOTTOM: isize = 15;
    const HTBOTTOMLEFT: isize = 16;
    const HTBOTTOMRIGHT: isize = 17;

    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    const SUBCLASS_ID: usize = 2;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWCP_DEFAULT: i32 = 0;
    const DWMWCP_DONOTROUND: i32 = 1;
    const DWMWCP_ROUND: i32 = 2;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct WindowPos {
        hwnd: isize,
        insert_after: isize,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        flags: u32,
    }

    #[repr(C)]
    struct MonitorInfo {
        cb_size: u32,
        monitor: Rect,
        work: Rect,
        flags: u32,
    }

    #[repr(C)]
    struct MinMaxInfo {
        reserved_x: i32,
        reserved_y: i32,
        max_size_x: i32,
        max_size_y: i32,
        max_pos_x: i32,
        max_pos_y: i32,
        min_track_x: i32,
        min_track_y: i32,
        max_track_x: i32,
        max_track_y: i32,
    }

    type SubclassProc =
        unsafe extern "system" fn(isize, u32, usize, isize, usize, usize) -> isize;

    #[link(name = "user32")]
    extern "system" {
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
        fn GetClientRect(hwnd: isize, rect: *mut Rect) -> i32;
        fn GetWindowRect(hwnd: isize, rect: *mut Rect) -> i32;
        fn ClientToScreen(hwnd: isize, point: *mut Point) -> i32;
        fn IsWindow(hwnd: isize) -> i32;
        fn IsIconic(hwnd: isize) -> i32;
        fn IsZoomed(hwnd: isize) -> i32;
        fn SendMessageW(hwnd: isize, msg: u32, w_param: usize, l_param: isize) -> isize;
        fn GetClassLongPtrW(hwnd: isize, index: i32) -> isize;
        fn GetDpiForWindow(hwnd: isize) -> u32;
        fn MonitorFromWindow(hwnd: isize, flags: u32) -> isize;
        fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> i32;
    }

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(hwnd: isize, attr: u32, value: *const i32, size: u32) -> i32;
    }

    #[link(name = "comctl32")]
    extern "system" {
        fn SetWindowSubclass(
            window: isize,
            proc: Option<SubclassProc>,
            id: usize,
            data: usize,
        ) -> i32;
        fn RemoveWindowSubclass(window: isize, proc: Option<SubclassProc>, id: usize) -> i32;
        fn DefSubclassProc(window: isize, message: u32, w_param: usize, l_param: isize) -> isize;
    }

    static HOST_HWND: AtomicIsize = AtomicIsize::new(0);
    static BORDERLESS: AtomicBool = AtomicBool::new(false);
    static WATCHED: AtomicIsize = AtomicIsize::new(0);
    static SAVED_STYLE: AtomicIsize = AtomicIsize::new(0);
    static SAVED_EXSTYLE: AtomicIsize = AtomicIsize::new(0);
    static ROUND_CORNERS: AtomicBool = AtomicBool::new(true);

    /// Style bits the borderless main window must keep so Windows still treats
    /// it as a resizable, caption-bearing top-level window:
    ///
    /// - `WS_THICKFRAME` keeps the window sizable. The native sizing loop entered
    ///   from `WM_NCLBUTTONDOWN` (after `WM_NCHITTEST` returns `HTLEFT`/`HTRIGHT`/
    ///   `HTTOP`/`HTBOTTOM` or a corner code) only engages for sizable frames.
    ///   Stripping it along with the caption is the root cause of the broken edge/
    ///   corner resize: the custom hit test returned an edge code, but the system
    ///   never started the size-move loop.
    /// - `WS_SYSMENU` / `WS_MINIMIZEBOX` / `WS_MAXIMIZEBOX` keep the system menu,
    ///   minimize and maximize (and snap layouts) working.
    const BORDERLESS_KEEP: u32 = WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
    /// Bits removed for the borderless look: only the native title bar. The
    /// non-client top is collapsed into the client by the GPUI `WM_NCCALCSIZE`
    /// handler, so no caption strip is painted. The thickframe resize border is
    /// retained but no visible 3D edge is drawn because the edge extended styles
    /// are stripped in `set_borderless`.
    const BORDERLESS_REMOVE: u32 = WS_CAPTION | WS_BORDER | WS_DLGFRAME;

    /// Pure: derive the non-client style for the borderless main window from the
    /// original created style. Keeps the sizable frame and caption buttons; only
    /// drops the native title bar and promotes the window to a `WS_POPUP` frame.
    fn borderless_style(original: u32) -> u32 {
        let kept = original & BORDERLESS_KEEP;
        (original & !BORDERLESS_REMOVE) | kept | WS_POPUP
    }

    /// Pure: decide which resize border/corner, if any, owns a screen point
    /// inside `rect`. Returns `None` for the client area or outside the window.
    /// Split from the unsafe `hit_test` so the band/corner classification can be
    /// unit tested without a real window.
    fn hit_test_border(x: i32, y: i32, rect: &Rect, frame: i32) -> Option<isize> {
        if x < rect.left || x >= rect.right || y < rect.top || y >= rect.bottom {
            return None;
        }
        let frame = frame.max(4);
        let left = x < rect.left + frame;
        let right = x >= rect.right - frame;
        let top = y < rect.top + frame;
        let bottom = y >= rect.bottom - frame;
        match (left, top, right, bottom) {
            (true, true, _, _) => Some(HTTOPLEFT),
            (_, true, true, _) => Some(HTTOPRIGHT),
            (true, _, _, true) => Some(HTBOTTOMLEFT),
            (_, _, true, true) => Some(HTBOTTOMRIGHT),
            (true, _, _, _) => Some(HTLEFT),
            (_, _, true, _) => Some(HTRIGHT),
            (_, true, _, _) => Some(HTTOP),
            (_, _, _, true) => Some(HTBOTTOM),
            _ => None,
        }
    }

    unsafe fn apply_corner(hwnd: isize, preference: i32) {
        if hwnd == 0 {
            return;
        }
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &preference as *const i32,
            std::mem::size_of::<i32>() as u32,
        );
    }

    pub(super) fn set_round(hwnd: isize, round: bool) {
        if hwnd == 0 {
            return;
        }
        ROUND_CORNERS.store(round, Ordering::Release);
        let preference = if round { DWMWCP_ROUND } else { DWMWCP_DONOTROUND };
        unsafe {
            apply_corner(hwnd, preference);
            let host = HOST_HWND.load(Ordering::Acquire);
            if host != 0 && host != hwnd {
                apply_corner(host, preference);
            }
        }
    }

    pub(super) fn watch(hwnd: isize) {
        if hwnd == 0 || WATCHED.load(Ordering::Acquire) == hwnd {
            return;
        }
        WATCHED.store(hwnd, Ordering::Release);
        unsafe {
            SetWindowSubclass(hwnd, Some(stage_subclass), SUBCLASS_ID, 0);
        }
    }

    pub(super) fn set_host(host: isize) {
        let previous = HOST_HWND.swap(host, Ordering::AcqRel);
        if host != 0 {
            let preference = if ROUND_CORNERS.load(Ordering::Acquire) { DWMWCP_ROUND } else { DWMWCP_DONOTROUND };
            unsafe { apply_corner(host, preference); }
        }
        if previous != host && host != 0 {
            // Bring the freshly announced host under the main window right
            // away instead of waiting for the next poll tick. Give it the
            // same icon as the main window so alt-tab/task eyes see Jiyin.
            let main = WATCHED.load(Ordering::Acquire);
            if main != 0 {
                unsafe {
                    let mut icon = GetClassLongPtrW(main, -14);
                    if icon == 0 {
                        icon = GetClassLongPtrW(main, -34);
                    }
                    if icon != 0 {
                        SendMessageW(host, WM_SETICON, 1, icon);
                        SendMessageW(host, WM_SETICON, 0, icon);
                    }
                    align_host_below(main);
                    sync_host(main);
                }
            }
        }
    }

    unsafe fn host_for(main: isize) -> isize {
        let host = HOST_HWND.load(Ordering::Acquire);
        if host == 0 || host == main || IsWindow(host) == 0 {
            0
        } else {
            host
        }
    }

    /// Put the host window directly below the main window in the z-order.
    /// Unlike SetWindowPos(host, HWND_TOP) this never lifts it above an
    /// unrelated foreground window: main is placed first, then host directly
    /// after main, both inside the same message.
    unsafe fn align_host_below(main: isize) {
        let host = host_for(main);
        if host == 0 {
            return;
        }
        let _ = SetWindowPos(
            host,
            main,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }

    /// Called when the main window is activated. Windows raises the main
    /// window to the top of its band but knows nothing about our separate
    /// WebView2 host, which used to stay behind the previously active app and
    /// then be re-anchored on the next timer tick, covering that app with a
    /// dark Folia rectangle. Raise both together, main on top.
    unsafe fn raise_pair(main: isize) {
        let host = host_for(main);
        let _ = SetWindowPos(
            main,
            HWND_TOP,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        if host != 0 {
            let _ = SetWindowPos(
                host,
                main,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }

    /// Move the host to the proposed bounds *before* Windows applies a move
    /// to the main window (WM_WINDOWPOSCHANGING arrives ahead of WM_MOVE), so
    /// both windows are submitted to DWM in the same composition frame during
    /// a drag instead of the host trailing one frame behind with a smeared
    /// transparent gap.
    unsafe fn premove_host(main: isize, l_param: isize) {
        let host = host_for(main);
        if host == 0 || l_param == 0 || IsIconic(main) != 0 {
            return;
        }
        let wp = &*(l_param as *const WindowPos);
        if wp.flags & SWP_NOMOVE != 0 && wp.flags & SWP_NOSIZE != 0 {
            return;
        }
        if wp.flags & SWP_NOSIZE == 0 && (wp.cx <= 0 || wp.cy <= 0) {
            return;
        }
        let mut wr = Rect::default();
        let mut cr = Rect::default();
        let mut origin = Point::default();
        if GetWindowRect(main, &mut wr) == 0
            || GetClientRect(main, &mut cr) == 0
            || ClientToScreen(main, &mut origin) == 0
        {
            return;
        }
        let offx = origin.x - wr.left;
        let offy = origin.y - wr.top;
        let fx = (wr.right - wr.left) - (cr.right - cr.left);
        let fy = (wr.bottom - wr.top) - (cr.bottom - cr.top);
        let mut hr = Rect::default();
        if GetWindowRect(host, &mut hr) == 0 {
            return;
        }
        let nx = if wp.flags & SWP_NOMOVE != 0 { hr.left } else { wp.x + offx };
        let ny = if wp.flags & SWP_NOMOVE != 0 { hr.top } else { wp.y + offy };
        let nw = if wp.flags & SWP_NOSIZE != 0 {
            (hr.right - hr.left).max(1)
        } else {
            (wp.cx - fx).max(1)
        };
        let nh = if wp.flags & SWP_NOSIZE != 0 {
            (hr.bottom - hr.top).max(1)
        } else {
            (wp.cy - fy).max(1)
        };
        if nx == hr.left && ny == hr.top && nw == hr.right - hr.left && nh == hr.bottom - hr.top {
            return;
        }
        let _ = SetWindowPos(
            host,
            0,
            nx,
            ny,
            nw,
            nh,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }

    pub(super) fn set_borderless(hwnd: isize, on: bool) {
        if hwnd == 0 {
            return;
        }
        if on {
            if BORDERLESS.swap(true, Ordering::AcqRel) {
                return;
            }
            unsafe {
                let old_style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
                SAVED_STYLE.store(old_style as isize, Ordering::Release);
                let style = borderless_style(old_style);
                SetWindowLongPtrW(hwnd, GWL_STYLE, style as isize);

                let old_ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
                SAVED_EXSTYLE.store(old_ex as isize, Ordering::Release);
                let ex = old_ex
                    & !(WS_EX_WINDOWEDGE
                        | WS_EX_CLIENTEDGE
                        | WS_EX_DLGMODALFRAME
                        | WS_EX_STATICEDGE);
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
                let _ = SetWindowPos(
                    hwnd,
                    0,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
                let preference = if ROUND_CORNERS.load(Ordering::Acquire) { DWMWCP_ROUND } else { DWMWCP_DONOTROUND };
                apply_corner(hwnd, preference);
            }
        } else {
            if !BORDERLESS.swap(false, Ordering::AcqRel) {
                return;
            }
            unsafe {
                let style = SAVED_STYLE.swap(0, Ordering::AcqRel);
                let ex = SAVED_EXSTYLE.swap(0, Ordering::AcqRel);
                if style != 0 {
                    SetWindowLongPtrW(hwnd, GWL_STYLE, style);
                }
                if ex != 0 {
                    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
                }
                let _ = SetWindowPos(
                    hwnd,
                    0,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
                // Hand the ordinary framed window back to the system default.
                apply_corner(hwnd, DWMWCP_DEFAULT);
            }
        }
    }

    unsafe fn sync_host(main: isize) {
        let host = HOST_HWND.load(Ordering::Acquire);
        if host == 0 || host == main || IsWindow(host) == 0 {
            return;
        }
        let mut rc = Rect::default();
        if GetClientRect(main, &mut rc) == 0 {
            return;
        }
        let mut origin = Point::default();
        if ClientToScreen(main, &mut origin) == 0 {
            return;
        }
        let w = (rc.right - rc.left).max(1);
        let h = (rc.bottom - rc.top).max(1);
        let _ = SetWindowPos(main, 0, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010);
        let _ = SetWindowPos(
            host,
            main,
            origin.x,
            origin.y,
            w,
            h,
            SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }

    /// Edge/corner hit test for the borderless stage window. Returns None to
    /// let GPUI's own hit testing (drag region, buttons, etc.) handle the point.
    unsafe fn hit_test(hwnd: isize, l_param: isize) -> Option<isize> {
        if IsZoomed(hwnd) != 0 {
            return None;
        }
        let mut rc = Rect::default();
        if GetWindowRect(hwnd, &mut rc) == 0 {
            return None;
        }
        let x = (l_param & 0xffff) as i16 as i32;
        let y = ((l_param >> 16) & 0xffff) as i16 as i32;
        let dpi = GetDpiForWindow(hwnd).max(96);
        let frame = ((dpi as f32 * 8.0 / 96.0).round() as i32).max(4);
        hit_test_border(x, y, &rc, frame)
    }

    unsafe fn clamp_maximize(hwnd: isize, l_param: isize) {
        if l_param == 0 {
            return;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if monitor == 0 {
            return;
        }
        let mut info = MonitorInfo {
            cb_size: std::mem::size_of::<MonitorInfo>() as u32,
            monitor: Rect::default(),
            work: Rect::default(),
            flags: 0,
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return;
        }
        let mmi = l_param as *mut MinMaxInfo;
        (*mmi).max_pos_x = info.work.left - info.monitor.left;
        (*mmi).max_pos_y = info.work.top - info.monitor.top;
        (*mmi).max_size_x = info.work.right - info.work.left;
        (*mmi).max_size_y = info.work.bottom - info.work.top;
    }

    unsafe extern "system" fn stage_subclass(
        hwnd: isize,
        message: u32,
        w_param: usize,
        l_param: isize,
        _id: usize,
        _data: usize,
    ) -> isize {
        match message {
            WM_NCDESTROY => {
                if WATCHED.load(Ordering::Acquire) == hwnd {
                    WATCHED.store(0, Ordering::Release);
                }
                BORDERLESS.store(false, Ordering::Release);
                HOST_HWND.store(0, Ordering::Release);
                RemoveWindowSubclass(hwnd, Some(stage_subclass), SUBCLASS_ID);
            }
            WM_GETMINMAXINFO if BORDERLESS.load(Ordering::Acquire) => {
                clamp_maximize(hwnd, l_param);
            }
            WM_NCHITTEST if BORDERLESS.load(Ordering::Acquire) => {
                if let Some(hit) = hit_test(hwnd, l_param) {
                    return hit;
                }
            }
            WM_MOVE | WM_SIZE => {
                let result = DefSubclassProc(hwnd, message, w_param, l_param);
                if HOST_HWND.load(Ordering::Acquire) != 0 {
                    sync_host(hwnd);
                }
                return result;
            }
            WM_WINDOWPOSCHANGING => {
                premove_host(hwnd, l_param);
                return DefSubclassProc(hwnd, message, w_param, l_param);
            }
            WM_ACTIVATE => {
                let result = DefSubclassProc(hwnd, message, w_param, l_param);
                let active = (w_param & 0xffff) as u32;
                if active == 1 || active == 2 {
                    raise_pair(hwnd);
                } else if HOST_HWND.load(Ordering::Acquire) != 0 {
                    align_host_below(hwnd);
                }
                return result;
            }
            WM_ENTERSIZEMOVE => {
                if HOST_HWND.load(Ordering::Acquire) != 0 {
                    align_host_below(hwnd);
                    sync_host(hwnd);
                }
            }
            WM_EXITSIZEMOVE => {
                if HOST_HWND.load(Ordering::Acquire) != 0 {
                    sync_host(hwnd);
                }
            }
            _ => {}
        }
        DefSubclassProc(hwnd, message, w_param, l_param)
    }

    #[cfg(test)]
    mod pure_tests {
        use super::*;

        /// The style GPUI opens the main window with (see the Windows window
        /// creation code): system menu, sizable frame, min/max boxes, caption,
        /// sibling clipping.
        fn original_created_style() -> u32 {
            WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_CAPTION
        }

        #[test]
        fn borderless_style_keeps_sizable_frame_and_caption_buttons() {
            let style = borderless_style(original_created_style());

            // Root-cause regression guard: the sizable frame must survive so the
            // native resize size-move loop still engages on edge/corner press.
            assert_ne!(style & WS_THICKFRAME, 0, "WS_THICKFRAME must be retained");
            assert_ne!(style & WS_SYSMENU, 0, "WS_SYSMENU must be retained");
            assert_ne!(style & WS_MINIMIZEBOX, 0, "WS_MINIMIZEBOX must be retained");
            assert_ne!(style & WS_MAXIMIZEBOX, 0, "WS_MAXIMIZEBOX must be retained");

            // The native title bar and static edge bits are dropped for the
            // borderless look; the non-client top is collapsed by NCCALCSIZE.
            assert_eq!(style & WS_CAPTION, 0, "WS_CAPTION must be removed");
            assert_eq!(style & WS_BORDER, 0, "WS_BORDER must be removed");
            assert_eq!(style & WS_DLGFRAME, 0, "WS_DLGFRAME must be removed");

            assert_ne!(style & WS_POPUP, 0, "WS_POPUP must be set");
        }

        #[test]
        fn borderless_style_differs_from_old_thickframe_stripping_formula() {
            let original = original_created_style();
            let fixed = borderless_style(original);
            // The previous buggy formula stripped WS_THICKFRAME together with the
            // caption, which disabled the system resize loop.
            let old_buggy = (original & !(WS_CAPTION | WS_THICKFRAME)) | WS_POPUP;
            assert_eq!(old_buggy & WS_THICKFRAME, 0, "old formula dropped the frame");
            assert_ne!(fixed & WS_THICKFRAME, 0, "fixed formula keeps the frame");
        }

        #[test]
        fn hit_test_border_classifies_edges_and_corners() {
            let rect = Rect { left: 100, top: 200, right: 900, bottom: 600 };
            let frame = 8;

            // Client area.
            assert_eq!(hit_test_border(500, 400, &rect, frame), None);

            // Plain edges.
            assert_eq!(hit_test_border(102, 400, &rect, frame), Some(HTLEFT));
            assert_eq!(hit_test_border(895, 400, &rect, frame), Some(HTRIGHT));
            assert_eq!(hit_test_border(500, 202, &rect, frame), Some(HTTOP));
            assert_eq!(hit_test_border(500, 595, &rect, frame), Some(HTBOTTOM));

            // Corners win over the adjacent edge bands.
            assert_eq!(hit_test_border(102, 202, &rect, frame), Some(HTTOPLEFT));
            assert_eq!(hit_test_border(895, 202, &rect, frame), Some(HTTOPRIGHT));
            assert_eq!(hit_test_border(102, 595, &rect, frame), Some(HTBOTTOMLEFT));
            assert_eq!(hit_test_border(895, 595, &rect, frame), Some(HTBOTTOMRIGHT));
        }

        #[test]
        fn hit_test_border_rejects_outside_points() {
            let rect = Rect { left: 100, top: 200, right: 900, bottom: 600 };
            let frame = 8;

            // Outside every side must fall back to GPUI/client hit testing.
            assert_eq!(hit_test_border(99, 400, &rect, frame), None);
            assert_eq!(hit_test_border(900, 400, &rect, frame), None);
            assert_eq!(hit_test_border(500, 199, &rect, frame), None);
            assert_eq!(hit_test_border(500, 600, &rect, frame), None);
            assert_eq!(hit_test_border(50, 150, &rect, frame), None);
        }

        #[test]
        fn hit_test_border_floors_frame_width() {
            let rect = Rect { left: 100, top: 200, right: 900, bottom: 600 };
            // A frame width of 0/negative must clamp to the 4px minimum band.
            assert_eq!(hit_test_border(101, 400, &rect, 0), Some(HTLEFT));
            assert_eq!(hit_test_border(899, 400, &rect, -1), Some(HTRIGHT));
            // Center still resolves to the client even with a clamped band.
            assert_eq!(hit_test_border(500, 400, &rect, 0), None);
        }
    }
}

/// Installs the heavy-stage window message hook on the main window (once).
pub fn watch_stage_window(hwnd: isize) {
    #[cfg(windows)]
    {
        stage_window::watch(hwnd);
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
    }
}

/// Tells the main window which top-level HWND is the current Folia host so
/// move/resize messages can mirror it synchronously. Pass 0 when unmounted.
pub fn set_stage_host_window(hwnd: isize) {
    #[cfg(windows)]
    {
        stage_window::set_host(hwnd);
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
    }
}

/// Switches the main window between the normal framed GPUI window and the
/// borderless WS_POPUP used while the full-window Folia canvas is visible.
pub fn set_stage_borderless(hwnd: isize, on: bool) {
    #[cfg(windows)]
    {
        stage_window::set_borderless(hwnd, on);
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd, on);
    }
}

/// Rounds (or squares) the borderless heavy-stage main window and its WebView2
/// host window together, using DWM's window corner preference.
pub fn set_stage_round(hwnd: isize, round: bool) {
    #[cfg(windows)]
    {
        stage_window::set_round(hwnd, round);
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd, round);
    }
}