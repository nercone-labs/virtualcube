# Installation

## Requirements

**Hardware.** An x86-64 or AArch64 computer with hardware virtualization turned on in the firmware (Intel VT-x or AMD-V). PCI passthrough also needs the IOMMU (Intel VT-d or AMD-Vi) turned on in the firmware and on the kernel command line (`intel_iommu=on` or `amd_iommu=on`).

**Software.** Linux with KVM, and from your distribution:

| Package | Needed for | Without it |
|---|---|---|
| QEMU 10.1 or later (`qemu-system-x86_64` or `qemu-system-aarch64`) | Running machines | Nothing runs. QEMU before 10.1 runs machines without the CUBE device, so without the guest agent |
| `qemu-img` (often in `qemu-img` or `qemu-utils`) | Creating disks | New machines cannot get a disk |
| OVMF / edk2 (`edk2-ovmf`, `ovmf` or `edk2-aarch64`) | UEFI and Secure Boot | x86-64 machines boot with BIOS; AArch64 machines do not start |
| `swtpm` | A TPM 2.0 (Windows 11 requires one) | Machines start without a TPM |
| `passt` | User-mode networking | QEMU's built-in slirp is used, when QEMU has it |
| QEMU's OpenGL support (virglrenderer 1.0 or later for Vulkan) | 3D graphics in Linux guests | Machines use the basic 2D display |

QEMU's optional parts (virglrenderer, io_uring, the PipeWire, PulseAudio and ALSA audio drivers) are found when VirtualCUBE starts and used when present. The **Host** page in VirtualCUBE shows what your computer and QEMU have.

**Permissions.** Add yourself to the `kvm` group (to use `/dev/kvm`) and the `render` group (to use the GPU for 3D graphics), then log out and back in:

```sh
sudo usermod -aG kvm,render "$USER"
```

### On common distributions

```sh
# Fedora
sudo dnf install qemu-kvm qemu-img edk2-ovmf swtpm passt
# Debian, Ubuntu
sudo apt install qemu-system-x86 qemu-utils ovmf swtpm passt
# Arch Linux
sudo pacman -S qemu-full edk2-ovmf swtpm passt
```

Check that your distribution's QEMU is 10.1 or later (`qemu-system-x86_64 --version`).

## Installing a release

Each [release](https://github.com/nercone-labs/virtualcube/releases) has an archive per architecture (`virtualcube-VERSION-x86_64-linux.tar.xz` and `virtualcube-VERSION-aarch64-linux.tar.xz`) and the guest tools CD (`cube-guest-tools.iso`).

```sh
tar xf virtualcube-*-x86_64-linux.tar.xz
cd virtualcube-*/
# Put cube-guest-tools.iso from the same release here, then:
sudo sh install.sh
```

This installs into `/usr/local`:

| File | |
|---|---|
| `bin/virtualcube` | The application |
| `libexec/virtualcube/vcube-helper` | The root helper (see below) |
| `share/applications/dev.nercone.VirtualCUBE.desktop` | The application menu entry |
| `share/icons/hicolor/scalable/apps/dev.nercone.VirtualCUBE.svg` | The icon |
| `share/virtualcube/cube-guest-tools.iso` | The guest tools CD |
| `/usr/share/polkit-1/actions/dev.nercone.virtualcube.policy` | Lets the helper run as root after you authenticate |

Options:

- `--prefix /usr` installs somewhere other than `/usr/local`.
- Running `install.sh` again updates an installation.
- `--uninstall` removes everything it installed. Your machines stay in `~/.local/share/virtualcube`.
- `DESTDIR=/tmp/pkg sh install.sh --prefix /usr` stages the files for a package, without root.

At the end, the installer lists any of QEMU, `qemu-img`, `swtpm` and `passt` that are missing, and any of the `kvm` and `render` groups you are not in.

### The root helper

VirtualCUBE itself runs as your user. Three things need root, and the helper does exactly those, after polkit asks for your password:

- binding PCI devices to `vfio-pci` for passthrough, and giving them back to their drivers afterwards;
- reserving huge pages;
- creating a multiqueue tap device on a bridge.

The helper checks every argument. It refuses bridges, system devices, the GPU the host booted on, and storage controllers with a mounted disk behind them.

## Building from source

You need Rust (the version in `rust-version` of `Cargo.toml`, or newer) and the development files of `libxkbcommon`, `libxkbcommon-x11`, `wayland`, `vulkan`, `fontconfig`, `freetype`, `libxcb` and `libX11-xcb`:

```sh
# Fedora
sudo dnf install libxkbcommon-devel libxkbcommon-x11-devel wayland-devel vulkan-loader-devel \
    fontconfig-devel freetype-devel libxcb-devel libX11-devel
# Debian, Ubuntu
sudo apt install pkg-config libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libvulkan-dev \
    libfontconfig-dev libfreetype-dev libxcb1-dev libx11-xcb-dev
```

Then:

```sh
cargo build --release
target/release/virtualcube
```

Run from the build tree, VirtualCUBE finds the helper beside itself (`target/release/vcube-helper`). The helper only works through pkexec once the polkit policy names its path, so for passthrough, install with `install.sh` or adapt the policy in `packaging/linux/`.

To use the guest tools CD with a build from source, put `cube-guest-tools.iso` in `/usr/local/share/virtualcube/`, `/usr/share/virtualcube/`, or `share/virtualcube/` beside the directory of the executable. [guest-tools.md](guest-tools.md) explains how to build the guest tools.

## Files VirtualCUBE keeps

| Path | |
|---|---|
| `~/.local/share/virtualcube/machines/<id>/` | Each machine: `vm.toml`, its disks, its UEFI variables and TPM state |
| `~/.config/virtualcube/settings.toml` | VirtualCUBE's preferences |
| `~/.cache/virtualcube/` | What QEMU was built with, found by running it once. Safe to delete |
| `$XDG_RUNTIME_DIR/virtualcube/<id>/` | Sockets and logs of a running machine; removed when it stops |
