//! Icons: SVGs drawn for VirtualCUBE on a 16 px grid, embedded in the binary and tinted with
//! the text colour.

use gpui::{AssetSource, Hsla, SharedString, Svg, prelude::*, px, svg};
use std::borrow::Cow;

macro_rules! icons {
    ($($variant:ident => $file:literal),* $(,)?) => {
        // The whole set is embedded, also the icons no view uses yet.
        #[allow(dead_code)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Icon { $($variant),* }

        impl Icon {
            pub fn path(self) -> &'static str {
                match self { $(Self::$variant => concat!("icons/", $file, ".svg")),* }
            }
        }

        /// The application's assets: the icons.
        pub struct Assets;

        impl AssetSource for Assets {
            fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
                Ok(match path {
                    $(concat!("icons/", $file, ".svg") => Some(Cow::Borrowed(include_bytes!(concat!("../../assets/icons/", $file, ".svg")).as_slice())),)*
                    _ => None,
                })
            }

            fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
                Ok([$(concat!("icons/", $file, ".svg")),*].into_iter().filter(|p| p.starts_with(path)).map(SharedString::from).collect())
            }
        }
    };
}

icons! {
    Activity => "activity",
    ArrowLeft => "arrow-left",
    Camera => "camera",
    Check => "check",
    ChevronDown => "chevron-down",
    ChevronRight => "chevron-right",
    Clipboard => "clipboard",
    Close => "close",
    Cpu => "cpu",
    Cube => "cube",
    Disc => "disc",
    Disk => "disk",
    Expand => "expand",
    External => "external",
    Folder => "folder",
    Globe => "globe",
    Gpu => "gpu",
    Grid => "grid",
    Headset => "headset",
    Home => "home",
    Info => "info",
    Keyboard => "keyboard",
    Lock => "lock",
    Logo => "logo",
    Maximize => "maximize",
    Memory => "memory",
    Minimize => "minimize",
    Monitor => "monitor",
    More => "more",
    Network => "network",
    Pause => "pause",
    Play => "play",
    Plus => "plus",
    Pointer => "pointer",
    Power => "power",
    Refresh => "refresh",
    Restart => "restart",
    Restore => "restore",
    Search => "search",
    Server => "server",
    Settings => "settings",
    Shrink => "shrink",
    Sidebar => "sidebar",
    Sliders => "sliders",
    Sound => "sound",
    Stop => "stop",
    Sun => "sun",
    Terminal => "terminal",
    Trash => "trash",
    Usb => "usb",
    Warning => "warning",
}

/// An icon at the interface's usual size (16 px).
pub fn icon(name: Icon, color: Hsla) -> Svg {
    svg().path(name.path()).size(px(16.)).flex_none().text_color(color)
}
