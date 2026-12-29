use crate::{
    Error, LED, MAX_SOURCE, Position, TEMPERATURE,
    lexer::{Lexer, Token},
    vm::{Binary, Builtin, Function, Global, Mode, Name, Op, Program, Slot, Value},
};
use heapless::Vec;

struct Local<'s> {
    name: &'s str,
    mutable: bool,
}

#[derive(Clone, Copy)]
struct Loop {
    exit: u16,
    next: u16,
    locals: usize,
}

struct Compiler<'p, 's> {
    program: &'p mut Program,
    lexer: Lexer<'s>,
    token: Token<'s>,
    locals: Vec<Local<'s>, 64>,
    depth: u8,
    in_function: bool,
    current_loop: Option<Loop>,
}

pub fn compile(program: &mut Program, source: &str) -> Result<(), Error> {
    let mut lexer = Lexer::new(source);
    if source.len() > MAX_SOURCE {
        return Err(Position { line: 1, column: 1 }.error("source exceeds 3840 bytes"));
    }
    // Keep USB control bytes out of both source uploads and printed strings.
    if let Some(i) = source
        .bytes()
        .position(|b| b.is_ascii_control() && !matches!(b, b'\t' | b'\r' | b'\n'))
    {
        return Err(lexer.control_error(i));
    }
    let token = lexer.next()?;
    let mut compiler = Compiler {
        program,
        lexer,
        token,
        locals: Vec::new(),
        depth: 0,
        in_function: false,
        current_loop: None,
    };
    while !compiler.token.text.is_empty() {
        compiler.statement()?;
    }
    Ok(())
}

fn identifier(s: &str) -> bool {
    s.as_bytes()
        .first()
        .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
        && !matches!(
            s,
            "let"
                | "mut"
                | "while"
                | "loop"
                | "if"
                | "else"
                | "true"
                | "false"
                | "for"
                | "in"
                | "return"
                | "fn"
                | "break"
                | "continue"
        )
}

fn integer(s: &str) -> Option<i32> {
    let (radix, digits) = if let Some(t) = s.strip_prefix("0x") {
        (16, t)
    } else if let Some(t) = s.strip_prefix("0b") {
        (2, t)
    } else {
        (10, s)
    };
    let mut value = None;
    for c in digits.chars().filter(|&c| c != '_') {
        let n = c.to_digit(radix)? as i32;
        value = Some(
            value
                .unwrap_or(0i32)
                .checked_mul(radix as i32)?
                .checked_add(n)?,
        );
    }
    value
}

fn operator(s: &str) -> Option<(u8, Binary)> {
    use Binary::*;
    Some(match s {
        "==" => (3, Eq),
        "!=" => (3, Ne),
        "<" => (3, Lt),
        ">" => (3, Gt),
        "<=" => (3, Le),
        ">=" => (3, Ge),
        "|" => (4, Or),
        "^" => (5, Xor),
        "&" => (6, And),
        "<<" => (7, Shl),
        ">>" => (7, Shr),
        "+" => (8, Add),
        "-" => (8, Sub),
        "*" => (9, Mul),
        "/" => (9, Div),
        "%" => (9, Mod),
        _ => return None,
    })
}

fn builtin(name: &str) -> Option<(Builtin, u8)> {
    use Builtin::*;
    Some(match name {
        "print" | "println" => (Print, 1),
        "sleep" => (Sleep, 1),
        "millis" => (Millis, 0),
        "micros" => (Micros, 0),
        "assert" => (Assert, 1),
        "abs" => (Abs, 1),
        "min" => (Min, 2),
        "max" => (Max, 2),
        _ => return None,
    })
}

