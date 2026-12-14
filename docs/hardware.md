# Hardware and performance

## Graphics

Choose the GPU on the **Graphics and screen** page of a machine's settings.

**Basic** is a 2D framebuffer every guest can drive. Windows guests start with it, because virtio-gpu has no 3D driver for Windows. With Basic, Windows has a single display mode (1920×1080 unless set otherwise), so its screen cannot follow the window. More display modes need a display driver: virtio-win's `viogpudo`, or a passed-through GPU.

**3D (virtio-gpu)** lets the host's GPU render for the guest. Linux guests get OpenGL through virgl, Vulkan through Mesa's Venus driver, and OpenCL through Rusticl on Zink (the Linux guest tools set `RUSTICL_ENABLE=zink`). It needs a QEMU built with virglrenderer; Vulkan needs QEMU 9.2 and virglrenderer 1.0 or later, and host memory for the GPU (`gpu.hostmem_mib`, 4 GiB by default).

**Passthrough** gives the guest a real GPU, with every API its driver has: Direct3D 11 and 12, Vulkan, OpenGL, OpenCL, CUDA, HIP/ROCm. To set it up:

1. Turn on the GPU on the **Passthrough** page. Turn on its audio function too: it shares the GPU's IOMMU group, and every device of a group must go to the guest together.
2. Choose **Passthrough** as the GPU on **Graphics and screen**.
3. Start the machine. VirtualCUBE asks for your password and binds the devices to `vfio-pci`. They stay there after the machine stops; to give them back to their host drivers, run `pkexec /usr/local/libexec/virtualcube/vcube-helper vfio-unbind 0000:01:00.0 0000:01:00.1` (with your devices' addresses) or reboot.
4. Install the GPU's own driver in the guest.

With the guest agent installed in a Windows guest, the passed-through GPU's screen shows in VirtualCUBE's window: the agent captures it (up to 120 frames a second) into the CUBE device's shared memory, and keyboard and mouse go back through the agent. Without the agent, connect a monitor to the GPU.

An SR-IOV virtual function (Intel Xe, AMD MxGPU) shows up as `(SR-IOV VF)` and is passed through the same way. The GPU the host booted on cannot be passed through, since the host's console needs it.

### Where the screen is shown

The **Screen** setting decides where the guest's screen appears:

- **Here** shows it in the machine's Screen tab.
- **QEMU window** opens QEMU's own GTK window with OpenGL. It shows virtio-gpu's output without copying frames, which is the fastest way to show 3D, but VirtualCUBE's screen features (scaling, the toolbar, the headset view) are not available there.
- **None** shows nothing: for servers, and GPUs with their own monitor.

## PCI passthrough

Any PCI device can be passed through on the **Passthrough** page: a USB controller, a network card, an NVMe drive. Requirements:

- The IOMMU is on, in the firmware and with `intel_iommu=on` or `amd_iommu=on` on the kernel command line.
- Every device in the device's IOMMU group is passed through as well. The Passthrough page shows each device's group; a machine that leaves out a device of a group does not start, and says which device is missing.

The root helper refuses devices the host cannot do without: bridges, system peripherals, memory and SMBus controllers, the boot GPU, and storage controllers with a mounted file system or active swap behind them.

## USB

Switch a USB device on under **Passthrough** to give it to the guest. This works while the machine runs too. A device is matched by its vendor and product ID, whichever port it is in; in `vm.toml` it can be matched by port instead (see [configuration.md](configuration.md)).

## Sound and microphone

Sound goes to the host's sound server through the audio back end chosen in the settings (PipeWire by default). If QEMU was built without it, VirtualCUBE uses another one QEMU has: PipeWire, PulseAudio, then ALSA. The guest's streams are named "VirtualCUBE *machine name*" in the mixer. **Microphone** gives the guest the host's default input.

Linux guests get virtio-sound (QEMU 8.2 and later). Windows and other guests get Intel HD Audio, which has a driver in every Windows.

## Camera

Choose a host camera (`/dev/video*`) on the **Sound, firmware and camera** page. The CUBE device carries its frames (MJPEG or YUYV) to the Linux guest agent, which shows them as a camera named *VirtualCUBE Camera* (through `v4l2loopback`). The host keeps the camera, so it can still be used there.

Windows guests do not have this yet: pass the camera through as a USB device instead.

## Networking

Each network adapter has a mode:

- **User** (the default) needs no privileges. The guest is behind NAT and reaches the network with the host's addresses, through [passt](https://passt.top). VirtualCUBE starts one passt per adapter and connects QEMU to it. Without passt, QEMU's slirp is used, which is slower.
- **Bridge** puts the guest on a host bridge (such as libvirt's `virbr0`) through QEMU's setuid bridge helper, with vhost-net. The bridge helper needs `/etc/qemu/bridge.conf` to allow the bridge (`allow virbr0`). QEMU then runs without its seccomp sandbox, which would keep the bridge helper from working.
- **Tap** uses an existing tap device, with multiqueue vhost-net: the fastest. Let the root helper create one on your bridge, owned by you:

  ```sh
  pkexec /usr/local/libexec/virtualcube/vcube-helper tap vcube0 br0 4
  ```

  and set the adapter's mode in `vm.toml`: `mode = { type = "tap", ifname = "vcube0" }`.

The adapter model is **virtio-net** (fastest) or **Intel e1000e** (drivers in every Windows installer). With the guest agent, Linux guests spread the network load over their CPUs (queues and receive packet steering); on Windows, the virtio-win NetKVM driver does this by itself.

## Performance

**CPU pinning.** Pinning gives each virtual CPU a host CPU of its own (the last ones of the host), which steadies latency for games and audio. `cpu.pin` in `vm.toml` chooses the host CPUs; `cpu.emulator_pin` moves QEMU's I/O and emulator threads to others. For guests with SMT, set `cpu.threads = 2` and pin sibling host threads in pairs.

**Huge pages.** Guest memory on 2 MiB pages cuts TLB misses. Reserve them before turning them on, with N = memory in MiB ÷ 2:

```sh
echo N | sudo tee /sys/kernel/mm/hugepages/hugepages-2048kB/nr_hugepages
# or, through polkit:
pkexec /usr/local/libexec/virtualcube/vcube-helper hugepages N
```

The helper reserves at most three quarters of the host's memory. Machines with too few free huge pages start on ordinary memory.

**Preallocation** touches all guest memory at start, so the guest never waits for the host to fault a page in. Machines with PCI passthrough always preallocate (VFIO pins the memory anyway), and do not get a memory balloon.

**Disks.** virtio-blk with an I/O thread and one queue per virtual CPU (up to 16) is the fastest. The default cache mode (`none`) reads and writes with O_DIRECT, through io_uring when QEMU has it; `unsafe` ignores flushes and is for scratch disks only. With **discard** on, a qcow2 image shrinks when the guest frees space (TRIM).

## VR

The **VR** page of a machine's settings does two separate things.

### A headset for the guest

A guest that runs its own VR runtime (SteamVR, Meta Quest Link, Windows Mixed Reality) needs the headset hardware. **Pass VR hardware through** gives the guest, at every start, the headsets, controller receivers and Lighthouse dongles plugged into the host. VirtualCUBE recognizes Valve, HTC, Meta/Oculus, Windows Mixed Reality, Bigscreen and PlayStation VR hardware by USB ID.

The headset's displays are on a GPU's DisplayPort or HDMI output, so the guest drives them only through that GPU. VirtualCUBE finds which GPU each headset is connected to (from the display's EDID) and offers **Pass this GPU through**.

For steady tracking, pass a whole USB controller through as a PCI device instead of single USB devices, and pin the virtual CPUs.

### The guest's screen in a headset

With an OpenXR runtime on the host (Monado, WiVRn, ALVR or SteamVR, set as the active runtime), the headset button in the title bar, or **Show the screen in the headset at start**, shows the machine's screen as a large panel about 1.6 m in front of you. The panel stays in place in the room as you move. The runtime's compositor draws it at the headset's refresh rate; VirtualCUBE only updates it when the guest's screen changes. Keyboard and mouse still go through VirtualCUBE's window.

The OpenXR loader and Vulkan are loaded only when the view starts, so VirtualCUBE runs without them.

## AArch64 hosts

On AArch64, machines use QEMU's `virt` machine with UEFI (edk2-aarch64; there is no BIOS), a RAM framebuffer for the firmware's screen, and a USB keyboard. The x86-only parts (Hyper-V enlightenments, VGA, SMM, the PIT) are left out. AArch64 hosts have not been tested yet.
