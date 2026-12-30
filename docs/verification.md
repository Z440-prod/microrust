# Verification record for 0.2.0

## Repeatable checks

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo check --locked --lib --no-default-features
cargo test --locked --no-default-features --lib --test language --test storage --test peripherals
```

The default suite passed **39 tests**. Two further USB tests require a board. Host coverage includes the compiler, packed instructions and locations, checked arithmetic, type errors before effects, array bounds, function calls, interruption, recovery, UTF-8, source limits, module resolution, diagnostics and the desktop simulator.

[Peripheral tests](../tests/peripherals.rs) check every supported integer PWM frequency for 125 and 150 MHz, round duty settings to counter ticks, reject pin conflicts and validate I²C actions. [Flash tests](../tests/storage.rs) inject partial erases, payload writes and header writes into an in-memory NOR model. They also corrupt a length or payload, check fallback to the previous copy and ensure unrecognized data is preserved.

## USB tests on a board

[Install microRust](boards.md) first, replace the port name and close other serial clients. The tests interrupt the running program, clear session definitions and change the onboard LED. They leave the LED off and do not write startup flash. Run one at a time because they share the USB port.

```sh
MICRORUST_PORT=/dev/ttyACM0 cargo test --locked --test cli usb_ -- --ignored --test-threads=1
```

Both [USB tests](../tests/cli.rs) passed on a physical Pico 2 W. They check a greeting and squares, an error inside a second source file, a 3,840-byte submission with UTF-8 output, a deterministic rolling average and four readings from a live sensor project.

## What ran

### Pico 2 W on physical hardware

The original 4 MiB backup passed device verification and matched a second read. The previous microRust installation was separately backed up and verified before upgrading. Raspberry Pi picotool verified the 0.2.0 firmware during installation. The board booted and reported 150 MHz, 29,628 bytes for the VM and a 3,840-byte submission limit.

- [The simulated input](../examples/monitor/demo.mr) produced **2248** after 1,000 samples on both desktop and board. [The live monitor](../examples/monitor/main.mr) processed 64 die ADC readings and printed four nominal temperatures plus elapsed milliseconds. No reference thermometer was used.
- A submission containing an LED write followed by an invalid addition failed its compile check. The logical LED state remained off. Tests used logical readback, with no optical sensor.
- Retained functions, float conversion, array indexing, overflow of the signed timer boundary, failed initialization and `:mem` were exercised over USB. A syntax error, division by zero, an out-of-bounds write and an incorrect transfer CRC all led to a usable prompt.
- Ctrl-C stopped a computation loop, a 60-second sleep and an LED loop. The next function call succeeded after each interruption. The Linux client also stopped a running file on four Ctrl-C trials and recovered at the interactive prompt after three more.
- A 591-byte expanded project saved to flash came back byte-for-byte through `:show`. Running `:run` produced 2248 and `samples.sum()` returned 35976. After `:unsave` the board confirmed startup was disabled.

Hardware testing did not include power interruption during a write, cold boot of a saved program, restoration of the original backup, an external sensor or electrical measurements of external pins. The board ran only microRust during this comparison.

### Pico in an emulator

The actual RP2040 UF2 booted under [RP2040js](https://github.com/wokwi/rp2040js) 1.4.4 with the B1 boot ROM. A preloaded valid startup record drove GP25 before the first terminal command. USB tests covered pasted commands, typed functions, arrays, floating point, runtime errors, cancellation, length-and-CRC uploads and recovery from a bad CRC.

The emulator showed GP0 transitions with a 1 kHz, 50% PWM configuration and a zero compare value after an interrupt or runtime error. A simulated I²C target answered a register read with 96 and captured a two-byte write. A missing acknowledgement and an unresponsive target both returned errors to the prompt.

The test harness corrected SEV event handling, the CDC request recipient and USB OUT buffer ownership timing, and supplied a virtual USB clock tick. The emulator stores reset register writes without resetting its I²C controller. With that unmodified model the controller stayed busy after a timeout. After the harness propagated the firmware’s I²C0 reset writes to the model, the next transfer succeeded. These are control-flow tests of an unmodified UF2. Electrical timing and physical recovery of a stuck bus remain unverified.

### Pico 2

Cross-compiled and checked as an RP2350 Arm image. It has not been run on a physical Pico 2.

### All three images

Board-specific Clippy checks passed. Raspberry Pi picotool recognized the image family and board description. Each UF2 data block was checked for magic numbers, family ID, sequence, target address and size. Payloads matched all initialized ELF load segments, the initial stack pointer fit the target RAM and the reset vector matched the ELF entry point. See [measurements](../benchmarks/README.md) for image sizes.

The release used Rust 1.99.1 and picotool 2.3.1. Cargo reported a future compatibility warning in the transitive build dependency `proc-macro-error2` 2.0.1. Keep the lockfile when reproducing these builds.
