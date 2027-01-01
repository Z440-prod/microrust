# Port a Rust library to microRust

Use a [source package](packages.md) for a library users can install without replacing firmware. Use a native port for an existing Rust crate or a routine that benefits from compiled code. The CLI and firmware share the same registrations. A new native port requires rebuilding both.

## Try the included signal processor

Run this in a file with `microrust run samples.mr` or `microrust send samples.mr`. The [signal crate](../ports/signal/src/lib.rs) has no dependencies, accepts ordinary Rust slices and knows nothing about the interpreter.

```microrust
let samples = [-8, 0, 4, 6];
let taps = [2, 1, 1, 0];
let mut out = [0; 4];
assert(signal::fir(samples, taps, 4) == 4);
signal::low_pass(samples, out, 0.5);
assert(out[0] == -8 && out[1] == -4 && out[2] == 0 && out[3] == 3);
assert(signal::peak(samples, true) == 0);
assert(signal::peak(samples, false) == 3);
assert(signal::crossed(samples, 0, "rising"));
```

Samples run from oldest to newest. `microrust libs signal` lists the installed signatures.

| Call | Behavior |
| --- | --- |
| `fir(samples, taps, divisor)` | One finite impulse response result. The first coefficient multiplies the newest sample. Supply one coefficient per sample and a positive divisor. The checked `i64` sum is divided once, truncating toward zero. Out-of-range results are errors. |
| `low_pass(samples, out, alpha)` | Equal-sized, separate buffers. Start at the first sample, then update `state += alpha * (sample - state)`. The state uses `f32` and each output truncates toward zero. Large integers may lose precision. Require `0 < alpha <= 1`. A gain of 1 copies exactly. |
| `peak(samples, magnitude)` | Index of the first largest sample. Pass `true` to compare absolute magnitudes, including the minimum signed integer. |
| `crossed(samples, threshold, direction)` | Whether any adjacent pair crosses in the specified direction, `"rising"` or `"falling"`. A sample at the threshold counts as high. |

## Add a native function

1. Put a small `#![no_std]` crate under `ports/`. Follow [the signal manifest](../ports/signal/Cargo.toml). A wrapper can call an existing crate, adapt its argument order and map its errors to static messages. Keep the public functions independent of VM internals.
2. Register the crate in [Cargo.toml](../Cargo.toml) under `[dependencies]`. For a crate named `vendor-scale` at `ports/scale`, use `vendor-scale = { path = "ports/scale" }`. Include the crate in the workspace members and default members to run its own tests in the normal test suite.
3. Add a line to the `@ports` section of [the catalog](../src/library/mod.rs). Use a unique Rust opcode identifier, a unique microRust name and a Rust function path. The catalog generates the compiler signature, CLI listing and VM adapter. The example below adds `vendor::scale`.

```rust
pub fn scale(raw: i32, gain: i32) -> Result<i32, &'static str> {
    raw.checked_mul(gain).ok_or("scale overflow")
}
```

```text
Scale = vendor::scale(raw: i32, gain: i32) -> i32 => vendor_scale::scale;
```

4. Run `cargo check` to update `Cargo.lock`. Review the dependency and license changes. Add success and failure cases to [the interpreter tests](../tests/native.rs) and a small board assertion such as `assert(vendor::scale(7, 6) == 42);` to [the board programs](../tests/board/). Build the [firmware](boards.md) for each board you distribute and test on the actual device.

```sh
cargo test --locked
cargo test --locked --no-default-features --lib --test native
cargo run --locked -- libs vendor
cargo build --locked --profile firmware -p microrust-pico --target thumbv6m-none-eabi --features pico
cargo build --locked --profile firmware -p microrust-pico --target thumbv8m.main-none-eabihf --features pico2w
```

## Binding contract

The [adapters](../src/library/sdk.rs) accept up to six arguments in any order. The shared catalog supports up to 256 functions. Return `Result<T, &'static str>`. An error can be handled with [`try` and `catch`](language.md#errors-and-recovery). An unhandled error stops the script at the call site.

| Catalog | Rust input | Rust success value |
| --- | --- | --- |
| `i32`, `f32`, `bool` | Same scalar type | Same type. Nonfinite float results fail. |
| `str` | Borrowed `&str` | `&'static str` or an owned buffer implementing `AsRef<str>`. Text enters the shared pool with the usual 1,024-byte result limit. |
| `Array` | `&[i32]` | Write to a caller-provided output buffer instead. |
| `ArrayMut` | `&mut [i32]` | Same as `Array`. This signature marker requires a writable array at runtime. |
| `unit` | Not accepted | `()` |

Buffers are borrowed directly for the duration of a call. Read-only calls can reuse the same array. If any parameter is writable, all array arguments must use disjoint storage. Bounds, read-only aliases and overlap are checked before entering the function. Validate all domain-specific constraints before writing. Errors do not undo previous writes.

Only compile trusted code into a release. Native functions execute synchronously with firmware privileges. Keep the work and stack space bounded, avoid allocation and panics, and return promptly so the VM can service USB and cancellation. This interface covers data processing. Use [microRust bus operations](buses.md) around the call for device I/O. Drivers needing new peripheral ownership, interrupts or asynchronous transfers require platform integration.
