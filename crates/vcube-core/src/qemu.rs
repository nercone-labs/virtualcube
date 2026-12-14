//! The QEMU command line of a virtual machine.
//!
//! QEMU with KVM runs the guest; VirtualCUBE chooses the devices and the tuning. Block and
//! device options are written as JSON (`-blockdev '{...}'`, `-device '{...}'`), so a path
//! with a comma or a quote needs no escaping.
//!
//! The machine is q35 on x86-64 and virt on AArch64. The choices that differ between them
//! (firmware mode, the display adapter of the firmware, the SATA controller, the TPM's
//! interface, Hyper-V enlightenments) are made in one place each, in the steps of [`build`].

use crate::Error;
use crate::config::*;
use crate::host::Arch;
use crate::host::firmware::UefiFirmware;
use crate::host::pci::PciAddress;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The sockets and files of a running VM, in its runtime directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunPaths {
    pub dir: PathBuf,
    /// QEMU's machine protocol (QMP).
    pub qmp: PathBuf,
    /// The display, as RFB over a Unix socket.
    pub vnc: PathBuf,
    /// The CUBE device's vfio-user socket, served by VirtualCUBE.
    pub cube: PathBuf,
    /// swtpm's control socket.
    pub tpm: PathBuf,
    /// QEMU's standard error.
    pub log: PathBuf,
}

impl RunPaths {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        Self { qmp: dir.join("qmp.sock"), vnc: dir.join("vnc.sock"), cube: dir.join("cube.sock"), tpm: dir.join("tpm.sock"), log: dir.join("qemu.log"), dir }
    }
}

/// What the command line is built from, besides the configuration.
pub struct LaunchInputs<'a> {
    pub config: &'a VmConfig,
    /// The host's architecture, which is the guest's.
    pub arch: Arch,
    /// The VM's directory: relative disk paths, the UEFI variables and the TPM state.
    pub vm_dir: &'a Path,
    pub run: &'a RunPaths,
    /// The UEFI firmware, for [`FirmwareKind::Uefi`].
    pub firmware: Option<&'a UefiFirmware>,
    /// The render node for virtio-gpu, when the configuration names none.
    pub render_node: Option<PathBuf>,
    /// The guest tools ISO, when it exists.
    pub tools_iso: Option<PathBuf>,
    /// passt is installed and QEMU can start it (else user networking falls back to slirp).
    pub passt: bool,
    /// QEMU was built with seccomp, so `-sandbox` can confine it.
    pub sandbox: bool,
    /// QEMU has virtio-sound (8.2 and later); else Linux guests get Intel HD Audio too.
    pub virtio_sound: bool,
    /// The `aio` mode for disks opened with O_DIRECT ([`crate::host::QemuFeatures::direct_aio`]).
    pub direct_aio: &'static str,
    /// The `-audiodev` driver ([`crate::host::QemuFeatures::audio_driver`]).
    pub audio_driver: &'static str,
}

/// A program VirtualCUBE starts beside QEMU and waits for before it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sidecar {
    pub name: &'static str,
    pub program: &'static str,
    pub args: Vec<String>,
    /// The socket that exists once it is ready.
    pub socket: PathBuf,
}

/// A VM ready to start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub args: Vec<String>,
    pub sidecars: Vec<Sidecar>,
    /// The UEFI variable store to create from `.1` before the first start: (template, store).
    pub vars: Option<(PathBuf, PathBuf)>,
}

/// The file name of the UEFI variable store in the VM's directory.
pub const VARS_FILE: &str = "uefi-vars";

/// In QEMU's `key=value,...` syntax a comma in a value is doubled.
fn escape(value: &str) -> String {
    value.replace(',', ",,")
}

fn resolve(vm_dir: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() { path.to_owned() } else { vm_dir.join(path) }
}

/// Hyper-V enlightenments: Windows runs much faster when it knows it is a guest (timers,
/// interrupts and TLB flushes go through the hypervisor instead of trapping). x86 only.
const HYPERV: &str = "hv-relaxed,hv-vapic,hv-spinlocks=0x1fff,hv-vpindex,hv-runtime,hv-synic,hv-stimer,hv-stimer-direct,hv-reset,hv-frequencies,hv-reenlightenment,hv-tlbflush,hv-ipi,hv-time,hv-avic";

