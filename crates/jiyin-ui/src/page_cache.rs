//! The pages a source answered, kept for when they show again, as the
//! library in `sources.go` keeps what each source has and the caches in
//! `ui_main.go`, `ui_pages.go`, `ui_browse.go`, `ui_album.go`, `ui_artist.go`,
//! `ui_podcast.go` and `ui_search.go` keep them.

use crate::disk_writer;
use crate::{PageData, Route};
use jiyin_core::{Playlist, Track};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long the listener's playlists and liked songs, and a page the source
/// makes up, are taken to be what the source has, as `listsFresh` in
/// `ui_main.go`.
pub(crate) const LISTS_FRESH: Duration = Duration::from_secs(30);
/// How many pages of one kind, and how many searches, a source keeps, as
/// `trimCache` in `sources.go` caps them.
pub(crate) const PAGES_LIMIT: usize = 24;
pub(crate) const SEARCHES_LIMIT: usize = 12;

/// Where a page came from: the source's ID, and the route at it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct PageKey {
    pub(crate) source: String,
    pub(crate) route: Route,
}

impl PageKey {
    pub(crate) fn new(source: impl Into<String>, route: Route) -> Self {
        Self {
            source: source.into(),
            route,
        }
    }
}

/// A page kept, and when it was last asked for.
pub(crate) struct CachedPage {
    pub(crate) data: PageData,
    at: Instant,
    /// Local calendar day the page came from; Home and browsed daily pages
    /// stay fresh for the rest of that day and are asked for anew the next.
    day: i64,
    refreshing: bool,
    rev: u64,
    /// Monotonic LRU stamp: the most recently used page carries the largest
    /// value. `Cell` keeps the `&self` get() able to refresh it; the cache
    /// lives on the single UI thread.
    last_access: Cell<u64>,
}

/// How long a page of `route` stays as it is before it is asked for anew, or
/// none when it is kept as loaded, as MyGo keeps albums, artists, podcasts,
/// saved albums, stations and searches.
pub(crate) fn stale_after(route: &Route) -> Option<Duration> {
    match route {
        // Home and browse pages are refreshed by the calendar day in
        // `is_due`, not by a stopwatch, so today's daily picks are not asked
        // for again while the same day lasts.
        Route::Home | Route::Browse(_) => None,
        Route::Playlist(_) | Route::Liked => Some(LISTS_FRESH),
        _ => None,
    }
}

/// Seconds since the Unix epoch.
pub(crate) fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|span| span.as_secs())
        .unwrap_or(0)
}

/// The local calendar day number for `secs`, used to keep daily
/// pages for one day and expire them at the next. The day is read in the
/// listener's own timezone, not a fixed offset.
pub(crate) fn day_of(secs: u64) -> i64 {
    let offset = local_offset_days();
    ((secs as i64) + offset * 86400).div_euclid(86400)
}

pub(crate) fn today() -> i64 {
    let now = jiyin_platform::local_time();
    days_from_civil(now.year as i64, now.month, now.day)
}

/// Whole-day difference between the local calendar date and the UTC date:
/// the local zone's offset from UTC rounded to whole days. Computed once and
/// cached, since the zone's whole-day offset only changes at a DST switch; a
/// ±1 day edge error around that instant is acceptable.
fn local_offset_days() -> i64 {
    static OFFSET: OnceLock<i64> = OnceLock::new();
    *OFFSET.get_or_init(|| today() - (now_secs() as i64).div_euclid(86400))
}

/// Howard Hinnant's civil date to days since 1970-01-01.
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let m = m as i64;
    let d = d as i64;
    let y = if m <= 2 { y - 1 } else { y };
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + (d - 1);
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Whether a page of `route` kept on `day` at `saved` seconds is too old to
/// use.
fn disk_expired(route: &Route, day: i64, saved: u64, now: u64) -> bool {
    match route {
        Route::Home | Route::Browse(_) => day != day_of(now),
        Route::Playlist(_) | Route::Liked => now.saturating_sub(saved) > 24 * 3600,
        Route::Search { .. } => now.saturating_sub(saved) > 24 * 3600,
        _ => now.saturating_sub(saved) > 7 * 24 * 3600,
    }
}

/// What is kept on disk for one page: when it came, and the page itself.
/// `source` and `route` are there so dropping a source can drop its files.
#[derive(Serialize, Deserialize)]
struct DiskPage {
    source: String,
    route: String,
    day: i64,
    saved: u64,
    data: PageData,
}

static DISK_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Pages whose background disk read has finished and are waiting to be picked
/// up on the UI thread; the read ran off the UI thread on the IO pool.
static DISK_READY: OnceLock<Mutex<HashMap<PageKey, ReadyPage>>> = OnceLock::new();
/// Pages whose background disk read is already on its way, so a second call
/// does not kick off a duplicate read.
static DISK_INFLIGHT: OnceLock<Mutex<HashSet<PageKey>>> = OnceLock::new();

struct ReadyPage {
    data: PageData,
    day: i64,
    saved: u64,
}

