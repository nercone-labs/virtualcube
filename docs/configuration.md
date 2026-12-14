# Machine configuration (`vm.toml`)

Each machine's settings are kept in `~/.local/share/virtualcube/machines/<id>/vm.toml`. VirtualCUBE writes it whenever a setting changes, keeping the previous version as `vm.toml.bak`. Edit it with `vcube edit VM` (which checks it before saving), change one key with `vcube config VM KEY VALUE`, or edit the file by hand while the machine is stopped.

A setting the host cannot give (3D without virglrenderer, a TPM without swtpm…) is kept as it is: the machine starts without that part until the host has it ([guide.md](guide.md#when-the-host-lacks-something)).

The file is strict: an unknown key or an invalid value is an error, not ignored. A machine whose `vm.toml` cannot be read is left out of the library, and the log says why. Keys left out take the defaults below.

## Example

```toml
id = "5f0c6d4e-8d0b-4a5c-9a31-0e7f1c2b3a4d"
name = "Fedora"
os = "linux"

[cpu]
vcpus = 8
pin = [8, 9, 10, 11, 12, 13, 14, 15]

[memory]
size_mib = 16384
hugepages = true

[[disks]]
path = "disk0.qcow2"

[[network]]
mac = "52:54:00:5f:0c:6d"

[gpu]
mode = "virtio3d"
```

## Top level

| Key | Default | |
|---|---|---|
| `id` | (required) | The machine's UUID. The directory must be named after it |
| `name` | (required) | Shown in the library |
| `os` | `"linux"` | `"linux"`, `"windows"` or `"other"`. Windows gets Hyper-V enlightenments and a local-time clock |
| `cdroms` | `[]` | ISO images (or host drives such as `/dev/sr0`), attached as CD-ROMs in this order |
| `description` | `""` | A note, shown in the library |
| `autostart` | `false` | Start the machine when the engine starts: at login, with the engine's user service |

Paths of disks, CD-ROMs and option ROMs are relative to the machine's directory unless absolute, and must be valid UTF-8. With a TPM, the machine's directory may not contain a comma (swtpm cannot read one).

## `[cpu]`

| Key | Default | |
|---|---|---|
| `vcpus` | `4` | Virtual CPUs, 1 to 512 |
| `threads` | `1` | Threads per core; `vcpus` must be a multiple of it. `2` shows SMT siblings to the guest |
| `model` | `"host"` | QEMU's CPU model. `host` passes every host CPU feature through |
| `pin` | `[]` | Host CPUs to pin the virtual CPUs to, one per virtual CPU, in order |
| `emulator_pin` | `[]` | Host CPUs for QEMU's I/O and emulator threads |

## `[memory]`

| Key | Default | |
|---|---|---|
| `size_mib` | `8192` | Memory in MiB, at least 128 |
| `hugepages` | `false` | Back the memory with 2 MiB huge pages, which must be reserved first. `size_mib` must then be even |
| `prealloc` | `false` | Allocate all memory at start. Always on with PCI passthrough |
| `balloon` | `true` | A virtio balloon with free page reporting, so the host gets back memory the guest does not use. Left out with PCI passthrough |

## `[firmware]`

| Key | Default | |
|---|---|---|
| `kind` | `"uefi"` | `"uefi"` or `"bios"` (x86-64 only) |
| `secure_boot` | `false` (Windows: `true`) | Needs UEFI firmware with Secure Boot |
| `tpm` | `false` (Windows: `true`) | An emulated TPM 2.0, through swtpm. Its state is kept in `tpm/` |

## `[[disks]]`

One table per disk, in boot order.

| Key | Default | |
|---|---|---|
| `path` | (required) | The image file, or a host block device (`/dev/...`) |
| `format` | `"qcow2"` | `"qcow2"` or `"raw"` |
| `bus` | `"virtio"` | `"virtio"` (fastest), `"nvme"` (drivers in every Windows installer) or `"sata"` |
| `cache` | `"none"` | `"none"` (O_DIRECT), `"writeback"` (the host's page cache) or `"unsafe"` (ignores flushes; for scratch disks) |
| `discard` | `true` | Pass TRIM through, so qcow2 images shrink when the guest frees space |
| `readonly` | `false` | |
| `queues` | `0` | virtio-blk queues; `0` is one per virtual CPU, up to 16 |

Up to six SATA disks and CD-ROMs together, the guest tools CD included (it is left out when no port is free).

## `[[network]]`

One table per network adapter.

| Key | Default | |
|---|---|---|
| `mac` | (required) | The MAC address, generated when the machine is created. Each adapter needs its own |
| `model` | `"virtio"` (Windows: `"e1000e"`) | `"virtio"` or `"e1000e"` |
| `mode` | `{ type = "user" }` | `{ type = "user" }` (passt, or slirp without it), `{ type = "bridge", bridge = "virbr0" }`, or `{ type = "tap", ifname = "vcube0" }` |
| `queues` | `0` | virtio-net queue pairs for tap adapters; `0` is one per virtual CPU, up to 16. A tap made without `multi_queue` always gets one |

## `[display]`

| Key | Default | |
|---|---|---|
| `mode` | `"integrated"` | `"integrated"` (in VirtualCUBE's window), `"window"` (QEMU's own GTK window) or `"none"` (no screen; 3D still renders off screen) |
| `width`, `height` | `1920`, `1080` | The resolution the guest starts at |

## `[gpu]`

| Key | Default | |
|---|---|---|
| `mode` | `"virtio3d"` (Windows: `"basic"`) | `"basic"` (2D), `"virtio3d"` (virtio-gpu with virglrenderer) or `"passthrough"` (a GPU from `[[passthrough.pci]]`) |
| `venus` | `true` (Windows: `false`) | Vulkan through Venus, with `virtio3d` |
| `hostmem_mib` | `4096` | Host memory for virtio-gpu blob resources, which Venus needs: a power of two up to 65536 (64 GiB), or `0` for none |
| `render_node` | (none) | The host GPU to render with, such as `/dev/dri/renderD129`. Unset picks one |

## `[passthrough]`

```toml
[[passthrough.pci]]
address = "0000:01:00.0"
primary = false            # the guest's primary display adapter (x-vga), x86-64 only
# rom = "vbios.rom"        # an option ROM to use instead of the device's own

[[passthrough.usb]]
id = "046d:c52b"           # vendor:product, whichever port the device is in
label = "Logitech receiver"

[[passthrough.usb]]
port = "3-2.1"             # or bus-port: whichever device is in that port
```

A USB device has either `id` or `port`, not both.

## `[audio]`

| Key | Default | |
|---|---|---|
| `enabled` | `true` | |
| `microphone` | `false` | Give the guest the host's default input |
| `backend` | `"pipe-wire"` | `"pipe-wire"`, `"pulse-audio"` or `"alsa"`; another one QEMU has is used if it lacks this one |

## `[camera]`

| Key | Default | |
|---|---|---|
| `device` | (none) | A host camera, such as `/dev/video0`, shown to Linux guests through the guest agent |
| `width`, `height`, `fps` | `1280`, `720`, `30` when a camera is chosen in the settings | The size and rate to ask the camera for; it gives the nearest it has. At least 320×240, and 5 to 120 frames a second |

## `[cube]`

The CUBE device and the guest agent.

| Key | Default | |
|---|---|---|
| `enabled` | `true` | The CUBE device, which the guest agent needs |
| `shm_mib` | `128` | Its shared memory in MiB: a power of two from 16 to 1024. The camera needs 32 or more |
| `clipboard` | `true` | Share the clipboard |
| `time_sync` | `true` | Keep the guest's clock in step with the host's |
| `auto_resize` | `true` | Make the guest's screen follow the window |
| `tools_iso` | `true` | Attach the guest tools CD |

## `[vr]`

| Key | Default | |
|---|---|---|
| `passthrough` | `false` | Pass the VR headsets, controllers and tracking receivers plugged into the host through at every start |
| `show_in_headset` | `false` | Show the screen in the host's headset (OpenXR) when the machine starts |

## `[advanced]`

| Key | Default | |
|---|---|---|
| `qemu` | (none) | The QEMU binary to run this machine with, whatever it has. Unset picks, for each start, the QEMU on the host that gives the machine the most |
| `extra_args` | `[]` | Arguments added at the end of QEMU's command line, such as `["-device", "pvpanic"]` |

## The engine: `engine.toml`

The engine reads `~/.config/virtualcube/engine.toml` when it starts. Every key is optional.

| Key | Default | |
|---|---|---|
| `machines_dir` | `~/.local/share/virtualcube/machines` | Where machines are kept |
| `qemu` | (none) | The QEMU machines run with unless one needs what only another QEMU has |
| `shutdown_timeout_s` | `180` | How long a guest may take to shut down when the engine stops (at logout), or for `vcube stop --wait`, before it is turned off |
| `idle_exit_s` | `30` | When the engine was started by a client: how long it waits with no client and no running machine before it exits |
