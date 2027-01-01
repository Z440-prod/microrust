use crate::{Error, Position};

#[derive(Clone, Copy)]
pub struct Token<'a> {
    pub text: &'a str,
    pub pos: Position,
}

#[derive(Clone)]
pub struct Lexer<'a> {
    rest: &'a str,
    pos: Position,
}

impl<'a> Lexer<'a> {
    pub fn new(source: &'a str) -> Self {
        Self {
            rest: source,
            pos: Position { line: 1, column: 1 },
        }
    }

    pub fn control_error(&mut self, offset: usize) -> Error {
        self.advance(offset);
        self.pos.error("unexpected control character")
    }

    fn advance(&mut self, n: usize) {
        for c in self.rest[..n].chars() {
            if c == '\n' {
                self.pos.line = self.pos.line.saturating_add(1);
                self.pos.column = 1;
            } else {
                self.pos.column = self.pos.column.saturating_add(1);
            }
        }
        self.rest = &self.rest[n..];
    }

    pub fn next_token(&mut self) -> Result<Token<'a>, Error> {
        loop {
            let bytes = self.rest.as_bytes();
            if bytes.first().is_some_and(u8::is_ascii_whitespace) {
                self.advance(1);
            } else if self.rest.starts_with("//") {
                self.advance(self.rest.find('\n').unwrap_or(self.rest.len()));
            } else {
                break;
            }
        }
        let pos = self.pos;
        let s = self.rest;
        let bytes = s.as_bytes();
        let Some(&first) = bytes.first() else {
            return Ok(Token { text: "", pos });
        };
        let mut n = 1;
        if first.is_ascii_digit() && !s.starts_with("0x") && !s.starts_with("0b") {
            while bytes
                .get(n)
                .is_some_and(|c| c.is_ascii_digit() || *c == b'_')
            {
                n += 1;
            }
            if bytes.get(n) == Some(&b'.') && bytes.get(n + 1).is_some_and(u8::is_ascii_digit) {
                n += 1;
                while bytes.get(n).is_some_and(u8::is_ascii_digit) {
                    n += 1;
                }
            }
            if matches!(bytes.get(n), Some(b'e' | b'E')) {
                n += 1;
                if matches!(bytes.get(n), Some(b'+' | b'-')) {
                    n += 1;
                }
                while bytes.get(n).is_some_and(u8::is_ascii_digit) {
                    n += 1;
                }
            }
        } else if first.is_ascii_alphanumeric() || first == b'_' {
            while n < bytes.len() && (bytes[n].is_ascii_alphanumeric() || bytes[n] == b'_') {
                n += 1;
            }
        } else if first == b'"' {
            loop {
                match bytes.get(n) {
                    None | Some(b'\r' | b'\n') => return Err(pos.error("unterminated string")),
                    Some(b'"') => {
                        n += 1;
                        break;
                    }
                    Some(b'\\') => {
                        n += 1;
                        if !matches!(bytes.get(n), Some(b'"' | b'\\' | b'n' | b't' | b'r')) {
                            return Err(pos.error("unknown string escape"));
                        }
                    }
                    _ => {}
                }
                n += 1;
            }
        } else if !b"{}[]();,:.+-*/%!=<>&|^~".contains(&first) {
            return Err(pos.error("unexpected character"));
        } else if matches!(bytes.get(..3), Some(b"<<=" | b">>=")) {
            n = 3;
        } else if matches!(
            bytes.get(..2),
            Some(
                b"::"
                    | b"->"
                    | b"=>"
                    | b".."
                    | b"=="
                    | b"!="
                    | b"<="
                    | b">="
                    | b"&&"
                    | b"||"
                    | b"+="
                    | b"-="
                    | b"*="
                    | b"/="
                    | b"%="
                    | b"&="
                    | b"|="
                    | b"^="
                    | b"<<"
                    | b">>"
            )
        ) {
            n = 2;
        }
        self.advance(n);
        Ok(Token { text: &s[..n], pos })
    }
}