/// Builds the command line.
pub fn build(input: &LaunchInputs<'_>) -> Result<Launch, Error> {
    input.config.validate()?;
    let mut b = Builder { input, c: input.config, args: Vec::new(), sidecars: Vec::new(), vars: None, next_port: 0, sata_port: 0, boot: 1 };
    b.identity();
    b.machine_and_firmware()?;
    b.cpu_and_memory();
    b.clock_and_control();
    b.storage()?;
    b.network();
    b.graphics()?;
    b.usb();
    b.pci_passthrough();
    b.sound();
    b.tpm();
    b.small_devices();
    b.cube();
    // Two more root ports for hot-plugged devices.
    b.root_port();
    b.root_port();
    b.sandbox();
    Ok(Launch { args: b.args, sidecars: b.sidecars, vars: b.vars })
}

struct Builder<'a> {
    input: &'a LaunchInputs<'a>,
    c: &'a VmConfig,
    args: Vec<String>,
    sidecars: Vec<Sidecar>,
    vars: Option<(PathBuf, PathBuf)>,
    /// The next PCIe root port.
    next_port: u32,
    /// The next SATA port, shared by SATA disks and CD-ROMs.
    sata_port: u32,
    /// The next boot index.
    boot: u32,
}

impl Builder<'_> {
    fn opt(&mut self, flag: &str, value: impl Into<String>) {
        self.args.push(flag.into());
        self.args.push(value.into());
    }

    fn device(&mut self, value: Value) {
        self.opt("-device", value.to_string());
    }

    fn blockdev(&mut self, value: Value) {
        self.opt("-blockdev", value.to_string());
    }

    fn x86(&self) -> bool {
        self.input.arch == Arch::X86_64
    }

    fn windows(&self) -> bool {
        self.c.os == GuestOs::Windows
    }

    /// Windows and unknown guests get devices with drivers in every installer.
    fn conservative(&self) -> bool {
        self.c.os != GuestOs::Linux
    }

    /// Adds a PCIe root port, so every device sits on a PCIe link (GPU drivers want one)
    /// and can be hot-plugged; returns its ID.
    fn root_port(&mut self) -> String {
        let n = self.next_port;
        self.next_port += 1;
        let id = format!("rp{n}");
        self.device(json!({"driver": "pcie-root-port", "id": id, "chassis": n + 1, "port": n + 0x10, "bus": "pcie.0",
                           "addr": format!("{:#x}.{}", 2 + n / 8, n % 8), "multifunction": n.is_multiple_of(8)}));
        id
    }

    /// The bus of the next SATA port. q35 has an AHCI controller built in (`ide`); virt
    /// gets one on the first use.
    fn sata(&mut self) -> Result<String, Error> {
        let p = self.sata_port;
        if p >= 6 {
            return Err(Error::Invalid("more than six SATA disks and CD-ROMs".into()));
        }
        if p == 0 && !self.x86() {
            let bus = self.root_port();
            self.device(json!({"driver": "ich9-ahci", "id": "ahci", "bus": bus}));
        }
        self.sata_port += 1;
        Ok(if self.x86() { format!("ide.{p}") } else { format!("ahci.{p}") })
    }

    fn next_boot(&mut self) -> u32 {
        let b = self.boot;
        self.boot += 1;
        b
    }

    fn queues(&self, n: u32) -> u32 {
        if n == 0 { self.c.cpu.vcpus.min(16) } else { n.min(16) }
    }

    fn smm(&self) -> bool {
        self.x86() && self.c.firmware.kind == FirmwareKind::Uefi && self.input.firmware.is_some_and(|f| f.requires_smm)
    }

    fn identity(&mut self) {
        let c = self.c;
        self.opt("-name", format!("guest={},debug-threads=on", escape(&c.name)));
        self.opt("-uuid", c.id.to_string());
        self.args.extend(["-nodefaults".into(), "-no-user-config".into()]);
        self.opt("-msg", "timestamp=on");
    }

    fn machine_and_firmware(&mut self) -> Result<(), Error> {
        let c = self.c;
        if self.x86() {
            let smm = if self.smm() { "on" } else { "off" };
            self.opt("-machine", format!("q35,accel=kvm,usb=off,vmport=off,dump-guest-core=off,memory-backend=mem0,smm={smm}"));
        } else {
            if c.firmware.kind == FirmwareKind::Bios {
                return Err(Error::Invalid("AArch64 machines boot with UEFI only".into()));
            }
            self.opt("-machine", "virt,accel=kvm,gic-version=host,dump-guest-core=off,memory-backend=mem0");
        }
        if c.firmware.kind == FirmwareKind::Uefi {
            let fw = self.input.firmware.ok_or_else(|| Error::Missing("UEFI firmware (install edk2-ovmf, ovmf or edk2-aarch64)".into()))?;
            if c.firmware.secure_boot && !fw.secure_boot {
                return Err(Error::Missing("UEFI firmware with Secure Boot".into()));
            }
            if self.smm() {
                self.opt("-global", "driver=cfi.pflash01,property=secure,value=on");
            }
            let store = self.input.vm_dir.join(format!("{VARS_FILE}.{}", fw.vars_format));
            self.opt("-drive", format!("if=pflash,unit=0,format={},readonly=on,file={}", fw.code_format, escape(&fw.code.to_string_lossy())));
            self.opt("-drive", format!("if=pflash,unit=1,format={},file={}", fw.vars_format, escape(&store.to_string_lossy())));
            self.vars = Some((fw.vars_template.clone(), store));
        }
        Ok(())
    }

    fn cpu_and_memory(&mut self) {
        let c = self.c;
        let mut cpu = c.cpu.model.clone();
        if self.x86() {
            cpu.push_str(",migratable=off,+invtsc");
            if c.cpu.model == "host" {
                cpu.push_str(",host-cache-info=on,l3-cache=off");
            }
            if self.windows() {
                cpu.push(',');
                cpu.push_str(HYPERV);
            }
        }
        self.opt("-cpu", cpu);
        self.opt("-smp", format!("{},sockets=1,cores={},threads={}", c.cpu.vcpus, c.cpu.vcpus / c.cpu.threads, c.cpu.threads));

        // memfd, shared (vhost and Venus map guest memory from other processes), optionally
        // on huge pages and preallocated.
        self.opt("-m", format!("{}M", c.memory.size_mib));
        let mut mem = format!("memory-backend-memfd,id=mem0,size={}M,share=on", c.memory.size_mib);
        if c.memory.hugepages {
            mem.push_str(",hugetlb=on,hugetlbsize=2M");
        }
        if c.memory.prealloc || !c.passthrough.pci.is_empty() {
            // VFIO pins all guest memory anyway; preallocating does it in parallel up front.
            mem.push_str(&format!(",prealloc=on,prealloc-threads={}", c.cpu.vcpus.min(16)));
        }
        self.opt("-object", mem);
    }

    fn clock_and_control(&mut self) {
        self.opt("-rtc", if self.windows() { "base=localtime,driftfix=slew" } else { "base=utc,driftfix=slew" });
        if self.x86() {
            self.opt("-global", "kvm-pit.lost_tick_policy=discard");
        }
        self.opt("-boot", "menu=on,splash-time=1000");
        let qmp = format!("unix:{},server=on,wait=off", escape(&self.input.run.qmp.to_string_lossy()));
        self.opt("-qmp", qmp);
    }

    fn storage(&mut self) -> Result<(), Error> {
        let c = self.c;
        for (i, disk) in c.disks.iter().enumerate() {
            let file = format!("disk{i}-file");
            let node = format!("disk{i}");
            let path = resolve(self.input.vm_dir, &disk.path);
            let (direct, no_flush) = match disk.cache {
                DiskCache::None => (true, false),
                DiskCache::Writeback => (false, false),
                DiskCache::Unsafe => (false, true),
            };
            let is_block = path.to_str().is_some_and(|p| p.starts_with("/dev/"));
            let discard = if disk.discard { "unmap" } else { "ignore" };
            let aio = if direct { self.input.direct_aio } else { "threads" };
            self.blockdev(json!({"driver": if is_block { "host_device" } else { "file" }, "filename": path, "node-name": file, "aio": aio,
                                 "cache": {"direct": direct, "no-flush": no_flush}, "discard": discard, "read-only": disk.readonly}));
            self.blockdev(json!({"driver": disk.format.as_str(), "file": file, "node-name": node, "cache": {"direct": direct, "no-flush": no_flush},
                                 "discard": discard, "read-only": disk.readonly, "detect-zeroes": if disk.discard { "unmap" } else { "off" }}));
            let boot = self.next_boot();
            match disk.bus {
                DiskBus::Virtio => {
                    let io = format!("io{i}");
                    self.opt("-object", format!("iothread,id={io}"));
                    let bus = self.root_port();
                    let queues = self.queues(disk.queues);
                    self.device(json!({"driver": "virtio-blk-pci", "drive": node, "iothread": io, "num-queues": queues, "queue-size": 1024, "bus": bus, "bootindex": boot}));
                }
                DiskBus::Nvme => {
                    let bus = self.root_port();
                    self.device(json!({"driver": "nvme", "drive": node, "serial": format!("VCUBE{i:04}"), "bus": bus, "bootindex": boot}));
                }
                DiskBus::Sata => {
                    let bus = self.sata()?;
                    self.device(json!({"driver": "ide-hd", "drive": node, "bus": bus, "bootindex": boot, "rotation_rate": 1}));
                }
            }
        }
        let mut isos: Vec<PathBuf> = c.cdroms.iter().map(|p| resolve(self.input.vm_dir, p)).collect();
        if c.cube.enabled
            && c.cube.tools_iso
            && let Some(iso) = &self.input.tools_iso
        {
            isos.push(iso.clone());
        }
        for (i, iso) in isos.iter().enumerate() {
            let node = format!("cd{i}");
            self.blockdev(json!({"driver": "file", "filename": iso, "node-name": format!("{node}-file"), "read-only": true}));
            self.blockdev(json!({"driver": "raw", "file": format!("{node}-file"), "node-name": node, "read-only": true}));
            let bus = self.sata()?;
            let boot = self.next_boot();
            self.device(json!({"driver": "ide-cd", "drive": node, "bus": bus, "bootindex": boot}));
        }
        Ok(())
    }

    fn network(&mut self) {
        let c = self.c;
        for (i, nic) in c.network.iter().enumerate() {
            let id = format!("net{i}");
            let q = if nic.model == NicModel::Virtio { self.queues(nic.queues) } else { 1 };
            let q = match nic.mode {
                NetMode::User => {
                    let backend = if self.input.passt { "passt" } else { "user" };
                    self.opt("-netdev", format!("{backend},id={id}"));
                    1
                }
                NetMode::Bridge { ref bridge } => {
                    // The setuid bridge helper opens a single-queue tap.
                    self.opt("-netdev", format!("bridge,id={id},br={}", escape(bridge)));
                    1
                }
                NetMode::Tap { ref ifname } => {
                    self.opt("-netdev", format!("tap,id={id},ifname={},script=no,downscript=no,vhost=on,queues={q}", escape(ifname)));
                    q
                }
            };
            let bus = self.root_port();
            match nic.model {
                NicModel::Virtio => {
                    let mut dev = json!({"driver": "virtio-net-pci", "netdev": id, "mac": nic.mac, "mq": q > 1, "vectors": 2 * q + 2, "packed": true, "rx_queue_size": 1024, "bus": bus});
                    if nic.mode == NetMode::User && self.input.passt {
                        // passt carries 64 KiB frames: a large MTU saves most of the per-packet work.
                        dev["host_mtu"] = json!(65520);
                    }
                    self.device(dev);
                }
                NicModel::E1000e => self.device(json!({"driver": "e1000e", "netdev": id, "mac": nic.mac, "bus": bus})),
            }
        }
    }

    /// A display adapter the firmware and any installer can draw on: VGA on x86, the RAM
    /// framebuffer on AArch64 (which has no VGA).
    fn firmware_display(&mut self, vgamem_mb: u32) {
        if self.x86() {
            let (w, h) = (self.c.display.width, self.c.display.height);
            self.device(json!({"driver": "VGA", "vgamem_mb": vgamem_mb, "xres": w, "yres": h}));
        } else {
            self.device(json!({"driver": "ramfb"}));
        }
    }

    fn graphics(&mut self) -> Result<(), Error> {
        let c = self.c;
        let (w, h) = (c.display.width, c.display.height);
        let primary_passthrough = c.passthrough.pci.iter().any(|p| p.primary);
        match c.gpu.mode {
            GpuMode::Basic if self.conservative() => self.firmware_display(64),
            GpuMode::Basic => {
                let driver = if self.x86() { "virtio-vga" } else { "virtio-gpu-pci" };
                self.device(json!({"driver": driver, "xres": w, "yres": h, "max_outputs": 1}));
            }
            GpuMode::Virtio3d => {
                let driver = if self.x86() { "virtio-vga-gl" } else { "virtio-gpu-gl-pci" };
                let mut gpu = json!({"driver": driver, "xres": w, "yres": h, "blob": true, "hostmem": format!("{}M", c.gpu.hostmem_mib)});
                if c.gpu.venus {
                    gpu["venus"] = json!(true);
                }
                self.device(gpu);
            }
            GpuMode::Passthrough => {
                // The passed-through GPU drives the screen; a plain adapter remains for the
                // firmware and the installer, unless the GPU is the primary adapter.
                if !primary_passthrough {
                    self.firmware_display(16);
                }
            }
        }
        let gl = c.gpu.mode == GpuMode::Virtio3d;
        match c.display.mode {
            DisplayMode::Integrated => {
                if gl {
                    let node = c.gpu.render_node.clone().or_else(|| self.input.render_node.clone());
                    let node = node.ok_or_else(|| Error::Missing("a GPU render node for 3D acceleration".into()))?;
                    self.opt("-display", format!("egl-headless,rendernode={}", escape(&node.to_string_lossy())));
                } else {
                    self.opt("-display", "none");
                }
                let vnc = format!("unix:{},lossy=off,power-control=on", escape(&self.input.run.vnc.to_string_lossy()));
                self.opt("-vnc", vnc);
            }
            DisplayMode::Window => {
                self.opt("-display", if gl { "gtk,gl=on,show-cursor=off,zoom-to-fit=on" } else { "gtk,gl=off,zoom-to-fit=on" });
            }
            DisplayMode::None => self.opt("-display", "none"),
        }
        Ok(())
    }

    /// An xHCI controller, an absolute pointer (and on AArch64, where there is no PS/2, a
    /// keyboard), and passed-through devices.
    fn usb(&mut self) {
        let bus = self.root_port();
        self.device(json!({"driver": "qemu-xhci", "id": "xhci", "p2": 8, "p3": 8, "bus": bus}));
        self.device(json!({"driver": "usb-tablet", "bus": "xhci.0"}));
        if !self.x86() {
            self.device(json!({"driver": "usb-kbd", "bus": "xhci.0"}));
        }
        for (i, usb) in self.c.passthrough.usb.iter().enumerate() {
            let mut dev = json!({"driver": "usb-host", "id": format!("usb{i}"), "bus": "xhci.0"});
            if let Some((vendor, product)) = usb.id.as_deref().and_then(parse_usb_id) {
                dev["vendorid"] = json!(vendor);
                dev["productid"] = json!(product);
            } else if let Some((bus, port)) = usb.port.as_deref().and_then(parse_usb_port) {
                dev["hostbus"] = json!(bus);
                dev["hostport"] = json!(port);
            }
            self.device(dev);
        }
    }

    /// The functions of one slot go to one root port, as on the card.
    fn pci_passthrough(&mut self) {
        let mut slots: Vec<(PciAddress, Vec<&PciPassthrough>)> = Vec::new();
        for p in &self.c.passthrough.pci {
            let addr = PciAddress::parse(&p.address).expect("validated");
            let slot = PciAddress { function: 0, ..addr };
            match slots.iter_mut().find(|(s, _)| *s == slot) {
                Some((_, list)) => list.push(p),
                None => slots.push((slot, vec![p])),
            }
        }
        for (_, functions) in &slots {
            let bus = self.root_port();
            let multi = functions.len() > 1;
            for p in functions {
                let addr = PciAddress::parse(&p.address).expect("validated");
                let mut dev = json!({"driver": "vfio-pci", "host": addr.to_string(), "bus": bus, "addr": format!("0.{}", addr.function)});
                if multi && addr.function == 0 {
                    dev["multifunction"] = json!(true);
                }
                if let Some(rom) = &p.rom {
                    dev["romfile"] = json!(resolve(self.input.vm_dir, rom));
                }
                if p.primary && self.x86() {
                    dev["x-vga"] = json!(true);
                }
                self.device(dev);
            }
        }
    }

    fn sound(&mut self) {
        let c = self.c;
        if !c.audio.enabled {
            return;
        }
        let driver = self.input.audio_driver;
        if driver == "none" {
            self.opt("-audiodev", "none,id=snd0");
        } else {
            // out.name names the stream; only the PipeWire, PulseAudio and ALSA drivers have it.
            self.opt("-audiodev", format!("{driver},id=snd0,out.name=VirtualCUBE {}", escape(&c.name)));
        }
        if self.conservative() || !self.input.virtio_sound {
            // Intel HD Audio has a driver in every Windows and Linux; hda-duplex adds a
            // microphone. On q35 it sits where the ICH9's would.
            let mut hda = json!({"driver": "ich9-intel-hda", "id": "hda", "bus": "pcie.0"});
            if self.x86() {
                hda["addr"] = json!("0x1b");
            }
            self.device(hda);
            self.device(json!({"driver": if c.audio.microphone { "hda-duplex" } else { "hda-output" }, "audiodev": "snd0", "bus": "hda.0"}));
        } else {
            let bus = self.root_port();
            self.device(json!({"driver": "virtio-sound-pci", "audiodev": "snd0", "streams": if c.audio.microphone { 2 } else { 1 }, "bus": bus}));
        }
    }

    fn tpm(&mut self) {
        if !self.c.firmware.tpm {
            return;
        }
        let run = self.input.run;
        let state = self.input.vm_dir.join("tpm");
        self.sidecars.push(Sidecar {
            name: "swtpm",
            program: "swtpm",
            args: vec![
                "socket".into(),
                "--tpm2".into(),
                "--tpmstate".into(),
                format!("dir={}", escape(&state.to_string_lossy())),
                "--ctrl".into(),
                format!("type=unixio,path={}", escape(&run.tpm.to_string_lossy())),
                "--terminate".into(),
            ],
            socket: run.tpm.clone(),
        });
        self.opt("-chardev", format!("socket,id=chrtpm,path={}", escape(&run.tpm.to_string_lossy())));
        self.opt("-tpmdev", "emulator,id=tpm0,chardev=chrtpm");
        // CRB is what Windows 11 expects on x86; virt has only the TIS sysbus device.
        self.device(json!({"driver": if self.x86() { "tpm-crb" } else { "tpm-tis-device" }, "tpmdev": "tpm0"}));
    }

    fn small_devices(&mut self) {
        if self.c.memory.balloon && self.c.passthrough.pci.is_empty() {
            // Ballooning cannot return pinned (VFIO) memory, so it is left out with passthrough.
            let bus = self.root_port();
            self.device(json!({"driver": "virtio-balloon-pci", "free-page-reporting": true, "bus": bus}));
        }
        self.opt("-object", "rng-random,id=rng0,filename=/dev/urandom");
        let bus = self.root_port();
        self.device(json!({"driver": "virtio-rng-pci", "rng": "rng0", "bus": bus}));
    }

    /// The CUBE device, served over vfio-user by VirtualCUBE itself.
    fn cube(&mut self) {
        if self.c.cube.enabled {
            // On the root bus as an integrated endpoint: the device has no PCIe capability.
            let socket = self.input.run.cube.clone();
            self.device(json!({"driver": "vfio-user-pci", "socket": {"type": "unix", "path": socket}, "bus": "pcie.0"}));
        }
    }

    /// QEMU need not create processes or change its privileges; bridges and passt need it
    /// to start their helpers.
    fn sandbox(&mut self) {
        if !self.input.sandbox {
            return;
        }
        let c = self.c;
        let bridge = c.network.iter().any(|n| matches!(n.mode, NetMode::Bridge { .. }));
        let passt = self.input.passt && c.network.iter().any(|n| n.mode == NetMode::User);
        let spawn = if bridge || passt { "allow" } else { "deny" };
        self.opt("-sandbox", format!("on,obsolete=deny,elevateprivileges=deny,spawn={spawn},resourcecontrol=deny"));
    }
}

