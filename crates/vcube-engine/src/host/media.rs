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
            // A node whose driver cannot be read (an unusual bus) is still a node.
            let driver = std::fs::read_link(device.join("driver")).ok().and_then(|p| p.file_name()?.to_str().map(str::to_owned)).unwrap_or_default();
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

/// How well virglrenderer works on a driver, best first: Mesa's drivers render through
/// GBM and EGL as virglrenderer expects; NVIDIA's own driver often does not; an unknown
/// driver comes between.
fn driver_rank(driver: &str) -> u8 {
    match driver {
        "amdgpu" | "i915" | "xe" => 0,
        "radeon" | "nouveau" | "virtio_gpu" | "virtio-gpu" | "msm" | "panfrost" | "panthor" | "v3d" | "etnaviv" | "lima" | "asahi" => 1,
        "nvidia" => 3,
        _ => 2,
    }
}

/// Of `nodes`, the one to render with: those that `usable` accepts, by their driver's
/// preference (`driver_rank`), then by path.
pub fn choose_render_node<'a>(nodes: &'a [RenderNode], usable: &dyn Fn(&Path) -> bool) -> Option<&'a RenderNode> {
    nodes.iter().filter(|n| usable(&n.path)).min_by(|a, b| (driver_rank(&a.driver), &a.path).cmp(&(driver_rank(&b.driver), &b.path)))
}

/// The render node to use when none is configured: one this user can open, of a Mesa
/// driver if there is one (see [`choose_render_node`]).
pub fn default_render_node() -> Option<PathBuf> {
    choose_render_node(&render_nodes(), &super::accessible).map(|n| n.path.clone())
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

#[cfg(test)]
mod tests {
    use super::*;

    fn node(n: u32, driver: &str) -> RenderNode {
        RenderNode { path: PathBuf::from(format!("/dev/dri/renderD{n}")), driver: driver.into(), pci: None }
    }

    #[test]
    fn render_node_choice() {
        let nodes = [node(128, "nvidia"), node(129, "i915"), node(130, "amdgpu")];
        let all = |_: &Path| true;
        assert_eq!(choose_render_node(&nodes, &all).unwrap().driver, "i915");
        assert_eq!(choose_render_node(&nodes[..1], &all).unwrap().driver, "nvidia");
        // Only nodes this user can open count.
        let not_129 = |p: &Path| !p.ends_with("renderD129");
        assert_eq!(choose_render_node(&nodes, &not_129).unwrap().driver, "amdgpu");
        assert!(choose_render_node(&nodes, &|_: &Path| false).is_none());
        assert_eq!(choose_render_node(&[node(128, "nvidia"), node(129, "")], &all).unwrap().path, PathBuf::from("/dev/dri/renderD129"));
    }
}
