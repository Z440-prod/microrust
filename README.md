# microRust

An interactive, Rust-style language for **Raspberry Pi Pico, Pico 2 and Pico 2 W**. Type a command over USB, run a `.mr` file from RAM or save a program that starts at power-on. The Pico compiles source into bytecode and runs it locally. The compiler, virtual machine, command-line tools and board application are written in Rust.

**[Download 0.3.0 prerelease](https://github.com/Z440-prod/microrust/releases/tag/v0.3.0)** · [Install on a Pico](docs/boards.md) · [Language](docs/language.md) · [Standard library](docs/stdlib.md) · [Device drivers](docs/packages.md) · [Apache-2.0](LICENSE)

## Try it on your computer

Extract the [Linux x86-64 archive](https://github.com/Z440-prod/microrust/releases/download/v0.3.0/microrust-0.3.0-linux-x86_64.tar.gz), open its folder in a terminal and run the following.

```sh
sha256sum -c SHA256SUMS
./microrust run examples/telemetry.mr
./microrust libs
./microrust
```

The [telemetry demo](examples/telemetry.mr) packs four simulated measurements, encodes the packet, prints the message and checks that every sample decodes correctly.

```json
{"mean":2048,"packet":"0Af4BwgIMAg=","crc16":19786}
```

At the `mr>` prompt, try a typed function, change a sample and compute the median.

```text
mr> fn twice(n: i32) -> i32 { n * 2 }
mr> let mut samples = [12, 10, 25];
mr> samples[0] = twice(9);
mr> statistics::median(samples)
18
mr> samples[3]
```

The final line reports an out-of-bounds index. Your function and samples remain available. Try `samples.sum()`, `:mem` for session usage, `:reset` to clear it and `:quit` to exit.

To build from source, install [Rust](https://rustup.rs/) and run these commands. Use `target/release/microrust` in place of `./microrust` from the repository root.

```sh
git clone https://github.com/Z440-prod/microrust.git
cd microrust
cargo build --locked --release
target/release/microrust run examples/telemetry.mr
```

## Run on a Pico

[Back up all flash and install the firmware for your model](docs/boards.md) before connecting. For the new libraries, use **0.3.0 on both ends**. With one microRust board connected on Linux, the CLI finds the port automatically. Connecting interrupts a running script.

```sh
./microrust check examples/report.mr
./microrust send examples/report.mr
./microrust repl
```

The [report](examples/report.mr) reads the chip’s temperature sensor eight times and prints the clock speed, median ADC sample and nominal die temperature as JSON. It needs no external wiring. At the board prompt try `:info`, then enter this program.

```rust
let led = Pin::led();
for i in 0..3 {
    led.on();
    time::sleep_ms(150);
    led.off();
    time::sleep_ms(150);
}
```

Use **Ctrl-C** to stop a program. Digital outputs may retain their last state. `send` runs from RAM. Use `./microrust save examples/report.mr` only to replace the saved startup program. `:show` displays it, `:run` starts it and `:unsave` disables startup. See [USB commands, projects and diagnostics](docs/cli.md).

## Libraries

The [117 built-in functions](docs/stdlib.md) need no installation. Explore signatures with `./microrust libs math`. Use `./microrust libs sht31` to inspect a driver. The CLI includes **16 editable modules** offline.

| Task | Ready at the prompt | Source modules |
| --- | --- | --- |
| Measure and filter signals | `math`, `statistics`, `array`, `bisect`, `random` | `ads1115`, `mcp3008`, `ina219`, `mpu6050` |
| Read sensors and keep time | `machine`, `time` | `tmp102`, `bh1750`, `sht31`, `max31855`, `ds3231` |
| Drive outputs and displays | `bits`, GPIO, PWM | `debounce`, `mcp23017`, `pca9685`, `ssd1306`, `max7219`, `apa102` |
| Process messages | `text`, `json`, `struct`, `binascii`, `base64` | `serial_line` |

```sh
./microrust init sensor
./microrust add sht31 sensor
```

Edit `sensor/main.mr` using the [SHT31 example](docs/drivers.md#sht31-temperature-and-humidity). Put `mod sht31;` before calling its functions. `./microrust check sensor/main.mr` checks the expanded program with file and line diagnostics. [Install your own local helpers](docs/packages.md), [connect I²C devices](docs/drivers.md) or [use SPI and UART modules](docs/serial-drivers.md).

The source checkout includes an additional [BME280 and BMP280 project](examples/environment/) for 0.3.0. It uses factory calibration, emits JSON and has a desktop simulation. To copy it into a project, use `microrust add examples/environment/bme280.mr DIR` from the repository root.

## Boards and limits

| Board | Onboard LED | Verification for 0.3.0 |
| --- | --- | --- |
| Pico | GP25 | Booted and tested the UF2 in an RP2040 emulator |
| Pico 2 | GP25 | Cross-built and matched the UF2 to the ELF |
| Pico 2 W | CYW43439 GPIO 0 | Flashed and verified over USB. All 117 built-ins and all 16 module imports passed on the physical board |

[GPIO and ADC](docs/peripherals.md) cover GP0–22, GP26–28 and the die sensor. PWM uses GP0. [I²C, SPI and UART](docs/buses.md) have fixed pin assignments. The Pico 2 W uses separately licensed chip firmware for its LED.

microRust has its own syntax and runtime. It cannot run Python files, MicroPython packages or arbitrary Rust crates. The current release has no Wi-Fi or Bluetooth scripting, general filesystem or task scheduler. An expanded program fits in **3,840 source bytes**. The interpreter uses fixed storage, checked arithmetic and bounds checks. Scripts can affect real pins. Run only trusted source.

## Evidence and development

On three Linux desktop workloads MicroPython took **1.22–2.43×** as long at the median. microRust used **68 KiB more private memory** at the median. The Pico 2 W firmware reserves 58,292 bytes of static RAM. A 150 MHz Pico 2 W took a median **27.873 ms** to generate and filter 1,000 simulated samples. Desktop figures cannot establish a speed or RAM advantage on the board. See [measurements and raw data](benchmarks/README.md) and [what ran on each target](docs/verification.md).

- [Moving a MicroPython project to microRust](docs/porting.md) covers packet layouts, ADC and PWM scaling, and an SHT31 with a humidity display.
- [How MicroPython works on the Pico family](docs/micropython.md) follows source through compilation, memory management, USB and hardware.
- The [compiler](src/compiler.rs), [instruction format](src/code.rs), [standard library](src/library/mod.rs) and [VM](src/vm.rs) share a `no_std` crate that forbids unsafe code. See the [USB console](firmware/src/console.rs) and [two-slot startup store](src/storage.rs).
- [Contribute a driver or native function](CONTRIBUTING.md). The original microRust code is [Apache-2.0 licensed](LICENSE). [Third-party components](THIRD_PARTY.md) retain their own terms.
