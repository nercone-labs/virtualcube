//! The layout of the shared memory (BAR2).
//!
//! ```text
//! 0x0000_0000  ShmHeader (one page)
//! 0x0000_1000  host-to-guest ring (RING_HEADER_SIZE + capacity)
//! ...          guest-to-host ring
//! ...          surface slots, each SURFACE_ALIGN aligned
//! ```
//!
//! The host computes the layout with [`Layout::for_size`] and writes it into the header; the
//! guest reads the header back with [`ShmHeader::read`] and checks it with
//! [`Layout::validate`], so a guest never trusts offsets that point outside the BAR.

use crate::ring::RING_HEADER_SIZE;

/// "CUBS" in little-endian: the first word of the shared memory.
pub const SHM_MAGIC: u32 = u32::from_le_bytes(*b"CUBS");
/// The size of the header.
pub const HEADER_SIZE: u64 = 0x1000;
/// The data capacity of each ring.
pub const RING_CAPACITY: u32 = 1 << 20;
/// The alignment of surface slots: a large page, so the host can back them with huge pages.
pub const SURFACE_ALIGN: u64 = 2 << 20;
/// The largest surface: a 3840x2160 BGRA frame, rounded up to [`SURFACE_ALIGN`].
pub const SURFACE_MAX_SLOT: u64 = 32 << 20;
/// The smallest surface: a 1920x1080 BGRA frame, rounded up.
pub const SURFACE_MIN_SLOT: u64 = 8 << 20;
/// The most surface slots.
pub const MAX_SLOTS: u32 = 8;

/// Where the parts of the shared memory are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The size of the whole shared memory.
    pub size: u64,
    /// Offset of the host-to-guest ring (its header).
    pub h2g_offset: u64,
    /// Offset of the guest-to-host ring (its header).
    pub g2h_offset: u64,
    /// The data capacity of each ring, a power of two.
    pub ring_capacity: u32,
    /// Offset of the first surface slot.
    pub slots_offset: u64,
    /// The size of each surface slot.
    pub slot_size: u64,
    /// The number of surface slots.
    pub slot_count: u32,
}

/// Why a layout cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutError {
    /// The size is not a power of two between the minimum and maximum.
    BadSize,
    /// The header does not start with [`SHM_MAGIC`].
    BadMagic,
    /// The major protocol version differs.
    Incompatible,
    /// An offset or size points outside the shared memory, or parts overlap.
    OutOfBounds,
}

impl core::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::BadSize => "shared memory size is not a power of two within limits",
            Self::BadMagic => "shared memory header has a wrong magic",
            Self::Incompatible => "shared memory was written by an incompatible protocol version",
            Self::OutOfBounds => "shared memory layout points outside the memory",
        })
    }
}

#[cfg(feature = "std")]
impl std::error::Error for LayoutError {}

const fn align_up(value: u64, align: u64) -> u64 {
    (value + align - 1) & !(align - 1)
}

impl Layout {
    /// The layout of a shared memory of `size` bytes: the rings, then as many of the largest
    /// slots as fit (at most [`MAX_SLOTS`], at least one; smaller slots when one large slot
    /// does not fit).
    pub fn for_size(size: u64) -> Result<Self, LayoutError> {
        if !size.is_power_of_two() || !(crate::pci::SHM_MIN_SIZE..=crate::pci::SHM_MAX_SIZE).contains(&size) {
            return Err(LayoutError::BadSize);
        }
        let ring_capacity = RING_CAPACITY;
        let h2g_offset = HEADER_SIZE;
        let g2h_offset = h2g_offset + RING_HEADER_SIZE as u64 + ring_capacity as u64;
        let rings_end = g2h_offset + RING_HEADER_SIZE as u64 + ring_capacity as u64;
        let slots_offset = align_up(rings_end, SURFACE_ALIGN);
        let room = size - slots_offset;
        let mut slot_size = SURFACE_MAX_SLOT;
        while slot_size > SURFACE_MIN_SLOT && room / slot_size == 0 {
            slot_size /= 2;
        }
        let slot_count = (room / slot_size).min(MAX_SLOTS as u64) as u32;
        if slot_count == 0 {
            return Err(LayoutError::BadSize);
        }
        Ok(Self { size, h2g_offset, g2h_offset, ring_capacity, slots_offset, slot_size, slot_count })
    }

