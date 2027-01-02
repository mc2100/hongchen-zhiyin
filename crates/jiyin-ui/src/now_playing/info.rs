//! Track info, badges and transport controls for Now Playing (split out of `now_playing.rs`).

use super::*;


/// The seek bar alone, as MyGo draws it on Now Playing: no clock beside it,
/// the times under it.
pub(crate) fn scrubber(
    view: &AppView,
    snapshot: &Snapshot,
    height: f32,
    accent: Hsla,
    smoke: bool,
    cx: &mut Context<AppView>,
) -> AnyElement {
    // The played part brightens towards the playhead's color.
    let fill = Hsla {
        a: 0.9,
        ..accent
    };
    player_bar::scrubber_on_dark(
        view,
        snapshot,
        height,
        white(0.18),
        fill,
        player_bar::smoking(smoke, snapshot),
        cx,
    )
    .into_any_element()
}


/// The transport: what plays before and after, and how it repeats.
pub(crate) fn controls(snapshot: &Snapshot, player: &Player, accent: Hsla, size: f32) -> AnyElement {
    let repeat_icon = match snapshot.repeat {
        Repeat::Off => IconName::RepeatOff,
        Repeat::All => IconName::Repeat,
        Repeat::One => IconName::Repeat1,
    };
    let shuffle_player = player.clone();
    let repeat_player = player.clone();
    let play_player = player.clone();
    let prev_player = player.clone();
    let next_player = player.clone();
    let gap = size * 0.5;
    let small = size * 0.62;
    let big = size * 0.85;
    let play_icon = size * 1.25;
    let hover = Hsla::from(Rgba {
        r: 0.5,
        g: 0.5,
        b: 0.5,
        a: 0.14,
    });
    h_flex()
        .w_full()
        .justify_center()
        .gap(px(gap))
        .items_center()
        .child(
            div()
                .id("np-shuffle")
                .flex()
                .items_center()
                .justify_center()
                .size(px(small + 16.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(IconName::Shuffle)
                        .size(px(small))
                        .text_color(if snapshot.shuffle { accent } else { white(0.45) }),
                )
                .on_click(move |_, _, _| shuffle_player.toggle_shuffle()),
        )
        .child(
            div()
                .id("np-prev")
                .flex()
                .items_center()
                .justify_center()
                .size(px(big + 16.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(IconName::SkipBack)
                        .size(px(big))
                        .text_color(white(1.0)),
                )
                .on_click(move |_, _, _| prev_player.prev()),
        )
        .child(
            div()
                .id("np-toggle")
                .flex()
                .items_center()
                .justify_center()
                .size(px(play_icon + 16.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(if snapshot.playing {
                        IconName::Pause
                    } else {
                        IconName::Play
                    })
                    .size(px(play_icon))
                    .text_color(white(1.0)),
                )
                .on_click(move |_, _, _| play_player.toggle_play()),
        )
        .child(
            div()
                .id("np-next")
                .flex()
                .items_center()
                .justify_center()
                .size(px(big + 16.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(IconName::SkipForward)
                        .size(px(big))
                        .text_color(white(1.0)),
                )
                .on_click(move |_, _, _| next_player.next()),
        )
        .child(
            div()
                .id("np-repeat")
                .flex()
                .items_center()
                .justify_center()
                .size(px(small + 16.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(repeat_icon)
                        .size(px(small))
                        .text_color(if snapshot.repeat != Repeat::Off {
                            accent
                        } else {
                            white(0.45)
                        }),
                )
                .on_click(move |_, _, _| repeat_player.cycle_repeat()),
        )

        .into_any_element()
}


/// The volume, centered under the transport: the speaker, which mutes, and a
/// slim slider.
pub(crate) fn volume_row(snapshot: &Snapshot, view: &mut AppView, cx: &mut Context<AppView>) -> AnyElement {
    let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
    let down_bounds = bounds.clone();
    let move_bounds = bounds.clone();
    let paint_bounds = bounds;
    let level = snapshot.volume;
    let mute_icon = if level <= 0.0 {
        IconName::VolumeOff
    } else {
        IconName::Volume2
    };
    let mute_label = crate::i18n::tr(view.lang, "Mute");
    let volume_label = crate::i18n::tr(view.lang, "Volume");
    h_flex()
        .w_full()
        .justify_center()
        .gap(px(4.))
        .items_center()
        .child(
            div()
                .id("np-mute")
                .flex()
                .items_center()
                .justify_center()
                .size(px(16.))
                .cursor_pointer()
                .aria_label(mute_label)
                .child(
                    Icon::new(mute_icon)
                        .size(px(16.))
                        .text_color(white(0.7)),
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    let current = view.player.snapshot().volume;
                    let next = if current > 0.0 {
                        view.muted_from = current;
                        0.0
                    } else {
                        view.muted_from.max(0.5)
                    };
                    view.set_volume(next, cx);
                })),
        )
        .child(
            div()
                .id("np-volume")
                .relative()
                .w(px(180.))
                .h(px(16.))
                .flex()
                .items_center()
                .cursor_pointer()
                .aria_label(volume_label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                        if let Some(area) = down_bounds.get() {
                            view.set_volume(ratio_at(event.position, area), cx);
                        }
                    }),
                )
                .on_mouse_move(cx.listener(move |view, event: &MouseMoveEvent, _, cx| {
                    if event.dragging() {
                        if let Some(area) = move_bounds.get() {
                            view.set_volume(ratio_at(event.position, area), cx);
                        }
                    }
                }))
                .child(
                    div()
                        .w_full()
                        .h(px(4.))
                        .rounded_full()
                        .bg(white(0.18))
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .bg(white(0.7))
                                .w(relative(level)),
                        ),
                )
                .child(
                    canvas(
                        move |area, _, _| paint_bounds.set(Some(area)),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full(),
                ),
        )

        .into_any_element()
}


/// Whether a stream is lossless, as `isLossless` in `ui_nowplaying.go` asks:
/// what its source says it is, or a format that has no loss to speak of.
pub(crate) fn is_lossless(stream: Option<&jiyin_core::Stream>) -> bool {
    stream.is_some_and(|stream| {
        stream.quality.as_deref() == Some("lossless")
            || stream.kind == "flac"
            || stream.kind == "wav"
    })
}


/// Marks a lossless stream, as it plays, as `qualityBadge` in
/// `ui_nowplaying.go` draws it.
pub(crate) fn quality_badge(lang: Language) -> AnyElement {
    let gold = Hsla::from(Rgba {
        r: 0xf5 as f32 / 255.0,
        g: 0xd5 as f32 / 255.0,
        b: 0x8a as f32 / 255.0,
        a: 1.0,
    });
    div()
        .px(px(6.))
        .py(px(1.))
        .rounded(px(RADIUS_1))
        .border_1()
        .border_color(gold.opacity(0.55))
        .text_size(px(FONT_CAPTION))
        .font_weight(FontWeight::EXTRA_BOLD)
        .text_color(gold)
        .child(i18n::tr(lang, "Lossless"))

        .into_any_element()
}


/// The chip over what plays while the radio is on: the station's name, which
/// a click leaves, as `radioChip` in `ui_nowplaying.go` draws it.
pub(crate) fn radio_chip(snapshot: &Snapshot, lang: Language, cx: &mut Context<AppView>) -> AnyElement {
    let label = crate::radio_parts(&snapshot.radio)
        .map(|(_, _, label)| label.to_string())
        .unwrap_or_default();
    let leave = i18n::leave_radio(lang, &label);
    v_flex()
        .w_full()
        .items_start()
        .child(
            h_flex()
                .id("radio-chip")
                .aria_label(leave)
                .mb(px(2.))
                .px(px(8.))
                .py(px(3.))
                .gap(px(5.))
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .text_color(white(0.65))
                .hover(|chip| chip.bg(white(0.12)).text_color(white(0.9)))
                .on_click(cx.listener(|view, _, _, cx| view.exit_radio(cx)))
                .child(Icon::new(IconName::Radio).size(px(12.)))
                .child(
                    div()
                        .text_size(px(FONT_META))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(label),
                )
                .child(Icon::new(IconName::X).size(px(11.))),
        )

        .into_any_element()
}
