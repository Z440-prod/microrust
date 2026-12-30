# Contributing to microRust

A useful change starts with a small `.mr` program, the expected result and the board or host you tried. For a bug report, include `microrust --version`, the output of `:info` if relevant, and the complete diagnostic. Remove credentials, USB identifiers and private files. Never post a flash backup.

## Run the checks

Install [Rust](https://rustup.rs/). The [board guide](docs/boards.md#build-from-source) lists the targets and the versions used for this release. From the repository root, run the following.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --release
cargo check --locked --lib --no-default-features
cargo test --locked --no-default-features --lib --test language --test storage \
  --test peripherals --test drivers --test serial_drivers --test numeric --test data
```

Run `cargo run --locked -- run examples/telemetry.mr` for an end-to-end example. Changes to the shared compiler, virtual machine or firmware also need [all three board builds](docs/boards.md#build-from-source). Use one board feature at a time. [USB tests](docs/verification.md#usb-tests-on-a-board) interrupt the current program and require an explicitly selected port.

## Add a driver

1. Put a short, descriptive `//` comment at the top of `libraries/name.mr`. Use the module name as a prefix for globals and functions because imported code shares the caller’s scope. Keep function headers on one line so `microrust libs name` can show them.
2. Register the source in [the bundled catalog](src/packages.rs). Export functions with typed parameters. Check ranges and the entire outgoing payload before changing a device. Document settings, bus ownership, calibration and recovery.
3. Add a complete program to [the I²C guide](docs/drivers.md) or [the serial guide](docs/serial-drivers.md) and link the datasheet. The expanded source, including comments and the application, must fit in 3,840 bytes. The [package tests](tests/packages.rs) install all modules and compile the guide examples.
4. Test wire transactions and failed inputs with [scripted I²C](tests/drivers.rs) or [SPI and UART replies](tests/serial_drivers.rs). Say which hardware you actually used. Do not treat simulated responses as electrical measurements.

## Add a native function

Reserve native functions for work that benefits from a bounded Rust implementation. Declare the name, argument types and return type in [the shared catalog](src/library/mod.rs). The compiler and CLI read that table. Add a `no_std` implementation, successful and failing cases, and a [reference entry](docs/stdlib.md). Preserve checked arithmetic, immutable views, cancellation and error recovery. Include memory or timing observations if the change affects a hot path.

Keep changes focused. Submit original code under [Apache-2.0](LICENSE) and identify any third-party source, license and required notices separately.
