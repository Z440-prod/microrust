use crate::{Error, LED, Position, TEMPERATURE, compiler};
use crate::{peripherals, types::Kind};
use core::fmt;
use heapless::{String, Vec};
// The upper offset bit protects immutable aliases.
const READ_ONLY: u16 = 1 << 15;

#[path = "code.rs"]
mod code;
use code::Code;
#[path = "arena.rs"]
mod arena;
#[path = "library/mod.rs"]
pub mod library;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Output,
    Input,
    PullUp,
    PullDown,
    Analog,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Value {
    Unit,
    Int(i32),
    Bool(bool),
    Text(u16, u16),
    Pin(u8, Mode),
    Float(f32),
    Array(u16, u16),
    Record(u8, u16),
    Variant(u8, u8),
    Pwm,
    I2c,
    Spi,
    Uart,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Print(Value),
    Sleep(u32),
    SleepUs(u32),
    ClockHz,
    Network(crate::Network),
    Millis,
    Micros,
    Configure(u8, Mode),
    Read(u8, Mode),
    /// None toggles the logical output.
    Write(u8, Option<bool>),
    Pwm(u32),
    Duty(u16),
    I2c,
    I2cRead(u8, u8),
    I2cWrite(u8, u8, u8),
    I2cProbe(u8),
    I2cReadInto(u8, Option<u8>, Value),
    I2cWriteFrom(u8, Value),
    Spi(u32),
    SpiByte(u8),
    /// True for a full-duplex transfer, false for transmit only.
    SpiBuffer(Value, bool),
    Uart(u32),
    UartRead,
    UartWrite(u8),
    UartWriteFrom(Value),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Done,
    Yield,
    Io(Action),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Builtin {
    Library(library::Native),
    Print,
    Sleep,
    Millis,
    Micros,
    Pin(Mode),
    Read,
    Write(Option<bool>),
    Set,
    Assert,
    Min,
    Max,
    Abs,
    Check(Kind),
    Length,
    Sum,
    AsFloat,
    AsInt,
    TicksDiff,
    Clamp,
    Pwm,
    Duty,
    I2c,
    I2cRead,
    I2cWrite,
    I2cProbe,
    I2cReadInto(bool),
    I2cWriteFrom,
    Spi,
    SpiByte,
    SpiTransfer,
    Uart,
    UartRead,
    UartWrite,
    WriteBytes,
    At,
    ReadOnly,
    WritableRecord,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Binary {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Ge,
    Le,
    Gt,
    Lt,
    And,
    Or,
    Xor,
    Shl,
    Shr,
}

impl Binary {
    pub(crate) fn integer(self, a: i32, b: i32) -> Result<i32, &'static str> {
        use Binary::*;
        match self {
            And => Some(a & b),
            Or => Some(a | b),
            Xor => Some(a ^ b),
            Div | Mod if b == 0 => return Err("division by zero"),
            Shl | Shr if !(0..32).contains(&b) => return Err("shift must be 0..31"),
            Add => a.checked_add(b),
            Sub => a.checked_sub(b),
            Mul => a.checked_mul(b),
            Div => a.checked_div(b),
            Mod => a.checked_rem(b),
            Shl => a.checked_shl(b as u32),
            Shr => a.checked_shr(b as u32),
            _ => return Err("expected an integer operator"),
        }
        .ok_or("integer overflow")
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Slot {
    Global(u8),
    Local(u8),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum BranchKind {
    IfFalse,
    And,
    Or,
}

impl BranchKind {
    pub fn when(self) -> bool {
        matches!(self, Self::Or)
    }

    pub fn keep(self) -> bool {
        !matches!(self, Self::IfFalse)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Op<T = Value> {
    Const(T),
    Load(Slot),
    Store(Slot),
    Neg,
    Not,
    Binary(Binary),
    BinaryImmediate(Binary, u16),
    BinarySlot(Binary, Slot),
    Index,
    Slice,
    SetIndex,
    Array(u16),
    List(u8),
    Record(u8),
    Variant(u8, u8),
    Field(u8),
    SetField(u8, bool),
    Dup,
    Unscope(u8),
    NoMatch,
    Try(u16),
    EndTry,
    Repeat(u16, u8),
    Pop(u8),
    Jump(u16),
    Range(u16),
    Inclusive(u16),
    Each(u16),
    Branch { to: u16, kind: BranchKind },
    CheckBool,
    Call { to: u16, args: u8 },
    Return,
    Builtin(Builtin),
    Echo,
}

#[derive(Clone, Copy)]
pub(crate) struct Name(u16, u16);

impl Name {
    pub fn store(pool: &mut String<4096>, name: &str, pos: Position) -> Result<Self, Error> {
        let start = if let Some(start) = pool.find(name) {
            start
        } else {
            let start = pool.len();
            pool.push_str(name)
                .map_err(|_| pos.error("name storage exhausted; use :reset"))?;
            start
        };
        Ok(Self(start as u16, (start + name.len()) as u16))
    }
}

pub(crate) struct Global {
    pub name: Name,
    pub module: u8,
    pub public: bool,
    pub mutable: bool,
    pub value: Option<Value>,
    pub kind: Kind,
    pub constant: Option<i32>,
}

pub(crate) struct Function {
    pub name: Name,
    pub module: u8,
    pub public: bool,
    pub owner: Option<u8>,
    pub receiver: bool,
    pub entry: u16,
    pub arity: u8,
    pub params: u16,
    pub result: Kind,
}

pub(crate) struct DataType {
    pub name: Name,
    pub module: u8,
    pub public: bool,
    pub is_enum: bool,
    pub first: u8,
    pub count: u8,
}

pub(crate) struct Member {
    pub name: Name,
    pub public: bool,
    pub kind: Kind,
    pub owner: u8,
}

pub(crate) struct Program {
    pub code: Code,
    pub names: String<4096>,
    pub modules: Vec<Name, 32>,
    pub types: Vec<DataType, 32>,
    pub members: Vec<Member, 128>,
    pub functions: Vec<Function, 96>,
    pub globals: Vec<Global, 96>,
    pub strings: String<4096>,
    pub params: Vec<(Kind, bool), 512>,
}

impl Program {
    pub fn name(&self, id: Name) -> &str {
        &self.names[id.0 as usize..id.1 as usize]
    }

    pub fn members(&self, id: u8) -> &[Member] {
        let ty = &self.types[id as usize];
        let first = ty.first as usize;
        &self.members[first..first + ty.count as usize]
    }

    fn definitions(&self) -> Definitions {
        Definitions {
            functions: self.functions.len(),
            modules: self.modules.len(),
            types: self.types.len(),
            members: self.members.len(),
            params: self.params.len(),
        }
    }

    fn rollback(&mut self, mark: Definitions) {
        self.functions.truncate(mark.functions);
        self.modules.truncate(mark.modules);
        self.types.truncate(mark.types);
        self.members.truncate(mark.members);
        self.params.truncate(mark.params);
        // A runtime error may retain globals that were initialized before the fault.
        let end = self
            .globals
            .iter()
            .map(|g| g.name)
            .chain(self.functions.iter().map(|f| f.name))
            .chain(self.members.iter().map(|m| m.name))
            .chain(self.types.iter().map(|t| t.name))
            .chain(self.modules.iter().copied())
            .map(|n| n.1)
            .max()
            .unwrap_or(0);
        self.names.truncate(end as usize);
    }
}

#[derive(Clone, Copy)]
struct Definitions {
    functions: usize,
    modules: usize,
    types: usize,
    members: usize,
    params: usize,
}

impl Definitions {
    const EMPTY: Self = Self {
        functions: 0,
        modules: 0,
        types: 0,
        members: 0,
        params: 0,
    };

    fn schema_changed(self, p: &Program) -> bool {
        self.modules != p.modules.len() || self.types != p.types.len()
    }
}

struct Frame {
    pc: usize,
    base: usize,
}

struct Handler {
    resume: u16,
    base: u16,
    stack: u16,
    calls: u16,
}

/// The value stack holds both temporary results and each active function's locals.
pub struct Vm {
    program: Program,
    stack: Vec<Value, 256>,
    calls: Vec<Frame, 32>,
    handlers: Vec<Handler, 16>,
    base: usize,
    pc: usize,
    retained: usize,
    committed: Definitions,
    saved: Vec<Value, 96>,
    data: Vec<i32, { crate::ARRAY_WORDS }>,
    fields: Vec<Value, 256>,
    rng: u32,
    waiting: bool,
    at: usize,
}

impl Default for Vm {
    fn default() -> Self {
        Self::new()
    }
}

impl Vm {
    pub const fn new() -> Self {
        Self {
            program: Program {
                code: Code::new(),
                names: String::new(),
                modules: Vec::new(),
                types: Vec::new(),
                members: Vec::new(),
                globals: Vec::new(),
                functions: Vec::new(),
                strings: String::new(),
                params: Vec::new(),
            },
            stack: Vec::new(),
            calls: Vec::new(),
            handlers: Vec::new(),
            base: 0,
            pc: 0,
            retained: 0,
            committed: Definitions::EMPTY,
            saved: Vec::new(),
            data: Vec::new(),
            fields: Vec::new(),
            // Keep the static VM zero-initialized so it needs no flash image.
            rng: 0,
            waiting: false,
            at: 0,
        }
    }

    pub fn clear(&mut self) {
        self.program.globals.clear();
        self.program.rollback(Definitions::EMPTY);
        self.program.strings.clear();
        self.saved.clear();
        self.data.clear();
        self.fields.clear();
        self.rng = 0;
        self.retained = 0;
        self.committed = Definitions::EMPTY;
        self.stop();
    }

    pub fn stop(&mut self) {
        // A failed new type or module must leave no values with dangling type IDs.
        if self.committed.schema_changed(&self.program) {
            self.program.globals.truncate(self.saved.len());
            for (g, &v) in self.program.globals.iter_mut().zip(&self.saved) {
                g.value = Some(v);
            }
        }
        self.saved.clear();
        // A failed initializer must not shadow the preceding REPL definition.
        while self
            .program
            .globals
            .last()
            .is_some_and(|g| g.value.is_none())
        {
            self.program.globals.pop();
        }
        self.program.rollback(self.committed);
        self.program.code.truncate(self.retained);
        self.stack.clear();
        self.compact_records();
        self.compact_arrays();
        if !self.program.strings.is_empty() {
            let globals = self
                .program
                .globals
                .iter()
                .filter_map(|g| g.value)
                .chain(self.fields.iter().copied());
            let end = globals
                .chain(self.program.code.literals())
                .filter_map(|v| match v {
                    Value::Text(_, end) => Some(end),
                    _ => None,
                })
                .max()
                .unwrap_or(0);
            self.program.strings.truncate(end as usize);
        }
        self.calls.clear();
        self.handlers.clear();
        self.base = 0;
        self.pc = self.retained;
        self.waiting = false;
    }

    /// Append one submission. If compilation fails, leave previous definitions intact.
    pub fn compile(&mut self, source: &str) -> Result<(), Error> {
        self.stop();
        if source.len() <= crate::MAX_SOURCE
            && self.program.strings.len() + source.len() > self.program.strings.capacity()
        {
            self.compact_text();
        }
        let p = &mut self.program;
        let globals = p.globals.len();
        let bytes = p.strings.len();
        if let Err(e) = compiler::compile(p, source, self.data.len()) {
            p.code.truncate(self.retained);
            p.globals.truncate(globals);
            p.strings.truncate(bytes);
            p.rollback(self.committed);
            return Err(e);
        }
        if self.committed.schema_changed(p) {
            self.saved
                .extend(p.globals[..globals].iter().map(|g| g.value.unwrap()));
        }
        Ok(())
    }

    pub fn position(&self) -> Position {
        self.program.code.position(self.at)
    }

    /// Report retained session resources, separate from the VM's fixed allocation.
    pub fn resources(&self) -> impl fmt::Display + '_ {
        let p = &self.program;
        // The formatter borrows the VM so this also works on targets without a heap.
        SessionUsage(p, self.data.len(), self.fields.len())
    }

    pub fn display(&self, value: Value) -> impl fmt::Display + '_ {
        DisplayValue(value, &self.program)
    }

    fn fail(&self, msg: &'static str) -> Error {
        self.position().error(msg)
    }

    fn pop(&mut self) -> Result<Value, Error> {
        self.stack.pop().ok_or_else(|| self.fail("missing value"))
    }

    fn push(&mut self, value: Value) -> Result<(), Error> {
        self.stack
            .push(value)
            .map_err(|_| self.fail("value stack exhausted"))
    }

    fn int(&mut self) -> Result<i32, Error> {
        match self.pop()? {
            Value::Int(n) => Ok(n),
            _ => Err(self.fail("expected an integer")),
        }
    }

    fn pin(&mut self) -> Result<(u8, Mode), Error> {
        match self.pop()? {
            Value::Pin(pin, mode) => Ok((pin, mode)),
            _ => Err(self.fail("expected a pin or ADC channel")),
        }
    }

    fn load(&self, slot: Slot) -> Result<Value, Error> {
        match slot {
            Slot::Global(n) => self.program.globals[n as usize]
                .value
                .ok_or_else(|| self.fail("variable has no value yet")),
            Slot::Local(n) => self
                .stack
                .get(self.base + n as usize)
                .copied()
                .ok_or_else(|| self.fail("missing local")),
        }
    }

    fn array_index(&self, value: Value, index: i32, writing: bool) -> Result<usize, Error> {
        let Value::Array(start, len) = value else {
            return Err(self.fail("expected an array"));
        };
        if writing && start & READ_ONLY != 0 {
            return Err(self.fail("array is read-only"));
        }
        if !(0..i32::from(len)).contains(&index) {
            return Err(self.fail("array index out of bounds"));
        }
        let i = usize::from(start & !READ_ONLY) + index as usize;
        if i >= self.data.len() {
            return Err(self.fail("invalid array handle"));
        }
        Ok(i)
    }

    fn array_range(
        &self,
        value: Value,
        writing: bool,
    ) -> Result<core::ops::Range<usize>, &'static str> {
        let Value::Array(start, len) = value else {
            return Err("expected an array");
        };
        if writing && start & READ_ONLY != 0 {
            return Err("array is read-only");
        }
        let start = usize::from(start & !READ_ONLY);
        let end = start + usize::from(len);
        if end > self.data.len() || len == 0 {
            return Err("invalid array handle");
        }
        Ok(start..end)
    }

    fn check_buffer(
        &self,
        value: Value,
        writing: bool,
        bytes: bool,
    ) -> Result<core::ops::Range<usize>, &'static str> {
        let range = self.array_range(value, writing)?;
        if range.len() > peripherals::MAX_TRANSFER {
            return Err("bus buffer exceeds 256 bytes");
        }
        if bytes
            && self.data[range.clone()]
                .iter()
                .any(|b| !(0..=255).contains(b))
        {
            return Err("buffer elements must be bytes in 0..255");
        }
        Ok(range)
    }

    /// Validate a buffer handle and return the exact bus transfer length.
    pub fn buffer_len(&self, value: Value) -> Result<usize, &'static str> {
        Ok(self.check_buffer(value, false, false)?.len())
    }

    /// Copy an outbound array only after verifying every byte.
    pub fn read_buffer(&self, value: Value, out: &mut [u8]) -> Result<usize, &'static str> {
        let range = self.check_buffer(value, false, true)?;
        let n = range.len();
        let out = out.get_mut(..n).ok_or("transfer buffer too small")?;
        for (byte, word) in out.iter_mut().zip(&self.data[range]) {
            *byte = *word as u8;
        }
        Ok(n)
    }

    /// Commit a complete inbound transfer. Short responses leave the array unchanged.
    pub fn write_buffer(&mut self, value: Value, bytes: &[u8]) -> Result<(), &'static str> {
        let range = self.check_buffer(value, true, false)?;
        if bytes.len() != range.len() {
            return Err("incorrect transfer length");
        }
        for (word, byte) in self.data[range].iter_mut().zip(bytes) {
            *word = i32::from(*byte);
        }
        Ok(())
    }

    /// Borrow text directly so USB transmission needs no second copy of the source.
    pub fn text(&self, value: Value) -> Option<&str> {
        let Value::Text(a, b) = value else {
            return None;
        };
        self.program.strings.get(a as usize..b as usize)
    }

    fn binary(&mut self, op: Binary, rhs: Value) -> Result<(), Error> {
        let lhs = *self
            .stack
            .last()
            .ok_or_else(|| self.fail("missing value"))?;
        let result = self.calculate(op, lhs, rhs)?;
        *self.stack.last_mut().unwrap() = result;
        Ok(())
    }

    fn calculate(&self, op: Binary, lhs: Value, rhs: Value) -> Result<Value, Error> {
        use Binary::*;
        use Value::{Bool, Float, Int};
        if matches!(op, Eq | Ne) {
            let equal = match (lhs, rhs) {
                (Value::Text(..), Value::Text(..)) => self.text(lhs) == self.text(rhs),
                _ => lhs == rhs,
            };
            return Ok(Bool(equal == matches!(op, Eq)));
        }
        let (a, b) = match (lhs, rhs) {
            (Int(a), Int(b)) => (a, b),
            (Float(a), Float(b)) => {
                let v = match op {
                    Ge => Bool(a >= b),
                    Le => Bool(a <= b),
                    Gt => Bool(a > b),
                    Lt => Bool(a < b),
                    Div if b == 0.0 => return Err(self.fail("division by zero")),
                    Add => Float(a + b),
                    Sub => Float(a - b),
                    Mul => Float(a * b),
                    Div => Float(a / b),
                    _ => return Err(self.fail("expected an integer")),
                };
                if matches!(v,Float(n) if !n.is_finite()) {
                    return Err(self.fail("float overflow"));
                }
                return Ok(v);
            }
            _ => return Err(self.fail("expected two integers or two f32 values")),
        };
        let value = match op {
            Ge => Bool(a >= b),
            Le => Bool(a <= b),
            Gt => Bool(a > b),
            Lt => Bool(a < b),
            _ => Int(op.integer(a, b).map_err(|msg| self.fail(msg))?),
        };
        Ok(value)
    }

    fn bus_byte(&mut self) -> Result<u8, Error> {
        peripherals::byte(self.int()?).map_err(|s| self.fail(s))
    }

    fn builtin(&mut self, op: Builtin) -> Result<Option<Action>, Error> {
        use Builtin::*;
        let value = match op {
            Library(op) => return self.call_library(op),
            Check(kind) => {
                let v = self.pop()?;
                Kind::of(v).require(kind, self.position())?;
                v
            }
            ReadOnly => self.pop()?.read_only(),
            WritableRecord => {
                let value = self.pop()?;
                if matches!(value, Value::Record(_, start) if start & READ_ONLY != 0) {
                    return Err(self.fail("record is read-only"));
                }
                value
            }
            Length => match self.pop()? {
                Value::Array(_, n) => Value::Int(n.into()),
                Value::Text(a, b) => Value::Int(i32::from(b) - i32::from(a)),
                _ => return Err(self.fail("length requires an array or string")),
            },
            Sum => {
                let v = self.pop()?;
                let i = self.array_index(v, 0, false)?;
                let Value::Array(_, n) = v else {
                    unreachable!()
                };
                let sum = self
                    .data
                    .get(i..i + n as usize)
                    .ok_or_else(|| self.fail("invalid array handle"))?
                    .iter()
                    .copied()
                    .try_fold(0i32, i32::checked_add)
                    .ok_or_else(|| self.fail("integer overflow"))?;
                Value::Int(sum)
            }
            At => {
                let [.., array, Value::Int(index)] = self.stack.as_slice() else {
                    return Err(self.fail("expected an integer index"));
                };
                let i = self.array_index(*array, *index, true)?;
                Value::Int(self.data[i])
            }
            AsFloat => match self.pop()? {
                Value::Int(n) => Value::Float(n as f32),
                v @ Value::Float(_) => v,
                _ => return Err(self.fail("f32 needs a numeric value")),
            },
            AsInt => match self.pop()? {
                Value::Float(n) if (-2147483648.0..2147483648.0).contains(&n) => {
                    Value::Int(n as i32)
                }
                Value::Float(_) => return Err(self.fail("integer overflow")),
                v @ Value::Int(_) => v,
                _ => return Err(self.fail("i32 needs a numeric value")),
            },
            TicksDiff => {
                let then = self.int()?;
                Value::Int(self.int()?.wrapping_sub(then))
            }
            Clamp => {
                let high = self.int()?;
                let low = self.int()?;
                if low > high {
                    return Err(self.fail("invalid clamp bounds"));
                }
                Value::Int(self.int()?.clamp(low, high))
            }
            Spi => {
                let hz = peripherals::spi_hz(self.int()?).map_err(|s| self.fail(s))?;
                return Ok(Some(Action::Spi(hz)));
            }
            Uart => {
                let baud = peripherals::uart_baud(self.int()?).map_err(|s| self.fail(s))?;
                return Ok(Some(Action::Uart(baud)));
            }
            SpiByte | UartWrite => {
                let b = self.bus_byte()?;
                return Ok(Some(match (op, self.pop()?) {
                    (SpiByte, Value::Spi) => Action::SpiByte(b),
                    (UartWrite, Value::Uart) => Action::UartWrite(b),
                    _ => return Err(self.fail("incorrect bus for byte transfer")),
                }));
            }
            UartRead => {
                if self.pop()? != Value::Uart {
                    return Err(self.fail("expected a UART"));
                }
                return Ok(Some(Action::UartRead));
            }
            SpiTransfer | WriteBytes | I2cReadInto(_) | I2cWriteFrom => {
                let buffer = self.pop()?;
                let writable = matches!(op, SpiTransfer | I2cReadInto(_));
                self.check_buffer(buffer, writable, !matches!(op, I2cReadInto(_)))
                    .map_err(|s| self.fail(s))?;
                let action = if matches!(op, I2cReadInto(_) | I2cWriteFrom) {
                    let reg = if matches!(op, I2cReadInto(true)) {
                        Some(self.bus_byte()?)
                    } else {
                        None
                    };
                    let addr = peripherals::address(self.int()?).map_err(|s| self.fail(s))?;
                    if self.pop()? != Value::I2c {
                        return Err(self.fail("expected an I2C bus"));
                    }
                    if matches!(op, I2cWriteFrom) {
                        Action::I2cWriteFrom(addr, buffer)
                    } else {
                        Action::I2cReadInto(addr, reg, buffer)
                    }
                } else {
                    match (op, self.pop()?) {
                        (SpiTransfer, Value::Spi) => Action::SpiBuffer(buffer, true),
                        (WriteBytes, Value::Spi) => Action::SpiBuffer(buffer, false),
                        (WriteBytes, Value::Uart) => Action::UartWriteFrom(buffer),
                        _ => return Err(self.fail("incorrect bus for buffer transfer")),
                    }
                };
                return Ok(Some(action));
            }
            Pwm => {
                let hz = peripherals::pwm_hz(self.int()?).map_err(|s| self.fail(s))?;
                if self.int()? != 0 {
                    return Err(self.fail("PWM requires GP0"));
                }
                return Ok(Some(Action::Pwm(hz)));
            }
            Duty => {
                let n = peripherals::duty(self.int()?).map_err(|s| self.fail(s))?;
                if self.pop()? != Value::Pwm {
                    return Err(self.fail("expected a PWM output"));
                }
                return Ok(Some(Action::Duty(n)));
            }
            I2c => {
                let scl = self.int()?;
                if self.int()? != 4 || scl != 5 {
                    return Err(self.fail("I2C requires GP4 SDA and GP5 SCL"));
                }
                return Ok(Some(Action::I2c));
            }
            I2cProbe => {
                let addr = peripherals::address(self.int()?).map_err(|s| self.fail(s))?;
                if self.pop()? != Value::I2c {
                    return Err(self.fail("expected an I2C bus"));
                }
                return Ok(Some(Action::I2cProbe(addr)));
            }
            I2cRead | I2cWrite => {
                let write = if matches!(op, I2cWrite) {
                    Some(self.bus_byte()?)
                } else {
                    None
                };
                let reg = self.bus_byte()?;
                let addr = peripherals::address(self.int()?).map_err(|s| self.fail(s))?;
                if self.pop()? != Value::I2c {
                    return Err(self.fail("expected an I2C bus"));
                }
                return Ok(Some(match write {
                    Some(n) => Action::I2cWrite(addr, reg, n),
                    None => Action::I2cRead(addr, reg),
                }));
            }
            Assert => match self.pop()? {
                Value::Bool(true) => Value::Unit,
                Value::Bool(false) => return Err(self.fail("assertion failed")),
                _ => return Err(self.fail("assert expects a boolean")),
            },
            Abs => Value::Int(
                self.int()?
                    .checked_abs()
                    .ok_or_else(|| self.fail("integer overflow"))?,
            ),
            Min | Max => {
                let b = self.int()?;
                let a = self.int()?;
                Value::Int(if matches!(op, Min) {
                    a.min(b)
                } else {
                    a.max(b)
                })
            }
            Print => return Ok(Some(Action::Print(self.pop()?))),
            Sleep => {
                let ms =
                    u32::try_from(self.int()?).map_err(|_| self.fail("negative sleep duration"))?;
                return Ok(Some(Action::Sleep(ms)));
            }
            Millis => return Ok(Some(Action::Millis)),
            Micros => return Ok(Some(Action::Micros)),
            Pin(mode) => {
                let pin = self.int()?;
                if mode == Mode::Analog {
                    if !(26..=28).contains(&pin) {
                        return Err(self.fail("ADC requires GP26, GP27 or GP28"));
                    }
                } else if !(0..=22).contains(&pin) {
                    return Err(self.fail("use GP0..22 or Pin::led()"));
                }
                return Ok(Some(Action::Configure(pin as u8, mode)));
            }
            Read => {
                let (pin, mode) = self.pin()?;
                return Ok(Some(Action::Read(pin, mode)));
            }
            Write(_) | Set => {
                let state = match op {
                    Write(s) => s,
                    _ => match self.pop()? {
                        Value::Bool(b) => Some(b),
                        _ => return Err(self.fail("set expects true or false")),
                    },
                };
                let (pin, mode) = self.pin()?;
                if mode != Mode::Output {
                    return Err(self.fail("pin is not an output"));
                }
                return Ok(Some(Action::Write(pin, state)));
            }
        };
        self.push(value)?;
        Ok(None)
    }

    /// Run a bounded turn. After an I/O event, supply its result on the next call.
    pub fn run(&mut self, reply: Value) -> Result<Event, Error> {
        match self.step(reply) {
            Err(error) if self.catch(error.message) => Ok(Event::Yield),
            result => result,
        }
    }

    /// Report a device error instead of a reply. Resume with Unit only when caught.
    pub fn io_error(&mut self, message: &str) -> bool {
        self.waiting && self.catch(message)
    }

    fn catch(&mut self, message: &str) -> bool {
        let Some(handler) = self.handlers.pop() else {
            return false;
        };
        self.calls.truncate(handler.calls as usize);
        self.stack.truncate(handler.stack as usize);
        self.base = handler.base as usize;
        self.pc = handler.resume as usize;
        self.waiting = false;
        let Ok(value) = self.store_text(message) else {
            return false;
        };
        self.stack.push(value).is_ok()
    }

    fn step(&mut self, reply: Value) -> Result<Event, Error> {
        if self.waiting {
            self.push(reply)?;
            self.waiting = false;
        }
        for _ in 0..512 {
            let Some(op) = self.program.code.op(self.pc) else {
                if self.program.functions.len() != self.committed.functions {
                    self.retained = self.program.code.len();
                }
                self.committed = self.program.definitions();
                self.stop();
                return Ok(Event::Done);
            };
            self.at = self.pc;
            self.pc += 1;
            match op {
                Op::Const(v) => self.push(self.program.code.resolve(v))?,
                Op::Load(slot) => self.push(self.load(slot)?)?,
                Op::Store(slot) => {
                    let v = self.pop()?;
                    match slot {
                        Slot::Global(n) => self.program.globals[n as usize].value = Some(v),
                        Slot::Local(n) => self.stack[self.base + n as usize] = v,
                    }
                }
                Op::Neg => {
                    let result = match self.pop()? {
                        Value::Int(v) => Value::Int(
                            v.checked_neg()
                                .ok_or_else(|| self.fail("integer overflow"))?,
                        ),
                        Value::Float(v) => Value::Float(-v),
                        _ => return Err(self.fail("expected an integer or f32")),
                    };
                    self.push(result)?;
                }
                Op::Not => {
                    let result = match self.pop()? {
                        Value::Bool(b) => Value::Bool(!b),
                        Value::Int(i) => Value::Int(!i),
                        _ => return Err(self.fail("expected a boolean or integer")),
                    };
                    self.push(result)?;
                }
                Op::Binary(b) => {
                    let rhs = self.pop()?;
                    self.binary(b, rhs)?;
                }
                Op::BinaryImmediate(b, n) => self.binary(b, Value::Int(n.into()))?,
                Op::BinarySlot(b, s) => self.binary(b, self.load(s)?)?,
                Op::Index => {
                    let n = self.int()?;
                    let arr = self.pop()?;
                    let i = self.array_index(arr, n, false)?;
                    self.push(Value::Int(self.data[i]))?;
                }
                Op::Slice => {
                    let end = self.pop()?;
                    let first = self.int()?;
                    let array = self.pop()?;
                    let Value::Array(start, len) = array else {
                        return Err(self.fail("expected an array"));
                    };
                    let last = match end {
                        Value::Unit => i32::from(len),
                        Value::Int(n) => n,
                        _ => return Err(self.fail("expected an integer")),
                    };
                    if first < 0 || last <= first || last > i32::from(len) {
                        return Err(self.fail("expected a nonempty slice within the array"));
                    }
                    self.array_index(array, last - 1, false)?;
                    self.push(Value::Array(start + first as u16, (last - first) as u16))?;
                }
                Op::SetIndex => {
                    let v = self.int()?;
                    let n = self.int()?;
                    let array = self.pop()?;
                    let i = self.array_index(array, n, true)?;
                    self.data[i] = v;
                }
                Op::Array(len) => {
                    let first = self.int()?;
                    self.ensure_array(len as usize)?;
                    let start = self.data.len();
                    self.data
                        .resize(start + len as usize, first)
                        .map_err(|_| self.fail("array storage exhausted"))?;
                    self.push(Value::Array(start as u16, len))?;
                }
                Op::List(n) => {
                    self.ensure_array(n as usize)?;
                    let start = self.data.len();
                    let from = self
                        .stack
                        .len()
                        .checked_sub(n as usize)
                        .ok_or_else(|| self.fail("invalid list"))?;
                    if self.stack[from..]
                        .iter()
                        .any(|v| !matches!(v, Value::Int(_)))
                    {
                        return Err(self.fail("array elements must be integers"));
                    }
                    for v in &self.stack[from..] {
                        if let Value::Int(value) = v {
                            self.data.push(*value).unwrap();
                        }
                    }
                    self.stack.truncate(from);
                    self.push(Value::Array(start as u16, n.into()))?;
                }
                Op::Record(id) => self.new_record(id)?,
                Op::Variant(id, index) => self.push(Value::Variant(id, index))?,
                Op::Field(id) => {
                    let value = self.pop()?;
                    let (i, read_only) = self.field_index(value, id)?;
                    let field = self.fields[i];
                    self.push(if read_only { field.read_only() } else { field })?;
                }
                Op::SetField(id, keep) => {
                    let field = self.pop()?;
                    let value = self.pop()?;
                    let (i, read_only) = self.field_index(value, id)?;
                    if read_only {
                        return Err(self.fail("record is read-only"));
                    }
                    self.fields[i] = field;
                    if keep {
                        self.push(value)?;
                    }
                }
                Op::Dup => {
                    let v = *self
                        .stack
                        .last()
                        .ok_or_else(|| self.fail("missing value"))?;
                    self.push(v)?;
                }
                Op::Unscope(count) => {
                    let value = self.pop()?;
                    let base = self
                        .stack
                        .len()
                        .checked_sub(count as usize)
                        .ok_or_else(|| self.fail("missing locals"))?;
                    self.stack.truncate(base);
                    self.push(value)?;
                }
                Op::NoMatch => return Err(self.fail("no matching pattern")),
                Op::Try(resume) => {
                    self.handlers
                        .push(Handler {
                            resume,
                            base: self.base as u16,
                            stack: self.stack.len() as u16,
                            calls: self.calls.len() as u16,
                        })
                        .map_err(|_| self.fail("too many active error handlers"))?;
                }
                Op::EndTry => {
                    self.handlers.pop();
                }
                Op::Pop(n) => self.stack.truncate(
                    self.stack
                        .len()
                        .checked_sub(n as usize)
                        .ok_or_else(|| self.fail("missing values"))?,
                ),
                Op::Jump(to) => self.pc = to as usize,
                Op::Repeat(to, count) => {
                    let len = self
                        .stack
                        .len()
                        .checked_sub(count as usize)
                        .ok_or_else(|| self.fail("missing loop locals"))?;
                    self.stack.truncate(len);
                    self.pc = to as usize;
                }
                Op::Range(exit) | Op::Inclusive(exit) => {
                    let [.., Value::Int(next), Value::Int(end)] = self.stack.as_mut_slice() else {
                        return Err(self.fail("range requires integer bounds"));
                    };
                    if *next > *end || *next == *end && matches!(op, Op::Range(_)) {
                        self.pc = exit as usize;
                    } else {
                        let current = *next;
                        if current == *end {
                            // An inclusive range ending at i32::MAX cannot increment.
                            *next = 1;
                            *end = 0;
                        } else {
                            *next += 1;
                        }
                        self.push(Value::Int(current))?;
                    }
                }
                Op::Each(exit) => {
                    let [.., array @ Value::Array(..), Value::Int(index)] = self.stack.as_slice()
                    else {
                        return Err(self.fail("expected an array to iterate"));
                    };
                    let range = self.array_range(*array, false).map_err(|s| self.fail(s))?;
                    if *index as usize >= range.len() {
                        self.pc = exit as usize;
                    } else {
                        let value = self.data[range.start + *index as usize];
                        *self.stack.last_mut().unwrap() = Value::Int(*index + 1);
                        self.push(Value::Int(value))?;
                    }
                }
                Op::Branch { to, kind } => {
                    let Value::Bool(cond) = self.pop()? else {
                        return Err(self.fail("condition must be true or false"));
                    };
                    if cond == kind.when() {
                        self.pc = to as usize;
                        if kind.keep() {
                            self.push(Value::Bool(cond))?;
                        }
                    }
                }
                Op::CheckBool => {
                    if !matches!(self.stack.last(), Some(Value::Bool(_))) {
                        return Err(self.fail("expected a boolean"));
                    }
                }
                Op::Call { to, args } => {
                    self.calls
                        .push(Frame {
                            pc: self.pc,
                            base: self.base,
                        })
                        .map_err(|_| self.fail("call depth exceeds 32"))?;
                    self.base = self
                        .stack
                        .len()
                        .checked_sub(args as usize)
                        .ok_or_else(|| self.fail("missing argument"))?;
                    self.pc = to as usize;
                }
                Op::Return => {
                    let result = self.pop()?;
                    while self
                        .handlers
                        .last()
                        .is_some_and(|h| h.calls as usize == self.calls.len())
                    {
                        self.handlers.pop();
                    }
                    self.stack.truncate(self.base);
                    let frame = self
                        .calls
                        .pop()
                        .ok_or_else(|| self.fail("return outside a function"))?;
                    self.base = frame.base;
                    self.pc = frame.pc;
                    self.push(result)?;
                }
                Op::Builtin(op) => {
                    if let Some(action) = self.builtin(op)? {
                        self.waiting = true;
                        return Ok(Event::Io(action));
                    }
                }
                Op::Echo => {
                    let v = self.pop()?;
                    if v != Value::Unit {
                        return Ok(Event::Io(Action::Print(v)));
                    }
                }
            }
        }
        Ok(Event::Yield)
    }
}

