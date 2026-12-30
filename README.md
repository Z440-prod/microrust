# microRust

Write a Rust-style program for a Raspberry Pi Pico, try it on your computer, then send it over USB. The board compiles the source to bytecode and runs it locally. You can change a function at the live prompt or save a complete program to start at power-on.

```rust
const COUNT: i32 = 4;
let mut samples = [0; COUNT];
let sensor = Adc::temp();

fn average(values: Array) -> i32 {
    values.sum() / values.len()
}

for i in 0..COUNT {
    samples[i] = sensor.read();
    sleep(20);
}
print(average(samples));
```

This example prints the average of four raw readings from the chip’s temperature sensor. It needs no external wiring.

**[Download microRust 0.2.0](https://github.com/Z440-prod/microrust/releases/tag/v0.2.0)** · [Install and back up a board](docs/boards.md) · [Learn the language](docs/language.md) · [See the hardware tests](docs/verification.md)

microRust is an experimental language with its own `.mr` files. The compiler, virtual machine, CLI and board application are written in Rust. Scripts use checked arithmetic, optional types, fixed arrays and a small set of hardware operations. They cannot import Rust crates or execute Python source.

## Try it in a minute

On Linux x86-64, extract the CLI archive, open a terminal in its folder and run these commands.

```sh
sha256sum -c SHA256SUMS
./microrust run examples/monitor/demo.mr
./microrust
```

The first program feeds 1,000 simulated samples into a 16-sample rolling average. It should print **2248**. At the `mr>` prompt, try the following lines.

```text
mr> fn half(n: i32) -> f32 { f32(n) / 2.0 }
mr> half(5)
2.5
mr> let mut values = [10, 20, 30];
mr> values[1] += 5;
mr> values.sum()
65
```

Try `values[3]` to see a bounds error. The earlier definitions still work. Enter `:mem` to see how much session storage you have used, `:reset` to start over or `:quit` to exit.

To build from source, install [Rust](https://rustup.rs/) and run the following commands. Use `target/release/microrust` in place of `./microrust` from the repository root.

```sh
git clone https://github.com/Z440-prod/microrust.git
cd microrust
cargo build --locked --release
target/release/microrust run examples/monitor/demo.mr
```

## Run the same filter on a Pico

[Back up the full flash and install the firmware](docs/boards.md) for your exact board. With a single microRust board connected on Linux, the CLI finds the port automatically. Connecting interrupts a running script.

```sh
./microrust check examples/monitor/main.mr
./microrust send examples/monitor/main.mr
./microrust repl
```

The [board program](examples/monitor/main.mr) uses the [same filter](examples/monitor/filter.mr) with 64 real ADC readings. It prints four estimates of chip temperature in °C, switches the onboard LED at 30 °C and leaves it off at the end. Use `:info` to identify the board, **Ctrl-C** to stop a loop and `:quit` to close the client. To choose a port explicitly, use `./microrust repl /dev/ttyACM0`.

## Start a project

```sh
./microrust init lights
./microrust run lights/main.mr
./microrust send lights/main.mr
```

Edit `lights/blink.mr` to change the pattern. The CLI combines the files and reports errors at the original file, line and column. The desktop simulates the LED and digital outputs. Real ADC and I²C measurements require hardware.

`send` runs from RAM. Use `./microrust save lights/main.mr` to replace the startup program. At the board prompt, `:show` displays it, `:run` starts it and `:unsave` disables it. Run only trusted scripts. Output levels can persist after a script stops.

## Boards and limits

| Board | Onboard LED | Verification for 0.2.0 |
| --- | --- | --- |
| Pico | GP25 | Booted the UF2 in an RP2040 emulator |
| Pico 2 | GP25 | Cross-built and compared the UF2 with the ELF |
| Pico 2 W | CYW43439 GPIO 0 | Flashed, verified and tested on hardware over USB |

[Hardware support](docs/peripherals.md) covers digital GP0–22, ADC on GP26–28, die temperature, GP0 PWM and I²C register access on GP4/GP5. The Pico 2 W uses separately licensed chip firmware for its LED. This release has no Wi-Fi or Bluetooth scripting, general filesystem or package manager. Each expanded program must fit in **3,840 source bytes**. The VM uses fixed storage and has no garbage collector.

## Measurements and internals

On the tested Pico 2 W, the VM occupies **29,628 bytes**. The firmware’s static RAM span fell from 67,316 to 58,132 bytes since 0.1.0, while the flash span grew. In three desktop workloads, MicroPython took 1.30–2.60 times as long at the median. Private and total resident memory gave different results. See the [benchmark code, raw data and limitations](benchmarks/README.md). No MicroPython comparison was run on the board.

- [Desktop and USB guide](docs/cli.md) covers projects, imports, diagnostics and port selection.
- [Language reference](docs/language.md) covers types, expressions, functions, arrays and limits.
- [MicroPython study](docs/micropython.md) follows a command through the compiler, VM and Pico drivers.
- [Verification record](docs/verification.md) explains how to rerun the tests.
- [Third-party notices](THIRD_PARTY.md) identify boot code, driver examples and chip firmware. The original microRust code is licensed under [Apache-2.0](LICENSE).

The [compiler](src/compiler.rs) and [VM](src/vm.rs) share a `no_std` library that forbids unsafe code. See the [instruction format](src/code.rs), [USB console](firmware/src/console.rs) and [two-slot startup store](src/storage.rs). Run `cargo test --locked` to exercise the host suite.
