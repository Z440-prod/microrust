# SPI and UART modules

The CLI carries the [source](../libraries/) for all five modules. For example, run `microrust init probe`, then `microrust add mcp3008 probe`. Replace `probe/main.mr` with the corresponding example below. Run `microrust check probe/main.mr` before wiring and `microrust send probe/main.mr` to run it once. Use `microrust libs mcp3008` to inspect the functions. See [installing modules](packages.md) for other projects.

**Check the electrical connections before applying power.** Follow the [pin and bus guide](buses.md). Use 3.3 V logic at the Pico, share ground, check pull-ups and add suitable level shifting where needed. Never drive a Pico input with 5 V. Use a supply rated for the connected load. GPIO pins carry signals and cannot power displays or LED strips.

These examples use SPI0 mode 0, GP18 for clock, GP19 for TX and GP16 for RX. Each example assumes its own wiring. For an active-low select, use an external pull-up and release GP17 immediately after `Pin::out(17)` because outputs start low. Restore `cs.on();` after an interruption. If your device cannot tolerate that initial pulse, use hardware gating. Each driver shares its scratch arrays across calls.

## MCP3008 converter

Use a [MCP3008](https://ww1.microchip.com/downloads/en/DeviceDoc/21295d.pdf) with 3.3 V supply and reference, both grounds connected, CH0 within the reference range, DIN on GP19, DOUT on GP16 and CS on GP17. Use the actual reference voltage for scaling. The raw result is 0–1023. The conversion uses 1,024 steps. Supply and reference tolerance affect the result.

```rust
mod mcp3008;

let cs = Pin::out(17);
cs.on();
let bus = Spi::new(1_000_000);
print(mcp3008_volts(bus, cs, 0, 3.3));
```

`mcp3008_raw(bus, cs, channel)` accepts channels 0 through 7. A missing null bit or a transaction lasting at least 1,200 µs stops the program. These checks cannot detect every wiring or clock error.

## MAX31855 thermocouple

Connect the [MAX31855](https://www.analog.com/en/products/MAX31855.html) SO to GP16 and CS to GP17. Leave GP19 disconnected. Choose the correct converter for the thermocouple type. Allow time for conversion before reading. This example reports the thermocouple and reference junction in °C.

```rust
mod max31855;

let cs = Pin::out(17);
cs.on();
let bus = Spi::new(1_000_000);
sleep(250);
let faults = max31855_read(bus, cs);
if faults == 0 {
    print(max31855_celsius());
    print(max31855_junction_celsius());
} else {
    print(faults);
}
```

A result of −1 means the frame was inconsistent. In a positive mask, bit 0 means open circuit, bit 1 a short to ground and bit 2 a short to supply. Read temperatures only after a zero result. A disconnected bus can still return plausible data. Use independent protection for temperature-critical equipment.

## MAX7219 matrix

Use one [MAX7219 or MAX7221](https://www.analog.com/media/en/technical-documentation/data-sheets/MAX7219-MAX7221.pdf) with a suitable current-setting resistor, supply and logic-level translation on CLK, DIN and LOAD/CS. Connect LOAD/CS through the translator to GP17. Keep DOUT disconnected from the Pico. Start at low intensity. The example lights a diagonal. Orientation depends on the module.

```rust
mod max7219;

let cs = Pin::out(17);
cs.on();
let bus = Spi::new(1_000_000);
let rows = [1, 2, 4, 8, 16, 32, 64, 128];
max7219_init(bus, cs, 1);
max7219_show(bus, cs, rows);
```

Intensity is 0–15. `max7219_row(bus, cs, row, bits)` changes row 0–7. The driver validates all eight bytes before changing the first row. It does not support daisy chains.

## APA102C pixels

Use a **dedicated bus** for [APA102C](https://www.pololu.com/product/2556) pixels because the strip has no chip select. Connect clock in and data in through compatible logic-level translators. Leave GP16 disconnected. Provide a separate, adequately rated supply and common ground. Begin with two pixels at low brightness.

```rust
mod apa102;

let bus = Spi::new(1_000_000);
let pixels = [apa102_rgb(20, 0, 0), 0x001400];
apa102_show(bus, pixels, 2);
```

Each packed color uses `0xRRGGBB`. The driver sends blue, green and red bytes after the 5-bit brightness setting (0–31). It sends a start frame and enough trailing clocks to advance the data. A successful write cannot confirm that any pixels received it.

## UART lines

Connect the other 3.3 V UART’s TX to GP13 and RX to GP12, with a common ground. Use 115,200 baud, 8N1. The USB console stays separate. This example waits up to one second and echoes one line to the other device.

```rust
mod serial_line;

let port = Uart::new(115_200);
let n = serial_read_line(port, 1000);
if n >= 0 {
    let line = serial_line_text();
    print(line);
    serial_write_line(port, line);
} else {
    print(n);
}
```

`serial_read_line` returns a byte count for LF or CRLF terminated input, −1 on timeout with the partial line kept, or −2 after consuming an overlong line through LF. It accepts up to 128 payload bytes. Call `serial_line_text()` only after success. Invalid UTF-8 and unsupported controls raise errors. `serial_write_line` accepts one line without CR or LF and appends LF. Poll often or reduce the baud rate if the receive FIFO overruns.

The [driver tests](../tests/serial_drivers.rs) check byte order, chip select, invalid frames, signed conversions, buffer boundaries, timeouts and resynchronization with scripted replies. Physical operation with these parts remains unverified.
