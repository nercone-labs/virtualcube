# Troubleshooting

## Where to look

**VirtualCUBE's log** goes to standard error. Start it from a terminal to see it, with more detail if needed:

```sh
RUST_LOG=debug virtualcube
```

The log records the full QEMU command line of every machine it starts, what each machine started without, and messages from the guest agent.

**When a machine fails to start**, the notification includes the last lines QEMU (or passt, or swtpm) printed. While a machine runs, QEMU's own output is in `$XDG_RUNTIME_DIR/virtualcube/<id>/qemu.log`; the directory is removed when the machine stops.

**The Host page** shows what VirtualCUBE found on this computer: KVM, the IOMMU, QEMU's version and optional parts, swtpm, passt, GPUs, and so on. Press **F5** to look again after installing something.

## Common problems

### "/dev/kvm cannot be opened"

Virtualization is off in the firmware, or you are not in the `kvm` group. Turn on Intel VT-x or AMD-V in the firmware settings, run `sudo usermod -aG kvm "$USER"`, and log out and back in.

### A machine starts without 3D, a TPM, Secure Boot…

VirtualCUBE starts machines with what the host has and says what it left out (see [guide.md](guide.md#when-the-host-lacks-something)). Install what the notification names. For 3D, also check that you are in the `render` group and that your distribution's QEMU is built with OpenGL (virglrenderer).

If you installed something and VirtualCUBE still does not see it in QEMU, delete `~/.cache/virtualcube/` so QEMU is examined again.

### The guest agent does not connect

- The machine needs the CUBE device: QEMU 10.1 or later, and **CUBE device** turned on in the Guest agent settings. The Host page shows whether QEMU has vfio-user.
- **Windows**: the driver is test-signed; follow [the test signing steps](guest-tools.md#test-signing). In Device Manager, the device should appear under *System devices* as *VirtualCUBE CUBE Device* without a warning sign.
- **Linux**: check `systemctl status cube-agent` and `cube-agent status` in the guest. The session helper starts with the desktop; log out and back in after installing.

### The guest's screen does not follow the window

This needs the guest agent, **Resize the screen with the window** in the Guest agent settings, and a display driver with several modes. Windows with the Basic GPU has only one mode; see [guest-tools.md](guest-tools.md#screen-size).

### Keys type the wrong characters

Keys reach the guest as physical keys, so set the guest's keyboard layout to the keyboard you have. If special keys (such as the Japanese 半角/全角 or ろ keys) are wrong, set the host's layout in the Preferences instead of **Detect**.

### The machine has no network

With the default **User** mode, VirtualCUBE starts passt for each adapter; check that `passt` is installed. If the guest shows the adapter but gets no address, look at the log for passt's messages. Windows guests using virtio-net need the virtio-win NetKVM driver.

### PCI passthrough fails

- "PCI passthrough needs the IOMMU": turn on VT-d or AMD-Vi in the firmware and add `intel_iommu=on` or `amd_iommu=on` to the kernel command line.
- "shares its IOMMU group with …": pass the named device through as well, or move the card to another slot.
- The helper refuses the device: it will not take bridges, system devices, the GPU the host booted on, or a storage controller with a mounted disk behind it.
- "is a GPU in use by …": programs still have the GPU open, often the desktop itself, which may open every GPU. Close them, or configure the desktop to use only the host's GPU (for KWin, `KWIN_DRM_DEVICES=/dev/dri/card0`), and try again. Taking a GPU away from a program that uses it could crash it.
- "is in use" for a storage controller: a disk behind it is mounted, used as swap, or part of a RAID, LVM, ZFS or btrfs volume.
- The password prompt never appears: a polkit agent must be running in your session, and the helper must be installed with `install.sh` (the policy names its path).

### "This machine is already running in another VirtualCUBE"

Another VirtualCUBE, possibly of another user session, runs it. Each machine runs in one VirtualCUBE at a time, so its disks are never opened twice.

### A machine is missing from the library

Its `vm.toml` could not be read, or its directory is not named after its `id`. The log says which and why. The previous version of the configuration is in `vm.toml.bak`.

### The desktop shows a crash report for QEMU

VirtualCUBE 0.0.1 used QEMU's own passt back end (`-netdev passt`), and QEMU 11.1 crashes with it while shutting down, even when the guest ran fine. VirtualCUBE now starts passt itself, and QEMU exits cleanly. If you still see a crash report for `qemu-system-*`, please report it with the output of `coredumpctl info qemu-system-x86_64`.

## Reporting a problem

Open an issue at <https://github.com/nercone-labs/virtualcube/issues> with:

- VirtualCUBE's version (`virtualcube --version`), your distribution, and QEMU's version;
- what you did and what happened;
- the log from `RUST_LOG=debug virtualcube`, and for a failed start the notification's text.
