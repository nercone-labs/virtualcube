//! Fitting a machine to the host it starts on.
//!
//! A `vm.toml` can be copied to another host, and distributions build QEMU with different
//! parts. Instead of refusing to start when the host lacks something a configuration asks
//! for, VirtualCUBE starts the machine without it, when the guest can do without, and says
//! what it left out and how to get it ([`crate::deps`]). The saved configuration is not
//! changed: on a host that has the part, the machine gets it again.
//!
//! Which QEMU runs the machine is chosen here too: hosts often have more than one (the
//! distribution's, Homebrew's, one built by hand), each with different parts, and the one
//! that gives the machine the most of what it asks for is taken.

use crate::config::*;
use crate::deps::Need;
use crate::host::firmware::UefiFirmware;
use crate::host::usb::UsbDevice;
use crate::host::{Arch, HostCapabilities, QemuBuild, vr};

/// How QEMU runs the guest's code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accel {
    /// The host CPU runs it, through KVM.
    Kvm,
    /// QEMU translates it: works everywhere, many times slower.
    Tcg,
}

impl Accel {
    pub fn name(self) -> &'static str {
        match self {
            Self::Kvm => "kvm",
            Self::Tcg => "tcg",
        }
    }
}

/// What the host has, as far as adapting a configuration needs.
pub struct HostView<'a> {
    pub caps: &'a HostCapabilities,
    /// The QEMU that will run the machine ([`choose_qemu`]).
    pub qemu: &'a QemuBuild,
    /// The UEFI firmware builds for this architecture.
    pub firmwares: &'a [UefiFirmware],
    /// A GPU render node exists, for virtio-gpu 3D.
    pub render_node: bool,
    /// The host's USB devices, for passing VR hardware through.
    pub usb: &'a [UsbDevice],
}

/// A configuration fitted to the host, and what was changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Adapted {
    pub config: VmConfig,
    pub accel: Accel,
    /// One sentence per change, for the user.
    pub notices: Vec<String>,
    /// What would give the machine what it was left without.
    pub missing: Vec<Need>,
}

/// How well `qemu` gives `config` what it asks for: higher is better.
fn score(config: &VmConfig, qemu: &QemuBuild, caps: &HostCapabilities) -> u32 {
    let f = &qemu.features;
    let mut s = 0;
    if config.gpu.mode == GpuMode::Virtio3d {
        let headless = config.display.mode != DisplayMode::Window;
        if f.virgl && (!headless || f.has_display("egl-headless")) {
            s += 1000;
            if config.gpu.venus && f.venus {
                s += 50;
            }
        }
    }
    if config.cube.enabled && f.vfio_user {
        s += 400;
    }
    if config.display.mode == DisplayMode::Window && f.has_display("gtk") {
        s += 200;
    }
    if config.audio.enabled && f.audio_driver(config.audio.backend) != "none" {
        s += 150;
    }
    if config.network.iter().any(|n| n.mode == NetMode::User) && (caps.passt_networking(qemu) || f.has_netdev("user")) {
        s += 300;
    }
    if f.aio_io_uring {
        s += 5;
    }
    if f.sandbox {
        s += 5;
    }
    s
}

/// The QEMU to run `config` with: the one it names, else the one that gives it the most of
/// what it asks for; on a tie, the newest, then the first found (`PATH` order, or the one the
/// engine's settings prefer).
pub fn choose_qemu<'a>(config: &VmConfig, caps: &'a HostCapabilities, named: Option<&'a QemuBuild>) -> Option<&'a QemuBuild> {
    if let Some(q) = named {
        return Some(q);
    }
    let mut best: Option<(&QemuBuild, u32)> = None;
    for q in &caps.qemus {
        let s = score(config, q, caps);
        let better = match best {
            None => true,
            Some((b, bs)) => s > bs || (s == bs && q.version > b.version),
        };
        if better {
            best = Some((q, s));
        }
    }
    best.map(|(q, _)| q)
}

