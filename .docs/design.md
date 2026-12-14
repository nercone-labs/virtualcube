# Design notes

Why VirtualCUBE is built the way it is, and what was considered and set aside. For contributors; users want [the docs](../docs/).

## QEMU runs the guest

A desktop guest needs q35 with PCIe, VFIO with its quirks for every GPU vendor, virtio-gpu with virglrenderer and Venus, NVMe, xHCI with USB passthrough, Intel HD Audio, a TPM, and UEFI with Secure Boot. QEMU has spent fifteen years getting these right. VirtualCUBE chooses and tunes QEMU's devices, and adds what QEMU does not have.

*Set aside:* a VMM of our own on KVM, like Cloud Hypervisor or Firecracker. Small and fast to boot, but without GPU passthrough quirks, 3D virtio-gpu, or devices a Windows installer can use: years of work before it could run a desktop guest well.

## A machine starts with what the host has

Distributions build QEMU with different optional parts, and a machine's directory can be copied to another host. `vcube_core::adapt` fits the configuration to the host just before the command line is built: it turns off what the host lacks and the guest can do without, and returns one sentence per change for the window to show. The saved configuration is not changed, so the machine gets the part back on a host that has it. Only what no guest can do without (KVM, QEMU, UEFI firmware on AArch64) stops a start, with what to install.

What QEMU was built with is found by running it (`-device help`, `-netdev help`, the QMP schema…) and cached per QEMU binary and module directory, so the window opens at once.

*Set aside:* refusing to start, which made every missing optional part a dead end; and rewriting the saved configuration, which would lose settings when a machine moves between hosts.

## One command line builder, two architectures

x86-64 hosts use q35, AArch64 hosts the `virt` machine. They differ in a few places: SMM and the PIT, Hyper-V enlightenments, VGA against a RAM framebuffer, the built-in AHCI controller, the TPM's interface. So `qemu::build` is one builder whose steps each make that choice, not two builders. Every device sits on its own PCIe root port, with explicit slots, so devices can be hot-plugged and GPU drivers see a PCIe link.

## VirtualCUBE starts QEMU's helpers itself

swtpm (the TPM) and passt (user networking) are started by VirtualCUBE as *sidecars* before QEMU, which connects to their sockets. A sidecar counts as ready when its socket is listening, which VirtualCUBE reads from `/proc/net/unix` without connecting (a test connection would be the single client of a `--one-off` passt). Every child process is tied to VirtualCUBE with `PR_SET_PDEATHSIG`, so none outlives it.

*Set aside:* QEMU's own `-netdev passt` (QEMU 10.1). QEMU then starts passt itself, and restarts it when the connection drops, including while QEMU shuts down; QEMU 11.1 crashes doing so, and the desktop's crash reporter shows a QEMU crash after every normal shutdown. It also needs QEMU's sandbox to allow spawning processes, which the sidecar does not.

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

QEMU's display (rendered off screen with `egl-headless` when the GPU renders) is read from its VNC server on a Unix socket, as raw 32-bit BGRX, which is what GPUI draws: one copy into the framebuffer, one upload to the GPU. Compression would cost more than it saves on a local socket.

*Set aside:* QEMU's D-Bus display with shared DMA-BUFs. It is zero-copy, but GPUI cannot import a DMA-BUF as a texture yet; when it can, this is the next step. Until then, *QEMU window* gives zero-copy 3D in QEMU's own window.

## The root helper does three things

Binding a device to vfio-pci, reserving huge pages and creating a tap device need root; nothing else does. `vcube-helper` does exactly those, run through pkexec. It validates every argument, acts for the user pkexec names (never one on its command line), runs programs from fixed directories with a fixed environment, and refuses devices the host needs. The application itself runs unprivileged.

## Configuration is a file per machine

Each machine is a directory with a `vm.toml`, read with `deny_unknown_fields`: a typo fails loudly instead of being ignored. The directory holds everything the machine needs, so it can be copied to another host whole. Saves go through a temporary file and a rename, keeping the previous version as `vm.toml.bak`, so a crash leaves the old file or the new one.

## The window is a library of machines

Machines are what the user works with, so the window is organised around them: a library of cards (with live previews of running machines), and a page per machine with its screen, an overview and its settings. A command palette and shortcuts reach every action.

All state lives in one `Workspace` entity, whose views are methods in separate files, so no state is synchronised between entities. A running machine's screen is its own entity, because it redraws at the guest's frame rate and nothing else should.

Nothing polls. The display reader, the guest agent's messages and QEMU's events bump a change signal (`vcube_vmm::Signal`) that the interface awaits. A one-second tick refreshes only what changes by itself: usage figures, previews, the clipboard. Hardware scans, disk creation and deletion run off the interface's thread.

Global shortcuts are bound in the context `Workspace && !Screen`. While a guest's screen has the keyboard, every key goes to the guest; only chords no guest needs, like Ctrl+Alt+G (the "host key"), are VirtualCUBE's.

*Set aside:* Zed's layout of tabs and docks, which VirtualCUBE had first. Machines are not documents: tabs of screens and settings left the user managing tabs instead of machines.

## VR

A guest's own VR runtime needs the headset as hardware: its USB devices, and the GPU its displays are connected to. VirtualCUBE finds both (USB IDs for the devices; for the displays, the EDID manufacturer codes the kernel uses to mark displays `non-desktop`, and the connector's PCI device for the GPU) and offers to pass them through.

Showing a guest's screen in a headset on the host goes through OpenXR, as a quad composition layer: the runtime's compositor draws and reprojects it at the headset's rate, and VirtualCUBE copies the guest's frame into the layer's swapchain only when it changes. The OpenXR loader and Vulkan are opened at run time, so VirtualCUBE starts without them.

*Set aside:* rendering the panel into a projection layer ourselves (a 3D renderer for a flat panel, and judder whenever the guest is slower than the headset); and forwarding a guest's OpenXR calls to the host's runtime (API remoting like Venus, for OpenXR: a large project of its own).
