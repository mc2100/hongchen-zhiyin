//! Skeletons stand in for what is loading: gray blocks in its shape, which it
//! takes the place of without moving anything, as `ui_skeleton.go` draws them.

use crate::{AppView, Route, PAGE_PAD};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

/// The widths of the lines of a skeleton, varying as the lengths of what they
/// stand for do, as percentages, from `boneWidths` in `ui_skeleton.go`.
const BONE_WIDTHS: [f32; 12] = [62., 44., 78., 53., 70., 38., 66., 49., 82., 57., 41., 73.];

fn bone_width(index: usize) -> f32 {
    BONE_WIDTHS[index % BONE_WIDTHS.len()]
}

/// A block of the skeleton, as big as it is laid out.
fn bone(width: f32, height: f32, radius: f32, theme: &Theme) -> AnyElement {
    div()
        .w(px(width.max(0.)))
        .h(px(height.max(0.)))
        .flex_shrink_0()
        .rounded(px(radius))
        .bg(theme.muted)
        .into_any_element()
}

/// What the page shows while it loads, shaped as the page it stands in for.
pub(crate) fn page(view: &AppView, window: &Window, width: f32, theme: &Theme) -> AnyElement {
    let height = f32::from(window.viewport_size().height);
    match &view.route {
        Route::Home => home(width, theme),
        Route::Album(_) | Route::Artist(_) | Route::Playlist(_) | Route::Show(_) => {
            let header = header(width, true, theme);
            tracks(width, height, true, Some(header), width > 820., theme)
        }
        Route::Liked | Route::SavedAlbums | Route::Shows | Route::Stations | Route::Browse(_) => {
            let header = header(width, false, theme);
            tracks(width, height, false, Some(header), width > 820., theme)
        }
        _ => tracks(width, height, false, None, width > 820., theme),
    }
}

/// Home while it loads: the day and the hello, and the cards under them.
fn home(width: f32, theme: &Theme) -> AnyElement {
    let columns = crate::columns(width, 156.);
    let size = f32::from(crate::card_width(width, columns));
    let mut rows: Vec<AnyElement> = Vec::new();
    for row in 0..2 {
        let cards: Vec<AnyElement> = (0..columns)
            .map(|column| {
                let at = row * columns + column;
                v_flex()
                    .w(px(size))
                    .flex_shrink_0()
                    .gap(px(10.))
                    .child(bone(size, size, 10., theme))
                    .child(bone(size * 0.92, 12., 4., theme))
                    .child(bone(size * (bone_width(at) / 100.), 11., 4., theme))
                    .into_any_element()
            })
            .collect();
        rows.push(h_flex().gap(px(20.)).children(cards).into_any_element());
    }
    v_flex()
        .px(px(12.))
        .child(
            v_flex()
                .gap(px(4.))
                .mb(px(18.))
                .child(bone(96., 12., 4., theme))
                .child(bone(260., 30., 8., theme)),
        )
        .child(v_flex().gap(px(28.)).children(rows))
        .into_any_element()
}

/// The header of a playlist or a page of songs while it loads: its cover
/// beside the lines of what it is, or only the lines.
fn header(width: f32, cover: bool, theme: &Theme) -> AnyElement {
    if !cover {
        return v_flex()
            .px(px(12.))
            .gap(px(6.))
            .mb(px(18.))
            .child(bone(84., 12., 4., theme))
            .child(bone((width * 0.4).clamp(180., 420.), 30., 8., theme))
            .into_any_element();
    }
    let inner = (width - 2. * PAGE_PAD - 24.).max(120.);
    let avail = (inner - 212. - 28.).max(120.);
    v_flex()
        .px(px(12.))
        .pb(px(26.))
        .child(
            h_flex()
                .gap(px(28.))
                .items_end()
                .child(bone(212., 212., 14., theme))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(8.))
                        .child(bone(36., 12., 4., theme))
                        .child(bone(avail * 0.48, 30., 8., theme))
                        .child(bone(180., 13., 4., theme))
                        .child(
                            v_flex()
                                .mt(px(2.))
                                .gap(px(7.))
                                .child(bone(avail * 0.78, 12., 4., theme))
                                .child(bone(avail * 0.52, 12., 4., theme)),
                        )
                        .child(
                            h_flex()
                                .gap(px(10.))
                                .mt(px(10.))
                                .child(bone(92., 36., 18., theme))
                                .child(bone(120., 36., 18., theme)),
                        ),
                ),
        )
        .into_any_element()
}

