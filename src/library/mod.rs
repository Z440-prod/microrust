//! Native routines shared by the desktop and the firmware. Names are resolved once at compile time.
use super::{Action, Error, Kind, Value, Vm};
use Value::{Bool, Float, Int, Unit};
mod codec;
mod json;
#[macro_use]
mod sdk;
mod text;

type Result<T> = core::result::Result<T, &'static str>;

pub(crate) struct Signature {
    module: &'static str,
    name: &'static str,
    pub args: &'static [Kind],
    pub result: Kind,
    op: Native,
    #[cfg(feature = "host")]
    display: &'static str,
}

macro_rules! kind {
    (i32) => {
        Kind::Int
    };
    (f32) => {
        Kind::Float
    };
    (bool) => {
        Kind::Bool
    };
    (str) => {
        Kind::Text
    };
    (Array) => {
        Kind::Array
    };
    (ArrayMut) => {
        Kind::Array
    };
    (unit) => {
        Kind::Unit
    };
}

macro_rules! signature {
    ($op:ident, $module:ident, $name:ident, ($($arg:ident),*), $ret:ident) => {
        Signature {
            module: stringify!($module), name: stringify!($name),
            args: &[$(kind!($arg)),*], result: kind!($ret), op: Native::$op,
            #[cfg(feature = "host")]
            display: concat!(stringify!(($($arg),*)), " -> ", stringify!($ret)),
        }
    };
}

macro_rules! catalog {
    (
        $($op:ident = $module:ident :: $name:ident ($($arg:ident),*) -> $ret:ident;)*
        @ports
        $($port:ident = $ns:ident :: $func:ident ($($id:ident: $ty:ident),*) -> $out:ident => $binding:path;)+
    ) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        pub(crate) enum Native { $($op,)* $($port),* }

        static FUNCTIONS: &[Signature] = &[
            $(signature!($op, $module, $name, ($($arg),*), $ret),)*
            $(signature!($port, $ns, $func, ($($ty),*), $out)),*
        ];

        // Keep the main dispatch exhaustive when a core opcode is added.
        macro_rules! ports {
            () => { $(Native::$port)|* };
            ($vm:ident, $call:ident, $args:ident) => {
                match $call {
                    $(Native::$port => invoke!($vm, $args, $binding, ($($id:$ty),*) -> $out),)*
                    _ => unreachable!(),
                }
            }
        }
    };
}

