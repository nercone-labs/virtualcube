# Using VirtualCUBE

## Install

From a release: unpack `virtualcube-VERSION-ARCH-linux.tar.xz`, download `cube-guest-tools.iso` from the same release into it, and run:

```sh
sudo sh install.sh                 # into /usr/local
sudo sh install.sh --prefix /usr   # or elsewhere
```

This installs `virtualcube`, its helper (`libexec/virtualcube/vcube-helper`), the desktop entry, the polkit policy that lets the helper run as root after you authenticate, and the guest tools CD. Install QEMU (10.1 or later), `qemu-img`, OVMF, `swtpm` and `passt` from your distribution, and add yourself to the `kvm` group.

From source: `cargo build --release`, then run `target/release/virtualcube`. The helper is found beside the executable.

## The window

The window is laid out like the Zed editor's. The title bar shows the machine of the active tab and its controls (start; or pause, reset, shut down, turn off, and show in a headset), and has a search box that opens the command palette. The dock on the left lists the machines, with a dot for each one's state, and below them the host. Tabs in the middle hold a machine's screen, its settings, the host's hardware, a new machine, or the welcome page. The status bar at the bottom says whether KVM and QEMU work, how many machines run, and whether an OpenXR runtime is there.

VirtualCUBE draws its own title bar. On a desktop that should draw it instead, start it with `VIRTUALCUBE_DECORATIONS=server`: the title bar then stays as a toolbar.

| Keys | |
|---|---|
| Ctrl+Shift+P or F1 | The command palette: every action, and every machine by name |
| Ctrl+N | New machine |
| Ctrl+Enter | Start the machine of the active tab (or show its screen) |
| Ctrl+, | Its settings |
| Ctrl+B | Show or hide the dock |
| Shift+Esc | Zoom: the active tab fills the window |
| Ctrl+W, Ctrl+Tab, Ctrl+Shift+Tab | Close, next and previous tab |
| F11 | Full screen |
| Ctrl+Q | Quit |

While a machine's screen has the keyboard, every key goes to the guest, these too. Ctrl+Alt+G gives the keyboard back to VirtualCUBE (the status bar says when the guest has it); Ctrl+Alt+P opens the palette, Ctrl+Alt+F switches full screen and Ctrl+Alt+Z zooms without leaving the guest. Click the screen to give it the keyboard again.

## Machines

**New machine** asks for a name, the system (Linux, Windows, Other), CPUs, memory, the size of the disk, and an installer ISO. The system picks the defaults:

| | Linux | Windows |
|---|---|---|
| Firmware | UEFI | UEFI with Secure Boot and a TPM 2.0 |
| Disk | virtio-blk | NVMe (in every installer) |
| Network | virtio-net | e1000e (in every installer) |
| GPU | virtio-gpu with 3D and Vulkan | basic (or passthrough) |
| Sound | virtio-sound | Intel HD Audio |

A machine's settings are grouped in pages, as in Zed's settings editor: Overview (and deleting it), Processor and memory, Graphics and display, Storage, Network, Devices and firmware, Passthrough, Guest agent, VR. They change while the machine is off; USB devices also while it runs.

### On hosts that lack something

A machine starts with what the host has. When the configuration asks for something this host or its QEMU lacks, VirtualCUBE leaves it out for this start, says so in a notification, and keeps the configuration as it is, so on a host that has it the machine gets it again:

| Missing | The machine starts with |
|---|---|
| vfio-user (QEMU before 10.1) | no CUBE device: no guest agent |
| virglrenderer, a render node, or egl-headless | the Basic GPU |
| QEMU 9.2 (Venus) | 3D without Vulkan |
| QEMU's GTK display | its screen in VirtualCUBE's window |
| Secure Boot firmware | UEFI without Secure Boot |
| any UEFI firmware (x86-64) | BIOS |
| swtpm | no TPM |
| enough free huge pages | ordinary pages |
| virtio-sound (QEMU before 8.2) | Intel HD Audio |
| passt | QEMU's slirp |

The Host tab lists what this computer has. On AArch64 hosts machines use QEMU's `virt` machine with UEFI (edk2-aarch64), a RAM framebuffer for the firmware's screen, and a USB keyboard.

