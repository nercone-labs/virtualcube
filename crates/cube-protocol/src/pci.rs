//! The PCI identity and register map of the CUBE device.

/// The vendor ID of the CUBE device.
///
/// Not assigned by the PCI-SIG: it is chosen from IDs that no released device uses, and only
/// ever appears inside VirtualCUBE guests. It changes to an assigned ID before 1.0, together
/// with the major protocol version.
pub const VENDOR_ID: u16 = 0xC0BE;
/// The device ID of the CUBE device.
pub const DEVICE_ID: u16 = 0x0001;
/// The subsystem vendor ID.
pub const SUBSYSTEM_VENDOR_ID: u16 = VENDOR_ID;
/// The subsystem ID.
pub const SUBSYSTEM_ID: u16 = 0x0001;
/// The revision of the device; follows the major protocol version.
pub const REVISION: u8 = 1;
/// Base class 0xFF ("device does not fit any defined class"), subclass 0, interface 0.
pub const CLASS_CODE: u32 = 0xFF_00_00;

/// The BAR of the registers.
pub const BAR_REGS: u8 = 0;
/// The size of the register BAR.
pub const BAR_REGS_SIZE: u64 = 0x1000;
/// The BAR of the MSI-X table and pending bit array.
pub const BAR_MSIX: u8 = 1;
/// The size of the MSI-X BAR.
pub const BAR_MSIX_SIZE: u64 = 0x1000;
/// Offset of the MSI-X table in its BAR.
pub const MSIX_TABLE_OFFSET: u32 = 0x000;
/// Offset of the MSI-X pending bit array in its BAR.
pub const MSIX_PBA_OFFSET: u32 = 0x800;
/// The BAR of the shared memory (64-bit, prefetchable).
pub const BAR_SHM: u8 = 2;

/// The smallest shared memory: rings and one 1080p surface slot.
pub const SHM_MIN_SIZE: u64 = 16 << 20;
/// The default shared memory: rings and three 4K surface slots.
pub const SHM_DEFAULT_SIZE: u64 = 128 << 20;
/// The largest shared memory.
pub const SHM_MAX_SIZE: u64 = 1 << 30;

/// MSI-X vectors, and the bits of [`reg::IRQ_STATUS`] for INTx.
pub mod vector {
    /// The device's status or configuration changed (reset, shared memory remapped).
    pub const CONFIG: u16 = 0;
    /// The host wrote to the host-to-guest ring.
    pub const RING: u16 = 1;
    /// The number of vectors.
    pub const COUNT: u16 = 2;
}

/// Offsets of the 32-bit registers in BAR0. Accesses are 32 bits wide and aligned.
pub mod reg {
    /// Read-only: [`super::REGS_MAGIC`].
    pub const MAGIC: u32 = 0x00;
    /// Read-only: the host's [`crate::PROTOCOL_VERSION`].
    pub const VERSION: u32 = 0x04;
    /// Read-only: the host's [`crate::features`], low half.
    pub const HOST_FEATURES_LO: u32 = 0x08;
    /// Read-only: the host's features, high half.
    pub const HOST_FEATURES_HI: u32 = 0x0C;
    /// Read-write: the features the guest accepts, low half.
    pub const GUEST_FEATURES_LO: u32 = 0x10;
    /// Read-write: the features the guest accepts, high half.
    pub const GUEST_FEATURES_HI: u32 = 0x14;
    /// Read-write: the driver status ([`super::status`]); writing 0 resets the device.
    pub const STATUS: u32 = 0x18;
    /// Read-only: the size of the shared memory BAR, low half.
    pub const SHM_SIZE_LO: u32 = 0x20;
    /// Read-only: the size of the shared memory BAR, high half.
    pub const SHM_SIZE_HI: u32 = 0x24;
    /// Read to clear: pending interrupt causes (bit n = vector n), for INTx.
    pub const IRQ_STATUS: u32 = 0x28;
    /// Read-write: interrupt causes the guest does not want (bit n = vector n).
    pub const IRQ_MASK: u32 = 0x2C;
    /// Write-only: the guest wrote to the guest-to-host ring (any value).
    pub const DOORBELL: u32 = 0x30;
    /// Read-only: increments whenever the host resets the shared memory.
    pub const GENERATION: u32 = 0x34;
}

/// [`reg::MAGIC`]: "CUBE" in little-endian.
pub const REGS_MAGIC: u32 = u32::from_le_bytes(*b"CUBE");

/// Bits of [`reg::STATUS`].
pub mod status {
    /// The guest found the device.
    pub const ACKNOWLEDGE: u32 = 1 << 0;
    /// The guest's driver set its features and mapped the shared memory.
    pub const DRIVER_OK: u32 = 1 << 1;
    /// The guest gave up on the device.
    pub const FAILED: u32 = 1 << 7;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_is_sane() {
        assert_eq!(REGS_MAGIC.to_le_bytes(), *b"CUBE");
        assert!(MSIX_PBA_OFFSET as u64 >= vector::COUNT as u64 * 16);
        assert!(SHM_MIN_SIZE.is_power_of_two() && SHM_DEFAULT_SIZE.is_power_of_two() && SHM_MAX_SIZE.is_power_of_two());
    }
}
