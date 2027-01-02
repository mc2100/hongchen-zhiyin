use super::*;
use super::topbar::*;
use super::dialogs::*;
use super::matrix::*;

pub(crate) fn load_page(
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
pub(crate) fn home_lists(source: &dyn Source, page: Browse) -> Browse {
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


/// What a page that would not load says first, by what it is, as the messages
/// `problem` in `sources.go` is given say it.
pub(crate) fn load_failed_fallback(route: &Route, lang: crate::settings::Language) -> &'static str {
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


pub(crate) fn station_feed(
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


/// Whether Now Playing covers the page: open all the way, rested in place
/// and not held, as `npT >= 1 && npShift == 0 && !npHeld` is checked in
/// `ui_nowplaying.go` and `ui_main.go`.
pub(crate) fn np_covers(now_playing: bool, now_t: f32, now_pull: f32, now_held: bool) -> bool {
    now_playing && now_t >= 1.0 && now_pull == 0.0 && !now_held
}

// ---------------------------------------------------------------------------
// R4: dev-only state-matrix audit page (DESIGN_SYSTEM.md 5.4).
//
// Reachable only through Ctrl+Shift+F12; the flag defaults off and the page
// never appears in the normal navigation. The matrix lays the six control
// states side by side for the light and dark themes, drawn from the shared
// semantic tokens. Where a real pseudo-state cannot be mounted with the
// current GPUI controls, a static swatch + label keeps the real token value;
// no theme color is invented here.
// ---------------------------------------------------------------------------


/// Whether content lies above or below the page's visible part, as the
/// `pageScroll` watch in `ui_main.go` reads `Y` and `MaxY`: under the top
/// only once scrolled down past it, under the player bar while there is more
/// than `extra` past the bottom.
/// One 16 ms step of the 180 ms fade the page's scroll edges take, as
/// `edgeShown` in `ui_main.go` animates them.
pub(crate) fn edge_step(value: f32, target: f32, dt: f32) -> f32 {
    let step = dt.clamp(0.0, 0.07) / 0.18;
    if value < target {
        (value + step).min(target)
    } else {
        (value - step).max(target)
    }
}


pub(crate) fn scroll_edges(offset: f32, max: f32, extra: f32) -> (bool, bool) {
    (offset > 0.5, max - offset > extra + 0.5)
}


/// The room a page leaves past its bottom before its edge shows: 48 for the
/// card pages, 32 for the lists, as the `pageScroll` watch in `ui_main.go`
/// sets them.
pub(crate) fn page_extra(route: &Route) -> f32 {
    match route {
        Route::Home | Route::Shows | Route::Stations | Route::Plugins => 48.,
        _ => 32.,
    }
}


impl AppView {

    /// Puts the app in the light or the dark the listener chose, or the one
    /// the system is in.
    pub(crate) fn apply_appearance(&self, window: &mut Window, cx: &mut Context<Self>) {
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
        // The always-on switch follows the saved choice; it is independent of
        // the light/dark theme and is re-applied after the theme install above.
        crate::scrollbar::set_always_visible(self.settings.always_show_scrollbar);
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
    pub(crate) fn cover_from_page(data: &PageData) -> Option<String> {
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


    pub(crate) fn pick_track_cover(section: &Section) -> Option<String> {
        Self::pick_covers(section.tracks.iter())
    }


    pub(crate) fn pick_covers<'a>(tracks: impl Iterator<Item = &'a Track>) -> Option<String> {
        tracks
            .filter_map(|track| track.album.image_url.clone())
            .find(|url| !url.is_empty())
    }


    /// Looks up a song cover for the cards on the page that have none: home's
    /// link cards, and playlists whose source gave neither a picture nor any
    /// songs. One low-priority background job runs at a time; the next card
    /// waits for the previous one to land, and a result for a page already left
    /// is dropped. Only the lightweight source call for the card's route is
    /// made, never a full page load.
    pub(crate) fn prefetch_missing_covers(&mut self, cx: &mut Context<Self>) {
        if self.cover_prefetch_active {
            return;
        }
        let Some(PageData::Browse(browse)) = self.page.as_ref() else {
            return;
        };
        let browse = browse.clone();
        let Some(info) = self.infos.get(self.active) else {
            return;
        };
        let source_id = info.id.clone();
        // The first card still missing a cover, in list order; the chain walks
        // through the rest only after this one lands.
        let mut job: Option<(String, Route, String)> = None;
        'outer: for section in &browse.sections {
            for link in &section.links {
                if link.image_url.as_deref().is_some_and(|u| !u.is_empty()) {
                    continue;
                }
                let key = format!("{source_id}:{}", link.page);
                if self.link_covers.contains_key(&key)
                    || self.missing_covers.contains(&key)
                    || self.cover_prefetching.contains(&format!("link:{key}"))
                {
                    continue;
                }
                job = Some((format!("link:{key}"), Route::Browse(link.page.clone()), key));
                break 'outer;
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
                {
                    continue;
                }
                job = Some((format!("pl:{key}"), Route::Playlist(playlist.id.clone()), key));
                break 'outer;
            }
        }
        let Some((job_id, route, store_key)) = job else {
            return;
        };
        let Some(source) = self.sources.get(self.active).cloned() else {
            return;
        };
        // A page kept on disk already knows a song cover; no network needed.
        let cache_key = PageKey::new(source_id.clone(), route.clone());
        if let Some(data) = self.page_cache.disk_get(&cache_key, Instant::now()) {
            if let Some(cover) = Self::cover_from_page(&data) {
                self.store_cover(&job_id, &store_key, cover);
            } else {
                self.missing_covers.insert(store_key);
            }
            cx.notify();
            // Chain the next card, if this page still shows.
            self.prefetch_missing_covers(cx);
            return;
        }
        let generation = self.generation;
        let active = self.active;
        let route_marker = self.route.clone();
        self.cover_prefetching.insert(job_id.clone());
        self.cover_prefetch_active = true;
        let job_for_task = job_id.clone();
        let store_for_task = store_key.clone();
        let source_for_task = source;
        let cache_route = route.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    Self::cover_for_route(source_for_task.as_ref(), &cache_route)
                })
                .await;
            this.update(cx, |view, cx| {
                view.cover_prefetch_active = false;
                view.cover_prefetching.remove(&job_for_task);
                // The page changed while the job was on its way: drop it.
                let still_here = view.generation == generation
                    && view.active == active
                    && view.route == route_marker;
                if let Some(cover) = result {
                    if still_here {
                        view.store_cover(&job_for_task, &store_for_task, cover);
                    }
                } else if still_here {
                    view.missing_covers.insert(store_for_task);
                }
                if still_here {
                    // Next card in line, if any.
                    view.prefetch_missing_covers(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }


    /// Lightweight cover lookup for one card route: the dedicated source
    /// method only, extracting the first usable cover URL, with no full page
    /// assembly.
    pub(crate) fn cover_for_route(source: &dyn Source, route: &Route) -> Option<String> {
        match route {
            Route::Playlist(id) => source.playlist(id).ok().and_then(|playlist| {
                playlist
                    .image_url
                    .clone()
                    .filter(|url| !url.is_empty())
                    .or_else(|| Self::playlist_cover_of(&playlist))
            }),
            Route::Album(id) => source
                .album(id)
                .ok()
                .and_then(|album| Self::pick_covers(album.tracks.iter())),
            Route::Artist(id) => source
                .artist(id)
                .ok()
                .and_then(|artist| Self::pick_covers(artist.tracks.iter())),
            Route::Browse(page) => source.browse(page).ok().and_then(|browse| {
                for section in &browse.sections {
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
            }),
            _ => None,
        }
    }


    pub(crate) fn store_cover(&mut self, job_id: &str, store_key: &str, cover: String) {
        self.cover_prefetching.remove(job_id);
        if job_id.starts_with("link:") {
            self.link_covers.insert(store_key.to_string(), cover);
        } else {
            self.playlist_covers.insert(store_key.to_string(), cover);
        }
    }


    /// Remembers the cover picked for the playlist showing now, when it had
    /// none of its own, so its sidebar row shows the same picture.
    pub(crate) fn remember_playlist_cover(&mut self) {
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


    pub(crate) fn after_navigate(&mut self, cx: &mut Context<Self>) {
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
        self.stage.prewarm_suppressed = false;
        self.np_gesture.np_pointer_in = true;
        self.np_reveal = 1.0;
        self.np_reveal_gen += 1;
    }


    /// Fades Now Playing's tabs and close button in while the pointer is in
    /// the window, and out when it leaves, as `reveal` in
    /// `ui_nowplaying.go` does over 200 ms.
    pub(crate) fn set_np_pointer(&mut self, inside: bool, cx: &mut Context<Self>) {
        if self.np_gesture.np_pointer_in == inside {
            return;
        }
        self.np_gesture.np_pointer_in = inside;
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
                if view.np_reveal_gen == generation && !view.np_gesture.np_pointer_in {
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
        self.np_gesture.cover_enter_gen += 1;
        if cx.reduce_motion() {
            self.cover_enter = 0.0;
            self.np_gesture.cover_enter_v = 0.0;
            cx.notify();
            return;
        }
        self.cover_enter = dir * 0.5;
        self.np_gesture.cover_enter_v = 0.0;
        let generation = self.np_gesture.cover_enter_gen;
        let frame = self.frame_interval();
        cx.notify();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(frame).await;
            let keep = this
                .update(cx, |view, cx| {
                    if view.np_gesture.cover_enter_gen != generation {
                        return false;
                    }
                    if cx.reduce_motion() {
                        view.cover_enter = 0.0;
                        view.np_gesture.cover_enter_v = 0.0;
                        cx.notify();
                        return false;
                    }
                    let dt = view.frame_secs();
                    let (value, velocity) = crate::now_playing::slide_step(
                        view.cover_enter,
                        view.np_gesture.cover_enter_v,
                        dt,
                    );
                    view.cover_enter = value;
                    view.np_gesture.cover_enter_v = velocity;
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
        self.np_gesture.cover_shine_gen += 1;
        if cx.reduce_motion() {
            self.cover_shine = target;
            cx.notify();
            return;
        }
        let generation = self.np_gesture.cover_shine_gen;
        let frame = self.frame_interval();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(frame).await;
            let keep = this
                .update(cx, |view, cx| {
                    if view.np_gesture.cover_shine_gen != generation {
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


    pub(crate) fn step_bars(&mut self) {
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
    pub(crate) fn scroll_edges(&self) -> (bool, bool) {
        let offset = -f32::from(self.page_scroll.offset().y);
        let max = f32::from(self.page_scroll.max_offset().y);
        scroll_edges(offset, max, page_extra(&self.route))
    }


    /// A new page starts at its top, as `scrolled` in `ui_main.go` resets
    /// `pageScroll`; while Now Playing covers the page showing, its place
    /// stays.
    pub(crate) fn note_scrolled(&mut self) {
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
    pub(crate) fn freshen(&mut self, cx: &mut Context<Self>) {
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
    pub(crate) fn current_page_key(&self) -> Option<PageKey> {
        if matches!(self.route, Route::Settings | Route::Plugins) {
            return None;
        }
        let info = self.infos.get(self.active)?;
        Some(PageKey::new(info.id.clone(), self.route.clone()))
    }


    /// Keeps the page showing as the app changed it, so it shows so again and
    /// a refresh asked before the change does not undo it.
    pub(crate) fn remember_page(&mut self) {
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
    pub(crate) fn forget_current_page(&mut self) {
        let Some(key) = self.current_page_key() else {
            return;
        };
        self.page_cache.remove(&key);
        self.pending_loads.remove(&key);
    }


    /// Forgets every page a source answered, as `forget` in `sources.go` does
    /// when its settings, account or library changed.
    pub(crate) fn forget_source_pages(&mut self, index: usize) {
        let Some(info) = self.infos.get(index) else {
            return;
        };
        let id = info.id.clone();
        self.page_cache.remove_source(&id);
        self.pending_loads.retain(|key, _| key.source != id);
    }


    /// Drops what is on its way to the next page of a list, as another page
    /// showing takes its place.
    pub(crate) fn reset_paging(&mut self) {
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
    pub(crate) fn load(&mut self, cx: &mut Context<Self>) {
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
    pub(crate) fn reload_page(&mut self, cx: &mut Context<Self>) {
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
    pub(crate) fn start_load(&mut self, key: PageKey, cx: &mut Context<Self>) {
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
    pub(crate) fn start_refresh(&mut self, key: PageKey, cx: &mut Context<Self>) {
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

impl Render for AppView {

    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Keep the app-wide scrollbar switch in step with the saved setting on
        // every frame; the setter is one relaxed atomic store, so this stays
        // free and a setting change takes effect on the next repaint.
        crate::scrollbar::set_always_visible(self.settings.always_show_scrollbar);
        let perf_t0 = perf_on().then(std::time::Instant::now);
        crate::lazy::bind_view(cx.entity().downgrade());
        if self.now_playing != self.np_gesture.now_anim_open {
            self.np_gesture.now_anim_open = self.now_playing;
            self.start_now_animation(cx);
        }
        if !self.plugins.pending_plugins.is_empty() {
            let pending: Vec<String> = self.plugins.pending_plugins.drain(..).collect();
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
        if want_transparent && !was_transparent && !self.stage.heavy_host_revealed {
            self.stage.heavy_veil_since = Some(std::time::Instant::now());
        }
        self.stage.transparent_appearance = true;
        self.main_transparent = want_transparent;
        let _ = heavy_live;
        // WebView2 does not paint its first frame until its window is actually
        // unoccluded, so uncovering a new host briefly shows WebView2's white
        // default surface (~150 ms). Paint the theme background over the stage
        // as a native veil while that first frame arrives, then fade it out;
        // the native top bar/tabs/transport stay drawn above it the whole time.
        let veil_alpha = if self.main_transparent {
            if let Some(t) = self.stage.heavy_veil_since {
                let e = t.elapsed().as_secs_f32();
                if e < 0.12 {
                    Some(1.0)
                } else if e < 0.32 {
                    Some((1.0 - (e - 0.12) / 0.20).clamp(0.0, 1.0))
                } else {
                    self.stage.heavy_veil_since = None;
                    self.stage.heavy_host_revealed = true;
                    None
                }
            } else {
                None
            }
        } else {
            self.stage.heavy_veil_since = None;
            None
        };
        // The main window stays borderless for its whole lifetime (applied at
        // creation), so entering/leaving the heavy stage never changes window
        // style or client geometry. The corner preference is a global window
        // look: rounded or square on every page, including the heavy stage.
        let round = self.settings.floating.window_round_corners;
        if self.stage.stage_round_applied != Some(round) {
            jiyin_platform::set_stage_round(self.main_hwnd, round);
            self.stage.stage_round_applied = Some(round);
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
        view.schedule_child_sync(cx);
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
                                .child(if self.dev_matrix {
                                    render_state_matrix(self, window, cx)
                                } else {
                                    home::render(self, window, cx)
                                })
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
                                .child(self.player_bar_view.clone()),
                        ),
                )
            })
            .when(self.now_playing || self.now_t > 0.0, |root| {
                root.child(now_playing::render(self, window, cx))
            });
        if self.naming.is_some() {
            root = root.child(naming_dialog(self, &theme, cx));
        }
        if self.plugins.plugin_dialog_open {
            root = root.child(plugin_install_dialog(self, &theme, cx));
        }
        if self.plugin_detail.is_some() {
            root = root.child(plugin_detail_dialog(self, window, &theme, cx));
        }
        if self.plugins.deleting_plugin.is_some() {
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
        // Keep the display-frame callback loop armed while the backdrop is
        // animating (vsync-aligned pacing, independent of the background
        // ticker's coarse timer).
        self.ensure_backdrop_frame_loop(window, cx);
        root.into_any_element()
    }
}
