//! The QEMU command line of a virtual machine.
//!
//! QEMU with KVM runs the guest; VirtualCUBE chooses the devices and the tuning. Block and
//! device options are written as JSON (`-blockdev '{...}'`, `-device '{...}'`), so a path
//! with a comma or a quote needs no escaping.

use crate::Error;
use crate::config::*;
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

fn device(args: &mut Vec<String>, value: Value) {
    args.push("-device".into());
    args.push(value.to_string());
}

fn blockdev(args: &mut Vec<String>, value: Value) {
    args.push("-blockdev".into());
    args.push(value.to_string());
}

fn opt(args: &mut Vec<String>, flag: &str, value: impl Into<String>) {
    args.push(flag.into());
    args.push(value.into());
}

/// In QEMU's `key=value,...` syntax a comma in a value is doubled.
fn escape(value: &str) -> String {
    value.replace(',', ",,")
}

fn resolve(vm_dir: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() { path.to_owned() } else { vm_dir.join(path) }
}

/// Hyper-V enlightenments: Windows runs much faster when it knows it is a guest (timers,
/// interrupts and TLB flushes go through the hypervisor instead of trapping).
const HYPERV: &str = "hv-relaxed,hv-vapic,hv-spinlocks=0x1fff,hv-vpindex,hv-runtime,hv-synic,hv-stimer,hv-stimer-direct,hv-reset,hv-frequencies,hv-reenlightenment,hv-tlbflush,hv-ipi,hv-time,hv-avic";

/// Allocates PCIe root ports, so every device sits on a PCIe link (GPU drivers want one)
/// and can be hot-plugged.
struct Ports {
    next: u32,
}

impl Ports {
    fn take(&mut self, args: &mut Vec<String>) -> String {
        let n = self.next;
        self.next += 1;
        let id = format!("rp{n}");
        device(
            args,
            json!({"driver": "pcie-root-port", "id": id, "chassis": n + 1, "port": n + 0x10, "bus": "pcie.0", "addr": format!("{:#x}.{}", 2 + n / 8, n % 8), "multifunction": n.is_multiple_of(8)}),
        );
        id
    }
}