catalog! {
    Pi = math::pi() -> f32;
    Tau = math::tau() -> f32;
    E = math::e() -> f32;
    Sin = math::sin(f32) -> f32;
    Cos = math::cos(f32) -> f32;
    Tan = math::tan(f32) -> f32;
    Asin = math::asin(f32) -> f32;
    Acos = math::acos(f32) -> f32;
    Atan = math::atan(f32) -> f32;
    Atan2 = math::atan2(f32, f32) -> f32;
    Sinh = math::sinh(f32) -> f32;
    Cosh = math::cosh(f32) -> f32;
    Tanh = math::tanh(f32) -> f32;
    Degrees = math::degrees(f32) -> f32;
    Radians = math::radians(f32) -> f32;
    Sqrt = math::sqrt(f32) -> f32;
    Cbrt = math::cbrt(f32) -> f32;
    Hypot = math::hypot(f32, f32) -> f32;
    Pow = math::pow(f32, f32) -> f32;
    Exp = math::exp(f32) -> f32;
    Expm1 = math::expm1(f32) -> f32;
    Log = math::log(f32) -> f32;
    Log2 = math::log2(f32) -> f32;
    Log10 = math::log10(f32) -> f32;
    Log1p = math::log1p(f32) -> f32;
    Fabs = math::fabs(f32) -> f32;
    CopySign = math::copysign(f32, f32) -> f32;
    Fmod = math::fmod(f32, f32) -> f32;
    Floor = math::floor(f32) -> f32;
    Ceil = math::ceil(f32) -> f32;
    Round = math::round(f32) -> f32;
    Trunc = math::trunc(f32) -> f32;
    TicksMs = time::ticks_ms() -> i32;
    TicksUs = time::ticks_us() -> i32;
    TicksDiff = time::ticks_diff(i32, i32) -> i32;
    TicksAdd = time::ticks_add(i32, i32) -> i32;
    SleepMs = time::sleep_ms(i32) -> unit;
    SleepUs = time::sleep_us(i32) -> unit;
    ClockHz = machine::freq() -> i32;
    WifiAvailable = wifi::available() -> bool;
    WifiConnected = wifi::connected() -> bool;
    WifiConnect = wifi::connect(str, str) -> unit;
    WifiDisconnect = wifi::disconnect() -> unit;
    WifiIp = wifi::ip(Array) -> unit;
    UdpSend = net::udp_send(Array, i32, Array) -> i32;
    UdpRequest = net::udp_request(Array, i32, Array, Array) -> i32;
    TcpRequest = net::tcp_request(Array, i32, Array, Array) -> i32;
    AdcUv = machine::adc_uv(i32, i32) -> i32;
    TempC = machine::temp_c(i32) -> f32;
    Seed = random::seed(i32) -> unit;
    Random = random::random() -> f32;
    RandRange = random::randrange(i32) -> i32;
    RandInt = random::randint(i32, i32) -> i32;
    Choice = random::choice(Array) -> i32;
    Shuffle = random::shuffle(Array) -> unit;
    Mean = statistics::mean(Array) -> f32;
    Median = statistics::median(Array) -> f32;
    PVariance = statistics::pvariance(Array) -> f32;
    PStdev = statistics::pstdev(Array) -> f32;
    Variance = statistics::variance(Array) -> f32;
    Stdev = statistics::stdev(Array) -> f32;
    Min = array::min(Array) -> i32;
    Max = array::max(Array) -> i32;
    Find = array::find(Array, i32) -> i32;
    Count = array::count(Array, i32) -> i32;
    Equals = array::equals(Array, Array) -> bool;
    Copy = array::copy(Array, Array) -> unit;
    Fill = array::fill(Array, i32) -> unit;
    Reverse = array::reverse(Array) -> unit;
    Rotate = array::rotate_left(Array, i32) -> unit;
    Sort = array::sort(Array) -> unit;
    Left = bisect::bisect_left(Array, i32) -> i32;
    Right = bisect::bisect_right(Array, i32) -> i32;
    Popcount = bits::count_ones(i32) -> i32;
    Leading = bits::leading_zeros(i32) -> i32;
    Trailing = bits::trailing_zeros(i32) -> i32;
    RotateL = bits::rotate_left(i32, i32) -> i32;
    RotateR = bits::rotate_right(i32, i32) -> i32;
    ReverseBits = bits::reverse(i32) -> i32;
    Swap = bits::swap_bytes(i32) -> i32;
    Lsr = bits::shr(i32, i32) -> i32;
    SignExtend = bits::signed(i32, i32) -> i32;
    Concat = text::concat(str, str) -> str;
    CharCount = text::chars(str) -> i32;
    ByteAt = text::byte_at(str, i32) -> i32;
    Slice = text::slice(str, i32, i32) -> str;
    Trim = text::trim(str) -> str;
    Lower = text::lower(str) -> str;
    Upper = text::upper(str) -> str;
    StartsWith = text::starts_with(str, str) -> bool;
    EndsWith = text::ends_with(str, str) -> bool;
    TextFind = text::find(str, str) -> i32;
    ParseInt = text::parse_int(str) -> i32;
    ParseFloat = text::parse_float(str) -> f32;
    FromInt = text::from_int(i32) -> str;
    FromFloat = text::from_float(f32) -> str;
    FromBool = text::from_bool(bool) -> str;
    Chr = text::chr(i32) -> str;
    Ord = text::ord(str) -> i32;
    Encode = text::encode(str, Array) -> i32;
    Decode = text::decode(Array, i32) -> str;
    Hex = binascii::hexlify(Array) -> str;
    Unhex = binascii::unhexlify(str, Array) -> i32;
    Crc16 = binascii::crc16(Array) -> i32;
    Crc32 = binascii::crc32(Array) -> i32;
    Base64Encode = base64::encode(Array) -> str;
    Base64Decode = base64::decode(str, Array) -> i32;
    CalcSize = struct::calcsize(str) -> i32;
    Pack = struct::pack_into(str, Array, i32, Array) -> i32;
    Unpack = struct::unpack_from(str, Array, i32, Array) -> i32;
    FloatBits = struct::float_bits(f32) -> i32;
    FromBits = struct::from_bits(i32) -> f32;
    IsObject = json::is_object(str) -> bool;
    JsonHas = json::has(str, str) -> bool;
    JsonInt = json::get_i32(str, str) -> i32;
    JsonFloat = json::get_f32(str, str) -> f32;
    JsonBool = json::get_bool(str, str) -> bool;
    JsonStr = json::get_str(str, str) -> str;
    JsonQuote = json::quote(str) -> str;
    AddInt = json::add_i32(str, str, i32) -> str;
    AddFloat = json::add_f32(str, str, f32) -> str;
    AddBool = json::add_bool(str, str, bool) -> str;
    AddStr = json::add_str(str, str, str) -> str;
    JsonArray = json::array(Array) -> str;
    JsonParse = json::parse_array(str, Array) -> i32;

    @ports
    Fir = signal::fir(samples: Array, taps: Array, divisor: i32) -> i32 => microrust_signal::fir;
    LowPass = signal::low_pass(samples: Array, out: ArrayMut, alpha: f32) -> unit => microrust_signal::low_pass;
    Peak = signal::peak(samples: Array, magnitude: bool) -> i32 => microrust_signal::peak;
    Crossed = signal::crossed(samples: Array, threshold: i32, direction: str) -> bool => microrust_signal::crossed;
}