    /// Checks that every part lies inside the memory and that no two parts overlap.
    pub fn validate(&self) -> Result<(), LayoutError> {
        let ring_len = RING_HEADER_SIZE as u64 + self.ring_capacity as u64;
        let ok = self.ring_capacity.is_power_of_two()
            && self.ring_capacity >= 4096
            && self.h2g_offset >= HEADER_SIZE
            && self.g2h_offset >= self.h2g_offset.saturating_add(ring_len)
            && self.slots_offset >= self.g2h_offset.saturating_add(ring_len)
            && self.slot_count <= MAX_SLOTS
            && self.slot_size.is_multiple_of(4096)
            && self.slots_offset.checked_add(self.slot_size.saturating_mul(self.slot_count as u64)).is_some_and(|end| end <= self.size)
            && self.h2g_offset.is_multiple_of(64)
            && self.g2h_offset.is_multiple_of(64);
        if ok { Ok(()) } else { Err(LayoutError::OutOfBounds) }
    }

    /// The slot the host writes camera frames into: the last, when there are two or more.
    pub fn camera_slot(&self) -> Option<u32> {
        (self.slot_count >= 2).then(|| self.slot_count - 1)
    }

    /// The slots the guest writes captured frames into: all but the camera's.
    pub fn capture_slots(&self) -> core::ops::Range<u32> {
        0..self.camera_slot().unwrap_or(self.slot_count)
    }

    /// The offset of surface slot `index`, or `None` past the last.
    pub fn slot_offset(&self, index: u32) -> Option<u64> {
        (index < self.slot_count).then(|| self.slots_offset + self.slot_size * index as u64)
    }
}

/// The header at the start of the shared memory, as 32- and 64-bit little-endian fields at
/// fixed offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShmHeader {
    /// The host's protocol version.
    pub version: u32,
    /// Increments every time the host resets the shared memory.
    pub generation: u32,
    /// Where everything is.
    pub layout: Layout,
}

mod field {
    pub const MAGIC: usize = 0x00;
    pub const VERSION: usize = 0x04;
    pub const GENERATION: usize = 0x08;
    pub const SIZE: usize = 0x10;
    pub const H2G: usize = 0x18;
    pub const G2H: usize = 0x20;
    pub const RING_CAPACITY: usize = 0x28;
    pub const SLOT_COUNT: usize = 0x2C;
    pub const SLOTS: usize = 0x30;
    pub const SLOT_SIZE: usize = 0x38;
    pub const END: usize = 0x40;
}

/// The bytes the header takes.
pub const HEADER_BYTES: usize = field::END;

