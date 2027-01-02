//! Play queue pane for Now Playing (split out of `now_playing.rs`).

use super::*;


/// The cover of the song playing in the queue, if any.
pub(crate) fn playing_index(snapshot: &Snapshot) -> Option<usize> {
    if snapshot.at < 0 {
        return None;
    }
    snapshot.order.get(snapshot.at as usize).copied()
}


/// The whole queue in play order, the track playing marked among the others:
/// a click plays one there, and the list stays as it is.
pub(crate) fn queue(
    snapshot: &Snapshot,
    player: &Player,
    lang: Language,
    view: &mut AppView,
    window: &Window,
    cx: &mut Context<AppView>,
) -> AnyElement {
    if snapshot.order.is_empty() {
        view.queue_at = -1;
        return message(i18n::tr(lang, "Nothing queued yet."));
    }
    // Opened, it shows the track playing at its top; after, it follows it
    // as little as keeps it in view, as `queuePane` in `ui_nowplaying.go`
    // scrolls it. Rows are a constant pitch of 60 (58 high plus a 2 gap),
    // so where the playing track lies is arithmetic — the list is windowed
    // and the row may not be built.
    const TOP_PAD: f32 = 8.;
    const ROW_PITCH: f32 = 60.;
    const ROW_BODY: f32 = 58.;
    let total = snapshot.order.len();
    let at = snapshot.at;
    if at < 0 {
        view.queue_at = -1;
    } else if view.queue_at != at {
        let bounds = view.queue_scroll.bounds();
        if bounds.size.height > px(0.) {
            let reach = view.queue_scroll.max_offset().y;
            let expected = (total as f32 * ROW_PITCH + TOP_PAD + 40. - f32::from(bounds.size.height)).max(0.);
            if (f32::from(reach) - expected).abs() > 4. {
                // The content height has not caught up with the queue yet:
                // the next frame knows how far it can scroll.
                cx.defer_in(window, |_, _, cx| cx.notify());
            } else {
                let row_top = TOP_PAD + at as f32 * ROW_PITCH;
                let base = view.queue_scroll.offset();
                let cur = -f32::from(base.y);
                let view_h = f32::from(bounds.size.height);
                let target = if view.queue_at < 0 {
                    -(row_top - TOP_PAD)
                } else if row_top < cur {
                    -(row_top - TOP_PAD)
                } else if row_top + ROW_BODY > cur + view_h {
                    -(row_top + ROW_BODY + TOP_PAD - view_h)
                } else {
                    f32::from(base.y)
                };
                view.queue_scroll.set_offset(Point {
                    x: base.x,
                    y: px(target).max(-reach).min(px(0.)),
                });
                view.queue_at = at;
            }
        } else {
            cx.defer_in(window, |_, _, cx| cx.notify());
        }
    }
    let token = format!(
        "np-queue:{}",
        snapshot
            .order
            .first()
            .map(|&index| snapshot.queue[index].id.as_str())
            .unwrap_or("")
    );
    let viewport = view.queue_scroll.bounds();
    let (start, end) = crate::list_window::range(
        &token,
        f32::from(view.queue_scroll.offset().y),
        f32::from(viewport.origin.y),
        f32::from(viewport.size.height),
        ROW_PITCH,
        total,
        4,
        TOP_PAD,
    );
    let mut rows: Vec<AnyElement> = Vec::with_capacity(end - start + 3);
    rows.push(crate::list_window::Probe::new(token).into_any_element());
    if start > 0 {
        rows.push(
            div()
                .w_full()
                .h(px(TOP_PAD + start as f32 * ROW_PITCH))
                .flex_shrink_0()
                .into_any_element(),
        );
    } else {
        // The scroller's own top padding sits below the probe.
        rows.push(
            div()
                .w_full()
                .h(px(TOP_PAD))
                .flex_shrink_0()
                .into_any_element(),
        );
    }
    for row in start..end {
        let index = snapshot.order[row];
        rows.push(
            v_flex()
                .w_full()
                .h(px(ROW_PITCH))
                .pb(px(ROW_PITCH - ROW_BODY))
                .flex_shrink_0()
                .child(queue_row(snapshot, row, index, player, view, cx))
                .into_any_element(),
        );
    }
    if end < total {
        rows.push(
            div()
                .w_full()
                .h(px((total - end) as f32 * ROW_PITCH))
                .flex_shrink_0()
                .into_any_element(),
        );
    }
    let scroller = v_flex()
        .id("np-queue")
        .relative()
        .size_full()
        .pr(px(crate::scrollbar::GUTTER))
        .pb(px(40.))
        .track_scroll(&view.queue_scroll)
        .children(rows)
        .overflow_y_scroll();
    div()
        .relative()
        .w_full()
        .flex_1()
        .min_h_0()
        .child(scroller)
        .child(
            crate::scrollbar::vertical(
                "np-queue-bar",
                &view.queue_scroll,
                crate::scrollbar::BarInsets::default(),
            )
            .on_dark(true),
        )

        .into_any_element()
}


pub(crate) fn queue_row(
    snapshot: &Snapshot,
    row: usize,
    index: usize,
    player: &Player,
    view: &AppView,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let track = &snapshot.queue[index];
    let playing = snapshot.at >= 0 && row == snapshot.at as usize;
    let jump = !playing && !track.unavailable;
    let player = player.clone();
    let hover = white(0.08);
    let cover = match track
        .album
        .image_url
        .as_deref()
        .filter(|url| !url.is_empty())
    {
        Some(url) => crate::lazy::art(
            format!("queue-{index}"),
            url,
            96,
            crate::lazy::ArtSize::Square(42.),
            |src| img(src).size_full().rounded(px(7.)).into_any_element(),
        ),
        None => div()
            .size(px(42.))
            .flex_shrink_0()
            .rounded(px(7.))
            .bg(white(0.08))
            .into_any_element(),
    };
    let menu = crate::song_menu::SongMenu::new(track, "", view, cx);
    h_flex()
        .id(("np-queue-row", row))
        .w_full()
        .h(px(58.))
        .flex_shrink_0()
        .px(px(10.))
        .gap(px(14.))
        .items_center()
        .rounded(px(RADIUS_3))
        .when(playing, |row| row.bg(white(0.12)))
        .when(!playing, |row| {
            row.cursor_pointer().hover(move |row| row.bg(hover))
        })
        .when(track.unavailable, |row| row.opacity(0.4))
        .child(cover)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(
                    div()
                        .truncate()
                        .text_size(px(FONT_BODY_SM))
                        .font_medium()
                        .text_color(white(1.0))
                        .child(track.name.clone()),
                )
                .child(home::artist_links(
                    &format!("queue-{row}-credits"),
                    track,
                    FONT_META,
                    white(0.55),
                    white(1.0),
                    false,
                    view,
                    cx,
                )),
        )
        .child(
            div()
                .text_size(px(FONT_META))
                .font_features(crate::tabular())
                .text_color(white(0.4))
                .child(crate::clock(track.duration)),
        )
        .on_click(move |_, _, _| {
            if jump {
                player.jump(index);
            }
        })
        .context_menu(menu.open())

        .into_any_element()
}
