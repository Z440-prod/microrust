# Third-party components

The original microRust interpreter, CLI and application source use Rust. The builds also rely on external packages, linker scripts, boot code and firmware. [Cargo.lock](Cargo.lock) records exact Rust package versions and registry checksums.

| Component | Role and attribution |
| --- | --- |
| [Embassy](https://github.com/embassy-rs/embassy/tree/84444a19eb57d978e3c09fcdc8e60cdd7278eb03) | The startup layout, USB setup and CYW43 wiring draw on the Embassy RP and RP235x examples. See the [MIT notice](notices/embassy.txt). |
| [rp2040-boot2](https://crates.io/crates/rp2040-boot2/0.3.0) and [rp-pac](https://crates.io/crates/rp-pac/7.0.0) | The original Pico image includes second-stage boot code. Copyright (c) 2019–2021 Raspberry Pi (Trading) Ltd. The register definitions derive from the Raspberry Pi SDK. See the [BSD notice](notices/pico-sdk.txt). |
| [cyw43-setup](https://crates.io/crates/cyw43-setup/1.0.0) and [cyw43-firmware](https://crates.io/crates/cyw43-firmware/0.1.0) | The Pico 2 W image uses NVRAM configuration, radio firmware and locale data to initialize the chip connected to its LED. The binary data has [separate terms](notices/cyw43439.txt) for use with Raspberry Pi hardware. The Rust drivers are separate packages. |

The MicroPython study and benchmark reference [MicroPython v1.29.0](https://github.com/micropython/micropython/tree/v1.29.0). The microRust firmware and CLI do not link MicroPython. The two benchmark programs implement the same small computation independently.

These notices apply to third-party material. The original microRust code is licensed under [Apache-2.0](LICENSE). These terms do not replace the licenses of the components listed above.
