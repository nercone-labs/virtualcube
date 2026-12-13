/*
 * The control codes of the cubepci driver, shared with the guest agent
 * (crates/cube-agent/src/transport/windows.rs keeps the same numbers).
 *
 * Open \\.\CubePci, then:
 *   IOCTL_CUBE_READ_REG   in: ULONG offset             out: ULONG value
 *   IOCTL_CUBE_WRITE_REG  in: CUBE_WRITE_REG                out: -
 *   IOCTL_CUBE_MAP_SHM    in: -                        out: CUBE_SHM_MAPPING
 *                         maps BAR2 into the calling process until its handle is closed
 *   IOCTL_CUBE_WAIT_IRQ   in: -                        out: ULONG causes (bit n = vector n)
 *                         completes at the next interrupt; cancel it to stop waiting
 */
#pragma once

#define CUBE_DEVICE_TYPE 0x22 /* FILE_DEVICE_UNKNOWN */
#define CUBE_CTL(fn) CTL_CODE(CUBE_DEVICE_TYPE, (fn), METHOD_BUFFERED, FILE_ANY_ACCESS)

#define IOCTL_CUBE_READ_REG  CUBE_CTL(0x800)
#define IOCTL_CUBE_WRITE_REG CUBE_CTL(0x801)
#define IOCTL_CUBE_MAP_SHM   CUBE_CTL(0x802)
#define IOCTL_CUBE_WAIT_IRQ  CUBE_CTL(0x803)

#define CUBE_SYMLINK L"\\DosDevices\\CubePci"
#define CUBE_REGS_SIZE 0x1000

typedef struct _CUBE_WRITE_REG {
    ULONG Offset;
    ULONG Value;
} CUBE_WRITE_REG;

typedef struct _CUBE_SHM_MAPPING {
    ULONGLONG Address;
    ULONGLONG Size;
} CUBE_SHM_MAPPING;
