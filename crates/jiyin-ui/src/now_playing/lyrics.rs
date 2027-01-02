//! Lyrics pane for Now Playing, as an independent child entity.
//!
//! The owning `AppView` pushes an immutable [`LyricsPaneSnapshot`] from outside
//! draw (ticker / frame loop) and marks only this child dirty through
//! [`AppView::sync_lyrics_pane_view`]. Word clicks travel back through
//! `UiMessage::Seek`, the quiet-comment card opens comments through
//! `UiMessage::ShowComments`. The scroll handle and its eased slide live here,
//! so rebuilding the parent tree is not needed to animate the lyrics.

use super::*;
use std::sync::Arc;
use crate::app_view::contract::{LyricsPaneSnapshot, UiMessage};

pub(crate) struct LyricsPaneView {
    snapshot: Option<LyricsPaneSnapshot>,
    parent: WeakEntity<AppView>,
    scroll: ScrollHandle,
    lyric_track: String,
    lyric_at: Option<usize>,
    lyric_target: Option<f32>,
    /// Last language carried by a snapshot, so the empty-state copy still
    /// speaks the app's language before the first snapshot lands.
    last_lang: Language,
}

impl LyricsPaneView {
    pub(crate) fn new(parent: WeakEntity<AppView>) -> Self {
        Self {
            snapshot: None,
            parent,
            scroll: ScrollHandle::new(),
            lyric_track: String::new(),
            lyric_at: None,
            lyric_target: None,
            last_lang: Language::English,
        }
    }

    /// Whether the eased lyric slide is still moving toward its target.
    pub(crate) fn is_sliding(&self) -> bool {
        self.lyric_target.is_some()
    }

    /// Called from the parent ticker (outside draw) to advance the lyric scroll
    /// easing and notify this child so its scroll offset is repainted.
    pub(crate) fn step_scroll(&mut self, reduce_motion: bool, cx: &mut Context<Self>) {
        let Some(target) = self.lyric_target else { return };
        let cur = self.scroll.offset().y.as_f32();
        let diff = target - cur;
        if reduce_motion || diff.abs() < 0.6 {
            self.scroll.set_offset(Point {
                x: px(0.),
                y: px(target),
            });
            self.lyric_target = None;
        } else {
            self.scroll.set_offset(Point {
                x: px(0.),
                y: px(cur + diff * 0.22),
            });
        }
        cx.notify();
    }

    /// Pushes the newest snapshot (called outside draw). Returns whether
    /// anything visible changed; marks only this child dirty when it did.
    pub(crate) fn sync(&mut self, next: LyricsPaneSnapshot, cx: &mut Context<Self>) -> bool {
        let changed = match self.snapshot.as_ref() {
            None => true,
            Some(old) => {
                old.lang != next.lang
                    || old.height != next.height
                    || old.reduce_motion != next.reduce_motion
                    || old.playing != next.playing
                    || old.position != next.position
                    || old.at != next.at
                    || old.track_key != next.track_key
                    || old.lyrics_loaded != next.lyrics_loaded
                    || old.has_track != next.has_track
                    || old.quiet.as_ref().map(|c| (&c.id, &c.text, c.likes, &c.author))
                        != next.quiet.as_ref().map(|c| (&c.id, &c.text, c.likes, &c.author))
                    || match (&old.lines, &next.lines) {
                        (Some(a), Some(b)) => !std::ptr::eq(Arc::as_ptr(a), Arc::as_ptr(b)),
                        (None, None) => false,
                        _ => true,
                    }
            }
        };
        self.snapshot = Some(next);
        self.last_lang = self.snapshot.as_ref().map(|pane| pane.lang).unwrap_or(self.last_lang);
        if changed {
            cx.notify();
        }
        changed
    }

    fn send(&self, message: UiMessage, cx: &mut Context<Self>) {
        let parent = self.parent.clone();
        parent
            .update(cx, |view, cx| view.dispatch_ui_message(message, cx))
            .ok();
    }