Machines live in `~/.local/share/virtualcube/machines/<id>/`: `vm.toml`, the disks, the UEFI variables and the TPM state. `vm.toml` can be edited by hand while the machine is stopped; unknown keys are refused.

## Performance settings

- **Virtual CPUs and pinning.** Pinning gives each virtual CPU a host CPU of its own (the last ones of the host), which steadies latency for games and audio. `cpu.emulator_pin` in `vm.toml` moves QEMU's I/O threads elsewhere.
- **Huge pages.** Reserve them first (`echo N | sudo tee /proc/sys/vm/nr_hugepages`, N = memory in MiB / 2), then turn them on.
- **Network.** "User" uses passt: no privileges, NAT. "Bridge" puts the machine on `virbr0` with vhost-net. For multiqueue vhost-net on your own bridge, let the helper create a tap (`vcube-helper tap vcube0 BRIDGE QUEUES` through pkexec) and set `network.mode = { type = "tap", ifname = "vcube0" }`.

## Graphics

- **3D (virtio-gpu).** The host GPU renders for the guest. Linux guests get OpenGL, Vulkan through Mesa's Venus, and OpenCL through Rusticl (the guest tools set `RUSTICL_ENABLE=zink`). Needs a QEMU built with virglrenderer 1.0 or later.
- **Passthrough.** Turn on a GPU (and its audio function, which shares its IOMMU group) on the *Passthrough* settings page, then choose *Passthrough* as the GPU on *Graphics and display*. When the machine starts, the helper binds them to vfio-pci; the guest installs the GPU's own driver and has Direct3D 11/12, Vulkan, OpenCL, HIP/ROCm or CUDA as that driver offers. With the guest agent installed, the screen shows in VirtualCUBE's window (captured by the agent into the CUBE device's shared memory, up to 120 frames a second), and keyboard and mouse go back through the agent. An SR-IOV virtual function (Intel Xe, AMD MxGPU) shows as `(SR-IOV VF)` and is passed through the same way.
- **Screen.** *Here* shows the guest in the machine's Screen tab; *QEMU window* opens QEMU's own GTK window with OpenGL, which shows virtio-gpu without copying frames; *None* is for servers and GPUs with their own monitor.

## Devices

- **USB.** Switch a device on under *Passthrough* to pass it through, also while the machine runs.
- **Microphone.** The host's default PipeWire source.
- **Camera.** Choose a host camera: the CUBE device carries its frames (MJPEG or YUYV) to the Linux guest agent, which shows them as *VirtualCUBE Camera* (v4l2loopback). For Windows guests, pass the camera through as USB.

## The guest agent

Keep *Attach the Guest Tools CD* on and install the tools in the guest ([guest-tools.md](guest-tools.md)). VirtualCUBE then shows the guest's system, addresses and GPU APIs, shares the clipboard, resizes the guest with the window, keeps its clock in step, shuts it down cleanly, and tunes its network queues.

## VR

The VR page of a machine's settings does two different things.

**A headset for the guest.** A guest that runs its own VR runtime (SteamVR, Meta Quest Link, Windows Mixed Reality) needs the headset itself. *Pass VR hardware through* gives the guest, at every start, the headsets, controller receivers and Lighthouse dongles plugged into the host (VirtualCUBE knows Valve, HTC, Meta/Oculus, Windows Mixed Reality, Bigscreen and PlayStation VR hardware by their USB IDs). The headset's panels are on a GPU's DisplayPort or HDMI output, so the guest drives them only through that GPU: VirtualCUBE reads which GPU each headset is connected to (from its EDID) and offers *Pass this GPU through*. For tracking at a steady rate, give the guest a whole USB controller through PCI passthrough rather than single devices, and pin its virtual CPUs.

**The guest's screen in a headset.** With an OpenXR runtime on the host (Monado, WiVRn, ALVR or SteamVR, set as the active runtime), the headset button in the title bar, or *Show the screen in the headset at start*, shows the machine's screen as a large panel about 1.6 m in front of you, which stays in place in the room as you move. The runtime's compositor draws it, so it stays sharp at the headset's refresh rate; VirtualCUBE only copies the guest's screen into it when it changes. Keyboard and mouse still go through VirtualCUBE's window. The OpenXR loader and Vulkan are loaded when the view starts, so neither is needed to run VirtualCUBE.