/// Per-key generation, bumped when a page is removed/evicted, so an in-flight
/// background read that finishes afterwards can tell its result is stale and
/// discard it instead of resurrecting a deleted page.
static DISK_GEN: OnceLock<Mutex<HashMap<PageKey, u64>>> = OnceLock::new();

fn generation(key: &PageKey) -> u64 {
    DISK_GEN
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .get(key)
        .copied()
        .unwrap_or(0)
}

fn bump_generation(key: &PageKey) {
    let map = DISK_GEN.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = map.lock().unwrap();
    let next = map.get(key).copied().unwrap_or(0) + 1;
    map.insert(key.clone(), next);
}

fn bump_source_generation(source: &str) {
    let map = DISK_GEN.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = map.lock().unwrap();
    let keys: Vec<PageKey> = map
        .keys()
        .filter(|key| key.source == source)
        .cloned()
        .collect();
    for key in keys {
        let next = map.get(&key).copied().unwrap_or(0) + 1;
        map.insert(key, next);
    }
}

/// Sets the folder pages are kept in across runs and drops files that have
/// outlived their kind's lifetime.
pub(crate) fn init_disk(dir: PathBuf) {
    let _ = std::fs::create_dir_all(&dir);
    *DISK_DIR.lock().unwrap() = Some(dir.clone());
    cleanup_disk(&dir);
}

fn disk_dir() -> Option<PathBuf> {
    DISK_DIR.lock().unwrap().clone()
}

