<img width="1920" src="https://raw.githubusercontent.com/nercone-dev/website/refs/heads/main/public/static/assets/images/projects/labs/virtualcube/header.png" />

# VirtualCUBE

VirtualCUBE is a virtual machine manager for Linux. It runs Windows and Linux guests on QEMU and KVM, tunes them for speed, and gives you three ways to manage them: a window built with Qt Quick and [Kirigami](https://develop.kde.org/frameworks/kirigami/), a command line (`vcube`), and the engine both of them talk to (`vcubed`).

What sets it apart is the **CUBE device**: a PCIe device that VirtualCUBE implements itself and plugs into the guest. The guest agent uses it to share the clipboard, follow the window's size, keep the clock right, shut down cleanly, and stream the screen of a passed-through GPU back into VirtualCUBE's window, through shared memory rather than a network socket.

## Features

- **Engine, command line and window, apart.** Machines run in the engine, a user service: closing the window leaves them running, and the window or `vcube` picks them up again. The engine starts itself when needed.
- **Every setting, on every host.** Nothing is greyed out because the host lacks a part. A machine starts with what the host has and says what it went without; **Host Setup** (or `vcube host fix`) installs the missing parts (3D graphics, TPM, UEFI, sound…) with your distribution's packages in one step. Without KVM, machines still run, emulated.
- **The best QEMU for each machine.** VirtualCUBE finds every QEMU on the host (the distribution's, Homebrew's, one built by hand) and starts each machine with the one that gives it the most of what it asks for.
- **Fast defaults.** KVM with the host CPU model, memfd guest memory, virtio-blk over io_uring with an I/O thread and a queue per CPU, multiqueue virtio-net, and Hyper-V enlightenments for Windows. CPU pinning, huge pages and preallocation are one setting away.
- **3D graphics.** Linux guests get OpenGL, Vulkan (Venus) and OpenCL through virtio-gpu and virglrenderer.
- **GPU and device passthrough.** A whole GPU or an SR-IOV virtual function, PCI devices with IOMMU group checks and a polkit-authorized helper, USB devices by ID or port, also while the machine runs.
- **Snapshots, copies and disks.** Snapshots of a machine's disks, full or linked copies, disks that grow while the guest runs.
- **Sound, microphone, camera and VR.**
- **In English and Japanese**, following the desktop's language, style and colours.

## Quick start

1. Install QEMU 10.1 or later from your distribution.
2. Download `virtualcube-VERSION-ARCH-linux.tar.xz` from the [latest release](https://github.com/nercone-labs/virtualcube/releases/latest), unpack it, and run `sudo sh install.sh`.
3. Start **VirtualCUBE** from your application menu. **Host Setup** shows what your computer can do and installs what it lacks.
4. Press **Ctrl+N**, choose an installer ISO, and create the machine. Once the guest is installed, install the guest tools from the CD that VirtualCUBE attaches (Windows guests need Secure Boot off and test signing on first: see [guest tools](docs/guest-tools.md#test-signing)).

Or on the command line:

```sh
vcube host fix --all                      # install what the host lacks
vcube create Fedora --iso Fedora.iso --start
vcube view Fedora                         # its screen, in the window
vcube stop Fedora
```

[docs/install.md](docs/install.md) covers each step in detail, including building from source.

## Documentation

| | |
|---|---|
| [Installation](docs/install.md) | Requirements, installing a release, building from source, uninstalling |
| [User guide](docs/guide.md) | The window, creating and running machines, Host Setup |
| [Command line](docs/cli.md) | Every `vcube` command |
| [Hardware and performance](docs/hardware.md) | Graphics, GPU and device passthrough, USB, sound, camera, networking, VR, tuning |
| [Guest tools](docs/guest-tools.md) | Installing and building the guest agent for Windows and Linux |
| [Machine configuration](docs/configuration.md) | Every key of `vm.toml`, and the engine's `engine.toml` |
| [Engine API](docs/api.md) | The engine's socket, for scripts and other programs |
| [Troubleshooting](docs/troubleshooting.md) | Logs, common problems and their fixes |
| [CUBE protocol](docs/protocol.md) | The device's registers, shared memory and messages |
| [Design notes](.docs/design.md) and [testing](.docs/testing.md) | For contributors |

## Status

| Area | State |
|---|---|
| Engine, command line, window; creating, starting and running machines | Tested on x86-64, in English and Japanese |
| Snapshots, copies, disks, host fixes | Tested with QEMU 11.1 |
| CUBE device, Linux guest agent | Tested with QEMU 11.1 |
| Windows guest tools (driver, service, installer) | Tested in Windows 11 24H2 with test signing |
| AArch64 hosts | Built and unit-tested; not yet run on an AArch64 host |
| Venus, GPU passthrough, camera, USB hot-plug | Implemented; not yet tested on hardware |
| VR passthrough and the headset view | Unit-tested; not yet tested with a headset |

Known limitations:

- Windows guests have no camera through the CUBE device; pass the camera through as USB instead.
- Linux guests show QEMU's display; screen capture by the agent is Windows-only (it is for passed-through GPUs).
- Without a passed-through GPU, guests have no Direct3D or HIP: VirtualCUBE does not forward these APIs.
- 3D graphics need virglrenderer on the host; where the distribution has no package for it, machines run with the Basic GPU.
- Snapshots are taken while a machine is off.
- The CUBE device's PCI vendor ID (`0xC0BE`) is not assigned by the PCI-SIG and will change before 1.0.
- The Windows driver is test-signed until it goes through Microsoft's attestation signing, so Windows guests need test signing turned on.

## Repository layout

| Path | |
|---|---|
| `crates/vcube-engine` | The engine: the host's hardware and every QEMU on it, fitting machines to the host, QEMU's command line, running machines (QEMU and its helpers, the CUBE device, QMP, the display), disk images |
| `crates/vcubed` | The engine's program: serves the API on a Unix socket |
| `crates/vcube-api` | The machine configuration and the API's messages, and a client, shared by everything that talks to the engine |
| `crates/vcube-cli` | `vcube`, the command line |
| `gui/` | `virtualcube`, the window: C++, Qt Quick and Kirigami |
| `crates/vcube-helper` | The small root helper, run through pkexec, for VFIO binding, huge pages and tap devices |
| `crates/vcube-xr` | A machine's screen in a VR headset, through OpenXR and Vulkan |
| `crates/cube-protocol` | The CUBE protocol, `no_std`, shared by the host and the guest agent |
| `crates/cube-agent` | The guest agent for Linux and Windows |
| `guest/` | The Windows driver and installer, the Linux installer |
| `packaging/` | The installer, the user service, the desktop entry, icon and polkit policy |

## License

MIT. See [LICENSE](LICENSE).
