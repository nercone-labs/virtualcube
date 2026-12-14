# Troubleshooting

## Where to look

**The engine's log** is `~/.local/state/virtualcube/engine.log` (the previous run's is `engine.log.1`; `vcube engine log` prints the path). It records the QEMU builds found, the full QEMU command line of every machine it starts and with which QEMU, what each machine started without, and messages from the guest agent. For more detail, stop the engine and start it by hand:

```sh
vcube engine stop
VCUBE_LOG=debug /usr/local/libexec/virtualcube/vcubed
```

With the user service, the log also goes to the journal: `journalctl --user -u vcubed`.

**QEMU's own output** of a machine's current or last run is in `logs/qemu.log` in its directory: the **Log** tab, or `vcube log VM`. When a machine fails to start, the error also shows the last lines QEMU (or passt, or swtpm) printed.

**Host Setup** (or `vcube host`) shows what VirtualCUBE found: KVM, the IOMMU, every QEMU with its version and optional parts, swtpm, passt, firmware, GPUs. **Check again** looks again after you installed something.

**The command line a machine would start with**: `vcube cmdline VM`, or **Show the QEMU command line** in its Advanced settings.

## Common problems

### The window says "Connecting to the VirtualCUBE engine" and stays

The window starts `vcubed` from `libexec/virtualcube` beside it, from `/usr/libexec/virtualcube`, or from `PATH`; `VCUBED=/path/to/vcubed` names it. If an engine is still shutting its machines down (after a logout, say), the new one waits for it. The engine's log says why it stopped.

### Machines run very slowly; "software emulation"

There is no KVM: virtualization is off in the firmware, or you are not in the `kvm` group. Turn on Intel VT-x or AMD-V in the firmware settings; for the group, **Fix** it in Host Setup (`vcube host fix kvm`) and log out and back in.

### A machine starts without 3D, a TPM, Secure Boot…

VirtualCUBE starts machines with what the host has and says what it left out (see [guide.md](guide.md#when-the-host-lacks-something)). The setting stays as you chose it: install the part from Host Setup (`vcube host fix 3d`) and start the machine again.

For 3D, VirtualCUBE needs a QEMU with virglrenderer and the egl-headless display, and a GPU render node you can open. Distributions package these as QEMU modules; Host Setup installs them for your distribution. When several QEMU builds are installed, a 3D machine runs on the one that has them: `vcube show VM` says which.

If you installed something and VirtualCUBE still does not see it, delete `~/.cache/virtualcube/` so every QEMU is examined again.

### The guest agent does not connect

- The machine needs the CUBE device: a QEMU 10.1 or later, and **CUBE device** turned on in its Guest integration settings. Host Setup shows whether a QEMU has vfio-user.
- **Windows**: the driver is test-signed; follow [the test signing steps](guest-tools.md#test-signing). In Device Manager, the device should appear under *System devices* as *VirtualCUBE CUBE Device* without a warning sign.
- **Linux**: check `systemctl status cube-agent` and `cube-agent status` in the guest. The session helper starts with the desktop; log out and back in after installing.

### The guest's screen does not follow the window

This needs **Resize the guest** below the screen, the guest agent with **Fit the guest's screen to the window** in its settings, and a display driver with several modes. Windows with the Basic GPU has only one mode; see [guest-tools.md](guest-tools.md#screen-size).

### Keys type the wrong characters

Keys reach the guest as physical keys, so set the guest's keyboard layout to the keyboard you have.

### The machine has no network

With the default **User** mode, VirtualCUBE starts passt for each adapter; Host Setup says whether it is installed (else QEMU's slower slirp is used). Windows guests using virtio-net need the virtio-win NetKVM driver.

### PCI passthrough fails

- "PCI passthrough needs the IOMMU": turn on VT-d or AMD-Vi in the firmware and add `intel_iommu=on` or `amd_iommu=on` to the kernel command line.
- "shares its IOMMU group with …": pass the named device through as well, or move the card to another slot.
- The helper refuses the device: it will not take bridges, system devices, the GPU the host booted on, or a storage controller with a mounted disk behind it.
- "is a GPU in use by …": programs still have the GPU open, often the desktop itself, which may open every GPU. Close them, or configure the desktop to use only the host's GPU (for KWin, `KWIN_DRM_DEVICES=/dev/dri/card0`), and try again.
- The password prompt never appears: a polkit agent must be running in your session, and the helper must be installed with `install.sh` (the policy names its path).

### "This machine is already running in another VirtualCUBE"

Another engine (of another session, or started with another `VCUBE_SOCKET`) runs it. Each machine runs in one engine at a time, so its disks are never opened twice.

### A machine is listed as broken

Its `vm.toml` could not be read, or its directory is not named after its `id`. The library and `vcube list` say why. The previous version of the configuration is in `vm.toml.bak`; `vcube edit VM` checks a configuration before saving it.

## Reporting a problem

Open an issue at <https://github.com/nercone-labs/virtualcube/issues> with:

- VirtualCUBE's version (`vcube --version`), your distribution, and `vcube host`;
- what you did and what happened;
- the engine's log, and for a machine that failed, `vcube log VM`.
