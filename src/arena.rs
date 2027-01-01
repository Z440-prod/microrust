//! Fixed storage. Relocate live handles only between instructions, never during I/O.
use super::{Error, Program, READ_ONLY, Value, Vm};
use crate::ARRAY_WORDS;
use heapless::Vec;

impl Value {
    pub(super) fn read_only(self) -> Self {
        match self {
            Self::Array(start, n) => Self::Array(start | READ_ONLY, n),
            Self::Record(id, start) => Self::Record(id, start | READ_ONLY),
            _ => self,
        }
    }
}

const DEAD: u16 = u16::MAX;

fn pack<T, const N: usize>(data: &mut Vec<T, N>, locations: &mut [u16; N]) {
    let mut at = 0;
    let mut next = 0;
    data.retain(|_| {
        let live = locations[at] != DEAD;
        if live {
            locations[at] = next;
            next += 1;
        }
        at += 1;
        live
    });
}

fn relocate(offset: &mut u16, locations: &[u16]) {
    if let Some(&next) = locations.get((*offset & !READ_ONLY) as usize)
        && next != DEAD
    {
        *offset = next | (*offset & READ_ONLY);
    }
}

// Fields can only refer to earlier types. Traversal depth is bounded by the type table.
fn mark(p: &Program, fields: &[Value], live: &mut [u16], value: Value) {
    if let Value::Record(id, start) = value
        && let Some(ty) = p.types.get(id as usize)
    {
        let first = (start & !READ_ONLY) as usize;
        let range = first..first + ty.count as usize;
        if let Some(items) = fields.get(range.clone())
            && live[first] == DEAD
        {
            live[range].fill(0);
            for &item in items {
                mark(p, fields, live, item);
            }
        }
    }
}

impl Vm {
    pub(super) fn compact_records(&mut self) {
        if self.fields.is_empty() {
            return;
        }
        let mut map = [DEAD; 256];
        for &v in self
            .program
            .globals
            .iter()
            .filter_map(|g| g.value.as_ref())
            .chain(&self.stack)
            .chain(&self.saved)
        {
            mark(&self.program, &self.fields, &mut map, v);
        }
        pack(&mut self.fields, &mut map);
        for value in self
            .program
            .globals
            .iter_mut()
            .filter_map(|g| g.value.as_mut())
            .chain(&mut self.stack)
            .chain(&mut self.saved)
            .chain(&mut self.fields)
        {
            if let Value::Record(_, start) = value {
                relocate(start, &map);
            }
        }
    }

    pub(super) fn compact_arrays(&mut self) {
        if self.data.is_empty() {
            return;
        }
        let mut map = [DEAD; ARRAY_WORDS];
        for &v in self
            .program
            .globals
            .iter()
            .filter_map(|g| g.value.as_ref())
            .chain(&self.stack)
            .chain(&self.saved)
            .chain(&self.fields)
        {
            if let Value::Array(start, n) = v {
                let first = (start & !READ_ONLY) as usize;
                if let Some(words) = map.get_mut(first..first + n as usize) {
                    words.fill(0);
                }
            }
        }
        pack(&mut self.data, &mut map);
        for value in self
            .program
            .globals
            .iter_mut()
            .filter_map(|g| g.value.as_mut())
            .chain(&mut self.stack)
            .chain(&mut self.saved)
            .chain(&mut self.fields)
        {
            if let Value::Array(start, _) = value {
                relocate(start, &map);
            }
        }
    }

    pub(super) fn ensure_array(&mut self, n: usize) -> Result<(), Error> {
        if self.data.len() + n > ARRAY_WORDS {
            self.compact_records();
            self.compact_arrays();
            if self.data.len() + n > ARRAY_WORDS {
                return Err(self.fail("array storage exhausted"));
            }
        }
        Ok(())
    }

    pub(super) fn new_record(&mut self, id: u8) -> Result<(), Error> {
        let n = self.program.types[id as usize].count as usize;
        if self.fields.len() + n > self.fields.capacity() {
            self.compact_records();
        }
        let start = self.fields.len();
        self.fields
            .resize(start + n, Value::Unit)
            .map_err(|_| self.fail("record storage exhausted"))?;
        self.push(Value::Record(id, start as u16))
    }

    pub(super) fn field_index(&self, value: Value, member: u8) -> Result<(usize, bool), Error> {
        let field = &self.program.members[member as usize];
        if let Value::Record(id, start) = value
            && id == field.owner
        {
            let first = self.program.types[id as usize].first;
            let index = (start & !READ_ONLY) as usize + (member - first) as usize;
            if index < self.fields.len() {
                return Ok((index, start & READ_ONLY != 0));
            }
        }
        Err(self.fail("invalid record handle"))
    }
}
