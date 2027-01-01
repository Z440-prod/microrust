//! Infer types where they are known. Check dynamic values again at the boundary.
use crate::{
    Error, Position,
    vm::{Binary, Builtin, Mode, Value},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    #[default]
    Any,
    Unit,
    Int,
    Float,
    Bool,
    Text,
    Input,
    Output,
    Adc,
    Array,
    Pwm,
    I2c,
    Spi,
    Uart,
    Custom(u8),
}

impl Kind {
    pub fn of(v: Value) -> Self {
        match v {
            Value::Unit => Self::Unit,
            Value::Int(_) => Self::Int,
            Value::Float(_) => Self::Float,
            Value::Bool(_) => Self::Bool,
            Value::Text(..) => Self::Text,
            Value::Pin(_, mode) => Self::pin(mode),
            Value::Array(..) => Self::Array,
            Value::Record(id, _) | Value::Variant(id, _) => Self::Custom(id),
            Value::Pwm => Self::Pwm,
            Value::I2c => Self::I2c,
            Value::Spi => Self::Spi,
            Value::Uart => Self::Uart,
        }
    }

    pub fn pin(mode: Mode) -> Self {
        match mode {
            Mode::Output => Self::Output,
            Mode::Analog => Self::Adc,
            _ => Self::Input,
        }
    }

    pub fn parse(token: &str, pos: Position) -> Result<Self, Error> {
        Ok(match token {
            "i32" => Self::Int,
            "bool" => Self::Bool,
            "f32" => Self::Float,
            "str" => Self::Text,
            "Array" => Self::Array,
            "Input" => Self::Input,
            "Output" => Self::Output,
            "Adc" => Self::Adc,
            "Pwm" => Self::Pwm,
            "I2c" => Self::I2c,
            "Spi" => Self::Spi,
            "Uart" => Self::Uart,
            _ => {
                return Err(pos.error(
                    "unknown type; try i32, f32, bool, str, Array, Input, Output, Adc, Pwm, I2c, Spi or Uart",
                ));
            }
        })
    }

    pub fn require(self, expected: Self, pos: Position) -> Result<(), Error> {
        if self == expected || matches!(self, Self::Any) || matches!(expected, Self::Any) {
            return Ok(());
        }
        Err(pos.error(match expected {
            Self::Int => "expected an integer (i32)",
            Self::Float => "expected f32; use f32(value) to convert",
            Self::Bool => "expected a boolean (true or false)",
            Self::Array => "expected an integer array",
            Self::Output => "pin is not an output",
            Self::Input => "expected a digital input",
            Self::Text => "expected a string",
            Self::Adc => "expected an ADC channel",
            Self::Pwm => "expected a PWM output",
            Self::I2c => "expected an I2C bus",
            Self::Spi => "expected an SPI bus",
            Self::Uart => "expected a UART",
            Self::Custom(_) => "expected a value of the declared type",
            Self::Unit | Self::Any => "unexpected value",
        }))
    }

    pub fn numeric(self, pos: Position) -> Result<(), Error> {
        if matches!(self, Self::Int | Self::Float | Self::Any) {
            Ok(())
        } else {
            Err(pos.error("expected an integer or f32"))
        }
    }

    pub fn binary(self, op: Binary, rhs: Self, pos: Position) -> Result<Self, Error> {
        use Binary::*;
        if matches!(op, Eq | Ne) {
            return Ok(Self::Bool);
        }
        if matches!(op, Shl | Shr | Xor | And | Or | Mod) {
            self.require(Self::Int, pos)?;
            rhs.require(Self::Int, pos)?;
            return Ok(Self::Int);
        }
        self.numeric(pos)?;
        rhs.numeric(pos)?;
        rhs.require(self, pos)?;
        if matches!(op, Lt | Gt | Le | Ge) {
            Ok(Self::Bool)
        } else if self == Self::Any {
            Ok(rhs)
        } else {
            Ok(self)
        }
    }

    pub fn method(self, op: Builtin, pos: Position) -> Result<Self, Error> {
        use Builtin::*;
        match op {
            Read => match self {
                Self::Adc => Ok(Self::Int),
                Self::Input | Self::Output => Ok(Self::Bool),
                Self::Any => Ok(Self::Any),
                _ => Err(pos.error("expected a pin or ADC channel")),
            },
            Length if matches!(self, Self::Text | Self::Any) => Ok(Self::Int),
            Length | Sum => {
                self.require(Self::Array, pos)?;
                Ok(Self::Int)
            }
            Write(_) | Set => {
                self.require(Self::Output, pos)?;
                Ok(Self::Unit)
            }
            Duty => {
                self.require(Self::Pwm, pos)?;
                Ok(Self::Unit)
            }
            SpiByte | SpiTransfer => {
                self.require(Self::Spi, pos)?;
                Ok(if matches!(op, SpiByte) {
                    Self::Int
                } else {
                    Self::Unit
                })
            }
            UartRead | UartWrite => {
                self.require(Self::Uart, pos)?;
                Ok(if matches!(op, UartRead) {
                    Self::Int
                } else {
                    Self::Unit
                })
            }
            WriteBytes => match self {
                Self::Spi | Self::Uart | Self::Any => Ok(Self::Unit),
                _ => Err(pos.error("write requires an I2C, SPI or UART handle")),
            },
            I2cRead | I2cWrite | I2cReadInto(_) | I2cWriteFrom | I2cProbe => {
                self.require(Self::I2c, pos)?;
                Ok(match op {
                    I2cRead => Self::Int,
                    I2cProbe => Self::Bool,
                    _ => Self::Unit,
                })
            }
            _ => Err(pos.error("unknown method")),
        }
    }
}
