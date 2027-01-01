//! Namespaces, nominal data types and methods. All name lookups happen while compiling.
use super::{Compiler, Error, Kind, Name, Op, Position, Value, library};
use crate::vm::{DataType, Member};

impl Compiler<'_, '_> {
    fn top_level(&self, pos: Position) -> Result<(), Error> {
        if self.depth != 0 {
            return Err(pos.error("declaration must be at top level"));
        }
        Ok(())
    }

    pub(super) fn module_id(&self, name: &str) -> Option<u8> {
        self.program
            .modules
            .iter()
            .position(|m| self.program.name(*m) == name)
            .map(|i| i as u8 + 1)
    }

    pub(super) fn module_block(&mut self, pos: Position) -> Result<(), Error> {
        self.top_level(pos)?;
        self.advance()?;
        let name = self.name()?;
        if self.module_id(name).is_some() || self.custom(0, name).is_some() {
            return Err(pos.error("duplicate namespace"));
        }
        if library::has_module(name)
            || matches!(name, "Pin" | "Adc" | "Pwm" | "I2c" | "Spi" | "Uart")
        {
            return Err(pos.error("built-in namespace is reserved"));
        }
        self.expect(
            "{",
            "expected a module body; use a project file for imports",
        )?;
        self.program
            .modules
            .push(Name::store(&mut self.program.names, name, pos)?)
            .map_err(|_| pos.error("module limit reached; use :reset"))?;
        self.module = self.program.modules.len() as u8;
        while !self.take("}")? {
            let public = self.take("pub")?;
            match self.token.text {
                "const" => {
                    let name = self.lexer.clone().next_token()?.text;
                    if self
                        .program
                        .globals
                        .iter()
                        .any(|g| g.module == self.module && self.program.name(g.name) == name)
                    {
                        return Err(self.token.pos.error("duplicate constant in this namespace"));
                    }
                    self.statement(false)?;
                    self.program.globals.last_mut().unwrap().public = public;
                }
                "fn" => self.function(public)?,
                "struct" | "enum" => self.data_type(public)?,
                "impl" if !public => self.implementation()?,
                "" => return Err(self.token.pos.error("expected '}' after module")),
                _ => {
                    return Err(self
                        .token
                        .pos
                        .error("expected a function, constant, struct, enum or impl in module"));
                }
            }
        }
        self.module = 0;
        Ok(())
    }

    pub(super) fn custom(&self, module: u8, name: &str) -> Option<u8> {
        if name == "Self" && module == self.module {
            return self.owner;
        }
        self.program
            .types
            .iter()
            .position(|ty| ty.module == module && self.program.name(ty.name) == name)
            .map(|i| i as u8)
    }

    pub(super) fn type_name(&mut self) -> Result<Kind, Error> {
        let token = self.advance()?;
        if token.text == "(" {
            self.expect(")", "expected ')' in unit type")?;
            return Ok(Kind::Unit);
        }
        let (module, name) = if self.take("::")? {
            let module = self
                .module_id(token.text)
                .ok_or_else(|| token.pos.error("unknown module"))?;
            (module, self.name()?)
        } else {
            if let Ok(primitive) = Kind::parse(token.text, token.pos) {
                return Ok(primitive);
            }
            (self.module, token.text)
        };
        let id = self
            .custom(module, name)
            .ok_or_else(|| token.pos.error("unknown type"))?;
        self.require_visible(id, token.pos)?;
        Ok(Kind::Custom(id))
    }

    fn require_visible(&self, id: u8, pos: Position) -> Result<(), Error> {
        let ty = &self.program.types[id as usize];
        if ty.module != self.module && !ty.public {
            return Err(pos.error("type is private"));
        }
        Ok(())
    }

    pub(super) fn check_export(
        &self,
        kind: Kind,
        public: bool,
        pos: Position,
    ) -> Result<(), Error> {
        if public
            && let Kind::Custom(id) = kind
            && !self.program.types[id as usize].public
        {
            return Err(pos.error("public interface exposes a private type"));
        }
        Ok(())
    }

    pub(super) fn data_type(&mut self, public: bool) -> Result<(), Error> {
        let keyword = self.advance()?;
        let pos = keyword.pos;
        self.top_level(pos)?;
        let is_enum = keyword.text == "enum";
        let name = self.name()?;
        if self.custom(self.module, name).is_some()
            || self.module_id(name).is_some()
            || Kind::parse(name, pos).is_ok()
            || name == "Pin"
            || library::has_module(name)
        {
            return Err(pos.error("duplicate or reserved type name"));
        }
        self.expect("{", "expected '{' after type name")?;
        let first = self.program.members.len();
        let owner = self.program.types.len() as u8;
        while !self.take("}")? {
            let visible = is_enum || self.take("pub")?;
            let at = self.token.pos;
            let member = self.name()?;
            if self.program.members[first..]
                .iter()
                .any(|m| self.program.name(m.name) == member)
            {
                return Err(at.error("duplicate field or variant"));
            }
            let kind = if is_enum {
                Kind::Unit
            } else {
                self.expect(":", "expected a field type")?;
                let kind = self.type_name()?;
                self.check_export(kind, public && visible, at)?;
                kind
            };
            self.program
                .members
                .push(Member {
                    name: Name::store(&mut self.program.names, member, at)?,
                    kind,
                    public: visible,
                    owner,
                })
                .map_err(|_| at.error("field and variant limit reached; use :reset"))?;
            if self.take("}")? {
                break;
            }
            self.expect(",", "expected ',' or '}'")?;
        }
        let count = self.program.members.len() - first;
        if !(1..=32).contains(&count) {
            return Err(pos.error("expected 1 to 32 fields or variants"));
        }
        self.program
            .types
            .push(DataType {
                name: Name::store(&mut self.program.names, name, pos)?,
                public,
                module: self.module,
                is_enum,
                first: first as u8,
                count: count as u8,
            })
            .map_err(|_| pos.error("type limit reached; use :reset"))
    }

