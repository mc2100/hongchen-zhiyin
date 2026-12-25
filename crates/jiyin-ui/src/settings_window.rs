//! The settings in a window of their own, as `ui_settings.go` opens them: the
//! pages down the left, the chosen page beside it, and the page's rows in a
//! card. The window is the app's: what is chosen here is what the app keeps,
//! and the app's own settings are read to draw it.

use crate::app_view::SettingEdit;
use crate::i18n;
use crate::settings::{
    Appearance, Language, PlayerStyle, Quality, SettingControl, CACHE_LIMITS,
};
use crate::AppView;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_core::Setting;

/// The width of the list of pages down the left, as MyGo draws it.
const SIDEBAR_WIDTH: f32 = 200.;

/// What the keyboard does in the settings window, as the shortcuts in
/// `ui_settings.go` do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shortcut {
    /// Cmd+F puts the keyboard in the search field.
    FocusSearch,
    /// Cmd+W puts the window away.
    Close,
}

/// The shortcut a key and its modifiers ask for, if any.
fn shortcut(key: &str, secondary: bool, alt: bool) -> Option<Shortcut> {
    if !secondary || alt {
        return None;
    }
    match key {
        "f" => Some(Shortcut::FocusSearch),
        "w" => Some(Shortcut::Close),
        _ => None,
    }
}

/// One of a source's settings, as the page shows it now.
struct RowData {
    setting: Setting,
    value: String,
    input: Option<Entity<InputState>>,
}

/// Which of the app's own pages a page is, or the source it sets up, as
/// `settingsSections` in `ui_settings.go` lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PageKind {
    General,
    Playback,
    Cache,
    Experiments,
    Updates,
    Source(usize),
}

/// A page of the settings window.
struct Page {
    kind: PageKind,
    title: String,
    /// A source's settings, for a page of a source; the app's own are built
    /// as they are drawn.
    rows: Vec<RowData>,
}

/// One of the app's own settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppSettingKind {
    Appearance,
    Language,
    PlayerStyle,
    Quality,
    HotComments,
    Normalize,
    Cache,
    ClearCache,
    Smoke,
    FogBackdrop,
    GrowFromCover,
    UpdateChecks,
    UpdateDownloads,
    UpdateVersion,
}

/// One of the app's own settings: what it is, what it means, and the words a
/// search finds it by.
struct AppRow {
    kind: AppSettingKind,
    label: String,
    detail: String,
}

pub struct SettingsWindow {
    /// The app whose settings these are: the one source of what is chosen.
    app: Entity<AppView>,
    /// Which page shows, in the order of `pages`.
    page: usize,
    /// The field that finds settings across all the pages, as `settingsSearch`
    /// in `ui_settings.go` does.
    search: Entity<InputState>,
    _search: Subscription,
    /// The app notifies this window as what it chose changes.
    _app: Subscription,
    /// Where the page is scrolled, so another page or another search starts
    /// at its top, as `settingsScroll` in `ui_settings.go` does.
    scroll: ScrollHandle,
    /// The page and query the scroll belongs to.
    scrolled: (usize, String),
    /// How far the edge under the header has faded in, as `underTop` and
    /// `edgeShown` in `ui_settings.go` show it over 180 ms while the page
    /// scrolls under the header or the pointer is over it.
    edge: f32,
    edge_target: f32,
    edge_gen: u64,
    edge_animating: bool,
    header_hovered: bool,
}

/// What a settings page's scroll belongs to, as the content key in
/// `ui_settings.go` resets `settingsScroll` when the page or search changes.
fn scroll_key(page: usize, query: &str) -> (usize, String) {
    (page, query.to_string())
}