struct SessionUsage<'a>(&'a Program, usize, usize);
impl fmt::Display for SessionUsage<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let p = self.0;
        write!(
            f,
            "VM {} bytes | code {}/{} | globals {}/96 | functions {}/96 | modules {}/32 | types {}/32 | fields {}/256 | names {}/4096 B | text {}/4096 B | array {}/{} words",
            size_of::<Vm>(),
            p.code.len(),
            code::CAPACITY,
            p.globals.len(),
            p.functions.len(),
            p.modules.len(),
            p.types.len(),
            self.2,
            p.names.len(),
            p.strings.len(),
            self.1,
            crate::ARRAY_WORDS
        )
    }
}

struct DisplayValue<'a>(Value, &'a Program);
impl fmt::Display for DisplayValue<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Value::Int(i) => write!(f, "{i}"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Float(n) => write!(f, "{n}"),
            Value::Array(_, n) => write!(f, "array[{n}]"),
            Value::Record(id, _) | Value::Variant(id, _) => {
                let Some(ty) = self.1.types.get(id as usize) else {
                    return f.write_str("<invalid type>");
                };
                f.write_str(self.1.name(ty.name))?;
                if let Value::Variant(_, index) = self.0 {
                    let Some(v) = self.1.members(id).get(index as usize) else {
                        return f.write_str("::<invalid variant>");
                    };
                    write!(f, "::{}", self.1.name(v.name))?;
                }
                Ok(())
            }
            Value::Pwm => f.write_str("PWM(GP0)"),
            Value::I2c => f.write_str("I2C0(GP4, GP5)"),
            Value::Spi => f.write_str("SPI0(GP18, GP19, GP16)"),
            Value::Uart => f.write_str("UART0(GP12, GP13)"),
            Value::Text(a, b) => f.write_str(
                self.1
                    .strings
                    .get(a as usize..b as usize)
                    .unwrap_or("<invalid text>"),
            ),
            Value::Unit => f.write_str("()"),
            Value::Pin(LED, _) => f.write_str("LED"),
            Value::Pin(TEMPERATURE, _) => f.write_str("ADC(temp)"),
            Value::Pin(pin, mode) => write!(f, "GP{pin} ({mode:?})"),
        }
    }
}
