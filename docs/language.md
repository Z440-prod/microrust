# The microRust language

A submission is a line, a multiline block or one uploaded UTF-8 file. The compiler checks the whole submission before executing it. Type and hardware checks happen as instructions run. An error reports the line and column and returns control to the prompt. Any work already done, including output changes, stands.

## A small program

```rust
fn triangular(n) {
    let mut total = 0;
    for i in 1..n+1 {
        total += i;
    }
    total
}

let limit = 10;
let answer = triangular(limit);
assert!(answer == 55);
print(answer);
```

Use `;` between statements. A bare final expression at the top level displays its value. Inside a function it returns the value. A function without a result returns `()`. Use `return expression;` for an early return. A function needs to be defined before a call and can call itself.

## Values and operators

- `let count = 3;` creates an immutable binding. `let mut count = 0;` allows `=`, `+=`, `-=`, `*=`, `/=` and `%=`. A later `let` can shadow an earlier binding. Functions refer to the bindings visible when compiled.
- Braces scope locals. Function arguments are immutable unless declared `mut`. Names use ASCII letters, digits and underscores and cannot begin with a digit. Use `//` for a comment.
- Signed 32-bit integers accept decimal, `0xff`, `0b1010` and underscores. Arithmetic overflow and division by zero raise errors. Division truncates toward zero. Shift counts run from 0 to 31. Left shifts discard high bits and right shifts extend the sign.
- Conditions require `true` or `false`. `&&` and `||` short-circuit. `!` inverts a boolean or the bits of an integer. Text uses double quotes, UTF-8, and the escapes `\n`, `\r`, `\t`, `\"` and `\\`. Equality between strings compares their contents.
- Precedence from tightest to loosest is calls and methods, unary `- !`, `* / %`, `+ -`, `<< >>`, `&`, `^`, `|`, comparisons, `&&`, `||`. Parentheses override it.

```rust
let mut n = 0;
while n < 8 {
    n += 1;
    if n % 2 == 0 { continue; }
    if n > 5 { break; }
    print(n);
}
```

`if`, `else if` and `else` select statement blocks. `loop` repeats indefinitely. `for i in start..end` evaluates both bounds once, includes `start` and excludes `end`. Empty and descending ranges have zero iterations. `break` and `continue` target the innermost loop.

## Hardware and built-ins

| Call | Effect or result |
| --- | --- |
| `print(x)` or `println!(x)` | Write one value followed by a newline |
| `assert(condition)` | Stop with a source location if the condition fails |
| `abs(n)`, `min(a,b)`, `max(a,b)` | Checked integer helpers |
| `sleep(ms)` | Wait for a nonnegative number of milliseconds with cancellation enabled |
| `micros()`, `millis()` | Low 32 bits of the elapsed counter, interpreted as signed. A subtraction across the signed boundary can overflow. |
| `Pin::led()` | Onboard LED handle selected by the firmware build |
| `Pin::out(n)` | Configure GP0–22 as a digital output, initially low |
| `Pin::input(n)` | Configure a digital input with no internal pull |
| `Pin::pull_up(n)`, `Pin::pull_down(n)` | Configure input with the corresponding pull resistor |
| `pin.read()` | Input level or logical output state. The LED reports the last commanded state. |
| `pin.on()`, `pin.off()`, `pin.toggle()`, `pin.set(bool)` | Change a digital output |
| `Adc::new(n).read()` | Read GP26, GP27 or GP28 as a raw 12-bit sample |
| `Adc::temp().read()` | Raw 12-bit sample from the chip’s temperature sensor |

Use GPIO numbers from the board pinout. Changing a pin’s mode can invalidate earlier handles. An immutable handle still controls its output. The [temperature example](../examples/temperature.mr) uses a nominal conversion to tenths of a degree Celsius. Supply voltage and sensor calibration affect accuracy.

## Runtime boundaries

The compiler emits instructions directly into fixed-capacity arrays. Names resolve to slots during compilation. The VM suspends at I/O and after at most 512 instructions so the USB task can service cancellation. Long driver operations and host scheduling can affect response time.

| Resource | Limit |
| --- | ---: |
| Source bytes per submission, including whitespace | 3,840 |
| Instructions, including retained definitions | 2,048 |
| Decoded text pool, bytes | 4,096 |
| Global bindings | 64 |
| Local slots per lexical context, including loop state | 64 |
| Functions | 32 |
| Pending calls | 32 |
| Shared value stack, including locals | 256 |
| Nested blocks and expression parsing levels | 24 |
| Bytes in a binding or function name | 32 |

Function-defining submissions keep their code. Retained definitions, shadowed globals and referenced text consume session space. Temporary code and unused trailing string data are released between submissions. Use `:reset` to reclaim the entire session. A reset releases configured external digital outputs to inputs. Use `Pin::led().off();` explicitly when you need the LED off.

## Examples

[Hello and squares](../examples/hello.mr) finishes on its own. [Blink](../examples/blink.mr) runs until Ctrl-C. [Button](../examples/button.mr) expects a switch between GP15 and ground. Follow the [board pinout and electrical specifications](https://www.raspberrypi.com/documentation/microcontrollers/pico-series.html) before connecting external hardware.
