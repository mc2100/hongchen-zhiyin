//! Skeletons stand in for what is loading: gray blocks in its shape, which it
//! takes the place of without moving anything, and over them a lighter band
//! sweeping across all the blocks of a view in step, as `ui_skeleton.go`
//! draws them.

use crate::{AppView, Route, PAGE_PAD};
use gpui_kit::component::*;
use gpui_kit::*;
use std::time::Duration;

/// The widths of the lines of a skeleton, varying as the lengths of what they
/// stand for do, as percentages, from `boneWidths` in `ui_skeleton.go`.
const BONE_WIDTHS: [f32; 12] = [62., 44., 78., 53., 70., 38., 66., 49., 82., 57., 41., 73.];

/// How long one sweep of the band takes, and how much of it crosses before
/// resting, from `shimmerPeriod` and `shimmerSweep` in `ui_skeleton.go`, and
/// how wide the band is, from `shimmerBand`.
const SHIMMER_PERIOD: Duration = Duration::from_millis(1600);
const SHIMMER_PERIOD_MS: f32 = 1600.;
const SHIMMER_SWEEP_MS: f32 = 1100.;
const SHIMMER_BAND: f32 = 260.;

fn bone_width(index: usize) -> f32 {
    BONE_WIDTHS[index % BONE_WIDTHS.len()]
}

/// How the blocks of a skeleton look: what they rest in, what the sweeping
/// band is at its middle and what it fades to at its edges, and whether the
/// band sweeps at all, as `shimmer` in `ui_skeleton.go` carries them.
#[derive(Clone, Copy)]
struct Shimmer {
    base: Hsla,
    sheen: Hsla,
    clear: Hsla,
    motion: bool,
}

fn translucent(r: f32, g: f32, b: f32, a: f32) -> Hsla {
    Hsla::from(Rgba { r, g, b, a })
}

/// `fg` laid over `bg`, as a solid color, for the opaque triangles the page
/// skeletons are drawn in.
fn over(bg: Hsla, fg: Hsla) -> Hsla {
    let under = bg.to_rgb();
    let paint = fg.to_rgb();
    let a = fg.a;
    Hsla::from(Rgba {
        r: under.r * (1. - a) + paint.r * a,
        g: under.g * (1. - a) + paint.g * a,
        b: under.b * (1. - a) + paint.b * a,
        a: 1.,
    })
}

impl Shimmer {
    /// The shimmer of the pages, on their background, from `pageShimmerBase`
    /// and `pageShimmerSheen` in `ui_skeleton.go`.
    fn page(theme: &Theme, motion: bool) -> Self {
        let (base, sheen) = if theme.is_dark() {
            (translucent(1., 1., 1., 0.07), translucent(1., 1., 1., 0.13))
        } else {
            (
                translucent(0., 0., 0., 0.06),
                translucent(0., 0., 0., 0.022),
            )
        };
        let base = over(theme.background, base);
        let sheen = over(theme.background, sheen);
        Self {
            base,
            sheen,
            clear: base,
            motion,
        }
    }

    /// The shimmer over Now Playing's dark backdrop, from `npShimmer` in
    /// `ui_skeleton.go`: blocks in a tenth of white, with a band that adds
    /// another tenth at its middle.
    fn np(motion: bool) -> Self {
        Self {
            base: translucent(1., 1., 1., 0.1),
            sheen: translucent(1., 1., 1., 0.1 / 0.9),
            clear: translucent(1., 1., 1., 0.),
            motion,
        }
    }
}

/// Where the band's left edge is at `phase` (from 0 to 1 through the
/// period), in pixels from the block's left edge, or none while it rests.
fn band_left(phase: f32, width: f32) -> Option<f32> {
    if width <= 0. {
        return None;
    }
    let at = phase.clamp(0., 1.) * SHIMMER_PERIOD_MS;
    if at >= SHIMMER_SWEEP_MS {
        return None;
    }
    let t = at / SHIMMER_SWEEP_MS;
    Some(-SHIMMER_BAND + t * (width + SHIMMER_BAND))
}

