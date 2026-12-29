use crate::{Error, LED, Position, TEMPERATURE, compiler};
use core::fmt;
use heapless::{String, Vec};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Output,
    Input,
    PullUp,
    PullDown,
    Analog,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Value {
    Unit,
    Int(i32),
    Bool(bool),
    Text(u16, u16),
    Pin(u8, Mode),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Print(Value),
    Sleep(u32),
    Millis,
    Micros,
    Configure(u8, Mode),
    Read(u8, Mode),
    /// None toggles the logical output.
    Write(u8, Option<bool>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Event {
    Done,
    Yield,
    Io(Action),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Builtin {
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

#[derive(Clone, Copy, Debug)]
pub(crate) enum Slot {
    Global(u8),
    Local(u8),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Op {
    Const(Value),
    Load(Slot),
    Store(Slot),
    Neg,
    Not,
    Binary(Binary),
    Pop(u8),
    Jump(u16),
    Range(u16),
    Branch { to: u16, when: bool, keep: bool },
    CheckBool,
    Call { to: u16, args: u8 },
    Return,
    Builtin(Builtin),
    Echo,
}

pub(crate) type Name = String<32>;

pub(crate) struct Global {
    pub name: Name,
    pub mutable: bool,
    pub value: Option<Value>,
}

pub(crate) struct Function {
    pub name: Name,
    pub entry: u16,
    pub arity: u8,
}

pub(crate) struct Program {
    pub code: Vec<(Op, Position), 2048>,
    pub functions: Vec<Function, 32>,
    pub globals: Vec<Global, 64>,
    pub strings: String<4096>,
}

struct Frame {
    pc: usize,
    base: usize,
}

/// The value stack holds both temporary results and each active function's locals.
pub struct Vm {
    program: Program,
    stack: Vec<Value, 256>,
    calls: Vec<Frame, 32>,
    base: usize,
    pc: usize,
    retained: usize,
    waiting: bool,
    at: Position,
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
                code: Vec::new(),
                globals: Vec::new(),
                functions: Vec::new(),
                strings: String::new(),
            },
            stack: Vec::new(),
            calls: Vec::new(),
            base: 0,
            pc: 0,
            retained: 0,
            waiting: false,
            at: Position { line: 0, column: 0 },
        }
    }

    pub fn clear(&mut self) {
        self.program.globals.clear();
        self.program.functions.clear();
        self.program.strings.clear();
        self.retained = 0;
        self.stop();
    }

    pub fn stop(&mut self) {
        self.program.code.truncate(self.retained);
        if !self.program.strings.is_empty() {
            let globals = self.program.globals.iter().filter_map(|g| g.value);
            let literals = self.program.code.iter().filter_map(|(op, _)| match op {
                Op::Const(v) => Some(*v),
                _ => None,
            });
            let end = globals
                .chain(literals)
                .filter_map(|v| match v {
                    Value::Text(_, end) => Some(end),
                    _ => None,
                })
                .max()
                .unwrap_or(0);
            self.program.strings.truncate(end as usize);
        }
        self.stack.clear();
        self.calls.clear();
        self.base = 0;
        self.pc = self.retained;
        self.waiting = false;
    }

    /// Append one submission. If compilation fails, leave previous definitions intact.
    pub fn compile(&mut self, source: &str) -> Result<(), Error> {
        self.stop();
        let p = &mut self.program;
        let checkpoint = (p.globals.len(), p.functions.len(), p.strings.len());
        if let Err(e) = compiler::compile(p, source) {
            p.code.truncate(self.retained);
            p.globals.truncate(checkpoint.0);
            p.functions.truncate(checkpoint.1);
            p.strings.truncate(checkpoint.2);
            return Err(e);
        }
        if p.functions.len() != checkpoint.1 {
            self.retained = p.code.len();
        }
        Ok(())
    }

    pub fn position(&self) -> Position {
        self.at
    }

    pub fn display(&self, value: Value) -> impl fmt::Display + '_ {
        DisplayValue(value, &self.program.strings)
    }

    fn fail(&self, msg: &'static str) -> Error {
        self.at.error(msg)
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

    fn binary(&mut self, op: Binary) -> Result<(), Error> {
        use Binary::*;
        use Value::{Bool, Int};
        if matches!(op, Eq | Ne) {
            let b = self.pop()?;
            let a = self.pop()?;
            let equal = match (a, b) {
                (Value::Text(a, b), Value::Text(c, d)) => {
                    let s = &self.program.strings;
                    s.get(a as usize..b as usize) == s.get(c as usize..d as usize)
                }
                _ => a == b,
            };
            return self.push(Bool(equal == matches!(op, Eq)));
        }
        let b = self.int()?;
        let a = self.int()?;
        let value = match op {
            Ge => Bool(a >= b),
            Le => Bool(a <= b),
            Gt => Bool(a > b),
            Lt => Bool(a < b),
            And => Int(a & b),
            Or => Int(a | b),
            Xor => Int(a ^ b),
            Div | Mod if b == 0 => return Err(self.fail("division by zero")),
            Shl | Shr if !(0..32).contains(&b) => return Err(self.fail("shift must be 0..31")),
            _ => Int(match op {
                Add => a.checked_add(b),
                Sub => a.checked_sub(b),
                Mul => a.checked_mul(b),
                Div => a.checked_div(b),
                Mod => a.checked_rem(b),
                Shl => a.checked_shl(b as u32),
                Shr => a.checked_shr(b as u32),
                _ => unreachable!(),
            }
            .ok_or_else(|| self.fail("integer overflow"))?),
        };
        self.push(value)
    }

    fn builtin(&mut self, op: Builtin) -> Result<Option<Action>, Error> {
        use Builtin::*;
        let value = match op {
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
        if self.waiting {
            self.push(reply)?;
            self.waiting = false;
        }
        for _ in 0..512 {
            let Some(&(op, at)) = self.program.code.get(self.pc) else {
                self.stop();
                return Ok(Event::Done);
            };
            self.at = at;
            self.pc += 1;
            match op {
                Op::Const(v) => self.push(v)?,
                Op::Load(slot) => {
                    let value = match slot {
                        Slot::Global(n) => self.program.globals[n as usize]
                            .value
                            .ok_or_else(|| self.fail("variable has no value yet"))?,
                        Slot::Local(n) => *self
                            .stack
                            .get(self.base + n as usize)
                            .ok_or_else(|| self.fail("missing local"))?,
                    };
                    self.push(value)?;
                }
                Op::Store(slot) => {
                    let v = self.pop()?;
                    match slot {
                        Slot::Global(n) => self.program.globals[n as usize].value = Some(v),
                        Slot::Local(n) => self.stack[self.base + n as usize] = v,
                    }
                }
                Op::Neg => {
                    let v = self
                        .int()?
                        .checked_neg()
                        .ok_or_else(|| self.fail("integer overflow"))?;
                    self.push(Value::Int(v))?;
                }
                Op::Not => {
                    let result = match self.pop()? {
                        Value::Bool(b) => Value::Bool(!b),
                        Value::Int(i) => Value::Int(!i),
                        _ => return Err(self.fail("expected a boolean or integer")),
                    };
                    self.push(result)?;
                }
                Op::Binary(b) => self.binary(b)?,
                Op::Pop(n) => self.stack.truncate(
                    self.stack
                        .len()
                        .checked_sub(n as usize)
                        .ok_or_else(|| self.fail("missing values"))?,
                ),
                Op::Jump(to) => self.pc = to as usize,
                Op::Range(exit) => {
                    let [.., Value::Int(next), Value::Int(end)] = self.stack.as_mut_slice() else {
                        return Err(self.fail("range requires integer bounds"));
                    };
                    if *next >= *end {
                        self.pc = exit as usize;
                    } else {
                        let current = *next;
                        *next += 1;
                        self.push(Value::Int(current))?;
                    }
                }
                Op::Branch { to, when, keep } => {
                    let Value::Bool(cond) = self.pop()? else {
                        return Err(self.fail("condition must be true or false"));
                    };
                    if cond == when {
                        self.pc = to as usize;
                        if keep {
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

struct DisplayValue<'a>(Value, &'a str);
impl fmt::Display for DisplayValue<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Value::Int(i) => write!(f, "{i}"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Text(a, b) => f.write_str(
                self.1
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
