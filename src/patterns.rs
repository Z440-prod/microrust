//! Match a scalar or a unit enum once, with bounded exhaustiveness checks.
use super::{Binary, BranchKind, Compiler, Error, Kind, Op, Position, Value};

impl Compiler<'_, '_> {
    pub(super) fn match_expr(&mut self, pos: Position) -> Result<Kind, Error> {
        let subject = self.expr(1)?;
        self.expect("{", "expected '{' after match value")?;
        let required = match subject {
            Kind::Bool => 2,
            Kind::Custom(id) if self.program.types[id as usize].is_enum => {
                self.program.types[id as usize].count
            }
            Kind::Int | Kind::Text | Kind::Any => 0,
            _ => return Err(pos.error("match requires an enum, bool, i32 or str")),
        };
        // One exit trampoline keeps the compiler's scratch space independent of arm count.
        let first = self.jump(Op::Jump(0))?;
        let exit = self.jump(Op::Jump(0))?;
        self.patch(first);
        let mut result = None;
        let mut seen = 0u32;
        let mut complete = false;
        while !self.take("}")? {
            let at = self.token.pos;
            if complete {
                return Err(at.error("unreachable match arm"));
            }
            let skip = if self.take("_")? {
                complete = true;
                None
            } else {
                self.emit(Op::Dup, at)?;
                let (kind, index) = self.pattern()?;
                kind.require(subject, at)?;
                if required != 0 {
                    let bit = 1u32 << index;
                    if seen & bit != 0 {
                        return Err(at.error("duplicate match pattern"));
                    }
                    seen |= bit;
                    complete = seen.count_ones() == u32::from(required);
                }
                self.emit(Op::Binary(Binary::Eq), at)?;
                Some(self.jump(Op::Branch {
                    to: 0,
                    kind: BranchKind::IfFalse,
                })?)
            };
            self.expect("=>", "expected '=>' after match pattern")?;
            self.emit(Op::Pop(1), at)?;
            let braced = self.token.text == "{";
            let kind = self.expr(1)?;
            result = Some(match result {
                Some(other) if other != kind => {
                    kind.require(other, at)?;
                    Kind::Any
                }
                _ => kind,
            });
            self.emit(Op::Jump(exit), at)?;
            if let Some(skip) = skip {
                self.patch(skip);
            }
            if self.take("}")? {
                break;
            }
            if !self.take(",")? && !braced {
                return Err(self.token.pos.error("expected ',' between match arms"));
            }
        }
        if !complete {
            return Err(pos.error("non-exhaustive match; add a final '_ => ...' arm"));
        }
        self.emit(Op::NoMatch, pos)?;
        self.patch(exit);
        Ok(result.unwrap())
    }

    fn pattern(&mut self) -> Result<(Kind, u8), Error> {
        let token = self.token;
        let pos = token.pos;
        if matches!(token.text, "true" | "false") {
            self.advance()?;
            let value = token.text == "true";
            self.emit(Op::Const(Value::Bool(value)), pos)?;
            return Ok((Kind::Bool, u8::from(value)));
        }
        if self.take("-")? {
            let value = if self.take("2147483648")? {
                i32::MIN
            } else {
                let n = self
                    .const_int()
                    .and_then(i32::checked_neg)
                    .ok_or_else(|| pos.error("expected a negative integer literal"))?;
                self.advance()?;
                n
            };
            self.emit(Op::Const(Value::Int(value)), pos)?;
            return Ok((Kind::Int, 0));
        }
        if token.text.starts_with('"') || self.const_int().is_some() {
            let pc = self.pc();
            let kind = self.expr(10)?;
            if self.pc() != pc + 1 || !matches!(kind, Kind::Int | Kind::Text) {
                return Err(pos.error("expected an integer or text literal"));
            }
            return Ok((kind, 0));
        }
        let name = self.advance()?.text;
        let (module, ty) = if let Some(module) = self.module_id(name) {
            self.expect("::", "expected a qualified enum type")?;
            (module, self.name()?)
        } else {
            (self.module, name)
        };
        if module != 0 && self.token.text == "=>" {
            let kind = self.qualified(module, ty, pos)?;
            if kind != Kind::Int {
                return Err(pos.error("expected an integer constant"));
            }
            return Ok((kind, 0));
        }
        let id = self
            .custom(module, ty)
            .ok_or_else(|| pos.error("expected an enum variant or literal"))?;
        let ty = &self.program.types[id as usize];
        if !ty.is_enum || (ty.module != self.module && !ty.public) {
            return Err(pos.error("expected a visible enum type"));
        }
        self.expect("::", "expected '::' before enum variant")?;
        let variant = self.name()?;
        let index = self
            .program
            .members(id)
            .iter()
            .position(|v| self.program.name(v.name) == variant)
            .ok_or_else(|| pos.error("unknown enum variant"))? as u8;
        self.emit(Op::Variant(id, index), pos)?;
        Ok((Kind::Custom(id), index))
    }
}