impl SettingsWindow {
    pub fn new(app: Entity<AppView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let observed = cx.observe(&app, |_, _, cx| cx.notify());
        let lang = app.read(cx).lang;
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::tr(lang, "Search"))
        });
        let subscription = cx.subscribe_in(
            &search,
            window,
            |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        );
        Self {
            app,
            page: 0,
            search,
            _search: subscription,
            _app: observed,
            scroll: ScrollHandle::new(),
            scrolled: (usize::MAX, String::new()),
            edge: 0.0,
            edge_target: 0.0,
            edge_gen: 0,
            edge_animating: false,
            header_hovered: false,
        }
    }

    /// Fades the edge under the header in while the page scrolls under it
    /// or the pointer is over the header, as `ui_settings.go` does.
    fn sync_edge(&mut self, cx: &mut Context<Self>) {
        let under = f32::from(self.scroll.offset().y) > 0.5;
        let target = if under || self.header_hovered { 1.0 } else { 0.0 };
        if self.edge == target {
            if self.edge_animating {
                self.edge_animating = false;
                self.edge_gen += 1;
            }
            return;
        }
        if self.edge_animating && self.edge_target == target {
            return;
        }
        self.edge_target = target;
        self.edge_animating = true;
        self.edge_gen += 1;
        let generation = self.edge_gen;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(16))
                .await;
            let keep = this
                .update(cx, |view, cx| {
                    if view.edge_gen != generation {
                        return false;
                    }
                    let under = f32::from(view.scroll.offset().y) > 0.5;
                    let target = if under || view.header_hovered { 1.0 } else { 0.0 };
                    let step = 0.016f32 / 0.18;
                    view.edge = if view.edge < target {
                        (view.edge + step).min(target)
                    } else {
                        (view.edge - step).max(target)
                    };
                    let keep = view.edge != target;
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

    /// The name of one of the app's own pages, in the language the app
    /// speaks now.
    fn page_title(kind: PageKind, lang: Language) -> String {
        match kind {
            PageKind::General => i18n::tr(lang, "General").to_string(),
            PageKind::Playback => i18n::tr(lang, "Playback").to_string(),
            PageKind::Cache => i18n::tr(lang, "Cache").to_string(),
            PageKind::Experiments => i18n::tr(lang, "Experiments").to_string(),
            PageKind::Updates => i18n::tr(lang, "Updates").to_string(),
            PageKind::Source(_) => String::new(),
        }
    }

    /// The pages the window offers: the app's own settings, then each source
    /// that asks for any.
    fn pages(&self, cx: &Context<Self>) -> Vec<Page> {
        let app = self.app.read(cx);
        let lang = app.lang;
        let page = |kind| Page {
            kind,
            title: Self::page_title(kind, lang),
            rows: Vec::new(),
        };
        let mut pages = vec![
            page(PageKind::General),
            page(PageKind::Playback),
            page(PageKind::Cache),
            page(PageKind::Experiments),
            page(PageKind::Updates),
        ];
        for (index, info) in app.infos.iter().enumerate() {
            if info.settings.is_empty() {
                continue;
            }
            pages.push(Page {
                kind: PageKind::Source(index),
                title: info.name.clone(),
                rows: info
                    .settings
                    .iter()
                    .map(|setting| RowData {
                        setting: setting.clone(),
                        value: app.sources[index].setting(&setting.key),
                        input: app.setting_input(index, &setting.key).cloned(),
                    })
                    .collect(),
            });
        }
        pages
    }

    /// The app's own settings on a page, as its rows and a search see them.
    fn app_rows(&self, kind: PageKind, cx: &Context<Self>) -> Vec<AppRow> {
        let app = self.app.read(cx);
        let lang = app.lang;
        match kind {
            PageKind::General => vec![
                AppRow {
                    kind: AppSettingKind::Appearance,
                    label: i18n::tr(lang, "Appearance").to_string(),
                    detail: i18n::tr(lang, "Light, dark, or whatever the system is set to.")
                        .to_string(),
                },
                AppRow {
                    kind: AppSettingKind::Language,
                    label: i18n::tr(lang, "Language").to_string(),
                    detail: i18n::tr(lang, "The language the app speaks.").to_string(),
                },
                AppRow {
                    kind: AppSettingKind::PlayerStyle,
                    label: i18n::tr(lang, "Now Playing Style").to_string(),
                    detail: i18n::tr(
                        lang,
                        "Show the song playing as its cover, or as a record or a cassette turning as it plays",
                    )
                    .to_string(),
                },
            ],
            PageKind::Playback => {
                let mut rows = vec![AppRow {
                    kind: AppSettingKind::Quality,
                    label: i18n::tr(lang, "Quality").to_string(),
                    detail: i18n::tr(
                        lang,
                        "What's asked of plugins that have a choice, from the next song on",
                    )
                    .to_string(),
                }];
                // Only a source that has comments has quiet parts to fill
                // with them.
                if app.sources.iter().any(|source| source.can("comments")) {
                    rows.push(AppRow {
                        kind: AppSettingKind::HotComments,
                        label: i18n::tr(lang, "Top Comments in Quiet Parts").to_string(),
                        detail: i18n::tr(
                            lang,
                            "In intros, breaks and outros, a song's top comments show in place of the lyrics.",
                        )
                        .to_string(),
                    });
                }
                rows.push(AppRow {
                    kind: AppSettingKind::Normalize,
                    label: i18n::tr(lang, "Even Out Loudness").to_string(),
                    detail: i18n::tr(
                        lang,
                        "Adjust each song's volume by what its plugin measured of it, for them to sound as loud as each other",
                    )
                    .to_string(),
                });
                rows
            }
            PageKind::Cache => vec![
                AppRow {
                    kind: AppSettingKind::Cache,
                    label: i18n::tr(lang, "Song Cache").to_string(),
                    detail: i18n::cache_help(lang, app.cache_used),
                },
                AppRow {
                    kind: AppSettingKind::ClearCache,
                    label: i18n::tr(lang, "Clear the Cache").to_string(),
                    detail: i18n::tr(lang, "Delete all the songs kept here").to_string(),
                },
            ],
            PageKind::Experiments => vec![
                AppRow {
                    kind: AppSettingKind::Smoke,
                    label: i18n::tr(lang, "Smoke on the Progress Bar").to_string(),
                    detail: i18n::tr(
                        lang,
                        "The progress bar turns into a light trailing smoke, moving with the music. Uses a little more power.",
                    )
                    .to_string(),
                },
                AppRow {
                    kind: AppSettingKind::FogBackdrop,
                    label: i18n::tr(lang, "Fog Backdrop").to_string(),
                    detail: i18n::tr(
                        lang,
                        "Now Playing's backdrop turns into fog in the cover's colors, rising with the bass. Still being polished; uses a little more power.",
                    )
                    .to_string(),
                },
                AppRow {
                    kind: AppSettingKind::GrowFromCover,
                    label: i18n::tr(lang, "Grow From the Cover").to_string(),
                    detail: i18n::tr(
                        lang,
                        "Now Playing opens out of the cover in the player bar and shrinks back into it, rather than sliding up from the bottom",
                    )
                    .to_string(),
                },
            ],
            PageKind::Updates => {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                let detail = app
                    .settings
                    .updates_checked
                    .as_deref()
                    .and_then(crate::settings::parse_rfc3339)
                    .map(|at| {
                        i18n::last_checked(lang, &i18n::ago(lang, at * 1000, now * 1000))
                    })
                    .unwrap_or_else(|| {
                        i18n::tr(lang, "Check for a new version once a day").to_string()
                    });
                let status = match &app.update_state {
                    crate::updates::UpdateState::Idle => String::new(),
                    crate::updates::UpdateState::Checking => {
                        i18n::tr(lang, "Checking for updates…").to_string()
                    }
                    crate::updates::UpdateState::UpToDate => {
                        i18n::tr(lang, "Up to date").to_string()
                    }
                    crate::updates::UpdateState::Available(release) => {
                        i18n::update_available(lang, &release.version)
                    }
                    crate::updates::UpdateState::Downloading(_) => {
                        i18n::tr(lang, "Downloading…").to_string()
                    }
                    crate::updates::UpdateState::Ready(_, _) => i18n::update_ready(lang),
                    crate::updates::UpdateState::DownloadFailed(_, _) => {
                        i18n::tr(lang, "Couldn't download the update").to_string()
                    }
                    crate::updates::UpdateState::Failed(_) => {
                        i18n::tr(lang, "Couldn't check for updates").to_string()
                    }
                };
                vec![
                    AppRow {
                        kind: AppSettingKind::UpdateChecks,
                        label: i18n::tr(lang, "Check for Updates Automatically").to_string(),
                        detail,
                    },
                    AppRow {
                        kind: AppSettingKind::UpdateDownloads,
                        label: i18n::tr(lang, "Download and Install Automatically").to_string(),
                        detail: i18n::tr(
                            lang,
                            "Download new versions in the background, to take effect the next time the app opens",
                        )
                        .to_string(),
                    },
                    AppRow {
                        kind: AppSettingKind::UpdateVersion,
                        label: i18n::current_version(lang, crate::updates::current_version()),
                        detail: status,
                    },
                ]
            }
            PageKind::Source(_) => Vec::new(),
        }
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let lang = self.app.read(cx).lang;
        let pages = self.pages(cx);
        self.page = self.page.min(pages.len().saturating_sub(1));
        let page = self.page;
        let query = self.search.read(cx).value().trim().to_lowercase();
        let key = scroll_key(page, &query);
        if self.scrolled != key {
            self.scroll.set_offset(point(px(0.), px(0.)));
            self.scrolled = key;
        }
        self.sync_edge(cx);
        let title = if query.is_empty() {
            pages[page].title.clone()
        } else {
            i18n::tr(lang, "Search Results").to_string()
        };

        let nav: Vec<AnyElement> = pages
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let selected = query.is_empty() && index == page;
                let icon = match item.kind {
                    PageKind::General => IconName::Settings,
                    PageKind::Playback => IconName::Volume,
                    PageKind::Cache => IconName::Database,
                    PageKind::Experiments => IconName::FlaskConical,
                    PageKind::Updates => IconName::RefreshCw,
                    PageKind::Source(_) => IconName::Music,
                };
                let theme = theme.clone();
                div()
                    .id(("settings-page", index))
                    .h_flex()
                    .w_full()
                    .h(px(32.))
                    .px(px(9.))
                    .gap(px(9.))
                    .items_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(selected, |row| row.bg(theme.muted))
                    .when(!selected, |row| row.hover(|row| row.bg(theme.muted)))
                    .child(
                        Icon::new(icon)
                            .size(px(15.))
                            .text_color(if selected {
                                theme.primary
                            } else {
                                theme.muted_foreground
                            }),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.))
                            .font_medium()
                            .text_color(theme.foreground)
                            .child(item.title.clone()),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.page = index;
                        this.search
                            .update(cx, |state, cx| state.set_value("", window, cx));
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();

        let card = if !query.is_empty() {
            self.results(&pages, &query, &theme, lang, cx)
        } else {
            match pages[page].kind {
                PageKind::Source(_) => self.source_page(&pages[page], &theme, lang, cx),
                kind => self.app_page(kind, &theme, lang, cx),
            }
        };
        let settings_error = self.app.read(cx).settings_error.clone();

        h_flex()
            .size_full()
            .bg(theme.background)
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let mods = event.keystroke.modifiers;
                match shortcut(event.keystroke.key.as_str(), mods.secondary(cx), mods.alt) {
                    Some(Shortcut::FocusSearch) => {
                        let handle = this.search.read(cx).focus_handle(cx);
                        window.focus(&handle, cx);
                        cx.stop_propagation();
                    }
                    Some(Shortcut::Close) => {
                        window.remove_window();
                        cx.stop_propagation();
                    }
                    None => {}
                }
            }))
            .child(
                v_flex()
                    .w(px(SIDEBAR_WIDTH))
                    .h_full()
                    .flex_shrink_0()
                    .bg(theme.sidebar)
                    .border_r_1()
                    .border_color(theme.border)
                    .child(
                        // Under the window's buttons, as the main window's
                        // sidebar reaches up: where the pointer takes nothing,
                        // it moves the window.
                        div()
                            .h(px(50.))
                            .w_full()
                            .flex_shrink_0()
                            .window_control_area(WindowControlArea::Drag),
                    )
                    .child(
                        v_flex()
                            .px(px(12.))
                            .pb(px(14.))
                            .gap(px(2.))
                            .child(self.search_field(&theme))
                            .children(nav),
                    ),
            )
            .child(
                v_flex()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        // The page's title in the strip the window buttons
                        // leave, which moves the window where nothing else
                        // does.
                        h_flex()
                            .id("settings-header")
                            .h(px(crate::TOP_BAR_HEIGHT))
                            .w_full()
                            .flex_shrink_0()
                            .items_center()
                            .pl(px(28.))
                            .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
                                if view.header_hovered != *hovered {
                                    view.header_hovered = *hovered;
                                    view.sync_edge(cx);
                                }
                            }))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(15.))
                                    .font_bold()
                                    .text_color(theme.foreground)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .h_full()
                                    .window_control_area(WindowControlArea::Drag),
                            )
                            .child(close_button(&theme, cx)),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .child(
                                v_flex()
                                    .id("settings-page")
                                    .size_full()
                                    .px(px(28.))
                                    .pt(px(24.))
                                    .pb(px(32.))
                                    .gap(px(8.))
                                    .track_scroll(&self.scroll)
                                    .overflow_y_scroll()
                                    .on_scroll(cx.listener(|_, _: &ScrollEvent, _, cx| cx.notify()))
                                    .child(card)
                                    .children((!settings_error.is_empty()).then(|| {
                                        div()
                                            .text_size(px(13.))
                                            .text_color(theme.danger)
                                            .child(settings_error.clone())
                                    })),
                            )
                            .child(
                                crate::scrollbar::vertical(
                                    "settings-page-bar",
                                    &self.scroll,
                                    crate::scrollbar::BarInsets::default(),
                                ),
                            ),
                    )
                    .when(self.edge > 0.0, |column| {
                        column.child(
                            div()
                                .absolute()
                                .top(px(crate::TOP_BAR_HEIGHT))
                                .left_0()
                                .right_0()
                                .h(px(18.))
                                .opacity(self.edge)
                                .bg(linear_gradient(
                                    180.,
                                    linear_color_stop(theme.background, 0.),
                                    linear_color_stop(theme.background.opacity(0.), 1.),
                                )),
                        )
                    }),
            )
    }
}

