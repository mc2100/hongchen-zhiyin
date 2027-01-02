//! The window's state and its content pane: which source is showing, which
//! page, and what the source answered for it.


mod actions;
mod dialogs;
mod layout;
mod matrix;
pub(crate) mod contract;
mod state;
pub(crate) use contract::UiMessage;
mod topbar;

pub(crate) use dialogs::{DeletingDialog, NamingDialog, SignInDialog};
#[cfg(test)]
pub(crate) use layout::{edge_step, np_covers, page_extra, scroll_edges};
#[cfg(test)]
pub(crate) use matrix::{MATRIX_CONTROLS, MATRIX_THEMES, matrix_state_fill, matrix_state_text, matrix_theme};
pub(crate) use topbar::window_controls;

use crate::page_cache::{liked_changes, ListsCache, PageCache, PageKey};
use crate::settings::{Appearance, Language, PlayerStyle, Quality, Settings};
use crate::updates::{self, UpdateState};
use crate::{
    home, i18n, now_playing, player_bar, sidebar, song_file_name, Route, TOP_BAR_HEIGHT,
};
use crate::components::ControlState;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_core::{
    Account, AlbumList, AlbumPage, ArtistPage, Browse, Comment, Info, Link, Page, Playback, Playlist,
    SearchKind, SearchResult, Section, Show, ShowPage, SignInPrompt, Source, SourceError,
    SourceErrorKind, Station, Track,
};
use jiyin_player::Player;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A source's text setting, and the field the listener types it in.
pub(crate) struct SettingInput {
    pub source: usize,
    pub key: String,
    pub input: Entity<InputState>,
}


/// Where the Now Playing cover is being dragged from, and how far it has
/// moved across, as `coverState` in `ui_cover.go` follows a drag.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CoverDrag {
    pub start: f32,
    pub offset: f32,
    pub velocity: f32,
    pub last_offset: f32,
    pub last: Instant,
}


/// Where the wall is dragged from, and where it was scrolled to then, as
/// `wallState` in `ui_wall.go` follows the pointer.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WallDrag {
    pub start_x: f32,
    pub start_y: f32,
    pub origin_x: f32,
    pub origin_y: f32,
    pub moved: bool,
}


/// What checking a plugin's GitHub repository for a newer version came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PluginCheck {
    Checking,
    UpToDate,
    Failed,
}


/// A source setting being edited: what the source last held, what is typed
/// for it now, and whether keeping it is on its way or failed, as
/// `settingEdit` in `ui_source_settings.go` holds it.
#[derive(Clone, Debug, Default)]
pub(crate) struct SettingEdit {
    pub source: String,
    pub value: String,
    pub saving: bool,
    pub failed: bool,
}


/// The plugin detail panel shown before installing something from an online
/// shop tab: full description, link(s), optional cover, and the confirm button.
#[derive(Clone)]
pub(crate) struct PluginDetail {
    /// 1 = audio/script plugin (GitHub repo), 2 = beautify pack, 3 = Folia stage mod.
    pub kind: u8,
    pub id: String,
    pub name: String,
    pub author: String,
    pub version: String,
    pub description: String,
    pub links: Vec<(String, String)>,
    pub cover: String,
    pub repo: String,
}


/// What a source answered for the page showing.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) enum PageData {
    Browse(Browse),
    Album(AlbumPage),
    Artist(ArtistPage),
    Playlist(Playlist),
    Search(SearchResult),
    SavedAlbums(AlbumList),
    Liked(Page),
    Shows(Vec<Show>),
    Show(ShowPage),
    Stations(Vec<Station>),
}


