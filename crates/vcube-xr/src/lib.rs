//! A running machine's screen in a VR headset, through OpenXR.
//!
//! The screen is a quad layer that the runtime's compositor draws: a flat panel placed in
//! front of the user when the viewer starts, which stays where it is in the room
//! (world-locked) as the user moves. The compositor reprojects the layer itself, so the
//! panel stays sharp and steady at the headset's refresh rate however slowly the guest's
//! screen changes, and VirtualCUBE renders nothing: it copies the framebuffer into the
//! layer's image when it changes.
//!
//! - [`runtime`]: finds the active OpenXR runtime, as the OpenXR loader would.
//! - [`viewer`]: the OpenXR session on its own thread.
//! - [`pixels`] and [`pose`]: the pure parts, tested without a headset.
//!
//! The OpenXR loader (`libopenxr_loader.so.1`) and Vulkan (`libvulkan.so.1`) are opened
//! when a viewer starts, not linked, so VirtualCUBE runs on hosts that have neither.

#![cfg(target_os = "linux")]

pub mod pixels;
pub mod pose;
pub mod runtime;
pub mod viewer;

pub use runtime::{RuntimeInfo, active_runtime};
pub use viewer::{FrameSource, Viewer, ViewerOptions, ViewerState};

/// Why the viewer could not start or stopped.
#[derive(Debug, thiserror::Error)]
pub enum XrError {
    /// The OpenXR loader or the Vulkan library could not be opened.
    #[error("cannot load {what}: {detail}")]
    Load { what: &'static str, detail: String },
    /// An OpenXR call failed.
    #[error("OpenXR: {what}: {result}")]
    Xr { what: &'static str, result: openxr::sys::Result },
    /// A Vulkan call failed.
    #[error("Vulkan: {what}: {result}")]
    Vulkan { what: &'static str, result: ash::vk::Result },
    /// The runtime or the GPU lacks something the viewer needs.
    #[error("{0}")]
    Unsupported(String),
}

impl XrError {
    pub(crate) fn xr(what: &'static str) -> impl FnOnce(openxr::sys::Result) -> Self {
        move |result| Self::Xr { what, result }
    }

    pub(crate) fn vk(what: &'static str) -> impl FnOnce(ash::vk::Result) -> Self {
        move |result| Self::Vulkan { what, result }
    }
}
