# The microRust language

A submission is a line, a multiline block or one expanded UTF-8 project. The compiler checks the whole submission before any instructions run. At the prompt, definitions stay available between submissions.

## Your first function

```rust
fn triangular(n: i32) -> i32 {
    let mut total = 0;
    for i in 1..n+1 {
        total += i;
    }
    total
}

let answer = triangular(10);
assert(answer == 55);
print(answer);
```

Use `;` between statements. A bare final expression at the top level displays its value. Inside a function it returns the value. A function without a result returns `()`. Use `return expression;` for an early return. Define a function before calling it. It can call itself.

Type annotations are optional. `fn twice(x) { x * 2 }` accepts an argument whose type is checked when needed. `fn twice(x: i32) -> i32 { x * 2 }` lets the compiler reject `twice(false)` before it changes anything. A return annotation also checks the result if a branch reaches the end without returning a value.

## Bindings and types

- `let count = 3;` creates an immutable binding. `let mut count: i32 = 0;` allows `=`, `+=`, `-=`, `*=`, `/=`, `%=` and the bitwise updates `&=`, `|=`, `^=`, `<<=` and `>>=`. A later `let` can shadow an earlier binding. Functions keep the bindings visible when compiled.
- Braces scope locals. Function arguments are immutable unless declared `mut`. Names use ASCII letters, digits and underscores and cannot begin with a digit. Use `//` for a comment.
- Use `const WINDOW: i32 = 1 << 4;` at top level or in a module. Integer constants support checked arithmetic, bit operations and earlier constants. You can also name single `bool`, `str` and `f32` literals. Calls and floating-point calculations belong in executable code.
- Annotations accept `i32`, `f32`, `bool`, `str`, `Array` user-defined types and the hardware types `Input`, `Output`, `Adc`, `Pwm`, `I2c`, `Spi` and `Uart`. The compiler infers known types from initializers. An unannotated function can return different kinds of value. Checks that depend on the result run when the value becomes available.

### Numbers and text

Signed 32-bit integers accept decimal, `0xff`, `0b1010` and underscores. Arithmetic overflow and division by zero raise errors. Integer division truncates toward zero. Shift counts run from 0 to 31. Left shifts discard high bits and right shifts extend the sign.

A decimal point or exponent denotes a single-precision float, as in `-1.25`, `1e3` or `3.25e-2`. For arithmetic and ordering, use numbers of the same type. `f32(n)` converts an integer, with rounding for large values. `i32(x)` truncates toward zero and checks the range. Nonfinite results and division by zero raise errors. Remainder and bitwise operations require integers.

Conditions require `true` or `false`. `&&` and `||` short-circuit. `!` inverts a boolean or the bits of an integer. Text uses double quotes, UTF-8 and the escapes `\n`, `\r`, `\t`, `\"` and `\\`. Equality between strings compares their contents. `"café".len()` returns 5 UTF-8 bytes.

Precedence from tightest to loosest is calls, indexing and methods, unary `- !`, `* / %`, `+ -`, `<< >>`, `&`, `^`, `|`, comparisons, `&&` and `||`. Parentheses override it.

### Fixed arrays

```rust
const N = 4;
let mut samples = [0; N];
let weights = [1, 2, 4, 8];

for i in 0..samples.len() {
    samples[i] += weights[i] * 2;
}
assert(samples.sum() == 30);
print(f32(samples.sum()) / f32(samples.len()));
```

Array expressions work in functions, blocks and top-level bindings. `[value; count]` evaluates the value once and requires a positive integer constant expression for the length. A list such as `[n, n+1, 2*n]` can hold 1–255 integers. All live arrays share space for 1,024 integers. Indexes start at zero and are checked at each access. `.sum()` checks for integer overflow.

Arrays pass by handle. `let view = samples;` creates a read-only view of the same storage. A change through `samples` is visible through `view`. Copying that view into a `mut` binding cannot restore write permission. Array equality compares handles, including their access flag. Use `array::equals(a, b)` to compare contents and `array::copy(dst, src)` to copy values between equal-length arrays.

A slice such as `samples[1..3]` shares the two entries at indices 1 and 2. Omit a bound for the start or end of the array. Empty, reversed and out-of-bounds slices fail. A `mut` binding to a writable slice lets you update its source. Use `for value in samples[1..] { print(value); }` to iterate over the values.

## Records, methods and enums

A `struct` groups typed fields. Each field must be initialized exactly once. Use a short field name when the local binding has that name. An `enum` declares distinct named alternatives without payloads. Types are identified by their declaration, so two modules can both define a `Reading`.

```microrust
enum Level { Low, Normal, High }
struct Gauge { limit: i32, latest: i32 }
impl Gauge {
    fn new(limit: i32) -> Self { Self { limit, latest: 0 } }
    fn update(mut self, raw: i32) -> Level {
        self.latest = raw;
        if raw < 0 { Level::Low }
        else if raw > self.limit { Level::High }
        else { Level::Normal }
    }
}

let mut meter = Gauge::new(100);
let label = match meter.update(112) {
    Level::Low => "below zero",
    Level::Normal => "in range",
    Level::High => "over limit",
};
assert(meter.latest == 112);
print(label);
```

An associated function has no receiver. A method takes `self` to read or `mut self` to update its receiver. Record assignments share storage. Read-only access propagates through nested records and arrays. There is no Rust borrow checker. Copy values explicitly when you need independent data. See the [thermometer example](../tests/board/records.mr) for a public constructor, private state and a read-only accessor.

## Branches and loops