pub struct AppView {
    pub(crate) sources: Vec<Arc<dyn Source>>,
    /// What each source introduced itself as, asked once rather than every
    /// frame: a plugin translates its name, its navigation and its settings,
    /// which is work the views should not do as they draw.
    pub(crate) infos: Vec<Info>,
    pub(crate) player: Player,
    pub(crate) active: usize,
    pub(crate) route: Route,
    pub(crate) page: Option<PageData>,
    pub(crate) loading: bool,
    /// A source is taking in folders the listener just chose, by its index.
    pub(crate) scanning_music: Vec<bool>,
    pub(crate) error: String,
    /// The pages before this one, the last first.
    history: Vec<Route>,
    /// The pages back left.
    forward: Vec<Route>,
    /// Which of an artist's page lists: their songs, or their albums.
    pub(crate) artist_tab: usize,
    /// The Now Playing page covers the window.
    pub(crate) now_playing: bool,
    /// Heavy Folia stage host lifecycle and transparency state used only in
    /// `app_view/`.
    pub(crate) stage: state::StageUi,
    /// Now Playing / cover gesture animation state used only in `app_view/`.
    pub(crate) np_gesture: state::NpGesture,
    /// Plugins page UI state used only in `app_view/`.
    pub(crate) plugins: state::PluginsUi,
    /// How far Now Playing is open, from 0 to 1, as `npT` in
    /// `ui_nowplaying.go` holds it; and how far it is pulled down, whether
    /// the pointer holds it, how fast it last moved and the last sample, as
    /// `npShift` and `npPull` hold them there.
    pub(crate) now_t: f32,
    pub(crate) now_pull: f32,
    pub(crate) now_pull_start: Option<f32>,
    pub(crate) now_held: bool,
    pub(crate) now_pull_last: Option<(std::time::Instant, f32)>,
    pub(crate) now_pull_v: f32,
    /// The cover being dragged across to change the song, while it is dragged.
    pub(crate) cover_drag: Option<CoverDrag>,
    /// Where the cover springs back after a short drag is let go, its
    /// offset and speed, as the cover's swing settles it in `ui_cover.go`.
    pub(crate) cover_spring: Option<(f32, f32)>,
    pub(crate) cover_spring_gen: u64,
    /// How far two fingers have swiped across the cover, as `swipe` in
    /// `ui_cover.go` gathers a trackpad's travel until it rests.
    pub(crate) cover_swipe: f32,
    pub(crate) cover_swipe_gen: u64,
    /// The glare on the cover under the pointer, how bright it is (0 to 1)
    /// and where the pointer is on the cover, as `shine`, `gx` and `gy` in
    /// `ui_cover.go` have them.
    pub(crate) cover_shine: f32,
    pub(crate) cover_pointer: (f32, f32),
    pub(crate) cover_origin: Option<Point<Pixels>>,
    /// Where the cover enters from when the song changes, a fraction of
    /// its width, positive from the right and negative from the left,
    /// springing to rest, as `coverSlide` in `ui_cover.go` brings it in.
    pub(crate) cover_enter: f32,
    /// Whether the pointer is in the Now Playing window, and how far its
    /// tabs and close button have faded in or out, as `reveal` in
    /// `ui_nowplaying.go` shows them only while it is.
    pub(crate) np_reveal: f32,
    pub(crate) np_reveal_gen: u64,
    /// Last pointer movement inside Now Playing, for immersive auto-hide.
    pub(crate) np_move_at: std::time::Instant,
    /// User picked the Stage tab while the heavy stage is enabled, but its
    /// WebView2 host is still warming up. Keep the old pane (Lyrics or the
    /// light stage) on screen until the host reports its first painted frame,
    /// then commit `now_pane = Stage` and turn the window transparent in the
    /// same frame — no dark placeholder and no loading-label flash.
    pub(crate) pending_heavy_stage: bool,
    /// Raw Win32 handle of the main window, for click-through toggling.
    pub(crate) main_hwnd: isize,
    /// How far the page's scroll edges have faded in, as `edgeShown` in
    /// `ui_main.go` shows them over 180 ms while content lies under a bar
    /// or the pointer is over the top strip.
    pub(crate) edge_top: f32,
    pub(crate) edge_bottom: f32,
    pub(crate) top_bar_hovered: bool,
    pub(crate) edge_gen: u64,
    pub(crate) edge_animating: bool,
    pub(crate) edge_target: (f32, f32),
    /// Which pane it shows beside its cover.
    pub(crate) now_pane: now_playing::NowPane,
    /// Mounted heavy player-stage runtime (off = no thread, no buffers).
    pub(crate) stage_host: crate::stage_effects::StageHost,
    /// Where the words are scrolled, and the line they were brought to.
    pub(crate) lyrics_pane_view: Entity<now_playing::LyricsPaneView>,
    /// Independent child entity that paints the bottom player bar from
    /// `contract::PlayerBarSnapshot` and owns its volume popover state.
    pub(crate) player_bar_view: Entity<player_bar::PlayerBarView>,
    pub(crate) lyrics_height: f32,
    /// Bounded translation / pronunciation cache shared by enrichment jobs.
    pub(crate) enrichment: Arc<jiyin_lyrics::service::EnrichmentService>,
    /// Result channel of the one in-flight enrichment worker, if any.
    pub(crate) enrich_rx: Option<
        std::sync::mpsc::Receiver<(String, String, Vec<jiyin_lyrics::Line>)>,
    >,
    /// Request signature currently being computed / already applied.
    pub(crate) enrich_inflight: Option<String>,
    pub(crate) enrich_done_key: Option<String>,
    /// Plain lyrics kept while an enriched copy is displayed, so turning both
    /// providers off can restore the original text immediately.
    pub(crate) enrich_plain: Option<(String, Vec<jiyin_lyrics::Line>)>,
    /// The coding agents listening on the loopback port, and what they ask
    /// the window to do; `None` when the listener couldn't start.
    pub(crate) agents: Option<Arc<crate::agents::AgentHost>>,
    pub(crate) agent_rx: Option<std::sync::mpsc::Receiver<crate::agents::AgentUiCall>>,
    pub(crate) agent_rev: u64,
    pub(crate) agent_seen: u64,
    /// Where the wall is scrolled, and the song it last brought to the middle.
    pub(crate) wall_scroll: ScrollHandle,
    pub(crate) wall_at: Option<String>,
    /// Where the queue is scrolled, and the row last brought into view.
    pub(crate) queue_scroll: ScrollHandle,
    pub(crate) queue_at: i32,
    /// Where an episode's description is scrolled, as `showPane` in
    /// `ui_nowplaying.go` scrolls its `ScrollView`.
    pub(crate) show_scroll: ScrollHandle,
    /// Where the wall is dragged from, while the pointer drags it, and
    /// whether that drag moved it: a tile let go of after a drag stays a
    /// pan rather than playing its song.
    pub(crate) wall_drag: Option<WallDrag>,
    pub(crate) wall_dragged: bool,
    /// What is typed in the search field atop the sidebar.
    pub(crate) search: Entity<InputState>,
    _search_subscription: Subscription,
    /// A search's next page is on its way.
    pub(crate) search_loading: bool,
    /// Why the last next page did not come.
    pub(crate) search_error: String,
    /// Which ask is the latest, for an older answer not to land.
    pub(crate) generation: u64,
    /// What each source answered, kept for when its pages show again.
    page_cache: PageCache,
    /// Which page each load on its way is, so two for the same page do not
    /// overwrite one another.
    pending_loads: HashMap<PageKey, u64>,
    load_seq: u64,
    _ticker: Task<()>,
    /// Where the app keeps what it was told, such as the tray's menu in the
    /// language chosen.
    data_dir: PathBuf,
    /// Where playback is kept, and the text last kept there.
    session_path: PathBuf,
    saved_session: String,
    _session_saver: Task<()>,
    /// The listener's choices, such as how the windows look.
    pub(crate) settings: Settings,
    /// The language the app speaks now: the listener's, or the system's.
    pub(crate) lang: Language,
    /// What the system speaks, as the desktop told the app when it started.
    system_language: &'static str,
    /// The search last made, which the sidebar keeps a way back to.
    pub(crate) last_search: Option<Route>,
    /// Whether the search field has the listener's focus, and whether the
    /// list under it is showing.
    pub(crate) search_focused: bool,
    pub(crate) search_open: bool,
    /// Where the field is drawn, so the list opens under it.
    pub(crate) search_bounds: Option<Bounds<Pixels>>,
    /// What the source says a search being typed may be after, and for which
    /// query it said so.
    pub(crate) suggestions: Vec<String>,
    pub(crate) suggest_query: String,
    suggest_generation: u64,
    /// Which option in that list the arrow keys have brought to.
    pub(crate) search_highlight: Option<usize>,
    /// Where the pointer holds a scrubber's knob, from 0 to 1, so the bar
    /// and its clock follow the pointer while it drags, as `scrubState` in
    /// `ui_player.go` holds its time.
    pub(crate) scrub: Option<f32>,
    /// The volume before Now Playing's speaker muted it.
    pub(crate) muted_from: f32,
    /// The next page of the albums the listener saved is on its way, and why
    /// the last one did not come.
    pub(crate) saved_albums_loading: bool,
    pub(crate) saved_albums_error: String,
    /// The next page of the songs the listener likes is on its way, and why
    /// the last one did not come.
    pub(crate) liked_loading: bool,
    pub(crate) liked_error: String,
    /// The next page of a podcast's episodes is on its way, and why the last
    /// one did not come.
    pub(crate) episodes_loading: bool,
    pub(crate) episodes_error: String,
    /// The podcasts whose subscribing or unsubscribing is on its way, so one
    /// is not asked for twice at once.
    subscribing_shows: HashSet<String>,
    /// The station being tuned in, by its radio name, while its first songs
    /// are on their way.
    pub(crate) radio_starting: String,
    /// Why a station asking for more songs did not get any, for the app to
    /// make out as `radioFeed` in `ui_radio.go` passes it to `problem`.
    radio_failures: Arc<std::sync::Mutex<Vec<jiyin_player::PlaybackFailure>>>,
    /// How many engine transitions have arrived since the ticker last drained
    /// them. The player watcher fires on the engine thread and only bumps this
    /// counter; the ticker (UI thread) drains it and refreshes the children.
    player_transition_pending: Arc<std::sync::atomic::AtomicU64>,
    /// Which station of the source's list the radio card shows when none is
    /// playing.
    pub(crate) station_at: usize,
    /// The playlists the source has, which the sidebar lists.
    pub(crate) playlists: Vec<Playlist>,
    /// Covers picked from a playlist's own songs for playlists whose source
    /// gave none, by `source:id`; remembered for the session so the sidebar
    /// and the page agree on the same one.
    pub(crate) playlist_covers: HashMap<String, String>,
    /// Covers picked from the songs of home's link cards (recent, cloud and
    /// the like), keyed by source and target page.
    pub(crate) link_covers: HashMap<String, String>,
    /// Cover lookups already on their way, so a redraw does not ask again.
    cover_prefetching: HashSet<String>,
    /// Whether a cover prefetch job is already running; the prefetch chain
    /// runs one job at a time and queues the next only after this lands.
    cover_prefetch_active: bool,
    /// Cards whose pages had no song cover to offer; not asked again.
    missing_covers: HashSet<String>,
    pub(crate) mine_collapsed: bool,
    pub(crate) saved_collapsed: bool,
    /// The playlists each source lists, by source ID, as `mine` and `saved`
    /// in `sources.go` keep them for every source.
    source_playlists: ListsCache,
    /// Which playlists load on its way belongs to which source, and which ask.
    lists_pending: HashMap<String, u64>,
    lists_seq: u64,
    /// Whether the window was behind, for coming back to the front to freshen
    /// what shows, as `wasBehind` in `ui_main.go` holds it.
    was_behind: bool,
    _activation: Subscription,
    /// Whether the platform is showing this window's frames: while it is not,
    /// the ticker and the animation loops leave the UI alone.
    pub(crate) window_visible: bool,
    _visibility: Subscription,
    /// Persists the pending settings / page writes on the normal exit path.
    _quit: Subscription,
    /// The playlists others made whose saving or unsaving is on its way, so
    /// one is not asked for twice at once.
    saving_playlists: HashSet<String>,
    /// The songs each source's listener likes, by the song's ID at it. A song
    /// missing from the map is not liked: one not yet asked about shows the
    /// same until the source answers.
    pub(crate) liked: Vec<HashMap<String, bool>>,
    /// The songs each source was asked about, whether or not it likes them:
    /// each is asked once, as `wantLike` in `ui_like.go` asks it.
    like_asked: Vec<HashSet<String>>,
    /// When a heart was liked, and which song, for its burst of ring and
    /// confetti, as `likeButton` in `ui_like.go` draws them.
    pub(crate) like_burst: Option<(String, std::time::Instant)>,
    /// Independent child entity that paints the Now Playing light-stage
    /// backdrop from `contract::LightStageSnapshot` (and owns its fade state).
    pub(crate) light_stage_view: Entity<now_playing::LightStageView>,
    /// Last viewport size seen by `now_playing::render`; the display-frame
    /// callback uses it to push each frame's snapshot before the draw starts.
    pub(crate) light_stage_size: (f32, f32),
    /// Monotonic clock driving Now Playing's cover/fog backdrop motion,
    /// independent from the engine-synced playback position.
    pub(crate) backdrop_clock: now_playing::BackdropClock,
    /// Whether the ticker currently delegates backdrop redraw pacing to the
    /// display-frame callback loop (set every ticker pass).
    pub(crate) backdrop_animation_driven: bool,
    /// The display-frame callback loop is armed (exactly one callback in
    /// flight on the window's next-frame queue).
    pub(crate) backdrop_frame_armed: bool,
    /// Earliest `Instant` at which the next animation frame may be drawn.
    pub(crate) backdrop_next_frame: Option<Instant>,
    /// Countdown of backdrop frames until the next full-page repaint. The
    /// backdrop child repaints every display frame on its own; the parent
    /// AppView (progress bar, karaoke word highlight, light-stage words) is
    /// refreshed only every Nth backdrop frame so its heavier retained rebuild
    /// stays an exact multiple of the vsync grid and never runs at 120 fps.
    pub(crate) backdrop_parent_countdown: u32,
    /// Arrival time of the previous vsync-frame callback, used to estimate the
    /// display's real vsync period so the animation deadline test can absorb
    /// handler-arrival jitter instead of skipping a whole vsync.
    pub(crate) backdrop_tick_at: Option<Instant>,
    /// Smoothed estimate of one display vsync period (from callback arrival
    /// deltas). `None` until two callbacks have been observed.
    pub(crate) backdrop_vsync_est: Option<Duration>,
    _appearance: Subscription,
    /// The text settings sources asked for.
    pub(crate) setting_inputs: Vec<SettingInput>,
    _setting_inputs: Vec<Subscription>,
    /// The drafts of source settings being edited, by source and key, as
    /// `settingEdits` in `ui_source_settings.go` keeps them.
    setting_edits: HashMap<(usize, String), SettingEdit>,
    /// Why a setting would not be kept, if one would not.
    pub(crate) settings_error: String,
    /// How many bytes the song cache takes, or none while it is being
    /// measured, as `cacheUsed` in `app.go` holds it.
    pub(crate) cache_used: Option<i64>,
    /// The settings window, once it is opened, to bring it back rather than
    /// open another.
    settings_window: Option<AnyWindowHandle>,
    /// Floating lyrics overlay windows, hotzone handles and deferred-open flag.
    pub(crate) floating: state::FloatingUi,
    /// Stage viewport (logical px, relative to the window's client area) last
    /// measured by the heavy-stage placeholder in Now Playing, and the scale
    /// factor it is converted with for the child WebView2 host.
    pub(crate) stage_view_rect: Option<(f32, f32, f32, f32)>,
    pub(crate) window_scale: f32,
    /// Which heavy-stage pill menu (if any) is currently open. GPUI popovers
    /// are drawn inside the main window below native child windows, so the
    /// WebView host hides briefly while one of these menus is open.
    pub(crate) heavy_menu_open: Option<u8>,
    /// Timestamp when a stage tab menu was dismissed by clicking outside.
    pub(crate) heavy_menu_closed_at: Option<std::time::Instant>,
    pub(crate) heavy_menu_closed_for: Option<u8>,
    /// Whether the in-stage Folia tune panel (right side overlay) is open.
    pub(crate) heavy_tune_panel: bool,
    /// When the panel was just dismissed by a click outside, so the same
    /// press landing on the 调节 button must not immediately reopen it.
    pub(crate) heavy_tune_closed_at: Option<std::time::Instant>,
    /// Expanded stage sub-plugin detail id in the Plugins page.
    pub(crate) stage_style_open: Option<String>,
    /// Active inline numeric edit inside the stage tune panel.
    pub(crate) heavy_tune_key: Option<String>,
    pub(crate) heavy_tune_input: Entity<InputState>,
    pub(crate) heavy_tune_set: Option<Box<dyn Fn(&mut crate::settings::FloatingSettings, f32)>>,
    pub(crate) heavy_tune_text_key: Option<String>,
    pub(crate) heavy_tune_text_set: Option<Box<dyn Fn(&mut crate::settings::FloatingSettings, &str)>>,
    _heavy_tune_sub: Subscription,
    /// Whether the main window is currently using a transparent backdrop so
    /// the full-window Folia host parked beneath it shows through.
    pub(crate) main_transparent: bool,
    /// What the app says once over everything, and which saying it is, so an
    /// older one doesn't put away a newer.
    toast: Option<String>,
    toast_id: u64,
    /// Who is signed in to each source, what each answered when asked, and
    /// whether the latest ask is on its way.
    pub(crate) accounts: Vec<Option<Account>>,
    pub(crate) account_asked: Vec<bool>,
    pub(crate) account_busy: Vec<bool>,
    /// Whether the account menu at the foot of the sidebar is open.
    pub(crate) account_open: bool,
    /// Whether the source switcher at the top of the sidebar is open.
    pub(crate) source_open: bool,
    /// Where the source switcher was drawn last, which its list drops from.
    pub(crate) source_bounds: Option<Bounds<Pixels>>,
    /// A source said it needs the listener to sign in for what was asked.
    pub(crate) needs_sign_in: Vec<bool>,
    asked_sign_in: Vec<bool>,
    /// The sources that last said they need setting up, what they said was
    /// wanted, and whether the Plugins page was opened for it, as
    /// `needsSetup`, `setupReason` and `askedSetup` in `sources.go` hold them.
    pub(crate) needs_setup: Vec<bool>,
    pub(crate) setup_reason: Vec<String>,
    asked_setup: Vec<bool>,
    /// The sign-in dialog, when it is open, and which try it shows.
    sign_in: Option<SignInDialog>,
    sign_in_gen: u64,
    /// The comments of the song or episode Now Playing shows, and what is
    /// typed for one.
    pub(crate) comments: CommentState,
    pub(crate) comment_draft: Entity<InputState>,
    _comment_subscription: Subscription,
    /// The quiet parts of what plays, for the top comments showing in them.
    pub(crate) quiet: QuietState,
    /// Active Plugins page tab: 0 已安装, 1 音源, 2 美化, 3 舞台, 4 音效.
    pub(crate) plugins_tab: u8,
    /// Input for adding a custom community link on an online shop tab.
    pub(crate) plugin_source_input: Entity<InputState>,
    /// Full-description detail dialog before installing an online item.
    pub(crate) plugin_detail: Option<PluginDetail>,
    /// Per-source loading warnings shown under the custom-source row.
    pub(crate) plugin_source_status: String,
    /// Source URL each fetched beautify pack came from, for downloads.
    pub(crate) pack_source_map: HashMap<String, String>,
    /// Latest style-pack install/download status message.
    pub(crate) pack_status: String,
    /// Style pack id currently downloading, if any.
    pub(crate) pack_busy: Option<String>,
    /// Beautify online index listings, loading/error flags and fold states.
    pub(crate) beautify_items: Vec<crate::style_pack::RemotePack>,
    pub(crate) beautify_loading: bool,
    /// Folia community visualizer mods (Folium mod market).
    pub(crate) folia_market_items: Vec<crate::folia_mods::MarketEntry>,
    pub(crate) folia_market_loading: bool,
    /// Number of card rows the stage market renders at once; grows two rows
    /// as the page nears its bottom so a scroll never lays out hundreds of
    /// off-screen cards.
    pub(crate) stage_shop_rows: usize,
    /// Columns currently used by the stage market grid (updated at draw time)
    /// so auto-loading can tell how many items are already rendered.
    pub(crate) stage_shop_cols: usize,
    pub(crate) folia_mod_busy: Option<String>,
    pub(crate) folia_mod_status: String,
    /// 描述文字默认两行收拢；这里记录当前展开的卡片 key。
    pub(crate) desc_expanded: Option<String>,
    /// 在线美化页的两个独立折叠区：音乐律动 / 音量条与播放条。
    pub(crate) beautify_rhythm_folded: bool,
    pub(crate) beautify_bar_folded: bool,
    /// 「已安装」页四组折叠条：音源与脚本 / 美化 / 舞台 / 音效，默认都收起。
    pub(crate) installed_plugins_folded: bool,
    pub(crate) installed_packs_folded: bool,
    pub(crate) installed_stage_folded: bool,
    pub(crate) installed_audio_folded: bool,
    /// The community's plugins found, whether a page is on its way, whether
    /// there are more, why the last did not come, and whether any came yet.
    pub(crate) community_listings: Vec<jiyin_plugin::Listing>,
    pub(crate) community_loading: bool,
    pub(crate) community_error: String,
    pub(crate) community_query: String,
    /// The field that searches the community's plugins.
    pub(crate) community_search: Entity<InputState>,
    _community_search: Subscription,
    /// The repository or plugin on its way in, if one is, and why the last
    /// one did not install.
    pub(crate) plugin_installing: Option<String>,
    pub(crate) plugin_repo: Entity<InputState>,
    _plugin_repo: Subscription,
    /// What checking each plugin for a newer version came to, the newer
    /// versions found by source ID, those being updated, and why the last
    /// update did not work, as `installer` in `plugin_install.go` holds them.
    pub(crate) plugin_checks: HashMap<String, PluginCheck>,
    pub(crate) plugin_updates: HashMap<String, String>,
    pub(crate) plugin_updating: HashSet<String>,
    pub(crate) plugin_update_errors: HashMap<String, String>,
    /// Where looking for a newer version of the app stands, as the updater
    /// plugin keeps it, and the daily check that asks.
    pub(crate) update_state: UpdateState,
    _update_checker: Option<Task<()>>,
    /// Checks plugins for new versions once a day while the app runs, as
    /// `keepCheckingPlugins` in `plugin_install.go` does.
    _plugin_checker: Option<Task<()>>,
    /// Where the Plugins page is scrolled, the anchor a plugin just installed
    /// carries so its card is scrolled to as it first shows, its ID marked
    /// until the listener changes tabs, and whether it is still to scroll to,
    /// as `installer.marked` and `installer.reveal` in `plugin_install.go`
    /// hold them.
    /// Where the page is scrolled, kept while Now Playing covers it, as
    /// `pageScroll` in `app.go` is.
    pub(crate) page_scroll: ScrollHandle,
    /// The page that scroll belongs to, so a new one starts at its top, as
    /// `scrolled` in `ui_main.go` tracks it.
    scrolled: Option<Route>,
    /// Where the sidebar is scrolled, kept while Now Playing covers it, as
    /// `navScroll` in `app.go` is.
    pub(crate) nav_scroll: ScrollHandle,
    /// Whether the page has content under its top strip and its player bar,
    /// as `underTop` and `underBottom` in `ui_main.go` know them.
    scroll_edges: (bool, bool),
    /// The equalizers smoothed between frames for the rows and episodes,
    /// and for the daily card's play button, as `rowBars` and `dailyBars`
    /// in MyGo's app hold them.
    row_bars: crate::bars::BarState,
    daily_bars: crate::bars::BarState,
    /// The spectrum's low bands, smoothed, for the smoke and glow of the
    /// progress bar's playhead, as `st.level` in `ui_player.go` holds them.
    scrub_bars: crate::bars::BarState,
    /// Whether the pointer is over the daily card, and how far its covers
    /// have fanned out, from 0 to 1, with the speed they move at and which
    /// spring is the latest, as `fanned` and `stackSpring` in `ui_daily.go`.
    pub(crate) daily_hovered: bool,
    pub(crate) daily_fan: f32,
    daily_fan_v: f32,
    daily_fan_gen: u64,
    pub(crate) plugin_scroll_anchor: ScrollAnchor,
    pub(crate) plugin_marked: Option<String>,
    pub(crate) plugin_reveal: bool,
    /// The playlist name dialog, when it is open, and the deletion one.
    naming: Option<NamingDialog>,
    deleting: Option<DeletingDialog>,
    /// What is typed in the playlist name dialog.
    pub(crate) naming_input: Entity<InputState>,
    _naming_subscription: Subscription,
    /// R4: dev-only state-matrix audit page, reachable only by Ctrl+Shift+F12;
    /// never shown in the normal navigation. `false` in every shipped flow.
    pub(crate) dev_matrix: bool,
}


