use super::{Float, Int, Native, Result, Value, Vm};
use crate::ARRAY_WORDS;
use base64::{Engine, engine::general_purpose::STANDARD};
use heapless::Vec;

impl Vm {
    pub(super) fn codec(&mut self, op: Native, a: Value, b: Value) -> Result<Value> {
        use Native::*;
        let mut bytes = [0u8; ARRAY_WORDS];
        if matches!(op, Unhex | Base64Decode) {
            let input = self.string(a)?.as_bytes();
            let dst = self.array_range(b, true)?;
            let n = if op == Unhex {
                if !input.len().is_multiple_of(2) || input.len() / 2 > dst.len() {
                    return Err("expected an even hex length fitting the destination");
                }
                for (pair, out) in input.as_chunks::<2>().0.iter().zip(&mut bytes) {
                    let nibble = |ch: u8| char::from(ch).to_digit(16).ok_or("invalid hex digit");
                    *out = (nibble(pair[0])? * 16 + nibble(pair[1])?) as u8;
                }
                input.len() / 2
            } else {
                STANDARD
                    .decode_slice(input, &mut bytes[..dst.len()])
                    .map_err(|_| "invalid padded base64 or destination too small")?
            };
            for (dest, &byte) in self.data[dst].iter_mut().zip(&bytes[..n]) {
                *dest = i32::from(byte);
            }
            return Ok(Int(n as i32));
        }
        let src = self.array_range(a, false)?;
        let bytes = &mut bytes[..src.len()];
        for (byte, &word) in bytes.iter_mut().zip(&self.data[src]) {
            *byte = u8::try_from(word).map_err(|_| "expected a byte array")?;
        }
        let mut output = [0u8; super::text::TEXT_SIZE];
        let n = match op {
            Hex => {
                if bytes.len() > output.len() / 2 {
                    return Err("hex result too long");
                }
                let digits = b"0123456789abcdef";
                for (byte, word) in bytes.iter().zip(output.as_chunks_mut::<2>().0.iter_mut()) {
                    word[0] = digits[(byte >> 4) as usize];
                    word[1] = digits[(byte & 15) as usize];
                }
                bytes.len() * 2
            }
            Base64Encode => STANDARD
                .encode_slice(bytes, &mut output)
                .map_err(|_| "base64 result too long")?,
            Crc32 => return Ok(Int(crate::storage::checksum(bytes) as i32)),
            Crc16 => {
                let mut crc = 0xffff_u16;
                for &v in bytes.iter() {
                    crc ^= u16::from(v) << 8;
                    for _ in 0..8 {
                        crc = (crc << 1) ^ if crc & 0x8000 != 0 { 0x1021 } else { 0 };
                    }
                }
                return Ok(Int(i32::from(crc)));
            }
            _ => return Err("unknown encoding"),
        };
        self.store_text(core::str::from_utf8(&output[..n]).map_err(|_| "invalid encoding")?)
    }

    pub(super) fn binary_format(&mut self, op: Native, args: [Value; 6]) -> Result<Value> {
        use Native::*;
        let [fmt, buffer, offset, values, ..] = args;
        if op == FloatBits {
            return Ok(Int(fmt.float()?.to_bits() as i32));
        }
        if op == FromBits {
            return Ok(Float(f32::from_bits(fmt.int()? as u32)));
        }
        let mut spec = self.string(fmt)?.bytes();
        let little = match spec.next() {
            Some(b'<') => true,
            Some(b'>' | b'!') => false,
            _ => return Err("struct format needs <, > or ! byte order"),
        };
        let mut fields = Vec::<u8, ARRAY_WORDS>::new();
        let mut size = 0;
        let mut count = 0;
        let mut repeats = None;
        for token in spec {
            if token.is_ascii_digit() {
                let n = repeats.unwrap_or(0) * 10 + usize::from(token - b'0');
                if n > ARRAY_WORDS {
                    return Err("format count exceeds array capacity");
                }
                repeats = Some(n);
                continue;
            }
            let width = match token {
                b'x' | b'b' | b'B' => 1,
                b'h' | b'H' => 2,
                b'i' | b'I' => 4,
                _ => return Err("unsupported struct field"),
            };
            let n = repeats.take().unwrap_or(1);
            size += width * n;
            if n == 0 || size > ARRAY_WORDS {
                return Err("invalid or oversized struct format");
            }
            if token != b'x' {
                count += n;
            }
            for _ in 0..n {
                fields.push(token).map_err(|_| "too many fields")?;
            }
        }
        if repeats.is_some() || size == 0 {
            return Err("incomplete struct format");
        }
        if op == CalcSize {
            return Ok(Int(size as i32));
        }
        let pack = op == Pack;
        let range = self.array_range(buffer, pack)?;
        let values = self.array_range(values, !pack)?;
        let offset = usize::try_from(offset.int()?).map_err(|_| "negative struct offset")?;
        if offset > range.len() || size > range.len() - offset {
            return Err("struct exceeds byte buffer");
        }
        if count != values.len() {
            return Err("wrong number of struct values");
        }
        let range = range.start + offset..range.start + offset + size;
        // Stage the entire operation so errors and aliases cannot leave partially written fields.
        let mut staged = [0i32; ARRAY_WORDS];
        let mut index = 0;
        let mut byte = 0;
        for &token in &fields {
            if token == b'x' {
                byte += 1;
                continue;
            }
            let width = match token {
                b'b' | b'B' => 1,
                b'h' | b'H' => 2,
                _ => 4,
            };
            let shift = 32 - width * 8;
            let extend = |raw: u32| {
                if token.is_ascii_lowercase() {
                    ((raw << shift) as i32) >> shift
                } else {
                    (raw << shift >> shift) as i32
                }
            };
            let value = if pack {
                self.data[values.start + index]
            } else {
                0
            };
            if pack && extend(value as u32) != value {
                return Err("integer does not fit struct field");
            }
            let mut raw = 0u32;
            for k in 0..width {
                let bits = (if little { k } else { width - 1 - k }) * 8;
                if pack {
                    staged[byte] = (value >> bits) & 255;
                } else {
                    let b = u8::try_from(self.data[range.start + byte])
                        .map_err(|_| "invalid struct byte")?;
                    raw |= u32::from(b) << bits;
                }
                byte += 1;
            }
            if !pack {
                staged[index] = extend(raw);
            }
            index += 1;
        }
        let target = if pack { range } else { values };
        let n = target.len();
        self.data[target].copy_from_slice(&staged[..n]);
        Ok(Int(size as i32))
    }
}
