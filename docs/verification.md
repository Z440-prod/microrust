# Verification record for 0.3.0

| Target | What ran | What remains unverified |
| --- | --- | --- |
| Linux x86-64 | Release CLI, library examples, project creation, diagnostics, USB client with 0.2.0 and 0.3.0 Pico 2 W firmware | Other desktop platforms |
| Pico | Release UF2 in RP2040js, USB, GPIO, clocks, PWM, I²C, SPI, UART and telemetry | Physical board and electrical timing |
| Pico 2 | Arm build, Clippy, UF2 and ELF comparisons | Boot on a physical Pico 2 |
| Pico 2 W | Physical installation, readback, LED, ADC, all 117 native calls, all 16 module imports, telemetry, Ctrl-C and recovery | External peripherals, electrical measurements and sensor calibration |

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

The tagged 0.3.0 suite passed **80 tests** in both debug and release builds. The subset with desktop features disabled passed **61 tests**. The later main-branch suite adds a Bosch driver test and a catalog coverage test. It passed **82 tests** in both builds and **62 tests** with desktop features disabled. A further **three USB tests** passed on a physical Pico 2 W. These require an explicitly selected board and are skipped by default.

- [Language](../tests/language.rs) and [CLI](../tests/cli.rs) checks exercise functions, diagnostics, persistence across submissions, arrays, module loading, UTF-8 and the 3,840-byte limit.
- [Numeric tests](../tests/numeric.rs) compare math functions with independent host results and exercise fixed-width bit operations, statistics, random ranges, arrays, wraparound clocks and ADC conversion. [Data tests](../tests/data.rs) cover UTF-8 boundaries, 5,000 iterations of temporary string creation, JSON, Base64, hex, checksums, byte order and preservation of buffers after errors.
- [Library tests](../tests/packages.rs) compare the CLI to the compiler catalog, install every module, build each driver example, execute standard-library examples and reject invalid copies. [I²C and button tests](../tests/drivers.rs) and [SPI and UART tests](../tests/serial_drivers.rs) use scripted device replies to check wire bytes, sign extension, faults, timeouts, chip select and recovery.
- [Peripheral tests](../tests/peripherals.rs) check every supported integer PWM frequency for both system clocks, duty rounding, I²C actions and GPIO conflicts. [Flash tests](../tests/storage.rs) inject partial erases and writes into an in-memory NOR model and check fallback, corruption detection and preservation of unrecognized data.

## USB tests on a board

[Install the matching 0.3.0 firmware](boards.md), select the right port and close other serial clients. These tests interrupt a running program, clear prompt definitions, exercise the onboard LED and read the chip temperature sensor. They use RAM uploads and leave startup flash alone. Run them one at a time.

```sh
MICRORUST_PORT=/dev/ttyACM0 cargo test --locked --test cli usb_ -- --ignored --test-threads=1
```

The tests cover a greeting and squares, diagnostics in an imported file, a maximum-size submission containing UTF-8, the [telemetry packet](../examples/telemetry.mr), the [sensor report](../examples/report.mr), simulated input and the live monitor. The main branch adds [four programs](../tests/board/) covering the full catalog, checks the Bosch conversion example against the desktop and loads all bundled source modules individually. Each program prints `OK` only after its assertions pass. The import checks initialize the source files without calling their external hardware operations.

### Pico 2 W hardware

The 0.3.0 client first ran 0.2.0-compatible projects on an existing Pico 2 W. Before installation, a full 4 MiB read passed picotool verification and a separate comparison against the device. The device identity and previous firmware matched earlier records, and the flash sectors beyond the old image needed by the larger build were blank.

The downloaded 0.3.0 Pico 2 W UF2 matched the installed file byte for byte. Raspberry Pi picotool verified flash after writing and rebooted the board. The console reported **150 MHz**, **29,632 bytes** for the VM and a **3,840-byte** source limit. Hardware checks took place after packaging, so the original archive’s verification table predates these results.