fn get_u32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn get_u64(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

impl ShmHeader {
    /// Writes the header into the first [`HEADER_BYTES`] of `bytes`. The magic is written
    /// last, so a reader that sees it sees the rest.
    pub fn write(&self, bytes: &mut [u8]) {
        let bytes = &mut bytes[..HEADER_BYTES];
        let l = &self.layout;
        bytes[field::VERSION..][..4].copy_from_slice(&self.version.to_le_bytes());
        bytes[field::GENERATION..][..4].copy_from_slice(&self.generation.to_le_bytes());
        bytes[field::SIZE..][..8].copy_from_slice(&l.size.to_le_bytes());
        bytes[field::H2G..][..8].copy_from_slice(&l.h2g_offset.to_le_bytes());
        bytes[field::G2H..][..8].copy_from_slice(&l.g2h_offset.to_le_bytes());
        bytes[field::RING_CAPACITY..][..4].copy_from_slice(&l.ring_capacity.to_le_bytes());
        bytes[field::SLOT_COUNT..][..4].copy_from_slice(&l.slot_count.to_le_bytes());
        bytes[field::SLOTS..][..8].copy_from_slice(&l.slots_offset.to_le_bytes());
        bytes[field::SLOT_SIZE..][..8].copy_from_slice(&l.slot_size.to_le_bytes());
        core::sync::atomic::fence(core::sync::atomic::Ordering::Release);
        bytes[field::MAGIC..][..4].copy_from_slice(&SHM_MAGIC.to_le_bytes());
    }

    /// Reads and checks the header of a shared memory of `bar_size` bytes.
    pub fn read(bytes: &[u8], bar_size: u64) -> Result<Self, LayoutError> {
        if bytes.len() < HEADER_BYTES {
            return Err(LayoutError::OutOfBounds);
        }
        if get_u32(bytes, field::MAGIC) != SHM_MAGIC {
            return Err(LayoutError::BadMagic);
        }
        core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
        let version = get_u32(bytes, field::VERSION);
        if !crate::compatible(version, crate::PROTOCOL_VERSION) {
            return Err(LayoutError::Incompatible);
        }
        let layout = Layout {
            size: get_u64(bytes, field::SIZE),
            h2g_offset: get_u64(bytes, field::H2G),
            g2h_offset: get_u64(bytes, field::G2H),
            ring_capacity: get_u32(bytes, field::RING_CAPACITY),
            slots_offset: get_u64(bytes, field::SLOTS),
            slot_size: get_u64(bytes, field::SLOT_SIZE),
            slot_count: get_u32(bytes, field::SLOT_COUNT),
        };
        if layout.size > bar_size {
            return Err(LayoutError::OutOfBounds);
        }
        layout.validate()?;
        Ok(Self { version, generation: get_u32(bytes, field::GENERATION), layout })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pci::{SHM_DEFAULT_SIZE, SHM_MAX_SIZE, SHM_MIN_SIZE};

    #[test]
    fn layouts_of_every_size_are_valid() {
        let mut size = SHM_MIN_SIZE;
        while size <= SHM_MAX_SIZE {
            let layout = Layout::for_size(size).unwrap();
            layout.validate().unwrap();
            assert!(layout.slot_count >= 1);
            size *= 2;
        }
    }

    #[test]
    fn default_holds_three_4k_frames() {
        let layout = Layout::for_size(SHM_DEFAULT_SIZE).unwrap();
        assert_eq!(layout.slot_size, SURFACE_MAX_SLOT);
        assert_eq!(layout.slot_count, 3);
        assert_eq!(layout.camera_slot(), Some(2));
        assert_eq!(layout.capture_slots(), 0..2);
        assert!(3840 * 2160 * 4 <= layout.slot_size);
    }

    #[test]
    fn minimum_holds_one_1080p_frame() {
        let layout = Layout::for_size(SHM_MIN_SIZE).unwrap();
        assert!(1920 * 1080 * 4 <= layout.slot_size);
    }

    #[test]
    fn rejects_bad_sizes() {
        assert_eq!(Layout::for_size(SHM_MIN_SIZE + 1), Err(LayoutError::BadSize));
        assert_eq!(Layout::for_size(SHM_MIN_SIZE / 2), Err(LayoutError::BadSize));
        assert_eq!(Layout::for_size(SHM_MAX_SIZE * 2), Err(LayoutError::BadSize));
    }

    #[test]
    fn header_round_trip_and_checks() {
        let layout = Layout::for_size(SHM_MIN_SIZE).unwrap();
        let header = ShmHeader { version: crate::PROTOCOL_VERSION, generation: 3, layout };
        let mut bytes = [0u8; HEADER_BYTES];
        assert_eq!(ShmHeader::read(&bytes, SHM_MIN_SIZE), Err(LayoutError::BadMagic));
        header.write(&mut bytes);
        assert_eq!(ShmHeader::read(&bytes, SHM_MIN_SIZE), Ok(header));
        // A BAR smaller than the layout says.
        assert_eq!(ShmHeader::read(&bytes, SHM_MIN_SIZE / 2), Err(LayoutError::OutOfBounds));
        // Slots past the end.
        let mut bad = header;
        bad.layout.slot_count += 4;
        bad.write(&mut bytes);
        assert_eq!(ShmHeader::read(&bytes, SHM_MIN_SIZE), Err(LayoutError::OutOfBounds));
        // Another major version.
        let mut other = header;
        other.version = 2 << 16;
        other.write(&mut bytes);
        assert_eq!(ShmHeader::read(&bytes, SHM_MIN_SIZE), Err(LayoutError::Incompatible));
    }
}
