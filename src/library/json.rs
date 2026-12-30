use super::{Bool, Float, Int, Native, Result, Value, Vm, text::TEXT_SIZE};
use core::fmt::Write;
use core_json::{ConstStack, Deserializer};
use heapless::String;

type Text = String<TEXT_SIZE>;
const INVALID: &str = "invalid JSON or nesting too deep";
const FULL: &str = "JSON result exceeds 1024 bytes";

fn quote(out: &mut Text, s: &str) -> Result<()> {
    out.push('"').map_err(|_| FULL)?;
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
        .map_err(|_| FULL)?;
    }
    out.push('"').map_err(|_| FULL)
}

// Use a fixed stack, consume the whole object and reject trailing non-JSON data.
fn field(input: &str, key: &str, op: Native, out: &mut Text) -> Result<Option<Value>> {
    use Native::*;
    let mut bytes = input.as_bytes();
    let mut found = None;
    let err = |_| INVALID;
    {
        let mut reader = Deserializer::<_, ConstStack<8>>::new(&mut bytes).map_err(err)?;
        let mut fields = reader.value().map_err(err)?.fields().map_err(err)?;
        while let Some(item) = fields.next() {
            let mut field = item.map_err(err)?;
            let mut chars = key.chars();
            let mut matches = true;
            for ch in field.key() {
                matches &= Some(ch.map_err(err)?) == chars.next();
            }
            if op == IsObject || !matches || chars.next().is_some() {
                continue;
            }
            if found.is_some() {
                return Err("duplicate JSON field");
            }
            let value = field.value();
            found = Some(match op {
                JsonInt => Int(value
                    .to_number()
                    .map_err(|_| "expected a JSON number")?
                    .i64()
                    .and_then(|n| i32::try_from(n).ok())
                    .ok_or("expected an exact JSON i32")?),
                JsonFloat => Float(
                    value
                        .to_number()
                        .map_err(|_| "expected a JSON number")?
                        .f64()
                        .ok_or("JSON number out of range")? as f32,
                ),
                JsonBool => Bool(value.to_bool().map_err(|_| "expected a JSON boolean")?),
                JsonStr => {
                    for ch in value.to_str().map_err(|_| "expected a JSON string")? {
                        out.push(ch.map_err(err)?).map_err(|_| FULL)?;
                    }
                    Value::Unit
                }
                _ => Bool(true),
            });
        }
    }
    end(bytes)?;
    Ok(found)
}

fn end(bytes: &[u8]) -> Result<()> {
    if bytes
        .iter()
        .all(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
    {
        Ok(())
    } else {
        Err(INVALID)
    }
}

fn read_array(s: &str, values: &mut [i32]) -> Result<usize> {
    let mut bytes = s.as_bytes();
    let mut n = 0;
    let err = |_| INVALID;
    {
        let mut de = Deserializer::<_, ConstStack<8>>::new(&mut bytes).map_err(err)?;
        let mut items = de.value().map_err(err)?.iterate().map_err(err)?;
        while let Some(item) = items.next() {
            let x = item
                .map_err(err)?
                .to_number()
                .map_err(|_| "expected integer array")?
                .i64()
                .and_then(|n| i32::try_from(n).ok())
                .ok_or("expected an exact JSON i32")?;
            *values.get_mut(n).ok_or("destination array too small")? = x;
            n += 1;
        }
    }
    end(bytes)?;
    Ok(n)
}

impl Vm {
    pub(super) fn json(&mut self, op: Native, a: Value, b: Value, c: Value) -> Result<Value> {
        use Native::*;
        let mut out = Text::new();
        match op {
            JsonQuote => quote(&mut out, self.string(a)?)?,
            JsonArray => {
                let r = self.array_range(a, false)?;
                out.push('[').map_err(|_| FULL)?;
                for (i, n) in self.data[r].iter().enumerate() {
                    if i != 0 {
                        out.push(',').map_err(|_| FULL)?;
                    }
                    write!(out, "{n}").map_err(|_| FULL)?;
                }
                out.push(']').map_err(|_| FULL)?;
            }
            JsonParse => {
                let r = self.array_range(b, true)?;
                let mut words = [0; crate::ARRAY_WORDS];
                let n = read_array(self.string(a)?, &mut words[..r.len()])?;
                self.data[r][..n].copy_from_slice(&words[..n]);
                return Ok(Int(n as i32));
            }
            IsObject => return Ok(Bool(field(self.string(a)?, "", op, &mut out).is_ok())),
            _ => {
                let obj = self.string(a)?;
                let key = self.string(b)?;
                let value = field(obj, key, op, &mut out)?;
                match op {
                    JsonHas => return Ok(Bool(value.is_some())),
                    AddInt | AddFloat | AddBool | AddStr => {
                        if value.is_some() {
                            return Err("JSON field already exists");
                        }
                        let prefix = obj.trim_end().strip_suffix('}').ok_or(INVALID)?;
                        out.push_str(prefix).map_err(|_| FULL)?;
                        if prefix.trim() != "{" {
                            out.push(',').map_err(|_| FULL)?;
                        }
                        quote(&mut out, key)?;
                        out.push(':').map_err(|_| FULL)?;
                        match c {
                            Int(n) => write!(out, "{n}").map_err(|_| FULL)?,
                            Float(n) if n.is_finite() => write!(out, "{n}").map_err(|_| FULL)?,
                            Bool(n) => write!(out, "{n}").map_err(|_| FULL)?,
                            Value::Text(..) => quote(&mut out, self.string(c)?)?,
                            _ => return Err("invalid JSON value"),
                        }
                        out.push('}').map_err(|_| FULL)?;
                    }
                    _ => {
                        let v = value.ok_or("JSON field not found")?;
                        if op != JsonStr {
                            return Ok(v);
                        }
                    }
                }
            }
        }
        self.store_text(&out)
    }
}
