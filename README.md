# microRust

Write a script, send it over USB and change it while the Pico is plugged in. The board compiles the source to bytecode and runs it locally. A saved program can start without a computer.

```rust
let led = Pin::led();
loop {
    led.toggle();
    sleep(500);
}
```

microRust is an experimental **Rust-style scripting language**. The interpreter, desktop tool and board application are written in Rust. You get a live prompt, checked integer arithmetic, functions, loops and a small hardware API. Scripts use `.mr` files and a language of their own. They cannot import Rust crates or run Python source.

**[Download the 0.1.0 prerelease](https://github.com/Z440-prod/microrust/releases/tag/v0.1.0)** for the three UF2 images, Linux x86-64 CLI and checksums. Read the [backup instructions](docs/boards.md#protect-existing-flash) before flashing.

## Try it on your computer

On Linux x86-64, extract the CLI archive, open a terminal in its folder and run `./microrust run examples/hello.mr`. Use `./microrust` for the prompt.

To build from source, install [Rust](https://rustup.rs/), then run these commands.

```sh
git clone https://github.com/Z440-prod/microrust.git
cd microrust
cargo run --locked --release -- run examples/hello.mr
cargo run --locked --release
```

At the `mr>` prompt, try the following lines. Definitions stay available between commands.

```text
mr> fn square(n) { n * n }
mr> square(12)
144
mr> let led = Pin::led();
mr> led.toggle();
[sim] LED on
mr> led.read()
true
```

The desktop models digital pins and prints output changes to standard error. Analog measurements require hardware. Use `:reset` to clear the session or `:quit` to exit.

## Use a Pico

[Choose and install the firmware](docs/boards.md) for your exact board. Back up the entire flash before replacing an existing program. Once microRust is running, install the CLI with `cargo install --locked --path .` or use the executable in `target/release/`.

```sh
microrust check examples/hello.mr
microrust send /dev/ttyACM0 examples/hello.mr
microrust repl /dev/ttyACM0
```

Replace `/dev/ttyACM0` with the board’s USB serial port. Connecting interrupts a running program. Inside the prompt, `:info` identifies the board, `:help` lists commands and **Ctrl-C** stops a loop. Close the prompt with `:quit` before another command opens the port.

```sh
microrust save /dev/ttyACM0 examples/blink.mr
```

`send` runs from RAM. `save` replaces the startup program after a compile check and flash readback. Run `:show` to inspect it, `:run` to start it now or `:unsave` to disable it. Only run scripts you trust. Pin changes can persist after a script stops.

| Board | Onboard LED | Verification |
| --- | --- | --- |
| Pico | GP25 | UF2 built and booted in an RP2040 emulator |
| Pico 2 | GP25 | UF2 built and checked against the ELF |
| Pico 2 W | CYW43439 GPIO 0 | UF2 flashed and tested on hardware over USB |

This first version exposes digital GP0–22, ADC on GP26–28, the die temperature channel and the onboard LED. The Pico 2 W build uses vendor firmware to control the LED. Wi-Fi and Bluetooth scripting, floating point, collections and a general filesystem are outside this version.

## Project guide

- [Language and limits](docs/language.md) covers expressions, scope, errors, timers and I/O.
- [Board setup and recovery](docs/boards.md) includes builds, backups and the USB protocol.
- [MicroPython on the Pico family](docs/micropython.md) follows a command from the prompt to the hardware.
- [Measurements](benchmarks/README.md) includes desktop comparisons, raw timings and separate firmware sizes.
- [Verification](docs/verification.md) describes the tests and which ones ran on physical hardware.
- [Third-party components](THIRD_PARTY.md) identifies boot code, driver examples and chip firmware.

The compiler and VM share one `no_std` library. See [the compiler](src/compiler.rs), [the execution loop](src/vm.rs), [the USB console](firmware/src/console.rs) and [the two-slot startup store](src/storage.rs). Run `cargo test --locked` for the host tests.