fn fnv(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// A stable file name for a page key across runs and versions.
fn page_file(key: &PageKey) -> Option<PathBuf> {
    let dir = disk_dir()?;
    let name = format!("{}\0{:?}", key.source, key.route);
    Some(dir.join(format!("{:016x}.json", fnv(&name))))
}

/// Removes files older than a week and keeps at most a few hundred, so the
/// cache folder stays bounded without the listener ever clearing it.
fn cleanup_disk(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let now = now_secs();
    let mut kept: Vec<(SystemTime, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let ext = path.extension().and_then(|ext| ext.to_str());
        // Leftover staging files from a crash mid-write are never valid
        // cache entries: remove them on startup instead of leaving them.
        if ext != Some("json") {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let age = metadata
            .modified()
            .ok()
            .and_then(|at| SystemTime::now().duration_since(at).ok())
            .unwrap_or_default();
        if age > Duration::from_secs(8 * 24 * 3600) {
            let _ = std::fs::remove_file(&path);
        } else {
            kept.push((metadata.modified().unwrap_or(UNIX_EPOCH), path));
        }
    }
    if kept.len() > 300 {
        kept.sort_by(|a, b| a.0.cmp(&b.0));
        let remove = kept.len() - 300;
        for (_, path) in kept.into_iter().take(remove) {
            let _ = std::fs::remove_file(path);
        }
    }
    let _ = now;
}

/// Pages kept by source and route, up to what each kind may take.
#[derive(Default)]
pub(crate) struct PageCache {
    pages: HashMap<PageKey, CachedPage>,
    /// Monotonic clock feeding each page's `last_access` LRU stamp.
    access_clock: Cell<u64>,
}

impl PageCache {
    pub(crate) fn get(&self, key: &PageKey) -> Option<&PageData> {
        let page = self.pages.get(key)?;
        // A hit refreshes the LRU stamp only; the freshness timer `at` is
        // untouched, so a read does not push a playlist's 30s freshness out.
        self.access_clock.set(self.access_clock.get() + 1);
        page.last_access.set(self.access_clock.get());
        Some(&page.data)
    }

    #[allow(dead_code)] // 缓存 introspection 访问器，供页面状态查询复用
    pub(crate) fn contains(&self, key: &PageKey) -> bool {
        self.pages.contains_key(key)
    }

    #[allow(dead_code)] // 缓存 introspection 访问器，供页面状态查询复用
    pub(crate) fn len(&self) -> usize {
        self.pages.len()
    }

    /// Gives back the memory of pages away from the one showing while the
    /// window is minimized, keeping that page and the two most recent ones.
    /// The rest stay on disk and come back when opened again.
    pub(crate) fn shrink_memory(&mut self, current: &PageKey) {
        let mut recent: Vec<(u64, PageKey)> = self
            .pages
            .iter()
            .map(|(key, page)| (page.last_access.get(), key.clone()))
            .collect();
        recent.sort_by_key(|(access, _)| std::cmp::Reverse(*access));
        let mut keep: HashSet<PageKey> = HashSet::new();
        keep.insert(current.clone());
        for (_, key) in recent {
            if keep.len() >= 3 {
                break;
            }
            keep.insert(key);
        }
        self.pages.retain(|key, _| keep.contains(key));
    }

    /// Whether a refresh of `key` is already on its way.
    #[allow(dead_code)] // 缓存 introspection 访问器，供页面状态查询复用
    pub(crate) fn is_refreshing(&self, key: &PageKey) -> bool {
        self.pages
            .get(key)
            .is_some_and(|page| page.refreshing)
    }

    /// Whether a page kept a while ago is due to be asked for anew, and no
    /// ask is on its way yet.
    pub(crate) fn is_due(&self, key: &PageKey, now: Instant) -> bool {
        let Some(page) = self.pages.get(key) else {
            return false;
        };
        if page.refreshing {
            return false;
        }
        // Daily pages stay for the whole local day and are asked for again
        // when the day turns; playlists keep their short stopwatch freshness.
        if matches!(key.route, Route::Home | Route::Browse(_)) {
            return page.day != today();
        }
        stale_after(&key.route)
            .is_some_and(|span| now.saturating_duration_since(page.at) > span)
    }

    /// Keeps an answer for `key` in place of what was kept, as a load does.
    pub(crate) fn insert(&mut self, key: PageKey, data: PageData, now: Instant) {
        let day = today();
        self.insert_loaded(key.clone(), data, now, day);
        if let Some(page) = self.pages.get(&key) {
            persist(&key, &page.data, page.day);
        }
    }

    fn insert_loaded(&mut self, key: PageKey, data: PageData, now: Instant, day: i64) {
        let rev = self
            .pages
            .get(&key)
            .map(|page| page.rev + 1)
            .unwrap_or(1);
        self.access_clock.set(self.access_clock.get() + 1);
        let last_access = self.access_clock.get();
        self.pages.insert(
            key.clone(),
            CachedPage {
                data,
                at: now,
                day,
                refreshing: false,
                rev,
                last_access: Cell::new(last_access),
            },
        );
        self.trim(&key);
    }

    /// Reads a page kept from an earlier run, if it is still fresh for its
    /// kind, and keeps it in memory from now on. The file read and JSON parse
    /// run off the UI thread on the IO pool; a call before the read lands
    /// answers `None`, and the finished page is picked up by a later call once
    /// the background read has landed.
    pub(crate) fn disk_get(&mut self, key: &PageKey, now: Instant) -> Option<PageData> {
        // A background read that finished already: take it and keep it in
        // memory from now on.
        if let Some(entry) = take_ready(key) {
            if disk_expired(&key.route, entry.day, entry.saved, now_secs()) {
                if let Some(path) = page_file(key) {
                    let _ = std::fs::remove_file(path);
                }
                return None;
            }
            let data = entry.data;
            self.insert_loaded(key.clone(), data.clone(), now, entry.day);
            return Some(data);
        }
        // A read for this key is already on its way on an IO thread.
        if inflight_contains(key) {
            return None;
        }
        let Some(path) = page_file(key) else {
            return None;
        };
        mark_inflight(key);
        // Capture the generation on the submitting thread, before the job
        // starts: a queued job that begins after a remove must still see
        // the pre-remove baseline and discard its stale result.
        let captured_gen = generation(key);
        let key = key.clone();
        disk_writer::spawn_io(move || {
            // RAII guard drops the inflight marker on every exit path,
            // including a panic inside this job, so the key is never stuck
            // marked in-flight forever.
            let _guard = InflightGuard { key: key.clone() };
            let text = std::fs::read_to_string(&path).ok();
            let disk: Option<DiskPage> =
                text.and_then(|text| serde_json::from_str(&text).ok());
            match disk {
                Some(disk) => {
                    if disk_expired(&key.route, disk.day, disk.saved, now_secs()) {
                        let _ = std::fs::remove_file(&path);
                    } else if generation(&key) != captured_gen {
                        // Removed/evicted while this read was on its way: drop
                        // the stale result so a deleted page is not brought
                        // back from the ready map.
                    } else {
                        let ready = ReadyPage {
                            data: disk.data,
                            day: disk.day,
                            saved: disk.saved,
                        };
                        DISK_READY
                            .get_or_init(|| Mutex::new(HashMap::new()))
                            .lock()
                            .unwrap()
                            .insert(key, ready);
                    }
                }
                None => {
                    let _ = std::fs::remove_file(&path);
                }
            }
        });
        None
    }

    /// Keeps a change the app made to `key`'s page, so a refresh asked before
    /// it does not undo it.
    pub(crate) fn update(&mut self, key: &PageKey, data: PageData) {
        let mut day = None;
        if let Some(page) = self.pages.get_mut(key) {
            page.data = data;
            page.rev += 1;
            self.access_clock.set(self.access_clock.get() + 1);
            page.last_access.set(self.access_clock.get());
            day = Some(page.day);
        }
        if let Some(day) = day {
            if let Some(page) = self.pages.get(key) {
                persist(key, &page.data, day);
            }
        }
    }

    /// Marks `key` being asked for anew, keeping what it shows, and gives the
    /// revision the answer is for.
    pub(crate) fn begin_refresh(&mut self, key: &PageKey) -> Option<u64> {
        let page = self.pages.get_mut(key)?;
        if page.refreshing {
            return None;
        }
        page.refreshing = true;
        Some(page.rev)
    }

    /// Takes the answer of a refresh asked at `rev`, or keeps what is there
    /// when it failed or the app changed the page meanwhile.
    pub(crate) fn finish_refresh(
        &mut self,
        key: &PageKey,
        rev: u64,
        result: Option<PageData>,
        now: Instant,
    ) -> bool {
        let Some(page) = self.pages.get_mut(key) else {
            return false;
        };
        page.refreshing = false;
        let Some(data) = result else {
            return false;
        };
        if page.rev != rev {
            return false;
        }
        page.data = data;
        page.at = now;
        page.day = today();
        page.rev += 1;
        self.access_clock.set(self.access_clock.get() + 1);
        page.last_access.set(self.access_clock.get());
        let day = page.day;
        let data = page.data.clone();
        self.trim(key);
        persist(key, &data, day);
        true
    }

    /// Drops the page of `key`.
    pub(crate) fn remove(&mut self, key: &PageKey) {
        self.pages.remove(key);
        evict_ready(key);
        bump_generation(key);
        if let Some(path) = page_file(key) {
            let _ = std::fs::remove_file(path);
        }
    }

    /// Drops every page a source answered, as `forget` in `sources.go` does.
    pub(crate) fn remove_source(&mut self, source: &str) {
        self.pages.retain(|key, _| key.source != source);
        if let Some(ready) = DISK_READY.get() {
            ready.lock().unwrap().retain(|key, _| key.source != source);
        }
        bump_source_generation(source);
        if let Some(dir) = disk_dir() {
            if let Ok(entries) = std::fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                        continue;
                    }
                    let from_source = std::fs::read_to_string(&path)
                        .ok()
                        .and_then(|text| serde_json::from_str::<DiskPage>(&text).ok())
                        .is_some_and(|disk| disk.source == source);
                    if from_source {
                        let _ = std::fs::remove_file(path);
                    }
                }
            }
        }
    }

    /// Caps the pages of `keep`'s kind to what they may take, keeping `keep`
    /// itself, as `trimCache` in `sources.go` caps its maps. The LRU stamp
    /// decides who goes: the least recently used of the kind is dropped first.
    fn trim(&mut self, keep: &PageKey) {
        let limit = if matches!(keep.route, Route::Search { .. }) {
            SEARCHES_LIMIT
        } else {
            PAGES_LIMIT
        };
        let mut stale: Vec<(u64, PageKey)> = self
            .pages
            .iter()
            .filter(|(key, _)| same_kind(&key.route, &keep.route))
            .map(|(key, page)| (page.last_access.get(), key.clone()))
            .collect();
        stale.sort_by_key(|(access, _)| *access);
        let mut remove = stale.len().saturating_sub(limit);
        for (_, key) in stale {
            if remove == 0 {
                break;
            }
            if &key == keep {
                continue;
            }
            self.pages.remove(&key);
            remove -= 1;
        }
    }
}

