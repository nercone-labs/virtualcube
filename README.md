# VirtualCUBE

A virtual machine manager for Linux, built for speed: Windows and Linux guests on KVM, with GPU acceleration, PCI and USB passthrough, and a guest agent that talks to the host through a PCIe device of its own.

- **Fast by default.** QEMU with KVM, tuned by VirtualCUBE: memfd memory (huge pages and preallocation on request), virtio-blk with an I/O thread and a queue per CPU over io_uring, multiqueue virtio-net with vhost-net (or passt for user networking with 64 KiB frames), CPU pinning, and Hyper-V enlightenments for Windows.
- **GPU acceleration.** virtio-gpu with virglrenderer gives Linux guests OpenGL, Vulkan (Venus), and OpenCL through Mesa (Rusticl on Zink). Passing through a whole GPU, or an SR-IOV virtual function, gives a guest every API of its driver: Direct3D, Vulkan, OpenCL, HIP/ROCm, CUDA. The guest agent then captures the passed-through GPU's screen into shared memory and VirtualCUBE shows it in its window.
- **Passthrough.** PCI devices through VFIO (bound and released by a polkit-authorized helper, with IOMMU group checks), USB devices by ID or port, also while the machine runs.
- **Camera and microphone.** The host's microphone through PipeWire (virtio-sound, or Intel HD Audio for Windows); the host's camera carried by the CUBE device to a virtual camera in Linux guests, or any camera passed through as USB.
- **The CUBE device.** A PCIe device implemented inside VirtualCUBE and plugged into QEMU over vfio-user: registers, MSI-X, and shared memory mapped straight into the guest, with lock-free rings for messages and slots for whole frames. The guest agent (Windows and Linux) uses it for the clipboard, the display size, the clock, power, GPU information, screen capture and input, and the camera.
- **Guest tools.** A CD that VirtualCUBE attaches to its machines, with an MSI for Windows (driver and service) and an installer for Linux (systemd service and session helper).
- **VR.** Headsets, controllers and tracking dongles passed through to a guest's own VR runtime, with the GPU the headset is connected to found for you; and any machine's screen shown in a headset on the host through OpenXR (Monado, WiVRn, ALVR, SteamVR).
- **Runs where QEMU runs.** x86-64 and AArch64 hosts. A machine starts with what the host and its QEMU have, and says what it left out (3D without virglrenderer, the CUBE device before QEMU 10.1, a TPM without swtpm…) instead of refusing to start.
- **A Zed-like interface.** Built with GPUI, Zed's toolkit, and laid out like Zed: a dock of machines, tabs for screens and settings, a command palette for every action, and keys for everything.

See [docs/usage.md](docs/usage.md) to install and use it, [docs/guest-tools.md](docs/guest-tools.md) for the guest side, and [docs/protocol.md](docs/protocol.md) for the CUBE protocol.

## Requirements

- Linux on x86-64 or AArch64 with KVM (`/dev/kvm`), and for PCI passthrough an IOMMU (`intel_iommu=on` or `amd_iommu=on`).
- QEMU 10.1 or later (the vfio-user client of the CUBE device); `qemu-img`; OVMF (edk2) for UEFI; `swtpm` for a TPM; `passt` for user networking. Optional parts of QEMU are found at start and used when present: virglrenderer (3D graphics; without it machines use the Basic GPU), io_uring for disks, and the PipeWire, PulseAudio or ALSA audio drivers.

## Status

VirtualCUBE is new. What has been run, and what has only been built:

| Part | State |
|---|---|
| CUBE protocol (rings, layout, messages) | Unit tests, including a two-thread ring test |
| CUBE device over vfio-user | Tested with QEMU 11.1: identity, BARs, MSI-X/INTx |
| Starting a VM (command line, firmware, display, QMP) | Tested: boots to the UEFI screen, shown through the display client |
| Linux guest agent | Tested in a Linux guest: bring-up, interrupts (uio_pci_generic), guest information, heartbeats, power-off |
| GUI (Zed-like layout) | Driven on X11 and checked by screenshots: the dock, tabs, settings pages, the Host tab, the command palette, starting a machine on a QEMU without virglrenderer or a usable audio driver (it starts without them), the screen, Ctrl+Alt+G, turning off from the palette |
| Starting with what the host has | Unit tests; on x86-64 also run as above |
| AArch64 hosts (virt machine) | The command line is unit-tested; not yet run on an AArch64 host |
| Windows guest tools (cubepci driver, agent, MSI) | Built by CI; run in a Windows 11 24H2 guest (test-signed): the MSI installs, the driver starts, the agent connects at boot, guest information, clock, clipboard both ways, shut down |
| virtio-gpu Venus, VFIO GPU passthrough, camera bridge, USB hot-plug | Implemented; not yet tested on hardware |
| VR hardware passthrough, headset detection (USB IDs, EDID) | Detection unit-tested against fake sysfs trees; not yet tested with a headset |
| Screen in a headset (OpenXR) | Builds, unit tests for runtime discovery, pixel formats and placement; fails cleanly without a runtime; not yet run with a headset |

Not there yet: a camera in Windows guests through the CUBE device (pass the camera through as USB instead); screen capture in Linux guests (their screen is QEMU's display); Direct3D and HIP without a passed-through GPU (no API forwarding). The CUBE device's PCI vendor ID (0xC0BE) is not assigned by the PCI-SIG and will change before 1.0, and the Windows driver needs Microsoft's attestation signing before guests can load it without test signing.

## How it is built

- `crates/cube-protocol`: the CUBE protocol, `no_std`, shared by the host and the agents.
- `crates/vcube-core`: machine configurations (`vm.toml`), the host's hardware (PCI, IOMMU groups, USB, GPUs, cameras, UEFI firmware, VR headsets), fitting a configuration to the host, and the QEMU command line.
- `crates/vcube-vmm`: running machines: the CUBE device and its vfio-user server, QMP, the display client, cameras, CPU pinning.
- `crates/vcube-helper`: the root helper, run through pkexec, for VFIO binding, huge pages and tap devices.
- `crates/vcube-xr`: a machine's screen in a VR headset, through OpenXR and Vulkan, both loaded at run time.
- `crates/virtualcube`: the application, with [GPUI](https://gpui.rs): `ui/` (theme, icons, controls) and `workspace/` (the window and its views).
- `crates/cube-agent`: the guest agent for Linux and Windows.
- `guest/`: the Windows driver and installer, the Linux installer.
- `packaging/`: the desktop entry, the polkit policy and the installer of the host.

See [.docs/design.md](.docs/design.md) for why it is built this way, and [.docs/testing.md](.docs/testing.md) for the tests that need QEMU.

## License

MIT. See [LICENSE](LICENSE).
