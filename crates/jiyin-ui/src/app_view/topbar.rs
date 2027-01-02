use super::*;

/// The strip over a page: back and forward once there is anywhere to go, the
/// window's buttons at the end, and the room between them to move the window
/// by. It is the title bar, drawn as part of the page, as `pageTop` in
/// `ui_main.go` draws it.
pub(crate) fn page_top(view: &AppView, window: &mut Window, cx: &mut Context<AppView>) -> AnyElement {
    let theme = cx.theme().clone();
    let back = view.can_go_back();
    let forward = view.can_go_forward();
    h_flex()
        .id("page-top")
        .absolute()
        .top_0()
        .left(px(20.))
        .right_0()
        .h(px(TOP_BAR_HEIGHT))
        .items_center()
        // The page is padded below this strip, so at rest its own background
        // shows here; the fill is what hides content that scrolls under it.
        .bg(theme.background)
        .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
            view.set_top_hovered(*hovered, cx);
        }))
        // The back button stays when only a page forward is left, dimmed to
        // 35%, as `pageTop` keeps it.
        .when(back || forward, |row| {
            row.child(top_nav_button("back", IconName::ArrowLeft, !back, true, cx))
        })
        .when(forward, |row| {
            row.child(top_nav_button("forward", IconName::ArrowRight, false, false, cx))
        })
        .child(
            div()
                .flex_1()
                .h_full()
                .window_control_area(WindowControlArea::Drag),
        )
        .children(window_controls(window, &theme, cx))
        .into_any_element()
}


/// A round button in the strip over a page: an 18px icon in the muted ink on
/// a 34px circle that greys under the pointer, as `iconButton` in `ui_kit.go`
/// draws it. A back button with nowhere to go stays, dimmed to 35%.
pub(crate) fn top_nav_button(
    id: &'static str,
    icon: IconName,
    dimmed: bool,
    is_back: bool,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let theme = cx.theme().clone();
    let hover = theme.secondary_active;
    let ink = theme.muted_foreground;
    let button = div()
        .id(id)
        .size(px(34.))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .hover(move |button| button.bg(hover))
        .on_click(cx.listener(move |view, _, _, cx| {
            if is_back {
                view.back(cx);
            } else {
                view.go_forward(cx);
            }
        }))
        .child(Icon::new(icon).size(px(18.)).text_color(ink))
        .when(dimmed, |button| button.opacity(0.35).cursor_default())
        .into_any_element();
    button
}

/// The window's buttons, at the end of the strip: where the desktop puts
/// them, they are the desktop's own controls, hit-tested before the strip
/// under them, so a press closes, minimizes or maximizes as it would on a
/// title bar. Closing still hides the window to the tray.
pub(crate) fn window_controls(
    window: &mut Window,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> Vec<AnyElement> {    let maximized = window.is_maximized();
    [
        (WindowControlArea::Min, IconName::WindowMinimize, "window-min"),
        (
            WindowControlArea::Max,
            if maximized {
                IconName::WindowRestore
            } else {
                IconName::WindowMaximize
            },
            "window-max",
        ),
        (WindowControlArea::Close, IconName::WindowClose, "window-close"),
    ]
    .into_iter()
    .map(|(area, icon, id)| {
        let hover = theme.muted;
        let foreground = theme.muted_foreground;
        div()
            .id(id)
            .h_full()
            .w(px(46.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |this| this.bg(hover))
            .window_control_area(area)
            // Off Windows the platform has no window controls of its own to
            // hit-test, so the buttons act themselves.
            .when(!cfg!(windows), |this| {
                this.on_click(cx.listener(move |_, _, window, _| match area {
                    WindowControlArea::Min => window.minimize_window(),
                    WindowControlArea::Max => window.zoom_window(),
                    WindowControlArea::Close => window.remove_window(),
                    WindowControlArea::Drag => {}
                }))
            })
            .child(Icon::new(icon).size(px(12.)).text_color(foreground))
            .into_any_element()
    })
    .collect()
}
