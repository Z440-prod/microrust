# Verification record for 0.3.0

| Target | What ran | What remains unverified |
| --- | --- | --- |
| Linux x86-64 | Release CLI, library examples, project creation, diagnostics, opt-in USB client with a 0.2.0 Pico 2 W | Other desktop platforms |
| Pico | Release UF2 in RP2040js, USB, GPIO, clocks, PWM, I²C, SPI, UART and telemetry | Physical board and electrical timing |
| Pico 2 | Arm build, Clippy, UF2 and ELF comparisons | Boot on a physical Pico 2 |
| Pico 2 W | Arm build, Clippy, UF2 and ELF comparisons. A real 0.2.0 target accepted projects from the new CLI | Boot and USB operation of the 0.3.0 image on a physical Pico 2 W |

## Repeatable checks

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --release
cargo check --locked --lib --no-default-features
cargo test --locked --no-default-features --lib --test language --test storage \
  --test peripherals --test drivers --test serial_drivers --test numeric --test data
```

The tagged 0.3.0 suite passed **80 tests** in both debug and release builds. The subset with desktop features disabled passed **61 tests**. Two further USB tests require a selected board and are skipped by default.

- [Language](../tests/language.rs) and [CLI](../tests/cli.rs) checks exercise functions, diagnostics, persistence across submissions, arrays, module loading, UTF-8 and the 3,840-byte limit.
- [Numeric tests](../tests/numeric.rs) compare math functions with independent host results and exercise fixed-width bit operations, statistics, random ranges, arrays, wraparound clocks and ADC conversion. [Data tests](../tests/data.rs) cover UTF-8 boundaries, 5,000 iterations of temporary string creation, JSON, Base64, hex, checksums, byte order and preservation of buffers after errors.
- [Library tests](../tests/packages.rs) compare the CLI to the compiler catalog, install every module, build each driver example, execute standard-library examples and reject invalid copies. [I²C and button tests](../tests/drivers.rs) and [SPI and UART tests](../tests/serial_drivers.rs) use scripted device replies to check wire bytes, sign extension, faults, timeouts, chip select and recovery.
- [Peripheral tests](../tests/peripherals.rs) check every supported integer PWM frequency for both system clocks, duty rounding, I²C actions and GPIO conflicts. [Flash tests](../tests/storage.rs) inject partial erases and writes into an in-memory NOR model and check fallback, corruption detection and preservation of unrecognized data.

## USB tests on a board

[Install the matching 0.3.0 firmware](boards.md), select the right port and close other serial clients. These tests interrupt a running program, clear prompt definitions, exercise the onboard LED and read the chip temperature sensor. They use RAM uploads and leave startup flash alone. Run them one at a time.

```sh
MICRORUST_PORT=/dev/ttyACM0 cargo test --locked --test cli usb_ -- --ignored --test-threads=1
```

The tests cover a greeting and squares, diagnostics in an imported file, a maximum-size submission containing UTF-8, the [telemetry packet](../examples/telemetry.mr), the [sensor report](../examples/report.mr), simulated input and the live monitor.

### Pico 2 W hardware

A physical Pico 2 W running 0.2.0 accepted the 0.3.0 Linux CLI over USB. The [filter demo](../examples/monitor/demo.mr) returned **2248**, the [live monitor](../examples/monitor/main.mr) processed 64 ADC readings and the logical LED read back off. This compatibility check used programs supported by 0.2.0. The board stayed on 0.2.0 during these checks. The [previous verification record](https://github.com/Z440-prod/microrust/blob/v0.2.0/docs/verification.md) describes that firmware’s hardware tests.

### Pico in an emulator

The original Pico UF2 booted under [RP2040js](https://github.com/wokwi/rp2040js) 1.4.4 with the B1 boot ROM. A preloaded valid startup record drove GP25 before the first terminal command. The console reported **125 MHz**, **29,632 bytes** for the VM and a **3,840-byte** submission limit. USB tests covered typed functions, float math, array updates, cancellation, bad transfers and recovery. The telemetry example produced exactly `{"mean":2048,"packet":"0Af4BwgIMAg=","crc16":19786}` and checked the decoded result.

- GP0 transitioned at a 1 kHz, 50% PWM configuration. The compare value returned to zero after interruption and a runtime error.
- A simulated I²C device exercised register reads, raw and repeated-start transactions, address rejection, timeouts and retry. A separate set of **45 scenarios** used the I²C and button driver sources with valid data and deliberate failures.
- SPI scenarios included full-duplex transfers, invalid buffers, interruption and timeout recovery. UART scenarios included line settings, loopback and 256-byte writes at both ends of the baud range. The [three bus examples](buses.md) ran against simulated endpoints.

After publication the downloaded Pico UF2 also ran all five [SPI and UART modules](serial-drivers.md) against modeled peripherals. Tests checked the MCP3008 channel command and reference scaling, signed MAX31855 readings and fault frames, MAX7219 register writes, APA102C BGR order and UTF-8 line handling. All four [standard library examples](stdlib.md) passed, as did a 5,000-iteration loop creating temporary text while retaining a multibyte string view.

The [combined SHT31 and SSD1306 project](porting.md#combine-a-sensor-and-display) used 2,910 bytes of expanded source. Simulated humidity of 0%, 40% and 100% produced 0, 51 and 128 lit columns on page 3. A bad sensor checksum produced an error message with zero display transactions. The packet example in the same guide printed `ff830400` under both desktop runtimes.

The local harness supplied SEV event handling, the CDC request recipient, USB OUT ownership timing and a virtual USB clock tick. It propagated controller reset writes into the emulator, which otherwise records them without resetting those devices. It also modeled UART queue capacity and busy time. The UF2 was unchanged. These results establish execution against simulated endpoints. They do not measure electrical timing or recovery of a physically stuck bus.

### Additional source examples on the main branch

The [Bosch sensor project](../examples/environment/) was added after the 0.3.0 release. The expanded main-branch suite passed **81 tests** in debug and release builds and **62 tests** with desktop features disabled. It works with the released compiler and UF2. Tests in [the driver suite](../tests/drivers.rs) feed known trim bytes, signed coefficients and simulated raw readings to the module. They check the different BME280 and BMP280 transfer lengths, rejected chip IDs, busy status, skipped conversions and attempts to reuse stale humidity. Both simulated devices returned 25.082478 °C and 100653.25 Pa in the downloaded RP2040 UF2. The BME280 also reported 50.72677% RH. These are synthetic inputs, with no physical sensor attached.

### All three images

Clippy passed for each board feature and target. Raspberry Pi picotool recognized the image family and board description. Each UF2 block was checked for magic numbers, family ID, sequence, target address and size. Payloads matched every initialized ELF load segment. The initial stack pointer fit the target RAM and the reset vector matched the ELF entry point. See [measurements](../benchmarks/README.md) for flash and static RAM spans.

The release used Rust 1.99.1 and picotool 2.3.1. Cargo reported a future compatibility warning in the transitive build dependency `proc-macro-error2` 2.0.1. Keep the lockfile when reproducing these builds. External modules, physical bus signals, cold boot during power loss, calibration and peak RAM use require further hardware tests.
