//! The pages a source answered, kept for when they show again, as the
//! library in `sources.go` keeps what each source has and the caches in
//! `ui_main.go`, `ui_pages.go`, `ui_browse.go`, `ui_album.go`, `ui_artist.go`,
//! `ui_podcast.go` and `ui_search.go` keep them.

use crate::{PageData, Route};
use jiyin_core::{Playlist, Track};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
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

/// The local (UTC+8) calendar day number for `secs`, used to keep daily
/// pages for one day and expire them at the next.
pub(crate) fn day_of(secs: u64) -> i64 {
    ((secs as i64) + 8 * 3600).div_euclid(86400)
}

pub(crate) fn today() -> i64 {
    day_of(now_secs())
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

static DISK_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Sets the folder pages are kept in across runs and drops files that have
/// outlived their kind's lifetime.
pub(crate) fn init_disk(dir: PathBuf) {
    let _ = std::fs::create_dir_all(&dir);
    let _ = DISK_DIR.set(dir.clone());
    cleanup_disk(&dir);
}

fn disk_dir() -> Option<&'static Path> {
    DISK_DIR.get().map(PathBuf::as_path)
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
    /// Keys in the order they were put, oldest first, for trimming.
    order: Vec<PageKey>,
}

impl PageCache {
    pub(crate) fn get(&self, key: &PageKey) -> Option<&PageData> {
        self.pages.get(key).map(|page| &page.data)
    }

    pub(crate) fn contains(&self, key: &PageKey) -> bool {
        self.pages.contains_key(key)
    }

    pub(crate) fn len(&self) -> usize {
        self.pages.len()
    }

    /// Gives back the memory of pages away from the one showing while the
    /// window is minimized, keeping that page and the two most recent ones.
    /// The rest stay on disk and come back when opened again.
    pub(crate) fn shrink_memory(&mut self, current: &PageKey) {
        let mut keep: HashSet<PageKey> = HashSet::new();
        keep.insert(current.clone());
        for key in self.order.iter().rev() {
            if keep.len() >= 3 {
                break;
            }
            keep.insert(key.clone());
        }
        self.pages.retain(|key, _| keep.contains(key));
        self.order.retain(|key| keep.contains(key));
    }

    /// Whether a refresh of `key` is already on its way.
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
        self.pages.insert(
            key.clone(),
            CachedPage {
                data,
                at: now,
                day,
                refreshing: false,
                rev,
            },
        );
        self.order.retain(|kept| kept != &key);
        self.order.push(key.clone());
        self.trim(&key);
    }

    /// Reads a page kept from an earlier run, if it is still fresh for its
    /// kind, and keeps it in memory from now on. This is what makes home and
    /// daily picks open at once for the rest of the day without downloading,
    /// and refreshes them once the day turns.
    pub(crate) fn disk_get(&mut self, key: &PageKey, now: Instant) -> Option<PageData> {
        let path = page_file(key)?;
        let text = std::fs::read_to_string(&path).ok()?;
        let disk: DiskPage = match serde_json::from_str(&text) {
            Ok(disk) => disk,
            Err(_) => {
                let _ = std::fs::remove_file(&path);
                return None;
            }
        };
        if disk_expired(&key.route, disk.day, disk.saved, now_secs()) {
            let _ = std::fs::remove_file(&path);
            return None;
        }
        let data = disk.data;
        self.insert_loaded(key.clone(), data.clone(), now, disk.day);
        Some(data)
    }

    /// Keeps a change the app made to `key`'s page, so a refresh asked before
    /// it does not undo it.
    pub(crate) fn update(&mut self, key: &PageKey, data: PageData) {
        let mut day = None;
        if let Some(page) = self.pages.get_mut(key) {
            page.data = data;
            page.rev += 1;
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
        let day = page.day;
        let data = page.data.clone();
        self.trim(key);
        persist(key, &data, day);
        true
    }

    /// Drops the page of `key`.
    pub(crate) fn remove(&mut self, key: &PageKey) {
        self.pages.remove(key);
        self.order.retain(|kept| kept != key);
        if let Some(path) = page_file(key) {
            let _ = std::fs::remove_file(path);
        }
    }

    /// Drops every page a source answered, as `forget` in `sources.go` does.
    pub(crate) fn remove_source(&mut self, source: &str) {
        self.pages.retain(|key, _| key.source != source);
        self.order.retain(|key| key.source != source);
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
    /// itself, as `trimCache` in `sources.go` caps its maps.
    fn trim(&mut self, keep: &PageKey) {
        let limit = if matches!(keep.route, Route::Search { .. }) {
            SEARCHES_LIMIT
        } else {
            PAGES_LIMIT
        };
        let mut count = self
            .pages
            .keys()
            .filter(|key| same_kind(&key.route, &keep.route))
            .count();
        while count > limit {
            let Some(at) = self.order.iter().position(|key| {
                key != keep && same_kind(&key.route, &keep.route)
            }) else {
                break;
            };
            let gone = self.order.remove(at);
            self.pages.remove(&gone);
            count -= 1;
        }
    }
}

/// Writes a page to the disk cache without holding the UI thread: the write
/// runs on its own small thread and lands through a rename so a half-written
/// file is never read.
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
    let Ok(text) = serde_json::to_string(&disk) else {
        return;
    };
    static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let serial = WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp-{}-{serial}", std::process::id()));
    std::thread::spawn(move || {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if std::fs::write(&tmp, text).is_ok() {
            if std::fs::rename(&tmp, &path).is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
        }
    });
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
}