/// Writes a page to the disk cache without holding the UI thread: the write
/// runs on the shared background writer thread and lands through a rename so a
/// half-written file is never read. Repeated writes to the same file coalesce.
fn persist(key: &PageKey, data: &PageData, day: i64) {
    let Some(path) = page_file(key) else {
        return;
    };
    let disk = DiskPage {
        source: key.source.clone(),
        route: format!("{:?}", key.route),
        day,
        saved: now_secs(),
        data: data.clone(),
    };
    let Ok(bytes) = serde_json::to_vec(&disk) else {
        return;
    };
    disk_writer::submit(path.to_string_lossy().into_owned(), path, bytes);
}

/// Takes the finished background read for `key` out of the ready map, if any.
fn take_ready(key: &PageKey) -> Option<ReadyPage> {
    DISK_READY.get()?.lock().unwrap().remove(key)
}

/// Whether a background read for `key` is already on its way.
fn inflight_contains(key: &PageKey) -> bool {
    DISK_INFLIGHT
        .get()
        .map(|set| set.lock().unwrap().contains(key))
        .unwrap_or(false)
}

fn mark_inflight(key: &PageKey) {
    DISK_INFLIGHT
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .unwrap()
        .insert(key.clone());
}

fn leave_inflight(key: &PageKey) {
    if let Some(set) = DISK_INFLIGHT.get() {
        set.lock().unwrap().remove(key);
    }
}

/// RAII marker that removes its key from the in-flight set when dropped, so a
/// panicked or early-returning IO job cannot leave the key stuck in-flight.
struct InflightGuard {
    key: PageKey,
}

impl Drop for InflightGuard {
    fn drop(&mut self) {
        leave_inflight(&self.key);
    }
}

/// Drops any finished background read and in-flight read for `key`.
fn evict_ready(key: &PageKey) {
    if let Some(ready) = DISK_READY.get() {
        ready.lock().unwrap().remove(key);
    }
    leave_inflight(key);
}

/// Whether two routes show a page of the same kind, so they share a cap.
fn same_kind(a: &Route, b: &Route) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b)
}