/// Fits `config` to `host`.
pub fn adapt(config: &VmConfig, host: &HostView<'_>) -> Adapted {
    let mut c = config.clone();
    let mut notices = Vec::new();
    let mut missing = Vec::new();
    let f = &host.qemu.features;
    let version = host.qemu.version;
    let mut say = |text: &str, need: Option<Need>| {
        notices.push(text.to_owned());
        if let Some(n) = need
            && !missing.contains(&n)
        {
            missing.push(n);
        }
    };

    let accel = if host.caps.kvm {
        Accel::Kvm
    } else {
        if host.caps.kvm_present {
            say(
                "KVM cannot be used (/dev/kvm is not open to this user): the machine runs in software emulation, which is much slower. Join the kvm group to fix this.",
                Some(Need::Kvm),
            );
        } else {
            say("This host has no KVM (is virtualization turned on in the firmware?): the machine runs in software emulation, which is much slower.", None);
        }
        Accel::Tcg
    };

    if c.cube.enabled && !f.vfio_user {
        c.cube.enabled = false;
        say(
            "The CUBE device is off: this QEMU has no vfio-user client (QEMU 10.1 or later). The guest agent, clipboard and display resizing will not work.",
            Some(Need::QemuNewer),
        );
    }

    if c.display.mode == DisplayMode::Window && !f.has_display("gtk") {
        c.display.mode = DisplayMode::Integrated;
        say("The screen is shown in VirtualCUBE's window: this QEMU has no GTK display.", Some(Need::QemuWindow));
    }

    if c.gpu.mode == GpuMode::Virtio3d {
        // Without QEMU's window, 3D renders off screen (egl-headless) on a render node.
        let headless = c.display.mode != DisplayMode::Window;
        // A configured render node this user cannot open would stop egl-headless; the
        // default one may still do.
        if headless
            && let Some(node) = c.gpu.render_node.clone().filter(|n| !n.as_os_str().is_empty())
            && !crate::host::accessible(&node)
        {
            c.gpu.render_node = None;
            say(
                &format!(
                    "The render node {} cannot be opened (is it there, and are you in the render group?): the guest renders on the default one.",
                    node.display()
                ),
                None,
            );
        }
        if !f.virgl {
            c.gpu.mode = GpuMode::Basic;
            say(
                "3D graphics are off for this start: no QEMU on this host has virglrenderer. The guest gets the Basic GPU. Install 3D graphics from Host setup.",
                Some(Need::Graphics3d),
            );
        } else if headless && !host.render_node {
            c.gpu.mode = GpuMode::Basic;
            say(
                "3D graphics are off for this start: the host has no GPU render node this user can open (/dev/dri/renderD*). The guest gets the Basic GPU.",
                Some(Need::RenderNode),
            );
        } else if headless && !f.has_display("egl-headless") {
            c.gpu.mode = GpuMode::Basic;
            say(
                "3D graphics are off for this start: this QEMU has no egl-headless display. The guest gets the Basic GPU. Install 3D graphics from Host setup.",
                Some(Need::Graphics3d),
            );
        }
    }
    let old_virtio_gpu = version.is_some_and(|v| !v.at_least(9, 2));
    if c.gpu.mode != GpuMode::Virtio3d {
        c.gpu.venus = false;
    } else {
        if c.gpu.venus && old_virtio_gpu {
            c.gpu.venus = false;
            say("Vulkan (Venus) is off: it needs QEMU 9.2 or later.", Some(Need::QemuNewer));
        } else if c.gpu.venus && !f.venus {
            c.gpu.venus = false;
            say("Vulkan (Venus) is off: this QEMU's virtio-gpu has no Venus (it needs virglrenderer 1.0 or later).", Some(Need::Graphics3d));
        } else if c.gpu.venus && c.gpu.hostmem_mib == 0 {
            c.gpu.venus = false;
            say("Vulkan (Venus) is off: it needs host memory for the GPU (gpu.hostmem_mib).", None);
        }
        // Before 9.2, virtio-gpu refuses blob resources with virgl; the command line asks
        // for them only with host memory.
        if old_virtio_gpu {
            c.gpu.hostmem_mib = 0;
        }
    }

    if c.firmware.kind == FirmwareKind::Uefi {
        let any = !host.firmwares.is_empty();
        let secure = host.firmwares.iter().any(|f| f.secure_boot);
        if c.firmware.secure_boot && any && !secure {
            c.firmware.secure_boot = false;
            say("Secure Boot is off: no UEFI firmware with Secure Boot is installed.", Some(Need::Uefi));
        } else if !any && host.caps.arch == Arch::X86_64 {
            c.firmware = Firmware { kind: FirmwareKind::Bios, secure_boot: false, tpm: c.firmware.tpm };
            say("The machine boots with BIOS: no UEFI firmware is installed. Windows 11 needs UEFI.", Some(Need::Uefi));
        }
    }
    if c.firmware.tpm && host.caps.swtpm.is_none() {
        c.firmware.tpm = false;
        say("The TPM is off: swtpm is not installed. Windows 11's installer needs it.", Some(Need::Tpm));
    }

    if c.memory.hugepages {
        let (free, _) = host.caps.hugepages;
        if free * 2 < c.memory.size_mib {
            c.memory.hugepages = false;
            say(&format!("Huge pages are off: {} MiB of them are free and the machine needs {} MiB. Reserve them first.", free * 2, c.memory.size_mib), None);
        }
    }

    // User networking needs passt, or QEMU's slirp, which is optional at build time.
    if !host.caps.passt_networking(host.qemu) && !f.has_netdev("user") && c.network.iter().any(|n| n.mode == NetMode::User) {
        c.network.retain(|n| n.mode != NetMode::User);
        say("User networking is off: passt is not installed and this QEMU has no slirp. The machine has no network.", Some(Need::Passt));
    }

    if c.audio.enabled && f.audio_driver(c.audio.backend) == "none" {
        say("Sound is muted: this QEMU has none of the PipeWire, PulseAudio or ALSA audio drivers.", Some(Need::Sound));
    }

    if c.vr.passthrough {
        let devices = vr::usb_devices(host.usb);
        if devices.is_empty() {
            say("No VR headset is plugged in: none was passed through.", None);
        }
        // One entry per device: a headset can have two of the same (the Valve Index's two
        // controller receivers), and QEMU gives each entry with an ID a device of its own.
        for d in &devices {
            let id = d.device.id();
            let wanted = devices.iter().filter(|o| o.device.id() == id).count();
            let have = c.passthrough.usb.iter().filter(|u| u.id.as_deref() == Some(id.as_str())).count();
            if have < wanted {
                c.passthrough.usb.push(UsbPassthrough { id: Some(id), port: None, label: d.label.to_owned() });
            }
        }
    }

    // The guest tools CD takes a SATA port, of which there are six.
    if c.cube.enabled && c.cube.tools_iso {
        let sata = c.disks.iter().filter(|d| d.bus == DiskBus::Sata).count() + c.cdroms.len();
        if sata >= crate::qemu::SATA_PORTS {
            c.cube.tools_iso = false;
            say("The Guest Tools CD is not attached: every SATA port has a disk or CD-ROM.", None);
        }
    }

    // A tap made without multi_queue takes one queue; QEMU would fail to open it with more.
    for nic in &mut c.network {
        if let NetMode::Tap { ifname } = &nic.mode
            && crate::host::tap_multiqueue(ifname) == Some(false)
        {
            nic.queues = 1;
        }
    }

    // Only the parts above may change; anything else is a bug here.
    debug_assert!(c.validate().is_ok() || config.validate().is_err());
    Adapted { config: c, accel, notices, missing }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{QemuFeatures, QemuVersion};

    fn caps(features: QemuFeatures) -> HostCapabilities {
        HostCapabilities {
            arch: Arch::X86_64,
            kvm: true,
            kvm_present: true,
            iommu: true,
            qemus: vec![QemuBuild {
                path: "/usr/bin/qemu-system-x86_64".into(),
                version_text: "10.1.0".into(),
                version: Some(QemuVersion { major: 10, minor: 1, micro: 0 }),
                features,
            }],
            swtpm: Some("/usr/bin/swtpm".into()),
            passt: Some("/usr/bin/passt".into()),
            qemu_img: Some("/usr/bin/qemu-img".into()),
            hugepages: (0, 0),
            vhost_net: true,
            cpus: 16,
            memory_mib: 32768,
        }
    }

    fn full() -> QemuFeatures {
        QemuFeatures {
            sandbox: true,
            virgl: true,
            vfio_user: true,
            virtio_sound: true,
            aio_io_uring: true,
            audio_drivers: vec!["pipewire".into()],
            displays: vec!["gtk".into(), "egl-headless".into(), "none".into()],
            netdevs: vec!["user".into(), "stream".into(), "tap".into(), "bridge".into()],
            venus: true,
        }
    }

    fn sb_firmware() -> UefiFirmware {
        UefiFirmware {
            description: String::new(),
            code: "/c".into(),
            code_format: "raw".into(),
            vars_template: "/v".into(),
            vars_format: "raw".into(),
            secure_boot: true,
            enrolled_keys: true,
            requires_smm: true,
        }
    }

    #[test]
    fn full_host_changes_nothing() {
        let caps = caps(full());
        let fw = [sb_firmware()];
        let host = HostView { caps: &caps, qemu: &caps.qemus[0], firmwares: &fw, render_node: true, usb: &[] };
        for os in [GuestOs::Linux, GuestOs::Windows] {
            let c = VmConfig::new("x", os);
            let a = adapt(&c, &host);
            assert_eq!(a.config, c);
            assert!(a.notices.is_empty(), "{:?}", a.notices);
        }
    }

    #[test]
    fn sparse_host() {
        let mut features = full();
        features.vfio_user = false;
        features.virgl = false;
        features.audio_drivers.clear();
        let mut caps = caps(features);
        caps.swtpm = None;
        let host = HostView { caps: &caps, qemu: &caps.qemus[0], firmwares: &[], render_node: false, usb: &[] };
        let a = adapt(&VmConfig::new("x", GuestOs::Windows), &host);
        assert!(!a.config.cube.enabled);
        assert!(!a.config.firmware.tpm);
        assert_eq!(a.config.firmware.kind, FirmwareKind::Bios);
        assert!(a.config.validate().is_ok());
        assert_eq!(a.notices.len(), 4, "{:?}", a.notices);
        let a = adapt(&VmConfig::new("x", GuestOs::Linux), &host);
        assert_eq!(a.config.gpu.mode, GpuMode::Basic);
        assert!(!a.config.gpu.venus);
    }

    #[test]
    fn old_qemu_loses_venus() {
        let mut caps = caps(full());
        caps.qemus[0].version = Some(QemuVersion { major: 9, minor: 0, micro: 0 });
        let fw = [sb_firmware()];
        let host = HostView { caps: &caps, qemu: &caps.qemus[0], firmwares: &fw, render_node: true, usb: &[] };
        let a = adapt(&VmConfig::new("x", GuestOs::Linux), &host);
        assert_eq!(a.config.gpu.mode, GpuMode::Virtio3d);
        assert!(!a.config.gpu.venus);
    }

    #[test]
    fn vr_headset_is_passed_through() {
        let caps = caps(full());
        let fw = [sb_firmware()];
        let index = UsbDevice {
            bus: 1,
            address: 4,
            port: "3".into(),
            vendor: 0x28de,
            product: 0x2300,
            manufacturer: "Valve".into(),
            name: "Index HMD".into(),
            class: 0xef,
        };
        let mouse = UsbDevice { vendor: 0x046d, product: 0xc52b, ..index.clone() };
        let usb = [index, mouse];
        let host = HostView { caps: &caps, qemu: &caps.qemus[0], firmwares: &fw, render_node: true, usb: &usb };
        let mut c = VmConfig::new("vr", GuestOs::Windows);
        c.vr.passthrough = true;
        let a = adapt(&c, &host);
        assert_eq!(a.config.passthrough.usb.len(), 1);
        assert_eq!(a.config.passthrough.usb[0].id.as_deref(), Some("28de:2300"));
        // Twice gives the same.
        assert_eq!(adapt(&a.config, &host).config.passthrough.usb.len(), 1);
    }

    #[test]
    fn venus_needs_its_parts() {
        let fw = [sb_firmware()];
        let mut features = full();
        features.venus = false;
        let caps = caps(features);
        let host = HostView { caps: &caps, qemu: &caps.qemus[0], firmwares: &fw, render_node: true, usb: &[] };
        let a = adapt(&VmConfig::new("x", GuestOs::Linux), &host);
        assert!(!a.config.gpu.venus && a.config.gpu.hostmem_mib == 4096);
        assert_eq!(a.notices.len(), 1);

        let caps = super::tests::caps(full());
        let host = HostView { caps: &caps, qemu: &caps.qemus[0], firmwares: &fw, render_node: true, usb: &[] };
        let mut c = VmConfig::new("x", GuestOs::Linux);
        c.gpu.hostmem_mib = 0;
        let a = adapt(&c, &host);
        assert!(!a.config.gpu.venus);
        assert_eq!(a.notices.len(), 1);

        // Before 9.2: no Venus, and no blob resources (no host memory).
        let mut caps = super::tests::caps(full());
        caps.qemus[0].version = Some(QemuVersion { major: 9, minor: 1, micro: 0 });
        let host = HostView { caps: &caps, qemu: &caps.qemus[0], firmwares: &fw, render_node: true, usb: &[] };
        let a = adapt(&VmConfig::new("x", GuestOs::Linux), &host);
        assert_eq!(a.config.gpu.hostmem_mib, 0);
    }

    #[test]
    fn user_network_without_passt_or_slirp() {
        let fw = [sb_firmware()];
        let mut features = full();
        features.netdevs = vec!["tap".into(), "bridge".into()];
        let caps = caps(features);
        let host = HostView { caps: &caps, qemu: &caps.qemus[0], firmwares: &fw, render_node: true, usb: &[] };
        let mut c = VmConfig::new("x", GuestOs::Linux);
        c.network.push(Nic { mode: NetMode::Tap { ifname: "vcube0".into() }, model: NicModel::Virtio, mac: mac_from_uuid(c.id, 1), queues: 0 });
        let a = adapt(&c, &host);
        assert_eq!(a.config.network.len(), 1);
        assert!(matches!(a.config.network[0].mode, NetMode::Tap { .. }));
        assert_eq!(a.notices.len(), 1);
        // slirp alone is enough.
        let mut features = full();
        features.netdevs = vec!["user".into()];
        let caps = super::tests::caps(features);
        let host = HostView { caps: &caps, qemu: &caps.qemus[0], firmwares: &fw, render_node: true, usb: &[] };
        assert!(adapt(&c, &host).notices.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn unopenable_render_node() {
        let caps = caps(full());
        let fw = [sb_firmware()];
        let host = HostView { caps: &caps, qemu: &caps.qemus[0], firmwares: &fw, render_node: true, usb: &[] };
        let mut c = VmConfig::new("x", GuestOs::Linux);
        c.gpu.render_node = Some("/nonexistent/renderD200".into());
        let a = adapt(&c, &host);
        assert_eq!(a.config.gpu.render_node, None);
        assert_eq!(a.config.gpu.mode, GpuMode::Virtio3d);
        assert_eq!(a.notices.len(), 1);
    }
}

#[cfg(test)]
mod more_tests {
    use super::*;
    use crate::host::{QemuFeatures, QemuVersion};

    fn build(path: &str, minor: u32, virgl: bool, vfio_user: bool) -> QemuBuild {
        QemuBuild {
            path: path.into(),
            version_text: String::new(),
            version: Some(QemuVersion { major: 10, minor, micro: 0 }),
            features: QemuFeatures {
                virgl,
                vfio_user,
                displays: vec!["egl-headless".into(), "none".into()],
                netdevs: vec!["stream".into()],
                ..QemuFeatures::default()
            },
        }
    }

    fn caps(qemus: Vec<QemuBuild>, kvm: bool) -> HostCapabilities {
        HostCapabilities {
            arch: Arch::X86_64,
            kvm,
            kvm_present: true,
            iommu: false,
            qemus,
            swtpm: None,
            passt: Some("/usr/bin/passt".into()),
            qemu_img: None,
            hugepages: (0, 0),
            vhost_net: false,
            cpus: 4,
            memory_mib: 8192,
        }
    }

    #[test]
    fn the_qemu_with_3d_runs_3d_machines() {
        // Homebrew's first on PATH, without virgl; the distribution's with it.
        let caps = caps(vec![build("/brew/qemu", 2, false, true), build("/usr/bin/qemu", 1, true, true)], true);
        let linux = VmConfig::new("l", GuestOs::Linux);
        assert_eq!(choose_qemu(&linux, &caps, None).unwrap().path, std::path::Path::new("/usr/bin/qemu"));
        // A machine that needs neither takes the newest.
        let mut basic = linux.clone();
        basic.gpu.mode = GpuMode::Basic;
        assert_eq!(choose_qemu(&basic, &caps, None).unwrap().path, std::path::Path::new("/brew/qemu"));
    }

    #[test]
    fn without_kvm_it_emulates() {
        let caps = caps(vec![build("/q", 1, true, true)], false);
        let host = HostView { caps: &caps, qemu: &caps.qemus[0], firmwares: &[], render_node: true, usb: &[] };
        let a = adapt(&VmConfig::new("x", GuestOs::Linux), &host);
        assert_eq!(a.accel, Accel::Tcg);
        assert!(a.missing.contains(&Need::Kvm));
    }
}
