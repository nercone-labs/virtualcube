//! The interface's building blocks: colours, icons and controls, in the manner of Zed's
//! `ui` crate: dense, flat, keyboard-first, with colour kept for state.

mod components;
mod icon;
pub mod theme;

pub use components::*;
pub use icon::{Assets, IconName, icon};
