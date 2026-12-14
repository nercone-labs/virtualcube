# Design notes

Why VirtualCUBE is built the way it is, and what was considered and set aside. For contributors; users want [the docs](../docs/).

## The engine runs apart from its clients

VirtualCUBE is an engine (`vcubed`, Rust), a command line (`vcube`, Rust) and a window (`virtualcube`, C++ with Qt Quick and Kirigami). Machines live in the engine; the two clients talk to it over a Unix socket, in JSON lines (`docs/api.md`). Closing the window leaves machines running, two windows and a terminal see the same machines, and a crash of the window costs nothing.

The engine is a user process, started by the first client that finds no socket (and exiting when idle), or by the user service (`vcubed.socket`, for the whole session and machines that start at login). One engine runs per user and socket: it holds `engine.sock.lock`. Its children (QEMU and its sidecars) are tied to it with `PR_SET_PDEATHSIG`, because the CUBE device lives in the engine: a QEMU left behind could not be reached.

The API's types and a blocking client are in `vcube-api`, which knows nothing of QEMU, so the command line stays small. The machine configuration is in it too: a client edits a machine by changing the configuration it got and sending it back, and the engine validates it.

*Set aside:* libvirt. It runs QEMU well, but VirtualCUBE's own parts (the CUBE device over vfio-user, passt and swtpm as sidecars, fitting to the host, the display in shared memory) would each have been a fight with its domain model; and a system daemon is more than a desktop user needs. D-Bus was set aside too: a socket of JSON lines is as easy from a shell script as from C++, and needs no bus.

## The screen crosses in shared memory

The engine reads QEMU's display (or the guest agent's capture) into a framebuffer that is a file in the machine's runtime directory, mapped by the engine and by each client. The socket carries only "the picture changed, these rectangles": a client asks with `display.wait` and gets an answer when there is something newer, so a slow client is never flooded, and an idle screen costs nothing. A new file is made when the size changes, so a client's mapping never shrinks under it.

The window copies the picture into a texture once per frame it draws. *Next step:* uploading only the damaged rectangles through Qt's RHI.

## Every setting can be chosen; the host is fixed, not the setting

A setting the host cannot give is never greyed out. The machine starts without that part (below), says so, and the host is offered a fix: `deps` knows, for each part, the packages of each distribution family (Fedora, Debian, Arch, SUSE), and installs them through PackageKit, or the distribution's package manager through pkexec. Group memberships (kvm, render) are fixed with `usermod` through pkexec. All fixes asked at once are one installation, so the user is asked once.

## Each machine runs on the QEMU that suits it

Hosts often have more than one QEMU: the distribution's (modular, with parts installable one by one) and Homebrew's or a hand-built one earlier on `PATH`. The engine probes every one it finds (each once, cached per build and module directory) and starts each machine with the one that gives it the most of what it asks for: 3D first, then the CUBE device, user networking, sound, QEMU's window; newer on a tie. A machine can name its QEMU, and `engine.toml` can prefer one.

## Without KVM, machines are emulated

When `/dev/kvm` cannot be opened, machines run with TCG instead of not at all, with the `max` CPU model and without KVM's tuning (Hyper-V enlightenments, the invariant TSC, host cache information), and say they are slow.

## QEMU runs the guest

A desktop guest needs q35 with PCIe, VFIO with its quirks for every GPU vendor, virtio-gpu with virglrenderer and Venus, NVMe, xHCI with USB passthrough, Intel HD Audio, a TPM, and UEFI with Secure Boot. QEMU has spent fifteen years getting these right. VirtualCUBE chooses and tunes QEMU's devices, and adds what QEMU does not have.

*Set aside:* a VMM of our own on KVM, like Cloud Hypervisor or Firecracker. Small and fast to boot, but without GPU passthrough quirks, 3D virtio-gpu, or devices a Windows installer can use: years of work before it could run a desktop guest well.