    pub(super) fn implementation(&mut self) -> Result<(), Error> {
        let pos = self.advance()?.pos;
        self.top_level(pos)?;
        let name = self.name()?;
        let id = self
            .custom(self.module, name)
            .ok_or_else(|| pos.error("impl requires a type declared in this module"))?;
        self.expect("{", "expected '{' after type name")?;
        self.owner = Some(id);
        while !self.take("}")? {
            let public = self.take("pub")?;
            if self.token.text != "fn" {
                return Err(self.token.pos.error("expected a function in impl"));
            }
            self.function(public)?;
        }
        self.owner = None;
        Ok(())
    }

    pub(super) fn qualified(
        &mut self,
        module: u8,
        name: &str,
        pos: Position,
    ) -> Result<Kind, Error> {
        if self.token.text == "(" {
            return self.call(module, None, name, false, pos);
        }
        if let Some(id) = self.custom(module, name) {
            self.require_visible(id, pos)?;
            return self.constructor(id, pos);
        }
        let (i, constant) = self
            .program
            .globals
            .iter()
            .enumerate()
            .find(|(_, g)| g.module == module && self.program.name(g.name) == name)
            .ok_or_else(|| pos.error("unknown module item"))?;
        if module != self.module && !constant.public {
            return Err(pos.error("constant is private"));
        }
        let kind = constant.kind;
        let op = match constant.constant {
            Some(n) => Op::Const(Value::Int(n)),
            None => Op::Load(super::Slot::Global(i as u8)),
        };
        self.emit(op, pos)?;
        Ok(kind)
    }

    pub(super) fn call(
        &mut self,
        module: u8,
        owner: Option<u8>,
        name: &str,
        receiver: bool,
        pos: Position,
    ) -> Result<Kind, Error> {
        let f = self
            .program
            .functions
            .iter()
            .rev()
            .find(|f| f.module == module && f.owner == owner && self.program.name(f.name) == name)
            .ok_or_else(|| pos.error("unknown function; define it before use"))?;
        if self.module != module && !f.public {
            return Err(pos.error("function is private"));
        }
        if receiver && !f.receiver {
            return Err(pos.error("associated function takes no self; use Type::name(...)"));
        }
        let (to, args, params, result) = (f.entry, f.arity, f.params, f.result);
        if receiver {
            self.parameter(params as usize, Kind::Custom(owner.unwrap()), pos)?;
        }
        self.temps += usize::from(receiver);
        self.arguments(
            args - u8::from(receiver),
            None,
            params + u16::from(receiver),
        )?;
        self.temps -= usize::from(receiver);
        // A call can replace a global buffer or a record containing one.
        self.words = self.fixed_words;
        self.emit(Op::Call { to, args }, pos)?;
        Ok(result)
    }
}

impl Compiler<'_, '_> {
    pub(super) fn field(&self, kind: Kind, name: &str, pos: Position) -> Result<(u8, Kind), Error> {
        let Kind::Custom(id) = kind else {
            return Err(
                pos.error("field access requires a known struct type; add a type annotation")
            );
        };
        let ty = &self.program.types[id as usize];
        if ty.is_enum {
            return Err(pos.error("enum has no fields"));
        }
        let (index, field) = self
            .program
            .members(id)
            .iter()
            .enumerate()
            .find(|(_, f)| self.program.name(f.name) == name)
            .ok_or_else(|| pos.error("unknown field"))?;
        if self.module != ty.module && !field.public {
            return Err(pos.error("field is private"));
        }
        Ok((ty.first + index as u8, field.kind))
    }

    pub(super) fn constructor(&mut self, id: u8, pos: Position) -> Result<Kind, Error> {
        let ty = &self.program.types[id as usize];
        let (is_enum, module, first, count) = (ty.is_enum, ty.module, ty.first, ty.count);
        let kind = Kind::Custom(id);
        if self.take("::")? {
            let item = self.name()?;
            if self.token.text == "(" {
                return self.call(module, Some(id), item, false, pos);
            }
            if !is_enum {
                return Err(pos.error("expected an associated function call"));
            }
            let index = self
                .program
                .members(id)
                .iter()
                .position(|v| self.program.name(v.name) == item)
                .ok_or_else(|| pos.error("unknown enum variant"))?;
            self.emit(Op::Variant(id, index as u8), pos)?;
            return Ok(kind);
        }
        if is_enum {
            return Err(pos.error("expected enum variant such as Mode::Ready"));
        }
        self.expect("{", "expected '{' after struct name")?;
        self.emit(Op::Record(id), pos)?;
        let mut seen = 0u32;
        while !self.take("}")? {
            let at = self.token.pos;
            let name = self.name()?;
            let (field, expected) = self.field(kind, name, at)?;
            let bit = 1u32 << (field - first);
            if seen & bit != 0 {
                return Err(at.error("duplicate initializer"));
            }
            seen |= bit;
            let actual = if self.take(":")? {
                self.nested(1, 1)?
            } else {
                let slot = self.resolve(name, at, false)?;
                self.emit(Op::Load(slot), at)?;
                self.kind(slot)
            };
            self.check(actual, expected, at)?;
            self.emit(Op::SetField(field, true), at)?;
            if self.take("}")? {
                break;
            }
            self.expect(",", "expected ',' or '}' after field")?;
        }
        if seen.count_ones() != u32::from(count) {
            return Err(pos.error("missing field in struct initializer"));
        }
        Ok(kind)
    }
}
