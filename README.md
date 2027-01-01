# microRust

An interactive, Rust-style language for **Raspberry Pi Pico, Pico 2 and Pico 2 W**. Type a command over USB, run a `.mr` file from RAM or save a program that starts at power-on. The Pico compiles source into bytecode and runs it locally. The compiler, virtual machine, command-line tools and board application are written in Rust.

**[Download 0.4.0 prerelease](https://github.com/Z440-prod/microrust/releases/tag/v0.4.0)** · [Install on a Pico](docs/boards.md) · [Language](docs/language.md) · [Write a library](docs/packages.md) · [Port a Rust crate](docs/native.md) · [Standard library](docs/stdlib.md) · [Apache-2.0](LICENSE)

## One program for a desktop and a Pico

The [sensor monitor](examples/packages/) imports two versioned libraries, measures the chip’s sensor input and smooths the readings with a native Rust filter. When there is no ADC it uses a known test input and labels the result. It needs no external wiring.

```microrust
use probe;

let sensor = Adc::temp();
let sample = try {
    probe::measure(sensor, 3300)
} catch message {
    print("Using a simulated reading");
    probe::Sample::from_code(2048, 3300)
};
print(sample.millivolts);
```

This shorter example belongs beside [the full program](examples/packages/monitor.mr), where the CLI can find the `probe` package. The desktop prints `1650` mV. A Pico reads its internal ADC. You can [define your own types](docs/language.md#records-methods-and-enums), implement methods and match on enum variants.

## Try it on your computer

Extract the [Linux x86-64 archive](https://github.com/Z440-prod/microrust/releases/download/v0.4.0/microrust-0.4.0-linux-x86_64.tar.gz), open its folder in a terminal and run the following.

```sh
sha256sum -c SHA256SUMS
./microrust run examples/packages/monitor.mr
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

[Back up all flash and install the firmware for your model](docs/boards.md) before connecting. Use **0.4.0 on both ends**. Read the [startup upgrade notes](docs/storage.md) if you have saved a program. With one microRust board connected on Linux, the CLI finds the port automatically. Connecting interrupts a running script.

```sh
./microrust check examples/packages/monitor.mr
./microrust send examples/packages/monitor.mr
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

The [129 built-in functions in 16 namespaces](docs/stdlib.md) need no installation. Explore signatures with `./microrust libs math`. Use `./microrust libs sht31` to inspect a driver. The CLI includes **17 editable modules** offline.

| Task | Ready at the prompt | Source modules |
| --- | --- | --- |
| Measure and filter signals | `math`, `statistics`, `array`, `bisect`, `random`, `signal` | `ads1115`, `mcp3008`, `ina219`, `mpu6050` |
| Read sensors and keep time | `machine`, `time` | `bme280`, `tmp102`, `bh1750`, `sht31`, `max31855`, `ds3231` |
| Drive outputs and displays | `bits`, GPIO, PWM | `debounce`, `mcp23017`, `pca9685`, `ssd1306`, `max7219`, `apa102` |
| Process messages | `text`, `json`, `struct`, `binascii`, `base64` | `serial_line` |
| Exchange data on Pico 2 W | [`wifi`, `net`](docs/network.md) | IPv4 station, UDP and TCP |

```sh
./microrust init sensor
./microrust add sht31 sensor
```

Edit `sensor/main.mr` using the [SHT31 example](docs/drivers.md#sht31-temperature-and-humidity). Put `mod sht31;` before calling its functions. `./microrust check sensor/main.mr` checks the expanded program with file and line diagnostics. [Install your own local helpers](docs/packages.md), [connect I²C devices](docs/drivers.md) or [use SPI and UART modules](docs/serial-drivers.md).

The [BME280 and BMP280 project](examples/environment/) uses factory calibration, emits JSON and has a desktop simulation. Run `./microrust add bme280 sensor` to add its source.

## Write and distribute a library

```sh
./microrust init --lib gain
./microrust test gain
./microrust libs ./gain
./microrust init meter
./microrust add ./gain meter
./microrust test meter/vendor/gain
```

Put the following in `meter/main.mr`.

```microrust
use gain;
print(gain::scale(21));
```

Run `./microrust run meter/main.mr` to get `42`. Use `./microrust bundle meter/main.mr meter.mr` to export a checked, standalone source file. Send it to the board with `./microrust send meter.mr`.

- **Source packages** support public and private definitions, typed interfaces, pinned dependencies, tests and local installation. A customer can inspect and run the code without rebuilding firmware. See [the publishing guide](docs/packages.md).
- **Native ports** connect an existing `no_std` Rust library to the compiler, CLI and VM through one shared registration. They require a new CLI and firmware build. Follow the [porting tutorial](docs/native.md) and [signal crate](ports/signal/).

## Boards and limits

| Board | Onboard LED | Verification for 0.4.0 |
| --- | --- | --- |
| Pico | GP25 | Booted and tested the UF2 in an RP2040 emulator |
| Pico 2 | GP25 | Cross-built and matched the UF2 to the ELF |
| Pico 2 W | CYW43439 GPIO 0 | Flashed and read back. LED, ADC, storage, offline network checks, 17 module imports and the package tests passed |

[GPIO and ADC](docs/peripherals.md) cover GP0–22, GP26–28 and the die sensor. PWM uses GP0. [I²C, SPI and UART](docs/buses.md) have fixed pin assignments. The Pico 2 W uses separately licensed chip firmware for its LED and Wi-Fi. The station only attempts a connection when your program asks. Live network association remains untested.

microRust has its own syntax and runtime. It cannot run Python files, MicroPython packages or arbitrary Rust crates. The current release has no Bluetooth scripting, general filesystem, TLS or script task scheduler. An expanded program fits in **16,128 source bytes**. The interpreter uses fixed storage, checked arithmetic and bounds checks. Scripts can affect real pins. Run only trusted source.

## Evidence and development

The Pico 2 W generated and filtered 1,000 simulated samples in **23.20 ms** at the median, down from 27.87 ms with microRust 0.3.0 on the same board. The new firmware reserves **105,624 bytes** of static RAM, up from 58,292.

On three Linux desktop workloads, MicroPython took **1.30–2.31×** as long at the median. microRust used **230 KiB more private memory** at the median. These desktop measurements cannot establish an on-board advantage over MicroPython. See [measurements and raw data](benchmarks/README.md) and the [verification record](docs/verification.md).

- [Moving a MicroPython project to microRust](docs/porting.md) covers packet layouts, ADC and PWM scaling, and an SHT31 with a humidity display.
- [How MicroPython works on the Pico family](docs/micropython.md) follows source through compilation, memory management, USB and hardware.
- The [compiler](src/compiler.rs), [instruction format](src/code.rs), [standard library](src/library/mod.rs) and [VM](src/vm.rs) share a `no_std` crate that forbids unsafe code. See the [USB console](firmware/src/console.rs) and [two-slot startup store](src/storage.rs).
- [Contribute a driver or native function](CONTRIBUTING.md). The original microRust code is [Apache-2.0 licensed](LICENSE). [Third-party components](THIRD_PARTY.md) retain their own terms.
