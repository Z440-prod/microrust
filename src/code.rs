use super::{Binary, Mode, Op, Value};
use crate::{Error, MAX_SOURCE, Position};
use heapless::Vec;

pub(super) const CAPACITY: usize = 4096;
const WIDE: usize = 768;

// Byte pairs keep the literal aligned to one byte, leaving room for both enum tags.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Literal {
    Int([u8; 2]),
    Bool(bool),
    Unit,
    Pin(u8, Mode),
    WideInt([u8; 2]),
    Float([u8; 2]),
    Text([u8; 2]),
    Array([u8; 2]),
    Pwm,
    I2c,
    Spi,
    Uart,
}

pub(crate) struct Code {
    ops: Vec<Op<Literal>, CAPACITY>,
    locations: [Position; CAPACITY],
    wide: Vec<u32, WIDE>,
}

const _: () = assert!(MAX_SOURCE < u16::MAX as usize);
const _: () = assert!(size_of::<Op<Literal>>() == 4);

impl Code {
    pub const fn new() -> Self {
        Self {
            ops: Vec::new(),
            locations: [Position { line: 0, column: 0 }; CAPACITY],
            wide: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.ops.len()
    }

    pub fn op(&self, pc: usize) -> Option<Op<Literal>> {
        self.ops.get(pc).copied()
    }

    pub fn position(&self, pc: usize) -> Position {
        self.locations[pc]
    }

    pub fn push(&mut self, op: Op, at: Position) -> Result<(), Error> {
        if self.ops.is_full() {
            return Err(at.error("instruction limit reached"));
        }
        let packed = match op {
            Op::Const(v) => Op::Const(self.literal(v, at)?),
            Op::Load(s) => Op::Load(s),
            Op::Store(s) => Op::Store(s),
            Op::Neg => Op::Neg,
            Op::Not => Op::Not,
            Op::Binary(b) => Op::Binary(b),
            Op::BinaryImmediate(b, n) => Op::BinaryImmediate(b, n),
            Op::BinarySlot(b, s) => Op::BinarySlot(b, s),
            Op::Index => Op::Index,
            Op::SetIndex => Op::SetIndex,
            Op::Slice => Op::Slice,
            Op::Array(n) => Op::Array(n),
            Op::List(n) => Op::List(n),
            Op::Record(id) => Op::Record(id),
            Op::Variant(id, i) => Op::Variant(id, i),
            Op::Field(id) => Op::Field(id),
            Op::SetField(id, keep) => Op::SetField(id, keep),
            Op::Dup => Op::Dup,
            Op::Unscope(n) => Op::Unscope(n),
            Op::NoMatch => Op::NoMatch,
            Op::Try(to) => Op::Try(to),
            Op::EndTry => Op::EndTry,
            Op::Repeat(to, n) => Op::Repeat(to, n),
            Op::Pop(n) => Op::Pop(n),
            Op::Jump(to) => Op::Jump(to),
            Op::Range(to) => Op::Range(to),
            Op::Inclusive(to) => Op::Inclusive(to),
            Op::Each(to) => Op::Each(to),
            Op::Branch { to, kind } => Op::Branch { to, kind },
            Op::CheckBool => Op::CheckBool,
            Op::Call { to, args } => Op::Call { to, args },
            Op::Return => Op::Return,
            Op::Builtin(b) => Op::Builtin(b),
            Op::Echo => Op::Echo,
        };
        self.locations[self.len()] = at;
        self.ops
            .push(packed)
            .map_err(|_| at.error("instruction limit reached"))
    }

    pub fn fuse_binary(&mut self, rhs_start: u16, op: Binary, at: Position) -> bool {
        let pc = rhs_start as usize;
        if self.len() != pc + 1 {
            return false;
        }
        self.ops[pc] = match self.ops[pc] {
            Op::Const(Literal::Int(n)) => Op::BinaryImmediate(op, u16::from_le_bytes(n)),
            Op::Load(slot) => Op::BinarySlot(op, slot),
            _ => return false,
        };
        self.locations[pc] = at;
        true
    }

    pub fn patch(&mut self, index: u16, end: u16) {
        match &mut self.ops[index as usize] {
            Op::Branch { to, .. } | Op::Jump(to) | Op::Try(to) => *to = end,
            _ => unreachable!(),
        }
    }

    fn literal(&mut self, v: Value, at: Position) -> Result<Literal, Error> {
        let mut store = |bits| {
            let i = self.wide.len() as u16;
            self.wide
                .push(bits)
                .map_err(|_| at.error("wide literal limit reached; use :reset"))?;
            Ok::<_, Error>(i.to_le_bytes())
        };
        Ok(match v {
            Value::Int(n) if (0..=65535).contains(&n) => Literal::Int((n as u16).to_le_bytes()),
            Value::Int(n) => Literal::WideInt(store(n as u32)?),
            Value::Float(x) => Literal::Float(store(x.to_bits())?),
            Value::Text(a, b) => Literal::Text(store(u32::from(a) | u32::from(b) << 16)?),
            Value::Array(a, b) => Literal::Array(store(u32::from(a) | u32::from(b) << 16)?),
            Value::Unit => Literal::Unit,
            Value::Bool(b) => Literal::Bool(b),
            Value::Pin(pin, mode) => Literal::Pin(pin, mode),
            Value::Pwm => Literal::Pwm,
            Value::I2c => Literal::I2c,
            Value::Spi => Literal::Spi,
            Value::Uart => Literal::Uart,
            Value::Record(..) | Value::Variant(..) => unreachable!(),
        })
    }

    pub fn resolve(&self, v: Literal) -> Value {
        let wide = |i| self.wide[u16::from_le_bytes(i) as usize];
        match v {
            Literal::Int(n) => Value::Int(u16::from_le_bytes(n).into()),
            Literal::WideInt(i) => Value::Int(wide(i) as i32),
            Literal::Float(i) => Value::Float(f32::from_bits(wide(i))),
            Literal::Text(i) => Value::Text(wide(i) as u16, (wide(i) >> 16) as u16),
            Literal::Array(i) => Value::Array(wide(i) as u16, (wide(i) >> 16) as u16),
            Literal::Unit => Value::Unit,
            Literal::Bool(b) => Value::Bool(b),
            Literal::Pin(pin, mode) => Value::Pin(pin, mode),
            Literal::Pwm => Value::Pwm,
            Literal::I2c => Value::I2c,
            Literal::Spi => Value::Spi,
            Literal::Uart => Value::Uart,
        }
    }

    pub fn literals(&self) -> impl Iterator<Item = Value> + '_ {
        self.ops.iter().filter_map(|op| match op {
            Op::Const(v) => Some(self.resolve(*v)),
            _ => None,
        })
    }