/// A block resting in its gray, with the band laid over it and swept across
/// it from left to right over the sweep, resting outside after, as `paint`
/// in `ui_skeleton.go` fills it.
fn with_band(block: Div, width: f32, shimmer: Shimmer, id: &'static str) -> AnyElement {
    let outer = block.relative().overflow_hidden().bg(shimmer.base);
    if !shimmer.motion || width <= 0. {
        return outer.into_any_element();
    }
    let (clear, sheen) = (shimmer.clear, shimmer.sheen);
    let band = div()
        .absolute()
        .top(px(0.))
        .h_full()
        .w(px(SHIMMER_BAND))
        .flex()
        .flex_row()
        .child(
            div()
                .w(px(SHIMMER_BAND / 2.))
                .h_full()
                .bg(linear_gradient(
                    90.,
                    linear_color_stop(clear, 0.),
                    linear_color_stop(sheen, 1.),
                )),
        )
        .child(
            div()
                .w(px(SHIMMER_BAND / 2.))
                .h_full()
                .bg(linear_gradient(
                    90.,
                    linear_color_stop(sheen, 0.),
                    linear_color_stop(clear, 1.),
                )),
        )
        .with_animation(
            id,
            Animation::new(SHIMMER_PERIOD).repeat_synced(),
            move |this, phase| match band_left(phase, width) {
                Some(left) => this.left(px(left)),
                None => this.left(px(width + SHIMMER_BAND)),
            },
        );
    outer.child(band).into_any_element()
}

/// A block of the skeleton, as big as it is laid out, its band sweeping
/// across it as `paint` in `ui_skeleton.go` fills it.
fn bone(width: f32, height: f32, radius: f32, shimmer: Shimmer) -> AnyElement {
    let block = div()
        .w(px(width.max(0.)))
        .h(px(height.max(0.)))
        .flex_shrink_0()
        .rounded(px(radius));
    with_band(block, width, shimmer, "skeleton-shimmer")
}

/// What the page shows while it loads, shaped as the page it stands in for.
pub(crate) fn page(
    view: &AppView,
    window: &Window,
    width: f32,
    theme: &Theme,
    motion: bool,
) -> AnyElement {
    let height = f32::from(window.viewport_size().height);
    let shimmer = Shimmer::page(theme, motion);
    match &view.route {
        Route::Home => home(width, shimmer),
        Route::Album(_) | Route::Artist(_) | Route::Playlist(_) | Route::Show(_) => {
            let header = header(width, true, shimmer);
            tracks(width, height, true, Some(header), width > 820., shimmer)
        }
        Route::Liked | Route::SavedAlbums | Route::Shows | Route::Stations | Route::Browse(_) => {
            let header = header(width, false, shimmer);
            tracks(width, height, false, Some(header), width > 820., shimmer)
        }
        _ => tracks(width, height, false, None, width > 820., shimmer),
    }
}

/// Home while it loads: the day and the hello, and the cards under them.
fn home(width: f32, shimmer: Shimmer) -> AnyElement {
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
                    .child(bone(size, size, 10., shimmer))
                    .child(bone(size * 0.92, 12., 4., shimmer))
                    .child(bone(size * (bone_width(at) / 100.), 11., 4., shimmer))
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
                .child(bone(96., 12., 4., shimmer))
                .child(bone(260., 30., 8., shimmer)),
        )
        .child(v_flex().gap(px(28.)).children(rows))
        .into_any_element()
}

/// The header of a playlist or a page of songs while it loads: its cover
/// beside the lines of what it is, or only the lines.
fn header(width: f32, cover: bool, shimmer: Shimmer) -> AnyElement {
    if !cover {
        return v_flex()
            .px(px(12.))
            .gap(px(6.))
            .mb(px(18.))
            .child(bone(84., 12., 4., shimmer))
            .child(bone((width * 0.4).clamp(180., 420.), 30., 8., shimmer))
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
                .child(bone(212., 212., 14., shimmer))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(8.))
                        .child(bone(36., 12., 4., shimmer))
                        .child(bone(avail * 0.48, 30., 8., shimmer))
                        .child(bone(180., 13., 4., shimmer))
                        .child(
                            v_flex()
                                .mt(px(2.))
                                .gap(px(7.))
                                .child(bone(avail * 0.78, 12., 4., shimmer))
                                .child(bone(avail * 0.52, 12., 4., shimmer)),
                        )
                        .child(
                            h_flex()
                                .gap(px(10.))
                                .mt(px(10.))
                                .child(bone(92., 36., 18., shimmer))
                                .child(bone(120., 36., 18., shimmer)),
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
    shimmer: Shimmer,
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
                    .child(bone(12., 13., 4., shimmer)),
            );
        if covers {
            row = row.child(bone(38., 38., 6., shimmer));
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
                    shimmer,
                ))
                .child(bone(
                    title_col * (bone_width(index + 5) / 100. * 0.55).clamp(0.12, 0.55),
                    11.,
                    4.,
                    shimmer,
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
                        shimmer,
                    )),
            );
        }
        row = row
            .child(div().w(px(32.)).flex_shrink_0())
            .child(
                div().w(px(44.)).flex_shrink_0().flex().justify_end().child(
                    bone(30., 11., 4., shimmer),
                ),
            );
        rows.push(row.into_any_element());
    }
    v_flex().children(rows).into_any_element()
}

