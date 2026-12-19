//! The pages a source answered, kept for when they show again, as the
//! library in `sources.go` keeps what each source has and the caches in
//! `ui_main.go`, `ui_pages.go`, `ui_browse.go`, `ui_album.go`, `ui_artist.go`,
//! `ui_podcast.go` and `ui_search.go` keep them.

use crate::{PageData, Route};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long what Home shows stays good, as `homeFresh` in `ui_main.go`.
pub(crate) const HOME_FRESH: Duration = Duration::from_secs(60 * 60);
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
    refreshing: bool,
    rev: u64,
}

/// How long a page of `route` stays as it is before it is asked for anew, or
/// none when it is kept as loaded, as MyGo keeps albums, artists, podcasts,
/// saved albums, stations and searches.
pub(crate) fn stale_after(route: &Route) -> Option<Duration> {
    match route {
        Route::Home => Some(HOME_FRESH),
        Route::Playlist(_) | Route::Liked | Route::Browse(_) => Some(LISTS_FRESH),
        _ => None,
    }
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
        stale_after(&key.route)
            .is_some_and(|span| now.saturating_duration_since(page.at) > span)
    }

    /// Keeps an answer for `key` in place of what was kept, as a load does.
    pub(crate) fn insert(&mut self, key: PageKey, data: PageData, now: Instant) {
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
                refreshing: false,
                rev,
            },
        );
        self.order.retain(|kept| kept != &key);
        self.order.push(key.clone());
        self.trim(&key);
    }

    /// Keeps a change the app made to `key`'s page, so a refresh asked before
    /// it does not undo it.
    pub(crate) fn update(&mut self, key: &PageKey, data: PageData) {
        if let Some(page) = self.pages.get_mut(key) {
            page.data = data;
            page.rev += 1;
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
        page.rev += 1;
        self.trim(key);
        true
    }

    /// Drops the page of `key`.
    pub(crate) fn remove(&mut self, key: &PageKey) {
        self.pages.remove(key);
        self.order.retain(|kept| kept != key);
    }

    /// Drops every page a source answered, as `forget` in `sources.go` does.
    pub(crate) fn remove_source(&mut self, source: &str) {
        self.pages.retain(|key, _| key.source != source);
        self.order.retain(|key| key.source != source);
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

/// Whether two routes show a page of the same kind, so they share a cap.
fn same_kind(a: &Route, b: &Route) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b)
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
    fn home_stays_fresh_for_an_hour() {
        let mut cache = PageCache::default();
        let now = Instant::now();
        let key = PageKey::new("fake", Route::Home);
        cache.insert(key.clone(), page("Home"), now);
        assert!(!cache.is_due(&key, now + Duration::from_secs(30 * 60)));
        assert!(cache.is_due(&key, now + HOME_FRESH + Duration::from_millis(1)));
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
}
