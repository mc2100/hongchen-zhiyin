//! Leaf state grouped off [`super::AppView`]. These structs hold the parts of
//! the window state that are used only inside `app_view/`. Fields keep the
//! exact defaults and lifetimes they had as direct `AppView` fields; moving
//! them changes layout only, not behaviour, timing, conditions or rendering.

use std::time::Instant;

use gpui_kit::AnyWindowHandle;

/// Heavy Folia stage host lifecycle and main-window transparency state.
///
/// Fields that the `now_playing/`, `light_stage` or `floating` consumer
/// modules read or write directly are deliberately kept on `AppView`; this
/// struct only groups the state that stays inside `app_view/`.
pub(crate) struct StageUi {
    /// The host must be stopped, but only after the next opaque GPUI frame
    /// has covered it.
    pub(crate) heavy_stop_pending: bool,
    /// When the listener last left the Stage pane while keeping heavy stage
    /// enabled; the host stays warm (hidden, RAF paused) for a grace period.
    pub(crate) heavy_warm_since: Option<Instant>,
    /// Prewarming is suppressed until the user opens Stage again, after a
    /// prewarm host sat parked past the grace period.
    pub(crate) prewarm_suppressed: bool,
    /// When the cold host was first uncovered; the opaque veil covers its
    /// white default surface until the first composited frame arrives.
    pub(crate) heavy_veil_since: Option<Instant>,
    /// True once that first reveal veil finished; warm pane returns need no
    /// veil and show the parked Folia frame immediately.
    pub(crate) heavy_host_revealed: bool,
    /// Last heavy-stage frame version painted, so the ticker only redraws
    /// when the mounted runtime published a new frame.
    pub(crate) stage_frame_seen: u64,
    /// Real Folia WebView2 heavy stage runtime (only mounted while visible).
    pub(crate) folia_stage: crate::folia_stage::FoliaStageRuntime,
    /// Whether the DWM composition attribute is currently in transparent
    /// mode. Turned on early and off one opaque frame late so the transition
    /// never exposes the desktop or a black frame between attribute changes.
    pub(crate) transparent_appearance: bool,
    /// Remaining opaque frames still owed before the transparent appearance
    /// may be restored.
    pub(crate) opaque_cover_frames: u8,
    /// Last rounded-corner preference applied to the borderless heavy stage.
    pub(crate) stage_round_applied: Option<bool>,
    /// Whether WS_EX_TRANSPARENT is currently applied to the main window.
    pub(crate) click_through_applied: bool,
    /// Last time the parked (prewarm) heavy host was fed telemetry. While it
    /// sits behind the opaque window nothing consumes 120 Hz clock/spectrum
    /// pushes, so they are throttled to a keep-alive cadence instead of
    /// serialising JSON and waking the SSE writer every frame.
    pub(crate) warm_publish_at: Option<Instant>,
}

/// Now Playing open/pull animation and cover gesture animation state that is
/// only touched inside `app_view/`. The gesture fields consumed directly by
/// `now_playing/` and `light_stage/` stay on `AppView`.
pub(crate) struct NpGesture {
    /// Whether the open animation has started; the open/close easing reads it.
    pub(crate) now_anim_open: bool,
    /// Generation of the open animation, invalidating settled animation
    /// caches when a new one begins.
    pub(crate) now_anim_gen: u64,
    /// Generation for the cover glare settling animation.
    pub(crate) cover_shine_gen: u64,
    /// Spring velocity of the cover sliding in from the side on song change.
    pub(crate) cover_enter_v: f32,
    /// Generation for the cover slide-in spring.
    pub(crate) cover_enter_gen: u64,
    /// The song the cover showed last, to tell which way the next one slides
    /// in from.
    pub(crate) cover_track: Option<u64>,
    /// The song position the cover showed last.
    pub(crate) cover_at: i32,
    /// Whether the pointer is inside the Now Playing window.
    pub(crate) np_pointer_in: bool,
}

/// Floating lyrics overlay window lifecycle: the overlay window, its tiny
/// unlock hotzone, their raw Win32 handles, and whether a deferred open is in
/// flight. Grouped here so `floating/` only touches this one sub-state instead
/// of five loose `AppView` fields.
pub(crate) struct FloatingUi {
    pub(crate) overlay: Option<AnyWindowHandle>,
    pub(crate) unlock: Option<AnyWindowHandle>,
    pub(crate) overlay_hwnd: Option<isize>,
    pub(crate) unlock_hwnd: Option<isize>,
    pub(crate) opening: bool,
}

impl FloatingUi {
    pub(crate) const fn new() -> Self {
        Self {
            overlay: None,
            unlock: None,
            overlay_hwnd: None,
            unlock_hwnd: None,
            opening: false,
        }
    }
}

/// Plugins page UI state (community list, beautify packs, Folia mods, install
/// dialog) that is only touched inside `app_view/`. State read or written by
/// `plugins.rs` and the settings pages stays on `AppView`.
pub(crate) struct PluginsUi {
    /// Whether the Plugins page shows the community's plugins instead of the
    /// installed ones.
    pub(crate) plugins_community: bool,
    /// Whether the Plugins page shows the Built-in Beautify packs tab.
    pub(crate) plugins_beautify: bool,
    /// Whether the beautify index finished loading.
    pub(crate) beautify_loaded: bool,
    /// Last beautify index error message.
    pub(crate) beautify_error: String,
    /// Last Folia market index error message.
    pub(crate) folia_market_error: String,
    /// Online community section fold state.
    pub(crate) plugins_community_folded: bool,
    /// Online beautify section fold state.
    pub(crate) plugins_beautify_folded: bool,
    /// Whether the community list has more pages to load.
    pub(crate) community_more: bool,
    /// Whether the community list has answered at least once.
    pub(crate) community_loaded: bool,
    /// Generation of the latest community query, so an older answer cannot
    /// land.
    pub(crate) community_generation: u64,
    /// Why the last plugin install did not work.
    pub(crate) plugin_install_error: String,
    /// A plugin downloaded or read and not installed yet, shown in the
    /// dialog for the listener to allow.
    pub(crate) plugin_pending: Option<jiyin_plugin::Pending>,
    /// Plugins just installed, taken in on the next draw when a window is at
    /// hand to make their fields.
    pub(crate) pending_plugins: Vec<String>,
    /// Whether the install dialog is open.
    pub(crate) plugin_dialog_open: bool,
    /// Whether the dialog asks for a GitHub repository.
    pub(crate) plugin_dialog_github: bool,
    /// The plugin being asked about removing: its ID and name.
    pub(crate) deleting_plugin: Option<(String, String)>,
}
