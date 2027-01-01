use embedded_storage::nor_flash::{ErrorType, NorFlash, NorFlashErrorKind, ReadNorFlash};
use microrust::{
    MAX_SOURCE,
    storage::{WRITABLE_BYTES, checksum, load, save},
};

const PAGE: usize = 256;
const SECTOR: usize = 4096;
const SLOT: usize = 4 * SECTOR;
const FIRST: usize = SECTOR;
const SECOND: usize = FIRST + SLOT;
const LEGACY: u32 = (SECOND + SLOT) as u32;

#[derive(Clone)]
struct Flash {
    bytes: Vec<u8>,
    until_failure: usize,
    fail_read: Option<usize>,
    damage_write: Option<usize>,
}

impl Flash {
    fn new() -> Self {
        Self {
            bytes: vec![0xff; LEGACY as usize + 3 * SECTOR],
            until_failure: usize::MAX,
            fail_read: None,
            damage_write: None,
        }
    }

    fn program(&mut self, offset: usize, data: &[u8]) -> Result<(), NorFlashErrorKind> {
        assert!(offset >= FIRST && offset + data.len() <= LEGACY as usize);
        let n = self.until_failure.min(data.len());
        self.bytes[offset..offset + n].copy_from_slice(&data[..n]);
        self.until_failure -= n;
        if n == data.len() {
            Ok(())
        } else {
            Err(NorFlashErrorKind::Other)
        }
    }

    fn seed_legacy(&mut self, index: usize, generation: u32, data: &[u8]) {
        let start = LEGACY as usize + index * SECTOR;
        let sector = &mut self.bytes[start..start + SECTOR];
        sector.fill(0xff);
        sector[..8].copy_from_slice(b"MRUST01\0");
        sector[8..12].copy_from_slice(&generation.to_le_bytes());
        sector[12..16].copy_from_slice(&(data.len() as u32).to_le_bytes());
        sector[16..20].copy_from_slice(&checksum(data).to_le_bytes());
        let crc = checksum(&sector[..20]);
        sector[20..24].copy_from_slice(&crc.to_le_bytes());
        sector[PAGE..PAGE + data.len()].copy_from_slice(data);
    }
}

impl ErrorType for Flash {
    type Error = NorFlashErrorKind;
}

impl ReadNorFlash for Flash {
    const READ_SIZE: usize = 4;
    fn read(&mut self, offset: u32, buf: &mut [u8]) -> Result<(), Self::Error> {
        let start = offset as usize;
        assert!(start.is_multiple_of(Self::READ_SIZE) && buf.len().is_multiple_of(Self::READ_SIZE));
        if self.fail_read == Some(start) {
            return Err(NorFlashErrorKind::Other);
        }
        buf.copy_from_slice(&self.bytes[start..start + buf.len()]);
        Ok(())
    }
    fn capacity(&self) -> usize {
        self.bytes.len()
    }
}

impl NorFlash for Flash {
    const WRITE_SIZE: usize = PAGE;
    const ERASE_SIZE: usize = SECTOR;
    fn erase(&mut self, from: u32, to: u32) -> Result<(), Self::Error> {
        assert_eq!((to - from) as usize, SLOT);
        assert!(matches!(from as usize, FIRST | SECOND));
        self.program(from as usize, &[0xff; SLOT])
    }
    fn write(&mut self, offset: u32, data: &[u8]) -> Result<(), Self::Error> {
        let start = offset as usize;
        assert!(start.is_multiple_of(PAGE));
        assert_eq!(data.len(), PAGE);
        assert!(self.bytes[start..start + PAGE].iter().all(|v| *v == 0xff));
        self.program(start, data)?;
        if self.damage_write == Some(start) {
            self.bytes[start] ^= 1;
        }
        Ok(())
    }
}

#[test]
fn save_load_disable_and_reject_bad_bounds() {
    let mut flash = Flash::new();
    let mut buf = [0; MAX_SOURCE];
    assert_eq!(checksum(b"123456789"), 0xcbf43926);
    assert_eq!(WRITABLE_BYTES as usize, 2 * SLOT);
    assert_eq!(MAX_SOURCE, SLOT - PAGE);
    assert_eq!(load(&mut flash, LEGACY, &mut buf), Ok(""));
    save(&mut flash, LEGACY, "print(\"🦀\")").unwrap();
    assert_eq!(load(&mut flash, LEGACY, &mut buf), Ok("print(\"🦀\")"));
    let full = "x".repeat(MAX_SOURCE);
    save(&mut flash, LEGACY, &full).unwrap();
    assert_eq!(load(&mut flash, LEGACY, &mut buf), Ok(full.as_str()));
    assert!(save(&mut flash, LEGACY, &(full + "x")).is_err());
    save(&mut flash, LEGACY, "").unwrap();
    assert_eq!(load(&mut flash, LEGACY, &mut buf), Ok(""));
    for base in [0, LEGACY + 1, LEGACY + 8192, u32::MAX - 4095] {
        assert!(save(&mut flash, base, "x").is_err());
        assert!(load(&mut flash, base, &mut buf).is_err());
    }
}

#[test]
fn upgrades_without_modifying_legacy_slots_or_honoring_their_higher_generation() {
    let mut flash = Flash::new();
    let mut buf = [0; MAX_SOURCE];
    let full = "x".repeat(SECTOR - PAGE);
    flash.seed_legacy(0, 40, b"old");
    flash.seed_legacy(1, u32::MAX, full.as_bytes());
    let saved = flash.bytes.clone();
    assert_eq!(load(&mut flash, LEGACY, &mut buf), Ok(full.as_str()));
    assert_eq!(flash.bytes, saved);

    for cutoff in [0, SLOT, SLOT + 1, SLOT + 23, SLOT + PAGE + 3] {
        let mut interrupted = flash.clone();
        interrupted.until_failure = cutoff;
        assert!(save(&mut interrupted, LEGACY, "first migration").is_err());
        assert_eq!(load(&mut interrupted, LEGACY, &mut buf), Ok(full.as_str()));
    }
    for source in ["new", "", "another", ""] {
        save(&mut flash, LEGACY, source).unwrap();
        assert_eq!(load(&mut flash, LEGACY, &mut buf), Ok(source));
    }
    assert_eq!(flash.bytes[..FIRST], saved[..FIRST]);
    assert_eq!(flash.bytes[LEGACY as usize..], saved[LEGACY as usize..]);
}