/// Takes the item at `index` out of `list`, if it has one.
pub(crate) fn remove_at<T>(list: &mut Vec<T>, index: usize) {
    if index < list.len() {
        list.remove(index);
    }
}


/// The quiet parts of the song Now Playing shows, where its top comments
/// rise in place of the lyrics, as `quietState` in `ui_quiet.go` holds them.
#[derive(Default)]
pub(crate) struct QuietState {
    pub(crate) track: String,
    pub(crate) lines: usize,
    pub(crate) quiets: Option<Vec<jiyin_lyrics::Quiet>>,
}


/// The comments of the song or episode Now Playing shows, loaded a page at a
/// time as they scroll, for a source that has them, as `commentState` in
/// `ui_comments.go` holds them.
pub(crate) struct CommentState {
    /// Whose comments they are: its source and ID.
    pub(crate) track: String,
    pub(crate) source: usize,
    pub(crate) id: String,
    pub(crate) list: Vec<Comment>,
    pub(crate) total: i64,
    pub(crate) more: bool,
    pub(crate) loaded: bool,
    pub(crate) loading: bool,
    pub(crate) err: String,
    /// Whether the listener's comment is on its way.
    pub(crate) posting: bool,
    pub(crate) scroll: ScrollHandle,
    /// Estimated height of the comment list's content, measured while it
    /// draws, so the ticker knows when the listener has scrolled near the
    /// bottom and the next page should load by itself.
    pub(crate) estimated_height: f32,
    /// The count the comments' tab shows: the last song's while the next
    /// one's loads, so that it rolls from one to the other.
    pub(crate) shown_total: i64,
}


impl Default for CommentState {
    fn default() -> Self {
        Self {
            track: String::new(),
            source: 0,
            id: String::new(),
            list: Vec::new(),
            total: 0,
            more: false,
            loaded: false,
            loading: false,
            err: String::new(),
            posting: false,
            scroll: ScrollHandle::new(),
            estimated_height: 0.0,
            shown_total: 0,
        }
    }
}


/// The first track of a list that can play, or 0.
pub(crate) fn first_playable(tracks: &[Track]) -> usize {
    tracks
        .iter()
        .position(|track| !track.unavailable)
        .unwrap_or(0)
}


/// Asks the source for the next songs of the station `id`, trying again when
/// it answers with none playable, as `radioFeed` in `ui_radio.go` fills the
/// queue.
/// Why installing a plugin failed, in the listener's words when the reason is
/// one many share, as `installError` in `plugin_install.go` says it.
pub(crate) fn plugin_failure(view: &AppView, error: &jiyin_plugin::InstallError) -> String {
    let text = error.to_string();
    if text.contains("no such public repository on GitHub") {
        return view.t("There's no such public repository on GitHub").to_string();
    }
    // `*plugin.NeedsNewerApp` in `installError`: the plugin needs a newer app.
    if let Some((plugin, version)) = text
        .split_once(" needs jiyin ")
        .and_then(|(plugin, rest)| rest.strip_suffix(" or later").map(|v| (plugin, v)))
    {
        return i18n::needs_newer_app(view.lang, plugin, version);
    }
    text
}


/// Picks up where playback was left, and answers what was read, so it is not
/// written back unchanged.
pub(crate) fn restore_session(player: &Player, path: &Path) -> String {
    let Ok(text) = std::fs::read_to_string(path) else {
        return String::new();
    };
    let Ok(session) = serde_json::from_str::<jiyin_player::Session>(&text) else {
        return String::new();
    };
    player.restore(session);
    text
}


/// Keeps where playback is as the app quits, for the next run to pick up.
pub fn save_session(player: &Player, path: &Path) {
    let Some(session) = player.session() else {
        return;
    };
    let Ok(json) = serde_json::to_string(&session) else {
        return;
    };
    write_session_file(path, &json);
}


/// Writes the session where it is kept, whole or not at all: a run cut short
/// while writing finds the one before rather than half of this one.
pub(crate) fn write_session_file(path: &Path, json: &str) -> bool {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let part = path.with_extension("json.part");
    std::fs::write(&part, json).is_ok() && std::fs::rename(&part, path).is_ok()
}


/// Puts `value` in the playlist name field and gives it the keyboard, as
/// MyGo's `AutoFocus` does when it opens the dialog.
pub(crate) fn focus_naming_input(
    input: &Entity<InputState>,
    value: &str,
    window: &mut Window,
    cx: &mut App,
) {
    input.update(cx, |state, cx| state.set_value(value, window, cx));
    let handle = input.read(cx).focus_handle(cx);
    window.focus(&handle, cx);
}


/// What happens as the listener types in, focuses and leaves the search
/// field: it asks for suggestions, and pressing enter searches.
pub(crate) fn subscribe_search(
    search: &Entity<InputState>,
    window: &mut Window,
    cx: &mut Context<AppView>,
) -> Subscription {
    cx.subscribe_in(search, window, |view, state, event, window, cx| match event {
        InputEvent::Focus => {
            view.search_focused = true;
            view.search_open = true;
            view.search_highlight = None;
            let query = state.read(cx).value().trim().to_string();
            if !query.is_empty() {
                view.suggest(&query, cx);
            }
            cx.notify();
        }
        InputEvent::Blur => {
            view.search_focused = false;
            view.search_open = false;
            view.search_highlight = None;
            cx.notify();
        }
        InputEvent::Change => {
            let query = state.read(cx).value().trim().to_string();
            view.search_open = true;
            if query.is_empty() {
                view.dismiss_suggestions();
            } else {
                view.suggest(&query, cx);
            }
            cx.notify();
        }
        InputEvent::PressEnter { .. } => {
            let query = state.read(cx).value().trim().to_string();
            if !query.is_empty() {
                view.search(query, cx);
            }
            view.dismiss_suggestions();
            view.search_open = false;
            view.search_highlight = None;
            window.blur(cx);
            cx.notify();
        }
    })
}


/// Whether a word on the stage is springing in, filling with light or
/// glowing away right now, which it draws every frame for, as
/// `stageNextWait` in `ui_stage.go` counts the time until its next update.
pub(crate) fn stage_fast(snapshot: &jiyin_player::Snapshot) -> bool {
    if !snapshot.playing {
        return false;
    }
    let Some(lines) = snapshot.lyrics.as_ref().filter(|lines| !lines.is_empty()) else {
        return false;
    };
    let position = snapshot.position;
    let current = jiyin_lyrics::index(lines, position);
    if current < 0 {
        return false;
    }
    let current = current as usize;
    let lookahead = Duration::from_millis(80);
    let from = current.saturating_sub(1);
    let to = (current + 1).min(lines.len() - 1);
    for line in &lines[from..=to] {
        for word in &line.words {
            let start = word.start.saturating_sub(lookahead);
            let end = word
                .end
                .max(word.start + Duration::from_millis(150));
            let until = (end + Duration::from_millis(900))
                .max(start + Duration::from_millis(700));
            if position >= start && position < until {
                return true;
            }
        }
    }
    false
}


/// The colors of the app, as `paletteFor` in `ui_kit.go` reads them: the
/// content and its sidebar, the text over them, and the accent red. Colors
/// come from the shared semantic tokens (`LIGHT_SEMANTIC` / `DARK_SEMANTIC`)
/// rather than per-theme hardcoded values.
pub(crate) fn paint_mygo_theme(theme: &mut Theme, dark: bool) {
    let sem = if dark {
        &crate::DARK_SEMANTIC
    } else {
        &crate::LIGHT_SEMANTIC
    };
    let background = semantic_color(sem.surface0);
    let sidebar = semantic_color(sem.surface1);
    let card = semantic_color(sem.surface2);
    let foreground = semantic_color(sem.text_primary);
    let secondary_text = semantic_color(sem.text_secondary);
    let hairline = semantic_color(sem.border);
    let hover = semantic_color(sem.state_hover);
    let press = semantic_color(sem.state_pressed);
    let selected = semantic_color(sem.state_selected);
    let accent = semantic_color(sem.accent_fill);
    let accent_text = semantic_color(sem.accent_text);
    let on_accent = colour(0xffffff);
    let accent_hover = if dark { shade(accent, 1.15) } else { shade(accent, 0.90) };
    let accent_active = if dark { shade(accent, 0.85) } else { shade(accent, 0.80) };

    theme.background = background;
    theme.foreground = foreground;
    theme.muted = card;
    theme.muted_foreground = secondary_text;
    theme.border = hairline;
    theme.ring = semantic_color(sem.focus_ring);
    theme.selection = selected;

    theme.secondary = card;
    theme.secondary_hover = hover;
    theme.secondary_active = press;
    theme.secondary_foreground = foreground;
    theme.button = hover;
    theme.button_hover = hover;
    theme.button_active = press;

    theme.primary = accent;
    theme.primary_foreground = on_accent;
    theme.primary_hover = accent_hover;
    theme.primary_active = accent_active;
    theme.accent = accent;
    theme.accent_foreground = accent_text;
    theme.button_primary = accent;
    theme.button_primary_hover = accent_hover;
    theme.button_primary_active = accent_active;
    theme.button_primary_foreground = on_accent;

    theme.sidebar = sidebar;
    theme.sidebar_foreground = foreground;
    theme.sidebar_border = hairline;
    theme.sidebar_accent = selected;
    theme.sidebar_accent_foreground = accent_text;
    theme.sidebar_primary = accent;

    theme.input = card;
    theme.radius = px(8.);
    theme.radius_lg = px(12.);
}


/// Convert a packed 0xRRGGBBAA semantic token to the kit's `Hsla`.
pub(crate) fn semantic_color(packed: u32) -> Hsla {
    let (r, g, b, a) = crate::unpack_rgba(packed);
    Hsla::from(Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: a as f32 / 255.0,
    })
}


pub(crate) fn colour(hex: u32) -> Hsla {
    Hsla::from(Rgba {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a: 1.0,
    })
}


/// The same color, darker below 1 and lighter above it.
pub(crate) fn shade(color: Hsla, factor: f32) -> Hsla {
    let rgb = color.to_rgb();
    Hsla::from(Rgba {
        r: (rgb.r * factor).clamp(0.0, 1.0),
        g: (rgb.g * factor).clamp(0.0, 1.0),
        b: (rgb.b * factor).clamp(0.0, 1.0),
        a: rgb.a,
    })
}


/// Whether frame timings are being written to the error stream, asked once.
pub(crate) fn perf_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("JIYIN_PERF").is_some())
}


