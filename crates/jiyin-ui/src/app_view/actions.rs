use super::*;
use super::layout::*;
use super::dialogs::*;

impl AppView {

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
    pub(crate) fn setting_saved(&mut self, index: usize, cx: &mut Context<Self>) {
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


    pub(crate) fn load_account_at(&mut self, index: usize, force: bool, cx: &mut Context<Self>) {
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
    pub(crate) fn after_account(&mut self, index: usize, cx: &mut Context<Self>) {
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
    pub(crate) fn problem(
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
    pub(crate) fn playback_failed(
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
    pub(crate) fn radio_failed(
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
    pub(crate) fn action_failed(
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
                self.schedule_child_sync(cx);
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
        self.schedule_child_sync(cx);
        let message = i18n::left_radio(self.lang, &label);
        self.toast(message, cx);
    }


    /// Gives the radio playback was left on the feed that fills its queue
    /// again.
    pub(crate) fn attach_restored_radio(&self) {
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
    pub(crate) fn is_typing(&self, window: &Window, cx: &App) -> bool {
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


    pub(crate) fn agent_show(&mut self, view: &str, cx: &mut Context<Self>) -> Result<String, String> {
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
                    self.stage.prewarm_suppressed = false;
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
    pub(crate) fn check_updates_automatically(&mut self, cx: &mut Context<Self>) {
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
    pub(crate) fn download_update(&mut self, release: updates::Release, stage: bool, cx: &mut Context<Self>) {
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
    pub(crate) fn download_failed(&mut self, index: usize, error: SourceError, cx: &mut Context<Self>) {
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
            && self.stage.folia_stage.is_active()
            && self.stage.folia_stage.host_shown();
        if pane == now_playing::NowPane::Stage
            && self.settings.floating.heavy_stage
            && crate::style_pack::stage_available()
            && !heavy_ready
        {
            // Heavy stage host is not painted yet: keep the pane the user was
            // looking at on screen and let sync_heavy_stage commit Stage only
            // once WebView2 has produced its first real frame. An explicit
            // entry lifts any leftover prewarm suppression immediately so the
            // host starts from this entry instead of waiting for a fresh
            // background prewarm.
            self.pending_heavy_stage = true;
            self.stage.prewarm_suppressed = false;
            self.np_gesture.np_pointer_in = true;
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
    pub(crate) fn apply_transition(&mut self, cx: &mut Context<Self>) {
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
        if self.stage.folia_stage.is_active() && !self.stage.folia_stage.ensure_alive() {
            let msg = self.stage.folia_stage.error().unwrap_or("Folia 舞台宿主已退出").to_string();
            self.stage.folia_stage.stop();
            if self.settings.floating.heavy_stage {
                self.settings.floating.heavy_stage = false;
                self.settings.save();
            }
            self.toast = Some(msg);
            cx.notify();
        }
        jiyin_platform::set_stage_host_window(self.stage.folia_stage.host_hwnd());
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
        // An explicit Stage entry overrides any leftover prewarm suppression:
        // the user asked for the stage, so the parked host must be allowed to
        // mount / reveal immediately instead of waiting for a fresh prewarm.
        if wants_stage && self.now_playing {
            self.stage.prewarm_suppressed = false;
        }
        // Resuming playback after an idle stop also lifts suppression once, so
        // the host can warm up in the background again (still never a timer
        // that restarts every 5 minutes).
        if snapshot.playing {
            self.stage.prewarm_suppressed = false;
        }
        let allowed = crate::folia_stage::stage_host_allowed(
            heavy,
            visible_window,
            self.now_playing,
            wants_stage,
            self.settings.floating.heavy_stage_prewarm,
            self.stage.prewarm_suppressed,
        );
        let visible = allowed && self.now_playing && wants_stage;
        // Deferred teardown: WebView2 is hidden only after an opaque GPUI
        // frame is already covering it. Previously stop() hid the host in the
        // same tick that switched panes, before the next opaque frame was
        // painted, showing a black/desktop gap while switching.
        if self.stage.heavy_stop_pending {
            if heavy && visible {
                self.stage.heavy_stop_pending = false;
                self.stage.heavy_warm_since = None;
            } else if !self.main_transparent {
                self.stage.heavy_stop_pending = false;
                self.stage.heavy_warm_since = None;
                if self.stage.folia_stage.is_active() || self.stage.folia_stage.error().is_some() {
                    self.stage.folia_stage.stop();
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
            self.stage.heavy_warm_since = None;
            if self.stage.folia_stage.is_active() || self.stage.folia_stage.error().is_some() {
                if self.main_transparent {
                    self.stage.heavy_stop_pending = true;
                    cx.notify();
                } else {
                    self.stage.folia_stage.stop();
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
            if !self.stage.folia_stage.is_active() {
                let fps = self.settings.floating.heavy_stage_fps;
                let scale = self.settings.floating.heavy_stage_render_scale;
                let aa = self.settings.floating.heavy_stage_antialias.clone();
                if let Err(err) = self.stage.folia_stage.start(self.main_hwnd, fps, scale, &aa) {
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
            if self.stage.folia_stage.is_active() {
                // Feed the prewarm host its real config/telemetry so Folia
                // renders the actual stage beneath the opaque window.
                let zh = self.lang == crate::settings::Language::Chinese;
                let key = crate::folia_stage::config_key(snapshot, &self.settings, accent_hue, zh);
                let cfg = if self.stage.folia_stage.config_changed(key) {
                    let bg = self.settings.floating.heavy_stage_bg_custom.trim().to_string();
                    self.stage.folia_stage.set_custom_bg(if bg.is_empty() { None } else { Some(std::path::PathBuf::from(bg)) });
                    let bg_url = self.stage.folia_stage.custom_bg_url();
                    let snap = snapshot.clone();
                    let settings = self.settings.clone();
                    Some(self.stage.folia_stage.config_for(key, || crate::folia_stage::build_config(&snap, &settings, accent_hue, zh, bg_url.as_deref())))
                } else {
                    None
                };
                let style_mods_changed = if cfg.is_some() {
                    self.stage.folia_stage
                        .set_style_mods(&self.settings.floating.heavy_stage_lyrics_style)
                } else {
                    false
                };
                // The parked host sits behind the opaque main window: its rAF
                // is paused and nothing consumes a 120 Hz clock/spectrum push.
                // Publishing every frame serialised 4 JSON payloads and woke
                // the SSE writer each time (sentAtMs always changed), which
                // competed with the visible light-stage animation for the UI
                // thread. Send immediately on config/style changes, otherwise
                // keep it alive at 1 Hz.
                let warm_now = std::time::Instant::now();
                let warm_due = cfg.is_some()
                    || style_mods_changed
                    || self
                        .stage
                        .warm_publish_at
                        .is_none_or(|at| warm_now.duration_since(at) >= Duration::from_secs(1));
                if warm_due {
                    let levels = self.player.levels();
                    let (clock, audio, hud) =
                        crate::folia_stage::build_telemetry(snapshot, &self.settings, zh, levels);
                    self.stage.folia_stage.publish(cfg, clock, audio, hud);
                    self.stage.warm_publish_at = Some(warm_now);
                    // Parked host still runs the page; watch for a lost/failed
                    // quality reload and roll it back before the next entry.
                    if let Some(fb) =
                        self.stage.folia_stage.check_quality(std::time::Instant::now())
                    {
                        // reflect the safe quality in settings so the UI never keeps
                        // showing the rejected value and sync_quality stays a no-op.
                        if (self.settings.floating.heavy_stage_render_scale - fb.scale).abs()
                            > 0.0001
                            || self.settings.floating.heavy_stage_antialias != fb.aa
                        {
                            self.settings.floating.heavy_stage_render_scale = fb.scale;
                            self.settings.floating.heavy_stage_antialias = fb.aa.to_string();
                            self.settings.save();
                            cx.notify();
                        }
                    }
                }
                if style_mods_changed {
                    self.stage.folia_stage.reload_page();
                }
                if snapshot.playing {
                    // While playing, keep resetting the idle timer so only a
                    // continuous paused/stopped stretch can ever trigger the
                    // memory reclaim below.
                    self.stage.heavy_warm_since = Some(std::time::Instant::now());
                } else if self.stage.heavy_warm_since.is_none() {
                    self.stage.heavy_warm_since = Some(std::time::Instant::now());
                }
                // Keep the parked host warm for the whole listening session:
                // stopping it after 5 minutes made every later Stage entry a
                // cold WebView2 boot (the reported "wait ages" bug). The
                // timeout now only reclaims memory after a long *paused/stopped*
                // idle stretch; while playing, the parked host stays alive
                // (rAF paused, zero GPU work) so entries stay instant, and the
                // suppression below prevents any 5-minute restart loop.
                if self.stage.heavy_warm_since.is_some_and(|t| t.elapsed() >= Duration::from_secs(300)) {
                    self.stage.heavy_warm_since = None;
                    self.stage.folia_stage.stop();
                    self.stage.prewarm_suppressed = true;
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
        self.stage.heavy_warm_since = None;
        self.stage.prewarm_suppressed = false;
        if !self.stage.folia_stage.is_active() {
            self.stage.heavy_host_revealed = false;
            self.stage.heavy_veil_since = None;
            let fps = self.settings.floating.heavy_stage_fps;
            let scale = self.settings.floating.heavy_stage_render_scale;
            let aa = self.settings.floating.heavy_stage_antialias.clone();
            if let Err(err) = self.stage.folia_stage.start(self.main_hwnd, fps, scale, &aa) {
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
        self.stage.folia_stage.sync_quality(
            self.settings.floating.heavy_stage_fps,
            self.settings.floating.heavy_stage_render_scale,
            &self.settings.floating.heavy_stage_antialias,
        );
        // Confirm a successful quality reload, or roll a black/failed one back
        // to the last good preset. The guard suppresses duplicate reloads
        // while one is still in flight.
        if let Some(fb) = self.stage.folia_stage.check_quality(std::time::Instant::now()) {
            if (self.settings.floating.heavy_stage_render_scale - fb.scale).abs() > 0.0001
                || self.settings.floating.heavy_stage_antialias != fb.aa
            {
                self.settings.floating.heavy_stage_render_scale = fb.scale;
                self.settings.floating.heavy_stage_antialias = fb.aa.to_string();
                self.settings.save();
                cx.notify();
            }
        }
        // Apply HUD changes/actions before building this frame's payload.
        let patches = self.stage.folia_stage.take_patches();
        let actions = self.stage.folia_stage.take_actions();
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
        // Transport actions mutate the engine: refresh the bar/lyrics children
        // on the next main-thread pass, outside any child listener.
        self.schedule_child_sync(cx);
        if dirty {
            self.settings.save();
            if leave { cx.notify(); }
        }
        let levels = self.player.levels();
        let zh = self.lang == crate::settings::Language::Chinese;
        let key = crate::folia_stage::config_key(snapshot, &self.settings, accent_hue, zh);
        let cfg = if self.stage.folia_stage.config_changed(key) {
            let bg = self.settings.floating.heavy_stage_bg_custom.trim().to_string();
            self.stage.folia_stage.set_custom_bg(if bg.is_empty() { None } else { Some(std::path::PathBuf::from(bg)) });
            let bg_url = self.stage.folia_stage.custom_bg_url();
            let snap = snapshot.clone();
            let settings = self.settings.clone();
            Some(self.stage.folia_stage.config_for(key, || crate::folia_stage::build_config(&snap, &settings, accent_hue, zh, bg_url.as_deref())))
        } else {
            None
        };
        let style_mods_changed = if cfg.is_some() {
            self.stage.folia_stage
                .set_style_mods(&self.settings.floating.heavy_stage_lyrics_style)
        } else {
            false
        };
        let (clock, audio, hud) = crate::folia_stage::build_telemetry(snapshot, &self.settings, zh, levels);
        self.stage.folia_stage.publish(cfg, clock, audio, hud);
        // The visible host is fed every frame; clear the parked keep-alive
        // stamp so returning to a parked pane pushes a fresh frame at once.
        self.stage.warm_publish_at = None;
        if style_mods_changed {
            self.stage.folia_stage.reload_page();
        }
        self.push_heavy_rect();
        // The host is visible behind our still-opaque window and has painted
        // its first real frame: commit the pending Stage tab now. The next
        // render makes the main window transparent over the already-painted
        // Folia canvas, so the user sees one direct switch instead of a dark
        // placeholder or loading hint flash.
        if self.pending_heavy_stage && self.stage.folia_stage.host_shown() {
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
        if !self.stage.folia_stage.is_active() {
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
                && self.stage.folia_stage.is_active()
                && self.window_visible
                && self.now_playing
            {
                self.park_heavy_rect();
            }
            return;
        };
        self.stage.folia_stage.set_rect(rect, self.window_scale);
    }


    /// Keeps the warm Folia host parked at the full stage viewport while the
    /// main window is opaque on another pane. The host window remains visible
    /// behind main (no state change on return) but its animation is frozen.
    pub(crate) fn park_heavy_rect(&mut self) {
        if !self.stage.folia_stage.is_active() {
            return;
        }
        let rect = self.stage_view_rect.filter(|(_, _, w, h)| *w > 2.0 && *h > 2.0);
        if self.now_playing {
            if let Some(rect) = rect {
                self.stage.folia_stage.set_warm_rect(Some(rect), self.window_scale);
            } else {
                self.stage.folia_stage.set_warm_full(self.window_scale);
            }
        } else {
            // Main-interface prewarm: no Now Playing viewport yet; fill the
            // whole client behind the opaque window so the first song click
            // into Stage shows an already-painted Folia frame.
            self.stage.folia_stage.set_warm_full(self.window_scale);
        }
    }


    /// True when the host has confirmed it is visible at the full-window rect
    /// and the main window can safely turn transparent behind its chrome.
    pub(crate) fn folia_full_visible(&self) -> bool {
        self.settings.floating.heavy_stage
            && crate::style_pack::stage_available()
            && self.folia_stage_active()
            && self.stage.folia_stage.host_shown()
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
        self.stage.folia_stage.is_active()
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

    pub(crate) fn frame_interval(&self) -> Duration {
        let fps = crate::settings::clamp_animation_fps(self.animation_fps()) as f64;
        // Exact fractional interval: 120 fps on a 240 Hz panel is exactly two
        // 4.1667 ms vsyncs (8.3333 ms). Integer-microsecond truncation to
        // 8333 µs drifted 0.33 µs earlier per frame against the vsync grid and
        // eventually pulled a draw one vsync early (a half-step hitch every
        // ~100 s); `from_secs_f64` locks the deadline grid to the real period.
        Duration::from_secs_f64(1.0 / fps.max(8.0))
    }

    fn animation_fps(&self) -> u32 {
        crate::settings::clamp_animation_fps(self.settings.animation_fps)
    }

    /// Whether the heavy/Folia stage or native stage host currently covers the
    /// light Now Playing backdrop. While covered, the light stage must not
    /// advance, notify or paint at all.
    pub(crate) fn light_stage_covered(&self) -> bool {
        self.stage_host.is_rendering()
            || self.folia_full_visible()
            || (self.folia_stage_active()
                && (self.now_pane == now_playing::NowPane::Stage || self.pending_heavy_stage))
    }

    /// Pushes the current read-only light-stage snapshot into the child
    /// `LightStageView` entity and marks it dirty. MUST be called outside the
    /// draw pass (display-frame callback / ticker): gpui-fast retained views
    /// clear dirty_views at the end of a frame, so notifying a child from
    /// inside the parent's render is lost and leaves it rendering only when
    /// some unrelated state happens to invalidate it (~4 fps).
    /// Drives the optional translation / pronunciation enrichment off the UI
    /// thread. Called once per ticker pass before the child snapshots sync:
    /// drains a finished job, publishes it into the engine (which ignores a
    /// stale track id), and starts at most one worker when the current track
    /// has plain lyrics and a provider is enabled. With both providers off it
    /// returns before touching the cache or spawning anything.
    pub(crate) fn pump_lyric_enrichment(&mut self) {
        if let Some(rx) = self.enrich_rx.take() {
            match rx.try_recv() {
                Ok((key, track_id, lines)) => {
                    self.enrich_inflight = None;
                    self.enrich_done_key = Some(key);
                    let current = self
                        .player
                        .snapshot()
                        .track
                        .as_ref()
                        .is_some_and(|t| t.id == track_id);
                    if current && !lines.is_empty() {
                        self.player.set_enriched_lyrics(track_id, lines);
                    }
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    // Still running on the worker thread; check again next tick.
                    self.enrich_rx = Some(rx);
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.enrich_inflight = None;
                    return;
                }
            }
        }
        if self.enrich_inflight.is_some() {
            return;
        }
        let snapshot = self.player.snapshot();
        let Some(track_id) = snapshot.track.as_ref().map(|t| t.id.clone()) else {
            return;
        };
        let Some(lines) = snapshot.lyrics.as_ref().filter(|l| !l.is_empty()) else {
            return;
        };
        let f = &self.settings.floating;
        let api_key = f.translation_api_key.trim();
        let api_url = f.translation_api_url.trim();
        let trans_on = match f.translation_provider.as_str() {
            "api" => !api_url.is_empty(),
            "local" => false, // local model components are a future download
            _ => false,
        };
        let p_api_url = f.pronunciation_api_url.trim();
        let pron_on = match f.pronunciation_provider.as_str() {
            "local" => true,
            "api" => !p_api_url.is_empty(),
            _ => false,
        };
        if !trans_on && !pron_on {
            // Both providers switched off: restore the plain lyrics once and
            // stop; no cache lookup, no worker, no network.
            if let Some((id, plain)) = self.enrich_plain.take() {
                if id == track_id {
                    self.player.set_enriched_lyrics(id, plain);
                }
            }
            self.enrich_done_key = None;
            return;
        }
        let tr = jiyin_lyrics::service::EnrichRequest {
            enabled: trans_on,
            provider: f.translation_provider.clone(),
            target_language: f.translation_target_lang.clone(),
            scheme: String::new(),
            api: jiyin_lyrics::api::ApiConfig {
                base_url: api_url.to_string(),
                api_key: api_key.to_string(),
                model: f.translation_model.clone(),
                target_language: f.translation_target_lang.clone(),
                timeout_ms: f.translation_timeout_ms,
                retries: f.translation_retries,
            },
            cache_enabled: f.translation_cache,
            cache_capacity: 512,
        };
        let ph = jiyin_lyrics::service::EnrichRequest {
            enabled: pron_on,
            provider: f.pronunciation_provider.clone(),
            target_language: f.pronunciation_target_lang.clone(),
            scheme: f.pronunciation_scheme.clone(),
            api: jiyin_lyrics::api::ApiConfig {
                base_url: p_api_url.to_string(),
                api_key: api_key.to_string(),
                model: f.translation_model.clone(),
                target_language: f.pronunciation_target_lang.clone(),
                timeout_ms: f.pronunciation_timeout_ms,
                retries: f.pronunciation_retries,
            },
            cache_enabled: f.pronunciation_cache,
            cache_capacity: 512,
        };
        let key = format!(
            "{track_id}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            tr.enabled,
            tr.provider,
            tr.target_language,
            tr.api.base_url,
            tr.api.model,
            tr.api.timeout_ms,
            tr.api.retries,
            ph.enabled,
            ph.provider,
            ph.target_language,
            ph.scheme,
            ph.api.base_url,
            ph.api.model,
            ph.api.timeout_ms,
            ph.api.retries,
        );
        if self.enrich_done_key.as_deref() == Some(key.as_str()) {
            return;
        }
        self.enrichment
            .configure_cache(tr.cache_enabled && ph.cache_enabled, 512);
        let (tx, rx) = std::sync::mpsc::channel();
        self.enrich_rx = Some(rx);
        self.enrich_inflight = Some(key.clone());
        let service = self.enrichment.clone();
        let mut work = lines.as_ref().clone();
        if self.enrich_plain.as_ref().map(|(id, _)| id != &track_id).unwrap_or(true) {
            self.enrich_plain = Some((track_id.clone(), lines.as_ref().clone()));
        }
        let ctx = jiyin_lyrics::enrich::EnrichContext {
            track_id: track_id.clone(),
            language: None,
        };
        // Fire-and-forget worker; the UI only polls the channel once per tick.
        let _ = jiyin_lyrics::service::EnrichmentService::spawn_worker(move || {
            service.enrich_lines(&mut work, &tr, &ph, &ctx);
            let _ = tx.send((key, track_id, work));
        });
    }

    /// Pushes the newest lyrics snapshot into the independent
    /// `LyricsPaneView` child. Called outside draw (ticker / frame loop) so
    /// the child rebuilds in the same frame instead of being cleared by
    /// gpui-fast's end-of-draw `dirty_views.clear()`.
    pub(crate) fn sync_lyrics_pane_view(&mut self, cx: &mut Context<Self>) {
        let snapshot = self.player.snapshot();
        let quiet = snapshot.track.as_ref().and_then(|track| {
            self.quiet_comment(
                track,
                snapshot.lyrics.as_ref().map(|lines| lines.as_slice()),
                snapshot.lyrics_loaded,
                snapshot.position,
            )
        });
        let mut next = crate::app_view::contract::LyricsPaneSnapshot::capture(
            &snapshot,
            self.lang,
            self.lyrics_height,
            cx.reduce_motion(),
        );
        next.quiet = quiet;
        self.lyrics_pane_view.update(cx, |pane, cx| {
            pane.sync(next, cx);
        });
    }
    /// Pushes the newest read-only player-bar snapshot into the independent
    /// `PlayerBarView` child and marks only it dirty. Called outside draw
    /// (ticker / dispatch path) so gpui-fast splices just the bar into the
    /// retained page instead of rebuilding the whole tree.
    pub(crate) fn sync_player_bar_view(&mut self, cx: &mut Context<Self>) {
        let snapshot = self.player.snapshot();
        let next = crate::app_view::contract::PlayerBarSnapshot::capture(
            self,
            &snapshot,
            cx.reduce_motion(),
        );
        self.player_bar_view.update(cx, |bar, cx| {
            bar.sync(next, cx);
        });
    }

    /// Refreshes the bar and lyrics children after a player transition
    /// (track change, play/pause, loading/ready, lyrics arriving). Called on
    /// the UI thread: from the ticker draining engine transitions and from
    /// transport command handlers. Must never run inside a child entity's own
    /// event listener — that would re-enter its borrow and panic (the R14
    /// double-rent lock).
    pub(crate) fn on_player_state_changed(&mut self, cx: &mut Context<Self>) {
        self.sync_lyrics_pane_view(cx);
        self.sync_player_bar_view(cx);
        cx.notify();
    }

    pub(crate) fn sync_light_stage_view(&mut self, cx: &mut Context<Self>) {
        if self.light_stage_covered() {
            return;
        }
        let (width, height) = self.light_stage_size;
        if width <= 1.0 || height <= 1.0 {
            return;
        }
        // Lightweight read of only the three backdrop inputs instead of
        // cloning the whole player snapshot (track/queue/lyrics/strings) on
        // every animation frame.
        let (playing, track_image, has_track) = self.player.stage_frame_bits();
        let capture = crate::app_view::contract::LightStageSnapshot::capture_parts(
            self, playing, track_image, has_track, width, height,
        );
        // Only the compact backdrop subset of Settings (two short Strings)
        // travels to the child; cloning all of Settings per frame allocated a
        // BTreeMap/HashMap and dozens of Strings at 120 Hz.
        let settings = now_playing::BackdropSettings::from_settings(&self.settings);
        self.light_stage_view.update(cx, |stage, cx| {
            stage.sync(capture, settings);
            cx.notify();
        });
    }

    /// Whether Now Playing's animated backdrop is on screen and advancing.
    fn backdrop_animation_wanted(&self, cx: &App) -> bool {
        if !self.now_playing || cx.reduce_motion() || self.light_stage_covered() {
            return false;
        }
        let (playing, _, has_track) = self.player.stage_frame_bits();
        playing
            && has_track
            && (self.settings.fog_backdrop
                || self.settings.playback_bg_motion
                    != crate::settings::PlaybackBackgroundMotion::Off)
    }

    /// Arms the display-frame callback loop that paces backdrop motion.
    ///
    /// Background timers on Windows wake on the system timer quantum
    /// (~15.6 ms, sometimes 31.2 ms), so a 120 fps setting actually produced
    /// ~65 timer ticks/s and ~63 irregular frame gaps; on a 240 Hz display
    /// each step landed on an alternating 3/4-vsync cadence and visibly
    /// juddered. `Window::on_next_frame` callbacks run on the platform's
    /// vsync-aligned frame schedule instead, and only notify (redraw) once
    /// the user's frame interval is due. Called from `render`; the guard
    /// keeps exactly one callback in flight.
    pub(crate) fn ensure_backdrop_frame_loop(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.backdrop_frame_armed || !self.backdrop_animation_wanted(cx) {
            return;
        }
        self.backdrop_frame_armed = true;
        self.backdrop_next_frame = Some(Instant::now());
        self.backdrop_parent_countdown = 0;
        self.backdrop_tick_at = None;
        schedule_backdrop_frame_tick(cx.entity().downgrade(), window);
    }

    /// How often the parent AppView is asked to repaint while the backdrop
    /// child repaints every frame on its own. Lyrics (karate word fill), the
    /// light stage and the lyrics wall need ~30 fps; other Now Playing panes
    /// only show the progress clock, so ~10 fps is plenty.
    pub(crate) fn backdrop_parent_stride(&self) -> u32 {
        let target = match self.now_pane {
            now_playing::NowPane::Lyrics
            | now_playing::NowPane::Wall
            | now_playing::NowPane::Stage => Duration::from_millis(33),
            _ => Duration::from_millis(100),
        };
        backdrop_parent_stride_frames(self.frame_interval(), target)
    }

    /// One display-frame callback: advances the monotonic backdrop clock and
    /// pushes the newest snapshot into the LightStageView child (which marks
    /// only that child dirty, so gpui-fast splices just the backdrop into the
    /// retained page). Only every Nth backdrop frame does it also notify the
    /// parent AppView: notifying the parent every frame invalidated
    /// `splice_layout` and rebuilt the entire Now Playing tree (every lyric
    /// row, bars, heavy-stage sync) at the animation frame rate, which blew the
    /// frame budget and showed up as random hitching and shudder. Parent
    /// refreshes are stepped from this same vsync-aligned deadline grid so they
    /// stay on exact display-frame boundaries instead of drifting against it.
    /// Returns whether the loop should stay armed.
    fn backdrop_frame_tick(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.backdrop_animation_wanted(cx) {
            self.backdrop_clock.tick(Instant::now(), false);
            self.backdrop_frame_armed = false;
            self.backdrop_next_frame = None;
            self.backdrop_parent_countdown = 0;
            self.backdrop_tick_at = None;
            return false;
        }
        let now = Instant::now();
        // Estimate the real display vsync period from consecutive callback
        // arrivals. The callbacks run once per platform frame request (one
        // vsync), so the delta tells us the panel period; it is used below to
        // tolerate handler-arrival jitter when testing the deadline.
        if let Some(prev) = self.backdrop_tick_at {
            let dt = now.saturating_duration_since(prev);
            if dt >= Duration::from_micros(800) && dt <= Duration::from_millis(40) {
                self.backdrop_vsync_est = Some(match self.backdrop_vsync_est {
                    Some(est) => {
                        let (e, d) = (est.as_secs_f64(), dt.as_secs_f64());
                        if d > e * 2.5 || d < e * 0.4 {
                            est
                        } else {
                            Duration::from_secs_f64(e * 0.75 + d * 0.25)
                        }
                    }
                    None => dt,
                });
            }
        }
        self.backdrop_tick_at = Some(now);
        let interval = self.frame_interval();
        let due = self.backdrop_next_frame.unwrap_or(now);
        // A callback that arrives a fraction of a millisecond before `due`
        // (message-pump/handler jitter) must still service that display frame;
        // otherwise the frame slips a whole vsync, causing a 3-vsync gap then a
        // 1-vsync gap — a visible stutter pair on slow motion. Allow up to 45%
        // of one measured vsync early, capped to 45% of the animation interval
        // so a callback one vsync early is never accepted (2 × 0.45 < 1).
        let tolerance = backdrop_deadline_tolerance(self.backdrop_vsync_est, interval);
        if now + tolerance >= due {
            // Advance the clock to the ideal grid deadline `due`, not the
            // jittery handler-arrival time: each displayed frame then moves the
            // animation phase by exactly one frame interval, so the transform
            // increments are identical frame to frame even if callback
            // delivery wobbles by tenths of a millisecond.
            self.backdrop_clock.tick(due, true);
            // Push the newest snapshot + dirty mark before AppView's draw:
            // this callback runs between frames with draw_phase == None, so
            // the child ViewElement is rebuilt in the very same frame it is
            // drawn in, keeping the full vsync-paced frame rate.
            self.sync_light_stage_view(cx);
            let next = next_backdrop_due(Some(due), now, interval);
            // If this frame landed a whole vsync (or more) late — e.g. the UI
            // thread overran one display period — the old fixed grid would put
            // the next deadline less than a full interval away, producing a
            // 3-vsync hold followed by a 1-vsync double-step. Re-anchor to the
            // actual display phase (`now + interval`) so a dropped frame stays
            // a single missed frame instead of a fast catch-up jerk.
            self.backdrop_next_frame = Some(if next.saturating_duration_since(now)
                < interval.mul_f64(0.75)
            {
                now + interval
            } else {
                next
            });
            let stride = self.backdrop_parent_stride().max(1);
            if self.backdrop_parent_countdown == 0 || self.backdrop_parent_countdown > stride {
                self.backdrop_parent_countdown = stride;
            }
            self.backdrop_parent_countdown -= 1;
            if self.backdrop_parent_countdown == 0 {
                self.backdrop_parent_countdown = stride;
                cx.notify();
            }
        }
        self.backdrop_frame_armed = true;
        true
    }


    /// Seconds between two self-drawn frames, for spring integration.
    pub(crate) fn frame_secs(&self) -> f32 {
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
        self.np_gesture.now_anim_gen += 1;
        let generation = self.np_gesture.now_anim_gen;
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
                    if view.np_gesture.now_anim_gen != generation {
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
        let snapshot = self.player.snapshot();
        let Some(track) = snapshot.track.as_ref() else {
            return;
        };
        if !self.can_like(track) {
            return;
        }
        self.toggle_like(track, cx);
        let message = if self.is_liked(track) {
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
    ///
    /// The bindings resolve through the shared [`crate::shortcuts`] registry, so
    /// the user's recorded overrides in `settings.shortcuts` win over the
    /// defaults. These are local key handlers, not global hotkeys: the window
    /// only acts while it is the active (foreground) window.
    pub(crate) fn handle_shortcut(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Only respond while this window owns the foreground. A blurred or
        // background window must not react to keys even though the GPUI key
        // dispatch would otherwise still reach its listeners.
        if !window.is_window_active() {
            return false;
        }

        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        if self.sign_in.is_some() && key == "escape" {
            // The dialog's own handler puts it away.
            return false;
        }
        let typing = self.is_typing(window, cx);

        let match_mods = crate::shortcuts::Mods {
            control: mods.control,
            alt: mods.alt,
            shift: mods.shift,
            platform: mods.platform,
            function: mods.function,
        };
        let action = crate::shortcuts::resolve(&self.settings.shortcuts, key, &match_mods);

        match action {
            // Focus search works even while a text field holds the caret, as
            // the original Ctrl+F accelerator did.
            Some(crate::shortcuts::ACTION_FOCUS_SEARCH) => {
                self.now_playing = false;
                let handle = self.search.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
                cx.notify();
                true
            }
            // R4 dev-only: toggle the state-matrix audit page. It never
            // appears in the normal navigation; the flag defaults off.
            Some(crate::shortcuts::ACTION_DEV_MATRIX) => {
                self.dev_matrix = !self.dev_matrix;
                cx.notify();
                true
            }
            Some(crate::shortcuts::ACTION_OPEN_SETTINGS) => {
                self.open_settings(cx);
                true
            }
            // Every remaining accelerator is blocked while the caret sits in a
            // text field, so letters and digits keep typing instead of acting.
            Some(crate::shortcuts::ACTION_NAV_BACK) if !typing => {
                self.back(cx);
                true
            }
            Some(crate::shortcuts::ACTION_NAV_FORWARD) if !typing => {
                self.go_forward(cx);
                true
            }
            Some(crate::shortcuts::ACTION_LIKE_CURRENT) if !typing => {
                self.like_current(cx);
                true
            }
            Some(crate::shortcuts::ACTION_TOGGLE_NOW_PLAYING) if !typing => {
                let has_track = self.player.snapshot().track.is_some();
                if self.now_playing {
                    self.now_playing = false;
                } else if has_track {
                    self.show_now_playing();
                }
                cx.notify();
                true
            }
            Some(crate::shortcuts::ACTION_NEW_PLAYLIST) if !typing => {
                self.now_playing = false;
                self.open_new_playlist(None, cx);
                if self.naming.is_some() {
                    let input = self.naming_input.clone();
                    focus_naming_input(&input, "", window, cx);
                }
                true
            }
            Some(crate::shortcuts::ACTION_PREV_TRACK) if !typing => {
                self.player.prev();
                self.schedule_child_sync(cx);
                true
            }
            Some(crate::shortcuts::ACTION_NEXT_TRACK) if !typing => {
                self.player.next();
                self.schedule_child_sync(cx);
                true
            }
            Some(crate::shortcuts::ACTION_SWITCH_PANE) if !typing && self.now_playing => {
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
            Some(crate::shortcuts::ACTION_TOGGLE_PLAY) if !typing => {
                self.player.toggle_play();
                self.schedule_child_sync(cx);
                true
            }
            Some(crate::shortcuts::ACTION_CLOSE_PANEL)
                if !typing && self.naming.is_none() && self.deleting.is_none() =>
            {
                if self.account_open {
                    self.account_open = false;
                    cx.notify();
                    true
                } else if self.dev_matrix {
                    self.dev_matrix = false;
                    cx.notify();
                    true
                } else if self.now_playing {
                    self.now_playing = false;
                    cx.notify();
                    true
                } else {
                    false
                }
            }
            Some(crate::shortcuts::ACTION_BROWSER_BACK) => {
                self.back(cx);
                true
            }
            Some(crate::shortcuts::ACTION_BROWSER_FORWARD) => {
                self.go_forward(cx);
                true
            }
            _ => false,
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


    /// Asks about the song playing, if it was not asked about before.
    pub(crate) fn ask_track_like(&mut self, track: &Track, cx: &mut Context<Self>) {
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
    pub(crate) fn ask_page_likes(&mut self, cx: &mut Context<Self>) {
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
    pub(crate) fn ensure_likes(&mut self, index: usize, ids: Vec<String>, cx: &mut Context<Self>) {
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


    /// Hands the freed working set back to the system on demand. The timer-loop
    /// automatic trims were removed; settings / menu entries call this when the
    /// listener asks for a memory release.
    #[allow(dead_code)] // 手动释放工作集入口，待设置页/菜单按钮接入
    pub(crate) fn trim_memory_now(&mut self, _cx: &mut Context<Self>) {
        jiyin_platform::trim_memory_manual();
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
    pub(crate) fn music_changed(&mut self, index: usize, cx: &mut Context<Self>) {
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
    #[allow(dead_code)] // 旧版页签切换处理，新卡片式插件页接入后复用
    pub(crate) fn choose_plugins_tab(&mut self, community: bool, cx: &mut Context<Self>) {
        self.plugins.plugins_community = community;
        self.plugin_marked = None;
        self.plugin_reveal = false;
        if community && !self.plugins.community_loaded && !self.community_loading {
            self.load_community(true, cx);
        } else {
            cx.notify();
        }
    }


    /// 插件页页签：0 已安装、1 音源、2 美化、3 舞台、4 音效（暂未开放）。
    pub(crate) fn choose_plugins_tab_mode(&mut self, tab: u8, cx: &mut Context<Self>) {
        self.plugins_tab = tab;
        self.plugins.plugins_community = tab == 1;
        self.plugins.plugins_beautify = tab == 2;
        self.plugin_marked = None;
        self.plugin_reveal = false;
        self.plugin_detail = None;
        self.plugin_source_status.clear();
        self.stage_shop_rows = 2;
        match tab {
            1 => {
                if !self.plugins.community_loaded && !self.community_loading {
                    self.load_community(true, cx);
                } else {
                    cx.notify();
                }
            }
            2 => {
                if !self.plugins.beautify_loaded && !self.beautify_loading {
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


    pub(crate) fn set_plugin_source_input(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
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
        self.plugins.folia_market_error.clear();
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
        self.plugins.plugins_community_folded = !self.plugins.plugins_community_folded;
        cx.notify();
    }


    /// 折叠 / 展开美化插件在线列表。
    pub(crate) fn toggle_beautify_fold(&mut self, cx: &mut Context<Self>) {
        self.plugins.plugins_beautify_folded = !self.plugins.plugins_beautify_folded;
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
    pub(crate) fn release_folia_component(&mut self) {
        self.stage.folia_stage.stop();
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
        self.plugins.beautify_error.clear();
        self.plugins.beautify_loaded = true;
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
                    crate::style_pack::fetch_indices(&sources)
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
    pub(crate) fn reload_folia_mods(&mut self, cx: &mut Context<Self>) {
        let modes = crate::folia_mods::style_modes();
        let active = self.settings.floating.heavy_stage_lyrics_style.clone();
        if active.starts_with("mod:") && !modes.iter().any(|m| m.mode_id == active) {
            self.settings.floating.heavy_stage_lyrics_style = "classic".into();
            self.settings.save();
        }
        if self.stage.folia_stage.is_active() {
            self.stage.folia_stage.stop();
            self.stage_view_rect = None;
            self.stage.heavy_host_revealed = false;
            self.stage.heavy_veil_since = None;
        }
        cx.notify();
    }


    /// 从本地统一目录安装一个美化样式包。
    #[allow(dead_code)] // 本地样式包安装处理，待插件页卡片按钮接入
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
    #[allow(dead_code)] // 批量本地安装处理，待插件页接入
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
    #[allow(dead_code)] // 从文件导入样式包处理，待插件页“从文件安装”按钮接入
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
            self.plugins.community_generation += 1;
            self.community_query = self.community_search.read(cx).value().trim().to_string();
            self.community_listings.clear();
            self.plugins.community_more = false;
            self.community_error.clear();
            self.plugins.community_loaded = true;
            self.community_loading = true;
        } else {
            if self.community_loading || !self.plugins.community_more {
                return;
            }
            self.community_error.clear();
            self.community_loading = true;
        }
        cx.notify();
        let generation = self.plugins.community_generation;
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
                        for (source, page) in jiyin_plugin::source_pages(&custom_sources, &query, 1) {
                            match page {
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
                if view.plugins.community_generation != generation {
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
                        view.plugins.community_more = more;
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
    #[allow(dead_code)] // 社区列表触底加载更多处理，待新社区列表接入
    pub(crate) fn community_in_view_more(&mut self, cx: &mut Context<Self>) {
        if !self.plugins.community_more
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
        self.plugins.plugin_dialog_github = true;
        self.plugins.plugin_dialog_open = true;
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
        self.plugins.plugin_dialog_github = true;
        self.plugins.plugin_install_error.clear();
        self.plugins.plugin_dialog_open = true;
        cx.notify();
    }


    /// Puts the dialog away, dropping a plugin not yet allowed and clearing
    /// what went wrong unless one is on its way in, as closing `installer.open`
    /// in `installDialog` does.
    pub(crate) fn close_plugin_dialog(&mut self, cx: &mut Context<Self>) {
        self.plugins.plugin_dialog_open = false;
        if self.plugins.plugin_pending.is_some() {
            self.cancel_install_pending(cx);
        }
        if self.plugin_installing.is_none() {
            self.plugins.plugin_install_error.clear();
        }
        cx.notify();
    }


    /// Forgets the plugin the listener didn't allow, dropping its download.
    pub(crate) fn cancel_install_pending(&mut self, cx: &mut Context<Self>) {
        if self.plugins.plugin_pending.take().is_some() {
            cx.notify();
        }
    }


    /// Downloads what's written in the dialog's field to ask about it, as
    /// `installFromRepo` in `plugin_install.go` does.
    pub(crate) fn fetch_plugin_repo(&mut self, cx: &mut Context<Self>) {
        let typed = self.plugin_repo.read(cx).value().trim().to_string();
        let Ok(repo) = jiyin_plugin::parse_repo(&typed) else {
            self.plugins.plugin_install_error = self
                .t("Write a repository as owner/repo, or its address on GitHub")
                .to_string();
            cx.notify();
            return;
        };
        self.plugin_installing = Some(repo.clone());
        self.plugins.plugin_install_error.clear();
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
                    Ok(pending) => view.plugins.plugin_pending = Some(pending),
                    Err(error) => view.plugins.plugin_install_error = plugin_failure(view, &error),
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
        let Some(pending) = self.plugins.plugin_pending.take() else {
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
                        view.plugins.pending_plugins.push(id.clone());
                        view.plugins.plugin_dialog_open = false;
                        view.plugins.plugin_install_error.clear();
                        view.show_installed(&id, cx);
                        let message =
                            format!("{}: {}", view.t("Installed"), installed.manifest.info.name);
                        view.toast(message, cx);
                    }
                    Err(error) => {
                        view.plugins.plugin_install_error = plugin_failure(view, &error);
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


    pub(crate) fn install_plugin_from_disk(&mut self, zip: bool, cx: &mut Context<Self>) {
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
                view.plugins.plugin_dialog_github = false;
                view.plugin_installing = Some(String::new());
                view.plugins.plugin_install_error.clear();
                view.plugins.plugin_dialog_open = true;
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
                    Ok(pending) => view.plugins.plugin_pending = Some(pending),
                    Err(error) => view.plugins.plugin_install_error = plugin_failure(view, &error),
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
    pub(crate) fn show_installed(&mut self, id: &str, cx: &mut Context<Self>) {
        self.plugins.plugins_community = false;
        self.plugins.plugins_beautify = false;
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
    pub(crate) fn restore_plugin_updates(&mut self) {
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
                        view.plugins.pending_plugins.push(installed.manifest.id().to_string());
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
        self.plugins.deleting_plugin = Some((info.id.clone(), info.name.clone()));
        cx.notify();
    }


    pub(crate) fn close_remove_plugin(&mut self, cx: &mut Context<Self>) {
        self.plugins.deleting_plugin = None;
        cx.notify();
    }


    /// Removes the plugin the listener confirmed, taking it out of the app
    /// and the player and deleting its folder, as `removePlugin` in
    /// `plugin_install.go` does.
    pub(crate) fn confirm_remove_plugin(&mut self, cx: &mut Context<Self>) {
        let Some((id, _)) = self.plugins.deleting_plugin.take() else {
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
    pub(crate) fn adopt_plugin(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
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
    pub(crate) fn add_setting_inputs(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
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

}

/// Next deadline for a vsync callback loop paced by `interval`.
///
/// Normal frames advance the deadline on a fixed grid (`due + interval`) so
/// the average rate never drifts slower. If the UI fell behind by more than a
/// whole interval (window dragged or minimised), restart from `now` so it
/// never bursts catch-up frames.
fn next_backdrop_due(prev: Option<Instant>, now: Instant, interval: Duration) -> Instant {
    match prev {
        Some(due) => {
            let mut next = due + interval;
            if next <= now {
                next = now + interval;
            }
            next
        }
        None => now + interval,
    }
}

/// How many backdrop animation frames make up one parent-AppView refresh:
/// the smallest whole frame count whose duration reaches `target`, at least 1.
/// Keeps the sparse full-page repaint on an exact multiple of the animation
/// frame period (e.g. 120 fps → every 4th frame = 33.33 ms) instead of firing
/// on its own timer between display frames.
fn backdrop_parent_stride_frames(frame: Duration, target: Duration) -> u32 {
    let frame = frame.as_secs_f64().max(1e-6);
    // Nudge down by a tiny relative epsilon so an exact multiple that binary
    // floating point lands just above (e.g. 0.1 / (1/120) = 12.000000000000002)
    // does not round up to one extra whole frame.
    // Sub-nanosecond `Duration` quantisation makes an exact multiple sit a few
    // 1e-7 above the integer (0.1 s / 8.333333 ms = 12.0000005); shave a 1 ppm
    // relative epsilon so such multiples stay on the whole frame count instead
    // of rounding up to one extra frame.
    let ratio = target.as_secs_f64() / frame;
    ((ratio * (1.0 - 1e-6)).ceil() as u32).max(1)
}

/// How early a vsync callback may arrive before its deadline and still count
/// as that display frame. Bounded below half a vsync (and half the animation
/// interval) so a callback belonging to the *previous* vsync is never pulled
/// forward; `None` vsync estimate means no tolerance (strict deadline).
fn backdrop_deadline_tolerance(vsync_est: Option<Duration>, interval: Duration) -> Duration {
    match vsync_est {
        Some(est) => est.mul_f64(0.45).min(interval.mul_f64(0.45)),
        None => Duration::ZERO,
    }
}

/// Schedules one vsync-aligned callback on the window's next-frame queue and
/// re-arms itself while the backdrop frame loop stays wanted.
fn schedule_backdrop_frame_tick(weak: WeakEntity<AppView>, window: &mut Window) {
    window.on_next_frame(move |window, cx| {
        let next = weak.clone();
        let keep = weak
            .update(cx, |view, cx| view.backdrop_frame_tick(cx))
            .unwrap_or(false);
        if keep {
            schedule_backdrop_frame_tick(next, window);
        }
    });
}

#[cfg(test)]
mod backdrop_schedule_tests {
    use super::{backdrop_parent_stride_frames, next_backdrop_due};
    use std::time::{Duration, Instant};

    fn frame_interval(fps: u64) -> Duration {
        Duration::from_secs_f64(1.0 / fps.max(8) as f64)
    }

    /// Simulates the vsync callback loop in microseconds of f64 time (real
    /// vsync periods like 4166.6667 µs cannot be represented as integer µs
    /// `Duration`s). A repaint is requested whenever `now >= due`.
    fn simulate(interval: Duration, vsync_us: f64, callbacks: u32) -> Vec<u32> {
        let interval_us = interval.as_secs_f64() * 1e6;
        // 50 ns tolerance for binary rounding of thirds (4166.6667 µs, ...).
        let eps = 0.05;
        let mut due: Option<f64> = None;
        let mut draws = Vec::new();
        for k in 1..=callbacks {
            let now = vsync_us * k as f64;
            let ready = due.is_none_or(|d| now >= d - eps);
            if ready {
                draws.push(k);
                due = Some(match due {
                    Some(d) => {
                        let mut next = d + interval_us;
                        if next <= now + eps {
                            next = now + interval_us;
                        }
                        next
                    }
                    None => now + interval_us,
                });
            }
        }
        draws
    }

    #[test]
    fn hundred_twenty_fps_on_a_240hz_display_draws_every_second_vsync() {
        // 120 fps = 8.3333 ms = exactly 2 vsyncs of a 240 Hz panel (4.16667 ms).
        let draws = simulate(frame_interval(120), 1_000_000.0 / 240.0, 240);
        assert!((119..=120).contains(&draws.len()), "draws={draws:?}");
        let gaps: Vec<u32> = draws.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps.iter().all(|&g| g == 2), "cadence must be every 2 vsyncs: {gaps:?}");
    }

    #[test]
    fn fractional_interval_never_slips_a_vsync_over_long_runs() {
        // 10 minutes on a 240 Hz display: the f64 interval stays locked to the
        // two-vsync grid for the whole run, with no short frame at any point.
        let draws = simulate(frame_interval(120), 1_000_000.0 / 240.0, 240 * 600);
        assert_eq!(draws.len(), 120 * 600);
        let gaps: std::collections::BTreeSet<u32> =
            draws.windows(2).map(|w| w[1] - w[0]).collect();
        assert_eq!(gaps.into_iter().collect::<Vec<_>>(), vec![2]);
    }

    #[test]
    fn truncated_microsecond_interval_drifts_into_a_short_frame() {
        // The old `from_micros(1_000_000 / 120)` = 8333 µs (true period
        // 8333.333 µs) slowly slides one vsync early: regression guard.
        let draws = simulate(Duration::from_micros(8333), 1_000_000.0 / 240.0, 60_000);
        let gaps: std::collections::BTreeSet<u32> =
            draws.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps.contains(&1), "truncation must show up as a 1-vsync frame: {gaps:?}");
    }

    #[test]
    fn sixty_fps_on_a_240hz_display_draws_every_fourth_vsync() {
        // 60 fps = 16.6667 ms = exactly 4 vsyncs of a 240 Hz panel.
        let draws = simulate(frame_interval(60), 1_000_000.0 / 240.0, 240);
        assert!((59..=60).contains(&draws.len()), "draws={draws:?}");
        let gaps: Vec<u32> = draws.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps.iter().all(|&g| g == 4), "steady 60 fps cadence must be exactly 4 vsyncs: {gaps:?}");
    }

    #[test]
    fn a_rate_above_the_display_refresh_is_capped_at_each_vsync() {
        // 120 fps requested on a 60 Hz panel: one draw per callback, never a
        // burst of catch-up frames.
        let draws = simulate(frame_interval(120), 1_000_000.0 / 60.0, 60);
        assert!((59..=60).contains(&draws.len()), "draws={draws:?}");
        let tail = &draws[draws.len() - 20..];
        for pair in tail.windows(2) {
            assert_eq!(pair[1] - pair[0], 1);
        }
    }

    #[test]
    fn integer_millisecond_interval_would_not_lock_to_a_240hz_grid() {
        // Regression guard for worse truncations: 8 ms is 125 fps and produces
        // 125 draws / irregular vsync skips over 240 callbacks.
        let draws = simulate(Duration::from_millis(8), 1_000_000.0 / 240.0, 240);
        assert_eq!(draws.len(), 125);
        let gaps: std::collections::BTreeSet<u32> =
            draws.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps.len() > 1, "8 ms cannot hold a steady cadence on 240 Hz");
    }

    #[test]
    fn frame_interval_uses_exact_fractional_seconds() {
        assert_eq!(frame_interval(120), Duration::from_secs_f64(1.0 / 120.0));
        assert_eq!(frame_interval(60), Duration::from_secs_f64(1.0 / 60.0));
        assert_eq!(frame_interval(30), Duration::from_secs_f64(1.0 / 30.0));
        assert!(frame_interval(120) > Duration::from_micros(8333));
        assert!(frame_interval(120) < Duration::from_micros(8334));
        assert_ne!(frame_interval(120), Duration::from_millis(8));
    }

    #[test]
    fn parent_refresh_stride_lands_on_whole_animation_frames() {
        let fast = Duration::from_millis(33);
        let slow = Duration::from_millis(100);
        // 120 fps (8.333 ms): 4 frames = 33.33 ms; 12 frames = 100 ms.
        assert_eq!(backdrop_parent_stride_frames(frame_interval(120), fast), 4);
        assert_eq!(backdrop_parent_stride_frames(frame_interval(120), slow), 12);
        // 60 fps: 2 frames = 33.33 ms; 6 frames = 100 ms.
        assert_eq!(backdrop_parent_stride_frames(frame_interval(60), fast), 2);
        assert_eq!(backdrop_parent_stride_frames(frame_interval(60), slow), 6);
        // 30 fps: every frame for fast panes; 3 frames for the rest.
        assert_eq!(backdrop_parent_stride_frames(frame_interval(30), fast), 1);
        assert_eq!(backdrop_parent_stride_frames(frame_interval(30), slow), 3);
        // 240 fps: 8 frames = 33.33 ms; 24 frames = 100 ms.
        assert_eq!(backdrop_parent_stride_frames(frame_interval(240), fast), 8);
        assert_eq!(backdrop_parent_stride_frames(frame_interval(240), slow), 24);
    }

    #[test]
    fn a_long_stall_restarts_from_now_instead_of_bursting() {
        let base = Instant::now();
        let interval = Duration::from_millis(8);
        let due = base + interval;
        let now = base + Duration::from_millis(250);
        let next = next_backdrop_due(Some(due), now, interval);
        assert_eq!(next, now + interval);
    }

    #[test]
    fn deadline_tolerance_absorbs_callback_jitter_without_pulling_a_frame_early() {
        // 120 fps on 240 Hz: animation interval 8333.33 µs, vsync 4166.67 µs.
        let vsync = Duration::from_secs_f64(1.0 / 240.0);
        let interval = frame_interval(120);
        let tol = super::backdrop_deadline_tolerance(Some(vsync), interval);
        assert!(tol > Duration::ZERO);
        // Must stay strictly below half a vsync so the previous vsync's
        // callback is never accepted for the next animation frame.
        assert!(tol.as_secs_f64() * 2.0 < vsync.as_secs_f64());
        assert!(tol > Duration::from_millis(1), "should cover ~1 ms handler jitter: {tol:?}");
        assert_eq!(super::backdrop_deadline_tolerance(None, interval), Duration::ZERO);

        // Simulate ±0.5 ms callback-arrival jitter around the vsync grid. With
        // the tolerance every animation frame still lands on the intended
        // vsync (every 2 callbacks); the strict deadline skips frames whenever
        // a callback arrives early.
        let vsync_us = 1_000_000.0 / 240.0;
        let interval_us = interval.as_secs_f64() * 1e6;
        let tol_us = tol.as_secs_f64() * 1e6;
        let jitter = [0.0, 500.0, -500.0, 300.0, -350.0];
        let draws_with_tol = |use_tol: bool| {
            let mut due: Option<f64> = None;
            let mut draws = Vec::new();
            for k in 1..=240u32 {
                let now = vsync_us * k as f64 + jitter[k as usize % jitter.len()];
                let ready = match due {
                    None => true,
                    Some(d) => now + if use_tol { tol_us } else { 0.0 } >= d,
                };
                if ready {
                    draws.push(k);
                    due = Some(match due {
                        Some(d) => {
                            let mut next = d + interval_us;
                            if next <= now {
                                next = now + interval_us;
                            }
                            next
                        }
                        None => now + interval_us,
                    });
                }
            }
            draws
        };
        let tolerant = draws_with_tol(true);
        let gaps: std::collections::BTreeSet<u32> =
            tolerant.windows(2).map(|w| w[1] - w[0]).collect();
        assert_eq!(gaps.into_iter().collect::<Vec<_>>(), vec![2], "tolerant: {tolerant:?}");
        assert!((119..=121).contains(&tolerant.len()), "draws={}", tolerant.len());
        let strict = draws_with_tol(false);
        let strict_gaps: std::collections::BTreeSet<u32> =
            strict.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(
            strict_gaps.len() > 1,
            "strict deadline must show skipped/irregular frames under jitter: {strict_gaps:?}"
        );
    }
}