// The expected values are Linux paths: QEMU runs only on Linux hosts.
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn fw() -> UefiFirmware {
        UefiFirmware {
            description: String::new(),
            code: "/fw/code.fd".into(),
            code_format: "raw".into(),
            vars_template: "/fw/vars.fd".into(),
            vars_format: "raw".into(),
            secure_boot: true,
            enrolled_keys: true,
            requires_smm: true,
        }
    }

    fn launch_on(config: &VmConfig, arch: Arch) -> Launch {
        let run = RunPaths::new("/run/user/1000/virtualcube/x");
        let fw = fw();
        build(&LaunchInputs {
            config,
            arch,
            vm_dir: Path::new("/vms/x"),
            run: &run,
            firmware: Some(&fw),
            render_node: Some("/dev/dri/renderD128".into()),
            tools_iso: Some("/usr/share/virtualcube/cube-guest-tools.iso".into()),
            passt: true,
            sandbox: true,
            virtio_sound: true,
            direct_aio: "io_uring",
            audio_driver: "pipewire",
        })
        .unwrap()
    }

    fn launch(config: &VmConfig) -> Launch {
        launch_on(config, Arch::X86_64)
    }

    fn devices(l: &Launch) -> Vec<Value> {
        l.args.windows(2).filter(|w| w[0] == "-device").map(|w| serde_json::from_str(&w[1]).unwrap()).collect()
    }

    fn has(l: &Launch, flag: &str, needle: &str) -> bool {
        l.args.windows(2).any(|w| w[0] == flag && w[1].contains(needle))
    }

    fn disk(bus: DiskBus) -> Disk {
        Disk { path: "disk.qcow2".into(), format: DiskFormat::Qcow2, bus, cache: DiskCache::None, discard: true, readonly: false, queues: 0 }
    }

    #[test]
    fn linux_defaults() {
        let mut c = VmConfig::new("Fedora, test", GuestOs::Linux);
        c.disks.push(disk(DiskBus::Virtio));
        let l = launch(&c);
        assert!(has(&l, "-name", "guest=Fedora,, test"));
        assert!(has(&l, "-machine", "smm=on"));
        assert!(has(&l, "-cpu", "host,migratable=off"));
        assert!(!has(&l, "-cpu", "hv-relaxed"));
        assert!(has(&l, "-display", "egl-headless,rendernode=/dev/dri/renderD128"));
        assert!(has(&l, "-netdev", "passt,id=net0"));
        assert!(has(&l, "-sandbox", "spawn=allow"));
        let d = devices(&l);
        let blk = d.iter().find(|d| d["driver"] == "virtio-blk-pci").unwrap();
        assert_eq!(blk["num-queues"], 4);
        assert_eq!(blk["iothread"], "io0");
        assert!(d.iter().any(|d| d["driver"] == "virtio-vga-gl" && d["venus"] == true));
        assert!(d.iter().any(|d| d["driver"] == "virtio-sound-pci" && d["streams"] == 1));
        assert!(d.iter().any(|d| d["driver"] == "vfio-user-pci" && d["socket"]["path"] == "/run/user/1000/virtualcube/x/cube.sock"));
        assert!(d.iter().any(|d| d["driver"] == "ide-cd" && d["bus"] == "ide.0"));
        assert_eq!(l.vars, Some(("/fw/vars.fd".into(), "/vms/x/uefi-vars.raw".into())));
        assert!(l.sidecars.is_empty());
        // Every root port has a distinct chassis.
        let ports: Vec<&Value> = d.iter().filter(|d| d["driver"] == "pcie-root-port").collect();
        let mut chassis: Vec<u64> = ports.iter().map(|p| p["chassis"].as_u64().unwrap()).collect();
        chassis.dedup();
        assert_eq!(chassis.len(), ports.len());
    }

    #[test]
    fn windows_with_gpu_passthrough() {
        let mut c = VmConfig::new("Windows 11", GuestOs::Windows);
        c.gpu.mode = GpuMode::Passthrough;
        c.audio.microphone = true;
        c.passthrough.pci = vec![
            PciPassthrough { address: "0000:01:00.0".into(), rom: None, primary: false },
            PciPassthrough { address: "0000:01:00.1".into(), rom: None, primary: false },
        ];
        c.passthrough.usb = vec![UsbPassthrough { id: Some("046d:c52b".into()), port: None, label: String::new() }];
        let l = launch(&c);
        assert!(has(&l, "-cpu", "hv-relaxed"));
        assert!(has(&l, "-object", "prealloc=on"));
        assert!(has(&l, "-rtc", "base=localtime"));
        assert_eq!(l.sidecars.len(), 1);
        let d = devices(&l);
        let vfio: Vec<&Value> = d.iter().filter(|d| d["driver"] == "vfio-pci").collect();
        assert_eq!(vfio.len(), 2);
        assert_eq!(vfio[0]["bus"], vfio[1]["bus"]);
        assert_eq!(vfio[0]["multifunction"], true);
        assert_eq!(vfio[1]["addr"], "0.1");
        assert!(d.iter().any(|d| d["driver"] == "hda-duplex"));
        assert!(d.iter().any(|d| d["driver"] == "usb-host" && d["vendorid"] == 0x046d));
        assert!(d.iter().any(|d| d["driver"] == "tpm-crb"));
        assert!(!d.iter().any(|d| d["driver"] == "virtio-balloon-pci"));
        assert!(d.iter().any(|d| d["driver"] == "e1000e"));
        assert!(d.iter().any(|d| d["driver"] == "VGA"));
    }

    #[test]
    fn tap_multiqueue_and_errors() {
        let mut c = VmConfig::new("net", GuestOs::Linux);
        c.cpu.vcpus = 32;
        c.gpu.mode = GpuMode::Basic;
        c.network[0].mode = NetMode::Tap { ifname: "vcube0".into() };
        let l = launch(&c);
        assert!(has(&l, "-netdev", "vhost=on,queues=16"));
        assert!(has(&l, "-sandbox", "spawn=deny"));
        let d = devices(&l);
        let net = d.iter().find(|d| d["driver"] == "virtio-net-pci").unwrap();
        assert_eq!(net["vectors"], 34);
        assert_eq!(net["mq"], true);

        let run = RunPaths::new("/tmp/x");
        let err = build(&LaunchInputs {
            config: &c,
            arch: Arch::X86_64,
            vm_dir: Path::new("/vms/x"),
            run: &run,
            firmware: None,
            render_node: None,
            tools_iso: None,
            passt: false,
            sandbox: false,
            virtio_sound: false,
            direct_aio: "threads",
            audio_driver: "none",
        });
        assert!(matches!(err, Err(Error::Missing(_))));
    }

    #[test]
    fn aarch64() {
        let mut c = VmConfig::new("arm", GuestOs::Linux);
        c.disks.push(disk(DiskBus::Sata));
        c.firmware.tpm = true;
        let l = launch_on(&c, Arch::Aarch64);
        assert!(has(&l, "-machine", "virt,accel=kvm,gic-version=host"));
        assert!(!has(&l, "-machine", "smm"));
        assert!(!has(&l, "-global", "cfi.pflash01"));
        assert!(!has(&l, "-global", "kvm-pit"));
        assert!(!has(&l, "-cpu", "invtsc"));
        let d = devices(&l);
        assert!(d.iter().any(|d| d["driver"] == "virtio-gpu-gl-pci"));
        assert!(d.iter().any(|d| d["driver"] == "ich9-ahci"));
        assert!(d.iter().any(|d| d["driver"] == "ide-hd" && d["bus"] == "ahci.0"));
        assert!(d.iter().any(|d| d["driver"] == "ide-cd" && d["bus"] == "ahci.1"));
        assert!(d.iter().any(|d| d["driver"] == "tpm-tis-device"));
        assert!(d.iter().any(|d| d["driver"] == "usb-kbd"));
        // Windows on Arm: the RAM framebuffer, not VGA.
        let w = VmConfig::new("win-arm", GuestOs::Windows);
        let d = devices(&launch_on(&w, Arch::Aarch64));
        assert!(d.iter().any(|d| d["driver"] == "ramfb"));
        assert!(!d.iter().any(|d| d["driver"] == "VGA"));
        // BIOS does not exist there.
        let mut bios = VmConfig::new("bios", GuestOs::Linux);
        bios.firmware.kind = FirmwareKind::Bios;
        let run = RunPaths::new("/tmp/x");
        let err = build(&LaunchInputs {
            config: &bios,
            arch: Arch::Aarch64,
            vm_dir: Path::new("/vms/x"),
            run: &run,
            firmware: None,
            render_node: None,
            tools_iso: None,
            passt: false,
            sandbox: false,
            virtio_sound: false,
            direct_aio: "threads",
            audio_driver: "none",
        });
        assert!(matches!(err, Err(Error::Invalid(_))));
    }

    #[test]
    fn hda_without_virtio_sound() {
        let c = VmConfig::new("old qemu", GuestOs::Linux);
        let run = RunPaths::new("/run/x");
        let fw = fw();
        let l = build(&LaunchInputs {
            config: &c,
            arch: Arch::X86_64,
            vm_dir: Path::new("/vms/x"),
            run: &run,
            firmware: Some(&fw),
            render_node: Some("/dev/dri/renderD128".into()),
            tools_iso: None,
            passt: false,
            sandbox: false,
            virtio_sound: false,
            direct_aio: "threads",
            audio_driver: "pipewire",
        })
        .unwrap();
        let d = devices(&l);
        assert!(d.iter().any(|d| d["driver"] == "ich9-intel-hda"));
        assert!(!d.iter().any(|d| d["driver"] == "virtio-sound-pci"));
        assert!(has(&l, "-netdev", "user,id=net0"));
    }
}
