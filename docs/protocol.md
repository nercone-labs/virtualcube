# The CUBE protocol

The CUBE device is how the guest agent and VirtualCUBE talk. It is a PCI device that VirtualCUBE implements in its own process and serves to QEMU over vfio-user. Messages and frames go through shared memory; the device's registers are used only to set it up and to send interrupts.

The reference implementation is `crates/cube-protocol` (`no_std`, used by both sides). This page describes protocol version 1.0.

## The PCI device

| | |
|---|---|
| Vendor, device | `0xC0BE`, `0x0001` (subsystem the same; revision 1). The vendor ID is not assigned by the PCI-SIG and will change before 1.0 |
| Class | `0xFF0000` (unassigned) |
| Interrupts | MSI-X with two vectors, or INTx |

| BAR | Size | Contents |
|---|---|---|
| 0 | 4 KiB | 32-bit registers |
| 1 | 4 KiB | MSI-X table at `0x000`, pending bits at `0x800` |
| 2 | 16 MiB to 1 GiB, a power of two; 64-bit, prefetchable | Shared memory (128 MiB by default) |

Interrupt vectors: **0** for configuration changes, **1** for "the host wrote to its ring".

## Registers (BAR 0)

All registers are 32 bits. 64-bit values are split into a low (`LO`) and a high (`HI`) half.

| Offset | Name | Access | |
|---|---|---|---|
| `0x00` | MAGIC | R | `"CUBE"` as a little-endian u32 (`0x45425543`) |
| `0x04` | VERSION | R | `major << 16 \| minor` |
| `0x08`, `0x0C` | HOST_FEATURES | R | Features the host offers |
| `0x10`, `0x14` | GUEST_FEATURES | RW | Features the guest uses; masked by the host's |
| `0x18` | STATUS | RW | ACKNOWLEDGE `0x01`, DRIVER_OK `0x02`, FAILED `0x80`. Writing 0 resets the device |
| `0x20`, `0x24` | SHM_SIZE | R | Size of BAR 2 |
| `0x28` | IRQ_STATUS | R, clears on read | Pending interrupt causes for INTx, bit *n* for vector *n* |
| `0x2C` | IRQ_MASK | RW | Causes the guest does not want |
| `0x30` | DOORBELL | W | The guest wrote to its ring |
| `0x34` | GENERATION | R | Incremented by every reset |

With INTx, the guest reads IRQ_STATUS to learn the cause; the interrupt status bit of the configuration space is set while a cause is pending.

## Features

| Bit | Name | |
|---|---|---|
| 0 | CLIPBOARD | Clipboard sharing |
| 1 | DISPLAY_CAPTURE | The guest captures its screen into slots |
| 2 | INPUT_INJECT | The host sends keyboard and pointer input to the agent |
| 3 | CAMERA | The host sends camera frames |
| 4 | TIME_SYNC | The host sets the guest's clock |
| 5 | NET_TUNING | The host suggests network queue counts |
| 6 | GPU_INFO | The guest reports its GPU |
| 7 | DISPLAY_RESIZE | The host asks for screen sizes |
| 8 | POWER | The host asks the guest to shut down, restart, suspend or lock |

## Bring-up

1. Check MAGIC, and that VERSION's major number is one the guest knows.
2. Write 0 to STATUS (reset), then ACKNOWLEDGE.
3. Read HOST_FEATURES and write the features the guest uses to GUEST_FEATURES.
4. Map BAR 2 and check its header (below) against SHM_SIZE.
5. Write ACKNOWLEDGE | DRIVER_OK to STATUS. The host then sends `Hello`.

A reset (STATUS = 0) clears the rings; the guest starts again from step 2. GENERATION tells a guest that the device was reset under it.

## Shared memory (BAR 2)

```
0x0000_0000  header, one page
0x0000_1000  host-to-guest ring (1 MiB of data)
...          guest-to-host ring (1 MiB of data)
...          surface slots: 2 MiB aligned, 8 to 32 MiB each, up to 8
```

The header, all fields little-endian:

| Offset | Field |
|---|---|
| `0x00` | Magic, `"CUBS"` |
| `0x04` | Protocol version |
| `0x08` | Generation |
| `0x10` | Size of the shared memory (u64) |
| `0x18`, `0x20` | Offsets of the host-to-guest and guest-to-host rings (u64) |
| `0x28` | Ring capacity in bytes (u32) |
| `0x2C` | Number of slots (u32) |
| `0x30`, `0x38` | Offset of the first slot and size of each slot (u64) |

