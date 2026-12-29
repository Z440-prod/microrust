//! Two alternating sectors with a header written only after the new source is verified.
use crate::MAX_SOURCE;
use embedded_storage::nor_flash::{NorFlash, ReadNorFlash};

const PAGE: usize = 256;
const SECTOR: u32 = 4096;
const MAGIC: &[u8; 8] = b"MRUST01\0";
type Result<T> = core::result::Result<T, &'static str>;

/// CRC-32/ISO-HDLC for transfer and storage corruption detection.
pub fn checksum(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Empty,
    Unknown,
    Corrupt,
    Valid { generation: u32, length: usize },
}

fn inspect(flash: &mut impl ReadNorFlash, addr: u32, buf: &mut [u8; MAX_SOURCE]) -> Result<Slot> {
    let mut header = [0; PAGE];
    flash
        .read(addr, &mut header)
        .map_err(|_| "cannot read header")?;
    flash
        .read(addr + PAGE as u32, buf)
        .map_err(|_| "cannot read source")?;
    if &header[..8] != MAGIC {
        return Ok(if header.iter().chain(buf.iter()).all(|b| *b == 0xff) {
            Slot::Empty
        } else {
            Slot::Unknown
        });
    }
    let field = |i| u32::from_le_bytes(header[i..i + 4].try_into().unwrap());
    let length = field(12) as usize;
    if length > MAX_SOURCE
        || checksum(&header[..20]) != field(20)
        || checksum(&buf[..length]) != field(16)
        || core::str::from_utf8(&buf[..length]).is_err()
    {
        return Ok(Slot::Corrupt);
    }
    Ok(Slot::Valid {
        generation: field(8),
        length,
    })
}

fn latest(
    flash: &mut impl ReadNorFlash,
    base: u32,
    buf: &mut [u8; MAX_SOURCE],
) -> Result<Option<(u32, u32, usize)>> {
    if !base.is_multiple_of(SECTOR)
        || base
            .checked_add(2 * SECTOR)
            .is_none_or(|end| end as usize > flash.capacity())
    {
        return Err("invalid flash layout");
    }
    let mut result = None;
    for addr in [base, base + SECTOR] {
        if let Slot::Valid { generation, length } = inspect(flash, addr, buf)?
            && result.is_none_or(|(_, last, _)| generation > last)
        {
            result = Some((addr, generation, length));
        }
    }
    Ok(result)
}

pub fn load<'a>(
    flash: &mut impl ReadNorFlash,
    base: u32,
    buf: &'a mut [u8; MAX_SOURCE],
) -> Result<&'a str> {
    let Some((addr, generation, length)) = latest(flash, base, buf)? else {
        return Ok("");
    };
    if inspect(flash, addr, buf)? != (Slot::Valid { generation, length }) {
        return Err("startup program changed while reading");
    }
    core::str::from_utf8(&buf[..length]).map_err(|_| "invalid startup text")
}

pub fn save<F: NorFlash>(flash: &mut F, base: u32, source: &str) -> Result<()> {
    if source.len() > MAX_SOURCE {
        return Err("source too large");
    }
    if F::ERASE_SIZE != SECTOR as usize {
        return Err("unexpected flash erase size");
    }
    let mut buf = [0; MAX_SOURCE];
    let last = latest(flash, base, &mut buf)?;
    let (mut addr, generation) = match last {
        None => (base, 1),
        Some((addr, n, _)) => (
            if addr == base { base + SECTOR } else { base },
            n.checked_add(1).ok_or("save counter exhausted")?,
        ),
    };
    if inspect(flash, addr, &mut buf)? == Slot::Unknown {
        if last.is_some() || inspect(flash, base + SECTOR, &mut buf)? == Slot::Unknown {
            return Err("unknown data in startup area; refusing to erase it");
        }
        addr = base + SECTOR;
    }
    flash
        .erase(addr, addr + SECTOR)
        .map_err(|_| "erase failed")?;
    buf.fill(0xff);
    let len = source.len();
    buf[..len].copy_from_slice(source.as_bytes());
    if len > 0 {
        flash
            .write(addr + PAGE as u32, &buf[..len.next_multiple_of(PAGE)])
            .map_err(|_| "source write failed")?;
    }
    flash
        .read(addr + PAGE as u32, &mut buf)
        .map_err(|_| "source verification failed")?;
    if &buf[..len] != source.as_bytes() {
        return Err("source mismatch");
    }
    let mut header = [0xff; PAGE];
    header[..8].copy_from_slice(MAGIC);
    header[8..12].copy_from_slice(&generation.to_le_bytes());
    header[12..16].copy_from_slice(&(len as u32).to_le_bytes());
    header[16..20].copy_from_slice(&checksum(source.as_bytes()).to_le_bytes());
    let header_crc = checksum(&header[..20]);
    header[20..24].copy_from_slice(&header_crc.to_le_bytes());
    flash.write(addr, &header).map_err(|_| "commit failed")?;
    if inspect(flash, addr, &mut buf)?
        != (Slot::Valid {
            generation,
            length: len,
        })
        || &buf[..len] != source.as_bytes()
    {
        return Err("commit verification failed");
    }
    Ok(())
}