## A machine starts with what the host has

Distributions build QEMU with different optional parts, and a machine's directory can be copied to another host. `vcube_engine::adapt` fits the configuration to the host just before the command line is built: it turns off what the host lacks and the guest can do without, and returns one sentence per change for the clients to show, with the fix that would give the part back. The saved configuration is not changed, so the machine gets the part back on a host that has it. Only what no guest can do without (QEMU, UEFI firmware on AArch64) stops a start, with what to install.

What QEMU was built with is found by running it (`-device help`, `-netdev help`, the QMP schema…) and cached per QEMU binary and module directory, so the engine starts at once.

*Set aside:* refusing to start, which made every missing optional part a dead end; and rewriting the saved configuration, which would lose settings when a machine moves between hosts.

## One command line builder, two architectures

x86-64 hosts use q35, AArch64 hosts the `virt` machine. They differ in a few places: SMM and the PIT, Hyper-V enlightenments, VGA against a RAM framebuffer, the built-in AHCI controller, the TPM's interface. So `qemu::build` is one builder whose steps each make that choice, not two builders. Every device sits on its own PCIe root port, with explicit slots, so devices can be hot-plugged and GPU drivers see a PCIe link.

## VirtualCUBE starts QEMU's helpers itself

swtpm (the TPM) and passt (user networking) are started by VirtualCUBE as *sidecars* before QEMU, which connects to their sockets. A sidecar counts as ready when its socket is listening, which VirtualCUBE reads from `/proc/net/unix` without connecting (a test connection would be the single client of a `--one-off` passt). Every child process is tied to VirtualCUBE with `PR_SET_PDEATHSIG`, so none outlives it.

*Set aside:* QEMU's own `-netdev passt` (QEMU 10.1). QEMU then starts passt itself, and restarts it when the connection drops, including while QEMU shuts down; QEMU 11.1 crashes doing so, and the desktop's crash reporter shows a QEMU crash after every normal shutdown. It also needs QEMU's sandbox to allow spawning processes, which the sidecar does not.

## QEMU is confined, and 3D machines are not left to exit

QEMU runs with `-sandbox`: it cannot spawn processes or change privileges. A machine with Venus is the exception: virglrenderer runs Vulkan in a render server it forks (the child calls setpgid, then execs), so those machines get `spawn=allow,elevateprivileges=allow`. QEMU runs as the user, so there is no privilege to lose; `elevateprivileges=children` stops the server as well.

A machine with 3D graphics renders with OpenGL, and QEMU 11.1's display cleanup crashes on exit with virglrenderer and Mesa 26 (in `eglTerminate`, or an epoxy assertion with no current context), which the desktop reports as a QEMU crash at every shutdown. Those machines run with `-no-shutdown`: when the guest powers off, QEMU pauses it, which drains and flushes every disk, and VirtualCUBE then kills QEMU; turning one off is `stop` (the same flush) and a kill instead of `quit`. A kill after the flush loses nothing: qcow2 metadata is written by the flush.

## The CUBE device is served over vfio-user

The guest agent needs shared memory that VirtualCUBE maps too, so frames and messages cross without copies, and a PCI device a Windows driver can bind to. vfio-user (QEMU 10.1) lets another process implement a PCI device: QEMU forwards register accesses and interrupt setup over a socket, and maps regions the server passes a file descriptor for (BAR 2, a memfd) straight into the guest. Register accesses are slow (a socket round trip each), so the protocol uses them only for bring-up, the doorbell and INTx; everything else is in shared memory.

