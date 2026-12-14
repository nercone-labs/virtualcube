# User guide

## The window

- **The sidebar** lists your machines, each with its state, and below them the **Host** page (what this computer and its QEMU can do) and the **Preferences**. **Ctrl+B** hides and shows it.
- **The library** shows every machine as a card, with a live preview of those that are running. Drop an `.iso` file onto it to create a machine that installs from that image.
- **A machine's page** has three tabs: its **Screen**, its **Overview** (what the guest agent reports, and how much processor time and memory the machine uses), and its **Settings**.
- **The search box** in the title bar opens the command palette, which finds every action and every machine by name.

VirtualCUBE draws its own title bar. If you would rather have your desktop draw it, start VirtualCUBE with `VIRTUALCUBE_DECORATIONS=server`; its title bar then stays as a toolbar.

## Keyboard shortcuts

| Keys | Action |
|---|---|
| Ctrl+K, Ctrl+Shift+P or F1 | Command palette |
| Ctrl+N | New machine |
| Ctrl+Enter | Start the current machine, or show its screen |
| Ctrl+1, Ctrl+2, Ctrl+3 | Screen, Overview, Settings |
| Ctrl+Tab, Ctrl+Shift+Tab (or Ctrl+Page Down, Ctrl+Page Up) | Next and previous machine |
| Ctrl+L | Library |
| Alt+Left | Back |
| Ctrl+, | Preferences |
| Ctrl+B | Show or hide the sidebar |
| F5 | Look at the host's hardware again |
| F11 | Full screen |
| Ctrl+Q | Quit |

### While the guest has the keyboard

Clicking a machine's screen gives the guest the keyboard. Then every key goes to the guest, including the shortcuts above, except these:

| Keys | Action |
|---|---|
| Ctrl+Alt+G | Give the keyboard back to VirtualCUBE |
| Ctrl+Alt+K | Command palette |
| Ctrl+Alt+F | Full screen |
| Ctrl+Alt+S | Switch between fitting the screen into the window and showing it pixel for pixel |
| Ctrl+Alt+End | Send Ctrl+Alt+Delete to the guest |

Moving the pointer to the top edge of the screen shows a toolbar with the same actions.

Keys reach the guest as the physical keys you press, so the guest's own keyboard layout decides which characters they type. Set the guest's layout to match your keyboard. VirtualCUBE reads the host's layout from the desktop settings to handle keys that differ between layouts. It knows US and Japanese layouts; others with US punctuation work as US. You can set the layout in the preferences.

## Creating a machine

Press **Ctrl+N** (or **New machine** in the library) and fill in:

- **Name**, shown in the library.
- **System**: Linux, Windows or Other. This picks devices the guest has drivers for (see below).
- **Install from**: an installer ISO, or none to install later or boot from the network.
- **Virtual CPUs**, **Memory**, and the largest size of the **Disk**. The disk grows as the guest writes to it.

Everything can be changed later in the machine's settings. The system picks these defaults:

| | Linux | Windows | Other |
|---|---|---|---|
| Firmware | UEFI | UEFI with Secure Boot and a TPM 2.0 | UEFI |
| Disk | virtio-blk (fastest) | NVMe (the installer has a driver) | NVMe |
| Network adapter | virtio-net | Intel e1000e (the installer has a driver) | virtio-net |
| Graphics | virtio-gpu with 3D and Vulkan | Basic | virtio-gpu with 3D |
| Sound | virtio-sound | Intel HD Audio | Intel HD Audio |

For Windows guests, install the [virtio-win drivers](https://github.com/virtio-win/virtio-win-pkg-scripts) before you switch the disk or network adapter to virtio.

## Running a machine

**Ctrl+Enter** or the play button starts a machine. While it runs, the buttons above its screen (and the command palette) can:

- **Shut down**: ask the guest to shut down, through the guest agent if it runs, otherwise with the ACPI power button.
- **Restart**: through the guest agent, otherwise a hard reset.
- **Pause** and **Resume**.
- **Turn off**: stop the machine at once, like pulling the plug.

When the guest agent is installed, the guest's screen follows the size of the window. A machine runs in one VirtualCUBE at a time; another VirtualCUBE shows it as running elsewhere.

Quitting VirtualCUBE with machines running asks what to do with them: shut them down, or turn them off at once. A machine that has not shut down within the time set in the preferences (60 seconds by default) is turned off.

## Settings

A machine's settings are grouped into pages: **General**, **Processor and memory**, **Graphics and screen**, **Storage**, **Network**, **Sound, firmware and camera**, **Passthrough**, **Guest agent** and **VR**. The search box above them finds a setting on any page.

Settings can be changed while the machine is off. USB devices can also be plugged in and out while it runs. A machine is deleted from its Overview, after a confirmation.

The settings are saved in the machine's `vm.toml`, which you can also edit by hand while the machine is stopped; [configuration.md](configuration.md) lists every key.

## When the host lacks something

A machine starts with what the host has. If its configuration asks for something this host or its QEMU does not have, VirtualCUBE starts the machine without it, says so in a notification, and leaves the configuration as it is. On a host that has it, the machine gets it again.

| Missing | The machine starts with |
|---|---|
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
| `passt` | QEMU's slirp networking |
| `passt` and slirp | no user-mode network adapter |

The **Host** page lists what this computer has. What QEMU was built with is found by running it once and cached in `~/.cache/virtualcube/` until QEMU or one of its modules changes.

## Preferences

The preferences (**Ctrl+,**) set the theme (follow the desktop, dark or light), the language (follow `LANG`, English or Japanese), whether the library shows live previews, how the guest's screen is scaled, the host's keyboard layout, whether guests share the clipboard with the host, and how long to wait for machines to shut down when quitting. They are saved in `~/.config/virtualcube/settings.toml`.

## Where machines are kept

Each machine has a directory, `~/.local/share/virtualcube/machines/<id>/`, readable by you only. It holds `vm.toml`, the disk images, the UEFI variables and the TPM state. Every save keeps the previous configuration as `vm.toml.bak`.

To move a machine to another computer, copy its directory. To duplicate a machine, copy its directory, give the copy a new `id` in its `vm.toml`, and rename the directory to match: a directory whose name is not its machine's `id` is left out of the library, and the log says why.
