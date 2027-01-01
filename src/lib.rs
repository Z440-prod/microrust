#![no_std]
#![forbid(unsafe_code)]

//! The compiler and resumable virtual machine shared by USB firmware and the host.

mod compiler;
mod lexer;
#[cfg(feature = "host")]
pub use lexer::Lexer;
pub mod network;
pub mod peripherals;
pub use network::Network;
pub mod storage;
mod types;
mod vm;

use core::fmt;
pub use vm::{Action, Event, Mode, Value, Vm, library};

/// Four flash sectors minus the commit page.
pub const MAX_SOURCE: usize = 16_128;
pub const SOURCE_TOO_LARGE: &str = "source exceeds 16128 bytes";
pub const ARRAY_WORDS: usize = 1024;
pub const LED: u8 = 255;
pub const TEMPERATURE: u8 = 254;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Position {
    pub line: u16,
    pub column: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Error {
    pub at: Position,
    pub message: &'static str,
}

impl Position {
    fn error(self, message: &'static str) -> Error {
        Error { at: self, message }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}:{}: {}", self.at.line, self.at.column, self.message)
    }
}

/// A terminal waits for an open brace or parenthesis to close before submitting.
pub fn incomplete(source: &str) -> bool {
    let mut lexer = lexer::Lexer::new(source);
    let mut depth = 0i32;
    while let Ok(token) = lexer.next_token() {
        match token.text {
            "{" | "(" | "[" => depth += 1,
            "}" | ")" | "]" => depth -= 1,
            "" => return depth > 0,
            _ => {}
        }
        if depth < 0 {
            return false;
        }
    }
    false
}
