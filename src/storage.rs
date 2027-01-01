//! Two alternating startup slots followed by two read-only legacy sectors.
use crate::MAX_SOURCE;
use embedded_storage::nor_flash::{NorFlash, ReadNorFlash};

const PAGE: usize = 256;
const SECTOR: u32 = 4096;
const SLOT: u32 = 4 * SECTOR;
const MAGIC: &[u8; 8] = b"MRUST02\0";
const LEGACY_MAGIC: &[u8; 8] = b"MRUST01\0";
/// Writable space reserved immediately before the first legacy sector.
pub const WRITABLE_BYTES: u32 = 2 * SLOT;
const _: () = assert!(MAX_SOURCE + PAGE == SLOT as usize);
type Result<T> = core::result::Result<T, &'static str>;

/// CRC-32/ISO-HDLC for transfer and storage corruption detection.
pub fn checksum(bytes: &[u8]) -> u32 {
    !update(!0, bytes)
}

fn update(mut crc: u32, bytes: &[u8]) -> u32 {
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    crc
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Empty,
    Unknown,
    Incomplete,
    Valid {
        generation: u32,
        length: usize,
        crc: u32,
    },
}

impl Slot {
    fn generation(self) -> Option<u32> {
        match self {
            Self::Valid { generation, .. } => Some(generation),
            _ => None,
        }
    }
}

fn base<F: ReadNorFlash>(flash: &F, legacy: u32) -> Result<u32> {
    if !legacy.is_multiple_of(SECTOR)
        || !PAGE.is_multiple_of(F::READ_SIZE)
        || legacy
            .checked_add(2 * SECTOR)
            .is_none_or(|end| end as usize > flash.capacity())
    {
        return Err("invalid flash layout");
    }
    legacy
        .checked_sub(WRITABLE_BYTES)
        .ok_or("invalid flash layout")
}

fn inspect(flash: &mut impl ReadNorFlash, addr: u32, size: u32) -> Result<Slot> {
    let capacity = size as usize - PAGE;
    let (meta, data, magic) = if size == SECTOR {
        (addr, addr + PAGE as u32, LEGACY_MAGIC)
    } else {
        (addr + capacity as u32, addr, MAGIC)
    };
    let mut header = [0; PAGE];
    flash
        .read(meta, &mut header)
        .map_err(|_| "cannot read header")?;
    let field = |i| u32::from_le_bytes(header[i..i + 4].try_into().unwrap());
    let blank = header == [0xff; PAGE];
    let length = if blank { 0 } else { field(12) as usize };
    if !blank
        && (&header[..8] != magic
            || length > capacity
            || checksum(&header[..20]) != field(20)
            || header[24..].iter().any(|&b| b != 0xff))
    {
        return Ok(Slot::Unknown);
    }

    // Save already holds the full source. Stream the old slot one page at a time,
    // carrying up to three bytes of an unfinished UTF-8 character to the next page.
    let mut page = [0; PAGE + 3];
    let mut carry = 0;
    let mut utf8 = true;
    let mut crc = !0;
    for offset in (0..capacity).step_by(PAGE) {
        flash
            .read(data + offset as u32, &mut page[carry..carry + PAGE])
            .map_err(|_| "cannot read source")?;
        let used = length.saturating_sub(offset).min(PAGE);
        let end = carry + used;
        if page[end..carry + PAGE].iter().any(|&b| b != 0xff) {
            return Ok(Slot::Unknown);
        }
        if used > 0 {
            crc = update(crc, &page[carry..end]);
            carry = match core::str::from_utf8(&page[..end]) {
                Ok(_) => 0,
                Err(e) if e.error_len().is_none() => {
                    page.copy_within(e.valid_up_to()..end, 0);
                    end - e.valid_up_to()
                }
                Err(_) => {
                    utf8 = false;
                    0
                }
            };
        }
    }
    if blank {
        Ok(Slot::Empty)
    } else if !utf8 || carry != 0 || !crc != field(16) {
        Ok(Slot::Incomplete)
    } else {
        Ok(Slot::Valid {
            generation: field(8),
            length,
            crc: !crc,
        })
    }
}

