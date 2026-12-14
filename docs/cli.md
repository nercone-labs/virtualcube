# Command line

`vcube` does everything the window does. It talks to the engine, which it starts when it is not running. A machine is named by its name (in any case), the start of its name when only one machine's name starts so, its ID, or the start of its ID.

Every command takes `--json` to print what the engine answered, for scripts. `vcube help COMMAND` describes a command and its options; `vcube completions bash|zsh|fish` prints a completion script (`install.sh` installs them).

## Machines

| Command | |
|---|---|
| `vcube list` (`ls`) | Every machine, its state, system, CPUs, memory and CPU use |
| `vcube show VM` (`info`) | Everything about a machine: hardware, disks, what runs, the guest, notices |
| `vcube create NAME [options]` | A new machine (below) |
| `vcube start VM… [--view]` | Start machines; `--view` opens the window on the screen |
| `vcube stop VM… [--force] [--wait] [--timeout S]` | Shut down (ask the guest), or with `--force` turn off at once |
| `vcube reboot VM`, `vcube reset VM` | Restart through the guest, or reset at once |
| `vcube pause VM`, `vcube resume VM` | |
| `vcube delete VM [-y]` (`rm`) | Delete a stopped machine and its directory |
| `vcube clone VM [--name N] [--linked]` | Copy a stopped machine |
| `vcube import DIR` | Add a machine from a directory with a `vm.toml` |
| `vcube rename VM NAME` | |
| `vcube view VM` | Open the window on the machine |

`vcube create` takes:

| Option | |
|---|---|
| `--os linux\|windows\|other` | Picks devices the guest has drivers for (default `linux`) |
| `--cpus N`, `--memory 8G` | Default: half the host's CPUs (2 to 8), a quarter of its memory |
| `--disk 64G` | A new disk (`0` for none); default 64G |
| `--disk-bus virtio\|nvme\|sata` | |
| `--existing-disk IMAGE [--copy]` | Use an image instead of a new disk, where it is or copied in |
| `--iso INSTALLER.iso` | |
| `--no-secure-boot` | Without Secure Boot, which Windows machines otherwise have; the Windows guest tools need it off for now ([guest-tools.md](guest-tools.md#test-signing)) |
| `--start` | Start it at once |

## Settings

| Command | |
|---|---|
| `vcube config VM` | The whole configuration, as `vm.toml` |
| `vcube config VM KEY` | One setting: `vcube config Fedora memory.size_mib` |
| `vcube config VM KEY VALUE` | Change one: `vcube config Fedora cpu.vcpus 8`, `vcube config Fedora gpu.mode virtio3d`. A value is JSON (`true`, `[2,3]`, `{"type":"bridge","bridge":"virbr0"}`) or plain text |
| `vcube edit VM` | The configuration in `$EDITOR`; checked when saved, and offered again if it is not valid |

Keys are those of [configuration.md](configuration.md), with dots between sections. A running machine takes changes at its next start.

## Disks, CDs and USB

| Command | |
|---|---|
| `vcube disk list VM` | Disks with their bus, format, size and space used |
| `vcube disk add VM SIZE [--bus B] [--raw]` | A new disk (stopped machines) |
| `vcube disk add VM --existing IMAGE` | |
| `vcube disk resize VM INDEX SIZE` | Grow a disk, also while it runs |
| `vcube disk remove VM INDEX [--delete]` | |
| `vcube cd VM ISO [--drive N]` | Put an ISO in a drive (one past the last adds a drive to a stopped machine) |
| `vcube cd VM [--drive N]` | Eject |
| `vcube usb list` | The host's USB devices |
| `vcube usb attach VM vvvv:pppp`, `vcube usb detach VM vvvv:pppp` | Plug into a running machine, or out |

## Snapshots

| Command | |
|---|---|
| `vcube snapshot list VM` (`snap`) | |
| `vcube snapshot create VM NAME` | Of every qcow2 disk, with the UEFI variables; the machine must be off |
| `vcube snapshot revert VM NAME [-y]` | |
| `vcube snapshot delete VM NAME` | |

## The guest

| Command | |
|---|---|
| `vcube keys VM ctrl+alt+delete` | Press keys together. Names: `ctrl`, `alt`, `shift`, `meta`, `a`…`z`, `0`…`9`, `f1`…`f12`, `enter`, `esc`, `tab`, `delete`, `backspace`, `up`, `pageup`… |
| `vcube type VM TEXT` | Type text (US keyboard layout) |
| `vcube screenshot VM [-o FILE.png]` | |
| `vcube headset VM on\|off` | The screen in a VR headset (OpenXR) |

## The host and the engine

| Command | |
|---|---|
| `vcube host [info] [--refresh]` | What the host has, each QEMU and what it was built with, and what to install |
| `vcube host fix [IDS…] [--all]` | Install what the host lacks: the fixes named (`3d`, `tpm`, `uefi`, `sound`, `network`, `kvm`…), or every one |
| `vcube host devices` | PCI devices (with IOMMU groups), USB devices, GPUs' render nodes, cameras, bridges |
| `vcube log VM [-n N]` | QEMU's log of the current or last run |
| `vcube cmdline VM` | The QEMU command line the machine would start with now |
| `vcube watch` | Print events (states, notices, the guest) as they happen |
| `vcube engine status` | Whether the engine runs, its version, and how many machines |
| `vcube engine stop [--machines]` | Stop it (with `--machines`, shutting running machines down first) |
| `vcube engine restart` | Stop it (when no machine runs) and start it again |
| `vcube engine log` | Where its log is |

## Environment

| Variable | |
|---|---|
| `VCUBE_SOCKET` | The engine's socket, instead of `$XDG_RUNTIME_DIR/virtualcube/engine.sock` |
| `VCUBED` | The engine program to start |
| `NO_COLOR` | No colours |
