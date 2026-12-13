//! Colours: a dark theme, since a VM's screen is the brightest thing in the window.

use gpui::{Hsla, rgb, rgba};

pub fn bg() -> Hsla {
    rgb(0x15171c).into()
}
pub fn sidebar() -> Hsla {
    rgb(0x1b1e24).into()
}
pub fn panel() -> Hsla {
    rgb(0x22262e).into()
}
pub fn field() -> Hsla {
    rgb(0x2a2f38).into()
}
pub fn hover() -> Hsla {
    rgb(0x303643).into()
}
pub fn border() -> Hsla {
    rgb(0x353b47).into()
}
pub fn text() -> Hsla {
    rgb(0xe6e9ef).into()
}
pub fn text_muted() -> Hsla {
    rgb(0x8b93a3).into()
}
pub fn accent() -> Hsla {
    rgb(0x5b8cff).into()
}
pub fn selection() -> Hsla {
    rgba(0x5b8cff55).into()
}
pub fn ok() -> Hsla {
    rgb(0x3ecf8e).into()
}
pub fn warn() -> Hsla {
    rgb(0xf5b84a).into()
}
pub fn danger() -> Hsla {
    rgb(0xf0616d).into()
}