#[test]
fn split_characters_and_invalid_utf8_with_matching_checksums() {
    let mut flash = Flash::new();
    let mut buf = [0; MAX_SOURCE];
    flash.seed_legacy(0, 1, b"fallback");
    for invalid in [b"\xff".as_slice(), b"\xe2\x82", b"abc\x80"] {
        flash.seed_legacy(1, 2, invalid);
        assert_eq!(load(&mut flash, LEGACY, &mut buf), Ok("fallback"));
    }
    for split in 1..=3 {
        let text = format!("{}🦀{}", "x".repeat(PAGE - split), "€".repeat(2000));
        save(&mut flash, LEGACY, &text).unwrap();
        assert_eq!(load(&mut flash, LEGACY, &mut buf), Ok(text.as_str()));
    }
}

#[test]
fn old_script_survives_partial_erase_writes_and_header() {
    let mut base = Flash::new();
    save(&mut base, LEGACY, &"z".repeat(MAX_SOURCE)).unwrap();
    save(&mut base, LEGACY, "previous").unwrap();
    let new = "x".repeat(15_900);
    let payload = SLOT + PAGE;
    let cuts = [
        0,
        1,
        SECTOR,
        MAX_SOURCE,
        SLOT - 1,
        SLOT,
        SLOT + 1,
        SLOT + 8,
        SLOT + 23,
        SLOT + 24,
        payload - 1,
        payload + new.len() - 1,
        payload + new.len(),
        2 * SLOT - 1,
    ];
    let boundaries = (payload..2 * SLOT).step_by(PAGE).flat_map(|i| [i, i + 1]);
    for cutoff in cuts.into_iter().chain(boundaries) {
        let mut flash = base.clone();
        flash.until_failure = cutoff;
        assert!(save(&mut flash, LEGACY, &new).is_err());
        let mut buf = [0; MAX_SOURCE];
        let stored = load(&mut flash, LEGACY, &mut buf).unwrap();
        assert_eq!(
            stored,
            if cutoff < payload + new.len() {
                "previous"
            } else {
                &new
            }
        );
        if cutoff >= payload {
            flash.until_failure = usize::MAX;
            save(&mut flash, LEGACY, "retry").unwrap();
            assert_eq!(load(&mut flash, LEGACY, &mut buf), Ok("retry"));
        }
    }
}

#[test]
fn corrupt_length_or_payload_falls_back() {
    let mut flash = Flash::new();
    save(&mut flash, LEGACY, "old").unwrap();
    save(&mut flash, LEGACY, "new").unwrap();
    for at in [
        0,
        2,
        MAX_SOURCE,
        MAX_SOURCE + 8,
        MAX_SOURCE + 12,
        MAX_SOURCE + 14,
        MAX_SOURCE + 16,
        MAX_SOURCE + 20,
    ] {
        let mut broken = flash.clone();
        broken.bytes[SECOND + at] ^= 0x80;
        assert_eq!(load(&mut broken, LEGACY, &mut [0; MAX_SOURCE]), Ok("old"));
    }
}

#[test]
fn never_formats_unrecognized_storage() {
    for at in [0, 300, MAX_SOURCE - 1, MAX_SOURCE + 99, SLOT - 1] {
        let mut flash = Flash::new();
        flash.bytes[FIRST + at] = 4;
        assert!(save(&mut flash, LEGACY, "new").is_err());
        save(&mut flash, LEGACY, "").unwrap();
        assert_eq!(flash.bytes[FIRST + at], 4);
        let known = flash.bytes.clone();
        assert!(save(&mut flash, LEGACY, "again").is_err());
        assert_eq!(flash.bytes, known);
        assert_eq!(load(&mut flash, LEGACY, &mut [0; MAX_SOURCE]), Ok(""));
    }

    let mut flash = Flash::new();
    save(&mut flash, LEGACY, "active").unwrap();
    flash.until_failure = SLOT + 8;
    assert!(save(&mut flash, LEGACY, "interrupted").is_err());
    flash.until_failure = usize::MAX;
    let known = flash.bytes.clone();
    assert!(save(&mut flash, LEGACY, "overwrite").is_err());
    assert_eq!(flash.bytes, known);
}

#[test]
fn read_errors_and_faulty_writes_preserve_the_other_copy() {
    let mut flash = Flash::new();
    save(&mut flash, LEGACY, "active").unwrap();
    let known = flash.bytes.clone();
    for at in [FIRST, FIRST + MAX_SOURCE, SECOND, SECOND + MAX_SOURCE] {
        flash.fail_read = Some(at);
        assert!(save(&mut flash, LEGACY, "replace").is_err());
        assert_eq!(flash.bytes, known);
    }
    flash.fail_read = None;
    for at in [SECOND, SECOND + MAX_SOURCE] {
        let mut damaged = flash.clone();
        damaged.damage_write = Some(at);
        assert_eq!(
            save(&mut damaged, LEGACY, "replace"),
            Err("startup mismatch")
        );
        assert_eq!(
            load(&mut damaged, LEGACY, &mut [0; MAX_SOURCE]),
            Ok("active")
        );
    }
}