impl<'s> Compiler<'_, 's> {
    fn advance(&mut self) -> Result<Token<'s>, Error> {
        let old = self.token;
        self.token = self.lexer.next()?;
        Ok(old)
    }

    fn take(&mut self, text: &str) -> Result<bool, Error> {
        if self.token.text != text {
            return Ok(false);
        }
        self.advance()?;
        Ok(true)
    }

    fn expect(&mut self, s: &str, message: &'static str) -> Result<(), Error> {
        if self.take(s)? {
            Ok(())
        } else {
            Err(self.token.pos.error(message))
        }
    }

    fn name(&mut self) -> Result<&'s str, Error> {
        if !identifier(self.token.text) {
            return Err(self.token.pos.error("expected a name"));
        }
        if self.token.text.len() > 32 {
            return Err(self.token.pos.error("name exceeds 32 bytes"));
        }
        Ok(self.advance()?.text)
    }

    fn pc(&self) -> u16 {
        self.program.code.len() as u16
    }

    fn emit(&mut self, op: Op, pos: Position) -> Result<(), Error> {
        self.program
            .code
            .push((op, pos))
            .map_err(|_| pos.error("instruction limit reached"))
    }

    fn jump(&mut self, op: Op) -> Result<u16, Error> {
        let target = self.pc();
        self.emit(op, self.token.pos)?;
        Ok(target)
    }

    fn patch(&mut self, index: u16) {
        let end = self.pc();
        match &mut self.program.code[index as usize].0 {
            Op::Branch { to, .. } | Op::Jump(to) => *to = end,
            _ => unreachable!(),
        }
    }

    fn enter(&mut self) -> Result<(), Error> {
        if self.depth >= 24 {
            return Err(self.token.pos.error("syntax nesting exceeds 24"));
        }
        self.depth += 1;
        Ok(())
    }

    fn local(&mut self, name: &'s str, mutable: bool) -> Result<(), Error> {
        self.locals
            .push(Local { name, mutable })
            .map_err(|_| self.token.pos.error("too many local variables"))
    }

    fn resolve(&self, name: &str, pos: Position, write: bool) -> Result<Slot, Error> {
        let (slot, mutable) = if let Some((i, var)) = self
            .locals
            .iter()
            .enumerate()
            .rev()
            .find(|(_, var)| var.name == name)
        {
            (Slot::Local(i as u8), var.mutable)
        } else if let Some((i, var)) = self
            .program
            .globals
            .iter()
            .enumerate()
            .rev()
            .find(|(_, var)| var.name == name)
        {
            (Slot::Global(i as u8), var.mutable)
        } else {
            return Err(pos.error("unknown variable"));
        };
        if write && !mutable {
            return Err(pos.error("immutable binding; declare it with let mut"));
        }
        Ok(slot)
    }

    fn discard(&mut self, base: usize) -> Result<(), Error> {
        let count = self.locals.len() - base;
        if count > 0 {
            self.emit(Op::Pop(count as u8), self.token.pos)?;
        }
        Ok(())
    }

    fn block(&mut self) -> Result<(), Error> {
        self.expect("{", "expected '{'")?;
        self.enter()?;
        let base = self.locals.len();
        while self.token.text != "}" {
            if self.token.text.is_empty() {
                return Err(self.token.pos.error("expected '}'"));
            }
            self.statement()?;
        }
        self.discard(base)?;
        self.locals.truncate(base);
        self.depth -= 1;
        self.advance()?;
        Ok(())
    }

    fn terminator(&mut self) -> Result<(), Error> {
        if matches!(self.token.text, "" | "}") {
            return Ok(());
        }
        self.expect(";", "expected ';' between statements")
    }

    fn statement(&mut self) -> Result<(), Error> {
        let Token { text, pos } = self.token;
        match text {
            ";" => {
                self.advance()?;
            }
            "{" => self.block()?,
            "let" => {
                self.advance()?;
                let mutable = self.take("mut")?;
                let name = self.name()?;
                self.expect("=", "expected '=' after binding")?;
                self.expr(1)?;
                self.terminator()?;
                if self.depth == 0 {
                    let i = self.program.globals.len();
                    self.program
                        .globals
                        .push(Global {
                            name: Name::try_from(name).unwrap(),
                            mutable,
                            value: None,
                        })
                        .map_err(|_| pos.error("global limit reached; use :reset"))?;
                    self.emit(Op::Store(Slot::Global(i as u8)), pos)?;
                } else {
                    self.local(name, mutable)?;
                }
            }
            "if" => self.conditional()?,
            "while" | "loop" | "for" => self.loop_statement()?,
            "fn" => self.function()?,
            "break" | "continue" => {
                self.advance()?;
                let info = self
                    .current_loop
                    .ok_or_else(|| pos.error("expected a surrounding loop"))?;
                self.terminator()?;
                self.discard(info.locals)?;
                self.emit(
                    Op::Jump(if text == "break" {
                        info.exit
                    } else {
                        info.next
                    }),
                    pos,
                )?;
            }
            "return" => {
                if !self.in_function {
                    return Err(pos.error("return outside a function"));
                }
                self.advance()?;
                if matches!(self.token.text, ";" | "}") {
                    self.emit(Op::Const(Value::Unit), pos)?;
                } else {
                    self.expr(1)?;
                }
                self.terminator()?;
                self.emit(Op::Return, pos)?;
            }
            _ => {
                if identifier(text) {
                    let assign = self.lexer.clone().next()?.text;
                    if matches!(assign, "=" | "+=" | "-=" | "*=" | "/=" | "%=") {
                        let slot = self.resolve(text, pos, true)?;
                        self.advance()?;
                        self.advance()?;
                        if assign != "=" {
                            self.emit(Op::Load(slot), pos)?;
                        }
                        self.expr(1)?;
                        if assign != "=" {
                            self.emit(Op::Binary(operator(&assign[..1]).unwrap().1), pos)?;
                        }
                        self.terminator()?;
                        return self.emit(Op::Store(slot), pos);
                    }
                }
                self.expr(1)?;
                let op = if self.token.text.is_empty() && self.depth == 0 {
                    Op::Echo
                } else if self.token.text == "}" && self.in_function && self.depth == 1 {
                    Op::Return
                } else {
                    self.terminator()?;
                    Op::Pop(1)
                };
                self.emit(op, pos)?;
            }
        }
        Ok(())
    }

    fn conditional(&mut self) -> Result<(), Error> {
        self.advance()?;
        self.expr(1)?;
        let skip = self.jump(Op::Branch {
            when: false,
            to: 0,
            keep: false,
        })?;
        self.block()?;
        if self.take("else")? {
            let end = self.jump(Op::Jump(0))?;
            self.patch(skip);
            if self.token.text == "if" {
                self.enter()?;
                self.conditional()?;
                self.depth -= 1;
            } else {
                self.block()?;
            }
            self.patch(end);
        } else {
            self.patch(skip);
        }
        Ok(())
    }

    fn loop_statement(&mut self) -> Result<(), Error> {
        let Token { text, pos } = self.advance()?;
        let base = self.locals.len();
        let range = if text == "for" {
            let name = self.name()?;
            self.expect("in", "expected 'in' after loop variable")?;
            self.expr(1)?;
            self.expect("..", "expected a half-open range such as 0..10")?;
            self.expr(1)?;
            self.local("", false)?;
            self.local("", false)?;
            Some(name)
        } else {
            None
        };
        // One exit jump per loop gives all nested breaks a known target.
        let first = self.jump(Op::Jump(0))?;
        let exit = self.jump(Op::Jump(0))?;
        let next = self.pc();
        self.patch(first);
        let outer = self.current_loop.replace(Loop {
            exit,
            next,
            locals: self.locals.len(),
        });
        if let Some(name) = range {
            self.emit(Op::Range(exit), pos)?;
            self.local(name, false)?;
        } else if text == "while" {
            self.expr(1)?;
            self.emit(
                Op::Branch {
                    to: exit,
                    when: false,
                    keep: false,
                },
                pos,
            )?;
        }
        self.block()?;
        if range.is_some() {
            self.locals.pop();
            self.emit(Op::Pop(1), pos)?;
        }
        self.current_loop = outer;
        self.emit(Op::Jump(next), pos)?;
        self.patch(exit);
        self.discard(base)?;
        self.locals.truncate(base);
        Ok(())
    }

    fn function(&mut self) -> Result<(), Error> {
        let pos = self.advance()?.pos;
        if self.depth != 0 {
            return Err(pos.error("functions must be at top level"));
        }
        let name = self.name()?;
        if builtin(name).is_some() {
            return Err(pos.error("built-in name is reserved"));
        }
        self.expect("(", "expected '('")?;
        if !self.take(")")? {
            loop {
                let mutable = self.take("mut")?;
                let param = self.name()?;
                if self.locals.iter().any(|arg| arg.name == param) {
                    return Err(pos.error("duplicate parameter"));
                }
                self.local(param, mutable)?;
                if self.take(")")? {
                    break;
                }
                self.expect(",", "expected ',' or ')'")?;
            }
        }
        let skip = self.jump(Op::Jump(0))?;
        self.program
            .functions
            .push(Function {
                name: Name::try_from(name).unwrap(),
                entry: self.pc(),
                arity: self.locals.len() as u8,
            })
            .map_err(|_| pos.error("function limit reached; use :reset"))?;
        self.in_function = true;
        self.block()?;
        self.emit(Op::Const(Value::Unit), pos)?;
        self.emit(Op::Return, pos)?;
        self.in_function = false;
        self.locals.clear();
        self.patch(skip);
        Ok(())
    }

    fn expr(&mut self, min: u8) -> Result<(), Error> {
        self.enter()?;
        let Token { text, pos } = self.advance()?;
        match text {
            "(" => {
                self.expr(1)?;
                self.expect(")", "expected ')'")?;
            }
            "-" | "!" => {
                if text == "-" && self.take("2147483648")? {
                    self.emit(Op::Const(Value::Int(i32::MIN)), pos)?;
                } else {
                    self.expr(10)?;
                    self.emit(if text == "-" { Op::Neg } else { Op::Not }, pos)?;
                }
            }
            "true" | "false" => self.emit(Op::Const(Value::Bool(text == "true")), pos)?,
            _ if text.starts_with('"') => {
                let pool = &mut self.program.strings;
                let start = pool.len();
                let mut chars = text[1..text.len() - 1].chars();
                while let Some(c) = chars.next() {
                    let c = if c == '\\' {
                        match chars.next().unwrap() {
                            'n' => '\n',
                            't' => '\t',
                            'r' => '\r',
                            v => v,
                        }
                    } else {
                        c
                    };
                    pool.push(c)
                        .map_err(|_| pos.error("string pool full; use :reset"))?;
                }
                let end = pool.len();
                self.emit(Op::Const(Value::Text(start as u16, end as u16)), pos)?;
            }
            _ if text.as_bytes().first().is_some_and(u8::is_ascii_digit) => {
                let n =
                    integer(text).ok_or_else(|| pos.error("invalid or out-of-range integer"))?;
                self.emit(Op::Const(Value::Int(n)), pos)?;
            }
            _ if identifier(text) => self.named_expr(text, pos)?,
            _ => return Err(pos.error("expected an expression")),
        }
        while self.take(".")? {
            let pos = self.token.pos;
            let (kind, arity) = match self.name()? {
                "on" => (Builtin::Write(Some(true)), 0),
                "off" => (Builtin::Write(Some(false)), 0),
                "toggle" => (Builtin::Write(None), 0),
                "set" => (Builtin::Set, 1),
                "read" => (Builtin::Read, 0),
                _ => return Err(pos.error("unknown method")),
            };
            self.arguments(arity)?;
            self.emit(Op::Builtin(kind), pos)?;
        }
        loop {
            let Token { text, pos } = self.token;
            if matches!(text, "&&" | "||") {
                let prec = if text == "||" { 1 } else { 2 };
                if prec < min {
                    break;
                }
                self.advance()?;
                let branch = self.jump(Op::Branch {
                    to: 0,
                    when: text == "||",
                    keep: true,
                })?;
                self.expr(prec + 1)?;
                self.emit(Op::CheckBool, pos)?;
                self.patch(branch);
            } else if let Some((prec, op)) = operator(text) {
                if prec < min {
                    break;
                }
                self.advance()?;
                self.expr(prec + 1)?;
                self.emit(Op::Binary(op), pos)?;
            } else {
                break;
            }
        }
        self.depth -= 1;
        Ok(())
    }

    fn arguments(&mut self, arity: u8) -> Result<(), Error> {
        self.expect("(", "expected '('")?;
        for i in 0..arity {
            if i > 0 {
                self.expect(",", "expected another argument")?;
            }
            self.expr(1)?;
        }
        self.expect(")", "expected ')' or fewer arguments")
    }

    fn named_expr(&mut self, name: &str, pos: Position) -> Result<(), Error> {
        let op = if self.take("::")? {
            let method = self.name()?;
            let (op, args) = match (name, method) {
                ("Pin", "led") => (Op::Const(Value::Pin(LED, Mode::Output)), 0),
                ("Pin", "out") => (Op::Builtin(Builtin::Pin(Mode::Output)), 1),
                ("Pin", "input") => (Op::Builtin(Builtin::Pin(Mode::Input)), 1),
                ("Pin", "pull_up") => (Op::Builtin(Builtin::Pin(Mode::PullUp)), 1),
                ("Pin", "pull_down") => (Op::Builtin(Builtin::Pin(Mode::PullDown)), 1),
                ("Adc", "new") => (Op::Builtin(Builtin::Pin(Mode::Analog)), 1),
                ("Adc", "temp") => (Op::Const(Value::Pin(TEMPERATURE, Mode::Analog)), 0),
                _ => return Err(pos.error("unknown constructor")),
            };
            self.arguments(args)?;
            op
        } else {
            if matches!(name, "print" | "println" | "assert") {
                self.take("!")?;
            }
            if self.token.text == "(" {
                let (op, arity) = if let Some((kind, n)) = builtin(name) {
                    (Op::Builtin(kind), n)
                } else {
                    let f = self
                        .program
                        .functions
                        .iter()
                        .rev()
                        .find(|f| f.name == name)
                        .ok_or_else(|| pos.error("unknown function; define it before use"))?;
                    (
                        Op::Call {
                            to: f.entry,
                            args: f.arity,
                        },
                        f.arity,
                    )
                };
                self.arguments(arity)?;
                op
            } else {
                Op::Load(self.resolve(name, pos, false)?)
            }
        };
        self.emit(op, pos)
    }
}
