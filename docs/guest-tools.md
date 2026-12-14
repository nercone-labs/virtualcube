# Guest tools

The guest tools put the **guest agent** into a machine. The agent talks to VirtualCUBE through the CUBE device and gives the machine:

| | Linux | Windows |
|---|---|---|
| Guest information: system, host name, addresses, GPU and its APIs | ✓ | ✓ |
| Shared clipboard (text) | ✓ Wayland and X11 | ✓ |
| Screen follows the window | ✓ X11 via xrandr; Wayland compositors do it themselves | ✓ needs a display driver (see below) |
| Clock kept in step with the host | ✓ | ✓ |
| Shut down, restart, suspend and lock from VirtualCUBE | ✓ | ✓ |
| Network load spread over the guest's CPUs | ✓ | NetKVM does it by itself |
| Screen of a passed-through GPU shown in VirtualCUBE | – | ✓ |
| The host's camera | ✓ | – (pass the camera through as USB) |

VirtualCUBE attaches the guest tools CD (`cube-guest-tools.iso`, label `CUBE_TOOLS`) to its machines, as long as **Attach the Guest Tools CD** is on and the ISO is installed (see [install.md](install.md)). It holds:

```
linux/     cube-agent-x86_64, cube-agent-aarch64, install.sh and its files
windows/   VirtualCUBE-GuestTools-x64.msi, install.ps1, driver.ps1, cube-agent.exe, driver/
```

## Windows

Run `windows\VirtualCUBE-GuestTools-x64.msi` from the CD. It installs:

- **cubepci**, the driver of the CUBE device. It maps the device's shared memory for the agent and passes its interrupts on. Only LocalSystem and Administrators can open the device.
- **CubeAgent**, a service running as LocalSystem. It keeps a helper running in the console session for the clipboard, display modes, input and screen capture. The helper runs as SYSTEM, so it also works on the sign-in, lock and UAC screens.

Without Windows Installer, run `windows\install.ps1` as Administrator; `install.ps1 -Uninstall` removes the tools. Both remove the driver from the driver store when uninstalling.

### Test signing

Until the driver goes through Microsoft's attestation signing, releases are test-signed with a certificate made for each build, and Windows loads the driver only when it was started with test signing on. Secure Boot keeps test signing off, so a Windows machine needs, before the guest tools:

1. **Secure Boot off**: turn off **Secure Boot** when creating the machine, or later in its settings (Firmware and security) while it is shut down. Windows 11's installer checks for Secure Boot, so it may be simplest to install Windows with it on and turn it off afterwards; Windows 11 runs without it.
2. **Test signing on**: in the guest, run `bcdedit /set testsigning on` as Administrator and restart. Windows then shows "Test Mode" in a corner of the desktop.

The MSI checks this and refuses to install, saying what to do, when test signing is off. It trusts the build's certificate itself (in the Root and TrustedPublisher stores of the machine) and removes it again when the tools are uninstalled; `install.ps1` does the same through `driver.ps1`.

### Screen size

With the **Basic** GPU, Windows has a single display mode (1920×1080 unless set otherwise), so the screen cannot follow the window. More display modes come with a display driver: virtio-win's `viogpudo` with virtio-gpu, or a passed-through GPU's own driver.

### Other drivers

Windows has no drivers for virtio devices. Install the [virtio-win drivers](https://github.com/virtio-win/virtio-win-pkg-scripts) before switching the disk or network adapter to virtio.

## Linux

Run the installer from the CD as root:

```sh
sudo sh /run/media/$USER/CUBE_TOOLS/linux/install.sh
```

It installs:

- `cube-agent`, a static binary that runs on every distribution;
- `cube-agent.service`, a systemd service that owns the device;
- a session helper, started with the desktop, for the clipboard and the screen size;
- from the distribution: Mesa's Vulkan and OpenCL drivers, `wl-clipboard` or `xclip`, `ethtool` and `v4l2loopback` (`--no-packages` skips these);
- a setting that loads `uio_pci_generic` at boot, for the device's interrupts.

No kernel module of VirtualCUBE's own is needed. Running `install.sh` again updates the tools; `install.sh --uninstall` removes them.

Useful commands:

- `cube-agent status` shows whether the device is there and what it offers.
- `cube-agent probe` exits with 0 when the device is there. The systemd unit uses it to stay inactive on machines without one.
- Without systemd, start `cube-agent service` as root at boot.

### Privacy

Every local user may connect a session helper to the service, since the guest's users share one clipboard. The service passes on to the host only what a helper is meant to send: clipboard text and images, and on Windows, captured frames and cursor shapes. Clipboard text over about 256 KiB is cut to fit one message.

## Building the guest tools

**Linux agent.** A static binary, built for musl:

```sh
rustup target add x86_64-unknown-linux-musl
cargo build --release -p cube-agent --target x86_64-unknown-linux-musl
```

**Windows agent, driver and MSI.** On Windows, with Visual Studio 2026 (C++ workload) and the .NET SDK, from the repository root:

```powershell
cargo build --release -p cube-agent
nuget restore guest\windows\driver\packages.config -PackagesDirectory guest\windows\driver\packages
msbuild guest\windows\driver\cubepci.vcxproj /p:Configuration=Release /p:Platform=x64
dotnet tool install --global wix --version 6.0.2
wix extension add --global WixToolset.Util.wixext/6.0.2
```

The Windows Driver Kit comes from NuGet and need not be installed. The MSI is then built as in `.github/workflows/windows-guest.yml`.

**The CD.** `.github/scripts/make-guest-tools-iso.sh cube-guest-tools.iso STAGING` makes the ISO from a folder with `linux/` and `windows/` laid out as above; see the `guest-tools` job of `.github/workflows/release.yml`.
