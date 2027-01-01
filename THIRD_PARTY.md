# Third-party components

The original microRust interpreter, CLI and application source use Rust. The builds also rely on external packages, linker scripts, boot code and firmware. [Cargo.lock](Cargo.lock) records exact Rust package versions and registry checksums.

| Component | Role and attribution |
| --- | --- |
| [libm 0.2.16](https://crates.io/crates/libm/0.2.16), [base64 0.22.1](https://crates.io/crates/base64/0.22.1) and [core-json 0.4.0](https://crates.io/crates/core-json/0.4.0) | The standard library uses Rust math routines, Base64 encoding and decoding, and a streaming JSON parser. Both release archives include package versions and applicable license notices in `THIRD_PARTY_NOTICES.txt`. |
| [Embassy](https://github.com/embassy-rs/embassy/tree/84444a19eb57d978e3c09fcdc8e60cdd7278eb03) | The startup layout, USB setup and CYW43 wiring draw on the Embassy RP and RP235x examples. See the [MIT notice](notices/embassy.txt). |
| [embassy-net](https://crates.io/crates/embassy-net/0.9.1) | The Pico 2 W uses the Embassy network stack for DHCP, IPv4, UDP and TCP. Firmware notices cover its dependencies. The host-only [transport tests](https://github.com/Z440-prod/microrust/tree/v0.4.0/tests/transport) use a separate lockfile. |
| [rp2040-boot2](https://crates.io/crates/rp2040-boot2/0.3.0) and [rp-pac](https://crates.io/crates/rp-pac/7.0.0) | The original Pico image includes second-stage boot code. Copyright (c) 2019–2021 Raspberry Pi (Trading) Ltd. The register definitions derive from the Raspberry Pi SDK. See the [BSD notice](notices/pico-sdk.txt). |
| [cyw43-setup](https://crates.io/crates/cyw43-setup/1.0.0) and [cyw43-firmware](https://crates.io/crates/cyw43-firmware/0.1.0) | The Pico 2 W image uses NVRAM configuration, radio firmware and locale data to initialize the chip connected to its LED and wireless interface. The binary data has [separate terms](notices/cyw43439.txt) for use with Raspberry Pi hardware. The Rust drivers are separate packages. |

The MicroPython study and benchmark reference [MicroPython v1.29.0](https://github.com/micropython/micropython/tree/v1.29.0). The microRust firmware and CLI do not link MicroPython. The two benchmark programs implement the same three computations independently. The bundled `.mr` modules are original microRust implementations. The driver guides link to device documentation.

These notices apply to third-party material. The original microRust code is licensed under [Apache-2.0](LICENSE). These terms do not replace the licenses of the components listed above.