impl SettingsWindow {
    /// The field that finds settings across all the pages, atop the list.
    fn search_field(&self, theme: &Theme) -> AnyElement {
        div()
            .relative()
            .h(px(30.))
            .w_full()
            .mb(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.muted)
            .flex()
            .items_center()
            .child(
                Input::new(&self.search)
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .pl(px(29.))
                    .pr(px(9.))
                    .text_size(px(13.))
                    .w_full(),
            )
            .child(
                Icon::new(IconName::Search)
                    .size(px(13.))
                    .text_color(theme.muted_foreground)
                    .absolute()
                    .left(px(9.))
                    .top(px(8.)),
            )
            .into_any_element()
    }

    /// One of the app's own pages, as `settingsGroup` in `ui_settings.go`
    /// draws its rows in a card.
    fn app_page(
        &self,
        kind: PageKind,
        theme: &Theme,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows: Vec<AnyElement> = self
            .app_rows(kind, cx)
            .into_iter()
            .map(|entry| {
                let control = self.app_control(entry.kind, theme, lang, cx);
                row(&entry.label, &entry.detail, control, theme)
            })
            .collect();
        card(rows, theme)
    }

    /// The control for one of the app's own settings.
    fn app_control(
        &self,
        kind: AppSettingKind,
        theme: &Theme,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (
            appearance,
            language,
            player_style,
            quality,
            hot,
            normalize,
            cache,
            used,
            smoke,
            fog,
            grow,
            update_checks,
            update_downloads,
            checking_updates,
        ) = {
            let app = self.app.read(cx);
            (
                app.settings.appearance,
                app.settings.language,
                app.settings.player_style,
                app.settings.quality,
                app.settings.hot_comments,
                app.settings.normalize,
                app.settings.cache_mb,
                app.cache_used.unwrap_or(0) > 0,
                app.settings.smoke,
                app.settings.fog_backdrop,
                app.settings.grow_from_cover,
                app.settings.update_checks,
                app.settings.update_downloads,
                matches!(app.update_state, crate::updates::UpdateState::Checking),
            )
        };
        match kind {
            AppSettingKind::Appearance => {
                self.appearance_control(theme, lang, appearance, cx)
            }
            AppSettingKind::Language => self.language_control(theme, lang, language, cx),
            AppSettingKind::PlayerStyle => {
                let choices: Vec<AnyElement> = PlayerStyle::ALL
                    .into_iter()
                    .map(|choice| {
                        let selected = player_style == choice;
                        let app = self.app.clone();
                        Button::new(SharedString::from(format!(
                            "settings-player-style-{}",
                            choice.name()
                        )))
                        .label(i18n::tr(lang, choice.name()))
                        .when(selected, |button| button.primary())
                        .when(!selected, |button| button.ghost())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            app.update(cx, |view, cx| view.set_player_style(choice, cx));
                        }))
                        .into_any_element()
                    })
                    .collect();
                h_flex().gap(px(8.)).children(choices).into_any_element()
            }
            AppSettingKind::Quality => {
                let choices: Vec<AnyElement> = Quality::ALL
                    .into_iter()
                    .map(|choice| {
                        let selected = quality == choice;
                        let app = self.app.clone();
                        Button::new(SharedString::from(format!(
                            "settings-quality-{}",
                            choice.level()
                        )))
                        .label(i18n::tr(lang, choice.name()))
                        .when(selected, |button| button.primary())
                        .when(!selected, |button| button.ghost())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            app.update(cx, |view, cx| view.set_quality(choice, cx));
                        }))
                        .into_any_element()
                    })
                    .collect();
                h_flex().gap(px(8.)).children(choices).into_any_element()
            }
            AppSettingKind::HotComments => {
                let app = self.app.clone();
                Button::new("settings-hot-comments")
                    .label(i18n::tr(lang, if hot { "On" } else { "Off" }))
                    .when(hot, |button| button.primary())
                    .when(!hot, |button| button.ghost())
                    .on_click(cx.listener(move |_, _, _, cx| {
                        app.update(cx, |view, cx| view.set_hot_comments(!hot, cx));
                    }))
                    .into_any_element()
            }
            AppSettingKind::Normalize => {
                let app = self.app.clone();
                Button::new("settings-normalize")
                    .label(i18n::tr(lang, if normalize { "On" } else { "Off" }))
                    .when(normalize, |button| button.primary())
                    .when(!normalize, |button| button.ghost())
                    .on_click(cx.listener(move |_, _, _, cx| {
                        app.update(cx, |view, cx| view.set_normalize(!normalize, cx));
                    }))
                    .into_any_element()
            }
            AppSettingKind::Cache => {
                let choices: Vec<AnyElement> = CACHE_LIMITS
                    .iter()
                    .map(|(mb, label)| {
                        let mb = *mb;
                        let selected = cache == mb;
                        let app = self.app.clone();
                        Button::new(SharedString::from(format!("settings-cache-{mb}")))
                            .label(i18n::tr(lang, label))
                            .when(selected, |button| button.primary())
                            .when(!selected, |button| button.ghost())
                            .on_click(cx.listener(move |_, _, _, cx| {
                                app.update(cx, |view, cx| view.set_cache_limit(mb, cx));
                            }))
                            .into_any_element()
                    })
                    .collect();
                h_flex().gap(px(8.)).children(choices).into_any_element()
            }
            AppSettingKind::ClearCache => {
                let app = self.app.clone();
                Button::new("settings-clear-cache")
                    .label(i18n::tr(lang, "Clear"))
                    .ghost()
                    .disabled(!used)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        app.update(cx, |view, cx| view.clear_cache(cx));
                    }))
                    .into_any_element()
            }
            AppSettingKind::Smoke => {
                let app = self.app.clone();
                Button::new("settings-smoke")
                    .label(i18n::tr(lang, if smoke { "On" } else { "Off" }))
                    .when(smoke, |button| button.primary())
                    .when(!smoke, |button| button.ghost())
                    .on_click(cx.listener(move |_, _, _, cx| {
                        app.update(cx, |view, cx| view.set_smoke(!smoke, cx));
                    }))
                    .into_any_element()
            }
            AppSettingKind::FogBackdrop => {
                let app = self.app.clone();
                Button::new("settings-fog-backdrop")
                    .label(i18n::tr(lang, if fog { "On" } else { "Off" }))
                    .when(fog, |button| button.primary())
                    .when(!fog, |button| button.ghost())
                    .on_click(cx.listener(move |_, _, _, cx| {
                        app.update(cx, |view, cx| view.set_fog_backdrop(!fog, cx));
                    }))
                    .into_any_element()
            }
            AppSettingKind::GrowFromCover => {
                let app = self.app.clone();
                Button::new("settings-grow-from-cover")
                    .label(i18n::tr(lang, if grow { "On" } else { "Off" }))
                    .when(grow, |button| button.primary())
                    .when(!grow, |button| button.ghost())
                    .on_click(cx.listener(move |_, _, _, cx| {
                        app.update(cx, |view, cx| view.set_grow_from_cover(!grow, cx));
                    }))
                    .into_any_element()
            }
            AppSettingKind::UpdateChecks => {
                let app = self.app.clone();
                Button::new("settings-update-checks")
                    .label(i18n::tr(lang, if update_checks { "On" } else { "Off" }))
                    .when(update_checks, |button| button.primary())
                    .when(!update_checks, |button| button.ghost())
                    .on_click(cx.listener(move |_, _, _, cx| {
                        app.update(cx, |view, cx| view.set_update_checks(!update_checks, cx));
                    }))
                    .into_any_element()
            }
            AppSettingKind::UpdateDownloads => {
                let app = self.app.clone();
                Button::new("settings-update-downloads")
                    .label(i18n::tr(lang, if update_downloads { "On" } else { "Off" }))
                    .when(update_downloads, |button| button.primary())
                    .when(!update_downloads, |button| button.ghost())
                    .disabled(!update_checks)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        app.update(cx, |view, cx| {
                            view.set_update_downloads(!update_downloads, cx)
                        });
                    }))
                    .into_any_element()
            }
            AppSettingKind::UpdateVersion => {
                let (available, downloading, ready, release_url, retry) = {
                    let app = self.app.read(cx);
                    match &app.update_state {
                        crate::updates::UpdateState::Available(release) => (
                            release.installer.is_some(),
                            false,
                            false,
                            release.url.clone(),
                            false,
                        ),
                        crate::updates::UpdateState::Downloading(_) => {
                            (false, true, false, String::new(), false)
                        }
                        crate::updates::UpdateState::Ready(_, _) => {
                            (false, false, true, String::new(), false)
                        }
                        crate::updates::UpdateState::DownloadFailed(release, _) => {
                            (release.installer.is_some(), false, false, release.url.clone(), true)
                        }
                        _ => (false, false, false, String::new(), false),
                    }
                };
                let check_app = self.app.clone();
                let download_app = self.app.clone();
                let install_app = self.app.clone();
                h_flex()
                    .gap(px(8.))
                    .when(downloading, |row| {
                        row.child(
                            Button::new("settings-update-busy")
                                .label(i18n::tr(lang, "Downloading…"))
                                .ghost()
                                .disabled(true),
                        )
                    })
                    .when(!downloading, |row| {
                        row.child(
                            Button::new("settings-check-updates")
                                .label(i18n::tr(lang, "Check for Updates"))
                                .ghost()
                                .disabled(checking_updates)
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    check_app.update(cx, |view, cx| {
                                        view.check_updates(true, cx)
                                    });
                                })),
                        )
                    })
                    .when(available || retry, |row| {
                        row.child(
                            Button::new("settings-download-update")
                                .label(i18n::tr(lang, "Download Update"))
                                .primary()
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    download_app.update(cx, |view, cx| {
                                        view.download_update_now(cx)
                                    });
                                })),
                        )
                    })
                    .when(ready, |row| {
                        row.child(
                            Button::new("settings-install-update")
                                .label(i18n::tr(lang, "Install Update"))
                                .primary()
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    install_app.update(cx, |view, cx| view.install_update(cx));
                                })),
                        )
                    })
                    .when(!available && !downloading && !ready && !release_url.is_empty(), |row| {
                        row.child(
                            Button::new("settings-release-page")
                                .label(i18n::tr(lang, "Open Release Page"))
                                .ghost()
                                .on_click(cx.listener(move |_, _, _, _| {
                                    let _ = jiyin_platform::open_url(&release_url);
                                })),
                        )
                    })
                    .into_any_element()
            }
        }
    }

    /// The choices of how the app looks.
    fn appearance_control(
        &self,
        _theme: &Theme,
        lang: Language,
        appearance: Appearance,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        h_flex()
            .gap(px(8.))
            .children(
                Appearance::ALL.map(|choice| self.appearance_button(choice, lang, appearance, cx)),
            )
            .into_any_element()
    }

    /// The choices of what the app speaks.
    fn language_control(
        &self,
        _theme: &Theme,
        lang: Language,
        current: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        h_flex()
            .gap(px(8.))
            .children(
                Language::ALL.map(|choice| self.language_button(choice, lang, current, cx)),
            )
            .into_any_element()
    }

    /// Whether a search, lower case, finds any of the texts, as `settingsMatch`
    /// in `ui_settings.go` answers.
    fn matches(query: &str, texts: &[&str]) -> bool {
        texts
            .iter()
            .any(|text| text.to_lowercase().contains(query))
    }

    /// Every setting the search finds, across all the pages, grouped under the
    /// name of its page, as `settingsGroup` in `ui_settings.go` draws them.
    fn results(
        &self,
        pages: &[Page],
        query: &str,
        theme: &Theme,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut groups: Vec<AnyElement> = Vec::new();
        // The app's own pages, each searched as a whole when its name matches,
        // as `settingsGroup` in `ui_settings.go` draws them.
        for kind in [
            PageKind::General,
            PageKind::Playback,
            PageKind::Cache,
            PageKind::Experiments,
            PageKind::Updates,
        ] {
            let title = Self::page_title(kind, lang);
            let all = Self::matches(query, &[title.as_str()]);
            let rows: Vec<AnyElement> = self
                .app_rows(kind, cx)
                .into_iter()
                .filter(|entry| {
                    all || Self::matches(query, &[entry.label.as_str(), entry.detail.as_str()])
                })
                .map(|entry| {
                    let control = self.app_control(entry.kind, theme, lang, cx);
                    row(&entry.label, &entry.detail, control, theme)
                })
                .collect();
            if !rows.is_empty() {
                groups.push(group(&title, card(rows, theme), theme));
            }
        }
        for item in pages.iter() {
            let PageKind::Source(index) = item.kind else {
                continue;
            };
            let all = Self::matches(query, &[item.title.as_str()]);
            let mut rows: Vec<AnyElement> = Vec::new();
            for data in &item.rows {
                let mut detail = data.setting.help.clone().unwrap_or_default();
                if let Some(link) = &data.setting.link {
                    if !detail.is_empty() {
                        detail.push_str(" · ");
                    }
                    detail.push_str(link);
                }
                if all
                    || Self::matches(
                        query,
                        &[
                            data.setting.label.as_str(),
                            detail.as_str(),
                            data.setting.key.as_str(),
                        ],
                    )
                {
                    rows.push(self.source_row(index, data, theme, lang, cx));
                }
            }
            if !rows.is_empty() {
                groups.push(group(&item.title, card(rows, theme), theme));
            }
        }
        if groups.is_empty() {
            return div()
                .mt(px(8.))
                .mx(px(4.))
                .text_size(px(13.5))
                .text_color(theme.muted_foreground)
                .child(i18n::tr(lang, "No settings found"))
                .into_any_element();
        }
        v_flex().w_full().gap(px(8.)).children(groups).into_any_element()
    }

    /// One appearance, to take or to see is already taken.
    fn appearance_button(
        &self,
        appearance: Appearance,
        lang: Language,
        current: Appearance,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let app = self.app.clone();
        Button::new(SharedString::from(format!(
            "settings-appearance-{}",
            appearance.name()
        )))
        .label(i18n::tr(lang, appearance.name()))
        .when(current == appearance, |button| button.primary())
        .when(current != appearance, |button| button.ghost())
        .on_click(cx.listener(move |_, _, window, cx| {
            app.update(cx, |view, cx| {
                view.set_appearance(appearance, window, cx)
            });
        }))
        .into_any_element()
    }

    /// One language, to take or to see is already taken.
    fn language_button(
        &self,
        language: Language,
        lang: Language,
        current: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let app = self.app.clone();
        Button::new(SharedString::from(format!(
            "settings-language-{}",
            language.name(Language::English)
        )))
        .label(language.name(lang))
        .when(current == language, |button| button.primary())
        .when(current != language, |button| button.ghost())
        .on_click(cx.listener(move |_, _, window, cx| {
            app.update(cx, |view, cx| view.set_language(language, window, cx));
        }))
        .into_any_element()
    }

    /// A source's settings, under the source's name in the list.
    fn source_page(
        &self,
        item: &Page,
        theme: &Theme,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let PageKind::Source(index) = item.kind else {
            return div().into_any_element();
        };
        let rows: Vec<AnyElement> = item
            .rows
            .iter()
            .map(|data| self.source_row(index, data, theme, lang, cx))
            .collect();
        card(rows, theme)
    }

    /// One of a source's settings, as the page draws it.
    fn source_row(
        &self,
        index: usize,
        data: &RowData,
        theme: &Theme,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let setting = &data.setting;
        let (kind, edit) = {
            let app = self.app.read(cx);
            (
                crate::settings::setting_control(setting, &data.value),
                app.setting_edit(index, &setting.key),
            )
        };
        let inner = match kind {
            SettingControl::Boolean => {
                self.boolean_control(index, setting, &edit, lang, cx)
            }
            SettingControl::Select => self.select_control(index, setting, &edit, lang, cx),
            SettingControl::Password | SettingControl::Text => match &data.input {
                Some(input) => Input::new(input).w(px(240.)).into_any_element(),
                None => div().into_any_element(),
            },
        };
        // A password is kept by its buttons, and any typed setting that failed
        // to save offers to try again or put it back.
        let control = if kind == SettingControl::Password
            || (kind != SettingControl::Text && edit.failed)
        {
            v_flex()
                .items_end()
                .gap(px(6.))
                .child(inner)
                .child(self.typed_actions(index, setting, &edit, lang, cx))
                .into_any_element()
        } else {
            inner
        };
        let mut detail = setting.help.clone().unwrap_or_default();
        if let Some(link) = &setting.link {
            if !detail.is_empty() {
                detail.push_str(" · ");
            }
            detail.push_str(link);
        }
        row(&setting.label, &detail, control, theme)
    }

    /// Save changes and Discard changes for a typed setting: both wait while
    /// the value is saving or matches what the source holds, unless the last
    /// save failed.
    fn typed_actions(
        &self,
        index: usize,
        setting: &Setting,
        edit: &SettingEdit,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let disabled = edit.saving || (!edit.failed && edit.value == edit.source);
        let key = setting.key.clone();
        let save_key = key.clone();
        let save_app = self.app.clone();
        let discard_app = self.app.clone();
        h_flex()
            .gap(px(8.))
            .child(
                Button::new(SharedString::from(format!("setting-{index}-{key}-save")))
                    .label(i18n::tr(lang, "Save changes"))
                    .primary()
                    .disabled(disabled)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let key = save_key.clone();
                        save_app.update(cx, |view, cx| {
                            view.keep_typed_setting(index, &key, cx)
                        });
                    }))
                    .into_any_element(),
            )
            .child(
                Button::new(SharedString::from(format!(
                    "setting-{index}-{key}-discard"
                )))
                .label(i18n::tr(lang, "Discard changes"))
                .ghost()
                .disabled(disabled)
                .on_click(cx.listener(move |_, _, window, cx| {
                    let key = key.clone();
                    discard_app.update(cx, |view, cx| {
                        view.discard_typed_setting(index, &key, window, cx)
                    });
                }))
                .into_any_element(),
            )
            .into_any_element()
    }

    /// A setting that is on or off.
    fn boolean_control(
        &self,
        index: usize,
        setting: &Setting,
        edit: &SettingEdit,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = setting.key.clone();
        let on = edit.value == "true";
        let app = self.app.clone();
        Button::new(SharedString::from(format!("setting-{index}-{key}")))
            .label(i18n::tr(lang, if on { "On" } else { "Off" }))
            .when(on, |button| button.primary())
            .when(!on, |button| button.ghost())
            .disabled(edit.saving)
            .on_click(cx.listener(move |_, _, _, cx| {
                let value = if on { "false" } else { "true" };
                app.update(cx, |view, cx| {
                    view.set_typed_setting(index, &key, value, cx)
                });
            }))
            .into_any_element()
    }

    /// A setting chosen from its options, each shown by its own label; an
    /// unlisted current value shows first as `Current value [x]`.
    fn select_control(
        &self,
        index: usize,
        setting: &Setting,
        edit: &SettingEdit,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = setting.key.clone();
        let options: Vec<AnyElement> =
            crate::settings::select_choices(setting, &edit.value, lang)
                .into_iter()
                .enumerate()
                .map(|(position, (value, label))| {
                    let selected = match &value {
                        Some(value) => value == &edit.value,
                        None => true,
                    };
                    let button = Button::new(SharedString::from(format!(
                        "setting-{index}-{key}-{position}"
                    )))
                    .label(label)
                    .disabled(edit.saving)
                    .when(selected, |button| button.primary())
                    .when(!selected, |button| button.ghost());
                    match value {
                        Some(value) => {
                            let key = key.clone();
                            let app = self.app.clone();
                            button
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    app.update(cx, |view, cx| {
                                        view.set_typed_setting(index, &key, &value, cx)
                                    });
                                }))
                                .into_any_element()
                        }
                        None => button.into_any_element(),
                    }
                })
                .collect();
        h_flex()
            .gap(px(4.))
            .flex_wrap()
            .children(options)
            .into_any_element()
    }
}

