# Installation

## Requirements

**Hardware.** An x86-64 or AArch64 computer. With hardware virtualization turned on in the firmware (Intel VT-x or AMD-V), machines run at the CPU's speed through KVM; without it they still run, emulated, many times slower. PCI passthrough also needs the IOMMU (Intel VT-d or AMD-Vi) turned on in the firmware and on the kernel command line (`intel_iommu=on` or `amd_iommu=on`).

**Software.** Linux and QEMU 10.1 or later. Everything else is optional: VirtualCUBE finds what the host has, starts machines with that, and installs the rest for you from **Host Setup** in the window or with `vcube host fix --all`:

| Part | Gives machines | Without it |
|---|---|---|
| QEMU 10.1 or later | The CUBE device, so the guest agent | QEMU before 10.1 runs machines without the guest agent |
| `qemu-img` | New disks, snapshots, copies | Machines get no new disks |
| virglrenderer and QEMU's OpenGL modules | 3D graphics (and Vulkan, with virglrenderer 1.0) in Linux guests | The Basic display |
| OVMF / edk2 | UEFI and Secure Boot | x86-64 machines boot with BIOS |
| `swtpm` | A TPM 2.0 (Windows 11 requires one) | No TPM |
| `passt` | Fast user-mode networking | QEMU's slower slirp, when QEMU has it |
| QEMU's PipeWire or PulseAudio module | Sound | Muted guests |
| Membership of the `kvm` and `render` groups | KVM, and the GPU for 3D | Emulation, and no 3D |

Fixes go through PackageKit (`pkcon`) when it is installed, else through your distribution's package manager with pkexec; either asks for your password through the desktop. The window shows the command for each fix, to run by hand instead.

When a host has several QEMU builds (the distribution's and Homebrew's, say), VirtualCUBE starts each machine with the one that gives it the most: a machine with 3D graphics runs on the QEMU that has virglrenderer.

## Installing a release

Each [release](https://github.com/nercone-labs/virtualcube/releases) has an archive per architecture (`virtualcube-VERSION-x86_64-linux.tar.xz` and `virtualcube-VERSION-aarch64-linux.tar.xz`), which holds the guest tools CD (`cube-guest-tools.iso`) too; the CD is also attached on its own.

```sh
tar xf virtualcube-*-x86_64-linux.tar.xz
cd virtualcube-*/
sudo sh install.sh
```

Archives of 0.1.0 and earlier lack the CD: put `cube-guest-tools.iso` from the same release beside `install.sh` before running it, or later into `/usr/local/share/virtualcube/`.

This installs into `/usr/local`:

| File | |
|---|---|
| `bin/virtualcube` | The window |
| `bin/vcube` | The command line |
| `libexec/virtualcube/vcubed` | The engine, which the window and `vcube` start when they need it |
| `libexec/virtualcube/vcube-helper` | The root helper (see below) |
| `lib/systemd/user/vcubed.service`, `vcubed.socket` | The engine as a user service (optional) |
| `share/applications/dev.nercone.VirtualCUBE.desktop` | The application menu entry |
| `share/icons/hicolor/scalable/apps/dev.nercone.VirtualCUBE.svg` | The icon |
| `share/bash-completion`, `share/zsh`, `share/fish` | Completions for `vcube` |
| `share/virtualcube/cube-guest-tools.iso` | The guest tools CD |
| `/usr/share/polkit-1/actions/dev.nercone.virtualcube.policy` | Lets the helper run as root after you authenticate |

The window needs Qt 6.5 or later, Kirigami and Kirigami Addons (KF6) at run time; the release's window is built on Fedora, so on an older distribution build it from source (below) or use the command line.

Options:

- `--prefix /usr` installs somewhere other than `/usr/local`.
- Running `install.sh` again updates an installation.
- `--uninstall` removes everything it installed. Your machines stay in `~/.local/share/virtualcube`.
- `DESTDIR=/tmp/pkg sh install.sh --prefix /usr` stages the files for a package, without root.

### The engine as a user service

The window and `vcube` start the engine when it is not running; it then exits once no client is connected and no machine runs. To keep it for the whole session instead, and start the machines marked **Start with the engine** when you log in:

```sh
systemctl --user enable --now vcubed.socket vcubed.service
```

Either way, machines keep running when the window closes. When the session ends, the engine shuts its machines down (turning off those that take longer than a minute).

### The root helper

The engine runs as your user. Three things need root, and the helper does exactly those, after polkit asks for your password:

- binding PCI devices to `vfio-pci` for passthrough, and giving them back to their drivers afterwards;
- reserving huge pages;
- creating a multiqueue tap device on a bridge.

The helper checks every argument. It refuses bridges, system devices, the GPU the host booted on, and storage controllers with a mounted disk behind them.

## Building from source

The engine, the command line, the helper and the guest agent are Rust: you need Rust (the version in `rust-version` of `Cargo.toml`, or newer), and nothing else.

```sh
cargo build --release
target/release/vcube host            # starts target/release/vcubed
```

The window is C++ with Qt and Kirigami. You need CMake, a C++20 compiler, Qt 6.5 or later (Base, Declarative, Tools for its translations) and Kirigami:

```sh
# Fedora
sudo dnf install cmake ninja-build gcc-c++ qt6-qtbase-devel qt6-qtdeclarative-devel qt6-qttools-devel \
    qt6-linguist kf6-kirigami-devel kf6-kirigami-addons
# Debian 13, Ubuntu 25.04 and later
sudo apt install cmake ninja-build g++ qt6-base-dev qt6-declarative-dev qt6-tools-dev qt6-l10n-tools \
    libkirigami-dev qml6-module-org-kde-kirigami qml6-module-org-kde-kirigamiaddons-formcard
# Arch Linux
sudo pacman -S cmake ninja qt6-base qt6-declarative qt6-tools kirigami kirigami-addons

cmake -S gui -B build/gui -G Ninja -DCMAKE_BUILD_TYPE=Release
cmake --build build/gui
VCUBED=target/release/vcubed build/gui/virtualcube
```

`VCUBED` tells the window and `vcube` where the engine is; installed, they find it in `libexec/virtualcube`. The helper only works through pkexec once the polkit policy names its path, so for passthrough, install with `install.sh` or adapt the policy in `packaging/linux/`.

To use the guest tools CD with a build from source, put `cube-guest-tools.iso` in `/usr/local/share/virtualcube/`, `/usr/share/virtualcube/`, or point `VCUBE_TOOLS_ISO` at it. [guest-tools.md](guest-tools.md) explains how to build the guest tools.

## Files VirtualCUBE keeps

| Path | |
|---|---|
| `~/.local/share/virtualcube/machines/<id>/` | Each machine: `vm.toml`, its disks, its UEFI variables, TPM state, snapshots' UEFI variables, and QEMU's log of the last runs (`logs/`) |
| `~/.config/virtualcube/engine.toml` | The engine's settings ([configuration.md](configuration.md#the-engine-enginetoml)) |
| `~/.config/nercone/virtualcube.conf` | The window's size |
| `~/.local/state/virtualcube/engine.log` | The engine's log (the previous run's in `engine.log.1`) |
| `~/.cache/virtualcube/` | What each QEMU was built with, found by running it once. Safe to delete |
| `$XDG_RUNTIME_DIR/virtualcube/` | The engine's socket, and the sockets and screen of each running machine |