impl Native {
    pub(crate) fn signature(self) -> &'static Signature {
        &FUNCTIONS[self as usize]
    }
}

pub(crate) fn lookup(module: &str, name: &str) -> Option<Native> {
    FUNCTIONS
        .iter()
        .find(|f| f.module == module && f.name == name)
        .map(|f| f.op)
}

pub(crate) fn has_module(name: &str) -> bool {
    FUNCTIONS.iter().any(|f| f.module == name)
}

#[cfg(feature = "host")]
pub fn signatures() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    FUNCTIONS.iter().map(|f| (f.module, f.name, f.display))
}

impl Value {
    fn int(self) -> Result<i32> {
        if let Int(n) = self {
            Ok(n)
        } else {
            Err("expected an integer")
        }
    }

    fn float(self) -> Result<f32> {
        if let Float(n) = self {
            Ok(n)
        } else {
            Err("expected an f32")
        }
    }
}

impl Vm {
    pub(super) fn call_library(
        &mut self,
        op: Native,
    ) -> core::result::Result<Option<Action>, Error> {
        let n = op.signature().args.len();
        let base = self
            .stack
            .len()
            .checked_sub(n)
            .ok_or_else(|| self.fail("missing arguments"))?;
        let mut args = [Unit; 6];
        args[..n].copy_from_slice(&self.stack[base..]);
        self.stack.truncate(base);
        let value = self.evaluate(op, args).map_err(|s| self.fail(s))?;
        match value {
            Output::Io(action) => Ok(Some(action)),
            Output::Ready(Float(v)) if !v.is_finite() => {
                Err(self.fail("math domain error or overflow"))
            }
            Output::Ready(v) => {
                self.push(v)?;
                Ok(None)
            }
        }
    }

