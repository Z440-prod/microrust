use super::{Bool, Float, Int, Native, Result, Value, Vm};
use core::fmt::Write;
use heapless::String;

pub(super) const TEXT_SIZE: usize = 1024;
const TOO_LONG: &str = "computed text exceeds 1024 bytes";

impl Vm {
    pub(super) fn string(&self, v: Value) -> Result<&str> {
        self.text(v).ok_or("expected valid text")
    }

    /// Keep literal offsets pinned and move live handles together.
    pub(in crate::vm) fn compact_text(&mut self) {
        self.compact_records();
        let p = &mut self.program;
        let mut start = p
            .code
            .literals()
            .filter_map(|v| match v {
                Value::Text(_, end) => Some(end),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        while usize::from(start) < p.strings.len() {
            let mut end = p.strings.len() as u16;
            let mut live_end = start;
            for v in p
                .globals
                .iter()
                .filter_map(|g| g.value)
                .chain(self.stack.iter().copied())
                .chain(self.saved.iter().copied())
                .chain(self.fields.iter().copied())
            {
                if let Value::Text(a, b) = v
                    && a < b
                {
                    if a <= start {
                        live_end = live_end.max(b);
                    } else {
                        end = end.min(a);
                    }
                }
            }
            if live_end > start {
                start = live_end;
                continue;
            }
            drop(p.strings.drain(usize::from(start)..usize::from(end)));
            for v in p
                .globals
                .iter_mut()
                .filter_map(|g| g.value.as_mut())
                .chain(self.stack.iter_mut())
                .chain(self.saved.iter_mut())
                .chain(self.fields.iter_mut())
            {
                if let Value::Text(a, b) = v {
                    if *a == *b {
                        *a = 0;
                        *b = 0;
                    } else if *a >= end {
                        *a -= end - start;
                        *b -= end - start;
                    }
                }
            }
        }
    }

    pub(in crate::vm) fn store_text(&mut self, s: &str) -> Result<Value> {
        if s.len() > TEXT_SIZE {
            return Err(TOO_LONG);
        }
        if s.chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\t' | '\n' | '\r'))
        {
            return Err("unsupported control character in text");
        }
        if s.is_empty() {
            return Ok(Value::Text(0, 0));
        }
        if self.program.strings.len() + s.len() > self.program.strings.capacity() {
            self.compact_text();
        }
        let pool = &mut self.program.strings;
        let start = pool.len();
        pool.push_str(s).map_err(|_| "text pool full; use :reset")?;
        Ok(Value::Text(start as u16, pool.len() as u16))
    }

    pub(super) fn text_fn(&mut self, op: Native, a: Value, b: Value, c: Value) -> Result<Value> {
        use Native::*;
        let mut out = String::<TEXT_SIZE>::new();
        match op {
            FromInt => write!(out, "{}", a.int()?).map_err(|_| TOO_LONG)?,
            FromFloat => write!(out, "{}", a.float()?).map_err(|_| TOO_LONG)?,
            FromBool => {
                if let Bool(v) = a {
                    write!(out, "{v}").map_err(|_| TOO_LONG)?;
                } else {
                    return Err("expected bool");
                }
            }
            ParseInt => {
                return self
                    .string(a)?
                    .trim()
                    .parse()
                    .map(Int)
                    .map_err(|_| "expected decimal i32");
            }
            ParseFloat => {
                return self
                    .string(a)?
                    .trim()
                    .parse()
                    .map(Float)
                    .map_err(|_| "expected a decimal number");
            }
            Ord => {
                let mut chars = self.string(a)?.chars();
                let ch = chars.next().ok_or("expected one character")?;
                if chars.next().is_some() {
                    return Err("expected one character");
                }
                return Ok(Int(ch as i32));
            }
            Chr => {
                let ch = char::from_u32(a.int()? as u32).ok_or("invalid Unicode scalar")?;
                out.push(ch).map_err(|_| TOO_LONG)?;
            }
            CharCount => return Ok(Int(self.string(a)?.chars().count() as i32)),
            ByteAt => {
                return self
                    .string(a)?
                    .as_bytes()
                    .get(b.int()? as usize)
                    .map(|&v| Int(v.into()))
                    .ok_or("text index out of bounds");
            }
            Slice | Trim => {
                let Value::Text(base, _) = a else {
                    return Err("expected text");
                };
                let s = self.string(a)?;
                let start;
                let end;
                if op == Trim {
                    start = s.len() - s.trim_start().len();
                    end = start + s.trim().len();
                } else {
                    start = b.int()? as usize;
                    end = c.int()? as usize;
                    s.get(start..end).ok_or("invalid UTF-8 byte range")?;
                }
                return Ok(Value::Text(base + start as u16, base + end as u16));
            }
            StartsWith => return Ok(Bool(self.string(a)?.starts_with(self.string(b)?))),
            EndsWith => return Ok(Bool(self.string(a)?.ends_with(self.string(b)?))),
            TextFind => {
                return Ok(Int(self
                    .string(a)?
                    .find(self.string(b)?)
                    .map_or(-1, |i| i as i32)));
            }
            Concat => {
                out.push_str(self.string(a)?).map_err(|_| TOO_LONG)?;
                out.push_str(self.string(b)?).map_err(|_| TOO_LONG)?;
            }
            Lower | Upper => {
                out.push_str(self.string(a)?).map_err(|_| TOO_LONG)?;
                if op == Lower {
                    out.make_ascii_lowercase();
                } else {
                    out.make_ascii_uppercase();
                }
            }
            Encode => {
                let r = self.array_range(b, true)?;
                let Value::Text(start, end) = a else {
                    return Err("expected text");
                };
                let s = self
                    .program
                    .strings
                    .get(start as usize..end as usize)
                    .ok_or("invalid text")?;
                if s.len() > r.len() {
                    return Err("destination array too small");
                }
                for (word, byte) in self.data[r].iter_mut().zip(s.bytes()) {
                    *word = i32::from(byte);
                }
                return Ok(Int(s.len() as i32));
            }
            Decode => {
                let range = self.array_range(a, false)?;
                let data = self.data[range]
                    .get(..b.int()? as usize)
                    .ok_or("invalid byte count")?;
                let mut buf = [0; crate::ARRAY_WORDS];
                for (byte, &word) in buf.iter_mut().zip(data) {
                    *byte = u8::try_from(word).map_err(|_| "invalid UTF-8 byte")?;
                }
                let s = core::str::from_utf8(&buf[..data.len()]).map_err(|_| "invalid UTF-8")?;
                return self.store_text(s);
            }
            _ => return Err("unknown text operation"),
        }
        self.store_text(&out)
    }
}
