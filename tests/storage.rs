use embedded_storage::nor_flash::{ErrorType, NorFlash, NorFlashErrorKind, ReadNorFlash};
use microrust::{
    MAX_SOURCE,
    storage::{checksum, load, save},
};

#[derive(Clone)]
struct Flash {
    bytes: [u8; 8192],
    until_failure: usize,
}

impl Flash {
    fn new() -> Self {
        Self {
            bytes: [0xff; 8192],
            until_failure: usize::MAX,
        }
    }

    fn program(&mut self, offset: usize, data: &[u8]) -> Result<(), NorFlashErrorKind> {
        let n = self.until_failure.min(data.len());
        self.bytes[offset..offset + n].copy_from_slice(&data[..n]);
        self.until_failure -= n;
        if n == data.len() {
            Ok(())
        } else {
            Err(NorFlashErrorKind::Other)
        }
    }
}

impl ErrorType for Flash {
    type Error = NorFlashErrorKind;
}

impl ReadNorFlash for Flash {
    const READ_SIZE: usize = 1;
    fn read(&mut self, offset: u32, buf: &mut [u8]) -> Result<(), Self::Error> {
        buf.copy_from_slice(&self.bytes[offset as usize..offset as usize + buf.len()]);
        Ok(())
    }
    fn capacity(&self) -> usize {
        self.bytes.len()
    }
}

impl NorFlash for Flash {
    const WRITE_SIZE: usize = 256;
    const ERASE_SIZE: usize = 4096;
    fn erase(&mut self, from: u32, to: u32) -> Result<(), Self::Error> {
        assert_eq!(to - from, 4096);
        assert!(from.is_multiple_of(4096));
        self.program(from as usize, &[0xff; 4096])
    }
    fn write(&mut self, offset: u32, data: &[u8]) -> Result<(), Self::Error> {
        assert!(offset.is_multiple_of(256));
        assert!(data.len().is_multiple_of(256));
        assert!(
            self.bytes[offset as usize..offset as usize + data.len()]
                .iter()
                .all(|v| *v == 0xff)
        );
        self.program(offset as usize, data)
    }
}

#[test]
fn save_load_disable_and_reject_bad_bounds() {
    let mut flash = Flash::new();
    let mut buf = [0; MAX_SOURCE];
    assert_eq!(checksum(b"123456789"), 0xcbf43926);
    assert_eq!(load(&mut flash, 0, &mut buf), Ok(""));
    save(&mut flash, 0, "print(\"🦀\")").unwrap();
    assert_eq!(load(&mut flash, 0, &mut buf), Ok("print(\"🦀\")"));
    let full = "x".repeat(MAX_SOURCE);
    save(&mut flash, 0, &full).unwrap();
    assert_eq!(load(&mut flash, 0, &mut buf), Ok(full.as_str()));
    assert!(save(&mut flash, 0, &(full + "x")).is_err());
    save(&mut flash, 0, "").unwrap();
    assert_eq!(load(&mut flash, 0, &mut buf), Ok(""));
    assert!(save(&mut flash, u32::MAX - 4095, "x").is_err());
    assert!(save(&mut flash, 1, "x").is_err());
}

#[test]
fn old_script_survives_partial_erase_writes_and_header() {
    let mut base = Flash::new();
    save(&mut base, 0, "first").unwrap();
    save(&mut base, 0, "previous").unwrap();
    let new = "x".repeat(900);
    for cutoff in [
        0, 1, 200, 4095, 4096, 4097, 4300, 4999, 5120, 5127, 5140, 5143, 5144, 5375,
    ] {
        let mut flash = base.clone();
        flash.until_failure = cutoff;
        assert!(save(&mut flash, 0, &new).is_err());
        let mut buf = [0; MAX_SOURCE];
        let stored = load(&mut flash, 0, &mut buf).unwrap();
        assert!(stored == "previous" || stored == new);
        if cutoff < 5144 {
            assert_eq!(stored, "previous");
        }
    }
}

#[test]
fn corrupt_length_or_payload_falls_back() {
    let mut flash = Flash::new();
    save(&mut flash, 0, "old").unwrap();
    save(&mut flash, 0, "new").unwrap();
    for at in [8, 12, 14, 16, 20, 256, 258] {
        let mut broken = flash.clone();
        broken.bytes[4096 + at] ^= 0x80;
        assert_eq!(load(&mut broken, 0, &mut [0; MAX_SOURCE]), Ok("old"));
    }
}

#[test]
fn never_formats_unrecognized_storage() {
    let mut flash = Flash::new();
    flash.bytes[300] = 4;
    save(&mut flash, 0, "new").unwrap();
    assert_eq!(flash.bytes[300], 4);
    let known = flash.bytes;
    assert!(save(&mut flash, 0, "again").is_err());
    assert_eq!(flash.bytes, known);
}