    fn evaluate(&mut self, op: Native, args: [Value; 6]) -> Result<Output> {
        use crate::{Network, network};
        use Native::*;
        let [a, b, c, _, _, _] = args;
        Ok(Output::Ready(match op {
            ports!() => ports!(self, op, args),
            IsObject | JsonHas | JsonInt | JsonFloat | JsonBool | JsonStr | JsonQuote | AddInt
            | AddFloat | AddBool | AddStr | JsonArray | JsonParse => self.json(op, a, b, c)?,
            Hex | Unhex | Crc16 | Crc32 | Base64Encode | Base64Decode => self.codec(op, a, b)?,
            CalcSize | Pack | Unpack | FloatBits | FromBits => self.binary_format(op, args)?,
            Concat | CharCount | ByteAt | Slice | Trim | Lower | Upper | StartsWith | EndsWith
            | TextFind | ParseInt | ParseFloat | FromInt | FromFloat | FromBool | Chr | Ord
            | Encode | Decode => self.text_fn(op, a, b, c)?,
            Pi => Float(core::f32::consts::PI),
            Tau => Float(core::f32::consts::TAU),
            E => Float(core::f32::consts::E),
            Sin => Float(libm::sinf(a.float()?)),
            Cos => Float(libm::cosf(a.float()?)),
            Tan => Float(libm::tanf(a.float()?)),
            Asin => Float(libm::asinf(a.float()?)),
            Acos => Float(libm::acosf(a.float()?)),
            Atan => Float(libm::atanf(a.float()?)),
            Atan2 => Float(libm::atan2f(a.float()?, b.float()?)),
            Sinh => Float(libm::sinhf(a.float()?)),
            Cosh => Float(libm::coshf(a.float()?)),
            Tanh => Float(libm::tanhf(a.float()?)),
            Degrees => Float(a.float()?.to_degrees()),
            Radians => Float(a.float()?.to_radians()),
            Sqrt => Float(libm::sqrtf(a.float()?)),
            Cbrt => Float(libm::cbrtf(a.float()?)),
            Hypot => Float(libm::hypotf(a.float()?, b.float()?)),
            Pow => Float(libm::powf(a.float()?, b.float()?)),
            Exp => Float(libm::expf(a.float()?)),
            Expm1 => Float(libm::expm1f(a.float()?)),
            Log => Float(libm::logf(a.float()?)),
            Log2 => Float(libm::log2f(a.float()?)),
            Log10 => Float(libm::log10f(a.float()?)),
            Log1p => Float(libm::log1pf(a.float()?)),
            Fabs => Float(a.float()?.abs()),
            CopySign => Float(a.float()?.copysign(b.float()?)),
            Fmod => Float(libm::fmodf(a.float()?, b.float()?)),
            Floor => Float(libm::floorf(a.float()?)),
            Ceil => Float(libm::ceilf(a.float()?)),
            Round => Float(libm::roundf(a.float()?)),
            Trunc => Float(libm::truncf(a.float()?)),
            TicksMs => return Ok(Output::Io(Action::Millis)),
            TicksUs => return Ok(Output::Io(Action::Micros)),
            TicksDiff => Int(a.int()?.wrapping_sub(b.int()?)),
            TicksAdd => Int(a.int()?.wrapping_add(b.int()?)),
            SleepMs | SleepUs => {
                let t = u32::try_from(a.int()?).map_err(|_| "negative sleep duration")?;
                return Ok(Output::Io(if op == SleepUs {
                    Action::SleepUs(t)
                } else {
                    Action::Sleep(t)
                }));
            }
            ClockHz => return Ok(Output::Io(Action::ClockHz)),
            WifiAvailable | WifiConnected | WifiConnect | WifiDisconnect | WifiIp | UdpSend
            | UdpRequest | TcpRequest => {
                let action = match op {
                    WifiAvailable => Network::Available,
                    WifiConnected => Network::Connected,
                    WifiConnect => {
                        network::credentials(self.string(a)?, self.string(b)?)?;
                        Network::Connect(a, b)
                    }
                    WifiDisconnect => Network::Disconnect,
                    WifiIp => {
                        if self.check_buffer(a, true, false)?.len() != 4 {
                            return Err("IPv4 address needs four bytes");
                        }
                        Network::Ip(a)
                    }
                    _ => {
                        network::address(self, a)?;
                        let port = network::port(b.int()?)?;
                        self.check_buffer(c, false, true)?;
                        if op == UdpSend {
                            Network::UdpSend(a, port, c)
                        } else {
                            let out = args[3];
                            self.check_buffer(out, true, false)?;
                            if op == TcpRequest {
                                Network::TcpRequest(a, port, c, out)
                            } else {
                                Network::UdpRequest(a, port, c, out)
                            }
                        }
                    }
                };
                return Ok(Output::Io(Action::Network(action)));
            }
            AdcUv | TempC => {
                let raw = a.int()?;
                if !(0..=4095).contains(&raw) {
                    return Err("ADC sample must be 0..4095");
                }
                if op == TempC {
                    Float(27.0 - (raw as f32 * 3.3 / 4096.0 - 0.706) / 0.001721)
                } else {
                    let uv = b.int()?;
                    if uv <= 0 {
                        return Err("reference voltage must be positive microvolts");
                    }
                    Int(((i64::from(raw) * i64::from(uv)) / 4096) as i32)
                }
            }
            Seed => {
                self.rng = a.int()? as u32;
                Unit
            }
            Random => Float((self.random_word() >> 8) as f32 / 16_777_216.0),
            RandRange => Int(self.below(a.int()? as i64)? as i32),
            RandInt => {
                let lo = i64::from(a.int()?);
                let width = i64::from(b.int()?) - lo + 1;
                Int((lo + self.below(width)?) as i32)
            }
            Choice => {
                let r = self.array_range(a, false)?;
                let idx = self.below(r.len() as i64)? as usize;
                Int(self.data[r.start + idx])
            }
            Shuffle => {
                let r = self.array_range(a, true)?;
                for i in (1..r.len()).rev() {
                    let j = self.below(i as i64 + 1)? as usize;
                    self.data.swap(r.start + i, r.start + j);
                }
                Unit
            }
            Mean | Median | PVariance | PStdev | Variance | Stdev => {
                let r = self.array_range(a, false)?;
                Float(statistic(op, &self.data[r])?)
            }
            Min | Max | Find | Count | Left | Right | Equals => {
                let r = self.array_range(a, false)?;
                let values = &self.data[r];
                match op {
                    Min => Int(*values.iter().min().ok_or("empty array")?),
                    Max => Int(*values.iter().max().ok_or("empty array")?),
                    Equals => Bool(values == &self.data[self.array_range(b, false)?]),
                    _ => {
                        let key = b.int()?;
                        Int(match op {
                            Find => values
                                .iter()
                                .position(|v| *v == key)
                                .map_or(-1, |i| i as i32),
                            Count => values.iter().filter(|v| **v == key).count() as i32,
                            Left => values.partition_point(|x| *x < key) as i32,
                            _ => values.partition_point(|x| *x <= key) as i32,
                        })
                    }
                }
            }
            Fill | Copy | Sort | Reverse | Rotate => {
                let r = self.array_range(a, true)?;
                match op {
                    Copy => {
                        let src = self.array_range(b, false)?;
                        if src.len() != r.len() {
                            return Err("array lengths differ");
                        }
                        self.data.copy_within(src, r.start);
                    }
                    Fill => self.data[r].fill(b.int()?),
                    Sort => self.data[r].sort_unstable(),
                    Reverse => self.data[r].reverse(),
                    _ => {
                        let k = b.int()?.rem_euclid(r.len() as i32) as usize;
                        self.data[r].rotate_left(k);
                    }
                }
                Unit
            }
            Popcount => Int(a.int()?.count_ones() as i32),
            Leading => Int(a.int()?.leading_zeros() as i32),
            Trailing => Int(a.int()?.trailing_zeros() as i32),
            RotateL => Int(a.int()?.rotate_left(b.int()? as u32)),
            RotateR => Int(a.int()?.rotate_right(b.int()? as u32)),
            ReverseBits => Int(a.int()?.reverse_bits()),
            Swap => Int(a.int()?.swap_bytes()),
            Lsr => Int((a.int()? as u32)
                .checked_shr(b.int()? as u32)
                .ok_or("shift must be 0..31")? as i32),
            SignExtend => {
                let width = b.int()?;
                if !(1..=32).contains(&width) {
                    return Err("bit width must be 1..32");
                }
                let shift = 32 - width;
                Int(a.int()? << shift >> shift)
            }
        }))
    }

