use crate::{
    Error, LED, MAX_SOURCE, Position, TEMPERATURE,
    lexer::{Lexer, Token},
    library, peripherals,
    types::Kind,
    vm::{Binary, BranchKind, Builtin, Function, Global, Mode, Name, Op, Program, Slot, Value},
};
use heapless::Vec;

#[path = "declarations.rs"]
mod declarations;
#[path = "patterns.rs"]
mod patterns;

struct Local<'s> {
    name: &'s str,
    mutable: bool,
    kind: Kind,
    slot: u8,
}

#[derive(Clone, Copy)]
struct Loop {
    exit: u16,
    next: u16,
    locals: usize,
    handlers: u8,
}

struct Compiler<'p, 's> {
    program: &'p mut Program,
    lexer: Lexer<'s>,
    token: Token<'s>,
    locals: Vec<Local<'s>, 64>,
    temps: usize,
    handlers: u8,
    depth: u8,
    in_function: bool,
    saw_return: bool,
    words: usize,
    fixed_words: usize,
    current_loop: Option<Loop>,
    module: u8,
    owner: Option<u8>,
}

pub fn compile(program: &mut Program, source: &str, words: usize) -> Result<(), Error> {
    let mut lexer = Lexer::new(source);
    if source.len() > MAX_SOURCE {
        return Err(Position { line: 1, column: 1 }.error(crate::SOURCE_TOO_LARGE));
    }
    // Keep USB control bytes out of both source uploads and printed strings.
    if let Some(i) = source
        .bytes()
        .position(|b| b.is_ascii_control() && !matches!(b, b'\t' | b'\r' | b'\n'))
    {
        return Err(lexer.control_error(i));
    }
    let token = lexer.next_token()?;
    let mut compiler = Compiler {
        program,
        lexer,
        token,
        locals: Vec::new(),
        temps: 0,
        handlers: 0,
        depth: 0,
        in_function: false,
        saw_return: false,
        words,
        fixed_words: 0,
        current_loop: None,
        module: 0,
        owner: None,
    };
    while !compiler.token.text.is_empty() {
        compiler.statement(false)?;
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
                | "const"
                | "mod"
                | "use"
                | "pub"
                | "struct"
                | "enum"
                | "impl"
                | "match"
                | "try"
                | "catch"
                | "Self"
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

fn float_literal(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_digit)
        && !s.starts_with("0x")
        && s.contains(['.', 'e', 'E'])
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
        "f32" => (AsFloat, 1),
        "i32" => (AsInt, 1),
        "ticks_diff" => (TicksDiff, 2),
        "clamp" => (Clamp, 3),
        _ => return None,
    })
}

