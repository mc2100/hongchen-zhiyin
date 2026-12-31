//! The window's state and its content pane: which source is showing, which
//! page, and what the source answered for it.

use crate::page_cache::{liked_changes, ListsCache, PageCache, PageKey};
use crate::settings::{Appearance, Language, PlayerStyle, Quality, Settings};
use crate::updates::{self, UpdateState};
use crate::{
    home, i18n, now_playing, player_bar, sidebar, song_file_name, Route, TOP_BAR_HEIGHT,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;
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

/// The dialog asking for a playlist's name: a new one's, or the new name of
/// the playlist `rename`, with the song to add to a new one if `add` is set.
#[derive(Clone)]
struct NamingDialog {
    rename: Option<String>,
    add: Option<Track>,
    busy: bool,
}

/// The dialog asking whether to delete one of the listener's playlists.
#[derive(Clone)]
struct DeletingDialog {
    id: String,
    name: String,
}

/// Signing in to a source, which does it its own way, in the listener's
/// browser or wherever, which can take minutes.
#[derive(Clone, Default)]
struct SignInDialog {
    source: usize,
    waiting: bool,
    /// Once waiting has lasted the settle time, or the source sent a prompt:
    /// a sign-in that answers at once does not flash its wait.
    settled: bool,
    err: String,
    prompt: SignInPrompt,
    gen: u64,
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
    now_anim_open: bool,
    now_anim_gen: u64,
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
    pub(crate) cover_shine_gen: u64,
    pub(crate) cover_pointer: (f32, f32),
    pub(crate) cover_origin: Option<Point<Pixels>>,
    /// Where the cover enters from when the song changes, a fraction of
    /// its width, positive from the right and negative from the left,
    /// springing to rest, as `coverSlide` in `ui_cover.go` brings it in.
    pub(crate) cover_enter: f32,
    pub(crate) cover_enter_v: f32,
    pub(crate) cover_enter_gen: u64,
    /// The song the cover showed last, to tell which way the next one
    /// slides in from.
    pub(crate) cover_track: Option<u64>,
    pub(crate) cover_at: i32,
    /// Whether the pointer is in the Now Playing window, and how far its
    /// tabs and close button have faded in or out, as `reveal` in
    /// `ui_nowplaying.go` shows them only while it is.
    pub(crate) np_pointer_in: bool,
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
    /// The host must be stopped, but only after the next opaque GPUI frame
    /// has covered it. Hiding WebView2 before restoring our opaque frame left
    /// a black/desktop gap for a frame or two on every stage switch.
    pub(crate) heavy_stop_pending: bool,
    /// When the listener last left the Stage pane while keeping heavy stage
    /// enabled. The host stays warm (hidden, RAF paused) briefly so switching
    /// back is near instant; after the grace period it is fully unmounted.
    pub(crate) heavy_warm_since: Option<std::time::Instant>,
    /// When the cold host was first uncovered. A short opaque theme-colored
    /// veil covers WebView2's white default surface until its first composited
    /// frame arrives (~150 ms), then fades out over ~180 ms.
    pub(crate) heavy_veil_since: Option<std::time::Instant>,
    /// True once that first reveal veil finished; warm pane returns then need
    /// no veil and show the parked Folia frame immediately.
    pub(crate) heavy_host_revealed: bool,
    /// Raw Win32 handle of the main window, for click-through toggling.
    pub(crate) main_hwnd: isize,
    /// Whether WS_EX_TRANSPARENT is currently applied to the main window.
    pub(crate) click_through_applied: bool,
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
    /// Last heavy-stage frame version painted, so the ticker only redraws
    /// when the mounted runtime published a new frame.
    stage_frame_seen: u64,
    /// Where the words are scrolled, and the line they were brought to.
    pub(crate) now_scroll: ScrollHandle,
    /// The song the words belong to, so a new one starts over.
    pub(crate) now_lyric_track: String,
    /// The line last brought a third of the way down.
    pub(crate) now_lyric_at: Option<usize>,
    /// Where the words are easing to, as `AnimateTo` in the original slides
    /// the active line into place instead of jumping.
    pub(crate) now_lyric_target: Option<f32>,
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
    /// Whether the speaker's popover is open, and where it is anchored.
    pub(crate) volume_open: bool,
    /// Whether the pointer holds the volume slider's knob, which darkens
    /// while it does, as `popKnobPressed` in `ui_player.go` draws it.
    pub(crate) volume_pressed: bool,
    pub(crate) volume_bounds: Option<Bounds<Pixels>>,
    pub(crate) player_bar_bounds: Option<Bounds<Pixels>>,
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
    /// Now Playing's backdrop as last painted: which cover it was painted
    /// from, the one before it while the new one fades in, and when the fade
    /// began, as `backdropCache` in `backdrop.go` holds them.
    pub(crate) backdrop_key: Option<String>,
    pub(crate) backdrop_before: Option<String>,
    pub(crate) backdrop_fade_at: Option<std::time::Instant>,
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
    /// Floating lyrics overlay: the overlay window, the tiny unlock hotzone,
    /// their raw Win32 handles, and whether a deferred open is in flight.
    pub(crate) floating_overlay: Option<AnyWindowHandle>,
    pub(crate) floating_unlock: Option<AnyWindowHandle>,
    pub(crate) floating_overlay_hwnd: Option<isize>,
    pub(crate) floating_unlock_hwnd: Option<isize>,
    /// Real Folia WebView2 heavy stage runtime (only mounted while visible).
    pub(crate) folia_stage: crate::folia_stage::FoliaStageRuntime,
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
    /// Whether DWM composition attribute is currently in transparent mode.
    /// Turned on early (while root still paints an opaque cover) and turned
    /// off one opaque frame late, so the transition never exposes desktop or
    /// a black frame between surface attribute changes.
    pub(crate) transparent_appearance: bool,
    pub(crate) opaque_cover_frames: u8,
    /// Last rounded-corner preference applied to the borderless heavy stage.
    pub(crate) stage_round_applied: Option<bool>,
    pub(crate) floating_opening: bool,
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
    /// Whether the Plugins page shows the community's plugins instead of the
    /// installed ones, as `choosePluginsTab` in `ui_plugins.go` switches it.
    pub(crate) plugins_community: bool,
    /// Whether the Plugins page shows the Built-in Beautify packs tab.
    pub(crate) plugins_beautify: bool,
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
    pub(crate) beautify_loaded: bool,
    pub(crate) beautify_error: String,
    /// Folia community visualizer mods (Folium mod market).
    pub(crate) folia_market_items: Vec<crate::folia_mods::MarketEntry>,
    pub(crate) folia_market_loading: bool,
    pub(crate) folia_market_error: String,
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
    pub(crate) plugins_community_folded: bool,
    pub(crate) plugins_beautify_folded: bool,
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
    pub(crate) community_more: bool,
    pub(crate) community_error: String,
    pub(crate) community_loaded: bool,
    pub(crate) community_query: String,
    community_generation: u64,
    /// The field that searches the community's plugins.
    pub(crate) community_search: Entity<InputState>,
    _community_search: Subscription,
    /// The repository or plugin on its way in, if one is, and why the last
    /// one did not install.
    pub(crate) plugin_installing: Option<String>,
    pub(crate) plugin_install_error: String,
    /// A plugin downloaded or read and not installed yet, shown in the
    /// dialog for the listener to allow, as `installer.pending` in
    /// `plugin_install.go` holds it.
    pub(crate) plugin_pending: Option<jiyin_plugin::Pending>,
    /// Plugins just installed, taken in on the next draw when a window is at
    /// hand to make their fields.
    pending_plugins: Vec<String>,
    /// The dialog asking about a plugin on its way in, as `installDialog` in
    /// `plugin_install.go` draws it: one downloaded or read, a field to type
    /// a GitHub repository in, or one from this computer being opened.
    plugin_dialog_open: bool,
    /// Whether the dialog asks for a GitHub repository (`installer.github`).
    plugin_dialog_github: bool,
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
    /// The plugin being asked about removing: its ID and name.
    deleting_plugin: Option<(String, String)>,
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
}

/// Takes the item at `index` out of `list`, if it has one.
fn remove_at<T>(list: &mut Vec<T>, index: usize) {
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
                        view.transparent_appearance = false;
                        view.opaque_cover_frames = 0;
                        view.stage_round_applied = None;
                        gpui_kit::base::set_root_surface_transparent(window, false);
                    }
                    // Minimizing / hiding tears the heavy Folia host down
                    // immediately; it is remounted when the stage is visible
                    // again. No process or local server stays resident.
                    view.heavy_stop_pending = false;
                    view.heavy_warm_since = None;
                    view.heavy_veil_since = None;
                    view.pending_heavy_stage = false;
                    view.stage_view_rect = None;
                    view.folia_stage.stop();
                }
            }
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
                _ => {}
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
            let mut drawn: Option<(u64, bool, i32, bool, bool, u64, bool)> = None;
            let mut interval = Duration::from_millis(250);
            let mut art_seen = crate::artwork::generation();
            // Whether the stage made its rendering caches; they are dropped
            // as soon as the stage leaves the screen or the window minimizes.
            let mut stage_live = false;
            let mut np_live = false;
            let mut hidden_cleared = false;
            let mut last_hidden_trim = Instant::now();
            let mut last_evict = Instant::now();
            let mut last_trim = Instant::now();
            let mut last_idle_trim = Instant::now();
            let mut evicted = 0usize;
            let mut evicted_since_trim = 0usize;
            loop {
                cx.background_executor().timer(interval).await;
                let alive = this.update(cx, |view, cx| {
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
                        view.folia_stage.stop();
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
                            jiyin_platform::trim_memory();
                            last_hidden_trim = Instant::now();
                        } else if last_hidden_trim.elapsed() >= Duration::from_secs(30) {
                            // Track changes, crossfade decoders and cache work keep
                            // allocating while the window is minimized. Hand pages
                            // back to the system regularly so the working set stays
                            // flat instead of creeping up between songs; the loop
                            // already skips every UI update while hidden, so this is
                            // the only housekeeping needed and it never touches a
                            // visible frame.
                            last_hidden_trim = Instant::now();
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
                    if hidden_cleared {
                        // Back from minimized: give the idle trim a fresh
                        // grace period instead of counting the hidden time.
                        last_idle_trim = Instant::now();
                    }
                    hidden_cleared = false;
                    if last_evict.elapsed() >= Duration::from_millis(2000) {
                        last_evict = Instant::now();
                        // Drop decoded cover textures that scrolled out of view
                        // so a long session stays within a modest RAM/GPU budget.
                        evicted = crate::artwork::evict_stale(cx);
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
                    let snapshot = view.player.snapshot();
                    // The words ease towards the active line, rather than
                    // jumping there as `AnimateTo` in the original slides it.
                    let mut lyric_sliding = false;
                    if let Some(target) = view.now_lyric_target {
                        let cur = view.now_scroll.offset().y.as_f32();
                        let diff = target - cur;
                        if cx.reduce_motion() || diff.abs() < 0.6 {
                            view.now_scroll.set_offset(Point {
                                x: px(0.),
                                y: px(target),
                            });
                            view.now_lyric_target = None;
                        } else {
                            view.now_scroll.set_offset(Point {
                                x: px(0.),
                                y: px(cur + diff * 0.22),
                            });
                            lyric_sliding = true;
                        }
                        cx.notify();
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
                    if track_key != view.cover_track {
                        let changed = view.cover_track.is_some() && track_key.is_some();
                        view.cover_track = track_key;
                        if changed && view.now_playing && !cx.reduce_motion() {
                            let dir = if view.cover_at >= 0
                                && snapshot.at >= 0
                                && snapshot.at < view.cover_at
                            {
                                -1.0
                            } else {
                                1.0
                            };
                            view.slide_cover(dir, cx);
                        }
                        view.cover_at = snapshot.at;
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
                    // three quarters of a second: draw it as it goes.
                    let backdrop_fading = view.backdrop_fade_at.is_some_and(|at| {
                        at.elapsed() < Duration::from_millis(700)
                    });
                    if view.backdrop_fade_at.is_some() && !backdrop_fading {
                        view.backdrop_fade_at = None;
                        view.backdrop_before = None;
                    }
                    if backdrop_fading {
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
                        if version != view.stage_frame_seen {
                            view.stage_frame_seen = version;
                            cx.notify();
                        }
                    }
                    // Paused and quiet: nothing on screen is animating, so hand
                    // the idle working set back to Windows once playback has
                    // been stopped for a while (including a session restored
                    // paused). Pages fault back in lazily on the next click or
                    // play; while music plays or the stage runs this stays off
                    // so it never adds a hitch to playback.
                    if !snapshot.playing && !snapshot.loading && !heavy_active {
                        if last_idle_trim.elapsed() >= Duration::from_secs(60) {
                            last_idle_trim = Instant::now();
                            jiyin_platform::trim_memory();
                        }
                    } else {
                        last_idle_trim = Instant::now();
                    }
                    // Do not compact the heap or trim the working set on a short timer while
                    // music plays: those calls stall the UI thread and were a periodic
                    // CPU/GPU spike. Only hand memory back after a long quiet stretch,
                    // and only if evicted covers actually freed something.
                    let reduce_motion = cx.reduce_motion();
                    if evicted > 0 {
                        evicted_since_trim += evicted;
                        evicted = 0;
                    }
                    if evicted_since_trim > 0
                        && last_trim.elapsed() >= Duration::from_secs(45)
                        && (!snapshot.playing || !now_playing)
                    {
                        last_trim = Instant::now();
                        evicted_since_trim = 0;
                        jiyin_platform::trim_memory();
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
                    view.folia_stage.set_chrome_hidden(view.np_reveal < 0.5);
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
                    if want_click_through != view.click_through_applied {
                        jiyin_platform::set_window_click_through(view.main_hwnd, want_click_through);
                        view.click_through_applied = want_click_through;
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
                    } else if stage_hq || stage_fast_anim {
                        anim_fast
                    } else if burst_active || backdrop_fading || lyric_sliding {
                        anim_fast
                    } else if lyrics_pane && snapshot.playing {
                        // Word-by-word highlighting in the lyrics pane.
                        anim_fast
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
                    // With animations off the stage and lyrics are static, so the
                    // clock only needs half-second granularity instead of forcing a
                    // whole-window repaint every tick.
                    let clock_ms = if reduce_motion {
                        (snapshot.position.as_millis() / 500 * 500) as u64
                    } else {
                        snapshot.position.as_millis() as u64
                    };
                    let now = (
                        clock_ms,
                        snapshot.playing,
                        snapshot.at,
                        snapshot.loading,
                        snapshot.ready,
                        track_key.unwrap_or(0),
                        view.like_burst.is_some(),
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
                        if !folia_owns_screen {
                            cx.notify();
                        }
                    }
                    // The bar's heart asks about the song playing, once.
                    if let Some(track) = snapshot.track.clone() {
                        view.ask_track_like(&track, cx);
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
        let heavy_tune_sub = cx.subscribe_in(&heavy_tune_input, window, |view, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } | InputEvent::Blur => view.commit_heavy_tune_edit(window, cx),
            _ => {}
        });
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
            now_t: 0.0,
            now_pull: 0.0,
            now_pull_start: None,
            now_held: false,
            now_pull_last: None,
            now_pull_v: 0.0,
            now_anim_open: false,
            now_anim_gen: 0,
            cover_drag: None,
            cover_spring: None,
            cover_spring_gen: 0,
            cover_swipe: 0.0,
            cover_swipe_gen: 0,
            cover_shine: 0.0,
            cover_shine_gen: 0,
            cover_pointer: (0.5, 0.5),
            cover_origin: None,
            cover_enter: 0.0,
            cover_enter_v: 0.0,
            cover_enter_gen: 0,
            cover_track: None,
            cover_at: -1,
            np_pointer_in: false,
            np_reveal: 0.0,
            np_reveal_gen: 0,
            np_move_at: std::time::Instant::now(),
            pending_heavy_stage: false,
            heavy_stop_pending: false,
            heavy_warm_since: None,
            heavy_veil_since: None,
            heavy_host_revealed: false,
            main_hwnd: crate::floating::window_hwnd(window).unwrap_or(0),
            click_through_applied: false,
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
            stage_frame_seen: 0,
            now_scroll: ScrollHandle::new(),
            now_lyric_track: String::new(),
            now_lyric_at: None,
            now_lyric_target: None,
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
            volume_open: false,
            volume_pressed: false,
            volume_bounds: None,
            player_bar_bounds: None,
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
            station_at: 0,
            playlists: Vec::new(),
            playlist_covers: HashMap::new(),
            link_covers: HashMap::new(),
            cover_prefetching: HashSet::new(),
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
            saving_playlists: HashSet::new(),
            liked: vec![HashMap::new(); source_count],
            like_asked: vec![HashSet::new(); source_count],
            like_burst: None,
            backdrop_key: None,
            backdrop_before: None,
            backdrop_fade_at: None,
            _appearance: appearance,
            setting_inputs,
            _setting_inputs: setting_subscriptions,
            setting_edits: HashMap::new(),
            settings_error: String::new(),
            cache_used: None,
            settings_window: None,
            floating_overlay: None,
            floating_unlock: None,
            floating_overlay_hwnd: None,
            floating_unlock_hwnd: None,
            folia_stage: crate::folia_stage::FoliaStageRuntime::default(),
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
            transparent_appearance: false,
            opaque_cover_frames: 0,
    stage_round_applied: None,
            floating_opening: false,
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
            comments: CommentState::default(),
            comment_draft,
            _comment_subscription: comment_subscription,
            quiet: QuietState::default(),
            plugins_community: false,
            plugins_beautify: false,
            plugins_tab: 0,
            plugin_source_input,
            plugin_detail: None,
            plugin_source_status: String::new(),
            pack_source_map: HashMap::new(),
            pack_status: String::new(),
            pack_busy: None,
            beautify_items: Vec::new(),
            beautify_loading: false,
            beautify_loaded: false,
            beautify_error: String::new(),
            folia_market_items: Vec::new(),
            folia_market_loading: false,
            folia_market_error: String::new(),
            stage_shop_rows: 2,
            stage_shop_cols: 4,
            folia_mod_busy: None,
            folia_mod_status: String::new(),
            desc_expanded: None,
            plugins_community_folded: true,
            plugins_beautify_folded: true,
            beautify_rhythm_folded: true,
            beautify_bar_folded: true,
            installed_plugins_folded: true,
            installed_packs_folded: true,
            installed_stage_folded: true,
            installed_audio_folded: true,
            community_listings: Vec::new(),
            community_loading: false,
            community_more: false,
            community_error: String::new(),
            community_loaded: false,
            community_query: String::new(),
            community_generation: 0,
            community_search,
            _community_search: community_subscription,
            plugin_installing: None,
            plugin_install_error: String::new(),
            plugin_pending: None,
            pending_plugins: Vec::new(),
            plugin_dialog_open: false,
            plugin_dialog_github: true,
            plugin_repo,
            _plugin_repo: plugin_repo_subscription,
            plugin_checks: HashMap::new(),
            plugin_updates: HashMap::new(),
            plugin_updating: HashSet::new(),
            plugin_update_errors: HashMap::new(),
            update_state: UpdateState::Idle,
            _update_checker: None,
            deleting_plugin: None,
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
        view.stage_round_applied = Some(view.settings.floating.window_round_corners);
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
            view.np_pointer_in = true;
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

    /// Puts the app in the light or the dark the listener chose, or the one
    /// the system is in.
    fn apply_appearance(&self, window: &mut Window, cx: &mut Context<Self>) {
        let system_is_dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let dark = self.settings.appearance.mode(system_is_dark) == ThemeMode::Dark;
        Theme::change(self.settings.appearance.mode(system_is_dark), Some(window), cx);
        // The colors are MyGo's `paletteFor`, not the kit's: the app and the
        // music it shows look like the app it is a copy of.
        let curve = crate::settings::clamp_animation_curve(&self.settings.animation_curve);
        Theme::update(cx, |theme| {
            paint_mygo_theme(theme, dark);
            theme.motion.apply_curve(&curve);
        });
        // The kit's own scrollbars (in dialogs and other drawers) keep the
        // bar MyGo draws over every scroll area.
        crate::scrollbar::install_theme(cx, dark);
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

    /// Asks a source who is signed in, as `loadAccount` in `ui_account.go`
    /// does.
    pub(crate) fn load_account(&mut self, cx: &mut Context<Self>) {
        self.load_account_at(self.active, false, cx);
    }

    /// Asks every source who is signed in, as the Plugins page does.
    pub(crate) fn load_accounts(&mut self, cx: &mut Context<Self>) {
        for index in 0..self.sources.len() {
            self.load_account_at(index, false, cx);
        }
    }

    /// Clears what a source needed setting up for, loads anew what may now
    /// show, and asks again who is signed in, as `saveSetting` and
    /// `grantPrograms` in `ui_settings.go` do.
    fn setting_saved(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(needs) = self.needs_setup.get_mut(index) {
            *needs = false;
        }
        if let Some(asked) = self.asked_setup.get_mut(index) {
            *asked = false;
        }
        if let Some(reason) = self.setup_reason.get_mut(index) {
            reason.clear();
        }
        if index == self.active {
            self.forget_source_pages(index);
            self.load_playlists(cx);
            if !matches!(self.route, Route::Settings | Route::Plugins) {
                self.reload_page(cx);
            }
        }
        self.load_account_at(index, true, cx);
        cx.notify();
    }

    fn load_account_at(&mut self, index: usize, force: bool, cx: &mut Context<Self>) {
        let Some(source) = self.sources.get(index).cloned() else {
            return;
        };
        if !source.can("account")
            || self.account_busy.get(index).copied().unwrap_or(false)
            || (!force && self.account_asked.get(index).copied().unwrap_or(false))
        {
            return;
        }
        if let Some(busy) = self.account_busy.get_mut(index) {
            *busy = true;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let answer = cx.background_spawn(async move { source.account() }).await;
            this.update(cx, |view, cx| {
                if index >= view.sources.len() {
                    return;
                }
                view.account_busy[index] = false;
                let first = !view.account_asked[index];
                view.account_asked[index] = true;
                match answer {
                    Ok(account) => {
                        let had = view.accounts[index].is_some();
                        let has = account.is_some();
                        view.accounts[index] = account;
                        let needs_sign_in = view
                            .needs_sign_in
                            .get(index)
                            .copied()
                            .unwrap_or(false);
                        if first && !had && has && !needs_sign_in {
                            // What it listed as it started was already this
                            // listener's; hearts asked about before are dropped.
                            view.liked[index].clear();
                            view.like_asked[index].clear();
                        } else if had != has {
                            view.after_account(index, cx);
                        }
                        cx.notify();
                    }
                    Err(error) => {
                        let message = view.t("Couldn't reach this plugin");
                        let _ = view.problem(index, error, message, cx);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Loads anew what is personal to who listens to the source `index`, as
    /// `afterAccount` in `ui_account.go` does.
    fn after_account(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(asked) = self.account_asked.get_mut(index) {
            *asked = true;
        }
        if let Some(needs) = self.needs_sign_in.get_mut(index) {
            *needs = false;
        }
        if let Some(asked) = self.asked_sign_in.get_mut(index) {
            *asked = false;
        }
        if index < self.liked.len() {
            self.liked[index].clear();
            self.like_asked[index].clear();
        }
        if index == self.active {
            self.forget_source_pages(index);
            self.load_playlists(cx);
            if !matches!(self.route, Route::Settings | Route::Plugins) {
                self.reload_page(cx);
            }
        }
        cx.notify();
    }

    /// Asks the listener to sign in to the source `index`, showing the dialog
    /// it asks in, as `promptSignIn` in `ui_account.go` does.
    pub(crate) fn prompt_sign_in(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(source) = self.sources.get(index) else {
            return;
        };
        if !source.can("signIn") {
            let name = self.infos[index].name.clone();
            let message = i18n::not_available(self.lang, &name);
            self.toast(message, cx);
            return;
        }
        self.account_open = false;
        self.sign_in_gen += 1;
        self.sign_in = Some(SignInDialog {
            source: index,
            gen: self.sign_in_gen,
            ..SignInDialog::default()
        });
        cx.notify();
    }

    /// Puts away the sign-in dialog. A sign-in that ends after the listener
    /// closed it still counts.
    pub(crate) fn close_sign_in(&mut self, cx: &mut Context<Self>) {
        self.sign_in = None;
        cx.notify();
    }

    /// Signs in to the source the dialog asks about, off the UI thread: it
    /// waits for the listener at the source, as `startSignIn` in
    /// `ui_account.go` does.
    pub(crate) fn start_sign_in(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.sign_in.clone() else {
            return;
        };
        if dialog.waiting {
            return;
        }
        let index = dialog.source;
        let Some(source) = self.sources.get(index).cloned() else {
            return;
        };
        let gen = dialog.gen;
        if let Some(current) = &mut self.sign_in {
            current.waiting = true;
            current.settled = false;
            current.err.clear();
            current.prompt = SignInPrompt::default();
        }
        cx.notify();
        // What the source wants shown arrives from its worker thread: a
        // channel carries it to the UI, which watches for it as it runs.
        let (tx, rx) = std::sync::mpsc::channel::<SignInPrompt>();
        source.on_sign_in_prompt(Box::new(move |prompt| {
            let _ = tx.send(prompt);
        }));
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(80))
                .await;
            let mut latest = None;
            while let Ok(prompt) = rx.try_recv() {
                latest = Some(prompt);
            }
            let alive = this.update(cx, |view, cx| {
                let Some(current) = view.sign_in.as_mut() else {
                    return false;
                };
                if current.gen != gen || !current.waiting {
                    return false;
                }
                if let Some(prompt) = latest {
                    current.prompt = prompt;
                    current.settled = true;
                    current.err.clear();
                    cx.notify();
                }
                true
            });
            if !alive.unwrap_or(false) {
                break;
            }
        })
        .detach();
        // A sign-in that answers at once does not flash its waiting text.
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            this.update(cx, |view, cx| {
                if let Some(current) = view.sign_in.as_mut() {
                    if current.gen == gen && current.waiting && !current.settled {
                        current.settled = true;
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { source.sign_in() })
                .await;
            this.update(cx, |view, cx| {
                let current = view
                    .sign_in
                    .as_ref()
                    .is_some_and(|current| current.gen == gen);
                if current {
                    if let Some(dialog) = &mut view.sign_in {
                        dialog.waiting = false;
                    }
                }
                match result {
                    Ok(account) => {
                        if current {
                            view.sign_in = None;
                        }
                        if index < view.accounts.len() {
                            view.accounts[index] = Some(account);
                            view.after_account(index, cx);
                        }
                        cx.notify();
                    }
                    Err(error) => {
                        eprintln!(
                            "source {}: sign in: {}",
                            view.infos
                                .get(index)
                                .map(|info| info.id.as_str())
                                .unwrap_or("?"),
                            error.reason_text()
                        );
                        if current {
                            let reason = if error.reason_text().is_empty() {
                                error.to_string()
                            } else {
                                error.reason_text().to_string()
                            };
                            if let Some(dialog) = &mut view.sign_in {
                                dialog.err = reason;
                            }
                            cx.notify();
                        }
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Makes out what went wrong with what a source was asked, for a page's
    /// error state or a toast: `message`, with what the source said. A source
    /// that wants a sign-in or a setting takes the listener where they can fix
    /// it, as `problem` in `sources.go` does.
    fn problem(
        &mut self,
        index: usize,
        error: SourceError,
        message: &'static str,
        cx: &mut Context<Self>,
    ) -> String {
        let source_id = self
            .infos
            .get(index)
            .map(|info| info.id.clone())
            .unwrap_or_default();
        eprintln!("source {source_id}: {message}: {error}");
        match error.kind() {
            SourceErrorKind::SignIn => {
                if let Some(needs) = self.needs_sign_in.get_mut(index) {
                    *needs = true;
                }
                if index < self.asked_sign_in.len() && !self.asked_sign_in[index] {
                    self.asked_sign_in[index] = true;
                    self.prompt_sign_in(index, cx);
                }
                let name = self
                    .infos
                    .get(index)
                    .map(|info| info.name.clone())
                    .unwrap_or_default();
                i18n::sign_in_to_see(self.lang, &name)
            }
            SourceErrorKind::Setup => {
                if let Some(needs) = self.needs_setup.get_mut(index) {
                    *needs = true;
                }
                let reason = error.reason_text().to_string();
                if let Some(slot) = self.setup_reason.get_mut(index) {
                    *slot = reason.clone();
                }
                if index < self.asked_setup.len() && !self.asked_setup[index] {
                    self.asked_setup[index] = true;
                    if self.route != Route::Plugins {
                        self.go(Route::Plugins, cx);
                    }
                }
                if reason.is_empty() {
                    let name = self
                        .infos
                        .get(index)
                        .map(|info| info.name.clone())
                        .unwrap_or_default();
                    i18n::needs_setup(self.lang, &name)
                } else {
                    reason
                }
            }
            SourceErrorKind::Unsupported => message.to_string(),
            _ => {
                let detail = error.reason_text();
                if detail.is_empty() {
                    message.to_string()
                } else {
                    format!("{message}: {detail}")
                }
            }
        }
    }

    /// Hears from the player that a source wants something of the listener
    /// before a song plays, as `sourceFailed` in `sources.go` does.
    fn playback_failed(
        &mut self,
        failure: jiyin_player::PlaybackFailure,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .infos
            .iter()
            .position(|info| info.id == failure.source)
        else {
            return;
        };
        let error = SourceError::new(failure.kind, failure.reason);
        let message = self.t("Couldn't play this song");
        let _ = self.problem(index, error, message, cx);
    }

    /// Hears why a station asking for more songs did not get any, as
    /// `radioFeed` in `ui_radio.go` passes it to `problem`.
    fn radio_failed(
        &mut self,
        failure: jiyin_player::PlaybackFailure,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .infos
            .iter()
            .position(|info| info.id == failure.source)
        else {
            return;
        };
        let error = SourceError::new(failure.kind, failure.reason);
        let message = self.t("The station didn't answer");
        let _ = self.problem(index, error, message, cx);
    }

    /// Says an action a source refused failed, taking the listener where it
    /// can be fixed when it wants a sign-in or a setting, as `actionFailed` in
    /// `sources.go` does.
    fn action_failed(
        &mut self,
        index: usize,
        error: SourceError,
        message: &'static str,
        cx: &mut Context<Self>,
    ) {
        match error.kind() {
            SourceErrorKind::SignIn => self.prompt_sign_in(index, cx),
            SourceErrorKind::Setup => {
                if let Some(needs) = self.needs_setup.get_mut(index) {
                    *needs = true;
                }
                if let Some(reason) = self.setup_reason.get_mut(index) {
                    *reason = error.reason_text().to_string();
                }
                if self.route != Route::Plugins {
                    self.go(Route::Plugins, cx);
                }
            }
            _ => {
                let message = self.t(message);
                self.toast(message, cx);
            }
        }
    }

    /// Signs out of the source showing, at once in the app and then with its
    /// source, as `signOut` in `ui_account.go` does.
    pub(crate) fn sign_out(&mut self, cx: &mut Context<Self>) {
        self.sign_out_source(self.active, cx);
    }

    /// Signs out of the source `index`, as a plugin's card does.
    pub(crate) fn sign_out_source(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(source) = self.sources.get(index).cloned() else {
            return;
        };
        if self.account_open && index == self.active {
            self.account_open = false;
        }
        if index < self.accounts.len() {
            self.accounts[index] = None;
        }
        self.after_account(index, cx);
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { source.sign_out() }).await;
            if let Err(error) = result {
                eprintln!("source sign out: {}", error.reason_text());
                this.update(cx, |view, cx| {
                    view.action_failed(index, error, "Couldn't sign out", cx);
                })
                .ok();
            }
        })
        .detach();
    }

    /// Opens the listener's own page at the source, loaded anew each time, as
    /// `openMyPage` in `ui_account.go` does.
    pub(crate) fn open_my_page(&mut self, page: String, cx: &mut Context<Self>) {
        self.account_open = false;
        self.now_playing = false;
        self.go(Route::Browse(page), cx);
    }

    /// Tunes the player to the station `station`: at once if it is already
    /// playing, or after asking the source for songs to start it with, as
    /// `playStation` in `ui_radio.go` does.
    pub(crate) fn play_station(&mut self, station: Station, cx: &mut Context<Self>) {
        self.play_station_at(self.active, station, cx);
    }

    /// Like `play_station`, for the source at `index`, whether or not it is
    /// the one open in the sidebar.
    pub(crate) fn play_station_at(
        &mut self,
        index: usize,
        station: Station,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self.sources.get(index).cloned() else {
            return;
        };
        if !source.can("stations") || !source.can("stationNext") {
            return;
        }
        let source_id = self.infos[index].id.clone();
        let name = crate::radio_name(&source_id, &station.id, &station.name);
        let snapshot = self.player.snapshot();
        if snapshot.radio == name {
            if !snapshot.playing {
                self.player.toggle_play();
            }
            return;
        }
        if self.radio_starting == name {
            return;
        }
        self.radio_starting = name.clone();
        cx.notify();
        let station_id = station.id.clone();
        // Kept for the feed the station calls on to fill the queue after.
        let feed_source = source.clone();
        cx.spawn(async move |this, cx| {
            let sent = station_id.clone();
            let (tracks, error) = cx
                .background_spawn(async move {
                    let mut found: Vec<Track> = Vec::new();
                    let mut error = None;
                    for _ in 0..3 {
                        if !found.is_empty() {
                            break;
                        }
                        match source.station_next(&sent) {
                            Ok(more) => {
                                found = more.into_iter().filter(|track| !track.unavailable).collect();
                            }
                            Err(failed) => {
                                error = Some(failed);
                                break;
                            }
                        }
                    }
                    (found, error)
                })
                .await;
            this.update(cx, |view, cx| {
                if view.radio_starting != name {
                    return;
                }
                view.radio_starting.clear();
                if let Some(error) = error {
                    let message = view.t("The station didn't answer");
                    let _ = view.problem(index, error, message, cx);
                }
                if tracks.is_empty() {
                    let message = view.t("This station can't play right now. Try again later.");
                    view.toast(message, cx);
                    return;
                }
                let feed =
                    station_feed(feed_source, station_id, view.radio_failures.clone());
                view.player.play_radio(name.clone(), tracks, feed);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Picks the `index`th station of the stations page: tuning to it when a
    /// station of this source is already on, as `stationSwitch` in
    /// `ui_radio.go` does.
    pub(crate) fn choose_station(
        &mut self,
        index: usize,
        station: Station,
        cx: &mut Context<Self>,
    ) {
        self.station_at = index;
        let source_id = self.infos[self.active].id.clone();
        let snapshot = self.player.snapshot();
        if let Some((source, id, _)) = crate::radio_parts(&snapshot.radio) {
            if source == source_id {
                if id == station.id {
                    cx.notify();
                    return;
                }
                self.play_station(station, cx);
                return;
            }
        }
        cx.notify();
    }

    /// Leaves the radio the player is tuned to, saying which, as
    /// `exitRadio` in `ui_radio.go` does.
    pub(crate) fn exit_radio(&mut self, cx: &mut Context<Self>) {
        let snapshot = self.player.snapshot();
        let Some((_, _, label)) = crate::radio_parts(&snapshot.radio) else {
            return;
        };
        let label = label.to_string();
        self.player.end_radio();
        let message = i18n::left_radio(self.lang, &label);
        self.toast(message, cx);
    }

    /// Gives the radio playback was left on the feed that fills its queue
    /// again.
    fn attach_restored_radio(&self) {
        let snapshot = self.player.snapshot();
        let Some((source, id, label)) = crate::radio_parts(&snapshot.radio) else {
            return;
        };
        let Some(index) = self.infos.iter().position(|info| info.id == source) else {
            return;
        };
        let source = source.to_string();
        let id = id.to_string();
        let label = label.to_string();
        let feed = station_feed(
            self.sources[index].clone(),
            id.clone(),
            self.radio_failures.clone(),
        );
        self.player
            .attach_radio(crate::radio_name(&source, &id, &label), feed);
    }

    /// Subscribes the listener to the podcast its page shows, or unsubscribes
    /// them, at once in the app and then with its source, going back if it
    /// refuses, as `toggleSubscribe` in `ui_podcast.go` does.
    pub(crate) fn toggle_subscribe(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.sources.get(self.active).cloned() else {
            return;
        };
        if !source.can("subscribeShow") {
            return;
        }
        let index = self.active;
        let Some(PageData::Show(page)) = &mut self.page else {
            return;
        };
        let id = page.show.id.clone();
        if id.is_empty() || !self.subscribing_shows.insert(id.clone()) {
            return;
        }
        let subscribed = !page.show.subscribed;
        page.show.subscribed = subscribed;
        self.remember_page();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let sent = id.clone();
            let result = cx
                .background_spawn(async move { source.subscribe_show(&sent, subscribed) })
                .await;
            this.update(cx, |view, cx| {
                view.subscribing_shows.remove(&id);
                match result {
                    Ok(()) => {
                        let message = if subscribed {
                            view.t("Subscribed")
                        } else {
                            view.t("Unsubscribed")
                        };
                        view.toast(message, cx);
                    }
                    Err(error) => {
                        if let Some(PageData::Show(page)) = &mut view.page {
                            if page.show.id == id {
                                page.show.subscribed = !subscribed;
                            }
                        }
                        view.remember_page();
                        view.action_failed(index, error, "That didn't work. Try again later.", cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Says `message` once over everything, then puts it away after a while,
    /// as MyGo's toast does.
    pub(crate) fn toast(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        let message = message.into();
        if message.is_empty() {
            return;
        }
        self.toast_id += 1;
        let id = self.toast_id;
        self.toast = Some(message);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(2200))
                .await;
            this.update(cx, |view, cx| {
                if view.toast_id == id {
                    view.toast = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Which source a song came from, by the source's own ID on it.
    pub(crate) fn source_index(&self, track: &Track) -> usize {
        track
            .source
            .as_deref()
            .and_then(|id| self.infos.iter().position(|info| info.id == id))
            .unwrap_or(self.active)
    }

    /// Whether the song's source likes songs, or episodes, as `canLike` in
    /// `ui_like.go` asks. A source that cannot shows no heart.
    pub(crate) fn can_like(&self, track: &Track) -> bool {
        let index = self.source_index(track).min(self.sources.len().saturating_sub(1));
        let Some(source) = self.sources.get(index) else {
            return false;
        };
        if track.show_id.as_deref().is_some_and(|show| !show.is_empty()) {
            source.can("likeEpisode")
        } else {
            source.can("like")
        }
    }

    /// Whether the listener likes the song, as the source last answered.
    pub(crate) fn is_liked(&self, track: &Track) -> bool {
        let index = self.source_index(track);
        self.liked
            .get(index)
            .and_then(|liked| liked.get(&track.id))
            .copied()
            .unwrap_or(false)
    }

    /// Whether the listener is typing in one of the app's text fields, whose
    /// keys are its own.
    fn is_typing(&self, window: &Window, cx: &App) -> bool {
        if self
            .search
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
        {
            return true;
        }
        if self
            .naming_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
        {
            return true;
        }
        if self
            .comment_draft
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
        {
            return true;
        }
        self.setting_inputs
            .iter()
            .any(|field| field.input.read(cx).focus_handle(cx).is_focused(window))
    }

    /// Makes the comments those of `track`, loading their first page once it
    /// changed, as `commentsFor` in `ui_comments.go` does.
    pub(crate) fn comments_for(
        &mut self,
        track: &Track,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = format!("{}\0{}", track.source.clone().unwrap_or_default(), track.id);
        if self.comments.track == key {
            return;
        }
        let index = self.source_index(track);
        let source = self.comments.source;
        let id = track.id.clone();
        self.comments = CommentState {
            track: key,
            source: index,
            id,
            scroll: ScrollHandle::new(),
            shown_total: if source == index {
                self.comments.shown_total
            } else {
                0
            },
            ..CommentState::default()
        };
        self.comment_draft
            .update(cx, |state, cx| state.set_value("", window, cx));
        if self
            .sources
            .get(index)
            .is_some_and(|source| source.can("comments"))
        {
            self.load_comments(cx);
        }
        cx.notify();
    }

    /// Loads the next page of the comments, as `loadComments` in
    /// `ui_comments.go` does.
    pub(crate) fn load_comments(&mut self, cx: &mut Context<Self>) {
        if self.comments.loading {
            return;
        }
        let index = self.comments.source;
        let Some(source) = self.sources.get(index).cloned() else {
            return;
        };
        if !source.can("comments") {
            return;
        }
        let track_key = self.comments.track.clone();
        let track_id = self.comments.id.clone();
        let offset = self.comments.list.len() as i64;
        self.comments.loading = true;
        self.comments.err.clear();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_spawn(async move { source.comments(&track_id, offset) })
                .await;
            this.update(cx, |view, cx| {
                if view.comments.track != track_key {
                    return;
                }
                view.comments.loading = false;
                match answer {
                    Ok(page) => {
                        view.comments.loaded = true;
                        // New comments shift the pages: those already shown
                        // come again, and are listed once.
                        for comment in page.comments {
                            if !view.comments.list.iter().any(|seen| seen.id == comment.id) {
                                view.comments.list.push(comment);
                            }
                        }
                        view.comments.total = view.comments.total.max(page.total);
                        let count = view.comments.list.len() as i64;
                        view.comments.total = view.comments.total.max(count);
                        view.comments.more = page.more && !view.comments.list.is_empty();
                    }
                    Err(error) => {
                        let message = view.t("Couldn't load the comments");
                        let problem = view.problem(index, error, message, cx);
                        view.comments.err = problem;
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The hot comment to show in a quiet part of `track` at `pos`, or none,
    /// as `quietComment` in `ui_quiet.go` answers.
    pub(crate) fn quiet_comment(
        &mut self,
        track: &Track,
        lines: Option<&[jiyin_lyrics::Line]>,
        loaded: bool,
        pos: Duration,
    ) -> Option<Comment> {
        if !self.settings.hot_comments {
            return None;
        }
        let lines = lines.unwrap_or(&[]);
        let key = format!("{}\0{}", track.source.clone().unwrap_or_default(), track.id);
        let length = Duration::from_millis(track.duration.max(0) as u64);
        if self.quiet.track != key || self.quiet.lines != lines.len() || self.quiet.quiets.is_none()
        {
            self.quiet.track = key;
            self.quiet.lines = lines.len();
            let mut quiets = jiyin_lyrics::quiets(lines, length, Duration::from_secs(8));
            if lines.is_empty() && loaded && length >= Duration::from_secs(8) {
                quiets = vec![jiyin_lyrics::Quiet {
                    from: Duration::ZERO,
                    to: length,
                }];
            }
            self.quiet.quiets = Some(quiets);
        }
        let comments_key = format!(
            "{}\0{}",
            track.source.clone().unwrap_or_default(),
            track.id
        );
        if self.comments.track != comments_key {
            return None;
        }
        // The ten most liked, in the order they came when tied; those that
        // don't fit don't show.
        let mut top: Vec<Comment> = self
            .comments
            .list
            .iter()
            .filter(|comment| comment.likes > 0)
            .cloned()
            .collect();
        top.sort_by(|a, b| b.likes.cmp(&a.likes));
        top.truncate(10);
        let hot: Vec<Comment> = top
            .into_iter()
            .filter(|comment| {
                let count = comment.text.chars().count();
                count > 0 && count <= 140
            })
            .collect();
        if hot.is_empty() {
            return None;
        }
        let lead = Duration::from_millis(1200);
        let tail = Duration::from_millis(1000);
        let slot = Duration::from_secs(10);
        let mut shown = 0usize;
        for quiet in self.quiet.quiets.as_deref().unwrap_or(&[]) {
            let from = quiet.from + lead;
            let to = quiet.to.saturating_sub(tail);
            if pos < from {
                return None;
            }
            let span = to.saturating_sub(from);
            let slots = ((span.as_nanos() + slot.as_nanos() / 2) / slot.as_nanos()).max(1) as usize;
            if pos < to {
                let each = span / slots as u32;
                if each.is_zero() {
                    return None;
                }
                let index = (((pos - from).as_nanos() / each.as_nanos()) as usize).min(slots - 1);
                return hot.get((shown + index) % hot.len()).cloned();
            }
            shown += slots;
        }
        None
    }

    /// Takes the listener's choice of hot comments, and keeps it for next run.
    /// Takes whether the progress bars trail smoke while music plays, keeps
    /// it, as the smoke setting in `ui_settings.go` does.
    /// Takes what coding agents have asked the window to do since the last
    /// frame, as the original's `waitForAgentCall` loop does on its UI
    /// thread.
    pub(crate) fn pump_agent_calls(&mut self, cx: &mut Context<Self>) -> bool {
        let mut pending = false;
        let mut calls = Vec::new();
        if let Some(rx) = self.agent_rx.as_ref() {
            while let Ok(call) = rx.try_recv() {
                calls.push(call);
            }
        }
        let mut replies: Vec<(std::sync::mpsc::Sender<Result<String, String>>, Result<String, String>)> =
            Vec::new();
        for call in calls {
            match call {
                crate::agents::AgentUiCall::Show { view, reply } => {
                    pending = true;
                    let result = self.agent_show(&view, cx);
                    replies.push((reply, result));
                }
                crate::agents::AgentUiCall::Volume(volume) => {
                    pending = true;
                    if (self.settings.volume - volume).abs() > 1e-4 {
                        self.settings.volume = volume;
                        self.settings.save();
                    }
                }
                crate::agents::AgentUiCall::Liked { source, id, reply } => {
                    pending = true;
                    let index = self
                        .sources
                        .iter()
                        .position(|s| s.info().id == source);
                    let liked = index.and_then(|index| {
                        if !self.sources[index].can("like") {
                            return None;
                        }
                        self.liked.get(index).and_then(|map| map.get(&id)).copied()
                    });
                    let _ = reply.send(liked);
                }
                crate::agents::AgentUiCall::PlayStation {
                    source,
                    station,
                    reply,
                } => {
                    pending = true;
                    let result = match self.sources.iter().position(|s| s.info().id == source) {
                        Some(index) => {
                            self.play_station_at(index, station, cx);
                            Ok(())
                        }
                        None => Err(format!(
                            "no source {source:?} in the music player: list_sources lists them"
                        )),
                    };
                    let _ = reply.send(result);
                }
                crate::agents::AgentUiCall::LibraryChanged { source, playlist } => {
                    pending = true;
                    if let Some(index) = self.sources.iter().position(|s| s.info().id == source) {
                        self.library_changed(index, playlist, cx);
                    }
                }
                crate::agents::AgentUiCall::LikedSet { source, id, liked } => {
                    pending = true;
                    if let Some(index) = self.sources.iter().position(|s| s.info().id == source) {
                        if let Some(map) = self.liked.get_mut(index) {
                            map.insert(id, liked);
                        }
                        if self.active == index && self.route == Route::Liked {
                            self.forget_source_pages(index);
                            self.reload_page(cx);
                        }
                        cx.notify();
                    }
                }
            }
        }
        for (reply, result) in replies {
            let _ = reply.send(result);
        }
        pending
    }

    fn agent_show(&mut self, view: &str, cx: &mut Context<Self>) -> Result<String, String> {
        match view {
            "" | "main" => {
                if self.now_playing {
                    self.now_playing = false;
                    self.start_now_animation(cx);
                }
                cx.notify();
                Ok("Hongchen Zhiyin is in front.".into())
            }
            "now_playing" | "lyrics" | "queue" => {
                if self.player.snapshot().track.is_none() {
                    return Err("nothing is playing, so Now Playing has nothing to show".into());
                }
                if view == "lyrics" {
                    self.now_pane = self.lyrics_pane_chosen();
                } else if view == "queue" {
                    self.now_pane = now_playing::NowPane::Queue;
                }
                if !self.now_playing {
                    self.now_playing = true;
                    self.start_now_animation(cx);
                }
                cx.notify();
                Ok("Hongchen Zhiyin is in front.".into())
            }
            other => Err(format!(
                "view is main, now_playing, lyrics or queue, not {other:?}"
            )),
        }
    }

    /// Takes whether coding agents may use the app over MCP and keeps it, as
    /// `setAgents` in `agents.go` does.
    pub(crate) fn set_agents(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.settings.agents == on {
            return;
        }
        self.settings.agents = on;
        self.settings.save();
        cx.notify();
    }

    pub(crate) fn set_smoke(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.settings.smoke == on {
            return;
        }
        self.settings.smoke = on;
        self.settings.save();
        cx.notify();
    }

    /// Takes whether the app looks for a new version once a day, and keeps
    /// it, as the updater's automatic checks setting does.
    pub(crate) fn set_update_checks(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.settings.update_checks == on {
            return;
        }
        self.settings.update_checks = on;
        self.settings.save();
        cx.notify();
    }

    /// Takes whether a new version is downloaded in the background, which
    /// needs automatic checks and starts off.
    pub(crate) fn set_update_downloads(&mut self, on: bool, cx: &mut Context<Self>) {
        if !self.settings.update_checks || self.settings.update_downloads == on {
            return;
        }
        self.settings.update_downloads = on;
        self.settings.save();
        cx.notify();
    }

    /// Checks for a new version if the daily check is due, as the updater's
    /// automatic checks do.
    fn check_updates_automatically(&mut self, cx: &mut Context<Self>) {
        if !self.settings.update_checks {
            return;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        if let Some(at) = self
            .settings
            .updates_checked
            .as_deref()
            .and_then(crate::settings::parse_rfc3339)
        {
            if now - at < 24 * 60 * 60 {
                return;
            }
        }
        self.check_updates(false, cx);
    }

    /// Looks for a newer version of the app on GitHub, off the UI thread, as
    /// the updater's `CheckForUpdates` does, saying what came of it.
    pub fn check_updates(&mut self, manual: bool, cx: &mut Context<Self>) {
        if matches!(self.update_state, UpdateState::Checking) {
            return;
        }
        self.update_state = UpdateState::Checking;
        self.settings.updates_checked = Some(crate::settings::now_rfc3339());
        self.settings.save();
        cx.notify();
        let current = updates::current_version();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { updates::check(current) })
                .await;
            this.update(cx, |view, cx| {
                let lang = view.lang;
                match result {
                    Ok(Some(release)) => {
                        view.update_state = UpdateState::Available(release.clone());
                        if manual {
                            let message = i18n::update_available(lang, &release.version);
                            view.toast(message, cx);
                        }
                        if view.settings.update_downloads && release.installer.is_some() {
                            view.download_update(release, true, cx);
                        }
                    }
                    Ok(None) => {
                        view.update_state = UpdateState::UpToDate;
                        if manual {
                            view.toast(view.t("Up to date"), cx);
                        }
                    }
                    Err(error) => {
                        view.update_state = UpdateState::Failed(error);
                        if manual {
                            view.toast(view.t("Couldn't check for updates"), cx);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Downloads the update's Windows installer off the UI thread. When
    /// `stage` is set it is kept for the next time the app opens, as
    /// automatic downloads do; otherwise it is ready to install now.
    fn download_update(&mut self, release: updates::Release, stage: bool, cx: &mut Context<Self>) {
        if matches!(self.update_state, UpdateState::Downloading(_)) {
            return;
        }
        self.update_state = UpdateState::Downloading(release.clone());
        cx.notify();
        let dir = self.data_dir.join("updates");
        cx.spawn(async move |this, cx| {
            let download_dir = dir.clone();
            let to_download = release.clone();
            let result = cx
                .background_spawn(async move { updates::download(&to_download, &download_dir) })
                .await;
            this.update(cx, |view, cx| {
                match result {
                    Ok(path) => {
                        if stage {
                            let _ = updates::stage_update(&release, &path, &dir);
                        }
                        view.update_state = UpdateState::Ready(release, path);
                        let message = i18n::update_ready(view.lang);
                        view.toast(message, cx);
                    }
                    Err(error) => {
                        view.update_state = UpdateState::DownloadFailed(release, error);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Downloads the newer version the check found, to install now.
    pub(crate) fn download_update_now(&mut self, cx: &mut Context<Self>) {
        let release = match &self.update_state {
            UpdateState::Available(release) | UpdateState::DownloadFailed(release, _) => {
                release.clone()
            }
            _ => return,
        };
        self.download_update(release, false, cx);
    }

    /// Runs the downloaded installer and quits, as the updater applies an
    /// update: the installer puts the new version in place.
    pub(crate) fn install_update(&mut self, cx: &mut Context<Self>) {
        let (release, path) = match &self.update_state {
            UpdateState::Ready(release, path) => (release.clone(), path.clone()),
            _ => return,
        };
        if let Err(error) = jiyin_platform::open_path(&path) {
            self.update_state = UpdateState::DownloadFailed(release, error);
            cx.notify();
            return;
        }
        cx.quit();
    }

    /// Takes whether Now Playing's backdrop becomes fog in the cover's colors,
    /// keeps it, as the fog setting in `ui_settings.go` does.
    pub(crate) fn set_fog_backdrop(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.settings.fog_backdrop == on {
            return;
        }
        self.settings.fog_backdrop = on;
        self.settings.save();
        cx.notify();
    }

    /// Whether a source is on: the local one always, and a plugin unless it
    /// is among the disabled ones, as `pluginEnabled` in `app.go` says.
    pub(crate) fn plugin_enabled(&self, index: usize) -> bool {
        let Some(info) = self.infos.get(index) else {
            return false;
        };
        if info.id == "local" {
            return true;
        }
        !self.settings.disabled_plugins.contains(&info.id)
    }

    /// How many sources are on, as `len(a.libs)` in `app.go` counts them.
    pub(crate) fn enabled_source_count(&self) -> usize {
        (0..self.infos.len())
            .filter(|index| self.plugin_enabled(*index))
            .count()
    }

    /// Turns a plugin off or on, kept in the app and the player only while
    /// on, as `setPluginEnabled` in `app.go` does.
    pub(crate) fn set_plugin_enabled(&mut self, index: usize, on: bool, cx: &mut Context<Self>) {
        let Some(id) = self.infos.get(index).map(|info| info.id.clone()) else {
            return;
        };
        if id == "local" {
            return;
        }
        if self.plugin_enabled(index) == on {
            return;
        }
        if !on && self.enabled_source_count() <= 1 {
            return;
        }
        if on {
            self.settings.disabled_plugins.retain(|off| off != &id);
            self.settings.save();
            self.player.register(self.sources[index].clone());
        } else {
            self.settings.disabled_plugins.push(id.clone());
            self.settings.save();
            self.player.unregister(&id);
            if self.active == index {
                if let Some(next) = (0..self.infos.len())
                    .find(|other| *other != index && self.plugin_enabled(*other))
                {
                    self.set_source(next, cx);
                }
            }
        }
        // A plugin turned off asks for no headers with its covers either.
        crate::artwork::set_sources(&self.sources, &self.settings.disabled_plugins);
        cx.notify();
    }

    /// Takes whether Now Playing grows out of the player bar's cover, keeps
    /// it, as the grow-from-cover setting in `ui_settings.go` does.
    pub(crate) fn set_grow_from_cover(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.settings.grow_from_cover == on {
            return;
        }
        self.settings.grow_from_cover = on;
        self.settings.save();
        cx.notify();
    }

    pub(crate) fn set_hot_comments(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.settings.hot_comments == on {
            return;
        }
        self.settings.hot_comments = on;
        self.settings.save();
        cx.notify();
    }

    /// Whether `track` can be saved to a file of the listener's: a song its
    /// source streams for the app to play, rather than one already on disk or
    /// one that plays elsewhere, as `canDownload` in `download.go` asks.
    pub(crate) fn can_download(&self, track: &Track) -> bool {
        let index = self.source_index(track);
        !track.unavailable
            && self.sources.get(index).is_some_and(|source| source.can("stream"))
            && self.infos.get(index).is_some_and(|info| {
                info.id != "local" && info.playback == Playback::Stream
            })
    }

    /// Saves a copy of `track` where the listener picks, at the quality the
    /// settings say, from the cache if it is kept there; toasts say how it
    /// goes, as `download` in `download.go` does.
    pub(crate) fn download(&mut self, track: Track, cx: &mut Context<Self>) {
        if !self.can_download(&track) {
            return;
        }
        let index = self.source_index(&track);
        let Some(source) = self.sources.get(index).cloned() else {
            return;
        };
        let quality = self.settings.quality.level().to_string();
        let cache = self.player.cache();
        let lang = self.lang;
        let title = i18n::tr(lang, "Download").to_string();
        let track_name = track.name.clone();
        enum Step {
            Downloading,
            Done(Result<(), SourceError>),
            Cancelled,
        }
        let (tx, rx) = std::sync::mpsc::channel::<Step>();
        // The picker and the save both block, so they run off the UI thread.
        std::thread::Builder::new()
            .name("jiyin-save-song".into())
            .spawn(move || {
                let stream = match source.stream(&track.id, &quality) {
                    Ok(stream) => stream,
                    Err(error) => {
                        let _ = tx.send(Step::Done(Err(error)));
                        return;
                    }
                };
                let name = song_file_name(&track, &stream.kind, lang);
                let suggested = jiyin_platform::downloads_dir().join(name);
                let Some(path) = jiyin_platform::save_file(&title, &suggested, &title) else {
                    let _ = tx.send(Step::Cancelled);
                    return;
                };
                let _ = tx.send(Step::Downloading);
                let result =
                    jiyin_player::download_song(source.as_ref(), &track, &quality, &cache, &path);
                let _ = tx.send(Step::Done(result));
            })
            .ok();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            let outcome = this.update(cx, |view, cx| {
                let mut done = false;
                loop {
                    match rx.try_recv() {
                        Ok(Step::Downloading) => {
                            let message = view.t("Downloading…");
                            view.toast(message, cx);
                        }
                        Ok(Step::Cancelled) => done = true,
                        Ok(Step::Done(Ok(()))) => {
                            let message = i18n::downloaded(view.lang, &track_name);
                            view.toast(message, cx);
                            view.measure_cache(cx);
                            done = true;
                        }
                        Ok(Step::Done(Err(error))) => {
                            view.download_failed(index, error, cx);
                            done = true;
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => break,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            done = true;
                            break;
                        }
                    }
                }
                done
            });
            match outcome {
                Ok(true) | Err(_) => break,
                Ok(false) => {}
            }
        })
        .detach();
    }

    /// Says why a download failed: a sign-in the source wants, the settings
    /// it needs set up in, or the words for it, as `actionFailed` in
    /// `sources.go` does.
    fn download_failed(&mut self, index: usize, error: SourceError, cx: &mut Context<Self>) {
        self.action_failed(index, error, "Couldn't download this song", cx);
    }

    /// Finds how much the song cache takes, off the UI thread, for the
    /// settings to show.
    pub(crate) fn measure_cache(&mut self, cx: &mut Context<Self>) {
        let player = self.player.clone();
        cx.spawn(async move |this, cx| {
            let size = cx.background_spawn(async move { player.cache_size() }).await;
            let _ = this.update(cx, |view, cx| {
                view.cache_used = Some(size);
                cx.notify();
            });
        })
        .detach();
    }

    /// Takes the quality asked of sources, keeps it, and asks for it from the
    /// next song on, as the quality setting in `ui_settings.go` does.
    pub(crate) fn set_quality(&mut self, quality: Quality, cx: &mut Context<Self>) {
        if self.settings.quality == quality {
            return;
        }
        self.settings.quality = quality;
        self.settings.save();
        self.player.set_quality(quality.level());
        cx.notify();
    }

    /// The pane of lyrics the listener chose last, as `lyricsPaneChosen` in
    /// `ui_nowplaying.go` answers: the stage or the words.
    pub(crate) fn lyrics_pane_chosen(&self) -> now_playing::NowPane {
        if self.settings.lyrics_stage {
            now_playing::NowPane::Stage
        } else {
            now_playing::NowPane::Lyrics
        }
    }

    /// Shows pane `pane` in Now Playing, remembering lyrics or the stage,
    /// whichever was chosen, for the next song, as `choosePane` in
    /// `ui_nowplaying.go` does.
    pub(crate) fn choose_pane(&mut self, pane: now_playing::NowPane, cx: &mut Context<Self>) {
        let heavy_ready = self.settings.floating.heavy_stage
            && crate::style_pack::stage_available()
            && self.folia_stage.is_active()
            && self.folia_stage.host_shown();
        if pane == now_playing::NowPane::Stage
            && self.settings.floating.heavy_stage
            && crate::style_pack::stage_available()
            && !heavy_ready
        {
            // Heavy stage host is not painted yet: keep the pane the user was
            // looking at on screen and let sync_heavy_stage commit Stage only
            // once WebView2 has produced its first real frame.
            self.pending_heavy_stage = true;
            self.np_pointer_in = true;
            self.np_move_at = std::time::Instant::now();
            cx.notify();
            return;
        }
        self.pending_heavy_stage = false;
        if pane == now_playing::NowPane::Stage {
            self.np_move_at = std::time::Instant::now();
        }
        self.now_pane = pane;
        if matches!(
            pane,
            now_playing::NowPane::Lyrics | now_playing::NowPane::Stage
        ) {
            let stage = pane == now_playing::NowPane::Stage;
            if self.settings.lyrics_stage != stage {
                self.settings.lyrics_stage = stage;
                self.settings.save();
            }
        }
        cx.notify();
    }

    /// Takes how Now Playing shows the song playing, and keeps it, as the
    /// Now Playing Style setting in `ui_settings.go` does.
    pub(crate) fn set_player_style(&mut self, style: PlayerStyle, cx: &mut Context<Self>) {
        if self.settings.player_style == style {
            return;
        }
        self.settings.player_style = style;
        self.settings.save();
        cx.notify();
    }

    /// Takes whether songs' loudness is evened out, keeps it, and does it at
    /// once, as the normalize setting in `ui_settings.go` does.
    pub(crate) fn set_normalize(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.settings.normalize == on {
            return;
        }
        self.settings.normalize = on;
        self.settings.save();
        self.player.set_normalize(on);
        cx.notify();
    }

    /// Sets the volume and keeps where it was left for next run, as
    /// `settings.Volume` in `app.go` does.
    pub(crate) fn set_volume(&mut self, volume: f32, cx: &mut Context<Self>) {
        let volume = volume.clamp(0.0, 1.0);
        self.player.set_volume(volume);
        if (self.settings.volume - volume).abs() > 1e-4 {
            self.settings.volume = volume;
            self.settings.save();
        }
        cx.notify();
    }

    /// Final volume commit for a drag gesture: always persists once. Live drag
    /// previews write `settings.volume` in memory only, so the equality guard
    /// in `set_volume` would otherwise skip the save when the released value
    /// equals the last live preview (leaving the old volume on disk).
    pub(crate) fn set_volume_persist(&mut self, volume: f32, cx: &mut Context<Self>) {
        let volume = volume.clamp(0.0, 1.0);
        self.player.set_volume(volume);
        self.settings.volume = volume;
        self.settings.save();
        cx.notify();
    }

    /// A cover for a playlist that came without one, picked from the covers of
    /// the songs it holds. The pick is steady for a playlist (it comes from
    /// its id) so the picture doesn't change from one frame or visit to the
    /// next.
    pub(crate) fn playlist_cover_of(playlist: &Playlist) -> Option<String> {
        let mut hash: u64 = 1469598103934665603;
        for byte in playlist.id.bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(1099511628211);
        }
        let covers: Vec<&str> = playlist
            .tracks
            .iter()
            .filter_map(|track| track.album.image_url.as_deref())
            .filter(|url| !url.is_empty())
            .collect();
        if covers.is_empty() {
            return None;
        }
        Some(covers[(hash as usize) % covers.len()].to_string())
    }

    /// The cover for `playlist`: its own when it has one, than a song's it
    /// picked and remembered.
    pub(crate) fn playlist_cover(&self, playlist: &Playlist) -> Option<String> {
        if let Some(url) = playlist.image_url.as_deref().filter(|url| !url.is_empty()) {
            return Some(url.to_string());
        }
        let source = self.infos.get(self.active).map(|info| info.id.as_str()).unwrap_or("");
        if let Some(found) = self.playlist_covers.get(&format!("{source}:{}", playlist.id)) {
            return Some(found.clone());
        }
        Self::playlist_cover_of(playlist)
    }

    /// The cover for a home link card: its own when it has one, else a song
    /// cover picked from the page it opens.
    pub(crate) fn link_cover(&self, link: &Link) -> Option<String> {
        if let Some(url) = link.image_url.as_deref().filter(|url| !url.is_empty()) {
            return Some(url.to_string());
        }
        let source = self.infos.get(self.active).map(|info| info.id.as_str()).unwrap_or("");
        self.link_covers
            .get(&format!("{source}:{}", link.page))
            .cloned()
    }

    /// Finds a song's album cover inside a fetched page, for cards that have
    /// no cover of their own.
    fn cover_from_page(data: &PageData) -> Option<String> {
        match data {
            PageData::Playlist(page) => {
                Self::playlist_cover_of(page).or_else(|| page.image_url.clone().filter(|u| !u.is_empty()))
            }
            PageData::Browse(page) => {
                for section in &page.sections {
                    if let Some(cover) = Self::pick_track_cover(section) {
                        return Some(cover);
                    }
                    for playlist in &section.playlists {
                        if let Some(cover) = Self::playlist_cover_of(playlist) {
                            return Some(cover);
                        }
                    }
                }
                None
            }
            PageData::Liked(page) => Self::pick_covers(page.tracks.iter()),
            _ => None,
        }
    }

    fn pick_track_cover(section: &Section) -> Option<String> {
        Self::pick_covers(section.tracks.iter())
    }

    fn pick_covers<'a>(tracks: impl Iterator<Item = &'a Track>) -> Option<String> {
        tracks
            .filter_map(|track| track.album.image_url.clone())
            .find(|url| !url.is_empty())
    }

    /// Looks up a song cover for the cards on the page that have none: home's
    /// link cards, and playlists whose source gave neither a picture nor any
    /// songs. At most a handful are asked for per page, off the UI thread,
    /// and the results are kept so redraws do not ask again.
    fn prefetch_missing_covers(&mut self, cx: &mut Context<Self>) {
        let Some(PageData::Browse(browse)) = self.page.as_ref() else {
            return;
        };
        let browse = browse.clone();
        let Some(info) = self.infos.get(self.active) else {
            return;
        };
        let source_id = info.id.clone();
        let mut jobs: Vec<(String, Route, String)> = Vec::new();
        let mut playlists_to_pick: Vec<String> = Vec::new();
        for section in &browse.sections {
            for link in &section.links {
                if link.image_url.as_deref().is_some_and(|u| !u.is_empty()) {
                    continue;
                }
                let key = format!("{source_id}:{}", link.page);
                if self.link_covers.contains_key(&key)
                    || self.missing_covers.contains(&key)
                    || self.cover_prefetching.contains(&format!("link:{key}"))
                    || jobs.len() >= 12
                {
                    continue;
                }
                jobs.push((
                    format!("link:{key}"),
                    Route::Browse(link.page.clone()),
                    key,
                ));
            }
            for playlist in &section.playlists {
                if playlist.image_url.as_deref().is_some_and(|u| !u.is_empty()) {
                    continue;
                }
                let key = format!("{source_id}:{}", playlist.id);
                if self.playlist_covers.contains_key(&key)
                    || self.missing_covers.contains(&key)
                    || Self::playlist_cover_of(playlist).is_some()
                    || self.cover_prefetching.contains(&format!("pl:{key}"))
                    || jobs.len() >= 14
                {
                    continue;
                }
                jobs.push((
                    format!("pl:{key}"),
                    Route::Playlist(playlist.id.clone()),
                    key,
                ));
                playlists_to_pick.push(playlist.id.clone());
            }
        }
        let _ = playlists_to_pick;
        let Some(source) = self.sources.get(self.active).cloned() else {
            return;
        };
        for (job_id, route, store_key) in jobs {
            if !self.cover_prefetching.insert(job_id.clone()) {
                continue;
            }
            // A page kept on disk already knows a song cover; no network
            // needed for that one.
            let cache_key = PageKey::new(source_id.clone(), route.clone());
            let cached = self.page_cache.disk_get(&cache_key, Instant::now());
            if let Some(data) = cached {
                if let Some(cover) = Self::cover_from_page(&data) {
                    self.store_cover(&job_id, &store_key, cover);
                } else {
                    self.cover_prefetching.remove(&job_id);
                    self.missing_covers.insert(store_key.clone());
                }
                cx.notify();
                continue;
            }
            let job_for_task = job_id.clone();
            let store_for_task = store_key.clone();
            let source_for_task = source.clone();
            let source_id_task = source_id.clone();
            let cache_route = route.clone();
            cx.spawn(async move |this, cx| {
                let result = cx
                    .background_spawn(async move { load_page(source_for_task.as_ref(), &route) })
                    .await;
                this.update(cx, |view, cx| {
                    view.cover_prefetching.remove(&job_for_task);
                    if let Ok(data) = result {
                        if let Some(cover) = Self::cover_from_page(&data) {
                            view.store_cover(&job_for_task, &store_for_task, cover);
                            view.page_cache.insert(
                                PageKey::new(source_id_task.clone(), cache_route),
                                data,
                                Instant::now(),
                            );
                        } else {
                            view.cover_prefetching.remove(&job_for_task);
                            view.missing_covers.insert(store_for_task.clone());
                        }
                        // Another batch, if this page has more cards waiting.
                        view.prefetch_missing_covers(cx);
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    fn store_cover(&mut self, job_id: &str, store_key: &str, cover: String) {
        self.cover_prefetching.remove(job_id);
        if job_id.starts_with("link:") {
            self.link_covers.insert(store_key.to_string(), cover);
        } else {
            self.playlist_covers.insert(store_key.to_string(), cover);
        }
    }

    /// Remembers the cover picked for the playlist showing now, when it had
    /// none of its own, so its sidebar row shows the same picture.
    fn remember_playlist_cover(&mut self) {
        let Some(PageData::Playlist(page)) = &self.page else {
            return;
        };
        if page.image_url.as_deref().is_some_and(|url| !url.is_empty()) {
            return;
        }
        let Some(cover) = Self::playlist_cover_of(page) else {
            return;
        };
        let source = self.infos.get(self.active).map(|info| info.id.clone()).unwrap_or_default();
        self.playlist_covers.insert(format!("{source}:{}", page.id), cover.clone());
        for item in self.playlists.iter_mut() {
            if item.id == page.id && item.image_url.as_deref().map_or(true, |url| url.is_empty()) {
                item.image_url = Some(cover.clone());
            }
        }
    }

    /// Takes the percentage covers are asked for at, keeps it, and asks for
    /// the covers on screen at the new size.
    pub(crate) fn set_cover_scale(&mut self, percent: u32, cx: &mut Context<Self>) {
        let percent = crate::settings::clamp_cover_scale(percent);
        if self.settings.cover_scale == percent {
            return;
        }
        self.settings.cover_scale = percent;
        self.settings.save();
        // Drop the old resolution's decoded textures before the redraw asks
        // for the new, smaller ones, so memory falls instead of holding both.
        for path in crate::artwork::set_scale(percent) {
            gpui_kit::ImageSource::from(path.as_path()).remove_asset(cx);
        }
        cx.refresh_windows();
        cx.notify();
    }

    /// Turns fetching the next / previous song ahead into the cache on or
    /// off, as the playback settings ask.
    pub(crate) fn set_preload_next(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.settings.preload_next == on {
            return;
        }
        self.settings.preload_next = on;
        self.settings.save();
        self.player
            .set_preload(self.settings.preload_next, self.settings.preload_prev);
        cx.notify();
    }

    pub(crate) fn set_preload_prev(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.settings.preload_prev == on {
            return;
        }
        self.settings.preload_prev = on;
        self.settings.save();
        self.player
            .set_preload(self.settings.preload_next, self.settings.preload_prev);
        cx.notify();
    }

    /// Whether an unplayable song dings and skips to the next one.
    pub(crate) fn set_skip_unplayable(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.settings.skip_unplayable == on {
            return;
        }
        self.settings.skip_unplayable = on;
        self.settings.save();
        self.player.set_skip_unplayable(on);
        cx.notify();
    }

    /// Hands the smart transition setting to the player: whether it overlaps
    /// the next song in, for how long, and along which curve.
    fn apply_transition(&mut self, cx: &mut Context<Self>) {
        self.player.set_transition(
            self.settings.smart_transition,
            crate::settings::clamp_transition_seconds(self.settings.transition_seconds),
            &crate::settings::clamp_transition_curve(&self.settings.transition_curve),
        );
        cx.notify();
    }

    pub(crate) fn set_smart_transition(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.settings.smart_transition == on {
            return;
        }
        self.settings.smart_transition = on;
        self.settings.save();
        self.apply_transition(cx);
    }

    pub(crate) fn set_transition_seconds(&mut self, seconds: f32, cx: &mut Context<Self>) {
        let seconds = crate::settings::clamp_transition_seconds(seconds);
        if (self.settings.transition_seconds - seconds).abs() < 0.01 {
            return;
        }
        self.settings.transition_seconds = seconds;
        self.settings.save();
        self.apply_transition(cx);
    }

    pub(crate) fn set_transition_curve(&mut self, curve: &str, cx: &mut Context<Self>) {
        let curve = crate::settings::clamp_transition_curve(curve);
        if self.settings.transition_curve == curve {
            return;
        }
        self.settings.transition_curve = curve;
        self.settings.save();
        self.apply_transition(cx);
    }

    /// Turns every interface animation on or off. Off puts the whole GPUI
    /// app into reduced-motion mode (component springs, spinners and fades
    /// jump straight to their end) and doubles as the switch for the app's
    /// own self-drawn easing loops.
    pub(crate) fn set_animations(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.settings.animations == enabled {
            return;
        }
        self.settings.animations = enabled;
        self.settings.save();
        cx.set_reduce_motion(!enabled);
        cx.notify();
    }

    /// How many frames a second the app's self-drawn animations may paint.
    pub(crate) fn set_animation_fps(&mut self, fps: u32, cx: &mut Context<Self>) {
        let fps = crate::settings::clamp_animation_fps(fps);
        if self.settings.animation_fps == fps {
            return;
        }
        self.settings.animation_fps = fps;
        self.settings.save();
        cx.notify();
    }

    /// The easing curve shared by GPUI components and the self-drawn loops.
    pub(crate) fn set_animation_curve(&mut self, curve: &str, cx: &mut Context<Self>) {
        let curve = crate::settings::clamp_animation_curve(curve);
        if self.settings.animation_curve == curve {
            return;
        }
        self.settings.animation_curve = curve.clone();
        self.settings.save();
        Theme::update(cx, |theme| theme.motion.apply_curve(&curve));
        cx.notify();
    }

    /// The time between self-drawn animation frames, from the chosen rate.
    /// Reconciles the mounted heavy stage with the current settings and
    /// place in the app. Called every ticker pass and at the top of the stage
    /// render so toggling the switch reacts immediately.
    pub(crate) fn sync_heavy_stage(
        &mut self,
        snapshot: &jiyin_player::Snapshot,
        accent_hue: f32,
        cx: &mut Context<Self>,
    ) {
        // The old native "Folia approximation" stays permanently off. Heavy
        // stage is now the real Folia WebView2 component only; light stage is
        // the untouched native GPUI stage.
        self.stage_host.ensure(None, 30);
        if self.folia_stage.is_active() && !self.folia_stage.ensure_alive() {
            let msg = self.folia_stage.error().unwrap_or("Folia 舞台宿主已退出").to_string();
            self.folia_stage.stop();
            if self.settings.floating.heavy_stage {
                self.settings.floating.heavy_stage = false;
                self.settings.save();
            }
            self.toast = Some(msg);
            cx.notify();
        }
        jiyin_platform::set_stage_host_window(self.folia_stage.host_hwnd());
        if self.settings.floating.heavy_stage && !crate::style_pack::stage_available() {
            // Component was disabled, uninstalled or is incomplete: heavy
            // stage must never stay "on" while the light stage silently runs.
            self.settings.floating.heavy_stage = false;
            self.settings.save();
            cx.notify();
        }
        let heavy = self.settings.floating.heavy_stage && crate::style_pack::stage_available();
        if !heavy {
            self.pending_heavy_stage = false;
        }
        let wants_stage = self.now_pane == now_playing::NowPane::Stage || self.pending_heavy_stage;
        let visible_window = self.window_visible
            && !crate::folia_stage::window_minimized(self.main_hwnd);
        // Prewarm keeps the parked host alive (and starts it from the main
        // interface, before Now Playing is ever opened) when enabled.
        let allowed = visible_window
            && (self.now_playing || self.settings.floating.heavy_stage_prewarm);
        let visible = allowed && self.now_playing && wants_stage;
        // Deferred teardown: WebView2 is hidden only after an opaque GPUI
        // frame is already covering it. Previously stop() hid the host in the
        // same tick that switched panes, before the next opaque frame was
        // painted, showing a black/desktop gap while switching.
        if self.heavy_stop_pending {
            if heavy && visible {
                self.heavy_stop_pending = false;
                self.heavy_warm_since = None;
            } else if !self.main_transparent {
                self.heavy_stop_pending = false;
                self.heavy_warm_since = None;
                if self.folia_stage.is_active() || self.folia_stage.error().is_some() {
                    self.folia_stage.stop();
                    self.stage_view_rect = None;
                    cx.notify();
                }
                return;
            } else {
                cx.notify();
                return;
            }
        }
        if !heavy || !allowed {
            self.pending_heavy_stage = false;
            self.heavy_warm_since = None;
            if self.folia_stage.is_active() || self.folia_stage.error().is_some() {
                if self.main_transparent {
                    self.heavy_stop_pending = true;
                    cx.notify();
                } else {
                    self.folia_stage.stop();
                    self.stage_view_rect = None;
                    cx.notify();
                }
            }
            return;
        }
        if !visible {
            // Proactive prewarm: while heavy stage is selected but the user
            // is still reading Lyrics/another pane, start WebView2 now and
            // let Folia load/paint its real stage parked behind the opaque
            // window (rAF paused). Clicking Stage then reveals an already
            // composited frame immediately instead of booting WebView2.
            if !self.folia_stage.is_active() {
                let fps = self.settings.floating.heavy_stage_fps;
                let scale = self.settings.floating.heavy_stage_render_scale;
                let aa = self.settings.floating.heavy_stage_antialias.clone();
                if let Err(err) = self.folia_stage.start(self.main_hwnd, fps, scale, &aa) {
                    eprintln!("folia stage: {err}");
                    self.toast = Some(err);
                    self.settings.floating.heavy_stage = false;
                    self.pending_heavy_stage = false;
                    self.settings.save();
                    cx.notify();
                    return;
                }
                self.park_heavy_rect();
                cx.notify();
            }
            // Heavy stage stays enabled but the listener is on Lyrics/another
            // pane. Keep the painted host parked directly behind the opaque
            // main window for a long grace (its window stays visible with rAF
            // paused, zero GPU/CPU animation work) so returning to Stage is
            // instant and never re-boots or flashes the white default surface.
            if self.folia_stage.is_active() {
                // Feed the prewarm host its real config/telemetry so Folia
                // renders the actual stage beneath the opaque window.
                let zh = self.lang == crate::settings::Language::Chinese;
                let key = crate::folia_stage::config_key(snapshot, &self.settings, accent_hue, zh);
                let cfg = if self.folia_stage.config_changed(&key) {
                    let bg = self.settings.floating.heavy_stage_bg_custom.trim().to_string();
                    self.folia_stage.set_custom_bg(if bg.is_empty() { None } else { Some(std::path::PathBuf::from(bg)) });
                    let bg_url = self.folia_stage.custom_bg_url();
                    let snap = snapshot.clone();
                    let settings = self.settings.clone();
                    Some(self.folia_stage.config_for(key, || crate::folia_stage::build_config(&snap, &settings, accent_hue, zh, bg_url.as_deref())))
                } else {
                    None
                };
                let style_mods_changed = if cfg.is_some() {
                    self.folia_stage
                        .set_style_mods(&self.settings.floating.heavy_stage_lyrics_style)
                } else {
                    false
                };
                let levels = self.player.levels();
                let (clock, audio, hud) = crate::folia_stage::build_telemetry(snapshot, &self.settings, zh, levels);
                self.folia_stage.publish(cfg, clock, audio, hud);
                if style_mods_changed {
                    self.folia_stage.reload_page();
                }
                if self.heavy_warm_since.is_none() {
                    self.heavy_warm_since = Some(std::time::Instant::now());
                }
                if self.heavy_warm_since.is_some_and(|t| t.elapsed() >= Duration::from_secs(300)) {
                    self.heavy_warm_since = None;
                    self.folia_stage.stop();
                    self.stage_view_rect = None;
                    cx.notify();
                } else {
                    if self.main_transparent {
                        // Render will paint the opaque page over the still
                        // visible parked host on this pass.
                        cx.notify();
                    }
                    self.park_heavy_rect();
                }
            }
            return;
        }
        self.heavy_warm_since = None;
        if !self.folia_stage.is_active() {
            self.heavy_host_revealed = false;
            self.heavy_veil_since = None;
            let fps = self.settings.floating.heavy_stage_fps;
            let scale = self.settings.floating.heavy_stage_render_scale;
            let aa = self.settings.floating.heavy_stage_antialias.clone();
            if let Err(err) = self.folia_stage.start(self.main_hwnd, fps, scale, &aa) {
                eprintln!("folia stage: {err}");
                self.toast = Some(err);
                // Fall back to the light stage instead of respawning the host
                // every frame when the component cannot start.
                self.settings.floating.heavy_stage = false;
                self.pending_heavy_stage = false;
                self.settings.save();
                cx.notify();
                return;
            }
            self.stage_view_rect = None;
            self.push_heavy_rect();
            cx.notify();
        }
        self.folia_stage.sync_quality(
            self.settings.floating.heavy_stage_fps,
            self.settings.floating.heavy_stage_render_scale,
            &self.settings.floating.heavy_stage_antialias,
        );
        // Apply HUD changes/actions before building this frame's payload.
        let patches = self.folia_stage.take_patches();
        let actions = self.folia_stage.take_actions();
        let mut dirty = false;
        let mut leave = false;
        for p in patches {
            let f = &mut self.settings.floating;
            if let Some(m) = p.mode {
                if matches!(m.as_str(), "cadenza"|"cappella"|"claddagh"|"classic"|"diorama"|"nebbia"|"fume"|"hanabi"|"lumiere"|"machi"|"metaphor"|"monet"|"partita"|"pendolo"|"sonnet"|"still"|"tempera"|"tilt"|"tune") || m.starts_with("mod:") {
                    f.heavy_stage_lyrics_style = m;
                }
            }
            if let Some(b) = p.background {
                if matches!(b.as_str(), "common"|"latent"|"monet"|"nomand"|"sora"|"url") {
                    f.heavy_stage_style = b;
                }
            }
            if let Some(v) = p.scale { f.heavy_stage_scale = v.clamp(0.6, 1.8); }
            if let Some(a) = p.animation {
                if matches!(a.as_str(), "calm" | "normal" | "chaotic") {
                    f.heavy_stage_animation = a;
                }
            }
            if let Some(v) = p.translation { f.heavy_stage_translation = v; }
            if let Some(v) = p.font { f.heavy_stage_font = v; }
            dirty = true;
        }
        for a in actions {
            match a {
                crate::folia_stage::FoliaAction::Leave => {
                    self.settings.floating.heavy_stage = false;
                    leave = true;
                    dirty = true;
                }
                crate::folia_stage::FoliaAction::TogglePlay => self.player.toggle_play(),
                crate::folia_stage::FoliaAction::Next => self.player.next(),
                crate::folia_stage::FoliaAction::Prev => self.player.prev(),
            }
        }
        if dirty {
            self.settings.save();
            if leave { cx.notify(); }
        }
        let levels = self.player.levels();
        let zh = self.lang == crate::settings::Language::Chinese;
        let key = crate::folia_stage::config_key(snapshot, &self.settings, accent_hue, zh);
        let cfg = if self.folia_stage.config_changed(&key) {
            let bg = self.settings.floating.heavy_stage_bg_custom.trim().to_string();
            self.folia_stage.set_custom_bg(if bg.is_empty() { None } else { Some(std::path::PathBuf::from(bg)) });
            let bg_url = self.folia_stage.custom_bg_url();
            let snap = snapshot.clone();
            let settings = self.settings.clone();
            Some(self.folia_stage.config_for(key, || crate::folia_stage::build_config(&snap, &settings, accent_hue, zh, bg_url.as_deref())))
        } else {
            None
        };
        let style_mods_changed = if cfg.is_some() {
            self.folia_stage
                .set_style_mods(&self.settings.floating.heavy_stage_lyrics_style)
        } else {
            false
        };
        let (clock, audio, hud) = crate::folia_stage::build_telemetry(snapshot, &self.settings, zh, levels);
        self.folia_stage.publish(cfg, clock, audio, hud);
        if style_mods_changed {
            self.folia_stage.reload_page();
        }
        self.push_heavy_rect();
        // The host is visible behind our still-opaque window and has painted
        // its first real frame: commit the pending Stage tab now. The next
        // render makes the main window transparent over the already-painted
        // Folia canvas, so the user sees one direct switch instead of a dark
        // placeholder or loading hint flash.
        if self.pending_heavy_stage && self.folia_stage.host_shown() {
            self.pending_heavy_stage = false;
            self.now_pane = now_playing::NowPane::Stage;
            self.settings.lyrics_stage = true;
            self.settings.save();
            self.np_move_at = std::time::Instant::now();
            cx.notify();
        }
    }

    /// Commits the inline numeric edit from the stage tune panel (Enter or blur).
    pub(crate) fn commit_heavy_tune_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let had_num = self.heavy_tune_key.take().is_some();
        let had_text = self.heavy_tune_text_key.take().is_some();
        if !had_num && !had_text {
            return;
        }
        let raw = self.heavy_tune_input.read(cx).value().to_string();
        if had_text {
            let v = raw.trim().to_string();
            if let Some(setter) = self.heavy_tune_text_set.take() {
                if !v.is_empty() {
                    setter(&mut self.settings.floating, &v);
                    self.settings.save();
                    self.push_heavy_rect();
                }
            }
        } else if let Ok(v) = raw.trim().parse::<f32>() {
            if v.is_finite() {
                if let Some(setter) = self.heavy_tune_set.take() {
                    setter(&mut self.settings.floating, v);
                    self.settings.save();
                    self.push_heavy_rect();
                }
            }
        }
        self.heavy_tune_set = None;
        self.heavy_tune_text_set = None;
        window.blur(cx);
        cx.notify();
    }
    /// Pushes the measured stage viewport to the host. While the Now Playing
    /// layer is opening or being pulled the host is hidden (zero rect) instead
    /// of being killed, so it follows the settled layout instantly.
    pub(crate) fn push_heavy_rect(&mut self) {
        if !self.folia_stage.is_active() {
            return;
        }
        // The WebView sits behind the main window and fills its whole client
        // area, so the original top bar / tabs / transport stay native GPUI
        // drawn above the Folia background, with no inner viewport cut-out.
        let ready = self.settings.floating.heavy_stage
            && self.window_visible
            && self.now_playing
            && (self.now_pane == now_playing::NowPane::Stage || self.pending_heavy_stage)
            && self.now_t >= 0.995
            && self.now_pull.abs() < 0.5
            && !self.now_held;
        let rect = if ready {
            self.stage_view_rect
                .filter(|(_, _, w, h)| *w > 2.0 && *h > 2.0)
        } else {
            // Heavy stage is still mounted but Now Playing is showing another
            // pane (Lyrics, etc.) or its entrance animation. Keep the warm
            // host visible behind the opaque main window and paused instead
            // of hiding it: hiding + re-showing WebView2 flashes its default
            // white surface for ~100-200 ms and was the remaining stage-switch
            // blink. `sync_heavy_stage`/`stop` still hide it when heavy is
            // turned off or torn down.
            if self.settings.floating.heavy_stage
                && self.folia_stage.is_active()
                && self.window_visible
                && self.now_playing
            {
                self.park_heavy_rect();
            }
            return;
        };
        self.folia_stage.set_rect(rect, self.window_scale);
    }

    /// Keeps the warm Folia host parked at the full stage viewport while the
    /// main window is opaque on another pane. The host window remains visible
    /// behind main (no state change on return) but its animation is frozen.
    pub(crate) fn park_heavy_rect(&mut self) {
        if !self.folia_stage.is_active() {
            return;
        }
        let rect = self.stage_view_rect.filter(|(_, _, w, h)| *w > 2.0 && *h > 2.0);
        if self.now_playing {
            if let Some(rect) = rect {
                self.folia_stage.set_warm_rect(Some(rect), self.window_scale);
            } else {
                self.folia_stage.set_warm_full(self.window_scale);
            }
        } else {
            // Main-interface prewarm: no Now Playing viewport yet; fill the
            // whole client behind the opaque window so the first song click
            // into Stage shows an already-painted Folia frame.
            self.folia_stage.set_warm_full(self.window_scale);
        }
    }

    /// True when the host has confirmed it is visible at the full-window rect
    /// and the main window can safely turn transparent behind its chrome.
    pub(crate) fn folia_full_visible(&self) -> bool {
        self.settings.floating.heavy_stage
            && crate::style_pack::stage_available()
            && self.folia_stage_active()
            && self.folia_stage.host_shown()
            && self.window_visible
            && !crate::folia_stage::window_minimized(self.main_hwnd)
            && self.now_playing
            && self.now_pane == now_playing::NowPane::Stage
            && self.now_t >= 0.995
            && self.now_pull.abs() < 0.5
            && !self.now_held
    }

    /// True while the real Folia WebView2 stage owns the stage viewport.
    pub(crate) fn folia_stage_active(&self) -> bool {
        self.folia_stage.is_active()
    }

    /// Layer-masked view of the mounted heavy-stage frame. The floating
    /// overlay asks for LYRICS + ORNAMENT, so it never receives the heavy
    /// background orbs.
    pub(crate) fn stage_frame(
        &self,
        layers: crate::stage_effects::StageLayers,
    ) -> Option<crate::stage_effects::StageFrame> {
        self.stage_host.frame_for(layers)
    }
    fn frame_interval(&self) -> Duration {
        let fps = crate::settings::clamp_animation_fps(self.settings.animation_fps);
        Duration::from_millis((1000 / fps.max(8)) as u64)
    }

    /// Seconds between two self-drawn frames, for spring integration.
    fn frame_secs(&self) -> f32 {
        let fps = crate::settings::clamp_animation_fps(self.settings.animation_fps);
        1.0 / fps.max(8) as f32
    }

    /// Switches the song cache between capacity-only, most-played-only and
    /// both. The mode itself is not stored: it is read back from the two
    /// limits (a huge byte budget means the count is the only cap).
    pub(crate) fn set_cache_mode(&mut self, mode: &str, cx: &mut Context<Self>) {
        let cache = self.settings.cache_mb;
        let play = self.settings.play_cache_limit;
        let normal_cache = if cache > 0 && cache < crate::settings::CACHE_UNLIMITED_MB {
            cache
        } else {
            2048
        };
        let (want_cache, want_play) = match mode {
            "capacity" => (normal_cache, 0),
            "played" => (
                crate::settings::CACHE_UNLIMITED_MB,
                if play > 0 { play } else { 30 },
            ),
            _ => (normal_cache, if play > 0 { play } else { 30 }),
        };
        if want_cache != cache {
            self.set_cache_limit(want_cache, cx);
        }
        if want_play != play {
            self.set_play_cache_limit(want_play, cx);
        }
    }

    /// Turns the most-played song cap on or off / changes how many songs it
    /// keeps, pruning the song cache to match right away.
    pub(crate) fn set_play_cache_limit(&mut self, songs: u32, cx: &mut Context<Self>) {
        if self.settings.play_cache_limit == songs {
            return;
        }
        self.settings.play_cache_limit = songs;
        self.settings.save();
        let player = self.player.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let size = cx
                .background_spawn(async move {
                    player.set_play_limit(songs as u64);
                    player.cache_size()
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.cache_used = Some(size);
                cx.notify();
            });
        })
        .detach();
    }

    /// Takes where GitHub downloads go, keeps it, and uses it from the next
    /// download on.
    pub(crate) fn set_github_mirror(&mut self, mode: String, cx: &mut Context<Self>) {
        let mode = mode.trim().to_string();
        if self.settings.github_mirror == mode {
            return;
        }
        self.settings.github_mirror = mode.clone();
        self.settings.save();
        jiyin_plugin::set_github_mirror(mode);
        cx.notify();
    }

    /// Picks one of the installed fonts for `which`: "ui", "lyrics" or
    /// "stage". An empty name goes back to the system UI font.
    pub(crate) fn set_font_family(&mut self, which: &str, family: String, cx: &mut Context<Self>) {
        let family = family.trim().to_string();
        let slot = match which {
            "lyrics" => &mut self.settings.lyrics_font,
            "stage" => &mut self.settings.stage_font,
            _ => &mut self.settings.ui_font,
        };
        if *slot == family {
            return;
        }
        *slot = family;
        self.settings.save();
        crate::fonts::apply(&self.settings, cx);
        cx.notify();
    }

    /// Sets how heavy the text is in `which`: the app, the lyrics or the
    /// stage, from 100 to 900.
    pub(crate) fn set_font_weight(&mut self, which: &str, weight: u16, cx: &mut Context<Self>) {
        let weight = crate::settings::clamp_font_weight(weight);
        let slot = match which {
            "lyrics" => &mut self.settings.lyrics_font_weight,
            "stage" => &mut self.settings.stage_font_weight,
            _ => &mut self.settings.ui_font_weight,
        };
        if *slot == weight {
            return;
        }
        *slot = weight;
        self.settings.save();
        crate::fonts::apply(&self.settings, cx);
        cx.notify();
    }

    /// Gives the song cache the limit the settings say, and measures what it
    /// takes, as `applyCacheLimit` in `cache.go` does.
    pub(crate) fn set_cache_limit(&mut self, megabytes: u64, cx: &mut Context<Self>) {
        if self.settings.cache_mb == megabytes {
            return;
        }
        self.settings.cache_mb = megabytes;
        self.settings.save();
        let player = self.player.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let size = cx
                .background_spawn(async move {
                    player.set_cache_limit(megabytes);
                    player.cache_size()
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.cache_used = Some(size);
                cx.notify();
            });
        })
        .detach();
    }

    /// Drops every song the cache kept, as `clearCache` in `cache.go` does.
    pub(crate) fn clear_cache(&mut self, cx: &mut Context<Self>) {
        self.cache_used = Some(0);
        let player = self.player.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let size = cx
                .background_spawn(async move {
                    player.clear_cache();
                    player.cache_size()
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.cache_used = Some(size);
                cx.notify();
            });
        })
        .detach();
    }

    /// The count the comments' tab shows, as `commentCount` in
    /// `ui_comments.go` answers.
    pub(crate) fn comment_tab_count(&mut self) -> i64 {
        let shown = if self.comments.loaded {
            self.comments.total
        } else if !self.comments.err.is_empty() {
            0
        } else {
            self.comments.shown_total
        };
        self.comments.shown_total = shown;
        shown
    }

    /// Likes a comment, or unlikes it, at once in the app and then with the
    /// source, which may refuse: it goes back then, as `toggleCommentLike` in
    /// `ui_comments.go` does.
    pub(crate) fn toggle_comment_like(&mut self, id: String, cx: &mut Context<Self>) {
        let index = self.comments.source;
        let Some(source) = self.sources.get(index).cloned() else {
            return;
        };
        if !source.can("likeComment") {
            return;
        }
        if self.source_signed_out(index) {
            self.prompt_sign_in(index, cx);
            return;
        }
        let Some(comment) = self.comments.list.iter().find(|comment| comment.id == id) else {
            return;
        };
        let like = !comment.liked;
        let track_key = self.comments.track.clone();
        let track_id = self.comments.id.clone();
        let set_liked = |view: &mut Self, like: bool| {
            if let Some(comment) = view.comments.list.iter_mut().find(|c| c.id == id) {
                comment.liked = like;
                comment.likes = (comment.likes + if like { 1 } else { -1 }).max(0);
            }
        };
        set_liked(self, like);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let sent_id = id.clone();
            let result = cx
                .background_spawn(async move { source.like_comment(&track_id, &sent_id, like) })
                .await;
            this.update(cx, |view, cx| {
                if let Err(error) = result {
                    if view.comments.track == track_key {
                        if let Some(comment) = view.comments.list.iter_mut().find(|c| c.id == id) {
                            comment.liked = !like;
                            comment.likes = (comment.likes + if like { -1 } else { 1 }).max(0);
                        }
                        view.action_failed(index, error, "That didn't work. Try again later.", cx);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Posts what the listener wrote, showing it first of the comments once
    /// the source took it, as `postComment` in `ui_comments.go` does.
    pub(crate) fn post_comment(&mut self, cx: &mut Context<Self>) {
        let text = self.comment_draft.read(cx).value().trim().to_string();
        if text.is_empty() || self.comments.posting {
            return;
        }
        let index = self.comments.source;
        let Some(source) = self.sources.get(index).cloned() else {
            return;
        };
        if !source.can("postComment") {
            let message = self.t("This plugin can't post comments");
            self.toast(message, cx);
            return;
        }
        if self.source_signed_out(index) {
            self.prompt_sign_in(index, cx);
            return;
        }
        let track_key = self.comments.track.clone();
        let track_id = self.comments.id.clone();
        self.comments.posting = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let sent_id = track_id.clone();
            let result = cx
                .background_spawn(async move { source.post_comment(&sent_id, &text) })
                .await;
            this.update_in(cx, |view, window, cx| {
                if view.comments.track != track_key {
                    return;
                }
                view.comments.posting = false;
                match result {
                    Ok(comment) => {
                        let draft = view.comment_draft.clone();
                        draft.update(cx, |state, cx| state.set_value("", window, cx));
                        // A comment with nothing in it is one the source did
                        // not say back; the list only shows what it said.
                        if !comment.id.is_empty() {
                            view.comments.list.insert(0, comment);
                            view.comments.total += 1;
                        }
                        cx.notify();
                    }
                    Err(error) => {
                        eprintln!("post comment: {}", error.reason_text());
                        view.action_failed(
                            index,
                            error,
                            "Couldn't post your comment. Try again later.",
                            cx,
                        );
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Moves Now Playing toward open or closed, and the pull back to rest,
    /// every sixteenth of a second until it settles, as `npSpring` in
    /// `ui_nowplaying.go` does over a third of a second.
    pub(crate) fn start_now_animation(&mut self, cx: &mut Context<Self>) {
        self.now_anim_gen += 1;
        let generation = self.now_anim_gen;
        let target = if self.now_playing { 1.0 } else { 0.0 };
        if cx.reduce_motion() {
            self.now_t = target;
            self.now_pull = 0.0;
            cx.notify();
            return;
        }
        let frame = self.frame_interval();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(frame).await;
            let keep = this
                .update(cx, |view, cx| {
                    if view.now_anim_gen != generation {
                        return false;
                    }
                    let target = if view.now_playing { 1.0 } else { 0.0 };
                    if cx.reduce_motion() {
                        view.now_t = target;
                        view.now_pull = 0.0;
                        cx.notify();
                        return false;
                    }
                    let step = view.frame_interval().as_secs_f32() / 0.34;
                    if view.now_t < target {
                        view.now_t = (view.now_t + step).min(target);
                    } else if view.now_t > target {
                        view.now_t = (view.now_t - step).max(target);
                    }
                    if !view.now_held {
                        view.now_pull += (0.0 - view.now_pull) * 0.18;
                        if view.now_pull.abs() < 0.5 {
                            view.now_pull = 0.0;
                        }
                    }
                    let moving =
                        (view.now_t - target).abs() > 0.0001 || view.now_pull != 0.0;
                    if !moving {
                        view.now_t = target;
                    }
                    cx.notify();
                    moving
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
    }

    /// Likes or unlikes the song playing from the keyboard, saying in a toast
    /// which it did, as `likeCurrent` in `ui_like.go` does.
    pub fn like_current(&mut self, cx: &mut Context<Self>) {
        let Some(track) = self.player.snapshot().track else {
            return;
        };
        if !self.can_like(&track) {
            return;
        }
        self.toggle_like(&track, cx);
        let message = if self.is_liked(&track) {
            self.t("Added to Liked Songs")
        } else {
            self.t("Removed from Liked Songs")
        };
        self.toast(message, cx);
    }

    /// What the keyboard does over the app, as MyGo's menu accelerators and
    /// shortcuts do: Space plays and pauses, Escape leaves Now Playing, and
    /// with Cmd or Ctrl, D likes the song playing, L opens or closes Now
    /// Playing with its numbers choosing a pane, F searches, N makes a
    /// playlist, Left and Right change what plays, [ and ] go back and
    /// forward, and , opens the settings. Answers whether it was taken.
    fn handle_shortcut(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        if self.sign_in.is_some() && key == "escape" {
            // The dialog's own handler puts it away.
            return false;
        }
        let typing = self.is_typing(window, cx);
        if mods.secondary(cx) && !mods.alt {
            match key {
                "f" => {
                    self.now_playing = false;
                    let handle = self.search.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                    cx.notify();
                    true
                }
                "," => {
                    self.open_settings(cx);
                    true
                }
                _ if typing => false,
                "[" => {
                    self.back(cx);
                    true
                }
                "]" => {
                    self.go_forward(cx);
                    true
                }
                "d" => {
                    self.like_current(cx);
                    true
                }
                "l" => {
                    let has_track = self.player.snapshot().track.is_some();
                    if self.now_playing {
                        self.now_playing = false;
                    } else if has_track {
                        self.show_now_playing();
                    }
                    cx.notify();
                    true
                }
                "n" => {
                    self.now_playing = false;
                    self.open_new_playlist(None, cx);
                    if self.naming.is_some() {
                        let input = self.naming_input.clone();
                        focus_naming_input(&input, "", window, cx);
                    }
                    true
                }
                "left" => {
                    self.player.prev();
                    true
                }
                "right" => {
                    self.player.next();
                    true
                }
                "1" | "2" | "3" | "4" | "5" if self.now_playing => {
                    let number = key.parse::<usize>().unwrap_or(0);
                    let snapshot = self.player.snapshot();
                    let episode = snapshot.track.as_ref().is_some_and(|track| {
                        track
                            .show_id
                            .as_deref()
                            .is_some_and(|show| !show.is_empty())
                    });
                    let comments = snapshot
                        .track
                        .as_ref()
                        .is_some_and(|track| self.track_can(track, "comments"));
                    let panes = now_playing::panes(episode, comments);
                    if let Some((pane, _)) = panes.get(number.saturating_sub(1)) {
                        self.choose_pane(*pane, cx);
                        return true;
                    }
                    false
                }
                _ => false,
            }
        } else if !mods.control && !mods.platform && !mods.alt {
            match key {
                // The browser keys of keyboards that have them, as MyGo's
                // `KeyBack` and `KeyForward` take them.
                "browserback" | "browser-back" | "go-back" => {
                    self.back(cx);
                    true
                }
                "browserforward" | "browser-forward" | "go-forward" => {
                    self.go_forward(cx);
                    true
                }
                "space" if !typing => {
                    self.player.toggle_play();
                    true
                }
                "escape"
                    if self.account_open
                        && !typing
                        && self.naming.is_none()
                        && self.deleting.is_none() =>
                {
                    self.account_open = false;
                    cx.notify();
                    true
                }
                "escape"
                    if self.now_playing
                        && !typing
                        && self.naming.is_none()
                        && self.deleting.is_none() =>
                {
                    self.now_playing = false;
                    cx.notify();
                    true
                }
                _ => false,
            }
        } else {
            false
        }
    }

    /// Likes the song, or unlikes it, at once in the app and then with its
    /// source, which may refuse: the heart goes back then, as `toggleLike` in
    /// `ui_like.go` does.
    pub(crate) fn toggle_like(&mut self, track: &Track, cx: &mut Context<Self>) {
        if !self.can_like(track) {
            return;
        }
        let index = self.source_index(track);
        let source = self.sources[index].clone();
        let id = track.id.clone();
        if id.is_empty() {
            return;
        }
        let episode = track.show_id.as_deref().is_some_and(|show| !show.is_empty());
        let like = !self.is_liked(track);
        let liked_track = track.clone();
        self.liked[index].insert(id.clone(), like);
        self.like_asked[index].insert(id.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let sent = id.clone();
            let result = cx
                .background_spawn(async move {
                    if episode {
                        source.like_episode(&sent, like)
                    } else {
                        source.like(&sent, like)
                    }
                })
                .await;
            this.update(cx, |view, cx| {
                if let Err(error) = result {
                    // The heart goes back where it was.
                    if let Some(liked) = view.liked.get_mut(index) {
                        if like {
                            liked.remove(&id);
                        } else {
                            liked.insert(id.clone(), true);
                        }
                    }
                    eprintln!(
                        "could not {} {}: {}",
                        if like { "like" } else { "unlike" },
                        id,
                        error.reason_text()
                    );
                    view.action_failed(index, error, "That didn't work. Try again later.", cx);
                } else if let Some(PageData::Liked(page)) = &mut view.page {
                    // As `likedChanged` in `ui_like.go` shows it: the song
                    // liked goes to the top, the one unliked leaves.
                    page.tracks.retain(|song| song.id != id);
                    if like {
                        page.tracks.insert(0, liked_track);
                    }
                    view.remember_page();
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Saves the album its page shows, or lets it go, at once in the app and
    /// then with its source, going back if it refuses, as `toggleAlbumSaved`
    /// in `ui_album.go` does.
    pub(crate) fn toggle_album_saved(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.sources.get(self.active).cloned() else {
            return;
        };
        if !source.can("saveAlbum") {
            return;
        }
        let Some(PageData::Album(page)) = &mut self.page else {
            return;
        };
        if page.album.id.is_empty() {
            return;
        }
        let index = self.active;
        let id = page.album.id.clone();
        let saved = !page.album.saved;
        page.album.saved = saved;
        self.remember_page();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let sent = id.clone();
            let result = cx
                .background_spawn(async move { source.save_album(&sent, saved) })
                .await;
            this.update(cx, |view, cx| {
                if let Err(error) = result {
                    if let Some(PageData::Album(page)) = &mut view.page {
                        if page.album.id == id {
                            page.album.saved = !saved;
                        }
                    }
                    view.remember_page();
                    view.action_failed(index, error, "That didn't work. Try again later.", cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Follows the artist its page shows, or unfollows them, at once in the
    /// app and then with its source, going back if it refuses, as
    /// `toggleFollow` in `ui_artist.go` does.
    pub(crate) fn toggle_follow(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.sources.get(self.active).cloned() else {
            return;
        };
        if !source.can("followArtist") {
            return;
        }
        let Some(PageData::Artist(page)) = &mut self.page else {
            return;
        };
        if page.artist.id.is_empty() {
            return;
        }
        let index = self.active;
        let id = page.artist.id.clone();
        let following = !page.artist.following;
        page.artist.following = following;
        self.remember_page();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let sent = id.clone();
            let result = cx
                .background_spawn(async move { source.follow_artist(&sent, following) })
                .await;
            this.update(cx, |view, cx| {
                match result {
                    Ok(()) => {
                        let message = if following {
                            view.t("Following")
                        } else {
                            view.t("Unfollowed")
                        };
                        view.toast(message, cx);
                    }
                    Err(error) => {
                        if let Some(PageData::Artist(page)) = &mut view.page {
                            if page.artist.id == id {
                                page.artist.following = !following;
                            }
                        }
                        view.remember_page();
                        view.action_failed(index, error, "That didn't work. Try again later.", cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Whether the listener may save the playlist `playlist`: anyone's but
    /// their own, with a source that keeps saved playlists, as `savable` in
    /// `ui_playlistedit.go` answers.
    pub(crate) fn savable(&self, playlist: &Playlist) -> bool {
        self.sources
            .get(self.active)
            .is_some_and(|source| source.can("savePlaylist"))
            && !playlist.mine
            && !self
                .playlists
                .iter()
                .any(|list| list.mine && list.id == playlist.id)
    }

    /// Whether the listener saved `playlist`, as its page or the sidebar says,
    /// as `isSaved` in `ui_playlistedit.go` answers.
    pub(crate) fn is_saved(&self, playlist: &Playlist) -> bool {
        playlist.saved
            || self
                .playlists
                .iter()
                .any(|list| !list.mine && list.id == playlist.id)
    }

    /// Saves the playlist `playlist` for the listener, or unsaves it: at once
    /// in the app, on its page and in the sidebar, and then with the source,
    /// going back if it refuses, as `toggleSaved` in `ui_playlistedit.go` does.
    pub(crate) fn toggle_saved(&mut self, playlist: Playlist, cx: &mut Context<Self>) {
        let Some(source) = self.sources.get(self.active).cloned() else {
            return;
        };
        if !self.savable(&playlist) {
            return;
        }
        let index = self.active;
        let id = playlist.id.clone();
        if !self.saving_playlists.insert(id.clone()) {
            return;
        }
        let save = !self.is_saved(&playlist);
        if let Some(PageData::Playlist(page)) = &mut self.page {
            if page.id == id {
                page.saved = save;
                self.remember_page();
            }
        }
        // Where it was among the playlists others made, to put it back there.
        let was = self
            .playlists
            .iter()
            .position(|list| list.id == id && !list.mine);
        self.playlists
            .retain(|list| !(list.id == id && !list.mine));
        if save {
            let mut made = playlist.clone();
            made.mine = false;
            made.saved = true;
            // As `setSaved` leaves it: on the app alone until asked for, with
            // no songs of its own, first among the playlists saved.
            made.tracks.clear();
            let at = self
                .playlists
                .iter()
                .position(|list| !list.mine)
                .unwrap_or(self.playlists.len());
            self.playlists.insert(at, made);
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let sent = id.clone();
            let result = cx
                .background_spawn(async move { source.save_playlist(&sent, save) })
                .await;
            this.update(cx, |view, cx| {
                view.saving_playlists.remove(&id);
                match result {
                    Ok(()) => {
                        let message = if save {
                            view.t("Saved")
                        } else {
                            view.t("Removed from Saved")
                        };
                        view.toast(message, cx);
                    }
                    Err(error) => {
                        if let Some(PageData::Playlist(page)) = &mut view.page {
                            if page.id == id {
                                page.saved = !save;
                                view.remember_page();
                            }
                        }
                        if save {
                            view.playlists
                                .retain(|list| !(list.id == id && !list.mine));
                        } else if let Some(at) = was {
                            let mut back = playlist.clone();
                            back.mine = false;
                            back.saved = true;
                            back.tracks.clear();
                            let at = at.min(view.playlists.len());
                            view.playlists.insert(at, back);
                        }
                        view.action_failed(index, error, "That didn't work. Try again later.", cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Whether the listener can edit the playlist `pid`: one of their own
    /// that the source doesn't keep itself, as `editable` in `ui_playlistedit.go`
    /// answers.
    pub(crate) fn editable(&self, pid: &str) -> bool {
        self.playlists
            .iter()
            .any(|playlist| playlist.id == pid && playlist.mine && !playlist.fixed)
    }

    /// Puts the song in the listener's playlist `pid` with the source, then
    /// asks its playlists again, as `addTo` in `ui_playlistedit.go` does.
    pub(crate) fn add_to_playlist(
        &mut self,
        pid: String,
        track_id: String,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self.sources.get(self.active).cloned() else {
            return;
        };
        if !source.can("addToPlaylist") {
            return;
        }
        let index = self.active;
        cx.spawn(async move |this, cx| {
            let sent = pid.clone();
            let result = cx
                .background_spawn(async move { source.add_to_playlist(&sent, &[track_id]) })
                .await;
            this.update(cx, |view, cx| {
                match result {
                    Ok(()) => {
                        let message = view.t("Added to the playlist");
                        view.toast(message, cx);
                        view.load_playlists(cx);
                        // The playlist showing lists the songs it has now.
                        if matches!(&view.route, Route::Playlist(active) if *active == pid) {
                            view.forget_current_page();
                            view.reload_page(cx);
                        }
                    }
                    Err(error) => {
                        view.action_failed(
                            index,
                            error,
                            "Couldn't add it to the playlist. Try again later.",
                            cx,
                        );
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Takes the song out of the playlist its page shows, at once in the app
    /// and then with its source, which may refuse: the song comes back then,
    /// as `removeFrom` in `ui_playlistedit.go` does.
    pub(crate) fn remove_from_playlist(&mut self, track_id: String, cx: &mut Context<Self>) {
        let Some(source) = self.sources.get(self.active).cloned() else {
            return;
        };
        if !source.can("removeFromPlaylist") {
            return;
        }
        let index = self.active;
        let Route::Playlist(pid) = self.route.clone() else {
            return;
        };
        if !self.editable(&pid) {
            return;
        }
        let generation = self.generation;
        let before = {
            let Some(PageData::Playlist(page)) = &mut self.page else {
                return;
            };
            if page.id != pid {
                return;
            }
            let before = page.tracks.clone();
            page.tracks.retain(|track| track.id != track_id);
            before
        };
        self.remember_page();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let sent_pid = pid.clone();
            let sent_track = track_id.clone();
            let result = cx
                .background_spawn(async move {
                    source.remove_from_playlist(&sent_pid, &[sent_track])
                })
                .await;
            this.update(cx, |view, cx| {
                match result {
                    Ok(()) => {
                        // The songs listed are right: only the sidebar's covers
                        // may have changed.
                        view.load_playlists(cx);
                    }
                    Err(error) => {
                        if view.generation == generation {
                            if let Some(PageData::Playlist(page)) = &mut view.page {
                                if page.id == pid {
                                    page.tracks = before;
                                    view.remember_page();
                                }
                            }
                        }
                        view.action_failed(
                            index,
                            error,
                            "Couldn't remove it from the playlist. Try again later.",
                            cx,
                        );
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Moves the song up or down the playlist its page shows, at once in the
    /// app and then with its source, which may refuse: it goes back then, as
    /// `moveTrack` in `ui_playlistedit.go` does.
    pub(crate) fn move_playlist_track(
        &mut self,
        track_id: String,
        by: i64,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self.sources.get(self.active).cloned() else {
            return;
        };
        if !source.can("movePlaylistTrack") {
            return;
        }
        let index = self.active;
        let Route::Playlist(pid) = self.route.clone() else {
            return;
        };
        if !self.editable(&pid) {
            return;
        }
        let generation = self.generation;
        let (from, to, before) = {
            let Some(PageData::Playlist(page)) = &mut self.page else {
                return;
            };
            if page.id != pid {
                return;
            }
            let Some(from) = page.tracks.iter().position(|track| track.id == track_id)
            else {
                return;
            };
            let to = from as i64 + by;
            if to < 0 || to as usize >= page.tracks.len() {
                return;
            }
            let to = to as usize;
            let before = page.tracks.clone();
            page.tracks.swap(from, to);
            (from, to, before)
        };
        self.remember_page();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let sent_pid = pid.clone();
            let result = cx
                .background_spawn(async move {
                    source.move_playlist_track(&sent_pid, from as i64, to as i64)
                })
                .await;
            this.update(cx, |view, cx| {
                if let Err(error) = result {
                    if view.generation == generation {
                        if let Some(PageData::Playlist(page)) = &mut view.page {
                            if page.id == pid {
                                page.tracks = before;
                                view.remember_page();
                            }
                        }
                    }
                    view.action_failed(index, error, "Couldn't move the song. Try again later.", cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Asks for the name of a playlist to make, adding `add` to it if set, as
    /// `newPlaylist` in `ui_playlistedit.go` does.
    pub(crate) fn open_new_playlist(&mut self, add: Option<Track>, cx: &mut Context<Self>) {
        if !self.sources[self.active].can("createPlaylist") {
            return;
        }
        self.naming = Some(NamingDialog {
            rename: None,
            add,
            busy: false,
        });
        cx.notify();
    }

    /// Asks for a new name for the listener's playlist `id`, as `startRename`
    /// in `ui_playlistedit.go` does.
    pub(crate) fn start_rename(&mut self, id: String, cx: &mut Context<Self>) {
        if !self.editable(&id) {
            return;
        }
        self.naming = Some(NamingDialog {
            rename: Some(id),
            add: None,
            busy: false,
        });
        cx.notify();
    }

    /// Puts away the playlist name dialog.
    pub(crate) fn close_naming(&mut self, cx: &mut Context<Self>) {
        self.naming = None;
        cx.notify();
    }

    /// Makes the playlist named in the dialog, or renames one: at once in the
    /// app, as its source may refuse, when renaming, as `submitName` in
    /// `ui_playlistedit.go` does.
    pub(crate) fn submit_playlist_name(&mut self, cx: &mut Context<Self>) {
        let Some(naming) = self.naming.clone() else {
            return;
        };
        if naming.busy {
            return;
        }
        let name = self.naming_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        let source_index = self.active;
        let Some(source) = self.sources.get(source_index).cloned() else {
            return;
        };
        if let Some(id) = naming.rename {
            self.naming = None;
            let Some(index) = self
                .playlists
                .iter()
                .position(|playlist| playlist.id == id && playlist.mine && !playlist.fixed)
            else {
                cx.notify();
                return;
            };
            let old = self.playlists[index].name.clone();
            if old == name {
                cx.notify();
                return;
            }
            self.playlists[index].name = name.clone();
            if let Some(PageData::Playlist(page)) = &mut self.page {
                if page.id == id {
                    page.name = name.clone();
                    self.remember_page();
                }
            }
            cx.notify();
            cx.spawn(async move |this, cx| {
                let sent_id = id.clone();
                let sent_name = name.clone();
                let result = cx
                    .background_spawn(async move {
                        source.rename_playlist(&sent_id, &sent_name)
                    })
                    .await;
                this.update(cx, |view, cx| {
                    if let Err(error) = result {
                        if let Some(playlist) =
                            view.playlists.iter_mut().find(|playlist| playlist.id == id)
                        {
                            playlist.name = old.clone();
                        }
                        if let Some(PageData::Playlist(page)) = &mut view.page {
                            if page.id == id {
                                page.name = old.clone();
                                view.remember_page();
                            }
                        }
                        view.action_failed(
                            source_index,
                            error,
                            "Couldn't rename the playlist. Try again later.",
                            cx,
                        );
                    }
                })
                .ok();
            })
            .detach();
            return;
        }
        if let Some(naming) = &mut self.naming {
            naming.busy = true;
        }
        cx.notify();
        let add = naming.add;
        cx.spawn(async move |this, cx| {
            let sent_name = name.clone();
            let result = cx
                .background_spawn(async move { source.create_playlist(&sent_name) })
                .await;
            this.update(cx, |view, cx| {
                if let Some(naming) = &mut view.naming {
                    naming.busy = false;
                }
                match result {
                    Ok(mut playlist) => {
                        view.naming = None;
                        playlist.mine = true;
                        let pid = playlist.id.clone();
                        view.playlists.insert(0, playlist);
                        view.now_playing = false;
                        view.go(Route::Playlist(pid.clone()), cx);
                        if let Some(track) = add {
                            view.add_to_playlist(pid, track.id, cx);
                        }
                        cx.notify();
                    }
                    Err(error) => {
                        view.action_failed(
                            source_index,
                            error,
                            "Couldn't create the playlist. Try again later.",
                            cx,
                        );
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Asks whether to delete the listener's playlist `id`, as `confirmDelete`
    /// in `ui_playlistedit.go` does.
    pub(crate) fn confirm_delete(
        &mut self,
        id: String,
        name: String,
        cx: &mut Context<Self>,
    ) {
        self.deleting = Some(DeletingDialog { id, name });
        cx.notify();
    }

    /// Puts away the dialog asking whether to delete a playlist.
    pub(crate) fn close_deleting(&mut self, cx: &mut Context<Self>) {
        self.deleting = None;
        cx.notify();
    }

    /// Deletes the playlist the dialog asked about: at once from the sidebar,
    /// leaving its page, and then with its source, which may refuse: it comes
    /// back then, as `deleteChosen` in `ui_playlistedit.go` does.
    pub(crate) fn delete_chosen(&mut self, cx: &mut Context<Self>) {
        let Some(deleting) = self.deleting.take() else {
            return;
        };
        let source_index = self.active;
        let Some(source) = self.sources.get(source_index).cloned() else {
            cx.notify();
            return;
        };
        let Some(index) = self.playlists.iter().position(|playlist| {
            playlist.id == deleting.id && playlist.mine && !playlist.fixed
        }) else {
            cx.notify();
            return;
        };
        let removed = self.playlists.remove(index);
        let gone = |route: &Route| matches!(route, Route::Playlist(id) if *id == deleting.id);
        self.history.retain(|route| !gone(route));
        self.forward.retain(|route| !gone(route));
        if gone(&self.route) {
            let target = self.history.pop().unwrap_or(Route::Home);
            self.route = target;
            self.after_navigate(cx);
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let sent_id = deleting.id.clone();
            let result = cx
                .background_spawn(async move { source.delete_playlist(&sent_id) })
                .await;
            this.update(cx, |view, cx| {
                match result {
                    Ok(()) => {
                        let message = view.t("Playlist deleted");
                        view.toast(message, cx);
                    }
                    Err(error) => {
                        let at = index.min(view.playlists.len());
                        view.playlists.insert(at, removed);
                        view.action_failed(
                            source_index,
                            error,
                            "Couldn't delete the playlist. Try again later.",
                            cx,
                        );
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Asks about the song playing, if it was not asked about before.
    fn ask_track_like(&mut self, track: &Track, cx: &mut Context<Self>) {
        let index = self.source_index(track);
        if self
            .like_asked
            .get(index)
            .is_some_and(|asked| asked.contains(&track.id))
        {
            return;
        }
        self.ensure_likes(index, vec![track.id.clone()], cx);
    }

    /// Asks the source about the songs a page shows, which their hearts wait
    /// on, as `askLikes` in `ui_like.go` asks at the end of a frame.
    fn ask_page_likes(&mut self, cx: &mut Context<Self>) {
        let mut groups: HashMap<usize, Vec<String>> = HashMap::new();
        {
            let mut want = |track: &Track| {
                groups
                    .entry(self.source_index(track))
                    .or_default()
                    .push(track.id.clone());
            };
            match &self.page {
                Some(PageData::Browse(page)) => {
                    for section in &page.sections {
                        for track in &section.tracks {
                            want(track);
                        }
                    }
                }
                Some(PageData::Album(page)) => page.tracks.iter().for_each(&mut want),
                Some(PageData::Artist(page)) => page.tracks.iter().for_each(&mut want),
                Some(PageData::Playlist(page)) => page.tracks.iter().for_each(&mut want),
                Some(PageData::Search(result)) => result.tracks.iter().for_each(&mut want),
                Some(PageData::Liked(page)) => page.tracks.iter().for_each(&mut want),
                Some(PageData::Show(page)) => page.episodes.iter().for_each(&mut want),
                Some(PageData::SavedAlbums(_))
                | Some(PageData::Shows(_))
                | Some(PageData::Stations(_))
                | None => {}
            }
            if let Some(track) = self.player.snapshot().track.as_ref() {
                want(track);
            }
        }
        for (index, ids) in groups {
            self.ensure_likes(index, ids, cx);
        }
    }

    /// Asks a source about songs it was not asked about yet, each once.
    fn ensure_likes(&mut self, index: usize, ids: Vec<String>, cx: &mut Context<Self>) {
        let Some(source) = self.sources.get(index).cloned() else {
            return;
        };
        if !source.can("isLiked") {
            return;
        }
        let asked = &mut self.like_asked[index];
        let ask: Vec<String> = ids
            .into_iter()
            .filter(|id| !id.is_empty() && asked.insert(id.clone()))
            .collect();
        if ask.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_spawn(async move { source.is_liked(&ask) })
                .await;
            this.update(cx, |view, cx| {
                let Ok(liked) = answer else {
                    return;
                };
                let mut changed = false;
                let Some(map) = view.liked.get_mut(index) else {
                    return;
                };
                for (id, on) in liked {
                    if on && map.get(&id).copied() != Some(true) {
                        map.insert(id, true);
                        changed = true;
                    }
                }
                if changed {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Takes the listener's choice of language, and keeps it for next run.
    pub fn set_language(
        &mut self,
        language: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings.language == language {
            return;
        }
        self.settings.language = language;
        self.settings.save();
        self.lang = language.resolved(self.system_language);
        // Plugins speak the listener's language too: their `host.t` and
        // `locales/` files are keyed by this code, and their names, settings
        // and navigation are read again now that it changed.
        jiyin_plugin::set_language(self.lang.plugin_code());
        self.infos = self.sources.iter().map(|source| source.info()).collect();
        // The tray's menu speaks the language too, as `refreshTray` in
        // `tray.go` gives it a menu anew.
        jiyin_platform::set_tray_labels(crate::tray_labels(&self.data_dir, self.system_language));
        // The field is written in the language too: it is made again, keeping
        // what was typed.
        let value = self.search.read(cx).value().to_string();
        let lang = self.lang;
        self.search = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(value)
                .placeholder(i18n::tr(lang, "Search"))
        });
        self._search_subscription = subscribe_search(&self.search, window, cx);
        let draft_value = self.comment_draft.read(cx).value().to_string();
        self.comment_draft = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(draft_value)
                .placeholder(i18n::tr(lang, "Write a comment…"))
        });
        self._comment_subscription = cx.subscribe_in(
            &self.comment_draft,
            window,
            |view, _, event, _, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => view.post_comment(cx),
                _ => {}
            },
        );
        self.search_focused = false;
        self.search_open = false;
        self.dismiss_suggestions();
        cx.notify();
    }

    /// Takes the listener's choice of look, and keeps it for the next run.
    pub fn set_appearance(
        &mut self,
        appearance: Appearance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings.appearance == appearance {
            return;
        }
        self.settings.appearance = appearance;
        self.settings.save();
        self.apply_appearance(window, cx);
        cx.notify();
    }

    /// Shows the settings in a window of their own, as MyGo does, or brings
    /// that window back if it is already open.
    pub fn open_settings(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.settings_window {
            if handle
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
            {
                return;
            }
            self.settings_window = None;
        }
        let app = cx.entity();
        let title: SharedString = i18n::tr(self.lang, "Settings").into();
        // The window is opened once this update is done: opening it draws it,
        // and its first frame reads the app, which is being updated here.
        cx.defer(move |cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(
                    None,
                    size(px(860.), px(680.)),
                    cx,
                )),
                window_min_size: Some(size(px(720.), px(460.))),
                titlebar: Some(TitlebarOptions {
                    title: Some(title.clone()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                app_owns_titlebar_drag: true,
                ..WindowOptions::default()
            };
            // The window reads the app's own settings and writes them through
            // it, so both windows always show what was chosen.
            let read_by_window = app.clone();
            let opened = gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| {
                    crate::settings_window::SettingsWindow::new(read_by_window.clone(), window, cx)
                })
            });
            cx.spawn(async move |cx| {
                if let Ok((handle, _)) = opened.await {
                    app.update(cx, |view, cx| {
                        view.settings_window = Some(handle);
                        cx.notify();
                    });
                }
            })
            .detach();
        });
    }

    /// Keeps where playback is, if it moved since last kept.
    fn keep_session(&mut self) {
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

    /// Whether the source `index` is taking in folders the listener just
    /// chose.
    pub(crate) fn scanning_music_at(&self, index: usize) -> bool {
        self.scanning_music.get(index).copied().unwrap_or(false)
    }

    /// Asks the source for folders of music, through the desktop's picker,
    /// and shows what it finds once it has looked.
    pub(crate) fn add_music(&mut self, cx: &mut Context<Self>) {
        self.add_music_for(self.active, cx);
    }

    /// Asks the source `index` for folders of music, as its card in the
    /// plugins page does.
    pub(crate) fn add_music_for(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.scanning_music_at(index) {
            return;
        }
        let Some(source) = self.sources.get(index).cloned() else {
            return;
        };
        match source.clone().add_music() {
            Ok(true) => {
                self.scanning_music[index] = true;
                self.error.clear();
                cx.notify();
                cx.spawn(async move |this, cx| {
                    for _ in 0..180 {
                        cx.background_executor()
                            .timer(Duration::from_millis(500))
                            .await;
                        let finished = this.update(cx, |view, cx| {
                            if source.scanning() {
                                return false;
                            }
                            view.scanning_music[index] = false;
                            view.music_changed(index, cx);
                            true
                        });
                        match finished {
                            Ok(true) | Err(_) => break,
                            Ok(false) => {}
                        }
                    }
                    let _ = this.update(cx, |view, cx| {
                        view.scanning_music[index] = false;
                        view.music_changed(index, cx);
                        cx.notify();
                    });
                })
                .detach();
            }
            Ok(false) => {}
            Err(error) => {
                self.error = error.reason_text().to_string();
                cx.notify();
            }
        }
    }

    /// Shows what a source's folders hold once they changed: the page it is
    /// on again when it is not an app page, and the plugins page anew.
    fn music_changed(&mut self, index: usize, cx: &mut Context<Self>) {
        if index == self.active && !matches!(self.route, Route::Settings | Route::Plugins) {
            self.forget_source_pages(index);
            self.reload_page(cx);
        }
        cx.notify();
    }

    /// Lets a folder of music go from the source `index`, off the UI thread as
    /// it looks through what is left.
    pub(crate) fn remove_music_folder(
        &mut self,
        index: usize,
        path: String,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self.sources.get(index).cloned() else {
            return;
        };
        if index < self.scanning_music.len() {
            self.scanning_music[index] = true;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { source.remove_music_folder(&path) })
                .await;
            this.update(cx, |view, cx| {
                if index < view.scanning_music.len() {
                    view.scanning_music[index] = false;
                }
                if let Err(error) = result {
                    view.error = error.reason_text().to_string();
                }
                view.music_changed(index, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Looks through the source `index`'s folders again, off the UI thread.
    pub(crate) fn rescan_music(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.scanning_music_at(index) {
            return;
        }
        let Some(source) = self.sources.get(index).cloned() else {
            return;
        };
        self.scanning_music[index] = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { source.rescan_music() }).await;
            this.update(cx, |view, cx| {
                view.scanning_music[index] = false;
                if let Err(error) = result {
                    view.error = error.reason_text().to_string();
                }
                view.music_changed(index, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Shows the Plugins page's Community tab, or else Installed, loading what
    /// the community has the first time, as `choosePluginsTab` in
    /// `ui_plugins.go` does.
    pub(crate) fn choose_plugins_tab(&mut self, community: bool, cx: &mut Context<Self>) {
        self.plugins_community = community;
        self.plugin_marked = None;
        self.plugin_reveal = false;
        if community && !self.community_loaded && !self.community_loading {
            self.load_community(true, cx);
        } else {
            cx.notify();
        }
    }

    /// 舞台社区列表接近底部时自动追加两排卡片，避免一次性布局全部卡片造成
    /// 卡顿，也无需用户手动点“加载更多”。滚动事件和低频 ticker 都会调用，
    /// 因此鼠标滚轮、滚动条拖动以及窗口缩放都能触发。
    pub(crate) fn maybe_load_more_stage(&mut self, cx: &mut Context<Self>) -> bool {
        if self.route != Route::Plugins || self.plugins_tab != 3 {
            return false;
        }
        let total = self.folia_market_items.len();
        if total == 0 {
            return false;
        }
        let cols = self.stage_shop_cols.max(1);
        let limit = (cols * self.stage_shop_rows.max(2)).min(total);
        if limit >= total {
            return false;
        }
        let offset = -f32::from(self.page_scroll.offset().y);
        let max = f32::from(self.page_scroll.max_offset().y);
        // 内容尚未超出一屏时没有滚动条，直接补两排，直到出现滚动或加载完。
        if max <= 0. || max - offset <= 320. {
            self.stage_shop_rows = self.stage_shop_rows.saturating_add(2);
            cx.notify();
            return true;
        }
        false
    }

    pub(crate) fn on_page_scrolled(&mut self, _window: &Window, cx: &mut Context<Self>) {
        self.maybe_load_more_stage(cx);
    }

    /// 插件页页签：0 已安装、1 音源、2 美化、3 舞台、4 音效（暂未开放）。
    pub(crate) fn choose_plugins_tab_mode(&mut self, tab: u8, cx: &mut Context<Self>) {
        self.plugins_tab = tab;
        self.plugins_community = tab == 1;
        self.plugins_beautify = tab == 2;
        self.plugin_marked = None;
        self.plugin_reveal = false;
        self.plugin_detail = None;
        self.plugin_source_status.clear();
        self.stage_shop_rows = 2;
        match tab {
            1 => {
                if !self.community_loaded && !self.community_loading {
                    self.load_community(true, cx);
                } else {
                    cx.notify();
                }
            }
            2 => {
                if !self.beautify_loaded && !self.beautify_loading {
                    self.load_beautify(cx);
                } else {
                    cx.notify();
                }
            }
            3 => {
                if self.folia_market_items.is_empty() && !self.folia_market_loading {
                    self.load_stage_market(cx);
                } else {
                    cx.notify();
                }
            }
            _ => cx.notify(),
        }
    }

    fn set_plugin_source_input(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.plugin_source_input.update(cx, |state, cx| {
            state.set_value(value, window, cx);
        });
    }

    /// Adds the link in the custom-source field to the active online tab.
    pub(crate) fn add_plugin_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.plugin_source_input.read(cx).value().trim().to_string();
        let tab = self.plugins_tab;
        if raw.is_empty() || (tab != 1 && tab != 2 && tab != 3) {
            return;
        }
        let url = if raw.starts_with("http://") || raw.starts_with("https://") {
            raw.clone()
        } else if raw.contains("github.com/") {
            format!("https://{raw}")
        } else {
            raw.clone()
        };
        let list = match tab {
            1 => &mut self.settings.plugin_sources_audio,
            2 => &mut self.settings.plugin_sources_beautify,
            _ => &mut self.settings.plugin_sources_stage,
        };
        if !list.iter().any(|s| s.eq_ignore_ascii_case(&url)) {
            list.push(url);
            self.settings.save();
        }
        self.set_plugin_source_input("", window, cx);
        self.plugin_source_status.clear();
        match tab {
            1 => self.load_community(true, cx),
            2 => self.load_beautify(cx),
            3 => self.load_stage_market(cx),
            _ => cx.notify(),
        }
    }

    /// Removes one user-added community source from the active online tab.
    pub(crate) fn remove_plugin_source(&mut self, tab: u8, index: usize, cx: &mut Context<Self>) {
        let changed = match tab {
            1 => index < self.settings.plugin_sources_audio.len() && { self.settings.plugin_sources_audio.remove(index); true },
            2 => index < self.settings.plugin_sources_beautify.len() && { self.settings.plugin_sources_beautify.remove(index); true },
            3 => index < self.settings.plugin_sources_stage.len() && { self.settings.plugin_sources_stage.remove(index); true },
            _ => false,
        };
        if !changed {
            return;
        }
        self.settings.save();
        self.plugin_source_status.clear();
        match tab {
            1 => self.load_community(true, cx),
            2 => self.load_beautify(cx),
            3 => self.load_stage_market(cx),
            _ => cx.notify(),
        }
    }

    pub(crate) fn toggle_installed_stage_fold(&mut self, cx: &mut Context<Self>) {
        self.installed_stage_folded = !self.installed_stage_folded;
        cx.notify();
    }

    pub(crate) fn toggle_installed_audio_fold(&mut self, cx: &mut Context<Self>) {
        self.installed_audio_folded = !self.installed_audio_folded;
        cx.notify();
    }

    /// Fetches the Folia stage-mod market: built-in Folia catalog plus any
    /// custom stage community links added by the listener.
    pub(crate) fn load_stage_market(&mut self, cx: &mut Context<Self>) {
        if self.folia_market_loading {
            return;
        }
        self.folia_market_loading = true;
        self.folia_market_error.clear();
        self.plugin_source_status.clear();
        cx.notify();
        let custom = self.settings.plugin_sources_stage.clone();
        cx.spawn(async move |this, cx| {
            let (items, warnings) = cx
                .background_spawn(async move { crate::folia_mods::fetch_catalog_sources(&custom) })
                .await;
            this.update(cx, |view, cx| {
                view.folia_market_loading = false;
                view.folia_market_items = items;
                view.stage_shop_rows = 2;
                if !warnings.is_empty() {
                    view.plugin_source_status = warnings.join(" · ");
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 折叠 / 展开社区插件列表。
    pub(crate) fn toggle_community_fold(&mut self, cx: &mut Context<Self>) {
        self.plugins_community_folded = !self.plugins_community_folded;
        cx.notify();
    }

    /// 折叠 / 展开美化插件在线列表。
    pub(crate) fn toggle_beautify_fold(&mut self, cx: &mut Context<Self>) {
        self.plugins_beautify_folded = !self.plugins_beautify_folded;
        cx.notify();
    }

    pub(crate) fn toggle_beautify_rhythm_fold(&mut self, cx: &mut Context<Self>) {
        self.beautify_rhythm_folded = !self.beautify_rhythm_folded;
        cx.notify();
    }

    pub(crate) fn toggle_beautify_bar_fold(&mut self, cx: &mut Context<Self>) {
        self.beautify_bar_folded = !self.beautify_bar_folded;
        cx.notify();
    }

    /// 修改插件集中存储根目录：立即切换安装目录并重扫本地状态。若重型舞台
    /// 正在使用旧目录里的组件，先关闭再切换，避免 WebView2 还抓着旧路径。
    pub(crate) fn set_plugin_storage_dir(&mut self, dir: &str, cx: &mut Context<Self>) {
        let dir = dir.trim().to_string();
        if self.settings.plugin_storage_dir == dir {
            return;
        }
        self.release_folia_component();
        let old_dir = crate::style_pack::install_dir();
        let new_default = self.data_dir.join("style-packs");
        let new_dir = if dir.trim().is_empty() {
            new_default.clone()
        } else {
            std::path::PathBuf::from(dir.trim()).join("style-packs")
        };
        if old_dir != new_dir {
            let _ = crate::style_pack::copy_installed_to(&old_dir, &new_dir);
        }
        self.settings.plugin_storage_dir = dir.clone();
        self.settings.save();
        crate::style_pack::init(new_default, &dir);
        // 新目录若没有本地随附样式包，按首次启动规则补齐（不会覆盖已有项）。
        crate::style_pack::auto_install_local();
        self.pack_status.clear();
        self.reload_folia_mods(cx);
        cx.notify();
    }

    /// 折叠 / 展开「已安装」页的普通插件组。
    pub(crate) fn toggle_installed_plugins_fold(&mut self, cx: &mut Context<Self>) {
        self.installed_plugins_folded = !self.installed_plugins_folded;
        cx.notify();
    }

    /// 折叠 / 展开「已安装」页的美化插件组。
    pub(crate) fn toggle_installed_packs_fold(&mut self, cx: &mut Context<Self>) {
        self.installed_packs_folded = !self.installed_packs_folded;
        cx.notify();
    }

    /// Turns the heavy stage off and kills its mounted runtime before a
    /// component enable/disable/install/uninstall changes its files.
    fn release_folia_component(&mut self) {
        self.folia_stage.stop();
        if self.settings.floating.heavy_stage {
            self.settings.floating.heavy_stage = false;
            self.settings.save();
        }
    }

    /// 样式包启用开关（与普通插件卡片上的开关一致）。
    pub(crate) fn pack_set_enabled(&mut self, id: &str, enabled: bool, cx: &mut Context<Self>) {
        if id == "stage-folia" && !enabled {
            self.release_folia_component();
        }
        crate::style_pack::set_enabled(id, enabled);
        cx.notify();
    }

    /// Pulls every custom Beautify community index. Beautify has no built-in
    /// community yet, so with no custom links the shop is simply empty.
    pub(crate) fn load_beautify(&mut self, cx: &mut Context<Self>) {
        self.beautify_error.clear();
        self.beautify_loaded = true;
        self.beautify_loading = true;
        self.plugin_source_status.clear();
        cx.notify();
        // 内置 GitHub 样式包社区始终参与拉取；设置里的自定义下载源与用户添加的
        // 美化社区再追加在后，按 id 去重时内置项优先。
        let mut sources: Vec<String> = Vec::new();
        let custom_source = self.settings.style_pack_source.trim();
        sources.push(if custom_source.is_empty() {
            crate::style_pack::DEFAULT_SOURCE.to_string()
        } else {
            custom_source.to_string()
        });
        for source in &self.settings.plugin_sources_beautify {
            let source = source.trim();
            if !source.is_empty() && !sources.iter().any(|s| s.eq_ignore_ascii_case(source)) {
                sources.push(source.to_string());
            }
        }
        cx.spawn(async move |this, cx| {
            let (items, warnings) = cx
                .background_spawn(async move {
                    let mut merged: Vec<(crate::style_pack::RemotePack, String)> = Vec::new();
                    let mut warnings = Vec::new();
                    for source in sources {
                        match crate::style_pack::fetch_index(&source) {
                            Ok(list) => {
                                for pack in list {
                                    if !merged.iter().any(|(p, _)| p.id == pack.id) {
                                        merged.push((pack, source.clone()));
                                    }
                                }
                            }
                            Err(err) => warnings.push(err),
                        }
                    }
                    (merged, warnings)
                })
                .await;
            this.update(cx, |view, cx| {
                view.beautify_loading = false;
                view.pack_source_map.clear();
                view.beautify_items.clear();
                for (pack, source) in items {
                    view.pack_source_map.insert(pack.id.clone(), source);
                    view.beautify_items.push(pack);
                }
                if !warnings.is_empty() {
                    view.plugin_source_status = warnings.join(" · ");
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Downloads and installs a Folia community style mod from the market.
    pub(crate) fn folia_mod_install(&mut self, id: String, cx: &mut Context<Self>) {
        if self.folia_mod_busy.is_some() {
            return;
        }
        let Some(entry) = self.folia_market_items.iter().find(|m| m.id == id).cloned() else {
            return;
        };
        self.folia_mod_busy = Some(id.clone());
        self.folia_mod_status.clear();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move { crate::folia_mods::install(&entry) })
                .await;
            this.update(cx, |view, cx| {
                view.folia_mod_busy = None;
                match res {
                    Ok(ok) => view.folia_mod_status = format!("{ok}: OK"),
                    Err(err) => view.folia_mod_status = err,
                }
                view.reload_folia_mods(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn folia_mod_remove(&mut self, id: String, cx: &mut Context<Self>) {
        if self.folia_mod_busy.is_some() {
            return;
        }
        crate::folia_mods::remove(&id);
        self.folia_mod_status = format!("- {id}");
        self.reload_folia_mods(cx);
        cx.notify();
    }

    pub(crate) fn folia_mod_set_enabled(&mut self, id: String, enabled: bool, cx: &mut Context<Self>) {
        crate::folia_mods::set_enabled(&id, enabled);
        self.reload_folia_mods(cx);
        cx.notify();
    }

    /// The embedded Folia page loads mods once at startup; after installing,
    /// removing or toggling a community style mod, tear the warm host down so
    /// the next ticker pass boots it with the fresh mod list.
    fn reload_folia_mods(&mut self, cx: &mut Context<Self>) {
        let modes = crate::folia_mods::style_modes();
        let active = self.settings.floating.heavy_stage_lyrics_style.clone();
        if active.starts_with("mod:") && !modes.iter().any(|m| m.mode_id == active) {
            self.settings.floating.heavy_stage_lyrics_style = "classic".into();
            self.settings.save();
        }
        if self.folia_stage.is_active() {
            self.folia_stage.stop();
            self.stage_view_rect = None;
            self.heavy_host_revealed = false;
            self.heavy_veil_since = None;
        }
        cx.notify();
    }

    /// 从本地统一目录安装一个美化样式包。
    pub(crate) fn pack_install_local(&mut self, id: &str, cx: &mut Context<Self>) {
        if id == "stage-folia" {
            self.release_folia_component();
        }
        match crate::style_pack::install_local(id) {
            Ok(()) => {
                if id == "stage-folia" {
                    crate::style_pack::set_enabled(id, true);
                }
                self.pack_status = format!("{}: OK", id);
            }
            Err(e) => self.pack_status = e,
        }
        cx.notify();
    }

    /// 一键安装本地统一目录里的全部美化样式包。
    pub(crate) fn pack_install_all_local(&mut self, cx: &mut Context<Self>) {
        let n = crate::style_pack::install_all_local();
        self.pack_status = format!("+{n}");
        cx.notify();
    }

    /// 卸载一个美化样式包。
    pub(crate) fn pack_remove(&mut self, id: &str, cx: &mut Context<Self>) {
        if id == "stage-folia" {
            self.release_folia_component();
        }
        match crate::style_pack::remove(id) {
            Ok(()) => self.pack_status = format!("- {id}"),
            Err(e) => self.pack_status = e,
        }
        cx.notify();
    }

    /// 在线下载安装（默认地址 / 自定义地址）。Folia 重型组件默认自带本地
    /// 离线包，点击下载时优先用本地包立即安装；若用户配置了自定义源则
    /// 优先在线下载并在失败时回退本地包。
    pub(crate) fn pack_download(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.pack_busy.is_some() {
            return;
        }
        let source = self
            .pack_source_map
            .get(id)
            .cloned()
            .unwrap_or_else(|| self.settings.style_pack_source.clone());
        let pack_id = id.to_string();
        if pack_id == "stage-folia" {
            self.release_folia_component();
        }
        let ui_id = pack_id.clone();
        self.pack_busy = Some(ui_id.clone());
        self.pack_status = String::new();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    let local_ready = pack_id == "stage-folia"
                        && source.trim().is_empty()
                        && crate::style_pack::has_local(&pack_id);
                    if local_ready {
                        return crate::style_pack::install_local(&pack_id).map(|_| pack_id.clone());
                    }
                    crate::style_pack::download_and_install(&source, &pack_id).or_else(|err| {
                        if pack_id == "stage-folia" && crate::style_pack::has_local(&pack_id) {
                            crate::style_pack::install_local(&pack_id)
                                .map(|_| pack_id.clone())
                                .map_err(|local| format!("{err}; 本地组件包安装失败: {local}"))
                        } else {
                            Err(err)
                        }
                    })
                })
                .await;
            this.update(cx, |view, cx| {
                view.pack_busy = None;
                match res {
                    Ok(real) => {
                        if real == "stage-folia" {
                            crate::style_pack::set_enabled("stage-folia", true);
                        }
                        view.pack_status = format!("{}: OK", real);
                    }
                    Err(e) => view.pack_status = e,
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 从本地 .jpack / .zip 文件导入安装。
    pub(crate) fn pack_install_from_file(&mut self, cx: &mut Context<Self>) {
        if self.pack_busy.is_some() {
            return;
        }
        let data_dir = self.data_dir.clone();
        let title = "Select a style pack (.jpack)".to_string();
        let filter = "Style packs (*.jpack, *.zip)".to_string();
        cx.spawn(async move |this, cx| {
            let picked = cx
                .background_spawn(async move {
                    jiyin_platform::pick_file(&title, &filter, &["jpack", "zip"])
                })
                .await;
            let Some(path) = picked else { return };
            this.update(cx, |view, cx| {
                view.pack_busy = Some("<file>".into());
                cx.notify();
            })
            .ok();
            let res = cx
                .background_spawn(async move {
                    let _ = data_dir;
                    crate::style_pack::install_file(std::path::Path::new(&path))
                })
                .await;
            this.update(cx, |view, cx| {
                view.pack_busy = None;
                match res {
                    Ok(id) => {
                        if id == "stage-folia" {
                            view.release_folia_component();
                            crate::style_pack::set_enabled("stage-folia", true);
                        }
                        view.pack_status = format!("{id}: OK");
                    }
                    Err(e) => view.pack_status = e,
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks GitHub for the community's plugins, or the next page of them, off
    /// the UI thread: `community` in `ui_plugins.go` loads a page at a time.
    pub(crate) fn load_community(&mut self, reset: bool, cx: &mut Context<Self>) {
        if reset {
            self.community_generation += 1;
            self.community_query = self.community_search.read(cx).value().trim().to_string();
            self.community_listings.clear();
            self.community_more = false;
            self.community_error.clear();
            self.community_loaded = true;
            self.community_loading = true;
        } else {
            if self.community_loading || !self.community_more {
                return;
            }
            self.community_error.clear();
            self.community_loading = true;
        }
        cx.notify();
        let generation = self.community_generation;
        let query = self.community_query.clone();
        let page = if reset {
            1
        } else {
            (self.community_listings.len() / jiyin_plugin::COMMUNITY_PER_PAGE + 1) as i64
        };
        let custom_sources = if reset { self.settings.plugin_sources_audio.clone() } else { Vec::new() };
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let mut listings: Vec<jiyin_plugin::Listing> = Vec::new();
                    let mut more = false;
                    let mut warnings: Vec<String> = Vec::new();
                    match jiyin_plugin::community(&query, page) {
                        Ok(page) => {
                            listings.extend(page.listings);
                            more = page.more;
                        }
                        Err(err) => warnings.push(err),
                    }
                    if reset {
                        for source in custom_sources {
                            match jiyin_plugin::source_page(&source, &query, 1) {
                                Ok(page) => {
                                    for item in page.listings {
                                        if !listings.iter().any(|l| l.repo.eq_ignore_ascii_case(&item.repo)) {
                                            listings.push(item);
                                        }
                                    }
                                }
                                Err(err) => warnings.push(format!("{source}: {err}")),
                            }
                        }
                    }
                    if listings.is_empty() && !warnings.is_empty() {
                        Err(warnings.join(" · "))
                    } else {
                        Ok((listings, more, warnings))
                    }
                })
                .await;
            this.update(cx, |view, cx| {
                if view.community_generation != generation {
                    return;
                }
                view.community_loading = false;
                match result {
                    Ok((listings, more, warnings)) => {
                        if reset {
                            view.community_listings = listings;
                        } else {
                            for item in listings {
                                if !view.community_listings.iter().any(|l| l.repo.eq_ignore_ascii_case(&item.repo)) {
                                    view.community_listings.push(item);
                                }
                            }
                        }
                        view.community_more = more;
                        view.community_error.clear();
                        if !warnings.is_empty() {
                            view.plugin_source_status = warnings.join(" · ");
                        }
                    }
                    Err(error) => view.community_error = error,
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks for the next page of the community once its foot is in view, as
    /// `pageFoot` in `ui_plugins.go` does through `InView`: the foot shows
    /// once the list is scrolled within 800 of its end.
    pub(crate) fn community_in_view_more(&mut self, cx: &mut Context<Self>) {
        if !self.community_more
            || self.community_loading
            || !self.community_error.is_empty()
            || self.community_listings.is_empty()
        {
            return;
        }
        let offset = -f32::from(self.page_scroll.offset().y);
        let max = f32::from(self.page_scroll.max_offset().y);
        // The room under the foot: the page's bottom padding (the player bar
        // and 48) and the foot's 56, then the 800 the foot watches within.
        let ahead = crate::PLAYER_BAR_HEIGHT + 48. + 56. + 800.;
        if max - offset <= ahead {
            self.load_community(false, cx);
        }
    }

    /// Shows the Plugins page with `repo` in the dialog's field and downloads
    /// it to ask about it there, unless another plugin is downloading, as
    /// `installRepo` in `plugin_install.go` does: what Install on a plugin
    /// from the community does, and a link to install one.
    pub(crate) fn install_plugin(
        &mut self,
        repo: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if repo.is_empty() {
            return;
        }
        self.plugin_repo
            .update(cx, |state, cx| state.set_value(repo, window, cx));
        self.cancel_install_pending(cx);
        self.plugin_dialog_github = true;
        self.plugin_dialog_open = true;
        // On the Plugins page, its tab stays; elsewhere the page opens with
        // Now Playing put away.
        self.now_playing = false;
        if self.route == Route::Plugins {
            cx.notify();
        } else {
            self.go(Route::Plugins, cx);
        }
        if self.plugin_installing.is_none() {
            self.fetch_plugin_repo(cx);
        }
    }

    /// Opens a link of the app's scheme, as `openLink` and `installRepo` in
    /// `plugin_install.go` do: one to install a plugin shows the Plugins page
    /// with its repository in the dialog's field, downloading it to ask about
    /// it; links to anything else do nothing.
    pub fn open_link(&mut self, raw: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repo) = jiyin_plugin::parse_install_link(raw) else {
            return;
        };
        let repo = repo.trim().to_string();
        self.install_plugin(&repo, window, cx);
    }

    /// Opens the dialog that asks for a GitHub repository to install a plugin
    /// from, as `askForRepo` in `plugin_install.go` does.
    pub(crate) fn open_plugin_dialog(&mut self, cx: &mut Context<Self>) {
        self.cancel_install_pending(cx);
        self.plugin_dialog_github = true;
        self.plugin_install_error.clear();
        self.plugin_dialog_open = true;
        cx.notify();
    }

    /// Puts the dialog away, dropping a plugin not yet allowed and clearing
    /// what went wrong unless one is on its way in, as closing `installer.open`
    /// in `installDialog` does.
    pub(crate) fn close_plugin_dialog(&mut self, cx: &mut Context<Self>) {
        self.plugin_dialog_open = false;
        if self.plugin_pending.is_some() {
            self.cancel_install_pending(cx);
        }
        if self.plugin_installing.is_none() {
            self.plugin_install_error.clear();
        }
        cx.notify();
    }

    /// Forgets the plugin the listener didn't allow, dropping its download.
    pub(crate) fn cancel_install_pending(&mut self, cx: &mut Context<Self>) {
        if self.plugin_pending.take().is_some() {
            cx.notify();
        }
    }

    /// Downloads what's written in the dialog's field to ask about it, as
    /// `installFromRepo` in `plugin_install.go` does.
    pub(crate) fn fetch_plugin_repo(&mut self, cx: &mut Context<Self>) {
        let typed = self.plugin_repo.read(cx).value().trim().to_string();
        let Ok(repo) = jiyin_plugin::parse_repo(&typed) else {
            self.plugin_install_error = self
                .t("Write a repository as owner/repo, or its address on GitHub")
                .to_string();
            cx.notify();
            return;
        };
        self.plugin_installing = Some(repo.clone());
        self.plugin_install_error.clear();
        self.cancel_install_pending(cx);
        cx.notify();
        let plugins_dir = self.data_dir.join("plugins");
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { jiyin_plugin::fetch_repo(&repo, &plugins_dir) })
                .await;
            this.update(cx, |view, cx| {
                view.plugin_installing = None;
                match result {
                    Ok(pending) => view.plugin_pending = Some(pending),
                    Err(error) => view.plugin_install_error = plugin_failure(view, &error),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Installs the plugin the listener allowed, as `confirmInstall` in
    /// `plugin_install.go` does: a new plugin, or a new version of one,
    /// taken in on the next draw without opening the app again.
    pub(crate) fn confirm_install(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = self.plugin_pending.take() else {
            return;
        };
        self.plugin_installing = Some(pending.repo.clone());
        cx.notify();
        let plugins_dir = self.data_dir.join("plugins");
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { jiyin_plugin::confirm(&pending, &plugins_dir) })
                .await;
            this.update_in(cx, |view, window, cx| {
                view.plugin_installing = None;
                match result {
                    Ok(installed) => {
                        view.plugin_repo
                            .update(cx, |state, cx| state.set_value("", window, cx));
                        let id = installed.manifest.id().to_string();
                        view.pending_plugins.push(id.clone());
                        view.plugin_dialog_open = false;
                        view.plugin_install_error.clear();
                        view.show_installed(&id, cx);
                        let message =
                            format!("{}: {}", view.t("Installed"), installed.manifest.info.name);
                        view.toast(message, cx);
                    }
                    Err(error) => {
                        view.plugin_install_error = plugin_failure(view, &error);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Submits the repository typed in the dialog, as the field's form and
    /// its Install button do.
    pub(crate) fn submit_plugin_repo(&mut self, cx: &mut Context<Self>) {
        if self.plugin_installing.is_some() {
            return;
        }
        if self.plugin_repo.read(cx).value().trim().is_empty() {
            return;
        }
        self.fetch_plugin_repo(cx);
    }

    /// Asks for a plugin's folder with the desktop's picker and reads it
    /// from there, to ask about it, as `installFromDisk` in
    /// `plugin_install.go` does.
    pub(crate) fn install_plugin_from_folder(&mut self, cx: &mut Context<Self>) {
        self.install_plugin_from_disk(false, cx);
    }

    /// Asks for a zip of a plugin with the desktop's picker and reads it
    /// from there, to ask about it, as `installFromDisk` in
    /// `plugin_install.go` does.
    pub(crate) fn install_plugin_from_zip(&mut self, cx: &mut Context<Self>) {
        self.install_plugin_from_disk(true, cx);
    }

    fn install_plugin_from_disk(&mut self, zip: bool, cx: &mut Context<Self>) {
        if self.plugin_installing.is_some() {
            return;
        }
        let title = self.t("Install a Plugin").to_string();
        let filter = self.t("Zip Archive").to_string();
        cx.spawn(async move |this, cx| {
            let picked = cx
                .background_spawn(async move {
                    if zip {
                        jiyin_platform::pick_file(&title, &filter, &["zip"])
                    } else {
                        jiyin_platform::pick_folder(&title)
                    }
                })
                .await;
            let Some(path) = picked else {
                return;
            };
            this.update(cx, |view, cx| {
                view.cancel_install_pending(cx);
                view.plugin_dialog_github = false;
                view.plugin_installing = Some(String::new());
                view.plugin_install_error.clear();
                view.plugin_dialog_open = true;
                cx.notify();
            })
            .ok();
            let result = cx
                .background_spawn(async move {
                    let path = std::path::Path::new(&path);
                    jiyin_plugin::inspect(path)
                })
                .await;
            this.update(cx, |view, cx| {
                view.plugin_installing = None;
                match result {
                    Ok(pending) => view.plugin_pending = Some(pending),
                    Err(error) => view.plugin_install_error = plugin_failure(view, &error),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Opens the folder plugins are installed in.
    pub(crate) fn show_plugins_folder(&mut self, _cx: &mut Context<Self>) {
        let folder = self.data_dir.join("plugins");
        let _ = std::fs::create_dir_all(&folder);
        let _ = jiyin_platform::reveal(&folder);
    }

    /// Shows a plugin just installed on the Plugins page's Installed tab, its
    /// card scrolled to and marked, as `showInstalled` in
    /// `plugin_install.go` does.
    fn show_installed(&mut self, id: &str, cx: &mut Context<Self>) {
        self.plugins_community = false;
        self.plugins_beautify = false;
        self.plugins_tab = 0;
        if self.route != Route::Plugins {
            self.go(Route::Plugins, cx);
        } else {
            cx.notify();
        }
        self.plugin_marked = Some(id.to_string());
        self.plugin_reveal = true;
    }

    /// Opens the folder a plugin was installed in.
    pub(crate) fn show_plugin_folder(&mut self, index: usize, _cx: &mut Context<Self>) {
        let Some(info) = self.infos.get(index) else {
            return;
        };
        let folder = self.data_dir.join("plugins").join(&info.id);
        let _ = jiyin_platform::reveal(&folder);
    }

    /// Takes in the newer versions the last check found from the settings,
    /// dropping those a plugin has since moved past or that is no longer
    /// installed, as `pluginUpdateButton` in `plugin_install.go` reads them.
    fn restore_plugin_updates(&mut self) {
        let mut kept: HashMap<String, String> = HashMap::new();
        for index in 0..self.infos.len() {
            let info = &self.infos[index];
            if info.id == "local" {
                continue;
            }
            let Some(found) = self.settings.plugin_updates.get(&info.id).cloned() else {
                continue;
            };
            let installed = info.version.clone().unwrap_or_default();
            if self.sources[index].origin_repo().is_some()
                && jiyin_plugin::is_newer(&found, &installed)
            {
                kept.insert(info.id.clone(), found);
            }
        }
        let changed = kept != self.settings.plugin_updates;
        self.plugin_updates = kept;
        if changed {
            self.settings.plugin_updates = self.plugin_updates.clone();
            self.settings.save();
        }
    }

    /// Checks every plugin installed from GitHub for a newer version, once a
    /// day, as `keepCheckingPlugins` and `checkPluginUpdates` in
    /// `plugin_install.go` do.
    pub(crate) fn check_plugin_updates(&mut self, cx: &mut Context<Self>) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        if let Some(at) = self
            .settings
            .plugins_checked
            .as_deref()
            .and_then(crate::settings::parse_rfc3339)
        {
            if now - at < 24 * 60 * 60 {
                return;
            }
        }
        let has_origins = (0..self.infos.len()).any(|index| {
            self.infos[index].id != "local" && self.sources[index].origin_repo().is_some()
        });
        if !has_origins {
            return;
        }
        self.settings.plugins_checked = Some(crate::settings::now_rfc3339());
        self.settings.save();
        for index in 0..self.sources.len() {
            self.check_plugin_update(index, true, cx);
        }
    }

    /// Asks GitHub which version a plugin's repository has now, off the UI
    /// thread, and keeps it when it is newer than the one installed, as
    /// `checkPluginUpdate` in `plugin_install.go` does.
    pub(crate) fn check_plugin_update(
        &mut self,
        index: usize,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(info) = self.infos.get(index) else {
            return;
        };
        if info.id == "local" {
            return;
        }
        let Some(repo) = self.sources[index].origin_repo() else {
            return;
        };
        let id = info.id.clone();
        let installed = info.version.clone().unwrap_or_default();
        match self.plugin_checks.get(&id) {
            Some(PluginCheck::Checking) => return,
            Some(_) if !force => return,
            _ => {}
        }
        if self.plugin_updating.contains(&id) {
            return;
        }
        self.plugin_checks.insert(id.clone(), PluginCheck::Checking);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { jiyin_plugin::latest_version(&repo) })
                .await;
            this.update(cx, |view, cx| {
                match result {
                    Ok(latest) if jiyin_plugin::is_newer(&latest, &installed) => {
                        view.plugin_updates.insert(id.clone(), latest.clone());
                        view.settings.plugin_updates.insert(id.clone(), latest);
                        view.settings.save();
                        view.plugin_checks.remove(&id);
                    }
                    Ok(_) => {
                        view.plugin_updates.remove(&id);
                        view.settings.plugin_updates.remove(&id);
                        view.settings.save();
                        view.plugin_checks.insert(id, PluginCheck::UpToDate);
                    }
                    Err(_) => {
                        view.plugin_checks.insert(id, PluginCheck::Failed);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Installs the newer version of a plugin from its GitHub repository, off
    /// the UI thread, taking its place without reopening the app, as
    /// `updatePlugin` in `plugin_install.go` does.
    pub(crate) fn update_plugin(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(info) = self.infos.get(index) else {
            return;
        };
        let Some(repo) = self.sources[index].origin_repo() else {
            return;
        };
        let id = info.id.clone();
        if self.plugin_updating.contains(&id) {
            return;
        }
        self.plugin_updating.insert(id.clone());
        self.plugin_update_errors.remove(&id);
        cx.notify();
        let plugins_dir = self.data_dir.join("plugins");
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { jiyin_plugin::install_repo(&repo, &plugins_dir) })
                .await;
            this.update(cx, |view, cx| {
                view.plugin_updating.remove(&id);
                match result {
                    Ok(installed) => {
                        view.plugin_updates.remove(&id);
                        view.plugin_checks.remove(&id);
                        view.pending_plugins.push(installed.manifest.id().to_string());
                        let message =
                            format!("{}: {}", view.t("Installed"), installed.manifest.info.name);
                        view.toast(message, cx);
                    }
                    Err(error) => {
                        let message = plugin_failure(view, &error);
                        view.plugin_update_errors.insert(id, message);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Asks whether to remove a plugin, as `pluginMenu` in `ui_plugins.go`
    /// does.
    pub(crate) fn ask_remove_plugin(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(info) = self.infos.get(index) else {
            return;
        };
        if info.id == "local" {
            return;
        }
        self.deleting_plugin = Some((info.id.clone(), info.name.clone()));
        cx.notify();
    }

    pub(crate) fn close_remove_plugin(&mut self, cx: &mut Context<Self>) {
        self.deleting_plugin = None;
        cx.notify();
    }

    /// Removes the plugin the listener confirmed, taking it out of the app
    /// and the player and deleting its folder, as `removePlugin` in
    /// `plugin_install.go` does.
    pub(crate) fn confirm_remove_plugin(&mut self, cx: &mut Context<Self>) {
        let Some((id, _)) = self.deleting_plugin.take() else {
            return;
        };
        if id == "local" {
            return;
        }
        let Some(index) = self.infos.iter().position(|info| info.id == id) else {
            return;
        };
        if self.sources.len() <= 1 {
            return;
        }
        self.sources.remove(index);
        self.infos.remove(index);
        remove_at(&mut self.scanning_music, index);
        remove_at(&mut self.liked, index);
        remove_at(&mut self.like_asked, index);
        remove_at(&mut self.accounts, index);
        remove_at(&mut self.account_asked, index);
        remove_at(&mut self.account_busy, index);
        remove_at(&mut self.needs_sign_in, index);
        remove_at(&mut self.asked_sign_in, index);
        remove_at(&mut self.needs_setup, index);
        remove_at(&mut self.setup_reason, index);
        remove_at(&mut self.asked_setup, index);
        self.page_cache.remove_source(&id);
        self.pending_loads.retain(|key, _| key.source != id);
        let mut fields = Vec::new();
        let mut subs = Vec::new();
        for (mut field, sub) in self
            .setting_inputs
            .drain(..)
            .zip(self._setting_inputs.drain(..))
        {
            if field.source == index {
                continue;
            }
            if field.source > index {
                field.source -= 1;
            }
            fields.push(field);
            subs.push(sub);
        }
        self.setting_inputs = fields;
        self._setting_inputs = subs;
        self.source_playlists.remove(&id);
        self.lists_pending.remove(&id);
        if self.active == index {
            self.active = 0;
            self.route = Route::Home;
            self.history.clear();
            self.forward.clear();
            self.note_scrolled();
            self.page = None;
            let next_id = self.infos[0].id.clone();
            let next_cached = self.source_playlists.get(&next_id).map(|entry| entry.lists.clone());
            let known = next_cached.is_some();
            self.playlists = next_cached.unwrap_or_default();
            self.load_account(cx);
            self.load(cx);
            if !known {
                self.load_playlists(cx);
            }
        } else if self.active > index {
            self.active -= 1;
        }
        self.plugin_checks.remove(&id);
        self.plugin_updates.remove(&id);
        self.settings.plugin_updates.remove(&id);
        // With the source that was showing removed, the first takes over and
        // is the one kept, as `leaveSource` in `sources.go` does.
        self.settings.source = self.infos[self.active].id.clone();
        self.settings.save();
        self.plugin_update_errors.remove(&id);
        self.plugin_updating.remove(&id);
        self.player.unregister(&id);
        let folder = self.data_dir.join("plugins").join(&id);
        cx.spawn(async move |_, cx| {
            cx.background_spawn(async move {
                // Its folder goes to the Trash, recoverable, as `removePlugin`
                // in `plugin_install.go` does.
                if let Err(error) = jiyin_platform::move_to_trash(&folder) {
                    eprintln!("removing plugin {id}: {error}");
                }
            })
            .await;
        })
        .detach();
        cx.notify();
    }

    /// Takes a plugin just installed in: its source joins the app and the
    /// player, and its settings get their fields.
    fn adopt_plugin(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let plugins_dir = self.data_dir.join("plugins");
        let Some(plugin) = jiyin_plugin::discover(&plugins_dir, &self.data_dir)
            .into_iter()
            .find(|plugin| plugin.info().id == id)
        else {
            return;
        };
        let source: Arc<dyn Source> = Arc::new(plugin);
        let info = source.info();
        let info_id = info.id.clone();
        let index = match self.infos.iter().position(|existing| existing.id == info.id) {
            Some(index) => {
                self.sources[index] = source.clone();
                self.infos[index] = info;
                let mut fields = Vec::new();
                let mut subs = Vec::new();
                for (field, sub) in self
                    .setting_inputs
                    .drain(..)
                    .zip(self._setting_inputs.drain(..))
                {
                    if field.source != index {
                        fields.push(field);
                        subs.push(sub);
                    }
                }
                self.setting_inputs = fields;
                self._setting_inputs = subs;
                if index == self.active {
                    self.forget_source_pages(index);
                    if !matches!(self.route, Route::Settings | Route::Plugins) {
                        self.reload_page(cx);
                    }
                }
                index
            }
            None => {
                let index = self.sources.len();
                self.sources.push(source.clone());
                self.infos.push(info);
                self.scanning_music.push(false);
                self.liked.push(HashMap::new());
                self.like_asked.push(HashSet::new());
                self.accounts.push(None);
                self.account_asked.push(false);
                self.account_busy.push(false);
                self.needs_sign_in.push(false);
                self.asked_sign_in.push(false);
                self.needs_setup.push(false);
                self.setup_reason.push(String::new());
                self.asked_setup.push(false);
                index
            }
        };
        if self.plugin_enabled(index) {
            self.player.register(source);
        }
        self.plugin_checks.remove(&info_id);
        self.plugin_updates.remove(&info_id);
        if self.settings.plugin_updates.remove(&info_id).is_some() {
            self.settings.save();
        }
        self.plugin_update_errors.remove(&info_id);
        self.add_setting_inputs(index, window, cx);
        cx.notify();
    }

    /// Makes the fields a source's text settings are typed in, as `new` does
    /// for the sources there at the start.
    fn add_setting_inputs(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(info) = self.infos.get(index) else {
            return;
        };
        let settings = info.settings.clone();
        let Some(source) = self.sources.get(index).cloned() else {
            return;
        };
        for setting in &settings {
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
            if self.setting_input(index, &setting.key).is_some() {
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
            let subscription = cx.subscribe_in(
                &input,
                window,
                move |view, state, event, _, cx| {
                    if masked {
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
            );
            self._setting_inputs.push(subscription);
            self.setting_inputs.push(SettingInput {
                source: index,
                key: setting.key.clone(),
                input,
            });
        }
    }

    /// Lets the plugin `index` start programs, or stops it, off the UI thread
    /// as `grantPrograms` in `ui_settings.go` does.
    pub(crate) fn grant_programs(&mut self, index: usize, on: bool, cx: &mut Context<Self>) {
        let source = self.sources[index].clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { source.grant_programs(on) })
                .await;
            this.update(cx, |view, cx| {
                match result {
                    Ok(()) => view.setting_saved(index, cx),
                    Err(error) => {
                        view.action_failed(index, error, "Couldn't change that", cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Shows another source, at its front page.
    pub fn set_source(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.sources.len() || index == self.active {
            return;
        }
        // Keeps what the source being left lists, as it stands now, for when
        // it comes back.
        if let Some(old) = self.infos.get(self.active).map(|info| info.id.clone()) {
            self.source_playlists.save(&old, self.playlists.clone());
        }
        self.active = index;
        let id = self.infos[index].id.clone();
        // Kept so the app opens on the source last used, as `activate` in
        // `sources.go` writes it.
        self.settings.source = id.clone();
        self.settings.save();
        self.dismiss_suggestions();
        self.route = Route::Home;
        self.history.clear();
        self.forward.clear();
        self.note_scrolled();
        self.station_at = 0;
        self.account_open = false;
        let cached = self.source_playlists.get(&id).map(|entry| entry.lists.clone());
        let known = cached.is_some();
        self.playlists = cached.unwrap_or_default();
        self.load_account(cx);
        self.load(cx);
        if !known {
            self.load_playlists(cx);
        }
        cx.notify();
    }

    /// Opens a page, remembering the one before for the back button.
    pub fn go(&mut self, route: Route, cx: &mut Context<Self>) {
        if self.route == route {
            return;
        }
        self.account_open = false;
        self.history.push(std::mem::replace(&mut self.route, route));
        self.forward.clear();
        self.after_navigate(cx);
    }

    /// Shows a page in place, as a tab of one does: nothing to go back to.
    pub(crate) fn show(&mut self, route: Route, cx: &mut Context<Self>) {
        if self.route == route {
            return;
        }
        self.account_open = false;
        self.route = route;
        self.after_navigate(cx);
    }

    fn after_navigate(&mut self, cx: &mut Context<Self>) {
        self.account_open = false;
        self.artist_tab = 0;
        self.note_scrolled();
        self.load(cx);
        cx.notify();
    }

    /// The pointer entering or leaving the daily card fans its covers out
    /// or back in on a spring, as hovering it does in `ui_daily.go`; with
    /// Reduce Motion on, they stay put.
    pub(crate) fn set_daily_hovered(
        &mut self,
        hovered: bool,
        reduce_motion: bool,
        cx: &mut Context<Self>,
    ) {
        if self.daily_hovered == hovered {
            return;
        }
        self.daily_hovered = hovered;
        if reduce_motion {
            self.daily_fan = 0.0;
            self.daily_fan_v = 0.0;
            self.daily_fan_gen += 1;
            cx.notify();
            return;
        }
        self.daily_fan_gen += 1;
        let generation = self.daily_fan_gen;
        let frame = self.frame_interval();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(frame).await;
            let keep = this
                .update(cx, |view, cx| {
                    if view.daily_fan_gen != generation {
                        return false;
                    }
                    let target = if view.daily_hovered { 1.0 } else { 0.0 };
                    if cx.reduce_motion() {
                        view.daily_fan = target;
                        view.daily_fan_v = 0.0;
                        cx.notify();
                        return false;
                    }
                    let dt = view.frame_secs();
                    let (value, velocity) =
                        crate::home::fan_step(view.daily_fan, view.daily_fan_v, target, dt);
                    view.daily_fan = value;
                    view.daily_fan_v = velocity;
                    cx.notify();
                    value != target || velocity != 0.0
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
    }

    /// Takes whether the pointer is over the page's top strip, which shows
    /// the top edge even with nothing under it, as `pageTop` in
    /// `ui_main.go` does.
    pub(crate) fn set_top_hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if self.top_bar_hovered == hovered {
            return;
        }
        self.top_bar_hovered = hovered;
        self.animate_edges(cx);
    }

    /// Fades the page's scroll edges toward what it shows, over 180 ms, as
    /// `edgeShown` in `ui_main.go` animates them.
    pub(crate) fn animate_edges(&mut self, cx: &mut Context<Self>) {
        let (under_top, under_bottom) = self.scroll_edges();
        let target_top = if (under_top || self.top_bar_hovered) && !self.now_playing {
            1.0
        } else {
            0.0
        };
        let target_bottom = if under_bottom && !self.now_playing {
            1.0
        } else {
            0.0
        };
        if self.edge_top == target_top && self.edge_bottom == target_bottom {
            if self.edge_animating {
                self.edge_animating = false;
                self.edge_gen += 1;
            }
            return;
        }
        if cx.reduce_motion() {
            self.edge_top = target_top;
            self.edge_bottom = target_bottom;
            self.edge_animating = false;
            self.edge_gen += 1;
            cx.notify();
            return;
        }
        if self.edge_animating && self.edge_target == (target_top, target_bottom) {
            return;
        }
        self.edge_target = (target_top, target_bottom);
        self.edge_animating = true;
        self.edge_gen += 1;
        let generation = self.edge_gen;
        let frame = self.frame_interval();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(frame).await;
            let keep = this
                .update(cx, |view, cx| {
                    if view.edge_gen != generation {
                        return false;
                    }
                    let (under_top, under_bottom) = view.scroll_edges();
                    let target_top =
                        if (under_top || view.top_bar_hovered) && !view.now_playing {
                            1.0
                        } else {
                            0.0
                        };
                    let target_bottom = if under_bottom && !view.now_playing {
                        1.0
                    } else {
                        0.0
                    };
                    if cx.reduce_motion() {
                        view.edge_top = target_top;
                        view.edge_bottom = target_bottom;
                        view.edge_animating = false;
                        cx.notify();
                        return false;
                    }
                    let dt = view.frame_secs();
                    view.edge_top = edge_step(view.edge_top, target_top, dt);
                    view.edge_bottom = edge_step(view.edge_bottom, target_bottom, dt);
                    let keep = view.edge_top != target_top || view.edge_bottom != target_bottom;
                    if !keep {
                        view.edge_animating = false;
                    }
                    cx.notify();
                    keep
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
    }

    /// Opens Now Playing with its tabs and close button showing, as the
    /// pointer that opened it is in the window.
    pub(crate) fn show_now_playing(&mut self) {
        self.now_playing = true;
        self.np_pointer_in = true;
        self.np_reveal = 1.0;
        self.np_reveal_gen += 1;
    }

    /// Fades Now Playing's tabs and close button in while the pointer is in
    /// the window, and out when it leaves, as `reveal` in
    /// `ui_nowplaying.go` does over 200 ms.
    pub(crate) fn set_np_pointer(&mut self, inside: bool, cx: &mut Context<Self>) {
        if self.np_pointer_in == inside {
            return;
        }
        self.np_pointer_in = inside;
        self.np_move_at = std::time::Instant::now();
        self.np_reveal_gen += 1;
        if inside {
            self.spawn_np_reveal_fade(1.0, cx);
            return;
        }
        // Leaving waits the configured auto-hide delay before fading out; a
        // quick re-entry cancels the pending fade through the generation.
        let delay = self.settings.floating.playback_ui_hide_secs.max(0.0);
        let generation = self.np_reveal_gen;
        cx.notify();
        if delay <= 0.0 {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs_f32(delay))
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.np_reveal_gen == generation && !view.np_pointer_in {
                    view.spawn_np_reveal_fade(0.0, cx);
                }
            });
        })
        .detach();
    }

    /// Fades Now Playing's chrome toward 0 or 1, cancelling older fades.
    pub(crate) fn spawn_np_reveal_fade(&mut self, target: f32, cx: &mut Context<Self>) {
        self.np_reveal_gen += 1;
        let generation = self.np_reveal_gen;
        if cx.reduce_motion() {
            self.np_reveal = target;
            cx.notify();
            return;
        }
        let frame = self.frame_interval();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(frame).await;
            let keep = this
                .update(cx, |view, cx| {
                    if view.np_reveal_gen != generation {
                        return false;
                    }
                    if cx.reduce_motion() {
                        view.np_reveal = target;
                        cx.notify();
                        return false;
                    }
                    view.np_reveal = crate::now_playing::reveal_step(
                        view.np_reveal,
                        target,
                        view.frame_secs(),
                    );
                    cx.notify();
                    view.np_reveal != target
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
    }

    /// Brings the cover in from the side the song changed toward, as the
    /// cover's slide in `ui_cover.go` does: from the right going on, from
    /// the left going back, on a spring to rest.
    pub(crate) fn slide_cover(&mut self, dir: f32, cx: &mut Context<Self>) {
        self.cover_enter_gen += 1;
        if cx.reduce_motion() {
            self.cover_enter = 0.0;
            self.cover_enter_v = 0.0;
            cx.notify();
            return;
        }
        self.cover_enter = dir * 0.5;
        self.cover_enter_v = 0.0;
        let generation = self.cover_enter_gen;
        let frame = self.frame_interval();
        cx.notify();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(frame).await;
            let keep = this
                .update(cx, |view, cx| {
                    if view.cover_enter_gen != generation {
                        return false;
                    }
                    if cx.reduce_motion() {
                        view.cover_enter = 0.0;
                        view.cover_enter_v = 0.0;
                        cx.notify();
                        return false;
                    }
                    let dt = view.frame_secs();
                    let (value, velocity) = crate::now_playing::slide_step(
                        view.cover_enter,
                        view.cover_enter_v,
                        dt,
                    );
                    view.cover_enter = value;
                    view.cover_enter_v = velocity;
                    cx.notify();
                    value != 0.0 || velocity != 0.0
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
    }

    /// Gathers two fingers' travel across the cover, and lets it go once
    /// they rest for `swipeRest`, as the cover's scroll in `ui_cover.go`
    /// flings it to the next song or the one before, or lets it fall back.
    pub(crate) fn swipe_cover(&mut self, swipe: f32, size: f32, cx: &mut Context<Self>) {
        self.cover_swipe = swipe;
        self.cover_swipe_gen += 1;
        let generation = self.cover_swipe_gen;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(140))
                .await;
            this.update(cx, |view, cx| {
                if view.cover_swipe_gen != generation {
                    return;
                }
                let swipe = view.cover_swipe;
                view.cover_swipe = 0.0;
                match crate::now_playing::swipe_release(swipe, size) {
                    crate::now_playing::CoverRelease::Next => view.player.next(),
                    crate::now_playing::CoverRelease::Prev => view.player.prev(),
                    crate::now_playing::CoverRelease::Settle => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Starts the cover's glare fading in or out as the pointer comes onto
    /// it or leaves, over 300 ms as `shine` in `ui_cover.go` does.
    pub(crate) fn set_cover_hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        let target = if hovered { 1.0 } else { 0.0 };
        if (self.cover_shine - target).abs() < 0.001 {
            self.cover_shine = target;
            return;
        }
        self.cover_shine_gen += 1;
        if cx.reduce_motion() {
            self.cover_shine = target;
            cx.notify();
            return;
        }
        let generation = self.cover_shine_gen;
        let frame = self.frame_interval();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(frame).await;
            let keep = this
                .update(cx, |view, cx| {
                    if view.cover_shine_gen != generation {
                        return false;
                    }
                    if cx.reduce_motion() {
                        view.cover_shine = target;
                        cx.notify();
                        return false;
                    }
                    let step = view.frame_secs() / 0.3;
                    if view.cover_shine < target {
                        view.cover_shine = (view.cover_shine + step).min(target);
                    } else {
                        view.cover_shine = (view.cover_shine - step).max(target);
                    }
                    cx.notify();
                    (view.cover_shine - target).abs() > 0.0001
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
    }

    /// Springs the cover back to its place after a short drag is let go, as
    /// the cover's swing in `ui_cover.go` settles it; with Reduce Motion on,
    /// it goes back at once.
    pub(crate) fn settle_cover(
        &mut self,
        offset: f32,
        velocity: f32,
        reduce_motion: bool,
        cx: &mut Context<Self>,
    ) {
        self.cover_spring_gen += 1;
        if reduce_motion || offset.abs() < 0.5 {
            self.cover_spring = None;
            cx.notify();
            return;
        }
        self.cover_spring = Some((offset, velocity));
        let generation = self.cover_spring_gen;
        let frame = self.frame_interval();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(frame).await;
            let keep = this
                .update(cx, |view, cx| {
                    if view.cover_spring_gen != generation {
                        return false;
                    }
                    if cx.reduce_motion() {
                        view.cover_spring = None;
                        cx.notify();
                        return false;
                    }
                    let Some((offset, velocity)) = view.cover_spring else {
                        return false;
                    };
                    let dt = view.frame_secs();
                    let (offset, velocity) =
                        crate::now_playing::settle_step(offset, velocity, dt);
                    view.cover_spring = if offset == 0.0 && velocity == 0.0 {
                        None
                    } else {
                        Some((offset, velocity))
                    };
                    cx.notify();
                    view.cover_spring.is_some()
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
    }

    /// Steps the equalizers toward the spectrum of what plays, and tells
    /// what a row or the daily card's button draws.
    pub(crate) fn row_bars(&self) -> [f32; crate::bars::BARS] {
        self.row_bars.levels()
    }

    pub(crate) fn daily_bars(&self) -> [f32; crate::bars::BARS] {
        self.daily_bars.levels()
    }

    fn step_bars(&mut self) {
        let (levels, live) = self.player.levels();
        let now = std::time::Instant::now();
        self.row_bars.step(now, levels, live);
        self.daily_bars.step(now, levels, live);
        self.scrub_bars.step(now, levels, live);
    }

    /// How loud the low bands of what plays are, from 0 to 1, for the smoke
    /// and glow of the progress bar's playhead, as `bass` in `ui_player.go`.
    pub(crate) fn smoke_bass(&self) -> f32 {
        self.scrub_bars.group(0, 6).clamp(0.0, 1.0)
    }

    /// Whether the page shows content under its top strip and player bar, as
    /// the `pageScroll` watch in `ui_main.go` tells `underTop` and
    /// `underBottom`.
    fn scroll_edges(&self) -> (bool, bool) {
        let offset = -f32::from(self.page_scroll.offset().y);
        let max = f32::from(self.page_scroll.max_offset().y);
        scroll_edges(offset, max, page_extra(&self.route))
    }

    /// A new page starts at its top, as `scrolled` in `ui_main.go` resets
    /// `pageScroll`; while Now Playing covers the page showing, its place
    /// stays.
    fn note_scrolled(&mut self) {
        if self.scrolled.as_ref() != Some(&self.route) {
            self.page_scroll.set_offset(point(px(0.), px(0.)));
            self.scrolled = Some(self.route.clone());
        }
    }

    pub(crate) fn can_go_back(&self) -> bool {
        !self.history.is_empty()
    }

    pub(crate) fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Goes to the page before, as a back button does, or closes Now Playing
    /// first, which covers the pages, as `back` in `ui_main.go` does.
    pub fn back(&mut self, cx: &mut Context<Self>) {
        if self.now_playing {
            self.now_playing = false;
            cx.notify();
            return;
        }
        let Some(previous) = self.history.pop() else {
            return;
        };
        self.forward.push(std::mem::replace(&mut self.route, previous));
        self.after_navigate(cx);
    }

    /// Searches for what was typed, of the kind last searched for.
    pub(crate) fn search(&mut self, query: String, cx: &mut Context<Self>) {
        let query = query.trim().to_string();
        if query.is_empty() {
            return;
        }
        // A search submitted is kept among the searches before.
        self.settings.remember_search(&query);
        self.settings.save();
        self.dismiss_suggestions();
        self.search_open = false;
        let kind = match &self.route {
            Route::Search { kind, .. } => *kind,
            _ => SearchKind::Tracks,
        };
        let route = Route::Search { query, kind };
        // Kept for the sidebar's way back to what was found.
        self.last_search = Some(route.clone());
        if route == self.route {
            self.forget_current_page();
            self.reload_page(cx);
            cx.notify();
            return;
        }
        self.go(route, cx);
    }

    /// Asks the source, once typing pauses, what `query` may be after, as
    /// `suggest` in `ui_suggest.go` does.
    pub(crate) fn suggest(&mut self, query: &str, cx: &mut Context<Self>) {
        if query == self.suggest_query {
            return;
        }
        self.dismiss_suggestions();
        self.suggest_query = query.to_string();
        let source = self.sources[self.active].clone();
        if !source.can("suggest") {
            return;
        }
        self.suggest_generation += 1;
        let generation = self.suggest_generation;
        let query = query.to_string();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(220))
                .await;
            let asked = query.clone();
            let result = cx
                .background_spawn(async move { source.suggest(&asked) })
                .await;
            this.update(cx, |view, cx| {
                // Typed on, or searched since.
                if view.suggest_generation != generation || view.suggest_query != query {
                    return;
                }
                if let Ok(items) = result {
                    view.suggestions = items.into_iter().take(10).collect();
                } else {
                    view.suggestions.clear();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Forgets the suggestions for a search that is no longer being typed.
    pub(crate) fn dismiss_suggestions(&mut self) {
        self.suggest_generation += 1;
        self.suggest_query.clear();
        self.suggestions.clear();
        self.search_highlight = None;
    }

    /// Clears what was typed and the way back to what it found, as
    /// `clearSearch` in `ui_main.go` does.
    pub(crate) fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.last_search = None;
        self.dismiss_suggestions();
        self.search_open = false;
        if matches!(self.route, Route::Search { .. }) && !self.now_playing {
            self.go(Route::Home, cx);
        }
        cx.notify();
    }

    /// Forgets every search before.
    pub(crate) fn clear_search_history(&mut self, cx: &mut Context<Self>) {
        self.settings.clear_search_history();
        self.settings.save();
        self.search_open = false;
        self.search_highlight = None;
        cx.notify();
    }

    /// Takes an option chosen in the search field's list: a search from the
    /// history, a suggestion, the typed query, or forgetting the history.
    pub(crate) fn choose_search(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if key == "clear" {
            self.clear_search_history(cx);
            return;
        }
        let query = if let Some(history) = key.strip_prefix("history:") {
            history.to_string()
        } else if let Some(suggestion) = key.strip_prefix("suggest:") {
            suggestion.to_string()
        } else {
            self.search.read(cx).value().trim().to_string()
        };
        if query.is_empty() {
            return;
        }
        self.search
            .update(cx, |state, cx| state.set_value(query.clone(), window, cx));
        self.search(query, cx);
        cx.notify();
    }

    /// Goes to the page back left, as a forward button does.
    pub fn go_forward(&mut self, cx: &mut Context<Self>) {
        let Some(next) = self.forward.pop() else {
            return;
        };
        self.now_playing = false;
        self.history.push(std::mem::replace(&mut self.route, next));
        self.after_navigate(cx);
    }

    /// Asks the source for its playlists, which the sidebar lists, off the UI
    /// thread like a page, keeping what it listed meanwhile.
    /// A coding agent made or changed a playlist at the source at `index`:
/// forgets what the app kept of that source and reads its playlists again,
/// reloading the playlist page showing if it is the one changed.
    pub(crate) fn library_changed(
        &mut self,
        index: usize,
        playlist: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self.sources.get(index).cloned() else {
            return;
        };
        let Some(info) = self.infos.get(index).cloned() else {
            return;
        };
        if !source.can("playlists") {
            return;
        }
        let id = info.id.clone();
        let showed = self.active == index
            && match &self.page {
                Some(PageData::Playlist(page)) => playlist
                    .as_deref()
                    .map(|want| page.id == want)
                    .unwrap_or(false),
                _ => false,
            };
        self.forget_source_pages(index);
        self.source_playlists.touched(&id, Instant::now());
        self.lists_seq += 1;
        let request = self.lists_seq;
        self.lists_pending.insert(id.clone(), request);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { source.playlists() })
                .await;
            this.update(cx, |view, cx| {
                if view.lists_pending.get(&id).copied() != Some(request) {
                    return;
                }
                view.lists_pending.remove(&id);
                if let Ok(lists) = result {
                    view.source_playlists.put(&id, lists.clone(), Instant::now());
                    if view
                        .infos
                        .get(view.active)
                        .is_some_and(|info| info.id == id)
                    {
                        view.playlists = lists;
                    }
                }
                if showed && view.active == index {
                    view.reload_page(cx);
                } else {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn load_playlists(&mut self, cx: &mut Context<Self>) {
        let index = self.active;
        let Some(source) = self.sources.get(index).cloned() else {
            return;
        };
        if !source.can("playlists") {
            return;
        }
        let Some(id) = self.infos.get(index).map(|info| info.id.clone()) else {
            return;
        };
        self.source_playlists.touched(&id, Instant::now());
        self.lists_seq += 1;
        let request = self.lists_seq;
        self.lists_pending.insert(id.clone(), request);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { source.playlists() })
                .await;
            this.update(cx, |view, cx| {
                if view.lists_pending.get(&id).copied() != Some(request) {
                    return;
                }
                view.lists_pending.remove(&id);
                match result {
                    Ok(lists) => {
                        let now = Instant::now();
                        view.source_playlists.put(&id, lists.clone(), now);
                        if view
                            .infos
                            .get(view.active)
                            .is_some_and(|info| info.id == id)
                        {
                            view.playlists = lists;
                        }
                        cx.notify();
                    }
                    Err(error) => {
                        if let Some(index) = view.infos.iter().position(|info| info.id == id) {
                            let message = view.t("Couldn't load your playlists");
                            let _ = view.problem(index, error, message, cx);
                        }
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Asks anew for what the listener keeps of the active source, as the
    /// window comes back to the front: their playlists, the playlist or liked
    /// songs showing if it is one of them, and what Home shows once it is
    /// old, as `freshen` and `freshenHome` in `ui_main.go` do.
    fn freshen(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.infos.get(self.active).map(|info| info.id.clone()) else {
            return;
        };
        let now = Instant::now();
        if self
            .sources
            .get(self.active)
            .is_some_and(|source| source.can("playlists"))
            && self.source_playlists.is_due(&id, now)
        {
            self.load_playlists(cx);
        }
        if matches!(self.route, Route::Playlist(_) | Route::Liked) {
            if let Some(key) = self.current_page_key() {
                if self.page_cache.is_due(&key, now) {
                    self.start_refresh(key, cx);
                }
            }
        }
        let home = PageKey::new(id, Route::Home);
        if self.page_cache.is_due(&home, now) {
            self.start_refresh(home, cx);
        }
    }

    /// The key of the page showing, or none for the app's own pages.
    fn current_page_key(&self) -> Option<PageKey> {
        if matches!(self.route, Route::Settings | Route::Plugins) {
            return None;
        }
        let info = self.infos.get(self.active)?;
        Some(PageKey::new(info.id.clone(), self.route.clone()))
    }

    /// Keeps the page showing as the app changed it, so it shows so again and
    /// a refresh asked before the change does not undo it.
    fn remember_page(&mut self) {
        let Some(key) = self.current_page_key() else {
            return;
        };
        let Some(page) = &self.page else {
            return;
        };
        self.page_cache.update(&key, page.clone());
    }

    /// Forgets the page showing, for it to be asked for anew instead of shown
    /// as it was.
    fn forget_current_page(&mut self) {
        let Some(key) = self.current_page_key() else {
            return;
        };
        self.page_cache.remove(&key);
        self.pending_loads.remove(&key);
    }

    /// Forgets every page a source answered, as `forget` in `sources.go` does
    /// when its settings, account or library changed.
    fn forget_source_pages(&mut self, index: usize) {
        let Some(info) = self.infos.get(index) else {
            return;
        };
        let id = info.id.clone();
        self.page_cache.remove_source(&id);
        self.pending_loads.retain(|key, _| key.source != id);
    }

    /// Drops what is on its way to the next page of a list, as another page
    /// showing takes its place.
    fn reset_paging(&mut self) {
        self.search_loading = false;
        self.search_error.clear();
        self.saved_albums_loading = false;
        self.saved_albums_error.clear();
        self.liked_loading = false;
        self.liked_error.clear();
        self.episodes_loading = false;
        self.episodes_error.clear();
    }

    /// Shows the page the route names: as it was kept when it is fresh, or
    /// while it is asked for anew, or for the first time when it was not.
    fn load(&mut self, cx: &mut Context<Self>) {
        // The settings and the plugins are the app's own, not pages a source
        // answers.
        if matches!(self.route, Route::Settings | Route::Plugins) {
            self.loading = false;
            self.page = None;
            self.error.clear();
            if self.route == Route::Plugins {
                self.load_accounts(cx);
                self.check_plugin_updates(cx);
            }
            return;
        }
        let Some(key) = self.current_page_key() else {
            return;
        };
        // Whatever was on its way to the page before is another page's now.
        self.reset_paging();
        if let Some(data) = self
            .page_cache
            .get(&key)
            .cloned()
            .or_else(|| self.page_cache.disk_get(&key, Instant::now()))
        {
            self.generation += 1;
            self.loading = false;
            self.error.clear();
            self.page = Some(data);
            self.remember_playlist_cover();
            self.prefetch_missing_covers(cx);
            self.ask_page_likes(cx);
            if self.page_cache.is_due(&key, Instant::now()) {
                self.start_refresh(key, cx);
            }
            return;
        }
        if self.pending_loads.contains_key(&key) {
            // Already on its way: it lands when it comes.
            self.generation += 1;
            self.loading = true;
            self.page = None;
            self.error.clear();
            return;
        }
        self.start_load(key, cx);
    }

    /// Asks the source for the page showing anew, in place of what was kept.
    fn reload_page(&mut self, cx: &mut Context<Self>) {
        if matches!(self.route, Route::Settings | Route::Plugins) {
            self.loading = false;
            self.page = None;
            self.error.clear();
            if self.route == Route::Plugins {
                self.load_accounts(cx);
                self.check_plugin_updates(cx);
            }
            return;
        }
        let Some(key) = self.current_page_key() else {
            return;
        };
        self.forget_current_page();
        self.reset_paging();
        self.start_load(key, cx);
    }

    /// Asks the source for `key`'s page, off the UI thread, and keeps the
    /// answer for when it shows again.
    fn start_load(&mut self, key: PageKey, cx: &mut Context<Self>) {
        self.generation += 1;
        self.load_seq += 1;
        let request = self.load_seq;
        self.pending_loads.insert(key.clone(), request);
        self.loading = true;
        self.page = None;
        self.error.clear();
        let Some(source) = self.sources.get(self.active).cloned() else {
            return;
        };
        let route = key.route.clone();
        cx.spawn(async move |this, cx| {
            // Sources answer from the network or the disk: on a background
            // executor thread, never the UI's.
            let result = cx
                .background_spawn(async move { load_page(source.as_ref(), &route) })
                .await;
            this.update(cx, |view, cx| {
                if view.pending_loads.get(&key).copied() != Some(request) {
                    return;
                }
                view.pending_loads.remove(&key);
                match result {
                    Ok(page) => {
                        let showing = view.current_page_key().as_ref() == Some(&key);
                        let kept = if showing { Some(page.clone()) } else { None };
                        view.page_cache.insert(key.clone(), page, Instant::now());
                        if let Some(page) = kept {
                            view.generation += 1;
                            view.reset_paging();
                            view.loading = false;
                            view.error.clear();
                            view.page = Some(page);
                            view.remember_playlist_cover();
                            view.prefetch_missing_covers(cx);
                            if let Some(needs) = view.needs_setup.get_mut(view.active) {
                                *needs = false;
                            }
                            if let Some(reason) = view.setup_reason.get_mut(view.active) {
                                reason.clear();
                            }
                            // The hearts on it wait on the source, which is
                            // asked once the page is there to point them out.
                            view.ask_page_likes(cx);
                        }
                    }
                    Err(error) => {
                        if view.current_page_key().as_ref() == Some(&key) {
                            let index = view.active;
                            let fallback = load_failed_fallback(&key.route, view.lang);
                            let message = view.problem(index, error, fallback, cx);
                            view.loading = false;
                            if view.current_page_key().as_ref() == Some(&key) {
                                view.page = None;
                                view.error = message;
                            }
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks the source for `key`'s page anew while it stays showing, as a
    /// playlist or a page the source makes up does once it was kept a while.
    fn start_refresh(&mut self, key: PageKey, cx: &mut Context<Self>) {
        // A page of liked songs loading more of its list is not asked for
        // anew until it has, as `freshenLiked` in `ui_pages.go` waits.
        if matches!(key.route, Route::Liked) && self.liked_loading {
            return;
        }
        let Some(rev) = self.page_cache.begin_refresh(&key) else {
            return;
        };
        let Some(index) = self.infos.iter().position(|info| info.id == key.source) else {
            return;
        };
        let Some(source) = self.sources.get(index).cloned() else {
            return;
        };
        let route = key.route.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { load_page(source.as_ref(), &route) })
                .await;
            this.update(cx, |view, cx| {
                let old_liked: Vec<String> = match view.page_cache.get(&key) {
                    Some(PageData::Liked(page)) => {
                        page.tracks.iter().map(|track| track.id.clone()).collect()
                    }
                    _ => Vec::new(),
                };
                let applied = view
                    .page_cache
                    .finish_refresh(&key, rev, result.ok(), Instant::now());
                if applied && matches!(key.route, Route::Liked) {
                    if let Some(PageData::Liked(page)) = view.page_cache.get(&key) {
                        let (now, gone) = liked_changes(&old_liked, &page.tracks);
                        if let Some(liked_index) =
                            view.infos.iter().position(|info| info.id == key.source)
                        {
                            if let Some(map) = view.liked.get_mut(liked_index) {
                                for id in now {
                                    map.insert(id, true);
                                }
                                for id in gone {
                                    map.remove(&id);
                                    if let Some(asked) = view.like_asked.get_mut(liked_index) {
                                        asked.remove(&id);
                                    }
                                }
                            }
                        }
                    }
                }
                if !applied || view.current_page_key().as_ref() != Some(&key) {
                    return;
                }
                let Some(data) = view.page_cache.get(&key).cloned() else {
                    return;
                };
                view.generation += 1;
                view.reset_paging();
                view.loading = false;
                view.error.clear();
                view.page = Some(data);
                view.remember_playlist_cover();
                view.prefetch_missing_covers(cx);
                if let Some(needs) = view.needs_setup.get_mut(view.active) {
                    *needs = false;
                }
                if let Some(reason) = view.setup_reason.get_mut(view.active) {
                    reason.clear();
                }
                view.ask_page_likes(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks the source again for the page showing, as a page that would not
    /// load offers.
    pub(crate) fn retry_page(&mut self, cx: &mut Context<Self>) {
        self.reload_page(cx);
    }

    /// Asks the source for the next page of the songs the listener likes,
    /// which the foot of the list does while there is more, as
    /// `loadLikedPage` in `ui_pages.go` does.
    pub(crate) fn load_more_liked(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.route, Route::Liked) {
            return;
        }
        let Some(PageData::Liked(page)) = &self.page else {
            return;
        };
        if !page.more || self.liked_loading {
            return;
        }
        let offset = page.tracks.len() as i64;
        let generation = self.generation;
        self.liked_loading = true;
        self.liked_error.clear();
        cx.notify();
        let source = self.sources[self.active].clone();
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_spawn(async move { source.liked(offset) })
                .await;
            this.update(cx, |view, cx| {
                if view.generation != generation {
                    return;
                }
                view.liked_loading = false;
                match answer {
                    Ok(more) => {
                        // A server can claim more while sending none.
                        let next = more.more && !more.tracks.is_empty();
                        if let Some(PageData::Liked(page)) = &mut view.page {
                            page.tracks.extend(more.tracks);
                            page.more = next;
                        }
                        view.remember_page();
                        view.ask_page_likes(cx);
                    }
                    Err(error) => {
                        let index = view.active;
                        let message = view.t("Couldn't load your liked songs");
                        let problem = view.problem(index, error, message, cx);
                        view.liked_error = problem;
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks the source for the next page of the episodes the podcast its page
    /// shows has, as `loadEpisodes` in `ui_podcast.go` does.
    pub(crate) fn load_more_episodes(&mut self, cx: &mut Context<Self>) {
        let Route::Show(id) = self.route.clone() else {
            return;
        };
        let Some(PageData::Show(page)) = &self.page else {
            return;
        };
        if !page.more || self.episodes_loading {
            return;
        }
        let offset = page.episodes.len() as i64;
        let generation = self.generation;
        self.episodes_loading = true;
        self.episodes_error.clear();
        cx.notify();
        let source = self.sources[self.active].clone();
        cx.spawn(async move |this, cx| {
            let sent = id.clone();
            let answer = cx
                .background_spawn(async move { source.show(&sent, offset) })
                .await;
            this.update(cx, |view, cx| {
                if view.generation != generation {
                    return;
                }
                view.episodes_loading = false;
                match answer {
                    Ok(more) => {
                        // A server can claim more while sending none.
                        let next = more.more && !more.episodes.is_empty();
                        if let Some(PageData::Show(page)) = &mut view.page {
                            page.episodes.extend(more.episodes);
                            page.more = next;
                        }
                        view.remember_page();
                        view.ask_page_likes(cx);
                    }
                    Err(error) => {
                        let index = view.active;
                        let message = view.t("Couldn't load this podcast");
                        let problem = view.problem(index, error, message, cx);
                        view.episodes_error = problem;
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks the source for the next page of the albums the listener saved,
    /// which the foot of the list does while there is more, as
    /// `loadSavedAlbums` in `ui_album.go` does.
    pub(crate) fn load_more_saved_albums(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.route, Route::SavedAlbums) {
            return;
        }
        let Some(PageData::SavedAlbums(page)) = &self.page else {
            return;
        };
        if !page.more || self.saved_albums_loading {
            return;
        }
        let offset = page.albums.len() as i64;
        let generation = self.generation;
        self.saved_albums_loading = true;
        self.saved_albums_error.clear();
        cx.notify();
        let source = self.sources[self.active].clone();
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_spawn(async move { source.saved_albums(offset) })
                .await;
            this.update(cx, |view, cx| {
                if view.generation != generation {
                    return;
                }
                view.saved_albums_loading = false;
                match answer {
                    Ok(more) => {
                        // A server can claim more while sending none.
                        let next = more.more && !more.albums.is_empty();
                        if let Some(PageData::SavedAlbums(page)) = &mut view.page {
                            page.albums.extend(more.albums);
                            page.more = next;
                        }
                        view.remember_page();
                    }
                    Err(error) => {
                        let index = view.active;
                        let message = view.t("Couldn't load your albums");
                        let problem = view.problem(index, error, message, cx);
                        view.saved_albums_error = problem;
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks the source for the page after the search showing, which the foot
    /// of its list does while there is more.
    pub(crate) fn load_more_search(&mut self, cx: &mut Context<Self>) {
        let Route::Search { query, kind } = self.route.clone() else {
            return;
        };
        let Some(PageData::Search(result)) = &self.page else {
            return;
        };
        if !result.more || self.search_loading {
            return;
        }
        let offset = result.len() as i64;
        self.search_loading = true;
        self.search_error.clear();
        // The page showing, so an answer to it lands only on it.
        let generation = self.generation;
        let source = self.sources[self.active].clone();
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_spawn(async move { source.search(&query, kind, offset) })
                .await;
            this.update(cx, |view, cx| {
                if view.generation != generation {
                    return;
                }
                view.search_loading = false;
                match answer {
                    Ok(more) => {
                        // A server can claim more while sending none.
                        let next = more.more && more.len() > 0;
                        if let Some(PageData::Search(result)) = &mut view.page {
                            result.tracks.extend(more.tracks);
                            result.albums.extend(more.albums);
                            result.artists.extend(more.artists);
                            result.playlists.extend(more.playlists);
                            result.shows.extend(more.shows);
                            result.more = next;
                        }
                        view.remember_page();
                        // The songs that just came are asked about too.
                        view.ask_page_likes(cx);
                    }
                    Err(error) => {
                        let index = view.active;
                        let message = view.t("The search failed");
                        let problem = view.problem(index, error, message, cx);
                        view.search_error = problem;
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

fn load_page(
    source: &dyn Source,
    route: &Route,
) -> Result<PageData, jiyin_core::SourceError> {
    match route {
        Route::Home => {
            let page = match source.home() {
                Ok(page) => page,
                Err(error) if error.kind() == SourceErrorKind::Unsupported => Browse::default(),
                Err(error) => return Err(error),
            };
            Ok(PageData::Browse(home_lists(source, page)))
        }
        Route::Browse(page) => source.browse(page).map(PageData::Browse),
        Route::Liked => source.liked(0).map(|mut page| {
            page.more = page.more && !page.tracks.is_empty();
            PageData::Liked(page)
        }),
        Route::SavedAlbums => source.saved_albums(0).map(|mut page| {
            page.more = page.more && !page.albums.is_empty();
            PageData::SavedAlbums(page)
        }),
        Route::Stations => source.stations().map(PageData::Stations),
        Route::Shows => source.shows().map(PageData::Shows),
        Route::Show(id) => source.show(id, 0).map(|mut page| {
            page.more = page.more && !page.episodes.is_empty();
            PageData::Show(page)
        }),
        Route::Album(id) => source.album(id).map(PageData::Album),
        Route::Artist(id) => source.artist(id).map(PageData::Artist),
        Route::Playlist(id) => source.playlist(id).map(PageData::Playlist),
        Route::Search { query, kind } => source.search(query, *kind, 0).map(PageData::Search),
        // Never asked of a source: the settings and the plugins have no page
        // to fetch.
        Route::Settings | Route::Plugins => Err(jiyin_core::SourceError::message(
            "the settings and plugins are not a page of the source",
        )),
    }
}

/// What Home shows when the source makes up none of it: what it played lately
/// and its playlists, as `homePage` in `ui_pages.go` falls back.
fn home_lists(source: &dyn Source, page: Browse) -> Browse {
    if !page.sections.is_empty() {
        return page;
    }
    let mut sections = Vec::new();
    if let Ok(recent) = source.recent() {
        if !recent.is_empty() {
            sections.push(Section {
                title: Some("Recently Played".into()),
                tracks: recent,
                ..Section::default()
            });
        }
    }
    if let Ok(playlists) = source.playlists() {
        if !playlists.is_empty() {
            sections.push(Section {
                title: Some("Playlists".into()),
                playlists,
                ..Section::default()
            });
        }
    }
    Browse { sections, ..page }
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
fn plugin_failure(view: &AppView, error: &jiyin_plugin::InstallError) -> String {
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

/// What a page that would not load says first, by what it is, as the messages
/// `problem` in `sources.go` is given say it.
fn load_failed_fallback(route: &Route, lang: crate::settings::Language) -> &'static str {
    match route {
        Route::Album(_) => i18n::tr(lang, "Couldn't load this album"),
        Route::Artist(_) => i18n::tr(lang, "Couldn't load this artist"),
        Route::Playlist(_) => i18n::tr(lang, "Couldn't load this playlist"),
        Route::Show(_) => i18n::tr(lang, "Couldn't load this podcast"),
        Route::Shows => i18n::tr(lang, "Couldn't load your podcasts"),
        Route::Stations => i18n::tr(lang, "Couldn't load the stations"),
        Route::Liked => i18n::tr(lang, "Couldn't load your liked songs"),
        Route::SavedAlbums => i18n::tr(lang, "Couldn't load your albums"),
        Route::Search { .. } => i18n::tr(lang, "The search failed"),
        _ => i18n::tr(lang, "Couldn't load this page"),
    }
}

fn station_feed(
    source: Arc<dyn Source>,
    id: String,
    failures: Arc<std::sync::Mutex<Vec<jiyin_player::PlaybackFailure>>>,
) -> jiyin_player::Feed {
    let source_id = source.info().id;
    Arc::new(move |got| {
        let mut tracks: Vec<Track> = Vec::new();
        for _ in 0..3 {
            if !tracks.is_empty() {
                break;
            }
            match source.station_next(&id) {
                Ok(more) => tracks = more.into_iter().filter(|track| !track.unavailable).collect(),
                Err(error) => {
                    if let Ok(mut queue) = failures.lock() {
                        queue.push(jiyin_player::PlaybackFailure {
                            source: source_id.clone(),
                            kind: error.kind(),
                            reason: error.reason_text().to_string(),
                        });
                    }
                    break;
                }
            }
        }
        got(tracks);
    })
}

/// Picks up where playback was left, and answers what was read, so it is not
/// written back unchanged.
fn restore_session(player: &Player, path: &Path) -> String {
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
fn write_session_file(path: &Path, json: &str) -> bool {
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
fn subscribe_search(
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
fn stage_fast(snapshot: &jiyin_player::Snapshot) -> bool {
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
/// content and its sidebar, the text over them, and the accent red.
fn paint_mygo_theme(theme: &mut Theme, dark: bool) {
    let (background, sidebar, foreground, muted, _faint, hairline, hover, press, accent) = if dark {
        (
            colour(0x141416),
            colour(0x1c1c1f),
            colour(0xf5f5f7),
            translucent(0xeb, 0xeb, 0xf5, 0.56),
            translucent(0xeb, 0xeb, 0xf5, 0.30),
            translucent(0xff, 0xff, 0xff, 0.07),
            translucent(0xff, 0xff, 0xff, 0.06),
            translucent(0xff, 0xff, 0xff, 0.10),
            colour(0xff6b61),
        )
    } else {
        (
            colour(0xffffff),
            colour(0xf4f4f6),
            colour(0x1d1d1f),
            translucent(0x3c, 0x3c, 0x43, 0.62),
            translucent(0x3c, 0x3c, 0x43, 0.32),
            translucent(0x00, 0x00, 0x00, 0.07),
            translucent(0x00, 0x00, 0x00, 0.04),
            translucent(0x00, 0x00, 0x00, 0.08),
            colour(0xe8483f),
        )
    };
    let on_accent = colour(0xffffff);
    let accent_hover = if dark { shade(accent, 1.15) } else { shade(accent, 0.90) };
    let accent_active = if dark { shade(accent, 0.85) } else { shade(accent, 0.80) };

    theme.background = background;
    theme.foreground = foreground;
    theme.muted = hover;
    theme.muted_foreground = muted;
    theme.border = hairline;
    theme.ring = accent;
    theme.selection = Hsla { a: 0.3, ..accent };

    theme.secondary = hover;
    theme.secondary_hover = hover;
    theme.secondary_active = press;
    theme.secondary_foreground = foreground;
    theme.button = press;
    theme.button_hover = press;
    theme.button_active = press;

    theme.primary = accent;
    theme.primary_foreground = on_accent;
    theme.primary_hover = accent_hover;
    theme.primary_active = accent_active;
    theme.accent = accent;
    theme.accent_foreground = on_accent;
    theme.button_primary = accent;
    theme.button_primary_hover = accent_hover;
    theme.button_primary_active = accent_active;
    theme.button_primary_foreground = on_accent;

    theme.sidebar = sidebar;
    theme.sidebar_foreground = foreground;
    theme.sidebar_border = hairline;
    theme.sidebar_accent = press;
    theme.sidebar_accent_foreground = accent;
    theme.sidebar_primary = accent;

    theme.input = if dark { hover } else { colour(0xf2f2f4) };
        theme.radius = px(8.);
    theme.radius_lg = px(12.);
}

fn colour(hex: u32) -> Hsla {
    Hsla::from(Rgba {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a: 1.0,
    })
}

fn translucent(r: u32, g: u32, b: u32, a: f32) -> Hsla {
    Hsla::from(Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    })
}

/// The same color, darker below 1 and lighter above it.
fn shade(color: Hsla, factor: f32) -> Hsla {
    let rgb = color.to_rgb();
    Hsla::from(Rgba {
        r: (rgb.r * factor).clamp(0.0, 1.0),
        g: (rgb.g * factor).clamp(0.0, 1.0),
        b: (rgb.b * factor).clamp(0.0, 1.0),
        a: rgb.a,
    })
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let perf_t0 = perf_on().then(std::time::Instant::now);
        crate::lazy::bind_view(cx.entity().downgrade());
        if self.now_playing != self.now_anim_open {
            self.now_anim_open = self.now_playing;
            self.start_now_animation(cx);
        }
        if !self.pending_plugins.is_empty() {
            let pending: Vec<String> = self.pending_plugins.drain(..).collect();
            for id in pending {
                self.adopt_plugin(&id, window, cx);
            }
        }
        self.step_bars();
        // Full-window Folia stage: once the host confirms it covers the client
        // area, this window turns transparent so the untouched GPUI chrome is
        // composited over the native WebView2 canvas below. Anywhere else it
        // returns to an opaque window so desktop pixels never show through.
        let want_transparent = self.folia_full_visible();
        let heavy_live = self.folia_stage_active()
            && self.settings.floating.heavy_stage
            && crate::style_pack::stage_available()
            && self.window_visible
            && !crate::folia_stage::window_minimized(self.main_hwnd)
            && self.now_playing;
        // Composition mode is fixed to Transparent for the window's whole life
        // (set in WindowOptions at creation). Toggling it at runtime made the
        // GPUI/DWM surface flash white while WebView2 was booting or when
        // leaving the heavy stage. `main_transparent` now only decides whether
        // the root paints its opaque theme background or lets the host show.
        let was_transparent = self.main_transparent;
        if want_transparent && !was_transparent && !self.heavy_host_revealed {
            self.heavy_veil_since = Some(std::time::Instant::now());
        }
        self.transparent_appearance = true;
        self.main_transparent = want_transparent;
        let _ = heavy_live;
        // WebView2 does not paint its first frame until its window is actually
        // unoccluded, so uncovering a new host briefly shows WebView2's white
        // default surface (~150 ms). Paint the theme background over the stage
        // as a native veil while that first frame arrives, then fade it out;
        // the native top bar/tabs/transport stay drawn above it the whole time.
        let veil_alpha = if self.main_transparent {
            if let Some(t) = self.heavy_veil_since {
                let e = t.elapsed().as_secs_f32();
                if e < 0.12 {
                    Some(1.0)
                } else if e < 0.32 {
                    Some((1.0 - (e - 0.12) / 0.20).clamp(0.0, 1.0))
                } else {
                    self.heavy_veil_since = None;
                    self.heavy_host_revealed = true;
                    None
                }
            } else {
                None
            }
        } else {
            self.heavy_veil_since = None;
            None
        };
        // The main window stays borderless for its whole lifetime (applied at
        // creation), so entering/leaving the heavy stage never changes window
        // style or client geometry. The corner preference is a global window
        // look: rounded or square on every page, including the heavy stage.
        let round = self.settings.floating.window_round_corners;
        if self.stage_round_applied != Some(round) {
            jiyin_platform::set_stage_round(self.main_hwnd, round);
            self.stage_round_applied = Some(round);
        }
        // The component Root surface normally paints an opaque theme
        // background; let this window's root go unpainted while the full
        // window Folia canvas is visible below it. Root's style plugin runs
        // before child views render, so a change schedules one more frame.
        // Keep the root surface unpainted for the whole lifetime: in opaque mode
        // the root div below paints the full theme background itself; in heavy
        // stage mode that div turns transparent/veil and lets Folia show through.
        // Never toggling the surface flag removes the one-frame white clear that
        // happened every time the main window entered/left the heavy stage.
        gpui_kit::base::set_root_surface_transparent(window, true);
        let theme = cx.theme().clone();
        // Once Now Playing covers the window all the way and rests in place,
        // the page and the sidebar under it are not built, and show again
        // where they were scrolled when it closes, as `TestCoveredPageKeepsItsPlace`
        // in `covered_test.go` checks; pulled or held it does not cover them,
        // so they show under it as it moves.
        let covered = np_covers(self.now_playing, self.now_t, self.now_pull, self.now_held);
        let (under_top, under_bottom) = self.scroll_edges();
        self.scroll_edges = (under_top, under_bottom);
        let ui_font = crate::fonts::ui();
        // The stage veil must always be Now Playing's near-black, never the
        // app theme background: with a light system theme that made the
        // "anti-flash" cover itself a bright white flash over Folia.
        let stage_veil = Hsla::from(Rgba {
            r: 0x0b as f32 / 255.0,
            g: 0x0b as f32 / 255.0,
            b: 0x0d as f32 / 255.0,
            a: 1.0,
        });
        let root_bg = if self.main_transparent {
            veil_alpha.map(|a| stage_veil.opacity(a.clamp(0.0, 1.0)))
        } else {
            Some(theme.background)
        };
        let mut root = v_flex()
            .relative()
            .size_full()
            .when_some(root_bg, |r, color| r.bg(color))
            .font_family(if ui_font.family.is_empty() {
                theme.font_family.clone()
            } else {
                ui_font.family.clone()
            })
            .font_weight(ui_font.font_weight())
            // A click anywhere that is not an input puts the keyboard focus
            // away, so a field does not keep its focus ring after editing.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, window, cx| window.blur(cx)),
            )
            // While a seek bar is held, keep following the pointer across the
            // whole window; releasing outside the slim bar still finishes the
            // scrub instead of leaving it stuck or dropping the drag.
            .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, cx| {
                if view.scrub.is_some() && event.dragging() {
                    if let Some(ratio) = crate::player_bar::scrub_ratio_at(event.position) {
                        view.scrub = Some(ratio);
                        cx.notify();
                    }
                }
            }))
            .capture_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if view.handle_shortcut(event, window, cx) {
                    cx.stop_propagation();
                }
            }))
            // The side buttons of a mouse go back and forward, as `back` and
            // `goForward` in `ui_main.go` do.
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|view, _, _, cx| view.back(cx)),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|view, _, _, cx| view.go_forward(cx)),
            )
            // A click anywhere outside the search field and the list under it
            // folds the list away, as clicking away from a combobox does.
            .on_mouse_up(MouseButton::Left, cx.listener(|view, event: &MouseUpEvent, _, cx| {
                if view.scrub.is_some() {
                    crate::player_bar::finish_scrub(view, cx);
                }
                let at = event.position;
                let mut changed = false;
                // A click anywhere outside the search field and the list under
                // it folds the list away, as clicking away from a combobox
                // does.
                if view.search_open {
                    if let Some(bounds) = view.search_bounds {
                        let left = bounds.origin.x;
                        let top = bounds.origin.y;
                        let in_field = at.x >= left
                            && at.x <= left + bounds.size.width
                            && at.y >= top
                            && at.y <= top + bounds.size.height;
                        let in_list = at.x >= left
                            && at.x <= left + px(292.)
                            && at.y >= top
                            && at.y <= top + px(460.);
                        if !in_field && !in_list {
                            view.search_open = false;
                            view.search_highlight = None;
                            changed = true;
                        }
                    }
                }
                // The same for the menus that hang off the sidebar: the one
                // choosing a source, and the account's.
                if view.source_open {
                    if let Some(bounds) = view.source_bounds {
                        let in_area = at.x >= bounds.origin.x
                            && at.x <= bounds.origin.x + px(220.)
                            && at.y >= bounds.origin.y
                            && at.y <= bounds.bottom() + px(220.);
                        if !in_area {
                            view.source_open = false;
                            changed = true;
                        }
                    }
                }
                if view.account_open {
                    let in_area = at.x <= px(240.) && at.y >= px(600.);
                    if !in_area {
                        view.account_open = false;
                        changed = true;
                    }
                }
                if changed {
                    cx.notify();
                }
            }))
            .when(self.main_transparent, |root| {
                if let Some(a) = veil_alpha {
                    root.child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .bg(theme.tokens.background.opacity(a.clamp(0.0, 1.0))),
                    )
                } else {
                    root
                }
            })
            .when(!covered, |root| {
                root.child(
                    h_flex()
                        .flex_1()
                        .min_h_0()
                        .child(sidebar::render(self, cx))
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .child(home::render(self, window, cx))
                                // While content scrolls under the strip and
                                // the player bar, a fade softens it where it
                                // goes under, as MyGo's glass edges do.
                                .when(self.edge_top > 0.0 && !self.now_playing, |panel| {
                                    panel.child(
                                        div()
                                            .absolute()
                                            .top(px(TOP_BAR_HEIGHT))
                                            .left_0()
                                            .right_0()
                                            .h(px(18.))
                                            .opacity(self.edge_top)
                                            .bg(linear_gradient(
                                                180.,
                                                linear_color_stop(theme.background, 0.),
                                                linear_color_stop(theme.background.opacity(0.), 1.),
                                            )),
                                    )
                                })
                                .when(self.edge_bottom > 0.0 && !self.now_playing, |panel| {
                                    panel.child(
                                        div()
                                            .absolute()
                                            .bottom(px(crate::PLAYER_BAR_HEIGHT))
                                            .left_0()
                                            .right_0()
                                            .h(px(18.))
                                            .opacity(self.edge_bottom)
                                            .bg(linear_gradient(
                                                180.,
                                                linear_color_stop(theme.background.opacity(0.), 0.),
                                                linear_color_stop(theme.background, 1.),
                                            )),
                                    )
                                })
                                // The strip over the page, and the player under
                                // it, float over what scrolls: the content goes
                                // under both, as MyGo draws them. Now Playing
                                // covers the strip, so it is not drawn under it:
                                // its window buttons would answer before the
                                // view's own.
                                .when(!self.now_playing, |panel| {
                                    panel.child(page_top(self, window, cx))
                                })
                                .child(player_bar::render(self, cx)),
                        ),
                )
            })
            .when(self.now_playing || self.now_t > 0.0, |root| {
                root.child(now_playing::render(self, window, cx))
            });
        if self.naming.is_some() {
            root = root.child(naming_dialog(self, &theme, cx));
        }
        if self.plugin_dialog_open {
            root = root.child(plugin_install_dialog(self, &theme, cx));
        }
        if self.plugin_detail.is_some() {
            root = root.child(plugin_detail_dialog(self, window, &theme, cx));
        }
        if self.deleting_plugin.is_some() {
            root = root.child(deleting_plugin_dialog(self, &theme, cx));
        }
        if self.deleting.is_some() {
            root = root.child(deleting_dialog(self, &theme, cx));
        }
        if self.sign_in.is_some() {
            root = root.child(sign_in_dialog(self, &theme, cx));
        }
        if let Some(message) = self.toast.clone() {
            root = root.child(
                div()
                    .id("toast")
                    .absolute()
                    .bottom(px(crate::PLAYER_BAR_HEIGHT + 18.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .max_w(px(620.))
                            .px(px(16.))
                            .py(px(9.))
                            .rounded_full()
                            .bg(theme.foreground)
                            .text_color(theme.background)
                            .text_size(px(13.))
                            .font_semibold()
                            .shadow_lg()
                            .child(message),
                    ),
            );
        }
        if let Some(started) = perf_t0 {
            perf_log(started.elapsed());
        }
        root.into_any_element()
    }
}

/// Whether frame timings are being written to the error stream, asked once.
fn perf_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("JIYIN_PERF").is_some())
}

/// Adds one view build's time and tells every so often how the last stretch
/// went, so a stutter can be traced to the tree being built or to the
/// painting after it.
fn perf_log(elapsed: std::time::Duration) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    static TOTAL_US: AtomicU64 = AtomicU64::new(0);
    static MAX_US: AtomicU64 = AtomicU64::new(0);
    let micros = elapsed.as_micros() as u64;
    TOTAL_US.fetch_add(micros, Ordering::Relaxed);
    MAX_US.fetch_max(micros, Ordering::Relaxed);
    if FRAMES.fetch_add(1, Ordering::Relaxed) % 60 == 59 {
        let total = TOTAL_US.swap(0, Ordering::Relaxed);
        let max = MAX_US.swap(0, Ordering::Relaxed);
        eprintln!(
            "[perf] 60 renders avg={:.2}ms max={:.2}ms",
            total as f64 / 60_000.0,
            max as f64 / 1000.0
        );
    }
}

/// The dialog asking for a playlist's name, as `playlistNameDialog` in
/// `ui_playlistedit.go` draws it: a panel over a dimmed window.
fn naming_dialog(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let Some(naming) = view.naming.clone() else {
        return div().into_any_element();
    };
    let title = if naming.rename.is_some() {
        view.t("Rename Playlist")
    } else {
        view.t("New Playlist")
    };
    let label = view.t("Playlist Name");
    let cancel = view.t("Cancel");
    let submit = if naming.rename.is_some() {
        view.t("Save")
    } else if naming.busy {
        view.t("Creating…")
    } else {
        view.t("Create")
    };
    let blank = view.naming_input.read(cx).value().trim().is_empty();
    let disabled = blank || naming.busy;
    let panel = v_flex()
        .id("playlist-name")
        .w(px(360.))
        .p(px(24.))
        .gap(px(16.))
        .rounded(px(18.))
        .bg(theme.background)
        .border_1()
        .border_color(theme.border)
        .shadow(vec![
            BoxShadow::new(px(0.), px(24.), crate::sidebar::ink(0, 0, 0, 0.4))
                .blur_radius(px(60.))
                .spread_radius(px(-12.)),
        ])
        .occlude()
        .capture_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                view.close_naming(cx);
                cx.stop_propagation();
            }
        }))
        .child(
            div()
                .text_size(px(17.))
                .font_bold()
                .text_color(theme.foreground)
                .child(title),
        )
        .child(
            v_flex()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_medium()
                        .text_color(theme.muted_foreground)
                        .child(label),
                )
                .child(
                    div().h(px(32.)).w_full().rounded(px(8.)).border_1()
                        .border_color(theme.border).bg(theme.muted)
                        .flex().items_center().px(px(8.))
                        .child(
                            Input::new(&view.naming_input)
                                .appearance(false)
                                .bordered(false)
                                .focus_bordered(false)
                                .w_full()
                                .text_size(px(14.)),
                        ),
                ),
        )
        .child(
            h_flex()
                .justify_end()
                .gap(px(10.))
                .mt(px(2.))
                .child(dialog_button(
                    "playlist-name-cancel",
                    cancel,
                    false,
                    false,
                    theme,
                    cx,
                    |view, cx| view.close_naming(cx),
                ))
                .child(dialog_button(
                    "playlist-name-submit",
                    submit,
                    true,
                    disabled,
                    theme,
                    cx,
                    |view, cx| view.submit_playlist_name(cx),
                )),
        );
    div()
        .id("dialog-backdrop")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(crate::sidebar::ink(0, 0, 0, 0.35))
        .occlude()
        .child(panel)
        .into_any_element()
}

/// The dialog asking about a plugin on its way in, as `installDialog` in
/// `plugin_install.go` draws it: one downloaded or read and not yet allowed,
/// with where it came from and what it asks for; a field to type a GitHub
/// repository in; or one from this computer being opened.
fn plugin_detail_dialog(
    view: &AppView,
    window: &mut Window,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let Some(detail) = view.plugin_detail.clone() else {
        return div().into_any_element();
    };
    let zh = view.lang == Language::Chinese;
    let installed = match detail.kind {
        1 => view.sources.iter().any(|source| {
            source
                .origin_repo()
                .is_some_and(|repo| repo.eq_ignore_ascii_case(&detail.repo))
                || source.info().id.eq_ignore_ascii_case(&detail.id)
                || detail.repo.ends_with(&format!("/{}", source.info().id))
        }),
        2 => crate::style_pack::is_installed(&detail.id),
        4 => crate::style_pack::is_installed(&detail.id),
        _ => crate::folia_mods::installed_mods().iter().any(|m| m.id == detail.id),
    };
    let busy = match detail.kind {
        1 => view.plugin_installing.is_some(),
        2 => view.pack_busy.as_deref() == Some(detail.id.as_str()),
        4 => view.pack_busy.as_deref() == Some(detail.id.as_str()),
        _ => view.folia_mod_busy.as_deref() == Some(detail.id.as_str()),
    };
    let mut panel = v_flex()
        .id("plugin-detail")
        .w(px(560.))
        .max_h(px(720.))
        .p(px(24.))
        .gap(px(12.))
        .rounded(px(18.))
        .bg(theme.background)
        .border_1()
        .border_color(theme.border)
        .shadow(vec![
            BoxShadow::new(px(0.), px(24.), crate::sidebar::ink(0, 0, 0, 0.4))
                .blur_radius(px(60.))
                .spread_radius(px(-12.)),
        ])
        .occlude()
        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.stop_propagation()))
        .capture_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                view.plugin_detail = None;
                cx.notify();
                cx.stop_propagation();
            }
        }));
    if !detail.cover.is_empty() {
        // Panel is 560 wide with 24 padding on each side: 512 logical px.
        // Pass the real drawn size × DPI; `artwork` then applies the global
        // cover-quality percentage and the shared lazy/thumbnail pipeline.
        panel = panel.child(
            div()
                .w_full()
                .h(px(210.))
                .flex_shrink_0()
                .rounded(px(12.))
                .overflow_hidden()
                .bg(theme.muted)
                .child({
                    let dpi = window.scale_factor();
                    let requested = ((512. * dpi.max(1.0)).ceil() as u32).clamp(24, 2048);
                    crate::lazy::art(
                        "plugin-detail-cover",
                        &detail.cover,
                        requested,
                        crate::lazy::ArtSize::Full,
                        |src| {
                            img(src)
                                .size_full()
                                .object_fit(ObjectFit::Cover)
                                .into_any_element()
                        },
                    )
                }),
        );
    }
    let kind_label = match detail.kind {
        1 => if zh { "音源 / 脚本插件" } else { "Audio / Script plugin" },
        2 => if zh { "美化插件" } else { "Beautify plugin" },
        4 => if zh { "舞台组件" } else { "Stage runtime component" },
        _ => if zh { "舞台样式插件" } else { "Stage style mod" },
    };
    let meta = if detail.version.trim().is_empty() {
        format!("{} · {}", kind_label, detail.author)
    } else {
        format!("{} · {} · v{}", kind_label, detail.author, detail.version)
    };
    panel = panel.child(
        v_flex()
            .w_full()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(19.))
                    .font_bold()
                    .text_color(theme.foreground)
                    .child(detail.name.clone()),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(theme.muted_foreground)
                    .child(meta),
            ),
    );
    let description = if detail.description.trim().is_empty() {
        if zh { "暂无简介".to_string() } else { "No description".to_string() }
    } else {
        detail.description.clone()
    };
    panel = panel.child(
        div()
            .id("plugin-detail-description")
            .w_full()
            .max_h(px(250.))
            .overflow_y_scroll()
            .child(
                div()
                    .w_full()
                    .text_size(px(13.5))
                    .line_height(relative(1.6))
                    .text_color(theme.foreground)
                    .child(description),
            ),
    );
    if !detail.links.is_empty() {
        let mut links_col = v_flex().w_full().gap(px(5.));
        for (label, url) in detail.links.clone() {
            if url.trim().is_empty() {
                continue;
            }
            let target = url.clone();
            links_col = links_col.child(
                h_flex()
                    .id(SharedString::from(format!("plugin-detail-link-{}", label)))
                    .w_full()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.75))
                    .on_click(move |_, _, _| {
                        let _ = jiyin_platform::open_url(&target);
                    })
                    .child(
                        div()
                            .flex_shrink_0()
                            .px(px(7.))
                            .py(px(2.))
                            .rounded(px(5.))
                            .bg(theme.muted)
                            .text_size(px(11.5))
                            .text_color(theme.muted_foreground)
                            .child(label),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.5))
                            .text_color(theme.primary)
                            .child(url),
                    ),
            );
        }
        panel = panel.child(
            v_flex()
                .w_full()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_semibold()
                        .text_color(theme.muted_foreground)
                        .child(if zh { "链接" } else { "Links" }),
                )
                .child(links_col),
        );
    }
    let mut buttons = h_flex().w_full().justify_end().gap(px(10.)).mt(px(4.));
    buttons = buttons.child(
        Button::new("plugin-detail-cancel")
            .label(SharedString::from(if zh { "关闭" } else { "Close" }))
            .ghost()
            .on_click(cx.listener(|view, _, _, cx| {
                view.plugin_detail = None;
                cx.notify();
            })),
    );
    if installed {
        buttons = buttons.child(
            div()
                .h(px(36.))
                .px(px(18.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme.muted)
                .text_size(px(14.))
                .font_semibold()
                .text_color(theme.muted_foreground)
                .child(if zh { "已安装" } else { "Installed" }),
        );
    } else {
        let kind = detail.kind;
        let id = detail.id.clone();
        let repo = detail.repo.clone();
        let label = if busy {
            if zh { "下载中…" } else { "Downloading…" }
        } else if zh {
            "安装"
        } else {
            "Install"
        };
        buttons = buttons.child(
            Button::new("plugin-detail-install")
                .label(SharedString::from(label))
                .primary()
                .disabled(busy)
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.plugin_detail = None;
                    match kind {
                        1 => view.install_plugin(&repo, window, cx),
                        2 => view.pack_download(&id, cx),
                        4 => view.pack_download(&id, cx),
                        _ => view.folia_mod_install(id.clone(), cx),
                    }
                })),
        );
    }
    panel = panel.child(buttons);
    div()
        .id("plugin-detail-backdrop")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(crate::sidebar::ink(0, 0, 0, 0.35))
        .occlude()
        .on_click(cx.listener(|view, _, _, cx| {
            view.plugin_detail = None;
            cx.notify();
        }))
        .child(panel)
        .into_any_element()
}

fn plugin_install_dialog(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let lang = view.lang;
    let cancel = view.t("Cancel");
    let busy = view.plugin_installing.is_some();
    let heading = |text: String| {
        div()
            .text_size(px(17.))
            .font_bold()
            .text_color(theme.foreground)
            .child(text)
    };
    let notice = |text: String| {
        div()
            .text_size(px(13.))
            .line_height(px(19.))
            .text_color(theme.muted_foreground)
            .child(text)
    };
    let mut panel = v_flex()
        .id("plugin-install")
        .w(px(380.))
        .p(px(24.))
        .gap(px(10.))
        .rounded(px(18.))
        .bg(theme.background)
        .border_1()
        .border_color(theme.border)
        .shadow(vec![
            BoxShadow::new(px(0.), px(24.), crate::sidebar::ink(0, 0, 0, 0.4))
                .blur_radius(px(60.))
                .spread_radius(px(-12.)),
        ])
        .occlude()
        .capture_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                view.close_plugin_dialog(cx);
                cx.stop_propagation();
            }
        }));
    // The button that lets the plugin in, where the dialog has one: what it
    // says, whether it is disabled, and what it does.
    type DialogAction = fn(&mut AppView, &mut Context<AppView>);
    let mut confirm: Option<(String, bool, DialogAction)> = None;
    if let Some(pending) = &view.plugin_pending {
        let name = pending.manifest.info.name.clone();
        panel = panel
            .child(heading(i18n::install_question(lang, &name, &pending.version)))
            .child(notice(i18n::install_from(lang, &pending.from())));
        let permissions = &pending.manifest.permissions;
        let reach = if permissions.network.iter().any(|host| host == "*") {
            view.t("Can reach any website").to_string()
        } else if !permissions.network.is_empty() {
            i18n::can_reach(lang, &permissions.network.join(", "))
        } else {
            view.t("Asks for no network").to_string()
        };
        panel = panel.child(notice(reach));
        if !permissions.process.is_empty() {
            panel = panel.child(notice(i18n::programs_warning(lang, &permissions.process.0)));
        }
        confirm = Some((
            i18n::install_plugin(lang, &name),
            busy,
            |view: &mut AppView, cx: &mut Context<AppView>| view.confirm_install(cx),
        ));
    } else if view.plugin_dialog_github {
        let description =
            view.t("A repository with a plugin, as owner/repo or its address on GitHub");
        let repo = view.plugin_repo.read(cx).value().trim().to_string();
        let disabled = busy || repo.is_empty();
        let action = if busy {
            view.t("Downloading…")
        } else {
            view.t("Install")
        };
        panel = panel
            .child(heading(view.t("Install from GitHub").to_string()))
            .child(notice(description.to_string()))
            .child(
                div().h(px(32.)).w_full().rounded(px(8.)).border_1()
                    .border_color(theme.border).bg(theme.muted)
                    .flex().items_center().px(px(8.))
                    .child(
                        Input::new(&view.plugin_repo)
                            .appearance(false)
                            .bordered(false)
                            .focus_bordered(false)
                            .w_full()
                            .text_size(px(14.)),
                    ),
            );
        confirm = Some((
            action.to_string(),
            disabled,
            |view: &mut AppView, cx: &mut Context<AppView>| view.submit_plugin_repo(cx),
        ));
    } else {
        // One from this computer on its way in, or what went wrong with it.
        panel = panel.child(heading(view.t("Install a Plugin").to_string()));
        if busy {
            panel = panel.child(notice(view.t("Opening the plugin…").to_string()));
        }
    }
    if !view.plugin_install_error.is_empty() {
        panel = panel.child(
            div()
                .text_size(px(12.5))
                .line_height(px(17.5))
                .text_color(theme.primary)
                .child(view.plugin_install_error.clone()),
        );
    }
    let mut buttons = h_flex()
        .justify_end()
        .gap(px(10.))
        .mt(px(8.))
        .child(dialog_button(
            "plugin-install-cancel",
            cancel,
            false,
            false,
            theme,
            cx,
            |view, cx| view.close_plugin_dialog(cx),
        ));
    if let Some((label, disabled, act)) = confirm {
        buttons = buttons.child(dialog_button(
            "plugin-install-submit",
            label,
            true,
            disabled,
            theme,
            cx,
            act,
        ));
    }
    div()
        .id("dialog-backdrop")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(crate::sidebar::ink(0, 0, 0, 0.35))
        .occlude()
        .child(panel.child(buttons))
        .into_any_element()
}

/// Asking whether to remove a plugin, as `confirmRemovePlugin` in
/// `plugin_install.go` asks it.
fn deleting_plugin_dialog(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let name = view
        .deleting_plugin
        .as_ref()
        .map(|(_, name)| name.clone())
        .unwrap_or_default();
    let title = i18n::remove_plugin_question(view.lang, &name);
    let detail =
        view.t("Its folder moves to the Trash. Its settings stay, in case you install it again.");
    let cancel = view.t("Cancel");
    let remove = view.t("Remove");
    let panel = v_flex()
        .id("remove-plugin")
        .w(px(360.))
        .p(px(24.))
        .gap(px(10.))
        .rounded(px(18.))
        .bg(theme.background)
        .border_1()
        .border_color(theme.border)
        .shadow(vec![
            BoxShadow::new(px(0.), px(24.), crate::sidebar::ink(0, 0, 0, 0.4))
                .blur_radius(px(60.))
                .spread_radius(px(-12.)),
        ])
        .occlude()
        .capture_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                view.close_remove_plugin(cx);
                cx.stop_propagation();
            }
        }))
        .child(
            div()
                .text_size(px(17.))
                .font_bold()
                .text_color(theme.foreground)
                .child(title),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_color(theme.muted_foreground)
                .child(detail),
        )
        .child(
            h_flex()
                .justify_end()
                .gap(px(10.))
                .mt(px(8.))
                .child(dialog_button(
                    "remove-plugin-cancel",
                    cancel,
                    false,
                    false,
                    theme,
                    cx,
                    |view, cx| view.close_remove_plugin(cx),
                ))
                .child(dialog_button(
                    "remove-plugin-confirm",
                    remove,
                    true,
                    false,
                    theme,
                    cx,
                    |view, cx| view.confirm_remove_plugin(cx),
                )),
        );
    // Like the other dialogs, a dimmed sheet over the whole window with the
    // panel in the middle instead of a row inside the layout that shoves the
    // player bar around.
    div()
        .id("dialog-backdrop")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(crate::sidebar::ink(0, 0, 0, 0.35))
        .occlude()
        .child(panel)
        .into_any_element()
}

/// The dialog asking whether to delete one of the listener's playlists, as
/// `deletePlaylistDialog` in `ui_playlistedit.go` draws it.
fn deleting_dialog(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let Some(deleting) = view.deleting.clone() else {
        return div().into_any_element();
    };
    let title = view.t("Delete Playlist");
    let message = i18n::delete_playlist_question(view.lang, &deleting.name);
    let cancel = view.t("Cancel");
    let confirm = view.t("Delete");
    let panel = v_flex()
        .id("playlist-delete")
        .w(px(360.))
        .p(px(24.))
        .gap(px(8.))
        .rounded(px(18.))
        .bg(theme.background)
        .border_1()
        .border_color(theme.border)
        .shadow(vec![
            BoxShadow::new(px(0.), px(24.), crate::sidebar::ink(0, 0, 0, 0.4))
                .blur_radius(px(60.))
                .spread_radius(px(-12.)),
        ])
        .occlude()
        .capture_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                view.close_deleting(cx);
                cx.stop_propagation();
            }
        }))
        .child(
            div()
                .text_size(px(17.))
                .font_bold()
                .text_color(theme.foreground)
                .child(title),
        )
        .child(
            div()
                .text_size(px(13.))
                .line_height(px(19.))
                .text_color(theme.muted_foreground)
                .child(message),
        )
        .child(
            h_flex()
                .justify_end()
                .gap(px(10.))
                .mt(px(8.))
                .child(dialog_button(
                    "playlist-delete-cancel",
                    cancel,
                    false,
                    false,
                    theme,
                    cx,
                    |view, cx| view.close_deleting(cx),
                ))
                .child(dialog_button(
                    "playlist-delete-submit",
                    confirm,
                    true,
                    false,
                    theme,
                    cx,
                    |view, cx| view.delete_chosen(cx),
                )),
        );
    div()
        .id("dialog-backdrop")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(crate::sidebar::ink(0, 0, 0, 0.35))
        .occlude()
        .child(panel)
        .into_any_element()
}

/// The dialog saying which source the listener signs in to while it waits for
/// them there, as `signInDialog` in `ui_account.go` draws it.
fn sign_in_dialog(view: &AppView, theme: &Theme, cx: &mut Context<AppView>) -> AnyElement {
    let Some(dialog) = view.sign_in.clone() else {
        return div().into_any_element();
    };
    let source_name = view
        .infos
        .get(dialog.source)
        .map(|info| info.name.clone())
        .unwrap_or_default();
    let title = i18n::sign_in_to(view.lang, &source_name);
    let has_prompt = dialog
        .prompt
        .text
        .as_deref()
        .is_some_and(|text| !text.is_empty())
        || dialog
            .prompt
            .qr
            .as_deref()
            .is_some_and(|qr| !qr.is_empty());
    // Before the settle time, a sign-in with nothing to show yet does not
    // flash its waiting text.
    let waiting = dialog.waiting && (dialog.settled || has_prompt);
    let text = if !dialog.err.is_empty() {
        dialog.err.clone()
    } else if waiting && dialog
        .prompt
        .text
        .as_deref()
        .is_some_and(|text| !text.is_empty())
    {
        dialog.prompt.text.clone().unwrap_or_default()
    } else if waiting {
        view.t("Waiting for you to finish signing in…").to_string()
    } else {
        view.t("You'll finish signing in with the plugin, on a page it opens.")
            .to_string()
    };
    let qr = if waiting && dialog.err.is_empty() {
        dialog
            .prompt
            .qr
            .as_deref()
            .filter(|qr| !qr.is_empty())
            .and_then(qr_matrix)
    } else {
        None
    };
    let cancel = view.t("Cancel");
    let submit = view.t("Sign In");
    let mut children: Vec<AnyElement> = vec![div()
        .text_size(px(17.))
        .font_bold()
        .text_color(theme.foreground)
        .child(title)
        .into_any_element()];
    children.push(
        div()
            .text_size(px(13.))
            .line_height(px(19.))
            .text_color(theme.muted_foreground)
            .child(text)
            .into_any_element(),
    );
    if let Some((width, bits)) = qr {
        let ink = colour(0x141416);
        let qr_box = canvas(
            |_, _, _| {},
            move |area, _, window, _| {
                let n = width as f32;
                let total = f32::from(area.size.width).min(f32::from(area.size.height));
                let pad = 14.0;
                let cell = (total - 2.0 * pad) / n;
                let x0 = f32::from(area.origin.x) + (f32::from(area.size.width) - cell * n) / 2.0;
                let y0 = f32::from(area.origin.y) + (f32::from(area.size.height) - cell * n) / 2.0;
                for y in 0..width {
                    for x in 0..width {
                        if bits[y * width + x] {
                            let bounds = Bounds::new(
                                point(px(x0 + x as f32 * cell), px(y0 + y as f32 * cell)),
                                size(px(cell + 0.3), px(cell + 0.3)),
                            );
                            window.paint_quad(fill(bounds, ink));
                        }
                    }
                }
            },
        )
        .size(px(208.));
        children.push(
            h_flex()
                .justify_center()
                .my(px(2.))
                .child(
                    div()
                        .size(px(208.))
                        .rounded(px(12.))
                        .bg(colour(0xffffff))
                        .child(qr_box),
                )
                .into_any_element(),
        );
    }
    children.push(
        h_flex()
            .justify_end()
            .gap(px(10.))
            .mt(px(8.))
            .child(dialog_button(
                "sign-in-cancel",
                cancel,
                false,
                false,
                theme,
                cx,
                |view, cx| view.close_sign_in(cx),
            ))
            .when(!waiting, |row| {
                row.child(dialog_button(
                    "sign-in-submit",
                    submit,
                    true,
                    false,
                    theme,
                    cx,
                    |view, cx| view.start_sign_in(cx),
                ))
            })
            .into_any_element(),
    );
    let panel = v_flex()
        .id("sign-in")
        .w(px(360.))
        .p(px(24.))
        .gap(px(10.))
        .rounded(px(18.))
        .bg(theme.background)
        .border_1()
        .border_color(theme.border)
        .shadow(vec![
            BoxShadow::new(px(0.), px(24.), crate::sidebar::ink(0, 0, 0, 0.4))
                .blur_radius(px(60.))
                .spread_radius(px(-12.)),
        ])
        .occlude()
        .capture_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                view.close_sign_in(cx);
                cx.stop_propagation();
            }
        }))
        .children(children);
    div()
        .id("dialog-backdrop")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(crate::sidebar::ink(0, 0, 0, 0.35))
        .occlude()
        .child(panel)
        .into_any_element()
}

/// The modules of a QR code, row by row, or nothing where what is to be shown
/// can't be encoded.
fn qr_matrix(text: &str) -> Option<(usize, Vec<bool>)> {
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M)
        .ok()?;
    let width = code.width();
    let colors = code.to_colors();
    let bits = colors
        .into_iter()
        .map(|color| color == qrcode::types::Color::Dark)
        .collect();
    Some((width, bits))
}

/// A pill button of a dialog, as `pillButton` in `ui_kit.go` draws one:
/// accent for what does the thing, subtle for what closes it.
fn dialog_button(
    id: &'static str,
    label: impl Into<SharedString>,
    primary: bool,
    disabled: bool,
    theme: &Theme,
    cx: &mut Context<AppView>,
    act: fn(&mut AppView, &mut Context<AppView>),
) -> AnyElement {
    let label: SharedString = label.into();
    let (bg, fg, hover) = if primary {
        (theme.primary, theme.primary_foreground, theme.primary_hover)
    } else {
        (theme.muted, theme.foreground, theme.secondary_active)
    };
    div()
        .id(id)
        .h(px(36.))
        .px(px(18.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(bg)
        .text_color(fg)
        .text_size(px(14.))
        .font_semibold()
        .when(disabled, |button| button.opacity(0.5))
        .when(!disabled, |button| {
            button
                .cursor_pointer()
                .hover(move |button| button.bg(hover))
                .on_click(cx.listener(move |view, _, _, cx| act(view, cx)))
        })
        .child(label)
        .into_any_element()
}

/// Whether Now Playing covers the page: open all the way, rested in place
/// and not held, as `npT >= 1 && npShift == 0 && !npHeld` is checked in
/// `ui_nowplaying.go` and `ui_main.go`.
fn np_covers(now_playing: bool, now_t: f32, now_pull: f32, now_held: bool) -> bool {
    now_playing && now_t >= 1.0 && now_pull == 0.0 && !now_held
}

/// Whether content lies above or below the page's visible part, as the
/// `pageScroll` watch in `ui_main.go` reads `Y` and `MaxY`: under the top
/// only once scrolled down past it, under the player bar while there is more
/// than `extra` past the bottom.
/// One 16 ms step of the 180 ms fade the page's scroll edges take, as
/// `edgeShown` in `ui_main.go` animates them.
fn edge_step(value: f32, target: f32, dt: f32) -> f32 {
    let step = dt.clamp(0.0, 0.07) / 0.18;
    if value < target {
        (value + step).min(target)
    } else {
        (value - step).max(target)
    }
}

fn scroll_edges(offset: f32, max: f32, extra: f32) -> (bool, bool) {
    (offset > 0.5, max - offset > extra + 0.5)
}

/// The room a page leaves past its bottom before its edge shows: 48 for the
/// card pages, 32 for the lists, as the `pageScroll` watch in `ui_main.go`
/// sets them.
fn page_extra(route: &Route) -> f32 {
    match route {
        Route::Home | Route::Shows | Route::Stations | Route::Plugins => 48.,
        _ => 32.,
    }
}

/// The strip over a page: back and forward once there is anywhere to go, the
/// window's buttons at the end, and the room between them to move the window
/// by. It is the title bar, drawn as part of the page, as `pageTop` in
/// `ui_main.go` draws it.
fn page_top(view: &AppView, window: &mut Window, cx: &mut Context<AppView>) -> AnyElement {
    let theme = cx.theme().clone();
    let back = view.can_go_back();
    let forward = view.can_go_forward();
    h_flex()
        .id("page-top")
        .absolute()
        .top_0()
        .left(px(20.))
        .right_0()
        .h(px(TOP_BAR_HEIGHT))
        .items_center()
        // The page is padded below this strip, so at rest its own background
        // shows here; the fill is what hides content that scrolls under it.
        .bg(theme.background)
        .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
            view.set_top_hovered(*hovered, cx);
        }))
        // The back button stays when only a page forward is left, dimmed to
        // 35%, as `pageTop` keeps it.
        .when(back || forward, |row| {
            row.child(top_nav_button("back", IconName::ArrowLeft, !back, true, cx))
        })
        .when(forward, |row| {
            row.child(top_nav_button("forward", IconName::ArrowRight, false, false, cx))
        })
        .child(
            div()
                .flex_1()
                .h_full()
                .window_control_area(WindowControlArea::Drag),
        )
        .children(window_controls(window, &theme, cx))
        .into_any_element()
}

/// A round button in the strip over a page: an 18px icon in the muted ink on
/// a 34px circle that greys under the pointer, as `iconButton` in `ui_kit.go`
/// draws it. A back button with nowhere to go stays, dimmed to 35%.
fn top_nav_button(
    id: &'static str,
    icon: IconName,
    dimmed: bool,
    is_back: bool,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let theme = cx.theme().clone();
    let hover = theme.secondary_active;
    let ink = theme.muted_foreground;
    let button = div()
        .id(id)
        .size(px(34.))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .hover(move |button| button.bg(hover))
        .on_click(cx.listener(move |view, _, _, cx| {
            if is_back {
                view.back(cx);
            } else {
                view.go_forward(cx);
            }
        }))
        .child(Icon::new(icon).size(px(18.)).text_color(ink))
        .when(dimmed, |button| button.opacity(0.35).cursor_default())
        .into_any_element();
    button
}
/// The window's buttons, at the end of the strip: where the desktop puts
/// them, they are the desktop's own controls, hit-tested before the strip
/// under them, so a press closes, minimizes or maximizes as it would on a
/// title bar. Closing still hides the window to the tray.
pub(crate) fn window_controls(
    window: &mut Window,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> Vec<AnyElement> {    let maximized = window.is_maximized();
    [
        (WindowControlArea::Min, IconName::WindowMinimize, "window-min"),
        (
            WindowControlArea::Max,
            if maximized {
                IconName::WindowRestore
            } else {
                IconName::WindowMaximize
            },
            "window-max",
        ),
        (WindowControlArea::Close, IconName::WindowClose, "window-close"),
    ]
    .into_iter()
    .map(|(area, icon, id)| {
        let hover = theme.muted;
        let foreground = theme.muted_foreground;
        div()
            .id(id)
            .h_full()
            .w(px(46.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |this| this.bg(hover))
            .window_control_area(area)
            // Off Windows the platform has no window controls of its own to
            // hit-test, so the buttons act themselves.
            .when(!cfg!(windows), |this| {
                this.on_click(cx.listener(move |_, _, window, _| match area {
                    WindowControlArea::Min => window.minimize_window(),
                    WindowControlArea::Max => window.zoom_window(),
                    WindowControlArea::Close => window.remove_window(),
                    WindowControlArea::Drag => {}
                }))
            })
            .child(Icon::new(icon).size(px(12.)).text_color(foreground))
            .into_any_element()
    })
    .collect()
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
}