/// Builds the command line.
pub fn build(input: &LaunchInputs<'_>) -> Result<Launch, Error> {
    let c = input.config;
    c.validate()?;
    let windows = c.os == GuestOs::Windows;
    let mut a: Vec<String> = Vec::new();
    let mut sidecars = Vec::new();
    let mut vars = None;

    opt(&mut a, "-name", format!("guest={},debug-threads=on", escape(&c.name)));
    opt(&mut a, "-uuid", c.id.to_string());
    a.extend(["-nodefaults".into(), "-no-user-config".into()]);
    opt(&mut a, "-msg", "timestamp=on");

    // Machine and firmware.
    let smm = c.firmware.kind == FirmwareKind::Uefi && input.firmware.is_some_and(|f| f.requires_smm);
    opt(&mut a, "-machine", format!("q35,accel=kvm,usb=off,vmport=off,dump-guest-core=off,memory-backend=mem0,smm={}", if smm { "on" } else { "off" }));
    if c.firmware.kind == FirmwareKind::Uefi {
        let fw = input.firmware.ok_or_else(|| Error::Missing("UEFI firmware (install edk2-ovmf or ovmf)".into()))?;
        if c.firmware.secure_boot && !fw.secure_boot {
            return Err(Error::Missing("UEFI firmware with Secure Boot".into()));
        }
        if smm {
            opt(&mut a, "-global", "driver=cfi.pflash01,property=secure,value=on");
        }
        let store = input.vm_dir.join(format!("{VARS_FILE}.{}", fw.vars_format));
        opt(&mut a, "-drive", format!("if=pflash,unit=0,format={},readonly=on,file={}", fw.code_format, escape(&fw.code.to_string_lossy())));
        opt(&mut a, "-drive", format!("if=pflash,unit=1,format={},file={}", fw.vars_format, escape(&store.to_string_lossy())));
        vars = Some((fw.vars_template.clone(), store));
    }

    // CPU.
    let mut cpu = format!("{},migratable=off,+invtsc", c.cpu.model);
    if c.cpu.model == "host" {
        cpu.push_str(",host-cache-info=on,l3-cache=off");
    }
    if windows {
        cpu.push(',');
        cpu.push_str(HYPERV);
    }
    opt(&mut a, "-cpu", cpu);
    opt(&mut a, "-smp", format!("{},sockets=1,cores={},threads={}", c.cpu.vcpus, c.cpu.vcpus / c.cpu.threads, c.cpu.threads));

    // Memory: memfd, shared (vhost and Venus map guest memory from other processes),
    // optionally on huge pages and preallocated.
    opt(&mut a, "-m", format!("{}M", c.memory.size_mib));
    let mut mem = format!("memory-backend-memfd,id=mem0,size={}M,share=on", c.memory.size_mib);
    if c.memory.hugepages {
        mem.push_str(",hugetlb=on,hugetlbsize=2M");
    }
    if c.memory.prealloc || !c.passthrough.pci.is_empty() {
        // VFIO pins all guest memory anyway; preallocating does it in parallel up front.
        mem.push_str(&format!(",prealloc=on,prealloc-threads={}", c.cpu.vcpus.min(16)));
    }
    opt(&mut a, "-object", mem);

    // Clock.
    opt(&mut a, "-rtc", if windows { "base=localtime,driftfix=slew" } else { "base=utc,driftfix=slew" });
    opt(&mut a, "-global", "kvm-pit.lost_tick_policy=discard");
    opt(&mut a, "-boot", "menu=on,splash-time=1000");

    // Control.
    opt(&mut a, "-qmp", format!("unix:{},server=on,wait=off", escape(&input.run.qmp.to_string_lossy())));

    let mut ports = Ports { next: 0 };
    let queues = |n: u32| if n == 0 { c.cpu.vcpus.min(16) } else { n.min(16) };

    // Disks and CD-ROMs. SATA ports are shared by SATA disks and CD-ROMs.
    let mut sata_port = 0u32;
    let mut take_sata = || -> Result<String, Error> {
        let p = sata_port;
        sata_port += 1;
        if p >= 6 { Err(Error::Invalid("more than six SATA disks and CD-ROMs".into())) } else { Ok(format!("ide.{p}")) }
    };
    let mut boot = 1;
    for (i, disk) in c.disks.iter().enumerate() {
        let file = format!("disk{i}-file");
        let node = format!("disk{i}");
        let path = resolve(input.vm_dir, &disk.path);
        let (direct, no_flush) = match disk.cache {
            DiskCache::None => (true, false),
            DiskCache::Writeback => (false, false),
            DiskCache::Unsafe => (false, true),
        };
        let is_block = path.to_str().is_some_and(|p| p.starts_with("/dev/"));
        let discard = if disk.discard { "unmap" } else { "ignore" };
        blockdev(
            &mut a,
            json!({"driver": if is_block { "host_device" } else { "file" }, "filename": path, "node-name": file, "aio": if direct { input.direct_aio } else { "threads" },
                   "cache": {"direct": direct, "no-flush": no_flush}, "discard": discard, "read-only": disk.readonly}),
        );
        blockdev(
            &mut a,
            json!({"driver": disk.format.as_str(), "file": file, "node-name": node, "cache": {"direct": direct, "no-flush": no_flush}, "discard": discard, "read-only": disk.readonly, "detect-zeroes": if disk.discard { "unmap" } else { "off" }}),
        );
        match disk.bus {
            DiskBus::Virtio => {
                let io = format!("io{i}");
                opt(&mut a, "-object", format!("iothread,id={io}"));
                let bus = ports.take(&mut a);
                device(
                    &mut a,
                    json!({"driver": "virtio-blk-pci", "drive": node, "iothread": io, "num-queues": queues(disk.queues), "queue-size": 1024, "bus": bus, "bootindex": boot}),
                );
            }
            DiskBus::Nvme => {
                let bus = ports.take(&mut a);
                device(&mut a, json!({"driver": "nvme", "drive": node, "serial": format!("VCUBE{i:04}"), "bus": bus, "bootindex": boot}));
            }
            DiskBus::Sata => device(&mut a, json!({"driver": "ide-hd", "drive": node, "bus": take_sata()?, "bootindex": boot, "rotation_rate": 1})),
        }
        boot += 1;
    }
    let mut isos: Vec<PathBuf> = c.cdroms.iter().map(|p| resolve(input.vm_dir, p)).collect();
    if c.cube.enabled
        && c.cube.tools_iso
        && let Some(iso) = &input.tools_iso
    {
        isos.push(iso.clone());
    }
    for (i, iso) in isos.iter().enumerate() {
        let node = format!("cd{i}");
        blockdev(&mut a, json!({"driver": "file", "filename": iso, "node-name": format!("{node}-file"), "read-only": true}));
        blockdev(&mut a, json!({"driver": "raw", "file": format!("{node}-file"), "node-name": node, "read-only": true}));
        device(&mut a, json!({"driver": "ide-cd", "drive": node, "bus": take_sata()?, "bootindex": boot}));
        boot += 1;
    }

    // Network.
    for (i, nic) in c.network.iter().enumerate() {
        let id = format!("net{i}");
        let q = if nic.model == NicModel::Virtio { queues(nic.queues) } else { 1 };
        let q = match nic.mode {
            NetMode::User => {
                if input.passt {
                    opt(&mut a, "-netdev", format!("passt,id={id}"));
                } else {
                    opt(&mut a, "-netdev", format!("user,id={id}"));
                }
                1
            }
            NetMode::Bridge { ref bridge } => {
                // The setuid bridge helper opens a single-queue tap.
                opt(&mut a, "-netdev", format!("bridge,id={id},br={}", escape(bridge)));
                1
            }
            NetMode::Tap { ref ifname } => {
                opt(&mut a, "-netdev", format!("tap,id={id},ifname={},script=no,downscript=no,vhost=on,queues={q}", escape(ifname)));
                q
            }
        };
        let bus = ports.take(&mut a);
        match nic.model {
            NicModel::Virtio => {
                let mut dev = json!({"driver": "virtio-net-pci", "netdev": id, "mac": nic.mac, "mq": q > 1, "vectors": 2 * q + 2, "packed": true, "rx_queue_size": 1024, "bus": bus});
                if nic.mode == NetMode::User && input.passt {
                    // passt carries 64 KiB frames: a large MTU saves most of the per-packet work.
                    dev["host_mtu"] = json!(65520);
                }
                device(&mut a, dev);
            }
            NicModel::E1000e => device(&mut a, json!({"driver": "e1000e", "netdev": id, "mac": nic.mac, "bus": bus})),
        }
    }

    // GPU and display.
    let render_node = c.gpu.render_node.clone().or_else(|| input.render_node.clone());
    let primary_passthrough = c.passthrough.pci.iter().any(|p| p.primary);
    match c.gpu.mode {
        GpuMode::Basic => {
            if windows || c.os == GuestOs::Other {
                device(&mut a, json!({"driver": "VGA", "vgamem_mb": 64, "xres": c.display.width, "yres": c.display.height}));
            } else {
                device(&mut a, json!({"driver": "virtio-vga", "xres": c.display.width, "yres": c.display.height, "max_outputs": 1}));
            }
        }
        GpuMode::Virtio3d => {
            let mut gpu = json!({"driver": "virtio-vga-gl", "xres": c.display.width, "yres": c.display.height, "blob": true, "hostmem": format!("{}M", c.gpu.hostmem_mib)});
            if c.gpu.venus {
                gpu["venus"] = json!(true);
            }
            device(&mut a, gpu);
        }
        GpuMode::Passthrough => {
            // The passed-through GPU drives the screen; a plain VGA adapter remains for the
            // firmware and the installer, unless the GPU is the primary adapter.
            if !primary_passthrough {
                device(&mut a, json!({"driver": "VGA", "vgamem_mb": 16}));
            }
        }
    }
    let gl = c.gpu.mode == GpuMode::Virtio3d;
    match c.display.mode {
        DisplayMode::Integrated => {
            if gl {
                let node = render_node.ok_or_else(|| Error::Missing("a GPU render node for 3D acceleration".into()))?;
                opt(&mut a, "-display", format!("egl-headless,rendernode={}", escape(&node.to_string_lossy())));
            } else {
                opt(&mut a, "-display", "none");
            }
            opt(&mut a, "-vnc", format!("unix:{},lossy=off,power-control=on", escape(&input.run.vnc.to_string_lossy())));
        }
        DisplayMode::Window => {
            opt(&mut a, "-display", if gl { "gtk,gl=on,show-cursor=off,zoom-to-fit=on" } else { "gtk,gl=off,zoom-to-fit=on" });
        }
        DisplayMode::None => opt(&mut a, "-display", "none"),
    }

    // USB: an xHCI controller, an absolute pointer, and passed-through devices.
    let bus = ports.take(&mut a);
    device(&mut a, json!({"driver": "qemu-xhci", "id": "xhci", "p2": 8, "p3": 8, "bus": bus}));
    device(&mut a, json!({"driver": "usb-tablet", "bus": "xhci.0"}));
    for (i, usb) in c.passthrough.usb.iter().enumerate() {
        let mut dev = json!({"driver": "usb-host", "id": format!("usb{i}"), "bus": "xhci.0"});
        if let Some((vendor, product)) = usb.id.as_deref().and_then(parse_usb_id) {
            dev["vendorid"] = json!(vendor);
            dev["productid"] = json!(product);
        } else if let Some((bus, port)) = usb.port.as_deref().and_then(parse_usb_port) {
            dev["hostbus"] = json!(bus);
            dev["hostport"] = json!(port);
        }
        device(&mut a, dev);
    }

    // PCI passthrough: the functions of one slot go to one root port, as on the card.
    let mut slots: Vec<(PciAddress, Vec<&PciPassthrough>)> = Vec::new();
    for p in &c.passthrough.pci {
        let addr = PciAddress::parse(&p.address).expect("validated");
        let slot = PciAddress { function: 0, ..addr };
        match slots.iter_mut().find(|(s, _)| *s == slot) {
            Some((_, list)) => list.push(p),
            None => slots.push((slot, vec![p])),
        }
    }
    for (_, functions) in &slots {
        let bus = ports.take(&mut a);
        let multi = functions.len() > 1;
        for p in functions {
            let addr = PciAddress::parse(&p.address).expect("validated");
            let mut dev = json!({"driver": "vfio-pci", "host": addr.to_string(), "bus": bus, "addr": format!("0.{}", addr.function)});
            if multi && addr.function == 0 {
                dev["multifunction"] = json!(true);
            }
            if let Some(rom) = &p.rom {
                dev["romfile"] = json!(resolve(input.vm_dir, rom));
            }
            if p.primary {
                dev["x-vga"] = json!(true);
            }
            device(&mut a, dev);
        }
    }

    // Sound.
    if c.audio.enabled {
        let driver = input.audio_driver;
        if driver == "none" {
            opt(&mut a, "-audiodev", "none,id=snd0".to_owned());
        } else {
            // out.name names the stream; only the PipeWire, PulseAudio and ALSA drivers have it.
            opt(&mut a, "-audiodev", format!("{driver},id=snd0,out.name=VirtualCUBE {}", escape(&c.name)));
        }
        if windows || c.os == GuestOs::Other {
            // Intel HD Audio has a driver in every Windows; hda-duplex adds a microphone.
            device(&mut a, json!({"driver": "ich9-intel-hda", "id": "hda", "bus": "pcie.0", "addr": "0x1b"}));
            device(&mut a, json!({"driver": if c.audio.microphone { "hda-duplex" } else { "hda-output" }, "audiodev": "snd0", "bus": "hda.0"}));
        } else {
            let bus = ports.take(&mut a);
            device(&mut a, json!({"driver": "virtio-sound-pci", "audiodev": "snd0", "streams": if c.audio.microphone { 2 } else { 1 }, "bus": bus}));
        }
    }

    // TPM.
    if c.firmware.tpm {
        let state = input.vm_dir.join("tpm");
        sidecars.push(Sidecar {
            name: "swtpm",
            program: "swtpm",
            args: vec![
                "socket".into(),
                "--tpm2".into(),
                "--tpmstate".into(),
                format!("dir={}", escape(&state.to_string_lossy())),
                "--ctrl".into(),
                format!("type=unixio,path={}", escape(&input.run.tpm.to_string_lossy())),
                "--terminate".into(),
            ],
            socket: input.run.tpm.clone(),
        });
        opt(&mut a, "-chardev", format!("socket,id=chrtpm,path={}", escape(&input.run.tpm.to_string_lossy())));
        opt(&mut a, "-tpmdev", "emulator,id=tpm0,chardev=chrtpm");
        device(&mut a, json!({"driver": "tpm-crb", "tpmdev": "tpm0"}));
    }

    // Smaller devices.
    if c.memory.balloon && c.passthrough.pci.is_empty() {
        // Ballooning cannot return pinned (VFIO) memory, so it is left out with passthrough.
        let bus = ports.take(&mut a);
        device(&mut a, json!({"driver": "virtio-balloon-pci", "free-page-reporting": true, "bus": bus}));
    }
    opt(&mut a, "-object", "rng-random,id=rng0,filename=/dev/urandom");
    let bus = ports.take(&mut a);
    device(&mut a, json!({"driver": "virtio-rng-pci", "rng": "rng0", "bus": bus}));

    // The CUBE device, served over vfio-user by VirtualCUBE itself.
    if c.cube.enabled {
        // On the root bus as an integrated endpoint: the device has no PCIe capability.
        device(&mut a, json!({"driver": "vfio-user-pci", "socket": {"type": "unix", "path": input.run.cube}, "bus": "pcie.0"}));
    }

    // Reserve two more root ports for hot-plugged devices.
    ports.take(&mut a);
    ports.take(&mut a);

    // QEMU need not create processes or change its privileges; bridges need the helper.
    if input.sandbox {
        let bridge = c.network.iter().any(|n| matches!(n.mode, NetMode::Bridge { .. }));
        let passt = input.passt && c.network.iter().any(|n| n.mode == NetMode::User);
        let spawn = if bridge || passt { "allow" } else { "deny" };
        opt(&mut a, "-sandbox", format!("on,obsolete=deny,elevateprivileges=deny,spawn={spawn},resourcecontrol=deny"));
    }

    Ok(Launch { args: a, sidecars, vars })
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

    fn launch(config: &VmConfig) -> Launch {
        let run = RunPaths::new("/run/user/1000/virtualcube/x");
        let fw = fw();
        build(&LaunchInputs {
            config,
            vm_dir: Path::new("/vms/x"),
            run: &run,
            firmware: Some(&fw),
            render_node: Some("/dev/dri/renderD128".into()),
            tools_iso: Some("/usr/share/virtualcube/cube-guest-tools.iso".into()),
            passt: true,
            sandbox: true,
            direct_aio: "io_uring",
            audio_driver: "pipewire",
        })
        .unwrap()
    }

    fn devices(l: &Launch) -> Vec<Value> {
        l.args.windows(2).filter(|w| w[0] == "-device").map(|w| serde_json::from_str(&w[1]).unwrap()).collect()
    }

    fn has(l: &Launch, flag: &str, needle: &str) -> bool {
        l.args.windows(2).any(|w| w[0] == flag && w[1].contains(needle))
    }

    #[test]
    fn linux_defaults() {
        let mut c = VmConfig::new("Fedora, test", GuestOs::Linux);
        c.disks.push(Disk {
            path: "disk.qcow2".into(),
            format: DiskFormat::Qcow2,
            bus: DiskBus::Virtio,
            cache: DiskCache::None,
            discard: true,
            readonly: false,
            queues: 0,
        });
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
        assert!(d.iter().any(|d| d["driver"] == "ide-cd"));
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
            vm_dir: Path::new("/vms/x"),
            run: &run,
            firmware: None,
            render_node: None,
            tools_iso: None,
            passt: false,
            sandbox: false,
            direct_aio: "threads",
            audio_driver: "none",
        });
        assert!(matches!(err, Err(Error::Missing(_))));
    }
}