    // Full-period 32-bit LCG for reproducible simulations, never for secrets.
    fn random_word(&mut self) -> u32 {
        self.rng = self.rng.wrapping_mul(1664525).wrapping_add(1013904223);
        self.rng
    }

    fn below(&mut self, width: i64) -> Result<i64> {
        if width <= 0 {
            return Err("empty random range");
        }
        let limit = (1_i64 << 32) / width * width;
        loop {
            let r = i64::from(self.random_word());
            if r < limit {
                return Ok(r / (limit / width));
            }
        }
    }
}

enum Output {
    Ready(Value),
    Io(Action),
}

fn statistic(op: Native, values: &[i32]) -> Result<f32> {
    use Native::*;
    let n = values.len();
    if op == Median {
        let mut scratch = [0; crate::ARRAY_WORDS];
        let sorted = &mut scratch[..n];
        sorted.copy_from_slice(values);
        sorted.sort_unstable();
        return Ok((i64::from(sorted[(n - 1) / 2]) + i64::from(sorted[n / 2])) as f32 * 0.5);
    }
    let sum: i64 = values.iter().map(|&x| i64::from(x)).sum();
    if op == Mean {
        return Ok(sum as f32 / n as f32);
    }
    let sample = matches!(op, Variance | Stdev);
    if sample && n < 2 {
        return Err("sample variance needs at least two values");
    }
    // Center in integer space first to preserve small differences between large samples.
    let ss: f32 = values
        .iter()
        .map(|&v| {
            let d = (i64::from(v) * n as i64 - sum) as f32 / n as f32;
            d * d
        })
        .sum();
    let v = ss / (n - usize::from(sample)) as f32;
    Ok(if matches!(op, PStdev | Stdev) {
        libm::sqrtf(v)
    } else {
        v
    })
}
