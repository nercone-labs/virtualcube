# Design

Why VirtualCUBE is built the way it is, and what was considered and set aside.

## QEMU runs the guest

The virtual hardware VirtualCUBE needs (q35 with PCIe, VFIO with its quirks for every GPU vendor, virtio-gpu with virglrenderer and Venus, NVMe, xHCI with USB passthrough, Intel HD Audio, TPM, UEFI with Secure Boot) is what QEMU has spent fifteen years getting right. VirtualCUBE chooses and tunes it, and adds what QEMU does not have.

*Set aside:* a VMM of its own on KVM (like Cloud Hypervisor or Firecracker). Fast to boot and small, but without GPU passthrough quirks, virtio-gpu 3D, or the devices a Windows installer can use; years of work before it could run a desktop guest well.

## The CUBE device is served over vfio-user

The device must give the guest shared memory that the host process maps too, so frames and messages cross without copies, and it must be a PCI device a Windows driver can bind to. vfio-user (QEMU 10.1) lets a separate process implement a PCI device: QEMU forwards register accesses and interrupt setup over a socket, and maps regions the server gives a file descriptor for (BAR2, a memfd) directly into the guest. The registers are slow (a socket round trip each), so the protocol touches them only for bring-up, the doorbell and INTx; everything else is in shared memory.

*Set aside:*
- **ivshmem.** Shared memory, but a fixed identity (Red Hat's IDs) whose Windows driver belongs to another project, and no registers to negotiate with.
- **virtio-vsock.** Every guest has a driver, but every byte is copied through virtqueues: fine for messages, not for 4K frames at 120 Hz.
- **A device inside QEMU** (a patch, or a plugin). It would tie VirtualCUBE to a patched QEMU.

## The guest agent needs no Linux kernel module

On Linux the agent maps the BARs through sysfs and takes interrupts through `uio_pci_generic`, both in every distribution kernel. A module of its own would need DKMS and break with kernel updates. On Windows there is no such way, so `cubepci` is a minimal KMDF driver: map, pass registers, wake on interrupts; the protocol stays in Rust in user mode.

## The rings are lock-free and wake only on demand

Each side spins briefly, then arms `wake` and sleeps; the other side notifies only when `wake` is set. Under load (capture at 120 fps) nobody sleeps and no interrupt or doorbell is sent; when idle, nobody spins. This is virtio's event suppression, simplified to one flag per ring.

## Frames go in slots, not rings

A 4K frame is 33 MB, so frames go into slots in BAR2, and the ring carries only "frame ready in slot n". The writer owns a slot until the reader releases it; with two or more capture slots the guest never waits for the host. The camera has the last slot, so capture and camera never meet.

## The display comes over RFB on a local socket

QEMU's display (with egl-headless when the GPU renders) is read over its VNC server on a Unix socket, in raw 32-bit BGRX, which is what GPUI draws: one copy into the framebuffer, one upload to the GPU. Compression would cost more than it saves on a local socket.

*Set aside:* QEMU's D-Bus display with shared DMA-BUFs. Zero-copy, but GPUI has no way to import a DMA-BUF texture yet; when it does, this is the next step. Until then, *QEMU window* gives zero-copy 3D in QEMU's own window.

## The root helper does three things

Binding a device to vfio-pci, reserving huge pages and creating a tap need root; nothing else does. `vcube-helper` does exactly those, validates every argument, acts for the user pkexec names (never one on its command line), and refuses bridges and system devices. The application runs unprivileged.

## Configuration is a file per machine

`vm.toml` in the machine's directory, with `deny_unknown_fields`: a typo fails loudly instead of being ignored, and the directory can be copied to another host whole.

## A machine starts with what the host has

`vm.toml` can be copied to another host, and distributions build QEMU with different optional parts. `vcube_core::adapt` fits the configuration to the host just before the command line is built: it turns off what the host lacks and the guest can do without, and returns a sentence for each change, which the window shows. The file is not rewritten, so the machine gets the part back on a host that has it. What the guest cannot do without (KVM, QEMU, UEFI firmware on AArch64) still stops the start, with what to install.

*Set aside:* refusing to start (what VirtualCUBE did first), which made every missing optional part a dead end; and changing the saved configuration, which would lose settings when a machine moves between hosts.

## One command line, two machines

x86-64 hosts use q35, AArch64 hosts the virt machine. They differ in a few places only (SMM and the PIT, Hyper-V enlightenments, VGA against a RAM framebuffer, the built-in AHCI controller, the TPM's interface), so `qemu::build` is one builder whose steps each make that choice, not two builders.

## The window is laid out like Zed's

VirtualCUBE is built with GPUI, Zed's toolkit, and follows Zed's layout because it fits: machines are like files in a project (a dock to pick them, tabs to keep several open), and keyboard-first actions with a command palette reach every function without menus. All state is in one `Workspace` entity; its views are methods in separate files, so no state has to be synchronised between entities.

Global keys are bound in the context `Workspace && !Console`: while a guest's screen has the keyboard, every key goes to the guest, and only chords no guest needs (Ctrl+Alt+G, the "host key") are VirtualCUBE's.

## VR

A guest's VR runtime needs the headset as hardware: its USB devices passed through, and the GPU its panels are connected to. VirtualCUBE finds both (USB IDs for the devices; the EDID manufacturer codes the kernel uses to mark displays `non-desktop` for the panels, and the connector's PCI device for the GPU) and offers to pass them through.

Showing a guest's screen in a headset on the host goes through OpenXR, as a quad composition layer: the runtime's compositor draws and reprojects it at the headset's rate, and VirtualCUBE only copies the guest's frame into the layer's swapchain when it changes. The OpenXR loader and Vulkan are opened at run time, so VirtualCUBE needs neither to start.

*Set aside:* rendering the screen into a projection layer ourselves (a 3D renderer for a flat panel, and judder whenever the guest is slower than the headset); and forwarding the guest's OpenXR calls to the host's runtime (an API remoting layer like Venus, for OpenXR: a large project of its own).

