# Guest tools

VirtualCUBE attaches the guest tools CD (`cube-guest-tools.iso`) to its machines. It holds the guest agent and its installers:

```
linux/    cube-agent-x86_64, cube-agent-aarch64 (static), install.sh and its files
windows/  VirtualCUBE-GuestTools-x64.msi, install.ps1, cube-agent.exe, driver/
```

## Windows

Run `windows\VirtualCUBE-GuestTools-x64.msi`. It installs:

- **cubepci**, the driver of the CUBE device (KMDF). It maps the device's shared memory into the agent and passes its interrupts on; the device is open to LocalSystem and Administrators only.
- **CubeAgent**, a service running as LocalSystem. It keeps a helper running in the console session (as SYSTEM, so it also reaches the UAC and lock screens) for the clipboard, display modes, input, and screen capture with DXGI Desktop Duplication.

Without Windows Installer, run `windows\install.ps1` as Administrator (`-Uninstall` removes).

For Windows guests also install the virtio drivers ([virtio-win](https://github.com/virtio-win/virtio-win-pkg-scripts)) if you switch the disk or network to virtio.

**Building.** On Windows with Visual Studio 2026 (C++ workload) and the .NET SDK, from the repository root:

```powershell
cargo build --release -p cube-agent
nuget restore guest\windows\driver\packages.config -PackagesDirectory guest\windows\driver\packages
msbuild guest\windows\driver\cubepci.vcxproj /p:Configuration=Release /p:Platform=x64
dotnet tool install --global wix --version 6.0.2
wix extension add --global WixToolset.Util.wixext/6.0.2
```

The WDK comes from NuGet, so it need not be installed. The MSI is then built as in `.github/workflows/windows-guest.yml`.

**Signing.** Release builds of `cubepci.sys` must be signed through Microsoft's attestation signing to load on a normal Windows. Builds from CI are test-signed with a certificate made for each build. To use one: turn Secure Boot off for the machine, run `bcdedit /set testsigning on` in the guest and reboot, and trust the certificate before installing (as Administrator, in the folder with the driver):

```powershell
$cert = (Get-AuthenticodeSignature driver\cubepci.cat).SignerCertificate
foreach ($store in 'Root', 'TrustedPublisher') {
  $s = New-Object Security.Cryptography.X509Certificates.X509Store($store, 'LocalMachine')
  $s.Open('ReadWrite'); $s.Add($cert); $s.Close()
}
```

**The display size.** With the Basic GPU, Windows has one display mode (the one the firmware set, 1920×1080 by default), so the screen does not follow the window. Display modes come with a display driver: virtio-gpu with virtio-win's `viogpudo`, or a passed-through GPU.

## Linux

```sh
sudo sh /run/media/$USER/CUBE_TOOLS/linux/install.sh
```

It installs `cube-agent` (static, for every distribution), a systemd service (`cube-agent.service`) that owns the device, and a session helper started with the desktop for the clipboard and the display size. It also installs Mesa's Vulkan and OpenCL drivers, `wl-clipboard`/`xclip`, `ethtool` and `v4l2loopback` from the distribution (`--no-packages` skips them), and loads `uio_pci_generic` for the device's interrupts. `--uninstall` removes everything.

No kernel module of VirtualCUBE's own is needed: the agent maps the device's BARs through sysfs, and `uio_pci_generic` delivers its interrupts.

`cube-agent status` shows whether the device is there and what it offers.

## What the agent does

| | Linux | Windows |
|---|---|---|
| Guest information (system, host name, addresses) | ✓ | ✓ |
| GPU APIs (Vulkan, OpenGL, OpenCL, HIP, CUDA, Direct3D, VA-API) | ✓ | ✓ |
| Clipboard (text) | ✓ (Wayland and X11) | ✓ |
| Display follows the window | ✓ (X11 through xrandr; Wayland compositors by themselves) | ✓ (closest display mode; needs a display driver, see above) |
| Clock | ✓ | ✓ |
| Shut down, reboot, suspend, lock | ✓ | ✓ |
| Network queues | ✓ (ethtool, RPS) | NetKVM does it by itself |
| Screen capture and input (passed-through GPU) | – | ✓ |
| Host camera | ✓ (v4l2loopback) | – (pass the camera through as USB) |