/// What a fresh first page of liked songs makes of what was listed before:
/// the songs it lists, and the songs listed before and not now, which are
/// asked about again as their hearts show, as `freshenLiked` in `ui_pages.go`
/// does.
pub(crate) fn liked_changes(old: &[String], tracks: &[Track]) -> (Vec<String>, Vec<String>) {
    let now: Vec<String> = tracks.iter().map(|track| track.id.clone()).collect();
    let listed: std::collections::HashSet<&str> =
        now.iter().map(|id| id.as_str()).collect();
    let gone = old
        .iter()
        .filter(|id| !listed.contains(id.as_str()))
        .cloned()
        .collect();
    (now, gone)
}

/// What a source lists in the sidebar, and when it was asked for, as `mine`,
/// `saved` and `mineAt` in `sources.go` keep them for each source.
pub(crate) struct ListsEntry {
    pub(crate) lists: Vec<Playlist>,
    pub(crate) at: Instant,
}

/// The sidebar lists each source answered, by source ID, so a source shows
/// its playlists at once when it comes back.
#[derive(Default)]
pub(crate) struct ListsCache {
    lists: HashMap<String, ListsEntry>,
}

impl ListsCache {
    pub(crate) fn get(&self, source: &str) -> Option<&ListsEntry> {
        self.lists.get(source)
    }

    #[allow(dead_code)] // 缓存 introspection 访问器，供页面状态查询复用
    pub(crate) fn contains(&self, source: &str) -> bool {
        self.lists.contains_key(source)
    }

    /// Whether a source's playlists are due to be asked for, as the window
    /// comes back to the front, or were never asked for.
    pub(crate) fn is_due(&self, source: &str, now: Instant) -> bool {
        match self.lists.get(source) {
            None => true,
            Some(entry) => now.saturating_duration_since(entry.at) > LISTS_FRESH,
        }
    }

    /// Marks a source's playlists asked for now, keeping what it lists until
    /// the answer comes, as `loadMine` in `ui_playlistedit.go` sets `mineAt`.
    pub(crate) fn touched(&mut self, source: &str, now: Instant) {
        if let Some(entry) = self.lists.get_mut(source) {
            entry.at = now;
        } else {
            self.lists.insert(
                source.to_string(),
                ListsEntry {
                    lists: Vec::new(),
                    at: now,
                },
            );
        }
    }

    /// Keeps what a source answered.
    pub(crate) fn put(&mut self, source: &str, lists: Vec<Playlist>, now: Instant) {
        self.lists.insert(
            source.to_string(),
            ListsEntry { lists, at: now },
        );
    }

    /// Keeps what the app changed of a source's lists, when leaving it, for
    /// when it comes back.
    pub(crate) fn save(&mut self, source: &str, lists: Vec<Playlist>) {
        if let Some(entry) = self.lists.get_mut(source) {
            entry.lists = lists;
        }
    }

