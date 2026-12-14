//! The window's frame when VirtualCUBE draws it (client-side decorations): edges to resize
//! by, and the minimise, maximise and close buttons.

use crate::ui::{Button, IconName, theme};
use gpui::{AnyElement, CursorStyle, Decorations, MouseButton, ResizeEdge, Window, div, prelude::*, px};

/// How far into the window an edge can be grabbed.
const GRAB: f32 = 5.0;

/// Whether the window is decorated by VirtualCUBE.
pub fn client_decorated(window: &Window) -> bool {
    matches!(window.window_decorations(), Decorations::Client { .. })
}

/// Thin areas along the edges and corners that resize the window, on the sides that are not
/// against a screen edge (a tiled or maximised window).
pub fn resize_handles(window: &Window) -> Vec<AnyElement> {
    let Decorations::Client { tiling } = window.window_decorations() else { return Vec::new() };
    if window.is_maximized() || window.is_fullscreen() {
        return Vec::new();
    }
    let g = px(GRAB);
    let c = px(GRAB * 3.0);
    let edge = |id: &'static str, edge: ResizeEdge, cursor: CursorStyle| {
        div().id(id).absolute().cursor(cursor).occlude().on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            window.start_window_resize(edge);
        })
    };
    let mut out = Vec::new();
    if !tiling.top {
        out.push(edge("resize-t", ResizeEdge::Top, CursorStyle::ResizeUpDown).top_0().left(c).right(c).h(g).into_any_element());
    }
    if !tiling.bottom {
        out.push(edge("resize-b", ResizeEdge::Bottom, CursorStyle::ResizeUpDown).bottom_0().left(c).right(c).h(g).into_any_element());
    }
    if !tiling.left {
        out.push(edge("resize-l", ResizeEdge::Left, CursorStyle::ResizeLeftRight).left_0().top(c).bottom(c).w(g).into_any_element());
    }
    if !tiling.right {
        out.push(edge("resize-r", ResizeEdge::Right, CursorStyle::ResizeLeftRight).right_0().top(c).bottom(c).w(g).into_any_element());
    }
    if !tiling.top && !tiling.left {
        out.push(edge("resize-tl", ResizeEdge::TopLeft, CursorStyle::ResizeUpLeftDownRight).top_0().left_0().size(c).into_any_element());
    }
    if !tiling.top && !tiling.right {
        out.push(edge("resize-tr", ResizeEdge::TopRight, CursorStyle::ResizeUpRightDownLeft).top_0().right_0().size(c).into_any_element());
    }
    if !tiling.bottom && !tiling.left {
        out.push(edge("resize-bl", ResizeEdge::BottomLeft, CursorStyle::ResizeUpRightDownLeft).bottom_0().left_0().size(c).into_any_element());
    }
    if !tiling.bottom && !tiling.right {
        out.push(edge("resize-br", ResizeEdge::BottomRight, CursorStyle::ResizeUpLeftDownRight).bottom_0().right_0().size(c).into_any_element());
    }
    out
}

/// Minimise, maximise (or restore) and close, at the right of the title bar. Closing goes
/// through `on_close`, which may refuse (machines are running).
pub fn window_controls(window: &Window, on_close: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static) -> impl IntoElement {
    let controls = window.window_controls();
    let maximized = window.is_maximized();
    div()
        .flex()
        .items_center()
        .gap_1()
        .pl_2()
        .when(controls.minimize, |d| d.child(Button::icon_only("win-min", IconName::Minimize).compact().on_click(|_, window, _| window.minimize_window())))
        .when(controls.maximize, |d| {
            d.child(
                Button::icon_only("win-max", if maximized { IconName::Restore } else { IconName::Maximize })
                    .compact()
                    .on_click(|_, window, _| window.zoom_window()),
            )
        })
        .child(
            div()
                .id("win-close")
                .size(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|s| s.bg(theme::error().opacity(0.85)))
                .on_click(on_close)
                .child(crate::ui::icon(IconName::Close, theme::text_muted())),
        )
}
