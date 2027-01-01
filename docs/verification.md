# Verification record for 0.4.0

| Target | What ran | What still needs testing |
| --- | --- | --- |
| Linux x86-64 | Release CLI, interactive input, compiler, simulation, package creation, tests, installation, bundling and USB | Other desktop platforms |
| Pico | Release UF2 under RP2040js, USB, boot, flash, LED, PWM, I²C, SPI and UART models | Physical board and electrical timing |
| Pico 2 | Arm build, Clippy, UF2 and ELF comparisons | Boot on a physical Pico 2 |
| Pico 2 W | Installation, full readback, LED, ADC, packages, startup flash, network driver status, Ctrl-C and recovery | Joining a live network, external devices and sensor calibration |

## Repeatable checks

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --release
cargo check --locked --lib --no-default-features
cargo test --locked --no-default-features --lib --test language --test storage \
  --test peripherals --test drivers --test serial_drivers --test numeric --test data \
  --test native --test network
cargo test --locked --manifest-path tests/transport/Cargo.toml
```

The default workspace passed **122 tests** in debug mode and the same **122** in release mode. The subset without desktop features passed **91**. Three USB tests run separately. The independent [transport test](../tests/transport/in_memory.rs) passed in debug and release builds.

- [Language](../tests/language.rs) and [CLI](../tests/cli.rs) checks cover typed calls, records, methods, module visibility, exhaustive matching, error handling, storage reclamation, immutable views, Unicode and the 16,128-byte limit.
- [Package tests](../tests/packages.rs) exercise end-to-end installation, pinned dependencies, cycles, private names, version conflicts, tests, working examples, symbolic links and refusal to overwrite files. [Native port tests](../tests/native.rs) exercise the bindings to the standalone [signal crate](../ports/signal/).
- [Numeric tests](../tests/numeric.rs) compare math functions with independent host results and exercise fixed-width bit operations, statistics, random ranges, arrays, wraparound clocks and ADC conversion. [Data tests](../tests/data.rs) cover UTF-8, JSON, Base64, hex, checksums, byte order and handling invalid data.
- [I²C and button tests](../tests/drivers.rs) and [SPI and UART tests](../tests/serial_drivers.rs) use scripted device replies to check wire bytes, sign extension, faults, timeouts, chip select and recovery.
- [Peripheral tests](../tests/peripherals.rs) check integer PWM frequencies, duty rounding, I²C actions and GPIO conflicts. [Flash tests](../tests/storage.rs) inject partial erases and writes into a NOR model and check fallback, corruption detection and preservation of unrecognized data.
- [Network tests](../tests/network.rs) check argument validation and device errors. The transport test connects two Embassy stacks in memory to exercise real UDP and TCP code, including reply sizes, timeouts, cancellation and reuse. See [network limitations](network.md).

## Independent Rust port

In a separate checkout, the [native porting guide](native.md#add-a-native-function) was followed to add the example `vendor-scale` Rust crate. The rebuilt desktop CLI listed `vendor::scale`, returned 42 for `(7, 6)` and exposed a catchable error on overflow. All three custom firmware builds compiled. The modified Pico image passed both assertions in RP2040js. The published builds contain the `signal` crate and omit this temporary test extension.

## USB tests on a board

[Install the matching 0.4.0 firmware](boards.md), select the right port and close other serial clients. These tests interrupt a running program, clear prompt definitions, exercise the onboard LED and read the chip temperature sensor. The three tests below use only RAM uploads. They leave startup flash alone. Run them one at a time.

```sh
MICRORUST_PORT=/dev/ttyACM0 cargo test --locked --test cli usb_ -- --ignored --test-threads=1
```

The tests run a greeting and squares, diagnostics in an imported file, a maximum-size submission containing UTF-8, the [telemetry packet](../examples/telemetry.mr), the [sensor report](../examples/report.mr), simulated input and the live monitor. They also run [eight board programs](../tests/board/), compare the Bosch conversion example with the desktop, run the [probe and ADC tests](../examples/packages/), and load the 17 bundled source modules individually. Imports only check compilation and initialization. They do not operate external devices.

### Pico 2 W hardware

All three USB tests passed on a physical board. Before installation, a full 4 MiB read passed picotool verification and a separate comparison against the device. The device identity and previous firmware matched earlier records. A check of the additional flash sectors stopped the first, larger build before writing. The release [firmware profile](../Cargo.toml) reduced the flash span from 597,800 to 508,540 bytes, avoiding the occupied sector.

After installation, picotool verified the image. A second full readback matched every UF2 payload byte and every original byte beyond the updated 500 KiB of sectors. The console reported **150 MHz**, **60,716 bytes** for the VM and a **16,128-byte** submission limit.

- The eight board programs compiled references to all 129 native functions. They exercised 125 on the board, including network driver availability, disconnected status, disconnect and the error path for a missing IPv4 lease. The [offline test](../tests/board/network.mr) compiled `wifi::connect` and the three `net` calls without executing them. No network credentials were used.
- A fresh `init --lib` project exported `sensor::scale` and kept its helper private. Both the desktop and Pico 2 W returned `42` from the same bundled program. The [two-package monitor](../examples/packages/monitor.mr) emitted an ADC reading with the radio available. All 17 driver imports passed.
- The [filter demo](../examples/monitor/demo.mr) returned **2248**. The [live monitor](../examples/monitor/main.mr) processed 64 real die sensor samples. The sensor report returned valid JSON and the expected clock rate. A separate [32-batch test](../benchmarks/README.md#pico-2-w-filter-timing) measured the filter with simulated input.
- The onboard LED responded to on, toggle and off through the CYW43 driver. The test read logical state without an optical sensor. A submission containing an LED write followed by a known type error left the LED off.
- A 5,000-iteration text workload preserved a UTF-8 slice and a function literal. Six invalid library calls returned errors and left an existing array intact. The resource counts from `:mem` were unchanged after 250 repeated JSON and math submissions. A 10,000-iteration test combined nested records, slices, caught errors, methods and UTF-8 text.
- Ctrl-C interrupted a compute loop, a long sleep and an LED loop. The Linux client recovered from four interrupted file runs and three interactive interruptions. A bad CRC, syntax error and division by zero returned control to the console. After a deliberately incomplete upload the client reconnected and ran a two-package program.
- A separate [startup storage test](storage.md) used two verified blank slots. A 16,128-byte program containing a module and UTF-8 text was saved, read back byte for byte with `:show`, and executed with `:run`. It printed `42`. After `:unsave` the board reported no startup program. The test source can remain in the inactive slot. The final session counters were zero and the LED read back off.

No MicroPython firmware was installed for the comparison. Cold boot and interrupted saves were tested in software. Physical power interruption during a write remains untested.

### Pico in an emulator

The original Pico UF2 booted under [RP2040js](https://github.com/wokwi/rp2040js) 1.4.4 with the B1 boot ROM. A preloaded legacy startup record drove GP25 before the first terminal command. The harness tested a full-sized save, split UTF-8 input, cold boot, disabling startup, fallback after corruption, legacy preservation, refusal to erase foreign data and recovery from input overflow. All eight board programs passed. See the [stack observations](../benchmarks/README.md#emulated-stack-use).

- GP0 ran at 1 kHz and 50% duty. The compare value returned to zero after interruption and an uncaught runtime error.
- Modeled I²C devices exercised register reads, raw and repeated-start transactions, address rejection, timeouts and retry. A separate **45 scenarios** used driver sources with valid data and deliberate failures.
- SPI scenarios included full-duplex transfers, invalid buffers, interruption and timeout recovery. UART scenarios included line settings, loopback and 256-byte writes at both ends of the baud range. The [bus examples](buses.md) and five [SPI and UART modules](serial-drivers.md) ran against simulated endpoints.
- The [SHT31 and SSD1306 project](porting.md#combine-a-sensor-and-display) produced 0, 51 and 128 lit columns for simulated humidity of 0%, 40% and 100%. A bad sensor checksum produced an error with no display transactions.
- The [Bosch sensor project](../examples/environment/) returned 25.082478 °C and 100653.25 Pa from simulated BME280 and BMP280 data. The BME280 also reported 50.72677% RH.

The local harness supplied SEV event handling, the CDC request recipient, USB OUT ownership timing and a virtual USB clock tick. It propagated controller reset writes into the emulator and modeled UART queue capacity, busy time and QSPI flash operations. The UF2 was unchanged. These results cover simulated endpoints. They do not measure electrical timing or recovery of a physically stuck bus.

### All three images

Clippy passed for each board feature and target. Raspberry Pi picotool recognized the image family and board description. Each UF2 block was checked for magic numbers, family ID, sequence, target address and size. Payloads matched every initialized ELF load segment. The initial stack pointer fit the target RAM and the reset vector matched the ELF entry point. See [measurements](../benchmarks/README.md) for flash and static RAM spans.

The release used Rust 1.99.1 and picotool 2.3.1. Cargo reported a future compatibility warning in the transitive build dependency `proc-macro-error2` 2.0.1. Keep the lockfile when reproducing these builds. External modules, physical bus signals, calibration and peak RAM use require further hardware tests.
