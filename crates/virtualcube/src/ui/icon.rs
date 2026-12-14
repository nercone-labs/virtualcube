//! Icons: SVGs drawn for VirtualCUBE, embedded in the binary and tinted with the text colour.

use gpui::{AssetSource, Hsla, SharedString, Svg, prelude::*, px, svg};
use std::borrow::Cow;

macro_rules! icons {
    ($($variant:ident => $file:literal),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum IconName { $($variant),* }

        impl IconName {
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
    Check => "check",
    ChevronRight => "chevron-right",
    Close => "close",
    Cpu => "cpu",
    Cube => "cube",
    Disk => "disk",
    Folder => "folder",
    Gpu => "gpu",
    Headset => "headset",
    Home => "home",
    Info => "info",
    Keyboard => "keyboard",
    Maximize => "maximize",
    Minimize => "minimize",
    Monitor => "monitor",
    Network => "network",
    Pause => "pause",
    Play => "play",
    Plus => "plus",
    Power => "power",
    Restart => "restart",
    Restore => "restore",
    Search => "search",
    Server => "server",
    Settings => "settings",
    Sidebar => "sidebar",
    Sound => "sound",
    Stop => "stop",
    Terminal => "terminal",
    Trash => "trash",
    Usb => "usb",
    Warning => "warning",
}

/// An icon at the interface's usual size (14 px).
pub fn icon(name: IconName, color: Hsla) -> Svg {
    svg().path(name.path()).size(px(14.)).flex_none().text_color(color)
}