/// Place the newest valid slot first, preserving the state of its neighbor.
fn pair(flash: &mut impl ReadNorFlash, addr: u32, size: u32) -> Result<[(u32, Slot); 2]> {
    let mut slots = [
        (addr, inspect(flash, addr, size)?),
        (addr + size, inspect(flash, addr + size, size)?),
    ];
    if slots[1].1.generation() > slots[0].1.generation() {
        slots.swap(0, 1);
    }
    Ok(slots)
}

/// Read the newest valid script, falling back to the old format before migration.
/// Pass the same first legacy sector offset used by microRust 0.3.0.
pub fn load<'a>(
    flash: &mut impl ReadNorFlash,
    legacy: u32,
    buf: &'a mut [u8; MAX_SOURCE],
) -> Result<&'a str> {
    let start = base(flash, legacy)?;
    for (addr, size) in [(start, SLOT), (legacy, SECTOR)] {
        let [(addr, Slot::Valid { length, crc, .. }), _] = pair(flash, addr, size)? else {
            continue;
        };
        if length == 0 {
            return Ok("");
        }
        let data = if size == SECTOR {
            addr + PAGE as u32
        } else {
            addr
        };
        flash
            .read(data, &mut buf[..length.next_multiple_of(PAGE)])
            .map_err(|_| "cannot read source")?;
        if checksum(&buf[..length]) != crc {
            return Err("startup program changed while reading");
        }
        return core::str::from_utf8(&buf[..length]).map_err(|_| "invalid startup text");
    }
    Ok("")
}

fn write_page(flash: &mut impl NorFlash, addr: u32, page: &[u8; PAGE]) -> Result<()> {
    flash
        .write(addr, page)
        .map_err(|_| "startup write failed")?;
    let mut check = [0; PAGE];
    flash
        .read(addr, &mut check)
        .map_err(|_| "startup verification failed")?;
    if &check != page {
        return Err("startup mismatch");
    }
    Ok(())
}

/// Replace the inactive 16 KiB slot. The two sectors at and after legacy are read-only.
pub fn save<F: NorFlash>(flash: &mut F, legacy: u32, source: &str) -> Result<()> {
    if source.len() > MAX_SOURCE {
        return Err("source too large");
    }
    if F::ERASE_SIZE != SECTOR as usize || !PAGE.is_multiple_of(F::WRITE_SIZE) {
        return Err("unexpected flash erase or write size");
    }
    let start = base(flash, legacy)?;
    let [first, second] = pair(flash, start, SLOT)?;
    // Saving a script must leave a safe second slot for disabling startup.
    if !source.is_empty() && (first.1 == Slot::Unknown || second.1 == Slot::Unknown) {
        return Err("unknown data in startup area; refusing to erase it");
    }
    let ((addr, state), generation) = match first.1.generation() {
        Some(n) => (second, n.checked_add(1).ok_or("save counter exhausted")?),
        None if first.1 == Slot::Unknown => (second, 1),
        None => (first, 1),
    };
    if state == Slot::Unknown {
        return Err("unknown data in startup area; refusing to erase it");
    }
    flash.erase(addr, addr + SLOT).map_err(|_| "erase failed")?;
    if inspect(flash, addr, SLOT)? != Slot::Empty {
        return Err("erase verification failed");
    }

    // Claim the erased slot before programming it. A missing payload byte is
    // 0xff, which cannot occur in UTF-8. Only a complete, CRC-checked slot loads.
    let mut page = [0xff; PAGE];
    page[..8].copy_from_slice(MAGIC);
    page[8..12].copy_from_slice(&generation.to_le_bytes());
    page[12..16].copy_from_slice(&(source.len() as u32).to_le_bytes());
    page[16..20].copy_from_slice(&checksum(source.as_bytes()).to_le_bytes());
    let header_crc = checksum(&page[..20]);
    page[20..24].copy_from_slice(&header_crc.to_le_bytes());
    write_page(flash, addr + MAX_SOURCE as u32, &page)?;
    for (i, chunk) in source.as_bytes().chunks(PAGE).enumerate() {
        page[..chunk.len()].copy_from_slice(chunk);
        page[chunk.len()..].fill(0xff);
        write_page(flash, addr + (i * PAGE) as u32, &page)?;
    }
    Ok(())
}