    pub fn truncate(&mut self, len: usize) {
        use Literal::{Array, Float, Text, WideInt};
        if len == 0 {
            self.wide.clear();
        } else if !self.wide.is_empty() && len < self.len() {
            // Pool entries are appended in instruction order, including failed submissions.
            if let Some(first) = self.ops[len..].iter().find_map(|op| match op {
                Op::Const(WideInt(i) | Float(i) | Text(i) | Array(i)) => Some(*i),
                _ => None,
            }) {
                self.wide.truncate(u16::from_le_bytes(first) as usize);
            }
        }
        self.ops.truncate(len);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::Slot;

    #[test]
    fn full_code_keeps_exact_source_locations() {
        let mut code = Code::new();
        let last = MAX_SOURCE as u16 + 1;
        for pc in 0..CAPACITY {
            let line = pc as u16 + 1;
            let at = Position {
                line,
                column: last + 1 - line,
            };
            code.push(Op::Const(Value::Int(65535)), at).unwrap();
            assert_eq!(code.position(pc), at);
        }
        let at = Position {
            line: last,
            column: 1,
        };
        assert_eq!(code.push(Op::Echo, at).unwrap_err().at, at);
        assert!(code.op(CAPACITY).is_none());
        assert!(code.wide.is_empty());
        code.truncate(0);
        code.push(Op::Jump(0), at).unwrap();
        code.patch(0, CAPACITY as u16);
        assert_eq!(code.position(0), at);
        assert!(matches!(code.op(0), Some(Op::Jump(n)) if n as usize == CAPACITY));
    }

    #[test]
    fn wide_literals_reclaim_temporary_slots_and_preserve_retained_code() {
        let mut code = Code::new();
        let at = Position {
            line: 12,
            column: 301,
        };
        let kept = [
            Value::Int(i32::MIN),
            Value::Int(i32::MAX),
            Value::Text(2040, 4096),
            Value::Float(-f32::MIN_POSITIVE),
            Value::Bool(false),
            Value::Pin(255, Mode::Output),
        ];
        for v in kept {
            code.push(Op::Const(v), at).unwrap();
        }
        for _ in 0..2 {
            code.push(Op::Neg, at).unwrap();
            for _ in code.wide.len()..WIDE {
                code.push(Op::Const(Value::Int(65536)), at).unwrap();
            }
            let error = code.push(Op::Const(Value::Float(1.0)), at).unwrap_err();
            assert!(error.message.contains("wide literal"));
            assert_eq!(error.at, at);
            code.truncate(kept.len());
            assert!(code.literals().eq(kept));
        }
        code.truncate(0);
        assert!(code.wide.is_empty());
    }

    #[test]
    fn fusion_requires_a_single_small_integer_or_slot() {
        let mut code = Code::new();
        let rhs = Position { line: 1, column: 5 };
        let at = Position { line: 1, column: 3 };
        code.push(Op::Const(Value::Int(65535)), rhs).unwrap();
        assert!(code.fuse_binary(0, Binary::Add, at));
        assert!(matches!(
            code.op(0),
            Some(Op::BinaryImmediate(Binary::Add, 65535))
        ));
        assert_eq!(code.position(0), at);
        code.push(Op::Load(Slot::Local(63)), rhs).unwrap();
        assert!(!code.fuse_binary(0, Binary::Add, at));
        assert!(code.fuse_binary(1, Binary::Mul, at));
        assert!(matches!(
            code.op(1),
            Some(Op::BinarySlot(Binary::Mul, Slot::Local(63)))
        ));
        code.push(Op::Const(Value::Int(65536)), rhs).unwrap();
        assert!(!code.fuse_binary(2, Binary::Add, at));
        assert_eq!(code.position(2), rhs);
        assert_eq!(code.literals().next(), Some(Value::Int(65536)));
    }
}
