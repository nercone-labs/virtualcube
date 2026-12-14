# Engine API

The engine (`vcubed`) serves the window, the command line and anything else on a Unix socket, `$XDG_RUNTIME_DIR/virtualcube/engine.sock` (or `$VCUBE_SOCKET`), open to its user only. The types are in [`crates/vcube-api/src/protocol.rs`](../crates/vcube-api/src/protocol.rs), and `vcube_api::client::Client` is a Rust client.

## Messages

JSON, one message a line. A client sends requests:

```json
{"id": 1, "method": "vm.start", "params": {"id": "Fedora"}}
```

and the engine answers each, by its `id`, with a result or an error:

```json
{"id": 1, "result": {"id": "5f0c…", "name": "Fedora", "state": "running", …}}
{"id": 2, "error": {"code": "state", "message": "Fedora is already running"}}
```

Answers may come in another order than the requests: the engine runs each request on its own, so a slow one (starting a machine, installing packages) holds up no other on the connection. A request without `id` is a notification and gets no answer.

Error codes: `bad_request`, `not_found`, `invalid`, `state` (not possible in the machine's state), `host` (the host lacks something: `host.info` says how to get it), `io`, `denied` (authorization refused), `internal`.

A machine `id` parameter takes what the command line does: a name, the start of a name, an ID or the start of one.

Start every connection with `engine.hello` (`{"client": "name", "protocol": 1}`), which answers the engine's `version`, `protocol`, `pid`, `socket`, `machines_dir`, the number of `running` machines and `started_at`.

## Methods

| Method | Parameters | Result |
|---|---|---|
| `engine.hello` | `client`, `protocol` | Engine information |
| `engine.shutdown` | `stop_machines` | The engine exits (refused while machines run, unless `stop_machines`) |
| `events.subscribe` | | Events follow on this connection |
| `vm.list` | | `MachineSummary[]` |
| `vm.get` | `id` | `MachineDetails`: summary, configuration, directory, disks, what runs |
| `vm.create` | `CreateParams`: `name`, `os`, `vcpus`, `memory_mib`, `disk_gib`, `disk_bus`, `existing_disk`, `copy_disk`, `iso`, `start`, `config` | `MachineDetails` |
| `vm.update` | `id`, `config` (a whole `vm.toml` as JSON) | `{machine, restart_required}` |
| `vm.delete` | `id` | |
| `vm.clone` | `id`, `name`, `linked` | `MachineDetails` |
| `vm.import` | `path` | `MachineDetails` |
| `vm.start` | `id` | `MachineSummary` |
| `vm.stop` | `id`, `mode` (`shutdown`, `power_off`), `wait`, `timeout_s` | `MachineSummary` |
| `vm.reboot`, `vm.reset`, `vm.pause`, `vm.resume` | `id` | |
| `vm.keys` | `id`, `keys` (Linux key codes) or `combo` (`"ctrl+alt+delete"`) | |
| `vm.type` | `id`, `text` | Characters typed |
| `vm.screenshot` | `id` | `{width, height, png}` (base64) |
| `vm.clipboard` | `id`, `text` | |
| `vm.resize_display` | `id`, `width`, `height`, `scale_permille` | Whether the guest took it |
| `vm.usb.attach`, `vm.usb.detach` | `id`, `device` (`vvvv:pppp`) | |
| `vm.media` | `id`, `index`, `path` (null ejects) | |
| `vm.disk.add` | `id`, `size_gib` or `existing`, `bus`, `format` | `MachineDetails` |
| `vm.disk.resize` | `id`, `index`, `size_gib` | |
| `vm.disk.remove` | `id`, `index`, `delete_file` | |
| `vm.snapshot.list` | `id` | `Snapshot[]` |
| `vm.snapshot.create`, `.revert`, `.delete` | `id`, `name` | |
| `vm.log` | `id`, `lines` | QEMU's log |
| `vm.command_line` | `id` | `{args, notices}` |
| `vm.headset` | `id`, `show` | |
| `host.info` | `refresh` | `HostReport`: QEMU builds, capabilities and their fixes |
| `host.devices` | | `HostDevices`: PCI, USB, cameras, render nodes, bridges, taps |
| `host.fix` | `ids` | `{ok, output, relogin}` |
| `display.open` | `id` | `Frame` |
| `display.wait` | `after`, `timeout_ms` | `Frame` |

## Events

After `events.subscribe`, the engine sends `{"event": {"type": …, …}}`:

| Type | |
|---|---|
| `machine_added`, `machine_changed` | `machine`: its summary (state, guest, notices…) |
| `machine_removed` | `id` |
| `stats` | `id`, `usage` (`cpu`, `memory`, `disk_read`, `disk_write`), every two seconds while it runs |
| `notice` | `id`, `level` (`info`, `warning`, `error`), `text` |
| `clipboard` | `id`, `text`: the guest's clipboard changed |
| `progress` | `task`, `text`, `fraction`, `done`: installing packages and the like |
| `host_changed` | What the host has changed: ask `host.info` again |

## The screen

A connection that calls `display.open` carries one machine's screen. The picture is in shared memory: `Frame.shm` names a file in the machine's runtime directory, which the client maps read-only. It starts with a 32-byte header (`magic` `"VCSC"`, `version`, `width`, `height`, `stride`, a reserved word, and `seq`, a 64-bit counter bumped after every change), then BGRX pixels from byte 4096, `stride` bytes a row. A new file is made when the size changes; the old one stays valid while it is mapped.

`display.wait {"after": SEQ}` answers when the picture is newer than `SEQ` (or after `timeout_ms`, with the same `seq`), with the rectangles that changed since (`damage`, `[x, y, w, h]`; empty means all of it), whether the picture is `ready`, and whether the machine has stopped (`closed`). A client draws, then waits again: it never gets more pictures than it can draw.

Input goes the other way, as notifications on the same connection, in guest pixels:

```json
{"method": "input.key", "params": {"evdev": 30, "keysym": 97, "down": true}}
{"method": "input.pointer", "params": {"x": 640, "y": 400, "buttons": 1}}
{"method": "input.scroll", "params": {"x": 640, "y": 400, "dx": 0, "dy": -1}}
```

`evdev` is the Linux key code of the physical key; `buttons` has bit 0 for the left button, 1 middle, 2 right, 5 back, 6 forward; negative `dy` scrolls up.
