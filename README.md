<img width="1920" src="https://raw.githubusercontent.com/nercone-dev/website/refs/heads/main/public/static/assets/images/projects/labs/virtualcube/header.png" />

# VirtualCUBE

VirtualCUBE is a virtual machine manager for Linux. It runs Windows and Linux guests on QEMU and KVM, tunes them for speed, and shows them in a native window built with [GPUI](https://gpui.rs).

What sets it apart is the **CUBE device**: a PCIe device that VirtualCUBE implements itself and plugs into the guest. The guest agent uses it to share the clipboard, follow the window's size, keep the clock right, shut down cleanly, and stream the screen of a passed-through GPU back into VirtualCUBE's window, through shared memory rather than a network socket.

## Features

- **Fast defaults.** KVM with the host CPU model, memfd guest memory, virtio-blk over io_uring with an I/O thread and a queue per CPU, multiqueue virtio-net with vhost-net, and Hyper-V enlightenments for Windows. CPU pinning, huge pages and preallocation are one setting away.
- **3D graphics.** Linux guests get OpenGL, Vulkan (Venus) and OpenCL through virtio-gpu and virglrenderer.
- **GPU passthrough.** Give a guest a whole GPU or an SR-IOV virtual function, with every API its driver has (Direct3D, Vulkan, CUDA, HIP…). The guest agent captures the screen at up to 120 fps and VirtualCUBE shows it in its window.
- **Device passthrough.** PCI devices through VFIO, with IOMMU group checks and a polkit-authorized helper to bind them. USB devices by ID or port, also while the machine runs.
- **Sound, microphone and camera.** Sound through PipeWire, PulseAudio or ALSA, the host's microphone, and the host's camera as a virtual camera in Linux guests.
- **VR.** Pass headsets and controllers through to a guest's own VR runtime, or view any guest's screen in a headset on the host through OpenXR.
- **Starts where it can.** When the host lacks something a machine asks for (virglrenderer, swtpm, a recent QEMU…), the machine starts without it and VirtualCUBE says what was left out.
- **A keyboard-friendly interface.** A library of machines with live previews, a command palette for every action, searchable settings, dark and light themes, in English and Japanese.

## Quick start

1. Install QEMU 10.1 or later, `qemu-img`, OVMF (edk2), `swtpm` and `passt` from your distribution, and add yourself to the `kvm` and `render` groups.
2. Download `virtualcube-VERSION-ARCH-linux.tar.xz` and `cube-guest-tools.iso` from the [latest release](https://github.com/nercone-labs/virtualcube/releases/latest), unpack the archive, put the ISO in the unpacked folder, and run `sudo sh install.sh`.
3. Start **VirtualCUBE** from your application menu, press **Ctrl+N**, choose an installer ISO, and start the machine.
4. Once the guest is installed, install the guest tools from the CD that VirtualCUBE attaches.

[docs/install.md](docs/install.md) covers each step in detail, including building from source.

## Documentation

| | |
|---|---|
| [Installation](docs/install.md) | Requirements, installing a release, building from source, uninstalling |
| [User guide](docs/guide.md) | The window, keyboard shortcuts, creating and running machines |
| [Hardware and performance](docs/hardware.md) | Graphics, GPU and device passthrough, USB, sound, camera, networking, VR, tuning |
| [Guest tools](docs/guest-tools.md) | Installing and building the guest agent for Windows and Linux |
| [Machine configuration](docs/configuration.md) | Every key of `vm.toml` |
| [Troubleshooting](docs/troubleshooting.md) | Logs, common problems and their fixes |
| [CUBE protocol](docs/protocol.md) | The device's registers, shared memory and messages |
| [Design notes](.docs/design.md) and [testing](.docs/testing.md) | For contributors |

## Status

VirtualCUBE is young. Everything is implemented, but not everything has been run on real hardware yet:

| Area | State |
|---|---|
| Creating, starting and running machines; the interface | Tested on x86-64 under X11, in English and Japanese |
| CUBE device, Linux guest agent | Tested with QEMU 11.1 |
| Windows guest tools (driver, service, installer) | Tested in Windows 11 24H2 with test signing |
| AArch64 hosts | Command line unit-tested; not yet run on an AArch64 host |
| Venus, GPU passthrough, camera, USB hot-plug | Implemented; not yet tested on hardware |
| VR passthrough and the headset view | Unit-tested; not yet tested with a headset |

Known limitations:

- Windows guests have no camera through the CUBE device; pass the camera through as USB instead.
- Linux guests show QEMU's display; screen capture by the agent is Windows-only (it is for passed-through GPUs).
- Without a passed-through GPU, guests have no Direct3D or HIP: VirtualCUBE does not forward these APIs.
- The CUBE device's PCI vendor ID (`0xC0BE`) is not assigned by the PCI-SIG and will change before 1.0.
- The Windows driver is test-signed until it goes through Microsoft's attestation signing, so Windows guests need test signing turned on.

## Repository layout

| Path | |
|---|---|
| `crates/virtualcube` | The application: window, views, controls, keyboard handling, translations |
| `crates/vcube-core` | Machine configuration, host hardware detection, fitting a machine to the host, the QEMU command line |
| `crates/vcube-vmm` | Running machines: QEMU and its helpers, the CUBE device, QMP, the display client, cameras |
| `crates/vcube-helper` | The small root helper, run through pkexec, for VFIO binding, huge pages and tap devices |
| `crates/vcube-xr` | A machine's screen in a VR headset, through OpenXR and Vulkan |
| `crates/cube-protocol` | The CUBE protocol, `no_std`, shared by the host and the guest agent |
| `crates/cube-agent` | The guest agent for Linux and Windows |
| `guest/` | The Windows driver and installer, the Linux installer |
| `packaging/` | The host's installer, desktop entry, icon and polkit policy |

## License

MIT. See [LICENSE](LICENSE).
