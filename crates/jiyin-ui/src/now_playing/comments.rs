//! Comments pane for Now Playing (split out of `now_playing.rs`).

use super::*;


/// The comments of what plays: a box to write one where the source takes
/// them, the list loading a page at a time, and its foot, as `commentsPane`
/// and `commentRow` in `ui_comments.go` draw them.
/// How tall a comment row will draw at `width`, so the comments list can show
/// only the rows in view: a single line plus padding, plus a line for every
/// line its text wraps onto, and one for its age when it has one.
pub(crate) fn comment_height(comment: &jiyin_core::Comment, width: f32) -> f32 {
    let per_line = (width / 15.0).floor().max(8.0);
    let mut lines = 0.0f32;
    for paragraph in comment.text.split('\n') {
        let units: f32 = paragraph
            .chars()
            .map(|ch| if ch.is_ascii() { 0.58 } else { 1.0 })
            .sum();
        lines += (units / per_line).ceil().max(1.0);
    }
    let mut height = 24.0 + 22.0 + 6.0 + lines.max(1.0) * 23.0;
    if comment.time > 0 {
        height += 6.0 + 16.0;
    }
    height + 1.0
}


pub(crate) fn comments_pane(
    view: &mut AppView,
    theme: &Theme,
    lang: Language,
    window: &Window,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let source_index = view.comments.source;
    let source = view.sources.get(source_index);
    let can_post = source.is_some_and(|source| source.can("postComment"));
    let can_like = source.is_some_and(|source| source.can("likeComment"));
    let has_list = !view.comments.list.is_empty();
    let loading = view.comments.loading;
    let loaded = view.comments.loaded;
    let err = view.comments.err.clone();
    let more = view.comments.more;
    let posting = view.comments.posting;
    let mut column = v_flex().flex_1().min_h_0().w_full().pt(px(4.));
    // Always show the comment composer: it belongs to the page even when
    // the current source has no postComment export. The send button is what
    // reflects whether posting is available.
    {
        let draft_empty = view.comment_draft.read(cx).value().trim().is_empty();
        let disabled = draft_empty || posting || !can_post;
        let input = Input::new(&view.comment_draft)
            .appearance(false)
            .bordered(false)
            .focus_bordered(false)
            .w_full()
            .text_size(px(FONT_BODY_SM))
            .text_color(white(0.96));
        let field = div()
            .flex_1()
            .min_w_0()
            .h(px(32.))
            .px(px(12.))
            .rounded_full()
            .border_1()
            .border_color(white(0.16))
            .bg(white(0.10))
            .flex()
            .items_center()
            .child(input);
        let send = div()
            .id("comment-post")
            .h(px(32.))
            .px(px(14.))
            .flex_shrink_0()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(white(0.14))
            .text_color(white(1.0))
            .text_size(px(FONT_BODY_SM))
            .font_semibold()
            .when(disabled, |button| button.opacity(0.5))
            .when(!disabled, |button| {
                button
                    .cursor_pointer()
                    .hover(|button| button.bg(white(0.22)))
                    .on_click(cx.listener(|view, _, _, cx| view.post_comment(cx)))
            })
            .child(i18n::tr(lang, "Post"));
        column = column.child(
            h_flex()
                .w_full()
                .pb(px(8.))
                .pr(px(8.))
                .gap(px(8.))
                .items_center()
                .child(field)
                .child(send),
        );
    }
    if has_list {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as i64)
            .unwrap_or(0);
        // The width the text of a comment wraps into, from the window's own
        // size, so only the rows in view (plus a few either side) are built
        // and asked for avatars: a song with hundreds of comments no longer
        // builds every row on each frame.
        let width = f32::from(window.viewport_size().width);
        let pad_x = ((width - NP_MAX_WIDTH) / 2.).max(72.);
        let side = ((width * 0.36).min(440.)).max(280.);
        let pane_w = (width - 2. * pad_x - side - NP_GAP).max(260.);
        let text_w = (pane_w - 8. - 24. - 34. - 12.).max(160.);
        let heights: Vec<f32> = view
            .comments
            .list
            .iter()
            .map(|comment| comment_height(comment, text_w) + 2.)
            .collect();
        let rows_total: f32 = heights.iter().sum();
        let foot_h = if loading {
            2.0 * (86.0 + 2.0)
        } else if !err.is_empty() || more {
            56.0
        } else {
            48.0
        };
        // The whole scroll's content: top padding, rows, the foot (or
        // skeletons) and the 48 px tail.
        view.comments.estimated_height = 4.0 + rows_total + foot_h + 48.0;
        let scroll_offset = (-f32::from(view.comments.scroll.offset().y)).max(0.0);
        let viewport_h = f32::from(view.comments.scroll.bounds().size.height);
        let viewport_h = if viewport_h > 0.0 { viewport_h } else { 560.0 };
        let overscan = 6;
        let mut visible_start = 0usize;
        let mut visible_end = view.comments.list.len();
        {
            let mut y = 4.0f32;
            let top = (scroll_offset - 140.0).max(0.0);
            let bottom = scroll_offset + viewport_h + 140.0;
            let mut started = false;
            for (index, height) in heights.iter().enumerate() {
                let next = y + *height;
                if !started && next >= top {
                    visible_start = index.saturating_sub(overscan);
                    started = true;
                }
                if next >= bottom {
                    visible_end = (index + 1 + overscan).min(heights.len());
                    break;
                }
                y = next;
            }
            if !started {
                visible_start = heights.len();
                visible_end = heights.len();
            }
        }
        let top_space: f32 = heights[..visible_start].iter().sum();
        let bottom_rows: f32 = heights[visible_end..].iter().sum();
        let mut rows: Vec<AnyElement> = Vec::with_capacity(visible_end - visible_start + 4);
        if visible_start > 0 {
            rows.push(div().w_full().h(px(top_space)).flex_shrink_0().into_any_element());
        }
        for comment in &view.comments.list[visible_start..visible_end] {
            rows.push(comment_row(comment, theme, lang, now_ms, can_like, text_w, cx));
        }
        // Space for the rows below the built ones, so the scrollbar tracks the
        // whole list and scrolling down brings the next rows into view.
        if bottom_rows > 0.0 {
            rows.push(div().w_full().h(px(bottom_rows)).flex_shrink_0().into_any_element());
        }
        if loading {
            rows.extend(crate::skeleton::comments(2, cx.reduce_motion()));
        } else if !err.is_empty() {
            rows.push(
                h_flex()
                    .h(px(56.))
                    .items_center()
                    .justify_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(FONT_META))
                            .text_color(white(0.55))
                            .child(err.clone()),
                    )
                    .child(comments_pill(
                        "comments-retry",
                        lang,
                        "Retry",
                        cx,
                        |view, cx| view.load_comments(cx),
                    ))
                    .into_any_element(),
            );
        } else if more {
            rows.push(
                div()
                    .h(px(56.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(comments_pill(
                        "comments-more",
                        lang,
                        "Load more",
                        cx,
                        |view, cx| view.load_comments(cx),
                    ))
                    .into_any_element(),
            );
        } else {
            rows.push(
                div()
                    .h(px(48.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(FONT_META))
                    .text_color(white(0.35))
                    .child(i18n::tr(lang, "That's all the comments"))
                    .into_any_element(),
            );
        }
        column = column.child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(
                    v_flex()
                        .id("np-comments")
                        .size_full()
                        .gap(px(2.))
                        .pt(px(4.))
                        .pr(px(crate::scrollbar::GUTTER))
                        .pb(px(48.))
                        .track_scroll(&view.comments.scroll)
                        .overflow_y_scroll()
                        .children(rows),
                )
                .child(
                    crate::scrollbar::vertical(
                        "np-comments-bar",
                        &view.comments.scroll,
                        crate::scrollbar::BarInsets::default(),
                    )
                    .on_dark(true),
                ),
        );
    } else if loading || (!loaded && err.is_empty()) {
        column = column.child(
            v_flex()
                .id("np-comments-loading")
                .flex_1()
                .min_h_0()
                .w_full()
                .pt(px(4.))
                .pr(px(crate::scrollbar::GUTTER))
                .pb(px(48.))
                .overflow_y_scrollbar()
                .children(crate::skeleton::comments(6, cx.reduce_motion())),
        );
    } else if !err.is_empty() {
        column = column.child(
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .items_center()
                .justify_center()
                .gap(px(14.))
                .child(
                    div()
                        .text_size(px(FONT_BODY))
                        .text_color(white(0.5))
                        .child(err.clone()),
                )
                .child(comments_pill(
                    "comments-retry-empty",
                    lang,
                    "Retry",
                    cx,
                    |view, cx| view.load_comments(cx),
                )),
        );
    } else {
        column = column.child(
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .items_center()
                .justify_center()
                .gap(px(14.))
                .child(
                    Icon::new(IconName::MessageCircle)
                        .size(px(40.))
                        .text_color(white(0.3)),
                )
                .child(
                    div()
                        .text_size(px(FONT_TITLE))
                        .font_semibold()
                        .text_color(white(0.45))
                        .child(i18n::tr(lang, "No comments yet")),
                ),
        );
    }
    column.into_any_element()
}


