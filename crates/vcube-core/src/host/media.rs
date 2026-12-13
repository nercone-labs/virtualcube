//! GPUs (DRM render nodes) and cameras (V4L2) of the host.

use super::read_trim;
use std::path::{Path, PathBuf};

/// A DRM render node, which virtio-gpu renders with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderNode {
    pub path: PathBuf,
    /// The kernel driver: `amdgpu`, `i915`, `xe`, `nvidia`.
    pub driver: String,
    /// The PCI address of the GPU, when it is a PCI device.
    pub pci: Option<String>,
}

/// The render nodes in `/dev/dri`, with their drivers from sysfs.
pub fn render_nodes() -> Vec<RenderNode> {
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else { return Vec::new() };
    let mut out: Vec<RenderNode> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            if !name.starts_with("renderD") {
                return None;
            }
            let device = e.path().join("device");
            let driver = std::fs::read_link(device.join("driver")).ok()?.file_name()?.to_str()?.to_owned();
            let pci = std::fs::canonicalize(&device)
                .ok()
                .and_then(|p| p.file_name()?.to_str().map(str::to_owned))
                .filter(|n| super::pci::PciAddress::parse(n).is_some());
            Some(RenderNode { path: Path::new("/dev/dri").join(&name), driver, pci })
        })
        .collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// The render node to use when none is configured: the first of a discrete GPU's driver,
/// else the first.
pub fn default_render_node() -> Option<PathBuf> {
    let nodes = render_nodes();
    nodes.iter().find(|n| n.driver == "amdgpu" || n.driver == "nvidia").or(nodes.first()).map(|n| n.path.clone())
}

/// A V4L2 video capture device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Camera {
    pub path: PathBuf,
    pub name: String,
}

/// The V4L2 devices under `/sys/class/video4linux`. Only the first node of each camera
/// (index 0) captures video; the others carry metadata.
pub fn cameras() -> Vec<Camera> {
    let Ok(entries) = std::fs::read_dir("/sys/class/video4linux") else { return Vec::new() };
    let mut out: Vec<Camera> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            if read_trim(&e.path().join("index")).as_deref().unwrap_or("0") != "0" {
                return None;
            }
            Some(Camera { path: Path::new("/dev").join(&name), name: read_trim(&e.path().join("name")).unwrap_or(name) })
        })
        .collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}
