//! Colours: a dark theme after Zed's One Dark, since a guest's screen is the brightest
//! thing in the window. Surfaces step from the title and status bars (lightest) through
//! panels and tab bars to the content (darkest), as in Zed.

use gpui::{Hsla, Pixels, px, rgb, rgba};

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// The title bar and the status bar.
pub fn chrome() -> Hsla {
    c(0x3b414d)
}
/// Docks, tab bars and other panels.
pub fn panel() -> Hsla {
    c(0x2f343e)
}
/// The content of the active tab.
pub fn editor() -> Hsla {
    c(0x282c33)
}
/// Popovers, the command palette, notifications.
pub fn elevated() -> Hsla {
    c(0x2f343e)
}
pub fn border() -> Hsla {
    c(0x464b57)
}
/// Borders between parts of one surface.
pub fn border_variant() -> Hsla {
    c(0x363c46)
}
pub fn border_focused() -> Hsla {
    c(0x47679e)
}
/// A control's resting background.
pub fn element() -> Hsla {
    c(0x2e343e)
}
pub fn element_hover() -> Hsla {
    c(0x363c46)
}
pub fn element_selected() -> Hsla {
    c(0x454a56)
}
pub fn text() -> Hsla {
    c(0xdce0e5)
}
pub fn text_muted() -> Hsla {
    c(0xa9afbc)
}
pub fn text_placeholder() -> Hsla {
    c(0x878a98)
}
pub fn accent() -> Hsla {
    c(0x74ade8)
}
/// Text on an accent background.
pub fn on_accent() -> Hsla {
    c(0x1b1f26)
}
pub fn selection() -> Hsla {
    rgba(0x74ade83d).into()
}
pub fn success() -> Hsla {
    c(0xa1c181)
}
pub fn warning() -> Hsla {
    c(0xdec184)
}
pub fn error() -> Hsla {
    c(0xd07277)
}
pub fn info() -> Hsla {
    c(0x74ade8)
}

/// The interface's text size: Zed's UI is set in 13–14 px type, smaller than most
/// desktop applications, so more fits without scrolling.
pub fn ui_text() -> Pixels {
    px(13.)
}
pub fn ui_text_small() -> Pixels {
    px(12.)
}
pub fn ui_text_xsmall() -> Pixels {
    px(11.)
}
