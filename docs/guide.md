# User guide

VirtualCUBE is three programs: the **engine** (`vcubed`), which runs your machines; the **window** (`virtualcube`); and the **command line** (`vcube`, see [cli.md](cli.md)). The window and the command line are both clients of the engine, and start it when it is not running. Several can be open at once: what one does, the others show at once.

Machines run in the engine, not in the window: closing the window leaves them running, and opening it again (or `vcube view NAME`) shows them where they are.

## The window

- **The library**, on the left, lists your machines with their state and, while they run, a live picture. Below it, a button says how many parts the host could add for some features.
- **A machine's page**, beside it, has five tabs: its **Screen**, an **Overview** (state, usage graphs, what the guest agent reports, its hardware), its **Settings**, its **Snapshots** and QEMU's **Log**. Its actions (start, shut down, pause, restart, reset, turn off, open in a window, duplicate, delete) are in the page's toolbar.
- **Host Setup** (the toolbar button, or the menu) shows what this computer and its QEMU builds can give machines, and installs what they lack.

The window follows the desktop's style, colours and language (English or Japanese). On a narrow window the pages take turns; on a wide one they sit side by side.

## Creating a machine

Press **Ctrl+N** (or **New** in the library) and fill in:

- **Installer ISO**: optional. The name and system are guessed from its file name.
- **Name**, shown in the library.
- **System**: Linux, Windows or Other. This picks devices the guest has drivers for (see below).
- **Virtual CPUs**, **Memory**, and the largest size of the **Disk**, which grows as the guest writes to it; or an existing disk image (qcow2 or raw), used where it is or copied into the machine.

The defaults are half the host's CPUs (2 to 8) and a quarter of its memory. Everything can be changed later in the machine's settings. The system picks these defaults:

| | Linux | Windows | Other |
|---|---|---|---|
| Firmware | UEFI | UEFI with Secure Boot and a TPM 2.0 | UEFI |
| Disk | virtio-blk (fastest) | NVMe (the installer has a driver) | SATA |
| Network adapter | virtio-net | Intel e1000e (the installer has a driver) | virtio-net |
| Graphics | virtio-gpu with 3D and Vulkan | Basic | virtio-gpu with 3D |
| Sound | virtio-sound | Intel HD Audio | Intel HD Audio |

For Windows guests, install the [virtio-win drivers](https://github.com/virtio-win/virtio-win-pkg-scripts) before you switch the disk or network adapter to virtio.

## Running a machine

**Start** in the toolbar (or on the screen) starts a machine. While it runs:

- **Shut Down** asks the guest to shut down, through the guest agent if it runs, otherwise with the ACPI power button.
- **Pause** and **Resume**.
- **Restart**: through the guest agent, otherwise a hard reset. **Reset** resets at once.
- **Turn Off** stops the machine at once, like pulling the plug.

A machine runs in one engine at a time, so its disks are never opened twice.

### The screen

Click the screen to give the guest the keyboard and pointer; **Ctrl+Alt+G** gives the keyboard back. While the guest has the keyboard, every key goes to it, including the window's shortcuts. Keys reach the guest as the physical keys you press, so the guest's own keyboard layout decides which characters they type.

The bar below the screen shows the guest's resolution and:

- how the screen fits the window: **Resize the guest** (the guest's screen follows the window, with the guest agent or a display that can resize), **Scale**, or **Actual size**;
- **Keys** the host would take: Ctrl+Alt+Delete, Ctrl+Alt+F1 to F7, Alt+Tab, Print Screen, the Windows key;
- **Screenshot**, saved to your Pictures folder;
- **Open in a Window**: the screen in a window of its own, which **F11** (or its toolbar) puts in full screen. Moving the pointer to the top edge shows its toolbar again.

When the guest agent shares the clipboard, text you copy on the host can be pasted in the guest, and the other way round.

## Settings

A machine's settings are in sections: **General**, **Processor and memory**, **Firmware and security**, **Graphics and display**, **Disks**, **CD and DVD drives**, **Network**, **Sound**, **USB devices**, **PCI devices**, **Camera**, **Guest integration**, **VR** and **Advanced**. Change what you like, then **Apply**. While the machine runs, changes apply at its next start; disks, CD drives and USB devices change at once.

**Every setting can be chosen whatever the host has.** When the host lacks what a setting needs (virglrenderer for 3D graphics, swtpm for the TPM…), the setting says so, with **Install** to get it; the machine starts without that part until the host has it, and with it from then on.

- **Disks** can be added (new, or an existing image) and removed while the machine is off, and grown also while it runs (then grow the partition in the guest).
- **CD and DVD drives** can be changed and ejected while the machine runs.
- **USB devices**: ticked devices are plugged in at every start; **Plug in now** plugs one into the running machine.
- **Advanced** chooses the QEMU (automatic picks the best one for each start), adds QEMU arguments, and shows the command line the machine would start with.

The settings are saved in the machine's `vm.toml`; [configuration.md](configuration.md) lists every key.

## Snapshots

The **Snapshots** tab takes snapshots of a machine's disks (every qcow2 disk, with the UEFI variables beside them) while it is off, restores them, and deletes them. Restoring loses what changed since.

## Copies

**Duplicate…** copies a stopped machine with new MAC addresses and a new identity. A **linked copy** is made in an instant and takes almost no space: its disks are images on top of the original's, which must then stay as they are.

## When the host lacks something

A machine starts with what the host has. If its configuration asks for something this host or its QEMU does not have, VirtualCUBE starts the machine without it, says so on the machine's screen, and leaves the configuration as it is: on a host that has it, the machine gets it again.

| Missing | The machine starts with |
|---|---|
| KVM | software emulation (slow) |
| QEMU 10.1 (the vfio-user client) | no CUBE device, so no guest agent |
| virglrenderer, an accessible GPU render node, or QEMU's `egl-headless` display | the Basic display instead of 3D |
| QEMU 9.2 and virglrenderer 1.0 | 3D without Vulkan |
| the configured render node | the default render node |
| QEMU's GTK display | its screen in VirtualCUBE's window |
| Secure Boot firmware | UEFI without Secure Boot |
| any UEFI firmware (x86-64) | BIOS |
| `swtpm` | no TPM |
| enough free huge pages | ordinary memory |
| virtio-sound (QEMU before 8.2) | Intel HD Audio |
| QEMU's sound drivers | a muted sound card |
| `passt` | QEMU's slirp networking |
| `passt` and slirp | no user-mode network adapter |

**Host Setup** lists what the host has and, for what it lacks, installs it (**Install**, or **Install everything missing**), or copies the command to run yourself. Machines get it at their next start.

## Where machines are kept

Each machine has a directory, `~/.local/share/virtualcube/machines/<id>/`, readable by you only. It holds `vm.toml`, the disk images, the UEFI variables, the TPM state and QEMU's logs. Every save keeps the previous configuration as `vm.toml.bak`.

To move a machine to another computer, copy its directory and run `vcube import DIR` there: it gets a new ID and the files are copied into the library. A directory whose name is not its machine's `id` is listed as broken, with why.