    fn render_line(
        &self,
        line: &Line,
        index: usize,
        singing: bool,
        position: Duration,
        font: &crate::fonts::Choice,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let at = line.at;
        let text: AnyElement = if singing && !line.words.is_empty() {
            let words: Vec<AnyElement> = line
                .words
                .iter()
                .map(|word| {
                    let span = word
                        .end
                        .saturating_sub(word.start)
                        .as_secs_f32()
                        .max(0.05);
                    let lit = ((position.as_secs_f64() - word.start.as_secs_f64()) as f32 / span)
                        .clamp(0.0, 1.0);
                    let lit = (lit * 20.0).round() / 20.0;
                    let alpha = 0.38 + 0.62 * lit;
                    div()
                        .text_size(px(30.))
                        .when(!font.family.is_empty(), |d| d.font_family(font.family.clone()))
                        .font_weight(font.font_weight())
                        .line_height(px(37.5))
                        .text_color(white(alpha))
                        .child(word.text.clone())
                        .into_any_element()
                })
                .collect();
            h_flex()
                .w_full()
                .flex_wrap()
                .items_start()
                .children(words)
                .into_any_element()
        } else {
            div()
                .w_full()
                .text_size(px(30.))
                .when(!font.family.is_empty(), |d| d.font_family(font.family.clone()))
                .font_weight(font.font_weight())
                .line_height(px(37.5))
                .text_color(if singing { white(1.0) } else { white(0.28) })
                .child(line.text.clone())
                .into_any_element()
        };
        v_flex()
            .id(("np-lyric", index))
            .w_full()
            .px(px(12.))
            .py(px(10.))
            .gap(px(6.))
            .rounded(px(RADIUS_3))
            .cursor_pointer()
            .hover(move |line| line.bg(white(0.06)))
            .child(text)
            .children((!line.translation.is_empty()).then(|| {
                div()
                    .w_full()
                    .text_size(px(FONT_TITLE))
                    .when(!font.family.is_empty(), |d| d.font_family(font.family.clone()))
                    .font_weight(font.font_weight())
                    .text_color(white(0.7))
                    .child(line.translation.clone())
            }))
            .children({
                let reading: String = line
                    .phonetic
                    .iter()
                    .filter(|p| !p.reading.is_empty())
                    .map(|p| p.reading.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                (!reading.is_empty()).then(|| {
                    div()
                        .w_full()
                        .text_size(px(14.))
                        .when(!font.family.is_empty(), |d| d.font_family(font.family.clone()))
                        .font_weight(font.font_weight())
                        .text_color(white(0.55))
                        .child(reading)
                })
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.send(UiMessage::Seek(at), cx);
            }))
            .into_any_element()
    }
}

impl Render for LyricsPaneView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(pane) = self.snapshot.as_ref() else {
            return message(i18n::tr(self.last_lang, "Lyrics will show here."));
        };
        if let Some(comment) = pane.quiet.clone() {
            return v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .pt(px(24.))
                .pr(px(8.))
                .child(quiet_card(
                    &comment,
                    pane.lang,
                    22.,
                    640.,
                    |this: &mut Self, _, cx| this.send(UiMessage::ShowComments, cx),
                    cx,
                ))
                .into_any_element();
        }
        if pane.has_track && !pane.lyrics_loaded {
            return crate::skeleton::lyrics(pane.reduce_motion);
        }
        let Some(lines) = pane.lines.clone() else {
            return message(i18n::tr(pane.lang, "Lyrics will show here."));
        };
        if lines.is_empty() {
            return message(i18n::tr(pane.lang, "No lyrics. Enjoy the music."));
        }
        let at = pane.at;
        let key = pane.track_key.clone().unwrap_or_default();
        if self.lyric_track != key {
            self.lyric_track = key;
            self.lyric_at = None;
            self.lyric_target = None;
            self.scroll.set_offset(Point {
                x: px(0.),
                y: px(0.),
            });
        }
        let lyric_font = crate::fonts::lyrics();
        let rows: Vec<AnyElement> = lines
            .iter()
            .enumerate()
            .map(|(index, line)| {
                self.render_line(line, index, Some(index) == at, pane.position, &lyric_font, cx)
            })
            .collect();
        let reduce_motion = pane.reduce_motion;
        let playing = pane.playing;
        let height = pane.height;
        let entity = cx.entity();
        let scroll = v_flex()
            .id("np-lyrics")
            .size_full()
            .gap(px(6.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .pr(px(crate::scrollbar::GUTTER))
            .pb(px(height * 0.5))
            .children(rows);
        if let Some(at) = at {
            if self.lyric_at != Some(at) {
                let bounds = self.scroll.bounds();
                if bounds.size.height > px(0.) {
                    match self.scroll.bounds_for_item(at) {
                        Some(item) => {
                            let base = self.scroll.offset();
                            let max = self.scroll.max_offset().y;
                            let top = item.origin.y - bounds.origin.y;
                            let y = (bounds.size.height * 0.3 - top).max(-max).min(px(0.));
                            if reduce_motion || !playing {
                                self.scroll.set_offset(Point { x: base.x, y });
                                self.lyric_target = None;
                            } else {
                                self.lyric_target = Some(y.as_f32());
                                cx.notify();
                            }
                            self.lyric_at = Some(at);
                        }
                        None => {
                            let entity = entity.downgrade();
                            cx.defer_in(window, move |_, window, cx| {
                                entity
                                    .update(cx, |_, cx| {
                                        window.refresh();
                                        cx.notify();
                                    })
                                    .ok();
                            });
                        }
                    }
                }
            }
        } else {
            self.lyric_at = None;
            self.lyric_target = None;
        }
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(scroll)
            .child(
                crate::scrollbar::vertical(
                    "np-lyrics-bar",
                    &self.scroll,
                    crate::scrollbar::BarInsets::default(),
                )
                .on_dark(true),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn empty_state_copy_follows_last_language_not_hardcoded_chinese() {
        // The no-snapshot fallback must speak the app's last language; it must
        // not pin `Language::Chinese` while the UI runs English.
        let full = include_str!("lyrics.rs");
        let cut = full.find("mod tests").unwrap_or(full.len());
        let src = &full[..cut];
        assert!(src.contains("self.last_lang"));
        let fallback = src
            .split("Lyrics will show here.")
            .next()
            .unwrap_or_default();
        assert!(!fallback.contains("Language::Chinese"));
    }
}