/// Rows of songs while they load: blocks in the shape of a row, under the
/// header when there is one.
fn tracks(
    width: f32,
    height: f32,
    covers: bool,
    header: Option<AnyElement>,
    wide: bool,
    theme: &Theme,
) -> AnyElement {
    let inner = (width - 2. * PAGE_PAD - 24.).max(160.);
    let reserved = 26. + 14. + if covers { 38. + 14. } else { 0. } + 14. + 32. + 14. + 44.;
    let room = (inner - reserved - 42.).max(120.);
    let title_col = room * 3. / 5.;
    let album_col = room * 2. / 5.;
    let count = ((height / 54.).max(8.)) as usize;
    let mut rows: Vec<AnyElement> = Vec::new();
    if let Some(header) = header {
        rows.push(header);
    }
    for index in 0..count {
        let mut row = h_flex()
            .h(px(54.))
            .flex_shrink_0()
            .px(px(12.))
            .gap(px(14.))
            .items_center()
            .child(
                div()
                    .w(px(26.))
                    .flex_shrink_0()
                    .flex()
                    .justify_center()
                    .child(bone(12., 13., 4., theme)),
            );
        if covers {
            row = row.child(bone(38., 38., 6., theme));
        }
        row = row.child(
            v_flex()
                .w(px(title_col))
                .flex_shrink_0()
                .gap(px(4.))
                .child(bone(
                    title_col * (bone_width(index) / 100. * 0.8).clamp(0.2, 0.8),
                    13.,
                    4.,
                    theme,
                ))
                .child(bone(
                    title_col * (bone_width(index + 5) / 100. * 0.55).clamp(0.12, 0.55),
                    11.,
                    4.,
                    theme,
                )),
        );
        if wide {
            row = row.child(
                div()
                    .w(px(album_col))
                    .flex_shrink_0()
                    .child(bone(
                        album_col * (bone_width(index + 3) / 100. * 0.8).clamp(0.2, 0.8),
                        11.,
                        4.,
                        theme,
                    )),
            );
        }
        row = row
            .child(div().w(px(32.)).flex_shrink_0())
            .child(
                div().w(px(44.)).flex_shrink_0().flex().justify_end().child(
                    bone(30., 11., 4., theme),
                ),
            );
        rows.push(row.into_any_element());
    }
    v_flex().children(rows).into_any_element()
}

/// A bone on the dark Now Playing view, in a band of white as `npShimmer` in
/// `ui_now_playing.go` draws.
fn np_bone(width: f32, height: f32, radius: f32) -> AnyElement {
    div()
        .w(px(width.max(0.)))
        .h(px(height.max(0.)))
        .flex_shrink_0()
        .rounded(px(radius))
        .bg(Hsla::from(Rgba {
            r: 1.,
            g: 1.,
            b: 1.,
            a: 0.1,
        }))
        .into_any_element()
}

/// A bone on the dark Now Playing view, as wide as a part of its room.
fn np_bone_part(factor: f32, height: f32, radius: f32) -> AnyElement {
    div()
        .w(relative(factor.clamp(0., 1.)))
        .h(px(height.max(0.)))
        .flex_shrink_0()
        .rounded(px(radius))
        .bg(Hsla::from(Rgba {
            r: 1.,
            g: 1.,
            b: 1.,
            a: 0.1,
        }))
        .into_any_element()
}

/// `count` of a comment's rows while the comments load, as `commentSkeleton`
/// in `ui_skeleton.go` builds them: the avatar, the name, a line or two of
/// what was said, and the time under it.
pub(crate) fn comments(count: usize) -> Vec<AnyElement> {
    (0..count)
        .map(|index| {
            let mut lines = v_flex()
                .w_full()
                .gap(px(4.))
                .child(np_bone_part(0.94, 22., 4.));
            if index % 3 != 2 {
                lines = lines.child(np_bone_part(bone_width(index + 2) / 100., 22., 4.));
            }
            h_flex()
                .p(px(12.))
                .gap(px(12.))
                .items_start()
                .child(np_bone(34., 34., 17.))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(6.))
                        .child(np_bone(60. + bone_width(index) * 1.3, 16., 4.))
                        .child(lines)
                        .child(np_bone(96., 14., 4.)),
                )
                .into_any_element()
        })
        .collect()
}

/// The lines of the lyrics pane while the lyrics load, as `lyricsSkeleton` in
/// `ui_skeleton.go` builds them: seven lines of the size the lyrics are.
pub(crate) fn lyrics() -> AnyElement {
    v_flex()
        .gap(px(6.))
        .pr(px(8.))
        .children((0..7).map(|index| {
            div()
                .p(px(10.))
                .px(px(12.))
                .child(np_bone_part(bone_width(index + 1) * 0.9 / 100., 23., 5.))
        }))
        .into_any_element()
}

/// The stage's words while the lyrics load, as `stageSkeleton` in
/// `ui_skeleton.go` builds them: a few blocks in a wrapped row, each a
/// different length, of the size of the words.
pub(crate) fn stage_skeleton(font: f32, width: f32) -> AnyElement {
    h_flex()
        .w_full()
        .flex_wrap()
        .justify_center()
        .items_center()
        .gap(px(font * 0.35))
        .px(px(width * 0.1))
        .children(
            [2.2, 1.3, 3.1, 1.8]
                .map(|length| np_bone(font * length, font * 0.85, font * 0.22)),
        )
        .into_any_element()
}