impl<'s> Compiler<'_, 's> {
    fn advance(&mut self) -> Result<Token<'s>, Error> {
        let old = self.token;
        self.token = self.lexer.next_token()?;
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
        self.program.code.push(op, pos)
    }

    fn jump(&mut self, op: Op) -> Result<u16, Error> {
        let target = self.pc();
        self.emit(op, self.token.pos)?;
        Ok(target)
    }

    fn patch(&mut self, index: u16) {
        self.program.code.patch(index, self.pc());
    }

    fn enter(&mut self) -> Result<(), Error> {
        if self.depth >= 24 {
            return Err(self.token.pos.error("syntax nesting exceeds 24"));
        }
        self.depth += 1;
        Ok(())
    }

    fn local(&mut self, name: &'s str, mutable: bool, kind: Kind) -> Result<(), Error> {
        let slot = (self.locals.len() + self.temps)
            .try_into()
            .map_err(|_| self.token.pos.error("value stack exhausted"))?;
        self.locals
            .push(Local {
                name,
                mutable,
                kind,
                slot,
            })
            .map_err(|_| self.token.pos.error("too many local variables"))
    }

    fn resolve(&self, name: &str, pos: Position, write: bool) -> Result<Slot, Error> {
        let (slot, mutable) =
            if let Some(var) = self.locals.iter().rev().find(|var| var.name == name) {
                (Slot::Local(var.slot), var.mutable)
            } else if let Some((i, var)) = self
                .program
                .globals
                .iter()
                .enumerate()
                .rev()
                .find(|(_, var)| var.module == self.module && self.program.name(var.name) == name)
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

    fn kind(&self, slot: Slot) -> Kind {
        match slot {
            Slot::Local(i) => self.locals.iter().find(|var| var.slot == i).unwrap().kind,
            Slot::Global(i) => self.program.globals[i as usize].kind,
        }
    }

    fn annotation(&mut self, marker: &str) -> Result<Kind, Error> {
        if !self.take(marker)? {
            return Ok(Kind::Any);
        }
        self.type_name()
    }

    fn check(&mut self, actual: Kind, expected: Kind, at: Position) -> Result<Kind, Error> {
        actual.require(expected, at)?;
        if actual == Kind::Any && expected != Kind::Any {
            self.emit(Op::Builtin(Builtin::Check(expected)), at)?;
        }
        Ok(if expected == Kind::Any {
            actual
        } else {
            expected
        })
    }

    fn check_result(&mut self, kind: Kind, at: Position) -> Result<(), Error> {
        self.saw_return = true;
        let expected = self.program.functions.last().unwrap().result;
        self.check(kind, expected, at)?;
        Ok(())
    }

    fn const_int(&self) -> Option<i32> {
        let Token { text, pos } = self.token;
        if text.as_bytes().first().is_some_and(u8::is_ascii_digit) {
            return integer(text);
        }
        if let Ok(Slot::Global(n)) = self.resolve(text, pos, false) {
            return self.program.globals[n as usize].constant;
        }
        None
    }

    fn const_expr(&mut self, min: u8) -> Result<i32, Error> {
        self.enter()?;
        let at = self.token.pos;
        let mut n = if self.take("(")? {
            let value = self.const_expr(1)?;
            self.expect(")", "expected ')' after constant")?;
            value
        } else if self.take("-")? {
            if self.take("2147483648")? {
                i32::MIN
            } else {
                self.const_expr(10)?
                    .checked_neg()
                    .ok_or_else(|| at.error("integer overflow"))?
            }
        } else if self.take("!")? {
            !self.const_expr(10)?
        } else if let Some(module) = self.module_id(self.token.text)
            && self.lexer.clone().next_token()?.text == "::"
        {
            self.advance()?;
            self.advance()?;
            let name = self.name()?;
            self.program
                .globals
                .iter()
                .find(|g| {
                    g.module == module
                        && self.program.name(g.name) == name
                        && (g.public || self.module == module)
                })
                .and_then(|g| g.constant)
                .ok_or_else(|| at.error("expected a visible integer constant"))?
        } else {
            let value = self
                .const_int()
                .ok_or_else(|| at.error("expected an integer constant"))?;
            self.advance()?;
            value
        };
        while let Some((prec, op)) = operator(self.token.text) {
            if prec < min {
                break;
            }
            let at = self.advance()?.pos;
            n = op
                .integer(n, self.const_expr(prec + 1)?)
                .map_err(|s| at.error(s))?;
        }
        self.depth -= 1;
        Ok(n)
    }

    fn array(&mut self, pos: Position) -> Result<Kind, Error> {
        let mut count = 1usize;
        let kind = self.expr(1)?;
        self.check(kind, Kind::Int, pos)?;
        let op = if self.take(";")? {
            count = usize::try_from(self.const_expr(1)?)
                .ok()
                .filter(|&n| n > 0)
                .ok_or_else(|| {
                    self.token
                        .pos
                        .error("expected a positive constant array length")
                })?;
            Op::Array(count as u16)
        } else {
            while self.take(",")? && self.token.text != "]" {
                let at = self.token.pos;
                let kind = self.nested(1, count)?;
                self.check(kind, Kind::Int, at)?;
                count += 1;
            }
            Op::List(
                u8::try_from(count)
                    .map_err(|_| pos.error("list exceeds 255 items; use [value; count]"))?,
            )
        };
        self.expect("]", "expected ']' after array")?;
        if count > crate::ARRAY_WORDS || self.depth == 1 && self.words + count > crate::ARRAY_WORDS
        {
            return Err(pos.error("array storage exhausted; use at most 1024 integers"));
        }
        self.emit(op, pos)?;
        Ok(Kind::Array)
    }

    fn block(&mut self, value: bool) -> Result<Option<Kind>, Error> {
        self.expect("{", "expected '{'")?;
        self.block_contents(value, None)
    }

    fn block_contents(&mut self, value: bool, repeat: Option<Loop>) -> Result<Option<Kind>, Error> {
        self.enter()?;
        let base = self.locals.len();
        let mut tail = None;
        while self.token.text != "}" {
            if self.token.text.is_empty() {
                return Err(self.token.pos.error("expected '}'"));
            }
            tail = self.statement(value)?;
        }
        if let Some(info) = repeat {
            let count = self.locals.len() + self.temps - info.locals;
            self.emit(Op::Repeat(info.next, count as u8), self.token.pos)?;
        } else if tail.is_some() {
            if self.locals.len() != base && !(self.in_function && self.depth == 1) {
                self.emit(
                    Op::Unscope((self.locals.len() - base) as u8),
                    self.token.pos,
                )?;
            }
        } else {
            self.discard(base)?;
        }
        self.locals.truncate(base);
        self.depth -= 1;
        self.advance()?;
        Ok(tail)
    }

    fn terminator(&mut self) -> Result<(), Error> {
        if matches!(self.token.text, "" | "}") {
            return Ok(());
        }
        self.expect(";", "expected ';' between statements")
    }

    fn statement(&mut self, value: bool) -> Result<Option<Kind>, Error> {
        let Token { text, pos } = self.token;
        match text {
            ";" => {
                self.advance()?;
            }
            "{" | "if" => {
                let keep = value || self.depth == 0;
                let result = if text == "{" {
                    self.block(keep)?
                } else {
                    self.advance()?;
                    self.conditional(keep, false)?
                };
                if result.is_some() {
                    if self.token.text == "}" {
                        return Ok(result);
                    }
                    self.emit(
                        if self.token.text.is_empty() && self.depth == 0 {
                            Op::Echo
                        } else {
                            Op::Pop(1)
                        },
                        pos,
                    )?;
                }
            }
            "mod" => self.module_block(pos)?,
            "struct" if self.lexer.clone().next_token()?.text != "::" => self.data_type(false)?,
            "enum" => self.data_type(false)?,
            "impl" => self.implementation()?,
            "pub" => return Err(pos.error("pub requires a module")),
            "let" | "const" => {
                self.advance()?;
                let is_const = text == "const";
                if is_const && self.depth != 0 {
                    return Err(pos.error("constants must be at top level"));
                }
                let mutable = !is_const && self.take("mut")?;
                let name = self.name()?;
                let expected = self.annotation(":")?;
                self.expect("=", "expected '=' after binding")?;
                let mut constant = None;
                let literal = self.token.text;
                let actual = if is_const
                    && (literal.starts_with('"')
                        || matches!(literal, "true" | "false")
                        || float_literal(literal)
                        || (literal == "-" && float_literal(self.lexer.clone().next_token()?.text)))
                {
                    let start = self.pc();
                    let kind = self.expr(10)?;
                    if self.pc() != start + 1 + u16::from(literal == "-") {
                        return Err(pos.error("expected a constant literal"));
                    }
                    kind
                } else if is_const {
                    let n = self.const_expr(1)?;
                    self.emit(Op::Const(Value::Int(n)), pos)?;
                    constant = Some(n);
                    Kind::Int
                } else {
                    self.expr(1)?
                };
                let kind = self.check(actual, expected, pos)?;
                // Only a direct global initializer guarantees the whole buffer stays live.
                if self.depth == 0 && literal == "[" && kind == Kind::Array {
                    let n = match self.program.code.op(self.program.code.len() - 1) {
                        Some(Op::Array(n)) => usize::from(n),
                        Some(Op::List(n)) => usize::from(n),
                        _ => 0,
                    };
                    self.words += n;
                    if !mutable {
                        self.fixed_words += n;
                    }
                }
                if !mutable && matches!(kind, Kind::Array | Kind::Any | Kind::Custom(_)) {
                    self.emit(Op::Builtin(Builtin::ReadOnly), pos)?;
                }
                self.terminator()?;
                if self.depth == 0 {
                    let i = self.program.globals.len();
                    self.program
                        .globals
                        .push(Global {
                            name: Name::store(&mut self.program.names, name, pos)?,
                            module: self.module,
                            public: false,
                            mutable,
                            value: None,
                            kind,
                            constant,
                        })
                        .map_err(|_| pos.error("global limit reached; use :reset"))?;
                    self.emit(Op::Store(Slot::Global(i as u8)), pos)?;
                } else {
                    self.local(name, mutable, kind)?;
                }
            }
            "while" | "loop" | "for" => self.loop_statement()?,
            "fn" => self.function(false)?,
            "break" | "continue" => {
                self.advance()?;
                let info = self
                    .current_loop
                    .ok_or_else(|| pos.error("expected a surrounding loop"))?;
                self.terminator()?;
                let n = self.locals.len() + self.temps - info.locals;
                for _ in info.handlers..self.handlers {
                    self.emit(Op::EndTry, pos)?;
                }
                if n != 0 {
                    self.emit(
                        Op::Pop(
                            n.try_into()
                                .map_err(|_| pos.error("value stack exhausted"))?,
                        ),
                        pos,
                    )?;
                }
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
                let kind = if matches!(self.token.text, ";" | "}") {
                    self.emit(Op::Const(Value::Unit), pos)?;
                    Kind::Unit
                } else {
                    self.expr(1)?
                };
                self.check_result(kind, pos)?;
                self.terminator()?;
                self.emit(Op::Return, pos)?;
            }
            _ => {
                if identifier(text) && self.assignment_ahead()? {
                    self.assignment()?;
                    return Ok(None);
                }
                let kind = self.expr(1)?;
                let op = if self.token.text.is_empty() && self.depth == 0 {
                    Op::Echo
                } else if self.token.text == "}" && value {
                    return Ok(Some(kind));
                } else {
                    if !matches!(text, "match" | "try") {
                        self.terminator()?;
                    }
                    Op::Pop(1)
                };
                self.emit(op, pos)?;
            }
        }
        Ok(None)
    }

    fn assignment_ahead(&self) -> Result<bool, Error> {
        let mut lex = self.lexer.clone();
        let mut next = lex.next_token()?.text;
        while next == "." {
            if !identifier(lex.next_token()?.text) {
                return Ok(false);
            }
            next = lex.next_token()?.text;
        }
        if next == "[" {
            let mut depth = 1;
            while depth != 0 {
                match lex.next_token()?.text {
                    "[" => depth += 1,
                    "]" => depth -= 1,
                    "" => return Ok(false),
                    _ => {}
                }
            }
            next = lex.next_token()?.text;
        }
        Ok(matches!(
            next,
            "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "&=" | "|=" | "^=" | "<<=" | ">>="
        ))
    }

    fn assignment(&mut self) -> Result<(), Error> {
        let Token { text, pos } = self.advance()?;
        let slot = self.resolve(text, pos, true)?;
        let mut member = None;
        let mut ty = self.kind(slot);
        if matches!(self.token.text, "." | "[") {
            self.emit(Op::Load(slot), pos)?;
            while self.take(".")? {
                let at = self.token.pos;
                let name = self.name()?;
                let (index, kind) = self.field(ty, name, at)?;
                ty = kind;
                if matches!(self.token.text, "." | "[") {
                    self.emit(Op::Field(index), at)?;
                } else {
                    member = Some(index);
                }
            }
        }
        let indexed = self.take("[")?;
        let expected = if indexed {
            ty.require(Kind::Array, pos)?;
            let index = self.nested(1, 1)?;
            self.check(index, Kind::Int, pos)?;
            self.expect("]", "expected ']' after array index")?;
            Kind::Int
        } else {
            ty
        };
        let assign = self.advance()?.text;
        if let Some(index) = member
            && assign != "="
        {
            self.emit(Op::Dup, pos)?;
            self.emit(Op::Field(index), pos)?;
        } else if assign != "=" {
            self.emit(
                if indexed {
                    Op::Builtin(Builtin::At)
                } else {
                    Op::Load(slot)
                },
                pos,
            )?;
        }
        let start = self.pc();
        let pending =
            2 * usize::from(indexed) + usize::from(member.is_some()) + usize::from(assign != "=");
        let mut rhs = self.nested(1, pending)?;
        if assign != "=" {
            let op = operator(&assign[..assign.len() - 1]).unwrap().1;
            rhs = expected.binary(op, rhs, pos)?;
            if !self.program.code.fuse_binary(start, op, pos) {
                self.emit(Op::Binary(op), pos)?;
            }
        }
        self.check(rhs, expected, pos)?;
        self.terminator()?;
        if !indexed && matches!(expected, Kind::Array | Kind::Any | Kind::Custom(_)) {
            // Reassignment can release a backing array. The VM checks actual live words.
            self.words = self.fixed_words;
        }
        self.emit(
            if let Some(index) = member {
                Op::SetField(index, false)
            } else if indexed {
                Op::SetIndex
            } else {
                Op::Store(slot)
            },
            pos,
        )
    }

    fn condition(&mut self) -> Result<(), Error> {
        let pos = self.token.pos;
        self.expr(1)?
            .require(Kind::Bool, pos)
            .map_err(|_| pos.error("condition must be true or false"))
    }

    fn conditional(&mut self, value: bool, required: bool) -> Result<Option<Kind>, Error> {
        self.condition()?;
        let skip = self.jump(Op::Branch {
            to: 0,
            kind: BranchKind::IfFalse,
        })?;
        let left = self.block(value)?;
        if self.take("else")? {
            if value && left.is_none() {
                self.emit(Op::Const(Value::Unit), self.token.pos)?;
            }
            let end = self.jump(Op::Jump(0))?;
            self.patch(skip);
            let right = if self.take("if")? {
                self.enter()?;
                let kind = self.conditional(value, required)?;
                self.depth -= 1;
                kind
            } else {
                self.block(value)?
            };
            if value && right.is_none() {
                self.emit(Op::Const(Value::Unit), self.token.pos)?;
            }
            self.patch(end);
            if value {
                return Ok(Some(match (left, right) {
                    (Some(a), Some(b)) if a == b => a,
                    (Some(a), Some(b)) if required || self.token.text == "}" => {
                        a.require(b, self.token.pos)?;
                        Kind::Any
                    }
                    _ => Kind::Any,
                }));
            }
        } else {
            if required {
                return Err(self
                    .token
                    .pos
                    .error("if expression requires an else branch"));
            }
            if left.is_some() {
                self.emit(Op::Pop(1), self.token.pos)?;
            }
            self.patch(skip);
        }
        Ok(None)
    }

    fn loop_statement(&mut self) -> Result<(), Error> {
        let Token { text, pos } = self.advance()?;
        let base = self.locals.len();
        let mut advance: fn(u16) -> Op = Op::Range;
        let range = if text == "for" {
            let name = self.name()?;
            self.expect("in", "expected 'in' after loop variable")?;
            let first = self.expr(1)?;
            if self.take("..")? {
                if self.take("=")? {
                    advance = Op::Inclusive;
                }
                first
                    .require(Kind::Int, pos)
                    .map_err(|_| pos.error("range requires integer bounds"))?;
                self.nested(1, 1)?
                    .require(Kind::Int, pos)
                    .map_err(|_| pos.error("range requires integer bounds"))?;
            } else {
                self.check(first, Kind::Array, pos)?;
                self.emit(Op::Const(Value::Int(0)), pos)?;
                advance = Op::Each;
            }
            self.local("", false, first)?;
            self.local("", false, Kind::Int)?;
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
            locals: self.locals.len() + self.temps,
            handlers: self.handlers,
        });
        if let Some(name) = range {
            self.emit(advance(exit), pos)?;
            self.local(name, false, Kind::Int)?;
        } else if text == "while" {
            self.condition()?;
            self.emit(
                Op::Branch {
                    to: exit,
                    kind: BranchKind::IfFalse,
                },
                pos,
            )?;
        }
        self.expect("{", "expected '{'")?;
        self.block_contents(false, self.current_loop)?;
        if range.is_some() {
            self.locals.pop();
        }
        self.current_loop = outer;
        self.patch(exit);
        self.discard(base)?;
        self.locals.truncate(base);
        Ok(())
    }

    fn attempt(&mut self, pos: Position) -> Result<Kind, Error> {
        let handler = self.jump(Op::Try(0))?;
        self.handlers += 1;
        let normal = self.block(true)?;
        self.handlers -= 1;
        if normal.is_none() {
            self.emit(Op::Const(Value::Unit), pos)?;
        }
        self.emit(Op::EndTry, pos)?;
        let end = self.jump(Op::Jump(0))?;
        self.patch(handler);
        self.expect("catch", "expected 'catch error' after try block")?;
        let name = self.name()?;
        self.local(name, false, Kind::Text)?;
        let fallback = self.block(true)?;
        if fallback.is_none() {
            self.emit(Op::Const(Value::Unit), pos)?;
        }
        self.emit(Op::Unscope(1), pos)?;
        self.locals.pop();
        self.patch(end);
        Ok(match (normal, fallback) {
            (Some(a), Some(b)) if a == b => a,
            (Some(a), Some(b)) => {
                a.require(b, pos)?;
                Kind::Any
            }
            _ => Kind::Any,
        })
    }

    fn function(&mut self, public: bool) -> Result<(), Error> {
        let pos = self.advance()?.pos;
        if self.depth != 0 {
            return Err(pos.error("functions must be at top level"));
        }
        let name = self.name()?;
        if self.owner.is_none() && builtin(name).is_some() {
            return Err(pos.error("built-in name is reserved"));
        }
        if (self.module != 0 || self.owner.is_some())
            && self.program.functions.iter().any(|f| {
                f.module == self.module
                    && f.owner == self.owner
                    && self.program.name(f.name) == name
            })
        {
            return Err(pos.error("duplicate function in this namespace"));
        }
        self.expect("(", "expected '('")?;
        let params = self.program.params.len() as u16;
        let mut receiver = false;
        if !self.take(")")? {
            loop {
                let mutable = self.take("mut")?;
                let param = self.name()?;
                if self.locals.iter().any(|arg| arg.name == param) {
                    return Err(pos.error("duplicate parameter"));
                }
                let kind = if param == "self"
                    && let Some(owner) = self.owner
                {
                    if !self.locals.is_empty() {
                        return Err(pos.error("self must be the first parameter"));
                    }
                    receiver = true;
                    Kind::Custom(owner)
                } else {
                    self.annotation(":")?
                };
                self.check_export(kind, public, pos)?;
                self.local(param, mutable, kind)?;
                self.program
                    .params
                    .push((kind, mutable))
                    .map_err(|_| pos.error("function parameter storage exhausted"))?;
                if self.take(")")? {
                    break;
                }
                self.expect(",", "expected ',' or ')'")?;
                if self.take(")")? {
                    break;
                }
            }
        }
        let result = self.annotation("->")?;
        self.check_export(result, public, pos)?;
        let skip = self.jump(Op::Jump(0))?;
        self.program
            .functions
            .push(Function {
                name: Name::store(&mut self.program.names, name, pos)?,
                module: self.module,
                owner: self.owner,
                public,
                receiver,
                entry: self.pc(),
                arity: self.locals.len() as u8,
                result,
                params,
            })
            .map_err(|_| pos.error("function limit reached; use :reset"))?;
        self.in_function = true;
        self.saw_return = false;
        if let Some(tail) = self.block(true)? {
            self.check_result(tail, pos)?;
        } else {
            if !matches!(result, Kind::Unit | Kind::Any) && !self.saw_return {
                return Err(pos.error("function needs a return value"));
            }
            self.emit(Op::Const(Value::Unit), pos)?;
            if result != Kind::Any {
                self.emit(Op::Builtin(Builtin::Check(result)), pos)?;
            }
        }
        self.emit(Op::Return, pos)?;
        self.in_function = false;
        self.locals.clear();
        self.patch(skip);
        Ok(())
    }

    // Account for operands beneath a nested block's locals on the value stack.
    fn nested(&mut self, min: u8, pending: usize) -> Result<Kind, Error> {
        self.temps += pending;
        let result = self.expr(min)?;
        self.temps -= pending;
        Ok(result)
    }

    fn expr(&mut self, min: u8) -> Result<Kind, Error> {
        self.enter()?;
        let Token { text, pos } = self.advance()?;
        let mut ty = match text {
            "{" => match self.block_contents(true, None)? {
                Some(kind) => kind,
                None => {
                    self.emit(Op::Const(Value::Unit), pos)?;
                    Kind::Unit
                }
            },
            "if" => self.conditional(true, true)?.unwrap(),
            "match" => self.match_expr(pos)?,
            "try" => self.attempt(pos)?,
            "[" => self.array(pos)?,
            "(" if self.take(")")? => {
                self.emit(Op::Const(Value::Unit), pos)?;
                Kind::Unit
            }
            "(" => {
                let t = self.expr(1)?;
                self.expect(")", "expected ')'")?;
                t
            }
            "-" | "!" => {
                if text == "-" && self.take("2147483648")? {
                    self.emit(Op::Const(Value::Int(i32::MIN)), pos)?;
                    Kind::Int
                } else {
                    let t = self.expr(10)?;
                    if text == "-" {
                        t.numeric(pos)?;
                    } else if !matches!(t, Kind::Bool | Kind::Int | Kind::Any) {
                        return Err(pos.error("expected a boolean or integer"));
                    }
                    self.emit(if text == "-" { Op::Neg } else { Op::Not }, pos)?;
                    t
                }
            }
            "true" | "false" => {
                self.emit(Op::Const(Value::Bool(text == "true")), pos)?;
                Kind::Bool
            }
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
                Kind::Text
            }
            _ if text.as_bytes().first().is_some_and(u8::is_ascii_digit) => {
                if float_literal(text) {
                    let n = text
                        .parse::<f32>()
                        .ok()
                        .filter(|n| n.is_finite())
                        .ok_or_else(|| pos.error("invalid or out-of-range f32"))?;
                    self.emit(Op::Const(Value::Float(n)), pos)?;
                    Kind::Float
                } else {
                    let n = integer(text)
                        .ok_or_else(|| pos.error("invalid or out-of-range integer"))?;
                    self.emit(Op::Const(Value::Int(n)), pos)?;
                    Kind::Int
                }
            }
            "struct" | "Self" => self.named_expr(text, pos)?,
            _ if identifier(text) => self.named_expr(text, pos)?,
            _ => return Err(pos.error("expected an expression")),
        };
        loop {
            let at = self.token.pos;
            if self.take("[")? {
                ty.require(Kind::Array, at)?;
                if self.token.text == ".." {
                    self.emit(Op::Const(Value::Int(0)), at)?;
                } else {
                    self.nested(1, 1)?.require(Kind::Int, at)?;
                }
                if self.take("..")? {
                    if self.token.text == "]" {
                        self.emit(Op::Const(Value::Unit), at)?;
                    } else {
                        let end = self.nested(1, 2)?;
                        self.check(end, Kind::Int, at)?;
                    }
                    self.emit(Op::Slice, at)?;
                    ty = Kind::Array;
                } else {
                    self.emit(Op::Index, at)?;
                    ty = Kind::Int;
                }
                self.expect("]", "expected ']' after array index")?;
            } else if self.take(".")? {
                let pos = self.token.pos;
                let name = self.name()?;
                if self.token.text != "(" {
                    let (id, kind) = self.field(ty, name, pos)?;
                    self.emit(Op::Field(id), pos)?;
                    ty = kind;
                    continue;
                }
                if let Kind::Custom(id) = ty {
                    let module = self.program.types[id as usize].module;
                    ty = self.call(module, Some(id), name, true, pos)?;
                    continue;
                }
                let (method, arity) = match name {
                    "on" => (Builtin::Write(Some(true)), 0),
                    "off" => (Builtin::Write(Some(false)), 0),
                    "toggle" => (Builtin::Write(None), 0),
                    "set" => (Builtin::Set, 1),
                    "read" => (Builtin::Read, 0),
                    "len" => (Builtin::Length, 0),
                    "sum" => (Builtin::Sum, 0),
                    "duty" => (Builtin::Duty, 1),
                    "read_reg" => (Builtin::I2cRead, 2),
                    "write_reg" => (Builtin::I2cWrite, 3),
                    "read_reg_into" => (Builtin::I2cReadInto(true), 3),
                    "read_into" => (Builtin::I2cReadInto(false), 2),
                    "probe" => (Builtin::I2cProbe, 1),
                    "write" if ty == Kind::I2c => (Builtin::I2cWriteFrom, 2),
                    "write" => (Builtin::WriteBytes, 1),
                    "transfer" => (Builtin::SpiTransfer, 1),
                    "transfer_byte" => (Builtin::SpiByte, 1),
                    "read_byte" => (Builtin::UartRead, 0),
                    "write_byte" => (Builtin::UartWrite, 1),
                    _ => return Err(pos.error("unknown method")),
                };
                ty = ty.method(method, pos)?;
                self.temps += 1;
                self.arguments(arity, Some(method), 0)?;
                self.temps -= 1;
                self.emit(Op::Builtin(method), pos)?;
            } else {
                break;
            }
        }
        loop {
            let Token { text, pos } = self.token;
            if matches!(text, "&&" | "||") {
                let prec = if text == "||" { 1 } else { 2 };
                if prec < min {
                    break;
                }
                ty.require(Kind::Bool, pos)?;
                self.advance()?;
                let branch = self.jump(Op::Branch {
                    to: 0,
                    kind: if text == "||" {
                        BranchKind::Or
                    } else {
                        BranchKind::And
                    },
                })?;
                let t = self.expr(prec + 1)?;
                t.require(Kind::Bool, pos)?;
                if t == Kind::Any {
                    self.emit(Op::CheckBool, pos)?;
                }
                self.patch(branch);
                ty = Kind::Bool;
            } else if let Some((prec, op)) = operator(text) {
                if prec < min {
                    break;
                }
                self.advance()?;
                let start = self.pc();
                let rhs = self.nested(prec + 1, 1)?;
                ty = ty.binary(op, rhs, pos)?;
                if !self.program.code.fuse_binary(start, op, pos) {
                    self.emit(Op::Binary(op), pos)?;
                }
            } else {
                break;
            }
        }
        self.depth -= 1;
        Ok(ty)
    }

    fn parameter(&mut self, index: usize, actual: Kind, pos: Position) -> Result<(), Error> {
        let (expected, mutable) = self.program.params[index];
        let checked = self.check(actual, expected, pos)?;
        let record =
            matches!(checked, Kind::Custom(id) if !self.program.types[id as usize].is_enum);
        if !mutable && (record || matches!(checked, Kind::Array | Kind::Any)) {
            self.emit(Op::Builtin(Builtin::ReadOnly), pos)?;
        } else if mutable && record {
            self.emit(Op::Builtin(Builtin::WritableRecord), pos)?;
        }
        Ok(())
    }

    fn arguments(&mut self, arity: u8, builtin: Option<Builtin>, params: u16) -> Result<(), Error> {
        use Builtin::*;
        self.expect("(", "expected '('")?;
        for i in 0..arity {
            if i > 0 {
                self.expect(",", "expected another argument")?;
            }
            let pos = self.token.pos;
            let mut lookahead = self.lexer.clone();
            let literal = if self.token.text == "-" {
                integer(lookahead.next_token()?.text).and_then(i32::checked_neg)
            } else {
                self.const_int()
            };
            if matches!(lookahead.next_token()?.text, "," | ")")
                && let Some(n) = literal
                && let Some(op) = builtin
            {
                let result = match op {
                    Sleep if n < 0 => Err("negative sleep duration"),
                    Pin(Mode::Analog) if !(26..=28).contains(&n) => {
                        Err("ADC requires GP26, GP27 or GP28")
                    }
                    Pin(Mode::Analog) => Ok(()),
                    Pin(_) if !(0..=22).contains(&n) => Err("use GP0..22 or Pin::led()"),
                    Pwm if i == 0 && n != 0 => Err("PWM requires GP0"),
                    Pwm if i == 1 => peripherals::pwm_hz(n).map(|_| ()),
                    Duty => peripherals::duty(n).map(|_| ()),
                    I2c if i32::from(i) + 4 != n => Err("I2C requires GP4 SDA and GP5 SCL"),
                    I2cRead | I2cWrite | I2cProbe | I2cReadInto(_) | I2cWriteFrom if i == 0 => {
                        peripherals::address(n).map(|_| ())
                    }
                    I2cRead | I2cWrite | UartWrite | SpiByte => peripherals::byte(n).map(|_| ()),
                    I2cReadInto(true) if i == 1 => peripherals::byte(n).map(|_| ()),
                    Spi => peripherals::spi_hz(n).map(|_| ()),
                    Uart => peripherals::uart_baud(n).map(|_| ()),
                    _ => Ok(()),
                };
                result.map_err(|msg| pos.error(msg))?;
            }
            let kind = self.nested(1, i as usize)?;
            match builtin {
                None => {
                    self.parameter(params as usize + i as usize, kind, pos)?;
                }
                Some(Print) => (),
                Some(Set) => kind
                    .require(Kind::Bool, pos)
                    .map_err(|_| pos.error("set expects true or false"))?,
                Some(Assert) => kind.require(Kind::Bool, pos)?,
                Some(AsInt | AsFloat) => kind.numeric(pos)?,
                Some(I2cReadInto(_) | I2cWriteFrom | SpiTransfer | WriteBytes)
                    if i + 1 == arity =>
                {
                    self.check(kind, Kind::Array, pos)?;
                }
                _ => kind.require(Kind::Int, pos)?,
            }
        }
        if arity > 0 {
            self.take(",")?;
        }
        self.expect(")", "expected ')' or fewer arguments")
    }

    fn named_expr(&mut self, name: &str, pos: Position) -> Result<Kind, Error> {
        use Builtin::*;
        if matches!(self.token.text, "::" | "{")
            && let Some(id) = self.custom(self.module, name)
            && (self.token.text == "::" || self.resolve(name, pos, false).is_err())
        {
            return self.constructor(id, pos);
        }
        if self.take("::")? {
            let method = self.name()?;
            if let Some(module) = self.module_id(name) {
                return self.qualified(module, method, pos);
            }
            if let Some(function) = library::lookup(name, method) {
                let signature = function.signature();
                self.expect("(", "expected '('")?;
                for (i, &expected) in signature.args.iter().enumerate() {
                    if i > 0 {
                        self.expect(",", "expected another argument")?;
                    }
                    let at = self.token.pos;
                    let actual = self.nested(1, i)?;
                    self.check(actual, expected, at)?;
                }
                if !signature.args.is_empty() {
                    self.take(",")?;
                }
                self.expect(")", "expected ')' or fewer arguments")?;
                self.emit(Op::Builtin(Library(function)), pos)?;
                return Ok(signature.result);
            }
            let (op, args) = match (name, method) {
                ("Pin", "led") | ("Adc", "temp") => {
                    let value = if name == "Pin" {
                        Value::Pin(LED, Mode::Output)
                    } else {
                        Value::Pin(TEMPERATURE, Mode::Analog)
                    };
                    self.arguments(0, None, 0)?;
                    self.emit(Op::Const(value), pos)?;
                    return Ok(Kind::of(value));
                }
                ("Pin", "out") => (Pin(Mode::Output), 1),
                ("Pin", "input") => (Pin(Mode::Input), 1),
                ("Pin", "pull_up") => (Pin(Mode::PullUp), 1),
                ("Pin", "pull_down") => (Pin(Mode::PullDown), 1),
                ("Adc", "new") => (Pin(Mode::Analog), 1),
                ("Pwm", "new") => (Pwm, 2),
                ("I2c", "new") => (I2c, 2),
                ("Spi", "new") => (Spi, 1),
                ("Uart", "new") => (Uart, 1),
                _ => {
                    return Err(
                        pos.error("unknown library function or constructor; see microrust libs")
                    );
                }
            };
            self.arguments(args, Some(op), 0)?;
            self.emit(Op::Builtin(op), pos)?;
            return Ok(match op {
                Pin(mode) => Kind::pin(mode),
                Pwm => Kind::Pwm,
                I2c => Kind::I2c,
                Spi => Kind::Spi,
                Uart => Kind::Uart,
                _ => unreachable!(),
            });
        }
        if matches!(name, "print" | "println" | "assert")
            && self.take("!")?
            && self.token.text != "("
        {
            return Err(pos.error("expected '('"));
        }
        if self.token.text != "(" {
            let slot = self.resolve(name, pos, false)?;
            if let Slot::Global(n) = slot
                && let Some(v) = self.program.globals[n as usize].constant
            {
                self.emit(Op::Const(Value::Int(v)), pos)?;
            } else {
                self.emit(Op::Load(slot), pos)?;
            }
            return Ok(self.kind(slot));
        }
        if let Some((op, arity)) = builtin(name) {
            self.arguments(arity, Some(op), 0)?;
            self.emit(Op::Builtin(op), pos)?;
            return Ok(match op {
                Sleep | Print | Assert => Kind::Unit,
                AsFloat => Kind::Float,
                _ => Kind::Int,
            });
        }
        self.call(self.module, None, name, false, pos)
    }
}
