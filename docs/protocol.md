# The CUBE protocol

The CUBE device is a PCI device (vendor `0xC0BE`, device `0x0001`, class `0xFF0000`) that VirtualCUBE implements in its own process and serves to QEMU over vfio-user. `crates/cube-protocol` is the reference; this page summarizes it.

## BARs

| BAR | Size | Contents |
|---|---|---|
| 0 | 4 KiB | 32-bit registers |
| 1 | 4 KiB | MSI-X table (0x000) and pending bits (0x800) |
| 2 | 16 MiB to 1 GiB, a power of two (64-bit, prefetchable) | shared memory |

## Registers (BAR0)

| Offset | Name | Access | |
|---|---|---|---|
| 0x00 | MAGIC | R | `"CUBE"` (0x45425543) |
| 0x04 | VERSION | R | major << 16 \| minor |
| 0x08, 0x0C | HOST_FEATURES | R | features the host offers |
| 0x10, 0x14 | GUEST_FEATURES | RW | features the guest accepts (masked by the host's) |
| 0x18 | STATUS | RW | ACKNOWLEDGE 1, DRIVER_OK 2, FAILED 0x80; writing 0 resets |
| 0x20, 0x24 | SHM_SIZE | R | size of BAR2 |
| 0x28 | IRQ_STATUS | R, clears | pending causes for INTx (bit n = vector n) |
| 0x2C | IRQ_MASK | RW | causes the guest does not want |
| 0x30 | DOORBELL | W | the guest wrote to its ring |
| 0x34 | GENERATION | R | increments with every reset |

Vectors: 0 configuration, 1 ring. With MSI-X each has its own message; with INTx the guest reads IRQ_STATUS (and the configuration space's interrupt status bit is set while one is pending).

## Bring-up

1. Check MAGIC and the major VERSION.
2. Write STATUS = 0 (reset), then ACKNOWLEDGE.
3. Read HOST_FEATURES, write GUEST_FEATURES.
4. Map BAR2 and read its header; check it against SHM_SIZE.
5. Write STATUS = ACKNOWLEDGE | DRIVER_OK. The host then sends `Hello`.

## Shared memory (BAR2)

```
0x0000_0000  header (one page): "CUBS", version, generation, size, ring offsets and
             capacity, slot offset, size and count
0x0000_1000  host-to-guest ring
...          guest-to-host ring
...          surface slots (2 MiB aligned; 8 to 32 MiB each, up to 8)
```

A ring is a single-producer, single-consumer byte ring: `head` (producer) at +0, `tail` (consumer) at +64, `wake` at +128, data at +256. Counters run freely; records are an 8-byte header (length) and the payload, padded to 8, and may wrap. A consumer that finds the ring empty sets `wake`, checks again, and sleeps; a producer that sees `wake` after publishing clears it and notifies (the guest writes DOORBELL; the host raises vector 1).

Slots carry large data the rings only point to: captured frames (guest to host, every slot but the last) and camera frames (host to guest, the last slot). The writer owns a slot until the reader sends `SurfaceRelease`.

## Messages

A message is a 16-bit kind and its fields, little-endian; strings and byte strings are a 32-bit length and the bytes. Unknown kinds are skipped, so minor versions add messages freely; trailing bytes are ignored, so they can add fields at the end.

| Kind | Message | Direction |
|---|---|---|
| 0x0101 | Hello { version, role, features, software } | both |
| 0x0102 | Heartbeat { seq, uptime_ms } | both |
| 0x0103 | ClipboardText { text } | both |
| 0x0104 | ClipboardPng { data } | both |
| 0x0105 | SurfaceRelease { slot } | both |
| 0x0106 | Error { code, text } | both |
| 0x0201 | SetTime { unix_nanos } | host → guest |
| 0x0202 | Power { action } | host → guest |
| 0x0203 | DisplayResize { width, height, scale_permille } | host → guest |
| 0x0204 | CaptureStart { max_fps } | host → guest |
| 0x0205 | CaptureStop | host → guest |
| 0x0206 | Key { evdev code, pressed } | host → guest |
| 0x0207 | Pointer { x, y (0..65535), buttons } | host → guest |
| 0x0208 | Scroll { dx, dy (1/120 notch) } | host → guest |
| 0x0209 | CameraStart { width, height, fourcc, fps } | host → guest |
| 0x020A | CameraFrame { slot, len, seq } | host → guest |
| 0x020B | CameraStop | host → guest |
| 0x020C | NetTune { mac, queues } | host → guest |
| 0x020D | QueryInfo | host → guest |
| 0x0301 | GuestInfo { os, os_name, kernel, hostname, addresses } | guest → host |
| 0x0302 | GpuInfo { apis, renderer, driver } | guest → host |
| 0x0303 | FrameReady { slot, width, height, stride, format, seq, damage } | guest → host |
| 0x0304 | Cursor { width, height, hot_x, hot_y, data } | guest → host |
| 0x0305 | Session { logged_in, locked } | guest → host |
| 0x0306 | Log { level, text } | guest → host |