- All 117 native functions ran on the board through the four catalog programs. All 16 source modules loaded separately. The desktop and Pico 2 W agreed on the synthetic Bosch example. No external sensor or display was wired during these tests.
- The [filter demo](../examples/monitor/demo.mr) returned **2248**. The [live monitor](../examples/monitor/main.mr) processed 64 real die sensor samples. The sensor report returned valid JSON and the expected clock rate. A separate [32-batch test](../benchmarks/README.md#pico-2-w-filter-timing) measured the filter alone with simulated input.
- The onboard LED responded to on, toggle and off commands through the CYW43 driver. The test read logical state without an optical sensor. A submission containing an LED write followed by a known type error left the LED off.
- A 5,000-iteration text workload preserved a UTF-8 slice and a function literal. Six invalid library calls returned errors and left an existing byte array intact. The resource counts from `:mem` were the same before and after 250 repeated JSON and math submissions.
- Ctrl-C interrupted a compute loop, a long sleep and an LED loop. The Linux client recovered from four interrupted file runs and three interactive interruptions. A bad upload CRC, syntax error and division by zero all returned control to the console.

The tests used RAM uploads. At the end, the LED read back off, the startup program was disabled and the session counters were zero. Saved-project flash operations on physical hardware were checked [in 0.2.0](https://github.com/Z440-prod/microrust/blob/v0.2.0/docs/verification.md). The storage code was unchanged for 0.3.0. No MicroPython firmware was installed for the comparison.

### Pico in an emulator

The original Pico UF2 booted under [RP2040js](https://github.com/wokwi/rp2040js) 1.4.4 with the B1 boot ROM. A preloaded valid startup record drove GP25 before the first terminal command. The console reported **125 MHz**, **29,632 bytes** for the VM and a **3,840-byte** submission limit. USB tests covered typed functions, float math, array updates, cancellation, bad transfers and recovery. The telemetry example produced exactly `{"mean":2048,"packet":"0Af4BwgIMAg=","crc16":19786}` and checked the decoded result.

- GP0 transitioned at a 1 kHz, 50% PWM configuration. The compare value returned to zero after interruption and a runtime error.
- A simulated I²C device exercised register reads, raw and repeated-start transactions, address rejection, timeouts and retry. A separate set of **45 scenarios** used the I²C and button driver sources with valid data and deliberate failures.
- SPI scenarios included full-duplex transfers, invalid buffers, interruption and timeout recovery. UART scenarios included line settings, loopback and 256-byte writes at both ends of the baud range. The [three bus examples](buses.md) ran against simulated endpoints.

After publication the downloaded Pico UF2 also ran all five [SPI and UART modules](serial-drivers.md) against modeled peripherals. Tests checked the MCP3008 channel command and reference scaling, signed MAX31855 readings and fault frames, MAX7219 register writes, APA102C BGR order and UTF-8 line handling. All four [standard library examples](stdlib.md) passed, as did a 5,000-iteration loop creating temporary text while retaining a multibyte string view.

The [combined SHT31 and SSD1306 project](porting.md#combine-a-sensor-and-display) used 2,910 bytes of expanded source. Simulated humidity of 0%, 40% and 100% produced 0, 51 and 128 lit columns on page 3. A bad sensor checksum produced an error message with zero display transactions. The packet example in the same guide printed `ff830400` under both desktop runtimes.

The four [standard-library checks](../tests/board/) also passed on the emulated RP2040. See the [stack observations](../benchmarks/README.md#emulated-stack-use) for their memory use.

The local harness supplied SEV event handling, the CDC request recipient, USB OUT ownership timing and a virtual USB clock tick. It propagated controller reset writes into the emulator, which otherwise records them without resetting those devices. It also modeled UART queue capacity and busy time. The UF2 was unchanged. These results establish execution against simulated endpoints. They do not measure electrical timing or recovery of a physically stuck bus.

### Additional source examples on the main branch

The [Bosch sensor project](../examples/environment/) was added after the 0.3.0 release. It works with the released compiler and UF2. Tests in [the driver suite](../tests/drivers.rs) feed known trim bytes, signed coefficients and simulated raw readings to the module. They check the different BME280 and BMP280 transfer lengths, rejected chip IDs, busy status, skipped conversions and attempts to reuse stale humidity. Both simulated devices returned 25.082478 °C and 100653.25 Pa in the downloaded RP2040 UF2. The BME280 also reported 50.72677% RH. These are synthetic inputs, with no physical sensor attached.

### All three images

Clippy passed for each board feature and target. Raspberry Pi picotool recognized the image family and board description. Each UF2 block was checked for magic numbers, family ID, sequence, target address and size. Payloads matched every initialized ELF load segment. The initial stack pointer fit the target RAM and the reset vector matched the ELF entry point. See [measurements](../benchmarks/README.md) for flash and static RAM spans.

The release used Rust 1.99.1 and picotool 2.3.1. Cargo reported a future compatibility warning in the transitive build dependency `proc-macro-error2` 2.0.1. Keep the lockfile when reproducing these builds. External modules, physical bus signals, cold boot during power loss, calibration and peak RAM use require further hardware tests.
