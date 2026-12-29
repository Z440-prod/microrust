# Verification record for 0.1.0

## Repeatable checks

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo check --locked --lib --no-default-features
```

The default suite checks expression precedence, checked arithmetic, lexical scope, function calls, recursion limits, range boundaries, interruption and recovery, error locations, UTF-8, rejected control characters, bounded session storage, the example scripts and the desktop CLI.

[Flash tests](../tests/storage.rs) inject partial erases, payload writes and header writes into an in-memory NOR model. They also corrupt a length or payload, check fallback to the previous copy and ensure unrecognized data is preserved. These tests avoid cutting power to a physical board during a write.

## USB test on a board

Install microRust first and close other serial clients. The following opt-in test interrupts the current script, clears session definitions, sends [hello.mr](../examples/hello.mr), toggles the onboard LED, turns it off and checks the returned text. It makes no startup storage changes.

```sh
MICRORUST_PORT=/dev/ttyACM0 cargo test --locked --test cli usb_hello -- --ignored
```

## What ran

**Pico 2 W, physical hardware.** A complete 4 MiB backup passed device verification and matched a second read. The board booted the verified microRust image and reported 150 MHz, 35,372 bytes for the VM and a 3,840-byte submission limit. USB tests covered the script above, retained definitions, multiline input, a sequence of pasted commands, raw die ADC readings, LED commands and logical readback. The LED check used the reported state, without an optical sensor.

A syntax error, division by zero and a deliberately incorrect transfer CRC all led to a usable prompt. Ctrl-C stopped a computation loop, a 60-second sleep and an LED loop. The next function call succeeded after each interruption. The Linux client also stopped a running file on four Ctrl-C trials and recovered at the interactive prompt after three more. A full 3,840-byte submission and a UTF-8 string passed over USB. A 159-byte script saved to flash came back byte-for-byte through `:show`, ran via `:run` and produced the expected results. `:unsave` disabled startup. Physical power-cycle autostart and external pin electrical behavior were not measured.

**Pico, emulated.** The actual RP2040 UF2 booted under [RP2040js](https://github.com/wokwi/rp2040js) 1.4.4 with the B1 boot ROM. A preloaded startup record drove GP25 before the first terminal command. USB tests covered pasted commands, functions, runtime errors, cancellation, length-and-CRC uploads and recovery from a bad CRC. The harness corrected the emulator’s SEV event handling, CDC interface request recipient and USB OUT buffer ownership timing, and supplied a periodic virtual USB clock tick. The firmware was unchanged. This test exercises control flow, with no claims about physical timing.

**Pico 2.** Cross-compiled and checked as an RP2350 Arm image. It has not been run on a physical Pico 2.

**All three images.** Release builds passed board-specific Clippy checks. Raspberry Pi picotool recognized the image family and board description. Each UF2 data block was checked for magic numbers, family ID, sequence, target address and size. Payloads matched all initialized ELF load segments, the initial stack pointer fit the target RAM and the reset vector matched the ELF entry point. See [measurements](../benchmarks/README.md) for image sizes.
