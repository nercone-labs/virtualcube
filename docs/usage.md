# Using VirtualCUBE

## Install

From a release: unpack `virtualcube-VERSION-ARCH-linux.tar.xz`, download `cube-guest-tools.iso` from the same release into it, and run:

```sh
sudo sh install.sh                 # into /usr/local
sudo sh install.sh --prefix /usr   # or elsewhere
```

This installs `virtualcube`, its helper (`libexec/virtualcube/vcube-helper`), the desktop entry, the polkit policy that lets the helper run as root after you authenticate, and the guest tools CD. Install QEMU (10.1 or later), `qemu-img`, OVMF, `swtpm` and `passt` from your distribution, and add yourself to the `kvm` group.

From source: `cargo build --release`, then run `target/release/virtualcube`. The helper is found beside the executable.

## Machines

**New machine** asks for a name, the system (Linux, Windows, Other), CPUs, memory, the size of the disk, and an installer ISO. The system picks the defaults:

| | Linux | Windows |
|---|---|---|
| Firmware | UEFI | UEFI with Secure Boot and a TPM 2.0 |
| Disk | virtio-blk | NVMe (in every installer) |
| Network | virtio-net | e1000e (in every installer) |
| GPU | virtio-gpu with 3D and Vulkan | basic (or passthrough) |
| Sound | virtio-sound | Intel HD Audio |

Machines live in `~/.local/share/virtualcube/machines/<id>/`: `vm.toml`, the disks, the UEFI variables and the TPM state. `vm.toml` can be edited by hand while the machine is stopped; unknown keys are refused.

## Performance settings

- **Virtual CPUs and pinning.** Pinning gives each virtual CPU a host CPU of its own (the last ones of the host), which steadies latency for games and audio. `cpu.emulator_pin` in `vm.toml` moves QEMU's I/O threads elsewhere.
- **Huge pages.** Reserve them first (`echo N | sudo tee /proc/sys/vm/nr_hugepages`, N = memory in MiB / 2), then turn them on.
- **Network.** "User" uses passt: no privileges, NAT. "Bridge" puts the machine on `virbr0` with vhost-net. For multiqueue vhost-net on your own bridge, let the helper create a tap (`vcube-helper tap vcube0 BRIDGE QUEUES` through pkexec) and set `network.mode = { type = "tap", ifname = "vcube0" }`.

## Graphics

- **3D (virtio-gpu).** The host GPU renders for the guest. Linux guests get OpenGL, Vulkan through Mesa's Venus, and OpenCL through Rusticl (the guest tools set `RUSTICL_ENABLE=zink`). Needs a QEMU built with virglrenderer 1.0 or later.
- **Passthrough.** Turn on a GPU (and its audio function, which shares its IOMMU group) under *PCI passthrough*, then choose *Passthrough*. When the machine starts, the helper binds them to vfio-pci; the guest installs the GPU's own driver and has Direct3D 11/12, Vulkan, OpenCL, HIP/ROCm or CUDA as that driver offers. With the guest agent installed, the screen shows in VirtualCUBE's window (captured by the agent into the CUBE device's shared memory, up to 120 frames a second), and keyboard and mouse go back through the agent. An SR-IOV virtual function (Intel Xe, AMD MxGPU) shows as `(SR-IOV VF)` and is passed through the same way.
- **Screen.** *In this window* shows the guest in VirtualCUBE; *QEMU window* opens QEMU's own GTK window with OpenGL, which shows virtio-gpu without copying frames; *None* is for servers and GPUs with their own monitor.

## Devices

- **USB.** Tick a device to pass it through, also while the machine runs.
- **Microphone.** The host's default PipeWire source.
- **Camera.** Choose a host camera: the CUBE device carries its frames (MJPEG or YUYV) to the Linux guest agent, which shows them as *VirtualCUBE Camera* (v4l2loopback). For Windows guests, pass the camera through as USB.

## The guest agent

Keep *Attach the Guest Tools CD* on and install the tools in the guest ([guest-tools.md](guest-tools.md)). VirtualCUBE then shows the guest's system, addresses and GPU APIs, shares the clipboard, resizes the guest with the window, keeps its clock in step, shuts it down cleanly, and tunes its network queues.
