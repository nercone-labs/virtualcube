//! Colours and sizes. Two palettes, dark and light; by default the window follows the
//! desktop's appearance. A guest's screen is shown on black in either.
//!
//! Surfaces step up from the window's background through panels to raised controls and
//! popovers; colour is kept for state (running, paused, errors) and the one main action of a
//! view.

use gpui::{Hsla, Pixels, Rgba, WindowAppearance, px, rgb, rgba};
use std::sync::atomic::{AtomicBool, Ordering};

pub struct Palette {
    /// The window behind everything.
    pub background: Hsla,
    /// The sidebar and the title bar.
    pub panel: Hsla,
    /// Cards and grouped settings.
    pub surface: Hsla,
    /// Controls at rest.
    pub element: Hsla,
    pub element_hover: Hsla,
    pub element_active: Hsla,
    /// Popovers, the command palette, notifications.
    pub elevated: Hsla,
    pub border: Hsla,
    pub border_strong: Hsla,
    pub focus_ring: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    pub text_faint: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub accent_soft: Hsla,
    pub on_accent: Hsla,
    pub selection: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,
    pub info: Hsla,
    /// Behind a modal dialog.
    pub scrim: Hsla,
}

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

fn ca(hex: u32) -> Hsla {
    let v: Rgba = rgba(hex);
    v.into()
}

fn dark() -> Palette {
    Palette {
        background: c(0x15171c),
        panel: c(0x1b1e24),
        surface: c(0x20242b),
        element: c(0x272b34),
        element_hover: c(0x2f3440),
        element_active: c(0x383e4c),
        elevated: c(0x23272f),
        border: c(0x2c313b),
        border_strong: c(0x3a404c),
        focus_ring: c(0x6d8cff),
        text: c(0xe7e9ee),
        text_muted: c(0x9ba2b1),
        text_faint: c(0x6c7384),
        accent: c(0x6d8cff),
        accent_hover: c(0x86a0ff),
        accent_soft: ca(0x6d8cff26),
        on_accent: c(0x0d1020),
        selection: ca(0x6d8cff40),
        success: c(0x4fc98d),
        warning: c(0xf0b450),
        danger: c(0xf0646e),
        info: c(0x6d8cff),
        scrim: ca(0x0000008c),
    }
}

fn light() -> Palette {
    Palette {
        background: c(0xf4f5f7),
        panel: c(0xeceef2),
        surface: c(0xffffff),
        element: c(0xffffff),
        element_hover: c(0xe7e9ee),
        element_active: c(0xdcdfe6),
        elevated: c(0xffffff),
        border: c(0xdde0e6),
        border_strong: c(0xc8ccd5),
        focus_ring: c(0x3d63f5),
        text: c(0x1b1f27),
        text_muted: c(0x5a6170),
        text_faint: c(0x8b92a1),
        accent: c(0x3d63f5),
        accent_hover: c(0x2f52dc),
        accent_soft: ca(0x3d63f51f),
        on_accent: c(0xffffff),
        selection: ca(0x3d63f533),
        success: c(0x1f9d62),
        warning: c(0xb7790f),
        danger: c(0xd93b48),
        info: c(0x3d63f5),
        scrim: ca(0x1b1f2759),
    }
}

/// Which palettes exist, as the preferences name them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeChoice {
    /// Follow the desktop.
    #[default]
    System,
    Dark,
    Light,
}

static DARK: std::sync::OnceLock<Palette> = std::sync::OnceLock::new();
static LIGHT: std::sync::OnceLock<Palette> = std::sync::OnceLock::new();
static IS_DARK: AtomicBool = AtomicBool::new(true);

/// The palette in use.
pub fn p() -> &'static Palette {
    if IS_DARK.load(Ordering::Relaxed) { DARK.get_or_init(dark) } else { LIGHT.get_or_init(light) }
}

pub fn is_dark() -> bool {
    IS_DARK.load(Ordering::Relaxed)
}

/// Picks the palette for `choice` and the window's `appearance`. Returns whether it changed.
pub fn apply(choice: ThemeChoice, appearance: WindowAppearance) -> bool {
    let dark = match choice {
        ThemeChoice::Dark => true,
        ThemeChoice::Light => false,
        ThemeChoice::System => matches!(appearance, WindowAppearance::Dark | WindowAppearance::VibrantDark),
    };
    IS_DARK.swap(dark, Ordering::Relaxed) != dark
}

// Sizes.

pub fn text_size() -> Pixels {
    px(13.5)
}
pub fn text_small() -> Pixels {
    px(12.)
}
pub fn text_xsmall() -> Pixels {
    px(11.)
}
pub fn text_large() -> Pixels {
    px(16.)
}
pub fn text_title() -> Pixels {
    px(22.)
}
/// The corner radius of controls.
pub fn radius() -> Pixels {
    px(6.)
}
/// The corner radius of cards and dialogs.
pub fn radius_large() -> Pixels {
    px(10.)
}
pub const FONT: &str = ".SystemUIFont";