*Set aside:*
- **ivshmem:** shared memory, but a fixed identity (Red Hat's IDs) whose Windows driver belongs to another project, and no registers to negotiate with.
- **virtio-vsock:** every guest has a driver, but every byte is copied through virtqueues: fine for messages, not for 4K frames at 120 Hz.
- **A device inside QEMU** (a patch or a plugin): it would tie VirtualCUBE to a patched QEMU.

## The guest agent needs no Linux kernel module

On Linux the agent maps the BARs through sysfs and takes interrupts through `uio_pci_generic`, both in every distribution kernel; a module of our own would need DKMS and break with kernel updates. Windows has no such way, so `cubepci` is a minimal KMDF driver that maps memory, passes register accesses and wakes the agent on interrupts. The protocol itself stays in Rust, in user mode.

## Rings wake only on demand, frames go in slots

Each side of a ring spins briefly, then sets `wake` and sleeps; the other side notifies only when `wake` is set. Under load (capture at 120 fps) nobody sleeps and no interrupt or doorbell is sent; when idle, nobody spins. This is virtio's event suppression, reduced to one flag per ring.

A 4K frame is 33 MB, so frames go in slots in BAR 2 and the ring only says "frame ready in slot *n*". The writer owns a slot until the reader releases it; with two or more capture slots, the guest never waits for the host. The camera has the last slot, so capture and camera never meet.

## The display comes over RFB on a local socket

QEMU's display (rendered off screen with `egl-headless` when the GPU renders) is read from its VNC server on a Unix socket, as raw 32-bit BGRX, straight into the shared framebuffer. Compression would cost more than it saves on a local socket.

*Set aside:* QEMU's D-Bus display with shared DMA-BUFs. It is zero-copy within one machine, but the picture must then cross to every client as DMA-BUFs too; until the window imports them, *QEMU window* gives zero-copy 3D in QEMU's own window.

## The root helper does three things

Binding a device to vfio-pci, reserving huge pages and creating a tap device need root; nothing else does. `vcube-helper` does exactly those, run through pkexec. It validates every argument, acts for the user pkexec names (never one on its command line), runs programs from fixed directories with a fixed environment, and refuses devices the host needs. The application itself runs unprivileged.

## Configuration is a file per machine

Each machine is a directory with a `vm.toml`, read with `deny_unknown_fields`: a typo fails loudly instead of being ignored. The directory holds everything the machine needs, so it can be copied to another host whole. Saves go through a temporary file and a rename, keeping the previous version as `vm.toml.bak`, so a crash leaves the old file or the new one.

## The window is a library of machines

Machines are what the user works with, so the window is organised around them: a library (with live pictures of running machines) and, beside it, a page per machine with its screen, an overview, its settings, its snapshots and its log. It is a Kirigami application: it follows the desktop's style, colours, icons and language, and its columns fold into one on a narrow window.

The window keeps no state of its own: `MachineModel` mirrors the engine's library from its events, and each page asks the engine when it opens. A machine's screen is a `DisplayItem`, a Qt Quick item with its own connection to the engine, so a busy screen never delays anything else. While it has the keyboard, it takes even the window's shortcuts; only Ctrl+Alt+G, the host key, is the window's.

*Set aside:* GPUI, which the window was first written in. It draws fast, but it is young and has no platform integration (file dialogs, desktop styles, accessibility, input methods) a desktop application needs.

## VR

A guest's own VR runtime needs the headset as hardware: its USB devices, and the GPU its displays are connected to. VirtualCUBE finds both (USB IDs for the devices; for the displays, the EDID manufacturer codes the kernel uses to mark displays `non-desktop`, and the connector's PCI device for the GPU) and offers to pass them through.

Showing a guest's screen in a headset on the host goes through OpenXR, as a quad composition layer: the runtime's compositor draws and reprojects it at the headset's rate, and VirtualCUBE copies the guest's frame into the layer's swapchain only when it changes. The OpenXR loader and Vulkan are opened at run time, so the engine starts without them.

*Set aside:* rendering the panel into a projection layer ourselves (a 3D renderer for a flat panel, and judder whenever the guest is slower than the headset); and forwarding a guest's OpenXR calls to the host's runtime (API remoting like Venus, for OpenXR: a large project of its own).