/// A bone on the dark Now Playing view, in a band of white as `npShimmer` in
/// `ui_skeleton.go` draws.
fn np_bone(width: f32, height: f32, radius: f32, shimmer: Shimmer) -> AnyElement {
    let block = div()
        .w(px(width.max(0.)))
        .h(px(height.max(0.)))
        .flex_shrink_0()
        .rounded(px(radius));
    with_band(block, width, shimmer, "np-shimmer")
}

/// A bone on the dark Now Playing view, as wide as a part of its room.
fn np_bone_part(factor: f32, height: f32, radius: f32, shimmer: Shimmer) -> AnyElement {
    let block = div()
        .w(relative(factor.clamp(0., 1.)))
        .h(px(height.max(0.)))
        .flex_shrink_0()
        .rounded(px(radius));
    // The room the part takes its width from, about a pane's, for the band to
    // cross it as it does the blocks of a page.
    let width = (360. * factor.clamp(0.05, 1.)).max(1.);
    with_band(block, width, shimmer, "np-shimmer-part")
}

/// `count` of a comment's rows while the comments load, as `commentSkeleton`
/// in `ui_skeleton.go` builds them: the avatar, the name, a line or two of
/// what was said, and the time under it.
pub(crate) fn comments(count: usize, motion: bool) -> Vec<AnyElement> {
    let shimmer = Shimmer::np(motion);
    (0..count)
        .map(|index| {
            let mut lines = v_flex()
                .w_full()
                .gap(px(4.))
                .child(np_bone_part(0.94, 22., 4., shimmer));
            if index % 3 != 2 {
                lines = lines.child(np_bone_part(
                    bone_width(index + 2) / 100.,
                    22.,
                    4.,
                    shimmer,
                ));
            }
            h_flex()
                .p(px(12.))
                .gap(px(12.))
                .items_start()
                .child(np_bone(34., 34., 17., shimmer))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(6.))
                        .child(np_bone(60. + bone_width(index) * 1.3, 16., 4., shimmer))
                        .child(lines)
                        .child(np_bone(96., 14., 4., shimmer)),
                )
                .into_any_element()
        })
        .collect()
}

/// The lines of the lyrics pane while the lyrics load, as `lyricsSkeleton` in
/// `ui_skeleton.go` builds them: seven lines of the size the lyrics are.
pub(crate) fn lyrics(motion: bool) -> AnyElement {
    let shimmer = Shimmer::np(motion);
    v_flex()
        .gap(px(6.))
        .pr(px(8.))
        .children((0..7).map(|index| {
            div()
                .p(px(10.))
                .px(px(12.))
                .child(np_bone_part(
                    bone_width(index + 1) * 0.9 / 100.,
                    23.,
                    5.,
                    shimmer,
                ))
        }))
        .into_any_element()
}

/// The stage's words while the lyrics load, as `stageSkeleton` in
/// `ui_skeleton.go` builds them: a few blocks in a wrapped row, each a
/// different length, of the size of the words.
pub(crate) fn stage_skeleton(font: f32, width: f32, motion: bool) -> AnyElement {
    let shimmer = Shimmer::np(motion);
    h_flex()
        .w_full()
        .flex_wrap()
        .justify_center()
        .items_center()
        .gap(px(font * 0.35))
        .px(px(width * 0.1))
        .children(
            [2.2, 1.3, 3.1, 1.8]
                .map(|length| np_bone(font * length, font * 0.85, font * 0.22, shimmer)),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{band_left, SHIMMER_BAND, SHIMMER_PERIOD_MS, SHIMMER_SWEEP_MS};

    #[test]
    fn the_band_rests_once_its_sweep_is_over() {
        assert!(band_left(0., 400.).is_some());
        assert!(band_left(SHIMMER_SWEEP_MS / SHIMMER_PERIOD_MS - 0.001, 400.).is_some());
        assert!(band_left(SHIMMER_SWEEP_MS / SHIMMER_PERIOD_MS, 400.).is_none());
        assert!(band_left(0.8, 400.).is_none());
        assert!(band_left(0.5, 0.).is_none());
    }

    #[test]
    fn the_band_crosses_a_block_from_left_to_right_and_rests_past_it() {
        // At the start it is still left of the block.
        assert_eq!(band_left(0., 400.), Some(-SHIMMER_BAND));
        // Halfway through the sweep its middle is at the block's middle.
        let left = band_left(0.5 * SHIMMER_SWEEP_MS / SHIMMER_PERIOD_MS, 400.).unwrap();
        assert!((left + SHIMMER_BAND / 2. - 200.).abs() < 1e-4, "left {left}");
        // At the end it has gone past the right.
        let left = band_left((SHIMMER_SWEEP_MS - 0.01) / SHIMMER_PERIOD_MS, 400.).unwrap();
        assert!((left - 400.).abs() < 1.);
    }
}