### Rings

Each direction has a single-producer, single-consumer byte ring:

| Offset in the ring | |
|---|---|
| `+0` | `head`, written by the producer |
| `+64` | `tail`, written by the consumer |
| `+128` | `wake`, set by a consumer that is about to sleep |
| `+256` | Data |

`head` and `tail` count bytes and run freely (they are not wrapped to the capacity). A record is an 8-byte header holding its length, then the payload, padded to 8 bytes; a record may wrap around the end of the data.

Waking: a consumer that finds the ring empty sets `wake`, checks the ring again, and sleeps. A producer that sees `wake` set after publishing a record clears it and notifies the other side: the guest writes DOORBELL, the host raises vector 1. Under load nobody sleeps, so no interrupts are sent; when idle, nobody spins.

Neither side trusts what the other writes. Each keeps its own counter in private memory and only publishes it to the ring. It reads the other side's counter once per operation, and treats as corruption a ring with `head - tail` above the capacity, or a record longer than 256 KiB or than the bytes published. A record is copied out of the ring before it is decoded. On corruption, the guest resets the device.

### Slots

Slots carry data too large for the rings: captured frames (guest to host, in every slot but the last) and camera frames (host to guest, in the last slot). A message on the ring says which slot holds new data. The writer owns a slot until the reader sends `SurfaceRelease` for it.

## Messages

A message is a 16-bit kind followed by its fields, all little-endian. Strings and byte strings are a 32-bit length followed by the bytes. A reader skips message kinds it does not know and ignores bytes after the fields it knows, so a minor version can add messages, and add fields at the end of a message.

| Kind | Message | Direction |
|---|---|---|
| `0x0101` | Hello { version, role, features, software } | both |
| `0x0102` | Heartbeat { seq, uptime_ms } | both |
| `0x0103` | ClipboardText { text } | both |
| `0x0104` | ClipboardPng { data } | both |
| `0x0105` | SurfaceRelease { slot } | both |
| `0x0106` | Error { code, text } | both |
| `0x0201` | SetTime { unix_nanos } | host → guest |
| `0x0202` | Power { action } | host → guest |
| `0x0203` | DisplayResize { width, height, scale_permille } | host → guest |
| `0x0204` | CaptureStart { max_fps } | host → guest |
| `0x0205` | CaptureStop | host → guest |
| `0x0206` | Key { evdev code, pressed } | host → guest |
| `0x0207` | Pointer { x, y (0 to 65535), buttons } | host → guest |
| `0x0208` | Scroll { dx, dy (in 1/120 of a notch) } | host → guest |
| `0x0209` | CameraStart { width, height, fourcc, fps } | host → guest |
| `0x020A` | CameraFrame { slot, len, seq } | host → guest |
| `0x020B` | CameraStop | host → guest |
| `0x020C` | NetTune { mac, queues } | host → guest |
| `0x020D` | QueryInfo | host → guest |
| `0x0301` | GuestInfo { os, os_name, kernel, hostname, addresses } | guest → host |
| `0x0302` | GpuInfo { apis, renderer, driver } | guest → host |
| `0x0303` | FrameReady { slot, width, height, stride, format, seq, damage } | guest → host |
| `0x0304` | Cursor { width, height, hot_x, hot_y, data } | guest → host |
| `0x0305` | Session { logged_in, locked } | guest → host |
| `0x0306` | Log { level, text } | guest → host |

The exact field types are in `crates/cube-protocol/src/message.rs`.

## Key codes

`Key` carries Linux evdev codes (`KEY_*`), which name physical keys whatever the keyboard layout. `cube_protocol::keymap` maps them to set-1 scan codes the way [keycodemapdb](https://gitlab.com/keycodemap/keycodemapdb) does (the table QEMU and VNC clients share), and from the key names of the host's windowing system.

A few keys need care on Windows, where the agent injects them by virtual key rather than by scan code: Pause (whose set-1 sequence `E1 1D 45` has no single code; the table gives it QEMU's `E0 46`), Num Lock, F13 to F24, and Hangul and Hanja (which send one byte and no release).