/// Adds one view build's time and tells every so often how the last stretch
/// went, so a stutter can be traced to the tree being built or to the
/// painting after it.
pub(crate) fn perf_log(elapsed: std::time::Duration) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    static TOTAL_US: AtomicU64 = AtomicU64::new(0);
    static MAX_US: AtomicU64 = AtomicU64::new(0);
    static GAP_TOTAL_US: AtomicU64 = AtomicU64::new(0);
    static GAP_MAX_US: AtomicU64 = AtomicU64::new(0);
    static LAST_US: AtomicU64 = AtomicU64::new(0);
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let micros = elapsed.as_micros() as u64;
    let now_us = START.get_or_init(std::time::Instant::now).elapsed().as_micros() as u64;
    let prev_us = LAST_US.swap(now_us, Ordering::Relaxed);
    if prev_us != 0 {
        let gap_us = now_us.saturating_sub(prev_us);
        GAP_TOTAL_US.fetch_add(gap_us, Ordering::Relaxed);
        GAP_MAX_US.fetch_max(gap_us, Ordering::Relaxed);
    }
    TOTAL_US.fetch_add(micros, Ordering::Relaxed);
    MAX_US.fetch_max(micros, Ordering::Relaxed);
    if FRAMES.fetch_add(1, Ordering::Relaxed) % 60 == 59 {
        let total = TOTAL_US.swap(0, Ordering::Relaxed);
        let max = MAX_US.swap(0, Ordering::Relaxed);
        let gap_total = GAP_TOTAL_US.swap(0, Ordering::Relaxed);
        let gap_max = GAP_MAX_US.swap(0, Ordering::Relaxed);
        eprintln!(
            "[perf] 60 renders avg={:.2}ms max={:.2}ms gap_avg={:.2}ms gap_max={:.2}ms",
            total as f64 / 60_000.0,
            max as f64 / 1000.0,
            gap_total as f64 / 59_000.0,
            gap_max as f64 / 1000.0
        );
    }
}


impl AppView {