    /// Drops a source's lists, as removing its plugin does.
    pub(crate) fn remove(&mut self, source: &str) {
        self.lists.remove(source);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiyin_core::{Browse, SearchKind};

    fn page(name: &str) -> PageData {
        PageData::Browse(Browse {
            title: Some(name.to_string()),
            ..Browse::default()
        })
    }

    fn title(data: &PageData) -> &str {
        match data {
            PageData::Browse(page) => page.title.as_deref().unwrap_or(""),
            _ => "",
        }
    }

    fn playlist(id: &str) -> PageKey {
        PageKey::new("fake", Route::Playlist(id.to_string()))
    }

    #[test]
    fn keeps_pages_and_hands_them_back() {
        let mut cache = PageCache::default();
        let now = Instant::now();
        let key = playlist("10");
        cache.insert(key.clone(), page("通勤"), now);
        assert_eq!(title(cache.get(&key).unwrap()), "通勤");
        assert!(cache.contains(&key));
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn a_playlist_is_fresh_for_thirty_seconds_and_then_due() {
        let mut cache = PageCache::default();
        let now = Instant::now();
        let key = playlist("10");
        cache.insert(key.clone(), page("通勤"), now);
        assert!(!cache.is_due(&key, now + Duration::from_secs(29)));
        assert!(cache.is_due(&key, now + LISTS_FRESH + Duration::from_millis(1)));
    }

    #[test]
    fn home_stays_fresh_for_the_whole_day() {
        let mut cache = PageCache::default();
        let now = Instant::now();
        let key = PageKey::new("fake", Route::Home);
        cache.insert(key.clone(), page("Home"), now);
        assert!(!cache.is_due(&key, now + Duration::from_secs(6 * 60 * 60)));
        // Daily pages expire when the local calendar day turns, not on a
        // stopwatch: keep them all day and ask anew the next.
        let noon = 12 * 3600;
        let day = day_of(noon);
        assert!(!disk_expired(&Route::Home, day, noon, noon + 6 * 3600));
        assert!(disk_expired(&Route::Home, day, noon, noon + 24 * 3600));
        assert!(!disk_expired(&Route::Browse("daily".into()), day, noon, noon + 6 * 3600));
        assert!(disk_expired(&Route::Browse("daily".into()), day, noon + 24 * 3600, noon + 30 * 3600));
    }

    #[test]
    fn disk_expiry_follows_the_route_freshness_budget() {
        let now: u64 = 86_400 * 200;
        let day = day_of(now);
        let fresh_day = day;
        let next_day = day + 1;
        // (label, route, saved seconds, stored day, expected expired)
        let cases: [(&str, Route, u64, i64, bool); 16] = [
            ("home same day", Route::Home, now, fresh_day, false),
            ("home next day", Route::Home, now, next_day, true),
            ("browse same day", Route::Browse("daily".into()), now, fresh_day, false),
            ("browse next day", Route::Browse("daily".into()), now, next_day, true),
            ("playlist fresh", Route::Playlist("1".into()), now - 12 * 3600, fresh_day, false),
            ("playlist stale", Route::Playlist("1".into()), now - 25 * 3600, fresh_day, true),
            ("liked fresh", Route::Liked, now - 12 * 3600, fresh_day, false),
            ("liked stale", Route::Liked, now - 25 * 3600, fresh_day, true),
            (
                "search fresh",
                Route::Search { query: "q".into(), kind: SearchKind::Tracks },
                now - 12 * 3600,
                fresh_day,
                false,
            ),
            (
                "search stale",
                Route::Search { query: "q".into(), kind: SearchKind::Tracks },
                now - 25 * 3600,
                fresh_day,
                true,
            ),
            ("album fresh", Route::Album("1".into()), now - 6 * 86_400, fresh_day, false),
            ("album stale", Route::Album("1".into()), now - 8 * 86_400, fresh_day, true),
            ("artist fresh", Route::Artist("1".into()), now - 6 * 86_400, fresh_day, false),
            ("show stale", Route::Show("1".into()), now - 8 * 86_400, fresh_day, true),
            ("saved albums fresh", Route::SavedAlbums, now - 6 * 86_400, fresh_day, false),
            ("stations stale", Route::Stations, now - 8 * 86_400, fresh_day, true),
        ];
        for (label, route, saved, stored_day, want_expired) in cases {
            assert_eq!(
                disk_expired(&route, stored_day, saved, now),
                want_expired,
                "{label}"
            );
        }
    }

    #[test]
    fn albums_artists_shows_and_searches_are_kept_as_loaded() {
        let mut cache = PageCache::default();
        let now = Instant::now();
        let keys = [
            PageKey::new("fake", Route::Album("1".into())),
            PageKey::new("fake", Route::Artist("1".into())),
            PageKey::new("fake", Route::Show("1".into())),
            PageKey::new(
                "fake",
                Route::Search {
                    query: "迷星叫".into(),
                    kind: SearchKind::Tracks,
                },
            ),
        ];
        for key in &keys {
            cache.insert(key.clone(), page("page"), now);
        }
        for key in &keys {
            assert!(!cache.is_due(key, now + Duration::from_secs(24 * 60 * 60)));
        }
    }

    #[test]
    fn trims_playlists_but_keeps_the_one_just_loaded() {
        let mut cache = PageCache::default();
        let now = Instant::now();
        for i in 0..30 {
            cache.insert(playlist(&i.to_string()), page(&i.to_string()), now);
        }
        assert_eq!(cache.len(), PAGES_LIMIT);
        assert!(cache.contains(&playlist("29")));
        assert!(!cache.contains(&playlist("0")));
    }

    #[test]
    fn trims_searches_to_twelve_and_keeps_other_kinds_apart() {
        let mut cache = PageCache::default();
        let now = Instant::now();
        for i in 0..15 {
            cache.insert(
                PageKey::new(
                    "fake",
                    Route::Search {
                        query: format!("q{i}"),
                        kind: SearchKind::Tracks,
                    },
                ),
                page("found"),
                now,
            );
        }
        cache.insert(playlist("10"), page("通勤"), now);
        let searches = cache
            .pages
            .keys()
            .filter(|key| matches!(key.route, Route::Search { .. }))
            .count();
        assert_eq!(searches, SEARCHES_LIMIT);
        assert!(cache.contains(&playlist("10")));
    }

    #[test]
    fn a_refresh_in_flight_is_not_asked_for_twice_and_applies_its_answer() {
        let mut cache = PageCache::default();
        let now = Instant::now();
        let key = playlist("10");
        cache.insert(key.clone(), page("Old"), now);
        let rev = cache.begin_refresh(&key).unwrap();
        assert!(cache.is_refreshing(&key));
        assert!(cache.begin_refresh(&key).is_none());
        assert!(!cache.is_due(&key, now + Duration::from_secs(60)));
        assert!(cache.finish_refresh(
            &key,
            rev,
            Some(page("New")),
            now + Duration::from_secs(31)
        ));
        assert!(!cache.is_refreshing(&key));
        assert_eq!(title(cache.get(&key).unwrap()), "New");
        assert!(!cache.is_due(&key, now + Duration::from_secs(40)));
    }

    #[test]
    fn a_change_made_meanwhile_beats_a_refresh_asked_before() {
        let mut cache = PageCache::default();
        let now = Instant::now();
        let key = playlist("10");
        cache.insert(key.clone(), page("通勤"), now);
        let rev = cache.begin_refresh(&key).unwrap();
        cache.update(&key, page("通勤 with a change"));
        assert!(!cache.finish_refresh(
            &key,
            rev,
            Some(page("通勤 from the source")),
            now + Duration::from_secs(31)
        ));
        assert_eq!(title(cache.get(&key).unwrap()), "通勤 with a change");
        assert!(!cache.is_refreshing(&key));
    }

    #[test]
    fn a_failed_refresh_keeps_the_page_and_can_be_asked_again() {
        let mut cache = PageCache::default();
        let now = Instant::now();
        let key = playlist("10");
        cache.insert(key.clone(), page("Old"), now);
        let rev = cache.begin_refresh(&key).unwrap();
        assert!(!cache.finish_refresh(&key, rev, None, now + Duration::from_secs(31)));
        assert_eq!(title(cache.get(&key).unwrap()), "Old");
        assert!(!cache.is_refreshing(&key));
        assert!(cache.is_due(&key, now + Duration::from_secs(31)));
        assert!(cache.begin_refresh(&key).is_some());
    }

    #[test]
    fn dropping_a_source_drops_its_pages_and_keeps_the_others() {
        let mut cache = PageCache::default();
        let now = Instant::now();
        cache.insert(playlist("10"), page("通勤"), now);
        cache.insert(
            PageKey::new("other", Route::Playlist("10".into())),
            page("Other"),
            now,
        );
        cache.remove_source("fake");
        assert!(!cache.contains(&playlist("10")));
        assert!(cache.contains(&PageKey::new("other", Route::Playlist("10".into()))));
    }

    #[test]
    fn updating_a_page_not_kept_does_nothing() {
        let mut cache = PageCache::default();
        let key = playlist("10");
        cache.update(&key, page("changed"));
        assert!(!cache.contains(&key));
    }

    fn song(id: &str) -> Playlist {
        Playlist {
            id: id.to_string(),
            name: format!("List {id}"),
            ..Playlist::default()
        }
    }

    #[test]
    fn a_source_lists_are_due_until_asked_for_and_again_after_thirty_seconds() {
        let mut cache = ListsCache::default();
        let now = Instant::now();
        assert!(cache.is_due("fake", now));
        cache.touched("fake", now);
        assert!(!cache.is_due("fake", now + Duration::from_secs(29)));
        assert!(cache.is_due("fake", now + LISTS_FRESH + Duration::from_millis(1)));
    }

    #[test]
    fn asking_again_keeps_the_lists_until_the_answer_comes() {
        let mut cache = ListsCache::default();
        let now = Instant::now();
        cache.put("fake", vec![song("10")], now);
        let later = now + Duration::from_secs(60);
        cache.touched("fake", later);
        assert_eq!(cache.get("fake").unwrap().lists.len(), 1);
        assert!(!cache.is_due("fake", later));
        cache.put("fake", vec![song("10"), song("11")], later);
        assert_eq!(cache.get("fake").unwrap().lists.len(), 2);
    }

    #[test]
    fn leaving_a_source_keeps_the_changes_made_to_its_lists() {
        let mut cache = ListsCache::default();
        let now = Instant::now();
        cache.put("fake", vec![song("10")], now);
        cache.save("fake", vec![song("10"), song("11")]);
        assert_eq!(cache.get("fake").unwrap().lists.len(), 2);
        cache.remove("fake");
        assert!(!cache.contains("fake"));
    }

    #[test]
    fn a_fresh_liked_page_says_what_was_liked_and_what_left() {
        let old = vec!["1".to_string(), "2".to_string()];
        let tracks = vec![
            Track {
                id: "3".into(),
                ..Track::default()
            },
            Track {
                id: "1".into(),
                ..Track::default()
            },
        ];
        let (now, gone) = liked_changes(&old, &tracks);
        assert_eq!(now, vec!["3".to_string(), "1".to_string()]);
        assert_eq!(gone, vec!["2".to_string()]);
    }

    #[test]
    fn days_from_civil_matches_epoch() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 1, 1), 10_957);
        assert_eq!(days_from_civil(2026, 12, 31), 20_818);
    }

    #[test]
    fn day_of_agrees_with_local_today() {
        let lt = jiyin_platform::local_time();
        assert_eq!(today(), days_from_civil(lt.year as i64, lt.month, lt.day));
        // For the current instant the local day number is `today()` whatever
        // zone the machine sits in.
        assert_eq!(day_of(now_secs()), today());
        // The epoch sits on the other side of the epoch according to the
        // zone's whole-day offset, with no fixed +8 baked in.
        let offset = local_offset_days();
        assert_eq!(day_of(0), (0 + offset * 86_400).div_euclid(86_400));
    }

    #[test]
    fn get_refreshes_lru_and_protects_page_from_trim() {
        let mut cache = PageCache::default();
        let now = Instant::now();
        let keys: Vec<PageKey> = (0..PAGES_LIMIT)
            .map(|i| playlist(&i.to_string()))
            .collect();
        for key in &keys {
            cache.insert(key.clone(), page(&format!("{:?}", key.route)), now);
        }
        // The earliest inserted page is still there; a read marks it recent.
        let oldest = keys[0].clone();
        assert!(cache.get(&oldest).is_some());
        // A new page pushes the kind over its cap; the read page survives
        // while the untouched second-oldest is dropped.
        let fresh = playlist("24");
        cache.insert(fresh.clone(), page("fresh"), now);
        assert!(cache.contains(&oldest));
        assert!(!cache.contains(&keys[1]));
        assert!(cache.contains(&fresh));
        assert_eq!(cache.len(), PAGES_LIMIT);
    }

    #[test]
    fn get_does_not_extend_freshness() {
        let mut cache = PageCache::default();
        let now = Instant::now();
        let key = playlist("10");
        cache.insert(key.clone(), page("通勤"), now);
        let _ = cache.get(&key);
        // The read must not push the playlist's 30s stopwatch forward.
        assert!(cache.is_due(&key, now + LISTS_FRESH + Duration::from_secs(1)));
    }

    #[test]
    fn shrink_memory_keeps_current_and_two_most_recently_used() {
        let mut cache = PageCache::default();
        let now = Instant::now();
        let keys: Vec<PageKey> = (0..5).map(|i| playlist(&i.to_string())).collect();
        for key in &keys {
            cache.insert(key.clone(), page(&format!("{:?}", key.route)), now);
        }
        // Re-read the oldest page, so it becomes one of the most recent.
        let oldest = keys[0].clone();
        let _ = cache.get(&oldest);
        let current = keys[4].clone();
        cache.shrink_memory(&current);
        // Kept: the current page, the re-read oldest, and the next most
        // recent; the two middle pages are dropped.
        assert!(cache.contains(&oldest));
        assert!(cache.contains(&keys[3]));
        assert!(cache.contains(&current));
        assert!(!cache.contains(&keys[1]));
        assert!(!cache.contains(&keys[2]));
    }

    fn temp_disk_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "jiyin-page-cache-{}-{tag}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp disk dir");
        dir
    }

    /// Serializes the tests that touch the on-disk cache, which shares one
    /// global disk folder and ready map across the process.
    #[cfg(test)]
    static DISK_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn persist_writes_on_the_background_writer_and_coalesces() {
        let _guard = DISK_TEST_LOCK.lock().unwrap();
        let dir = temp_disk_dir("persist");
        init_disk(dir.clone());
        let mut cache = PageCache::default();
        let now = Instant::now();
        let key = playlist("10");
        cache.insert(key.clone(), page("one"), now);
        cache.update(&key, page("two"));
        assert!(disk_writer::flush_all(Duration::from_secs(2)));

        let path = page_file(&key).expect("page file");
        let text = std::fs::read_to_string(&path).expect("page persisted");
        let disk: DiskPage = serde_json::from_str(&text).expect("valid page json");
        assert_eq!(title(&disk.data), "two");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn disk_get_finishes_on_the_io_pool_and_then_lands_in_memory() {
        let _guard = DISK_TEST_LOCK.lock().unwrap();
        let dir = temp_disk_dir("diskget");
        init_disk(dir.clone());
        let now = Instant::now();
        let key = PageKey::new("diskget", Route::Playlist("10".to_string()));
        let mut first = PageCache::default();
        first.insert(key.clone(), page("background"), now);
        assert!(disk_writer::flush_all(Duration::from_secs(2)));
        drop(first);

        let mut cache = PageCache::default();
        // The first call kicks off the background read; nothing lands yet.
        assert!(cache.disk_get(&key, Instant::now()).is_none());
        // Wait for the IO pool job to finish, then the read lands in memory.
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut landed = None;
        while Instant::now() < deadline {
            if let Some(data) = cache.disk_get(&key, Instant::now()) {
                landed = Some(data);
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let data = landed.expect("background disk read landed");
        assert_eq!(title(&data), "background");
        assert!(cache.contains(&key));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn removed_page_is_not_resurrected_by_an_inflight_read() {
        let _guard = DISK_TEST_LOCK.lock().unwrap();
        let dir = temp_disk_dir("race");
        init_disk(dir.clone());
        let now = Instant::now();
        let key = PageKey::new("race", Route::Playlist("20".to_string()));
        let mut first = PageCache::default();
        first.insert(key.clone(), page("stale"), now);
        assert!(disk_writer::flush_all(Duration::from_secs(2)));
        drop(first);

        let mut cache = PageCache::default();
        // Kick off the background read while the page is still on disk.
        assert!(cache.disk_get(&key, Instant::now()).is_none());
        // Remove the page before the in-flight read finishes: evicts the
        // ready entry and bumps the key generation.
        cache.remove(&key);

        // Wait for the in-flight IO job to have finished.
        std::thread::sleep(Duration::from_millis(300));
        // The stale read result must have been discarded on generation
        // mismatch; disk_get must not bring the deleted page back.
        assert!(cache.disk_get(&key, Instant::now()).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