/// A pill button in the comments pane: Retry, or Load more.
pub(crate) fn comments_pill(
    id: &'static str,
    lang: Language,
    label: &'static str,
    cx: &mut Context<AppView>,
    act: fn(&mut AppView, &mut Context<AppView>),
) -> AnyElement {
    div()
        .id(id)
        .h(px(30.))
        .px(px(14.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .bg(white(0.14))
        .text_color(white(1.0))
        .text_size(px(FONT_META))
        .font_semibold()
        .cursor_pointer()
        .hover(|button| button.bg(white(0.22)))
        .on_click(cx.listener(move |view, _, _, cx| act(view, cx)))
        .child(i18n::tr(lang, label))

        .into_any_element()
}


/// One comment: who wrote it, what, when, and how many liked it, with a thumb
/// to like it too, as `commentRow` in `ui_comments.go` draws it.
pub(crate) fn comment_row(
    comment: &jiyin_core::Comment,
    theme: &Theme,
    lang: Language,
    now_ms: i64,
    can_like: bool,
    text_width: f32,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let avatar = match comment
        .avatar_url
        .as_deref()
        .filter(|url| !url.is_empty())
    {
        Some(url) => crate::lazy::art(
            format!("comment-{}", comment.id),
            url,
            96,
            crate::lazy::ArtSize::Square(34.),
            |src| img(src).size_full().rounded_full().into_any_element(),
        ),
        None => div()
            .size(px(34.))
            .flex_shrink_0()
            .rounded_full()
            .bg(white(0.1))
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::User)
                    .size(px(16.))
                    .text_color(white(0.45)),
            )
            .into_any_element(),
    };
    let liked_color = lighten(theme.primary, 0.35);
    let fg = if comment.liked {
        liked_color
    } else {
        white(0.42)
    };
    let likes = comment.likes;
    let like: Option<AnyElement> = if !can_like && likes <= 0 {
        None
    } else {
        let id = comment.id.clone();
        let hover = white(0.08);
        Some(
            h_flex()
                .id(SharedString::from(format!("comment-like-{}", comment.id)))
                .gap(px(4.))
                .items_center()
                .px(px(6.))
                .py(px(3.))
                .rounded_full()
                .when(can_like, |button| {
                    button
                        .cursor_pointer()
                        .hover(move |button| button.bg(hover))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.toggle_comment_like(id.clone(), cx);
                        }))
                })
                .when(!can_like, |button| button.opacity(0.6))
                .child(
                    Icon::new(IconName::ThumbsUp)
                        .size(px(13.))
                        .text_color(fg),
                )
                .when(likes > 0, |button| {
                    button.child(
                        div()
                            .text_size(px(FONT_META))
                            .text_color(fg)
                            .child(i18n::count_short(lang, likes)),
                    )
                })
                .into_any_element(),
        )
    };
    h_flex()
        .w_full()
        .min_h(px(comment_height(comment, text_width)))
        .p(px(12.))
        .gap(px(12.))
        .items_start()
        .child(avatar)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(6.))
                .child(
                    h_flex()
                        .w_full()
                        .gap(px(8.))
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(FONT_BODY_SM))
                                .font_semibold()
                                .text_color(white(0.6))
                                .child(comment.author.clone()),
                        )
                        .children(like),
                )
                .child(
                    div()
                        .w_full()
                        .text_size(px(FONT_BODY))
                        .line_height(px(23.))
                        .text_color(white(0.92))
                        .child(comment.text.clone()),
                )
                .when(comment.time > 0, |column| {
                    column.child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .text_color(white(0.38))
                            .child(i18n::ago(lang, comment.time, now_ms)),
                    )
                }),
        )

        .into_any_element()
}