```rust
let mut n = 0;
while n < 8 {
    n += 1;
    if n % 2 == 0 { continue; }
    if n > 5 { break; }
    print(n);
}
```

A block can end in an expression. In `let gain = if enabled { 2 } else { 1 };` both branches yield an integer. A trailing semicolon discards a value. The unit value is `()`. Use `if` without `else` for conditional statements.

`match` evaluates its input once and returns a value from the first matching arm. Cover every enum variant or both booleans, or finish with a wildcard `_`. Integer and string matches need the wildcard. The compiler rejects duplicate enum and boolean alternatives, arms after `_` and incompatible known result types. Integer and string alternatives are tried in order.

`loop` repeats indefinitely. `for i in start..end` evaluates both bounds once, includes `start` and excludes `end`. Write `1..=5` to include 5. Empty and descending ranges have zero iterations. `break` and `continue` target the innermost loop.

## Built-ins

| Call | Effect or result |
| --- | --- |
| `print(x)` or `println!(x)` | Write one value followed by a newline |
| `assert(condition)` | Stop with a source location if the condition fails |
| `abs(n)`, `min(a,b)`, `max(a,b)` | Checked integer helpers |
| `clamp(n, low, high)` | Restrict an integer to the inclusive interval, rejecting reversed limits |
| `sleep(ms)` | Wait for a nonnegative number of milliseconds with cancellation enabled |
| `micros()`, `millis()` | Low 32 bits of the elapsed counter, interpreted as signed |
| `ticks_diff(now, then)` | Signed wrapping difference for readings from the same clock |

Use `ticks_diff(millis(), start)` for an elapsed interval shorter than 2³¹ ticks. A plain subtraction across the signed boundary can overflow. See [pins, ADC and PWM](peripherals.md) and [I²C, SPI and UART](buses.md) for the hardware calls.

## Standard library and modules

Write `math::sqrt(9.0)` or `text::concat("GP", text::from_int(17))` at the prompt. The compiler checks the number and known types of arguments. Use `microrust libs` in your shell to see the catalog and `microrust libs math` to see signatures. The [standard library](stdlib.md) is available on both the Pico and desktop. `machine::freq()` needs a Pico. [Networking](network.md) requires a Pico 2 W.

Write `mod sensor { pub fn read() -> i32 { 42 } }` and call `sensor::read()`. Items inside a module are private unless marked `pub`. In a project, `use sensor;` loads a sibling file or a vendored package inside its own namespace. The older `mod name;` form includes source in the surrounding scope. See [offline modules and drivers](packages.md) for installation and naming.

## Errors and recovery

`microrust check FILE` compiles without performing I/O. It rejects errors such as writing to `Pin::input(3)`, an invalid literal pin number, mixed integer and float arithmetic, or a call with a known wrong argument type. Dynamic pin choices, arithmetic faults, sensor failures and many index checks still require execution.

A `try` expression can recover from a runtime error, including an error from a called function or device. The `catch` binding is the error message as a string. Both branches must agree on their result type when known.

```microrust
fn reading(raw: str) -> i32 {
    try { text::parse_int(raw) } catch message {
        assert(message.len() > 0);
        -1
    }
}
assert(reading("bad") == -1);
print(reading("42"));
```

A compile failure runs no part of the submission. An uncaught runtime error or Ctrl-C stops the current program. Ctrl-C always bypasses handlers. Recovery does not undo I/O. Earlier output changes, assignments and completed bindings can persist. An unfinished initializer does not replace the previous binding. Functions defined by a failed submission are discarded. Enter `:mem` to inspect retained session resources, `:reset` to clear the session or `:quit` to close the CLI.

## Runtime boundaries

The compiler emits instructions into fixed-capacity arrays. Names resolve to slots during compilation. Each instruction occupies four bytes plus a four-byte line and column record. A separate pool stores wide literals. The VM yields at I/O and after at most 512 instructions so the USB task can service cancellation. Long driver operations and host scheduling can affect response time.

| Resource | Limit |
| --- | ---: |
| Expanded UTF-8 source per submission including whitespace | 16,128 bytes |
| Instructions including retained definitions | 4,096 |
| Wide literals including large integers, floats and text references | 768 |
| Shared UTF-8 pool including literals | 4,096 bytes |
| Newly constructed text per result | 1,024 bytes |
| Array storage | 1,024 integers |
| Global bindings including constants | 96 |
| Local slots per lexical context including loop state | 64 |
| Functions including methods | 96 |
| Modules | 32 |
| Structs and enums combined | 32 |
| Fields or variants per type | 1–32 |
| Field and variant declarations combined | 128 |
| Live record field values | 256 |
| Active error handlers | 16 |
| Shared identifier storage | 4,096 bytes |
| Parameter descriptors across functions | 512 |
| Pending calls | 32 |
| Shared value stack including locals | 256 |
| Combined block and expression nesting levels | 24 |
| Binding or function name | 32 bytes |

When space runs low, the VM reclaims unused array elements, record fields and computed strings. Live text in bindings and on the value stack survives compaction. Literal offsets stay fixed, so a retained literal can pin earlier storage. Compaction takes time and can affect timing-sensitive loops. Use fixed arrays to process raw bytes.

Submissions defining functions keep their compiled code. Retained definitions, shadowed globals and referenced text consume session space. Temporary code and unused trailing data are released between submissions. Projects use `mod name;` in a file to combine helpers before compilation. See [working with multiple files](cli.md#reuse-a-helper) and the [rolling average project](../examples/monitor/).