    pub fn new(
        sources: Vec<Arc<dyn Source>>,
        player: Player,
        data_dir: PathBuf,
        system_language: &'static str,
        agents: Option<Arc<crate::agents::AgentHost>>,
        agent_rx: Option<std::sync::mpsc::Receiver<crate::agents::AgentUiCall>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // Where playback was left, paused until asked to play again.
        let session_path = data_dir.join("session.json");
        let saved_session = restore_session(&player, &session_path);
        let settings = Settings::load(&data_dir);
        cx.set_reduce_motion(!settings.animations);
        crate::fonts::remember_system(cx);
        crate::fonts::apply(&settings, cx);
        crate::artwork::init(data_dir.join("artwork"));
        crate::style_pack::init(data_dir.join("style-packs"), &settings.plugin_storage_dir);
        // 随程序分发的本地美化样式包：首次启动自动装入统一的已安装目录（只做一次）。
        crate::style_pack::auto_install_local();
        // Pages kept from earlier runs: home and daily pages stay all day,
        // playlists and the rest for as long as their kind's lifetime.
        crate::page_cache::init_disk(data_dir.join("pages"));
        let _ = crate::artwork::set_scale(settings.cover_scale);
        jiyin_plugin::set_github_mirror(settings.github_mirror.clone());
        crate::artwork::set_sources(&sources, &settings.disabled_plugins);
        let lang = settings.language.resolved(system_language);
        jiyin_plugin::set_language(lang.plugin_code());
        player.set_quality(settings.quality.level());
        player.set_normalize(settings.normalize);
        player.set_preload(settings.preload_next, settings.preload_prev);
        player.set_skip_unplayable(settings.skip_unplayable);
        player.set_transition(
            settings.smart_transition,
            crate::settings::clamp_transition_seconds(settings.transition_seconds),
            &crate::settings::clamp_transition_curve(&settings.transition_curve),
        );
        player.set_play_limit(settings.play_cache_limit as u64);
        player.set_cache_limit(settings.cache_mb);
        player.set_volume(settings.volume);
        // Asked once: drawing a page must not reach into a plugin.
        let infos: Vec<Info> = sources.iter().map(|source| source.info()).collect();
        // The source last used opens again, as `settings.Source` in `app.go`
        // restores it from the sources that are on, or the first when it is
        // gone or turned off.
        let active = infos
            .iter()
            .position(|info| {
                !settings.source.is_empty()
                    && info.id == settings.source
                    && !settings.disabled_plugins.contains(&info.id)
            })
            .unwrap_or(0);
        // As the system goes light or dark, so does the app, if it was told
        // to follow it.
        let appearance = cx.observe_window_appearance(window, |view, window, cx| {
            if view.settings.appearance == Appearance::System {
                view.apply_appearance(window, cx);
            }
        });
        // Coming back to the window after being behind asks the source again
        // for what may have changed meanwhile, as `freshen` in `ui_main.go`
        // does.
        let activation = cx.observe_window_activation(window, |view, window, cx| {
            let active = window.is_window_active();
            if active && view.was_behind {
                view.freshen(cx);
            }
            view.was_behind = !active;
        });
        // Frames drawn while the window is hidden, minimized or covered by
        // another window never reach the screen: the app stops redrawing for
        // them and catches up when it is shown again.
        let visible_now = window.is_visible();
        let visibility = cx.observe_window_visibility(window, |view, visibility, window, cx| {
            let visible = visibility.is_visible();
            if visible != view.window_visible {
                view.window_visible = visible;
                if visible {
                    cx.notify();
                } else {
                    // Restore the opaque window frame before the next show so
                    // a minimized/hidden window can never flash the desktop
                    // while the Folia host is torn down.
                    if view.main_transparent {
                        window.set_background_appearance(gpui::WindowBackgroundAppearance::Opaque);
                        view.main_transparent = false;
                        view.stage.transparent_appearance = false;
                        view.stage.opaque_cover_frames = 0;
                        view.stage.stage_round_applied = None;
                        gpui_kit::base::set_root_surface_transparent(window, false);
                    }
                    // Minimizing / hiding tears the heavy Folia host down
                    // immediately; it is remounted when the stage is visible
                    // again. No process or local server stays resident.
                    view.stage.heavy_stop_pending = false;
                    view.stage.heavy_warm_since = None;
                    view.stage.heavy_veil_since = None;
                    view.pending_heavy_stage = false;
                    view.stage_view_rect = None;
                    view.stage.folia_stage.stop();
                }
            }
        });
        // On the normal exit path, flush the debounced settings write and any
        // pending page/disk writes so the last choices are not left pending.
        let quit_subscription = cx.on_app_quit(|view, _cx| {
            view.settings.flush();
            let _ = crate::disk_writer::flush_all(Duration::from_millis(400));
            async {}
        });
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::tr(lang, "Search"))
        });
        let subscription = subscribe_search(&search, window, cx);
        let community_search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::tr(lang, "Search Plugins"))
        });
        let plugin_source_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(if lang == crate::settings::Language::Chinese {
                "添加社区链接，例如 https://github.com/owner/repo"
            } else {
                "Add community link, e.g. https://github.com/owner/repo"
            })
        });
        let community_subscription = cx.subscribe_in(
            &community_search,
            window,
            |view, _, event, window, cx| match event {
                InputEvent::Change => {
                    // Emptied by its button or by hand, the list is of them
                    // all again, as `ui.Watch(d.query.Get)` in
                    // `communitySearch` reloads it.
                    let raw = view.community_search.read(cx).value().to_string();
                    if raw.trim().is_empty() && !view.community_query.is_empty() {
                        view.load_community(true, cx);
                    } else {
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { .. } => {
                    // Only a search that differs from the one shown goes out,
                    // as `OnSubmit` in `communitySearch` asks.
                    let q = view.community_search.read(cx).value().trim().to_string();
                    if q != view.community_query {
                        view.load_community(true, cx);
                    }
                    window.blur(cx);
                }
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
            },
        );
        let plugin_repo = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::tr(lang, "owner/repo or URL"))
        });
        let plugin_repo_subscription = cx.subscribe_in(
            &plugin_repo,
            window,
            |view, _, event, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => {
                    view.submit_plugin_repo(cx);
                    window.blur(cx);
                }
                _ => {}
            },
        );
        let naming_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::tr(lang, "Playlist Name"))
        });
        let naming_subscription = cx.subscribe_in(
            &naming_input,
            window,
            |view, _, event, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => {
                    view.submit_playlist_name(cx);
                    window.blur(cx);
                }
                _ => {}
            },
        );
        let comment_draft = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::tr(lang, "Write a comment…"))
        });
        let comment_subscription = cx.subscribe_in(
            &comment_draft,
            window,
            |view, _, event, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => {
                    view.post_comment(cx);
                    window.blur(cx);
                }
                _ => {}
            },
        );
        // Every text setting a source asks for gets a field of its own,
        // filled in with what the source has.
        let mut setting_inputs = Vec::new();
        let mut setting_subscriptions = Vec::new();
        for (index, source) in sources.iter().enumerate() {
            for setting in &infos[index].settings {
                let value = source.setting(&setting.key);
                let kind = crate::settings::setting_control(setting, &value);
                let masked = kind == crate::settings::SettingControl::Password;
                if !matches!(
                    kind,
                    crate::settings::SettingControl::Text
                        | crate::settings::SettingControl::Password
                ) {
                    continue;
                }
                let placeholder = setting
                    .help
                    .clone()
                    .filter(|help| !help.is_empty())
                    .unwrap_or_else(|| setting.key.clone());
                let input = cx.new(|cx| {
                    let mut state = InputState::new(window, cx)
                        .default_value(value)
                        .placeholder(placeholder);
                    if masked {
                        state.set_masked(true, window, cx);
                    }
                    state
                });
                let key = setting.key.clone();
                setting_subscriptions.push(cx.subscribe_in(
                    &input,
                    window,
                    move |view, state, event, _, cx| {
                        if masked {
                            // A password is kept by its Save changes button, as
                            // `typedSourceSetting` in `ui_source_settings.go`
                            // keeps it; typing only changes the draft.
                            if matches!(event, InputEvent::Change) {
                                let value = state.read(cx).value().to_string();
                                view.draft_setting(index, &key, value, cx);
                            }
                        } else if matches!(
                            event,
                            InputEvent::PressEnter { .. } | InputEvent::Blur
                        ) {
                            let value = state.read(cx).value().to_string();
                            view.save_setting(index, &key, &value, cx);
                        }
                    },
                ));
                setting_inputs.push(SettingInput {
                    source: index,
                    key: setting.key.clone(),
                    input,
                });
            }
        }
        let ticker = cx.spawn(async move |this, cx| {
            // What was drawn last, so a still player does not redraw the
            // window four times a second for nothing.
            let mut drawn: Option<(u64, bool, i32, bool, bool, u64, bool, u64)> = None;
            let mut interval = Duration::from_millis(250);
            let mut art_seen = crate::artwork::generation();
            // Whether the stage made its rendering caches; they are dropped
            // as soon as the stage leaves the screen or the window minimizes.
            let mut stage_live = false;
            let mut np_live = false;
            let mut hidden_cleared = false;
            let mut last_evict = Instant::now();
            // JIYIN_PERF diagnostics: real ticker cadence, requested interval,
            // and backdrop phase progression, aggregated once a second.
            let mut diag_at = Instant::now();
            let mut diag_report_at = Instant::now();
            let mut diag_ticks = 0u32;
            let mut diag_gap_max = 0.0f32;
            loop {
                cx.background_executor().timer(interval).await;
                let tick_at = Instant::now();
                let alive = this.update(cx, |view, cx| {
                    if perf_on() {
                        let gap = tick_at.duration_since(diag_at).as_secs_f32() * 1000.0;
                        diag_at = tick_at;
                        diag_ticks += 1;
                        diag_gap_max = diag_gap_max.max(gap);
                    }
                    // Coding agents reach the window here, even while it's
                    // hidden: their bridge waits on these replies.
                    let agent_pending = view.pump_agent_calls(cx);
                    // A song that couldn't be fetched (VIP, region, broken
                    // stream) was skipped: give a short ding, even minimized.
                    if view.player.take_skips() > 0 && view.settings.skip_unplayable {
                        jiyin_platform::notify_beep();
                    }
                    if let Some(host) = view.agents.clone() {
                        let rev = host.state.rev();
                        if rev != view.agent_rev {
                            view.agent_rev = rev;
                            let activity = host.state.activity();
                            for entry in activity.iter().rev() {
                                if entry.stamp > view.agent_seen {
                                    view.agent_seen = entry.stamp;
                                    let zh = view.lang == crate::settings::Language::Chinese;
                                    let what = crate::agents::localize_activity(&entry.what, zh);
                                    let message = if zh {
                                        format!("{}：{}", entry.who, what)
                                    } else {
                                        format!("{}: {}", entry.who, what)
                                    };
                                    view.toast(message, cx);
                                }
                            }
                            cx.notify();
                        }
                    }
                    if !view.window_visible {
                        // The real Folia heavy host is never kept resident while
                        // the window is hidden/minimized.
                        view.stage.folia_stage.stop();
                        // Old native heavy approximation stays unmounted.
                        if view.stage_host.is_mounted() {
                            view.stage_host.unmount();
                        }
                        // Nothing this loop does can reach a screen: wait
                        // until the window is shown again. The stage and the
                        // soft layers let go of what they cached, keeping only
                        // the player itself running.
                        if !hidden_cleared {
                            hidden_cleared = true;
                            stage_live = false;
                            now_playing::release_stage_resources();
                            crate::sprites::clear_caches();
                            // Drop every decoded cover texture GPUI was keeping
                            // and give the freed pages back to the system: only
                            // the player itself stays in memory minimized.
                            crate::artwork::drop_all_assets(cx);
                            // Keep only the page on screen in memory; other
                            // cached pages are reloaded from disk if opened.
                            let active_source = view
                                .infos
                                .get(view.active)
                                .map(|info| info.id.clone())
                                .unwrap_or_default();
                            let current =
                                crate::page_cache::PageKey::new(active_source, view.route.clone());
                            view.page_cache.shrink_memory(&current);
                            // Hand the freed pages back to the system once, on
                            // entering the minimized state; further trims only
                            // run on demand (see `trim_memory_now`).
                            jiyin_platform::trim_memory();
                        }
                        // Minimized is for playback only: poll rarely, and
                        // only hurry when an agent has work waiting to answer.
                        interval = if agent_pending {
                            Duration::from_millis(50)
                        } else {
                            Duration::from_millis(400)
                        };
                        return;
                    }
                    hidden_cleared = false;
                    if last_evict.elapsed() >= Duration::from_millis(2000) {
                        last_evict = Instant::now();
                        // Drop decoded cover textures that scrolled out of view
                        // so a long session stays within a modest RAM/GPU budget.
                        crate::artwork::evict_stale(cx);
                    }
                    for failure in view.player.take_failures() {
                        view.playback_failed(failure, cx);
                    }
                    let radio_failures = view
                        .radio_failures
                        .lock()
                        .map(|mut failures| std::mem::take(&mut *failures))
                        .unwrap_or_default();
                    for failure in radio_failures {
                        view.radio_failed(failure, cx);
                    }
                    // Engine transitions arrive on the engine thread: the
                    // watcher bumped this counter. Drain it here on the UI
                    // thread and refresh the children promptly instead of
                    // waiting out the paused-state 250/500 ms poll.
                    let transition_pending = view
                        .player_transition_pending
                        .swap(0, std::sync::atomic::Ordering::Relaxed)
                        > 0;
                    view.pump_lyric_enrichment();
                    let snapshot = view.player.snapshot();
                    // The words ease towards the active line, rather than
                    // jumping there as `AnimateTo` in the original slides it.
                    if transition_pending {
                        // A transition just landed from the engine: refresh the
                        // children on this main-thread pass and notify the
                        // view, instead of waiting for the idle cadence.
                        view.on_player_state_changed(cx);
                    } else {
                        view.sync_lyrics_pane_view(cx);
                        view.sync_player_bar_view(cx);
                    }
                    let reduce_motion_now = cx.reduce_motion();
                    let lyric_sliding = view.lyrics_pane_view.read(cx).is_sliding();
                    if lyric_sliding {
                        view.lyrics_pane_view.update(cx, |pane, cx| {
                            pane.step_scroll(reduce_motion_now, cx);
                        });
                    }
                    // The next song's cover slides in from the side the
                    // queue moved towards, as the cover's slide in
                    // `ui_cover.go` brings it in.
                    // 用 (source, id) 的 64 位哈希作曲目指纹，避免每 250ms 一次的 ticker 里 format! 堆分配。
                    let track_key: Option<u64> = snapshot.track.as_ref().map(|track| {
                        use std::hash::{Hash, Hasher};
                        let mut h = std::collections::hash_map::DefaultHasher::new();
                        track.source.as_deref().unwrap_or("").hash(&mut h);
                        track.id.hash(&mut h);
                        h.finish()
                    });
                    if track_key != view.np_gesture.cover_track {
                        let changed = view.np_gesture.cover_track.is_some() && track_key.is_some();
                        view.np_gesture.cover_track = track_key;
                        if changed {
                            // 新歌从相位 0 开始背景动效（与旧 position 基准一致）。
                            view.backdrop_clock.reset();
                        }
                        if changed && view.now_playing && !cx.reduce_motion() {
                            let dir = if view.np_gesture.cover_at >= 0
                                && snapshot.at >= 0
                                && snapshot.at < view.np_gesture.cover_at
                            {
                                -1.0
                            } else {
                                1.0
                            };
                            view.slide_cover(dir, cx);
                        }
                        view.np_gesture.cover_at = snapshot.at;
                    }
                    // A heart's burst lasts three quarters of a second, as
                    // `burstTime` in `ui_like.go` holds it.
                    let burst_active = view.like_burst.as_ref().is_some_and(|(_, started)| {
                        started.elapsed() < Duration::from_millis(750)
                    });
                    if !burst_active && view.like_burst.is_some() {
                        view.like_burst = None;
                    }
                    // Sparks fly for a moment after each word: draw the stage
                    // often while they do, as `stageSparks` repaints for them.
                    let daily_spinning = matches!(
                        &view.page,
                        Some(PageData::Browse(page))
                            if view.route == Route::Home
                                && page.sections.first().is_some_and(|section| {
                                    !section.tracks.is_empty()
                                        && snapshot.queue.len() == section.tracks.len()
                                        && snapshot.queue.first().map(|track| &track.id)
                                            == section.tracks.first().map(|track| &track.id)
                                        && snapshot.queue.last().map(|track| &track.id)
                                            == section.tracks.last().map(|track| &track.id)
                                })
                    );
                    // Another song's backdrop fades in over the last one's for
                    // three quarters of a second: draw it as it goes. The
                    // fade state lives in the LightStage child entity.
                    let backdrop_fading = view.light_stage_view.read(cx).is_fading();
                    if backdrop_fading && !view.backdrop_animation_driven {
                        cx.notify();
                    }
                    // The page's edges follow whether content lies under its
                    // bars, as the `pageScroll` watch in `ui_main.go` sets
                    // `underTop` and `underBottom`.
                    let edges = view.scroll_edges();
                    if edges != view.scroll_edges {
                        view.scroll_edges = edges;
                        cx.notify();
                    }
                    view.maybe_load_more_stage(cx);
                    view.animate_edges(cx);
                    let bars_active = view.row_bars.active() || view.daily_bars.active();
                    let now_playing = view.now_playing;
                    let stage_pane = now_playing && view.now_pane == now_playing::NowPane::Stage;
                    let lyrics_pane =
                        now_playing && view.now_pane == now_playing::NowPane::Lyrics;
                    // Heavy stage lifecycle: mount on the visible stage pane,
                    // unload when it is left (unless background keep), and
                    // feed the runtime this frame playback state.
                    let accent_hue = cx.theme().primary.h * 360.0;
                    view.sync_heavy_stage(&snapshot, accent_hue, cx);
                    // QA hook: deterministic heavy/light/page cycling for
                    // automated crash & flicker checks (ignored when unset).
                    if std::env::var_os("JIYIN_DEBUG_STAGE_CYCLE").is_some() {
                        static CYCLE_T0: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                        let ms = CYCLE_T0.get_or_init(Instant::now).elapsed().as_millis();
                        if (2500..3200).contains(&ms) {
                            view.choose_pane(now_playing::NowPane::Lyrics, cx);
                        } else if (5500..6200).contains(&ms) {
                            view.choose_pane(now_playing::NowPane::Stage, cx);
                        } else if (8500..9200).contains(&ms) {
                            if view.settings.floating.heavy_stage {
                                view.settings.floating.heavy_stage = false;
                                view.pending_heavy_stage = false;
                                view.settings.save();
                                view.np_move_at = Instant::now();
                                view.np_reveal = 1.0;
                                cx.notify();
                            }
                        } else if (11500..12200).contains(&ms) {
                            if !view.settings.floating.heavy_stage {
                                view.settings.floating.heavy_stage = true;
                                view.pending_heavy_stage = false;
                                view.settings.save();
                                view.np_move_at = Instant::now();
                                view.np_reveal = 1.0;
                                cx.notify();
                            }
                        }
                    }
                    if view.folia_full_visible() != view.main_transparent {
                        cx.notify();
                    }
                    let heavy_showing = view.folia_stage_active()
                        && (view.now_pane == now_playing::NowPane::Stage || view.pending_heavy_stage);
                    let heavy_active = view.stage_host.is_rendering() || heavy_showing;
                    if heavy_active {
                        let version = view.stage_host.version();
                        if version != view.stage.stage_frame_seen {
                            view.stage.stage_frame_seen = version;
                            cx.notify();
                        }
                    }
                    // Working-set trims no longer run on a timer: they happen
                    // once when entering the minimized state and on demand via
                    // `trim_memory_now`. Periodic trims stalled the UI thread
                    // for a recurring CPU/GPU spike every minute.
                    let reduce_motion = cx.reduce_motion();
                    // 背景动效独立单调时钟：只在 Now Playing 可见、正在播放且
                    // 未开启“减少动态”时按真实经过时间推进；暂停/拖进度/引擎
                    // 100ms sync 都不会让相位回退或前跳。
                    let backdrop_active = now_playing
                        && snapshot.playing
                        && !reduce_motion
                        && !heavy_active
                        && !view.folia_full_visible();
                    let backdrop_animating = backdrop_active
                        && snapshot.track.is_some()
                        && (view.settings.fog_backdrop
                            || view.settings.playback_bg_motion
                                != crate::settings::PlaybackBackgroundMotion::Off);
                    // Continuous backdrop motion (Ken Burns cover + drifting
                    // colour fog) is paced by the window's display-frame
                    // callback loop (see `ensure_backdrop_frame_loop`), not by
                    // this background timer. The timer only polls state at
                    // 4 Hz then, so its coarse Windows granularity can no
                    // longer quantise animation redraws to ~15.6 ms steps.
                    let frame_driven = backdrop_animating
                        && !heavy_active
                        && !view.folia_full_visible();
                    view.backdrop_animation_driven = frame_driven;
                    // Single clock writer: while the vsync loop drives the
                    // active backdrop it alone advances `BackdropClock`; the
                    // timer only clears the sample anchor when playback stops
                    // (and owns the clock when the loop is not driving).
                    if now_playing::ticker_should_tick_backdrop_clock(frame_driven, backdrop_active) {
                        view.backdrop_clock.tick(Instant::now(), backdrop_active);
                    }
                    // When the vsync loop is not driving, push the child
                    // snapshot here (outside draw) so paused/static backdrop
                    // changes still reach LightStageView and its fade state.
                    if now_playing && !frame_driven && !heavy_active && !view.folia_full_visible() {
                        view.sync_light_stage_view(cx);
                    }
                    // Heavy stage / closed Now Playing: stop the light stage
                    // completely and drop its snapshot/settings copy so no
                    // hidden background resources stay resident.
                    if !now_playing || view.light_stage_covered() {
                        let light_stage = view.light_stage_view.clone();
                        light_stage.update(cx, |stage, _| stage.clear());
                    }
                    // Words springing in or glowing on the stage get every
                    // frame; the rest of its drift and the words filling in
                    // on the lyrics pane can do with 30 or 20 frames a second.
                    // While the stage shows it is rendered at full quality and full
                    // frame rate, every frame the window can paint; once it is
                    // left, its caches are let go and nothing of it is kept.
                    if now_playing {
                        np_live = true;
                    } else if np_live {
                        // Now Playing is gone: drop the stage and the soft
                        // layers it made, keeping none of it once it's closed.
                        np_live = false;
                        stage_live = false;
                        view.backdrop_clock.reset();
                        now_playing::release_stage_resources();
                        crate::sprites::clear_caches();
                    }
                    if stage_pane && !stage_live {
                        stage_live = true;
                    } else if !stage_pane && stage_live {
                        stage_live = false;
                        now_playing::release_stage_resources();
                    }
                    let stage_fast_anim =
                        stage_pane && !reduce_motion && stage_fast(&snapshot);
                    // While a word is springing, glowing or drifting its glow out, the stage
                    // gets every frame; the quiet stretches between words only need a
                    // gentle tick, which leaves the CPU/GPU free for playback.
                    let stage_hq = stage_pane && snapshot.playing && stage_fast_anim;
                    let live_anim = !reduce_motion
                        && snapshot.playing
                        && (view.settings.smoke
                            // 唱片/磁带旋转只绘制在播放页内部，其他页面不应因此 30fps 重绘。
                            || (now_playing && view.settings.player_style != PlayerStyle::Cover)
                            || daily_spinning
                            || bars_active);
                    // Immersive Now Playing: after the configured delay since
                    // the pointer last moved (or left) the top tabs/close and
                    // the playback bar fade away; any movement brings them back
                    // immediately. 0 = never auto-hide.
                    let hide_secs = view.settings.floating.playback_ui_hide_secs.max(0.0);
                    if view.now_playing {
                        let idle = hide_secs > 0.0
                            && view.np_move_at.elapsed() > Duration::from_secs_f32(hide_secs);
                        // While any stage panel (背景样式/歌词样式/调节/画质) is open the
                        // user may be operating inside it and stop moving the pointer;
                        // keep the whole chrome visible until the panel closes.
                        let panel_open = view.heavy_tune_panel || view.heavy_menu_open.is_some();
                        let target = if panel_open || hide_secs <= 0.0 || !idle { 1.0 } else { 0.0 };
                        if (view.np_reveal - target).abs() > 0.002 {
                            view.np_reveal += (target - view.np_reveal) * 0.38;
                            if (view.np_reveal - target).abs() <= 0.01 {
                                view.np_reveal = target;
                            }
                            cx.notify();
                        }
                    }
                    // Tell the heavy Folia page whether the native chrome is
                    // visible so its bottom subtitle/translation rows lift
                    // above the player bar or drop to the very bottom.
                    view.stage.folia_stage.set_chrome_hidden(view.np_reveal < 0.5);
                    // While the Folia host owns the screen and the GPUI chrome
                    // has faded out, the main window is fully transparent: do
                    // not repaint it just because playback time advanced. The
                    // Folia renderer already received the telemetry and draws
                    // directly on its own GPU surface; pointer movement wakes
                    // the overlay immediately through its event handlers.
                    let folia_owns_screen = view.main_transparent
                        && view.np_reveal <= 0.01
                        && !view.heavy_tune_panel
                        && view.heavy_menu_open.is_none()
                        && view.scrub.is_none();
                    // Folia-style click-through: only while the heavy stage
                    // page is visible; Ctrl+Alt+P anywhere turns it back off.
                    if view.settings.floating.heavy_stage_click_through
                        && jiyin_platform::click_through_combo_down()
                    {
                        view.settings.floating.heavy_stage_click_through = false;
                        view.settings.save();
                        cx.notify();
                    }
                    let want_click_through = now_playing
                        && view.now_pane == now_playing::NowPane::Stage
                        && (view.settings.floating.heavy_stage && crate::style_pack::stage_available())
                        && view.settings.floating.heavy_stage_click_through;
                    if want_click_through != view.stage.click_through_applied {
                        jiyin_platform::set_window_click_through(view.main_hwnd, want_click_through);
                        view.stage.click_through_applied = want_click_through;
                    }
                    let anim_frame = view.frame_interval();
                    let anim_fast = anim_frame.min(Duration::from_millis(33));
                    // Animation frames follow the user's frame-rate setting; 30 fps
                    // stays the smooth default while lower values cut repaint cost.
                    interval = if reduce_motion {
                        // No easing to draw: refresh the clock/lyrics a few times
                        // a second and leave the rest of the window idle.
                        if snapshot.playing {
                            Duration::from_millis(250)
                        } else {
                            Duration::from_millis(500)
                        }
                    } else if heavy_active {
                        // Heavy stage runs at its own capped frame rate; while
                        // paused it drops to the runtime idle 8 fps.
                        let fps = view.settings.floating.heavy_stage_fps.clamp(10, 60) as u64;
                        if snapshot.playing {
                            Duration::from_millis((1000 / fps).max(16))
                        } else {
                            Duration::from_millis(125)
                        }
                    } else if frame_driven {
                        // Backdrop redraws are driven by the vsync-aligned
                        // frame loop; transient UI springs still need the
                        // timer while they settle. Otherwise the timer is a
                        // low-frequency state poll (the engine notifies the
                        // view directly on transport/playlist changes), so
                        // it cannot add off-cadence draws between vsyncs.
                        if burst_active || backdrop_fading || lyric_sliding {
                            anim_fast
                        } else {
                            Duration::from_millis(250)
                        }
                    } else if stage_hq || stage_fast_anim {
                        anim_fast
                    } else if burst_active || backdrop_fading || lyric_sliding {
                        anim_fast
                    } else if lyrics_pane && snapshot.playing {
                        // Word-by-word highlighting in the lyrics pane.
                        anim_fast
                    } else if backdrop_animating {
                        // 封面/色雾背景的 Ken Burns 动效按用户动画帧率推进；
                        // 以前会掉进 50/100 ms 的慢分支导致 10–20fps 一卡一卡。
                        anim_frame
                    } else if stage_pane && snapshot.playing {
                        // Quiet stretch on the stage: slow drift and breath.
                        anim_frame.min(Duration::from_millis(50))
                    } else if live_anim {
                        // Smoke, fog and the spinning records.
                        anim_fast
                    } else if snapshot.playing {
                        // Only the progress clock moves; 10 fps keeps the bar
                        // smooth while avoiding constant full-window repaints.
                        Duration::from_millis(100)
                    } else {
                        Duration::from_millis(250)
                    };
                    if transition_pending {
                        // A transition just landed: poll again promptly so the
                        // next pass refreshes the children with the fresh
                        // snapshot instead of drifting to the idle cadence.
                        interval = interval.min(Duration::from_millis(50));
                    }
                    // With animations off the stage and lyrics are static, so the
                    // clock only needs half-second granularity instead of forcing a
                    // whole-window repaint every tick.
                    let clock_ms = if reduce_motion {
                        (snapshot.position.as_millis() / 500 * 500) as u64
                    } else if frame_driven {
                        // Every animation frame already repaints the progress
                        // bar; keep the ticker from emitting extra off-cadence
                        // redraws just because the extrapolated clock moved.
                        0
                    } else {
                        snapshot.position.as_millis() as u64
                    };
                    let backdrop_frame = if backdrop_animating && !frame_driven {
                        (view.backdrop_clock.seconds() * 120.0).round() as u64
                    } else {
                        0
                    };
                    let now = (
                        clock_ms,
                        snapshot.playing,
                        snapshot.at,
                        snapshot.loading,
                        snapshot.ready,
                        track_key.unwrap_or(0),
                        view.like_burst.is_some(),
                        backdrop_frame,
                    );
                    // A cover that landed draws again, in place of its
                    // placeholder note.
                    let art = crate::artwork::generation();
                    if art != art_seen {
                        art_seen = art;
                        if !folia_owns_screen {
                            cx.notify();
                        }
                    }
                    if drawn.as_ref() != Some(&now) {
                        drawn = Some(now);
                        if !folia_owns_screen {
                            cx.notify();
                        }
                    }
                    // Comments load by themselves as the listener nears the
                    // bottom of what is already loaded, rather than building
                    // hundreds of rows and waiting for a button.
                    if view.now_pane == now_playing::NowPane::Comments
                        && view.comments.more
                        && !view.comments.loading
                        && view.comments.err.is_empty()
                        && !view.comments.list.is_empty()
                        && view.comments.estimated_height > 0.0
                    {
                        let offset = -f32::from(view.comments.scroll.offset().y);
                        let viewport =
                            f32::from(view.comments.scroll.bounds().size.height).max(320.0);
                        if offset + viewport + 260.0 >= view.comments.estimated_height {
                            view.load_comments(cx);
                        }
                    }
                    // The stage is a continuously moving picture: draw every
                    // frame while it plays, not only when the sampled second
                    // or position in milliseconds happened to change.
                    if stage_hq || stage_fast_anim {
                        if !folia_owns_screen && !frame_driven {
                            cx.notify();
                        }
                    }
                    // The bar's heart asks about the song playing, once.
                    if let Some(track) = snapshot.track.clone() {
                        view.ask_track_like(&track, cx);
                    }
                    if perf_on() && tick_at.duration_since(diag_report_at).as_secs_f32() >= 0.999 {
                        diag_report_at = tick_at;
                        eprintln!(
                            "[diag] ticker ticks={} gap_max={:.1}ms interval={}ms anim_fps={} phase={:.3} frame={} active={} playing={} np={} stage_pane={} hq={} fast_anim={} bd_anim={} heavy={}",
                            diag_ticks,
                            diag_gap_max,
                            interval.as_millis(),
                            view.settings.animation_fps,
                            view.backdrop_clock.seconds(),
                            backdrop_frame,
                            backdrop_active,
                            snapshot.playing,
                            now_playing,
                            stage_pane,
                            stage_hq,
                            stage_fast_anim,
                            backdrop_animating,
                            heavy_active,
                        );
                        diag_ticks = 0;
                        diag_gap_max = 0.0;
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        // As MyGo keeps it: a while after playback moved on, and again every
        // while as it plays, in case the app does not get to quit.
        let saver = cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_secs(30))
                .await;
            if this.update(cx, |view, _| view.keep_session()).is_err() {
                break;
            }
        });
        let source_count = sources.len();
        let page_scroll = ScrollHandle::new();
        let plugin_scroll_anchor = ScrollAnchor::for_handle(page_scroll.clone());
        let heavy_tune_input = cx.new(|cx| InputState::new(window, cx));
        let light_stage_view = cx.new(|_| now_playing::LightStageView::new());
        let app_for_lyrics = cx.entity().downgrade();
        let lyrics_pane_view = cx.new(|_| now_playing::LyricsPaneView::new(app_for_lyrics));
        let app_for_bar = cx.entity().downgrade();
        let player_bar_view = cx.new(|_| player_bar::PlayerBarView::new(app_for_bar));
        let heavy_tune_sub = cx.subscribe_in(&heavy_tune_input, window, |view, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } | InputEvent::Blur => view.commit_heavy_tune_edit(window, cx),
            _ => {}
        });
        // The engine fires on its own thread; the watcher only bumps the
        // pending counter, and the main-thread ticker drains it and refreshes
        // the bar/lyrics children without waiting for the next 250/500 ms
        // poll.
        let pending_transition = Arc::new(std::sync::atomic::AtomicU64::new(0));
        {
            let pending = pending_transition.clone();
            player.on_state_changed(Arc::new(move || {
                pending.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }));
        }
        let mut view = Self {
            sources,
            infos,
            player,
            active,
            route: Route::Home,
            page: None,
            loading: false,
            scanning_music: vec![false; source_count],
            error: String::new(),
            history: Vec::new(),
            forward: Vec::new(),
            artist_tab: 0,
            now_playing: false,
            np_gesture: state::NpGesture {
                now_anim_open: false,
                now_anim_gen: 0,
                cover_shine_gen: 0,
                cover_enter_v: 0.0,
                cover_enter_gen: 0,
                cover_track: None,
                cover_at: -1,
                np_pointer_in: false,
            },
            now_t: 0.0,
            now_pull: 0.0,
            now_pull_start: None,
            now_held: false,
            now_pull_last: None,
            now_pull_v: 0.0,
            cover_drag: None,
            cover_spring: None,
            cover_spring_gen: 0,
            cover_swipe: 0.0,
            cover_swipe_gen: 0,
            cover_shine: 0.0,
            cover_pointer: (0.5, 0.5),
            cover_origin: None,
            cover_enter: 0.0,
            np_reveal: 0.0,
            np_reveal_gen: 0,
            np_move_at: std::time::Instant::now(),
            stage: state::StageUi {
                heavy_stop_pending: false,
                heavy_warm_since: None,
                prewarm_suppressed: false,
                heavy_veil_since: None,
                heavy_host_revealed: false,
                stage_frame_seen: 0,
                folia_stage: crate::folia_stage::FoliaStageRuntime::default(),
                transparent_appearance: false,
                opaque_cover_frames: 0,
                stage_round_applied: None,
                click_through_applied: false,
                warm_publish_at: None,
            },
            pending_heavy_stage: false,
            main_hwnd: crate::floating::window_hwnd(window).unwrap_or(0),
            edge_top: 0.0,
            edge_bottom: 0.0,
            top_bar_hovered: false,
            edge_gen: 0,
            edge_animating: false,
            edge_target: (0.0, 0.0),
            now_pane: if settings.lyrics_stage {
                now_playing::NowPane::Stage
            } else {
                now_playing::NowPane::default()
            },
            stage_host: Default::default(),
            agent_rev: agents.as_ref().map(|h| h.state.rev()).unwrap_or(0),
            agent_seen: 1,
            agents,
            agent_rx,
            wall_scroll: ScrollHandle::new(),
            wall_at: None,
            queue_scroll: ScrollHandle::new(),
            queue_at: -1,
            show_scroll: ScrollHandle::new(),
            wall_drag: None,
            wall_dragged: false,
            search,
            _search_subscription: subscription,
            search_loading: false,
            search_error: String::new(),
            generation: 0,
            page_cache: PageCache::default(),
            pending_loads: HashMap::new(),
            load_seq: 0,
            _ticker: ticker,
            data_dir,
            session_path,
            saved_session,
            _session_saver: saver,
            settings,
            lang,
            system_language,
            last_search: None,
            search_focused: false,
            search_open: false,
            search_bounds: None,
            suggestions: Vec::new(),
            suggest_query: String::new(),
            suggest_generation: 0,
            search_highlight: None,
            scrub: None,
            muted_from: 0.0,
            saved_albums_loading: false,
            saved_albums_error: String::new(),
            liked_loading: false,
            liked_error: String::new(),
            episodes_loading: false,
            episodes_error: String::new(),
            subscribing_shows: HashSet::new(),
            radio_starting: String::new(),
            radio_failures: Arc::new(std::sync::Mutex::new(Vec::new())),
            player_transition_pending: pending_transition.clone(),
            station_at: 0,
            playlists: Vec::new(),
            playlist_covers: HashMap::new(),
            link_covers: HashMap::new(),
            cover_prefetching: HashSet::new(),
            cover_prefetch_active: false,
            missing_covers: HashSet::new(),
            mine_collapsed: false,
            saved_collapsed: false,
            source_playlists: ListsCache::default(),
            lists_pending: HashMap::new(),
            lists_seq: 0,
            was_behind: false,
            _activation: activation,
            window_visible: visible_now,
            _visibility: visibility,
            _quit: quit_subscription,
            saving_playlists: HashSet::new(),
            liked: vec![HashMap::new(); source_count],
            like_asked: vec![HashSet::new(); source_count],
            like_burst: None,
            light_stage_view,
            lyrics_pane_view,
            player_bar_view,
            lyrics_height: 640.0,
            enrichment: Arc::new(jiyin_lyrics::service::EnrichmentService::new(256)),
            enrich_rx: None,
            enrich_inflight: None,
            enrich_done_key: None,
            enrich_plain: None,
            light_stage_size: (0.0, 0.0),
            backdrop_clock: now_playing::BackdropClock::default(),
            backdrop_animation_driven: false,
            backdrop_frame_armed: false,
            backdrop_next_frame: None,
            backdrop_parent_countdown: 0,
            backdrop_tick_at: None,
            backdrop_vsync_est: None,
            _appearance: appearance,
            setting_inputs,
            _setting_inputs: setting_subscriptions,
            setting_edits: HashMap::new(),
            settings_error: String::new(),
            cache_used: None,
            settings_window: None,
            floating: state::FloatingUi::new(),
            stage_view_rect: None,
            window_scale: 1.0,
            heavy_menu_open: None,
            heavy_menu_closed_at: None,
            heavy_menu_closed_for: None,
            heavy_tune_panel: false,
            heavy_tune_closed_at: None,
            stage_style_open: None,
            heavy_tune_key: None,
            heavy_tune_input,
            heavy_tune_set: None,
            heavy_tune_text_key: None,
            heavy_tune_text_set: None,
            _heavy_tune_sub: heavy_tune_sub,
            main_transparent: false,
            toast: None,
            toast_id: 0,
            accounts: vec![None; source_count],
            account_asked: vec![false; source_count],
            account_busy: vec![false; source_count],
            account_open: false,
            source_open: false,
            source_bounds: None,
            needs_sign_in: vec![false; source_count],
            asked_sign_in: vec![false; source_count],
            needs_setup: vec![false; source_count],
            setup_reason: vec![String::new(); source_count],
            asked_setup: vec![false; source_count],
            sign_in: None,
            sign_in_gen: 0,
            naming: None,
            deleting: None,
            naming_input,
            _naming_subscription: naming_subscription,
            dev_matrix: false,
            comments: CommentState::default(),
            comment_draft,
            _comment_subscription: comment_subscription,
            quiet: QuietState::default(),
            plugins: state::PluginsUi {
                plugins_community: false,
                plugins_beautify: false,
                beautify_loaded: false,
                beautify_error: String::new(),
                folia_market_error: String::new(),
                plugins_community_folded: true,
                plugins_beautify_folded: true,
                community_more: false,
                community_loaded: false,
                community_generation: 0,
                plugin_install_error: String::new(),
                plugin_pending: None,
                pending_plugins: Vec::new(),
                plugin_dialog_open: false,
                plugin_dialog_github: true,
                deleting_plugin: None,
            },
            plugins_tab: 0,
            plugin_source_input,
            plugin_detail: None,
            plugin_source_status: String::new(),
            pack_source_map: HashMap::new(),
            pack_status: String::new(),
            pack_busy: None,
            beautify_items: Vec::new(),
            beautify_loading: false,
            folia_market_items: Vec::new(),
            folia_market_loading: false,
            stage_shop_rows: 2,
            stage_shop_cols: 4,
            folia_mod_busy: None,
            folia_mod_status: String::new(),
            desc_expanded: None,
            beautify_rhythm_folded: true,
            beautify_bar_folded: true,
            installed_plugins_folded: true,
            installed_packs_folded: true,
            installed_stage_folded: true,
            installed_audio_folded: true,
            community_listings: Vec::new(),
            community_loading: false,
            community_error: String::new(),
            community_query: String::new(),
            community_search,
            _community_search: community_subscription,
            plugin_installing: None,
            plugin_repo,
            _plugin_repo: plugin_repo_subscription,
            plugin_checks: HashMap::new(),
            plugin_updates: HashMap::new(),
            plugin_updating: HashSet::new(),
            plugin_update_errors: HashMap::new(),
            update_state: UpdateState::Idle,
            _update_checker: None,
            _plugin_checker: None,
            page_scroll,
            scrolled: Some(Route::Home),
            nav_scroll: ScrollHandle::new(),
            scroll_edges: (false, false),
            row_bars: crate::bars::BarState::default(),
            daily_bars: crate::bars::BarState::default(),
            scrub_bars: crate::bars::BarState::default(),
            daily_hovered: false,
            daily_fan: 0.0,
            daily_fan_v: 0.0,
            daily_fan_gen: 0,
            plugin_scroll_anchor,
            plugin_marked: None,
            plugin_reveal: false,
        };
        // Hook WM_MOVE / WM_SIZE / WM_NCHITTEST / WM_GETMINMAXINFO once so the
        // Folia host can follow sync and the transparent stage window can be
        // truly borderless (no white non-client frame).
        jiyin_platform::watch_stage_window(view.main_hwnd);
        jiyin_platform::set_stage_borderless(view.main_hwnd, true);
        jiyin_platform::set_stage_round(view.main_hwnd, view.settings.floating.window_round_corners);
        view.stage.stage_round_applied = Some(view.settings.floating.window_round_corners);
        let disabled = view.settings.disabled_plugins.clone();
        for id in disabled {
            if id != "local" {
                view.player.unregister(&id);
            }
        }
        // QA hook: lets automated captures open the heavy stage directly
        // without touching the user's saved settings. Ignored when unset.
        if std::env::var_os("JIYIN_DEBUG_HEAVY_STAGE").is_some() {
            view.settings.floating.heavy_stage = true;
            view.now_playing = true;
            view.now_t = 1.0;
            view.now_pane = crate::now_playing::NowPane::Stage;
            view.np_gesture.np_pointer_in = true;
            view.np_reveal = 1.0;
            view.np_move_at = std::time::Instant::now();
        }
        view.restore_plugin_updates();
        let checker = cx.spawn(async move |this, cx| {
            if this
                .update(cx, |view, cx| view.check_plugin_updates(cx))
                .is_err()
            {
                return;
            }
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(24 * 60 * 60))
                    .await;
                if this
                    .update(cx, |view, cx| view.check_plugin_updates(cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        view._plugin_checker = Some(checker);
        // Looks for a new version of the app soon after launch, and once a
        // day after that, as `useUpdater` in `updates.go` does.
        let update_checker = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(3))
                .await;
            loop {
                if this
                    .update(cx, |view, cx| view.check_updates_automatically(cx))
                    .is_err()
                {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_secs(24 * 60 * 60))
                    .await;
            }
        });
        view._update_checker = Some(update_checker);
        view.apply_appearance(window, cx);
        view.measure_cache(cx);
        view.load_account(cx);
        view.load(cx);
        view.load_playlists(cx);
        view.attach_restored_radio();
        view
    }


    /// The field of a source's text setting, if it has one.
    pub(crate) fn setting_input(&self, source: usize, key: &str) -> Option<&Entity<InputState>> {
        self.setting_inputs
            .iter()
            .find(|field| field.source == source && field.key == key)
            .map(|field| &field.input)
    }


    /// Keeps what the listener chose for a source's setting, and says if the
    /// source would not take it.
    ///
    /// A plugin may take its time to keep a setting, so it is told off the UI
    /// thread: the field the listener typed in stays responsive, and the
    /// answer comes back as it lands.
    pub(crate) fn save_setting(
        &mut self,
        source: usize,
        key: &str,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        let source_arc = self.sources[source].clone();
        let key = key.to_string();
        let value = value.to_string();
        cx.spawn(async move |this, cx| {
            let result: Result<Option<Info>, jiyin_core::SourceError> = cx
                .background_spawn(async move {
                    // Unchanged: nothing to tell the source, or to read again.
                    if source_arc.setting(&key) == value {
                        return Ok(None);
                    }
                    source_arc.set_setting(&key, &value)?;
                    // A setting may change what the source offers.
                    Ok(Some(source_arc.info()))
                })
                .await;
            this.update(cx, |view, cx| {
                match result {
                    Ok(Some(info)) => {
                        view.infos[source] = info;
                        view.settings_error.clear();
                        view.setting_saved(source, cx);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        view.settings_error = error.reason_text().to_string();
                        let message = i18n::keep_setting_failed(view.lang, &error.to_string());
                        view.toast(message, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }


    /// What is being edited for one of a source's settings: a draft from the
    /// source's value, or the edit kept from before. It starts over when the
    /// source's value changed and nothing was typed or failed, as `getDraft`
    /// in `ui_source_settings.go` does.
    pub(crate) fn setting_edit(&self, source: usize, key: &str) -> SettingEdit {
        let current = self.sources[source].setting(key);
        if let Some(edit) = self.setting_edits.get(&(source, key.to_string())) {
            if edit.saving || edit.failed || edit.value != edit.source || current == edit.source {
                return edit.clone();
            }
        }
        SettingEdit {
            source: current.clone(),
            value: current,
            saving: false,
            failed: false,
        }
    }


    /// Keeps what is typed in a source's field as its draft.
    pub(crate) fn draft_setting(
        &mut self,
        source: usize,
        key: &str,
        value: String,
        cx: &mut Context<Self>,
    ) {
        let draft = self.setting_edit(source, key);
        self.setting_edits.insert(
            (source, key.to_string()),
            SettingEdit { value, ..draft },
        );
        cx.notify();
    }


    /// Takes a value from a typed control, such as a switch or a select, and
    /// keeps it with its source at once, as `typedSourceSetting` in
    /// `ui_source_settings.go` does.
    pub(crate) fn set_typed_setting(
        &mut self,
        source: usize,
        key: &str,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        let draft = self.setting_edit(source, key);
        self.setting_edits.insert(
            (source, key.to_string()),
            SettingEdit {
                value: value.to_string(),
                ..draft
            },
        );
        self.keep_typed_setting(source, key, cx);
    }


    /// Keeps the draft of a typed setting with its source, off the UI thread,
    /// and remembers whether it was kept: a failed save keeps the draft, to
    /// try again or discard. Once something was tried it is written again even
    /// when the source seems to hold the value, since a failed save may have
    /// changed memory before it failed, as `keepTypedSetting` in
    /// `ui_source_settings.go` does.
    pub(crate) fn keep_typed_setting(
        &mut self,
        source: usize,
        key: &str,
        cx: &mut Context<Self>,
    ) {
        let id = (source, key.to_string());
        let mut draft = self.setting_edit(source, key);
        if draft.saving || (!draft.failed && draft.value == draft.source) {
            return;
        }
        draft.saving = true;
        let value = draft.value.clone();
        self.setting_edits.insert(id.clone(), draft);
        cx.notify();
        let source_arc = self.sources[source].clone();
        let key_owned = key.to_string();
        let value_owned = value.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    source_arc.set_setting(&key_owned, &value_owned)?;
                    // A setting may change what the source offers.
                    Ok::<Info, SourceError>(source_arc.info())
                })
                .await;
            let saved = value.clone();
            let edit_id = id.clone();
            this.update(cx, move |view, cx| {
                if let Some(edit) = view.setting_edits.get_mut(&edit_id) {
                    edit.saving = false;
                    match &result {
                        Ok(_) => {
                            edit.failed = false;
                            edit.source = saved;
                        }
                        Err(_) => edit.failed = true,
                    }
                }
                match result {
                    Ok(info) => {
                        view.infos[source] = info;
                        view.settings_error.clear();
                        view.setting_saved(source, cx);
                    }
                    Err(error) => {
                        view.settings_error = error.reason_text().to_string();
                        let message = i18n::keep_setting_failed(view.lang, &error.to_string());
                        view.toast(message, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }


    /// Puts a typed setting's field back to its source's value. After a failed
    /// save the source's value is written back through it too, since memory
    /// may have changed before the save failed, as `Discard changes` in
    /// `ui_source_settings.go` does.
    pub(crate) fn discard_typed_setting(
        &mut self,
        source: usize,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let draft = self.setting_edit(source, key);
        let value = if draft.failed {
            let id = (source, key.to_string());
            if let Some(edit) = self.setting_edits.get_mut(&id) {
                edit.value = edit.source.clone();
            }
            draft.source
        } else {
            self.setting_edits.remove(&(source, key.to_string()));
            self.sources[source].setting(key)
        };
        if let Some(input) = self.setting_input(source, key).cloned() {
            input.update(cx, |state, cx| state.set_value(value.clone(), window, cx));
        }
        if draft.failed {
            self.keep_typed_setting(source, key, cx);
        } else {
            cx.notify();
        }
    }


    /// A word of the app's own, in the language it speaks now.
    pub(crate) fn t(&self, key: &'static str) -> &'static str {
        i18n::tr(self.lang, key)
    }


    /// What the source calls one of the app's pages, or else what the app
    /// does, as `builtinTitle` in `ui_main.go` answers.
    pub(crate) fn builtin_title(&self, name: &str, fallback: &'static str) -> String {
        self.infos
            .get(self.active)
            .and_then(|info| {
                info.navigation
                    .iter()
                    .find(|nav| nav.builtin.as_deref() == Some(name) && !nav.title.is_empty())
            })
            .map(|nav| i18n::source_text(self.lang, &nav.title))
            .unwrap_or_else(|| self.t(fallback).to_string())
    }


    /// The account signed in to the source showing, if the source has one and
    /// said who.
    pub(crate) fn account(&self) -> Option<&Account> {
        self.accounts.get(self.active).and_then(|account| account.as_ref())
    }


    /// Whether the source showing has accounts and is yet to say who's signed
    /// in, as `accountUnknown` in `sources.go` answers.
    pub(crate) fn account_unknown(&self) -> bool {
        self.account_unknown_at(self.active)
    }


    /// Whether the source `index` has accounts and is yet to say who's signed
    /// in.
    pub(crate) fn account_unknown_at(&self, index: usize) -> bool {
        self.sources
            .get(index)
            .is_some_and(|source| source.can("account"))
            && !self
                .account_asked
                .get(index)
                .copied()
                .unwrap_or(false)
    }


    /// Whether the source showing wants a listener and has none.
    pub(crate) fn signed_out(&self) -> bool {
        self.sources
            .get(self.active)
            .is_some_and(|source| source.can("signIn"))
            && self.account().is_none()
            && !self.account_unknown()
    }


    /// Whether the source `index` wants a listener and has none.
    pub(crate) fn source_signed_out(&self, index: usize) -> bool {
        let Some(source) = self.sources.get(index) else {
            return false;
        };
        let unknown = source.can("account")
            && !self.account_asked.get(index).copied().unwrap_or(false);
        source.can("signIn")
            && self.accounts.get(index).and_then(|a| a.as_ref()).is_none()
            && !unknown
    }


    /// Whether the source of `track` does what's named.
    pub(crate) fn track_can(&self, track: &Track, what: &str) -> bool {
        let index = self.source_index(track);
        self.sources
            .get(index)
            .is_some_and(|source| source.can(what))
    }


    /// Keeps where playback is, if it moved since last kept.
    pub(crate) fn keep_session(&mut self) {
        let Some(session) = self.player.session() else {
            return;
        };
        let Ok(json) = serde_json::to_string(&session) else {
            return;
        };
        if json == self.saved_session {
            return;
        }
        if write_session_file(&self.session_path, &json) {
            self.saved_session = json;
        }
    }


    pub fn player(&self) -> &Player {
        &self.player
    }

}


#[cfg(test)]
mod tests {
    use super::{np_covers, page_extra, scroll_edges};
    use crate::Route;

    #[test]
    fn a_scrubbed_bar_shows_where_the_pointer_holds_it() {
        use crate::player_bar::shown_position;
        use std::time::Duration;
        let playing = Duration::from_secs(30);
        let total = Duration::from_secs(120);
        assert_eq!(shown_position(playing, total, None), playing);
        assert_eq!(
            shown_position(playing, total, Some(0.5)),
            Duration::from_secs(60)
        );
        assert_eq!(
            shown_position(playing, total, Some(2.0)),
            Duration::from_secs(120)
        );
    }

    #[test]
    fn letting_go_of_the_bar_seeks_short_of_the_end() {
        use crate::player_bar::seek_target;
        use std::time::Duration;
        let total = Duration::from_secs(120);
        assert_eq!(
            seek_target(total, 0.6),
            Duration::from_millis(72_000)
        );
        assert_eq!(seek_target(total, 1.0), Duration::from_secs(119));
        assert_eq!(seek_target(total, 0.0), Duration::ZERO);
        assert_eq!(seek_target(Duration::from_millis(400), 1.0), Duration::ZERO);
    }

    #[test]
    fn letting_go_of_the_cover_flicks_or_springs_back() {
        use crate::now_playing::{cover_release, settle_step, CoverRelease};
        let size = 300.0;
        assert!(matches!(
            cover_release(-size * 0.5, 0.0, size),
            CoverRelease::Next
        ));
        assert!(matches!(
            cover_release(size * 0.5, 0.0, size),
            CoverRelease::Prev
        ));
        // A short drag let go still springs back.
        assert!(matches!(
            cover_release(-size * 0.2, -100.0, size),
            CoverRelease::Settle
        ));
        // A flick goes through though it went only a little way.
        assert!(matches!(
            cover_release(-size * 0.2, -size * 3.0, size),
            CoverRelease::Next
        ));
        assert!(matches!(
            cover_release(size * 0.2, size * 3.0, size),
            CoverRelease::Prev
        ));
        // A flick the other way springs back.
        assert!(matches!(
            cover_release(-size * 0.2, size * 3.0, size),
            CoverRelease::Settle
        ));
        // A swipe past three tenths across changes the song, held back past
        // half the cover's width.
        use crate::now_playing::{swipe_offset, swipe_release};
        assert!(matches!(
            swipe_release(-size * 0.4, size),
            CoverRelease::Next
        ));
        assert!(matches!(
            swipe_release(size * 0.4, size),
            CoverRelease::Prev
        ));
        assert!(matches!(
            swipe_release(-size * 0.1, size),
            CoverRelease::Settle
        ));
        assert_eq!(swipe_offset(-size * 0.25, size), -size * 0.25);
        assert!(swipe_offset(-size, size).abs() < size);
        // Growing out of the cover, near the bar the card is only its cover.
        use crate::now_playing::np_bloom;
        assert_eq!(np_bloom(0.0, true, false), (0.0, 0.0));
        assert_eq!(np_bloom(1.0, true, false), (1.0, 1.0));
        let (ink, bloom) = np_bloom(0.2, true, false);
        assert!(ink > 0.5 && ink < 1.0);
        assert!(bloom > 0.0 && bloom < 0.5);
        assert_eq!(np_bloom(0.3, false, false), (1.0, 1.0));
        assert_eq!(np_bloom(0.3, true, true), (1.0, 1.0));
        // The bar's cover is gone while Now Playing grows out of it.
        use crate::player_bar::mini_cover_opacity;
        assert_eq!(mini_cover_opacity(0.0, true, false), 1.0);
        assert_eq!(mini_cover_opacity(0.5, true, false), 0.0);
        assert_eq!(mini_cover_opacity(0.5, false, false), 1.0);
        assert_eq!(mini_cover_opacity(0.5, true, true), 1.0);
        // The cover's glare is a core of light fading out in rings.
        use crate::now_playing::{glare_rings, GLARE_RINGS};
        let rings = glare_rings(400., 64., 90., 0.26);
        assert!(rings[0].0 > rings[GLARE_RINGS - 1].0);
        assert!((rings[GLARE_RINGS - 1].0 - 64.).abs() < 0.01);
        assert!(rings.iter().all(|ring| ring.1 > 0.0 && ring.1 <= 1.0));
        assert!(rings.iter().map(|ring| ring.1).sum::<f32>() > 0.2);
        assert!(glare_rings(400., 64., 90., 0.0)
            .iter()
            .all(|ring| ring.1 == 0.0));
        // The page's scroll edges fade in and out over 180 ms.
        use super::edge_step;
        let mut edge = 0.0;
        let mut steps = 0;
        while edge < 1.0 {
            edge = edge_step(edge, 1.0, 0.016);
            steps += 1;
            assert!(steps <= 20);
        }
        assert_eq!(edge, 1.0);
        assert_eq!(steps, 12);
        let mut gone = 1.0;
        for _ in 0..12 {
            gone = edge_step(gone, 0.0, 0.016);
        }
        assert_eq!(gone, 0.0);
        // The parts of Now Playing rise into place one after another as it
        // opens, and are all there at rest.
        use crate::now_playing::rise_at;
        assert_eq!(rise_at(0.0, 1.0), (0.0, 24.0));
        assert_eq!(rise_at(1.0, 1.0), (1.0, 0.0));
        let (first, _) = rise_at(0.4, 1.0);
        let (second, _) = rise_at(0.4, 3.0);
        assert!(first > second);
        assert_eq!(second, 0.0);
        assert_eq!(rise_at(0.99, 4.0), (1.0, 0.0));
        // Now Playing's tabs fade in over a fifth of a second and back out.
        use crate::now_playing::reveal_step;
        let mut shown = 0.0;
        let mut steps = 0;
        while shown < 1.0 {
            shown = reveal_step(shown, 1.0, 0.016);
            steps += 1;
            assert!(steps <= 20);
        }
        assert_eq!(shown, 1.0);
        assert!(steps >= 12);
        let mut hidden = 1.0;
        while hidden > 0.0 {
            hidden = reveal_step(hidden, 0.0, 0.016);
        }
        assert_eq!(hidden, 0.0);
        // The cover slides in to rest from either side.
        use crate::now_playing::slide_step;
        let mut value = 0.5;
        let mut velocity = 0.0;
        for _ in 0..400 {
            let (next, speed) = slide_step(value, velocity, 0.016);
            value = next;
            velocity = speed;
            if value == 0.0 && velocity == 0.0 {
                break;
            }
        }
        assert_eq!((value, velocity), (0.0, 0.0));
        let mut left = -0.5;
        let mut speed = 0.0;
        for _ in 0..400 {
            let (next, v) = slide_step(left, speed, 0.016);
            left = next;
            speed = v;
            if left == 0.0 && speed == 0.0 {
                break;
            }
        }
        assert_eq!((left, speed), (0.0, 0.0));
        // The spring settles exactly at rest.
        let mut offset = 120.0;
        let mut velocity = -400.0;
        for _ in 0..400 {
            let (next, speed) = settle_step(offset, velocity, 0.016);
            offset = next;
            velocity = speed;
            if offset == 0.0 && velocity == 0.0 {
                break;
            }
        }
        assert_eq!((offset, velocity), (0.0, 0.0));
    }

    #[test]
    fn the_daily_covers_fan_out_with_a_bounce_and_settle() {
        let mut value = 0.0;
        let mut velocity = 0.0;
        let mut peak: f32 = 0.0;
        for _ in 0..90 {
            let (next, speed) = crate::home::fan_step(value, velocity, 1.0, 0.016);
            value = next;
            velocity = speed;
            peak = peak.max(value);
        }
        // It opens past where it rests, as a bounce does, then settles.
        assert!(peak > 1.0, "peak {peak}");
        assert!(peak < 1.3, "peak {peak}");
        assert_eq!((value, velocity), (1.0, 0.0));
        // Leaving brings it back in to rest.
        let mut value = 1.0;
        let mut velocity = 0.0;
        for _ in 0..120 {
            let (next, speed) = crate::home::fan_step(value, velocity, 0.0, 0.016);
            value = next;
            velocity = speed;
        }
        assert_eq!((value, velocity), (0.0, 0.0));
    }

    #[test]
    fn now_playing_covers_the_page_only_when_open_all_the_way_and_at_rest() {
        assert!(np_covers(true, 1.0, 0.0, false));
        // Opening or closing it does not cover the page yet.
        assert!(!np_covers(true, 0.7, 0.0, false));
        assert!(!np_covers(false, 0.0, 0.0, false));
        // Held, or pulled down, the page shows under it again.
        assert!(!np_covers(true, 1.0, 0.0, true));
        assert!(!np_covers(true, 1.0, 12.0, false));
    }

    #[test]
    fn the_edges_show_only_while_content_lies_under_the_bars() {
        // A page that fits shows neither.
        assert_eq!(scroll_edges(0., 0., 48.), (false, false));
        // A long page at its top shows only the foot's edge.
        assert_eq!(scroll_edges(0., 1000., 48.), (false, true));
        // Scrolled some way down shows both.
        assert_eq!(scroll_edges(120., 1000., 32.), (true, true));
        // At its end only the top's.
        assert_eq!(scroll_edges(1000., 1000., 32.), (true, false));
        // Content within the room left past the bottom is not under it.
        assert_eq!(scroll_edges(960., 990., 32.), (true, false));
        assert_eq!(scroll_edges(948., 996., 48.), (true, false));
        assert_eq!(scroll_edges(947., 996., 48.), (true, true));
    }

    #[test]
    fn card_pages_keep_more_room_past_the_foot_than_lists() {
        assert_eq!(page_extra(&Route::Home), 48.);
        assert_eq!(page_extra(&Route::Shows), 48.);
        assert_eq!(page_extra(&Route::Stations), 48.);
        assert_eq!(page_extra(&Route::Plugins), 48.);
        assert_eq!(page_extra(&Route::Liked), 32.);
        assert_eq!(page_extra(&Route::Album("1".into())), 32.);
        assert_eq!(page_extra(&Route::Playlist("2".into())), 32.);
    }

    #[test]
    fn state_matrix_covers_six_states_and_two_themes() {
        use super::{
            matrix_state_fill, matrix_state_text, matrix_theme, ControlState, MATRIX_CONTROLS,
            MATRIX_THEMES,
        };
        // Six states × two themes = 12 cells; five control kinds per cell.
        assert_eq!(MATRIX_THEMES.len(), 2);
        assert_eq!(MATRIX_CONTROLS.len(), 5);
        assert_eq!(ControlState::ALL.len(), 6);
        let mut cells = 0usize;
        for (dark, _) in MATRIX_THEMES {
            let sem = matrix_theme(dark);
            for state in ControlState::ALL {
                let fill = matrix_state_fill(sem, state);
                let ink = matrix_state_text(sem, state);
                // Real token values only: neither fill nor text may be zeroed.
                assert_ne!(fill, 0, "fill token for {state:?} must be set");
                assert_ne!(ink, 0, "text token for {state:?} must be set");
                // The focus ring is the shared focus_ring token on both themes.
                assert_ne!(sem.focus_ring, 0);
                cells += 1;
            }
        }
        assert_eq!(cells, 12);
        // State names stay non-empty and unique.
        for state in ControlState::ALL {
            assert!(!state.name().is_empty());
        }
    }
}