/// The window's close button: the only one MyGo leaves its settings window.
fn close_button(theme: &Theme, cx: &mut Context<SettingsWindow>) -> AnyElement {
    let hover = theme.muted;
    let foreground = theme.muted_foreground;
    div()
        .id("settings-close")
        .h_full()
        .w(px(46.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |this| this.bg(hover))
        .window_control_area(WindowControlArea::Close)
        .when(!cfg!(windows), |this| {
            this.on_click(cx.listener(|_, _, window, _| window.remove_window()))
        })
        .child(
            Icon::new(IconName::WindowClose)
                .size(px(12.))
                .text_color(foreground),
        )
        .into_any_element()
}

/// A page's rows found by a search, under the page's name.
fn group(title: &str, card: AnyElement, theme: &Theme) -> AnyElement {
    v_flex()
        .w_full()
        .gap(px(6.))
        .child(
            div()
                .px(px(4.))
                .mt(px(8.))
                .text_size(px(12.))
                .font_semibold()
                .text_color(theme.muted_foreground)
                .child(title.to_string()),
        )
        .child(card)
        .into_any_element()
}

/// A page's rows, in a card.
fn card(rows: Vec<AnyElement>, theme: &Theme) -> AnyElement {
    v_flex()
        .w_full()
        .rounded(px(12.))
        .border_1()
        .border_color(theme.border)
        .overflow_hidden()
        .children(rows)
        .into_any_element()
}

/// One setting: what it is, what it means, and the control for it.
fn row(label: &str, detail: &str, control: AnyElement, theme: &Theme) -> AnyElement {
    h_flex()
        .w_full()
        .min_h(px(48.))
        .px(px(16.))
        .py(px(12.))
        .gap(px(16.))
        .items_center()
        .border_b_1()
        .border_color(theme.border)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_medium()
                        .text_color(theme.foreground)
                        .child(label.to_string()),
                )
                .children((!detail.is_empty()).then(|| {
                    div()
                        .text_size(px(12.))
                        .text_color(theme.muted_foreground)
                        .child(detail.to_string())
                })),
        )
        .child(control)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{scroll_key, shortcut, SettingsWindow, Shortcut};

    #[test]
    fn another_page_or_search_starts_the_settings_at_the_top() {
        assert_eq!(scroll_key(1, ""), scroll_key(1, ""));
        assert_ne!(scroll_key(1, ""), scroll_key(2, ""));
        assert_ne!(scroll_key(1, ""), scroll_key(1, "fog"));
        assert_ne!(scroll_key(1, "fog"), scroll_key(1, "smoke"));
    }

    #[test]
    fn a_search_finds_settings_by_any_of_their_texts() {
        assert!(SettingsWindow::matches(
            "language",
            &["Language", "The language the app speaks."]
        ));
        assert!(SettingsWindow::matches("app speaks", &["Language", "The language the app speaks."]));
        assert!(!SettingsWindow::matches("theme", &["Language", "The language the app speaks."]));
    }

    #[test]
    fn the_keyboard_finds_and_closes() {
        assert_eq!(shortcut("f", true, false), Some(Shortcut::FocusSearch));
        assert_eq!(shortcut("w", true, false), Some(Shortcut::Close));
        assert_eq!(shortcut("w", false, false), None);
        assert_eq!(shortcut("w", true, true), None);
        assert_eq!(shortcut("x", true, false), None);
    }
}
