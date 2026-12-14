//! Fitting a machine to the host it starts on.
//!
//! A `vm.toml` can be copied to another host, and distributions build QEMU with different
//! parts. Instead of refusing to start when the host lacks something a configuration asks
//! for, VirtualCUBE starts the machine without it, when the guest can do without, and says
//! what it left out. The saved configuration is not changed: on a host that has the part,
//! the machine gets it again.

use crate::config::*;
use crate::host::firmware::UefiFirmware;
use crate::host::usb::UsbDevice;
use crate::host::{Arch, HostCapabilities, vr};

/// What the host has, as far as adapting a configuration needs.
pub struct HostView<'a> {
    pub caps: &'a HostCapabilities,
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
    /// One sentence per change, for the user.
    pub notices: Vec<String>,
}

/// Fits `config` to `host`.
pub fn adapt(config: &VmConfig, host: &HostView<'_>) -> Adapted {
    let mut c = config.clone();
    let mut notices = Vec::new();
    let f = &host.caps.qemu_features;
    let version = host.caps.qemu_version;
    let mut say = |text: &str| notices.push(text.to_owned());

    if c.cube.enabled && !f.vfio_user {
        c.cube.enabled = false;
        say("The CUBE device is off: this QEMU has no vfio-user client (QEMU 10.1 or later). The guest agent, clipboard and display resizing will not work.");
    }

    if c.display.mode == DisplayMode::Window && !f.has_display("gtk") {
        c.display.mode = DisplayMode::Integrated;
        say("The screen is shown in VirtualCUBE's window: this QEMU has no GTK display.");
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
            say(&format!(
                "The render node {} cannot be opened (is it there, and are you in the render group?): the guest renders on the default one.",
                node.display()
            ));
        }
        if !f.virgl {
            c.gpu.mode = GpuMode::Basic;
            say("3D graphics are off: this QEMU was built without virglrenderer. The guest gets the Basic GPU.");
        } else if headless && !host.render_node {
            c.gpu.mode = GpuMode::Basic;
            say(
                "3D graphics are off: the host has no GPU render node this user can open (/dev/dri/renderD*; add yourself to the render group). The guest gets the Basic GPU.",
            );
        } else if headless && !f.has_display("egl-headless") {
            c.gpu.mode = GpuMode::Basic;
            say("3D graphics are off: this QEMU has no egl-headless display. The guest gets the Basic GPU.");
        }
    }
    let old_virtio_gpu = version.is_some_and(|v| !v.at_least(9, 2));
    if c.gpu.mode != GpuMode::Virtio3d {
        c.gpu.venus = false;
    } else {
        if c.gpu.venus && old_virtio_gpu {
            c.gpu.venus = false;
            say("Vulkan (Venus) is off: it needs QEMU 9.2 or later.");
        } else if c.gpu.venus && !f.venus {
            c.gpu.venus = false;
            say("Vulkan (Venus) is off: this QEMU's virtio-gpu has no Venus (it needs virglrenderer 1.0 or later).");
        } else if c.gpu.venus && c.gpu.hostmem_mib == 0 {
            c.gpu.venus = false;
            say("Vulkan (Venus) is off: it needs host memory for the GPU (gpu.hostmem_mib).");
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
            say("Secure Boot is off: no UEFI firmware with Secure Boot is installed (edk2-ovmf).");
        } else if !any && host.caps.arch == Arch::X86_64 {
            c.firmware = Firmware { kind: FirmwareKind::Bios, secure_boot: false, tpm: c.firmware.tpm };
            say("The machine boots with BIOS: no UEFI firmware is installed (edk2-ovmf or ovmf). Windows 11 needs UEFI.");
        }
    }
    if c.firmware.tpm && host.caps.swtpm.is_none() {
        c.firmware.tpm = false;
        say("The TPM is off: swtpm is not installed. Windows 11's installer needs it.");
    }

    if c.memory.hugepages {
        let (free, _) = host.caps.hugepages;
        if free * 2 < c.memory.size_mib {
            c.memory.hugepages = false;
            say(&format!("Huge pages are off: {} MiB of them are free and the machine needs {} MiB. Reserve them first.", free * 2, c.memory.size_mib));
        }
    }

    // User networking needs passt, or QEMU's slirp, which is optional at build time.
    if !host.caps.passt_networking() && !f.has_netdev("user") && c.network.iter().any(|n| n.mode == NetMode::User) {
        c.network.retain(|n| n.mode != NetMode::User);
        say("User networking is off: passt is not installed and this QEMU has no slirp. The machine has no network; install passt.");
    }

    if c.audio.enabled && f.audio_driver(c.audio.backend) == "none" {
        say("Sound goes nowhere: this QEMU has none of the PipeWire, PulseAudio or ALSA audio drivers.");
    }

    if c.vr.passthrough {
        let devices = vr::usb_devices(host.usb);
        if devices.is_empty() {
            say("No VR headset is plugged in: none was passed through.");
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
            say("The Guest Tools CD is not attached: every SATA port has a disk or CD-ROM.");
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
    Adapted { config: c, notices }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{QemuFeatures, QemuVersion};

    fn caps(features: QemuFeatures) -> HostCapabilities {
        HostCapabilities {
            arch: Arch::X86_64,
            kvm: true,
            iommu: true,
            qemu: Some(("/usr/bin/qemu-system-x86_64".into(), "10.1.0".into())),
            qemu_version: Some(QemuVersion { major: 10, minor: 1, micro: 0 }),
            qemu_features: features,
            swtpm: Some("/usr/bin/swtpm".into()),
            passt: Some("/usr/bin/passt".into()),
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
        let host = HostView { caps: &caps, firmwares: &fw, render_node: true, usb: &[] };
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
        let host = HostView { caps: &caps, firmwares: &[], render_node: false, usb: &[] };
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
        caps.qemu_version = Some(QemuVersion { major: 9, minor: 0, micro: 0 });
        let fw = [sb_firmware()];
        let host = HostView { caps: &caps, firmwares: &fw, render_node: true, usb: &[] };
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
        let host = HostView { caps: &caps, firmwares: &fw, render_node: true, usb: &usb };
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
        let host = HostView { caps: &caps, firmwares: &fw, render_node: true, usb: &[] };
        let a = adapt(&VmConfig::new("x", GuestOs::Linux), &host);
        assert!(!a.config.gpu.venus && a.config.gpu.hostmem_mib == 4096);
        assert_eq!(a.notices.len(), 1);

        let caps = super::tests::caps(full());
        let host = HostView { caps: &caps, firmwares: &fw, render_node: true, usb: &[] };
        let mut c = VmConfig::new("x", GuestOs::Linux);
        c.gpu.hostmem_mib = 0;
        let a = adapt(&c, &host);
        assert!(!a.config.gpu.venus);
        assert_eq!(a.notices.len(), 1);

        // Before 9.2: no Venus, and no blob resources (no host memory).
        let mut caps = super::tests::caps(full());
        caps.qemu_version = Some(QemuVersion { major: 9, minor: 1, micro: 0 });
        let host = HostView { caps: &caps, firmwares: &fw, render_node: true, usb: &[] };
        let a = adapt(&VmConfig::new("x", GuestOs::Linux), &host);
        assert_eq!(a.config.gpu.hostmem_mib, 0);
    }

    #[test]
    fn user_network_without_passt_or_slirp() {
        let fw = [sb_firmware()];
        let mut features = full();
        features.netdevs = vec!["tap".into(), "bridge".into()];
        let caps = caps(features);
        let host = HostView { caps: &caps, firmwares: &fw, render_node: true, usb: &[] };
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
        let host = HostView { caps: &caps, firmwares: &fw, render_node: true, usb: &[] };
        assert!(adapt(&c, &host).notices.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn unopenable_render_node() {
        let caps = caps(full());
        let fw = [sb_firmware()];
        let host = HostView { caps: &caps, firmwares: &fw, render_node: true, usb: &[] };
        let mut c = VmConfig::new("x", GuestOs::Linux);
        c.gpu.render_node = Some("/nonexistent/renderD200".into());
        let a = adapt(&c, &host);
        assert_eq!(a.config.gpu.render_node, None);
        assert_eq!(a.config.gpu.mode, GpuMode::Virtio3d);
        assert_eq!(a.notices.len(), 1);
    }
}
