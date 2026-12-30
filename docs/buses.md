# Connecting I²C, SPI and UART devices

Use these fixed pins on Pico, Pico 2 and Pico 2 W. The numbers are GPIO labels. Check the [board pinout](https://www.raspberrypi.com/documentation/microcontrollers/pico-series.html) before wiring. Disconnect power, share a ground with the device and use **3.3 V logic**. Check any pull-ups on the module. A module powered from 5 V may also pull its signals up to 5 V. See the [RP2040 electrical limits](https://datasheets.raspberrypi.com/rp2040/rp2040-datasheet.pdf) and [Pico 2 power connections](https://datasheets.raspberrypi.com/pico/pico-2-datasheet.pdf).

| Constructor | Pico pins | Settings |
| --- | --- | --- |
| `I2c::new(4, 5)` | GP4 SDA, GP5 SCL | I²C0, 100 kHz |
| `Spi::new(hz)` | GP18 SCK, GP19 MOSI/TX, GP16 MISO/RX | SPI0 controller, mode 0, 8 bits, MSB first, 10,000–8,000,000 Hz |
| `Uart::new(baud)` | GP12 TX, GP13 RX | UART0, 8 data bits, no parity, 1 stop bit, no flow control, 1,200–1,000,000 baud |

The three buses can run in the same session. Each constructor reserves its pins until `:reset`, Ctrl-D or a new program session. A pin already configured as GPIO blocks the corresponding constructor. Calling a constructor again reconfigures the same controller for all its handles. Hardware clock dividers can round the requested rates.

Buffers are [integer arrays](language.md#fixed-arrays) of **1–256 elements**. A transfer uses the entire array. Outgoing elements must all be in `0..255` inclusive. A receive buffer must be mutable. A failed or interrupted transfer leaves the array unchanged, although the device may have received or consumed some bytes. Use `microrust check FILE` for a desktop compile check and `microrust send PORT FILE` to run a test on the board.

## I²C

Connect SDA to SDA and SCL to SCL. Both lines need external pull-ups to 3.3 V if the module lacks them. The firmware disables the internal pulls. Use unshifted 7-bit addresses from `0x08` through `0x77`.

This example checks a BME280 at `0x76` and reads its first six calibration bytes. The expected chip ID is 96. Check the address strap if your module uses `0x77`. See the [Bosch register map and I²C wiring](https://www.bosch-sensortec.com/media/boschsensortec/downloads/datasheets/bst-bme280-ds002.pdf).

```rust
let bus = I2c::new(4, 5);
let id = bus.read_reg(0x76, 0xd0);
assert(id == 0x60);
let mut trim = [0; 6];
bus.read_reg_into(0x76, 0x88, trim);
print(id);
```

| Call | Transaction |
| --- | --- |
| `bus.read_reg(addr, reg)` | Write one register byte, issue a repeated start and return one byte |
| `bus.read_reg_into(addr, reg, buf)` | Write one register byte, issue a repeated start and fill `buf` |
| `bus.write_reg(addr, reg, byte)` | Send a register byte followed by a data byte |
| `bus.write(addr, buf)` | Send exactly the bytes in `buf` |
| `bus.read_into(addr, buf)` | Read directly into `buf` without sending a register byte |
| `bus.probe(addr)` | Read and discard one byte. Return `true` on success or `false` on an address NACK |

**A probe performs a real read.** It can advance a device’s register pointer, consume queued data or clear a status flag. Check the device documentation before probing. A busy or write-only device may also reject the read. Timeouts and arbitration errors still stop the script. Transfers of one or two data bytes time out after 25 ms. Larger transfers allow 50 ms.

## SPI loopback

Disconnect other devices and jumper **GP19 to GP16**. Leave GP18 free. The Pico should receive every byte it sends. This test prints 165.

```rust
let spi = Spi::new(1_000_000);
let mut packet = [0, 1, 128, 255];
let reply = spi.transfer_byte(0xa5);
assert(reply == 0xa5);
spi.transfer(packet);
assert(packet[0] == 0 && packet[1] == 1);
assert(packet[2] == 128 && packet[3] == 255);
spi.write(packet);
print(reply);
```

`transfer_byte` returns the received byte. `transfer` replaces each outgoing byte with the byte received in the same clock cycles. `write` discards the received bytes. Each call has a 300 ms deadline. The clock idles low and data is sampled on the rising edge. There can be gaps between bytes. SPI has no device acknowledgement, so a completed transfer alone cannot confirm a connection.

For a real peripheral, remove the jumper and connect SCK, MOSI and MISO. Control its chip select with a separate GPIO such as GP17. For active-low select, set `let cs = Pin::out(17);` followed immediately by `cs.on();` before using the bus. Outputs start low. Use `cs.off();` to select the device and `cs.on();` to release it. An interruption can leave select low. Restore it before another transaction.

## UART loopback

Disconnect other devices and jumper **GP12 to GP13**. The USB console remains available. This test prints 65.

```rust
let uart = Uart::new(115_200);
let pair = [0, 255];
uart.write_byte(65);
uart.write(pair);
let first = uart.read_byte();
assert(first == 65);
assert(uart.read_byte() == 0);
assert(uart.read_byte() == 255);
assert(uart.read_byte() == -1);
print(first);
```

`read_byte()` immediately returns a byte from 0 to 255 or **−1** when the receive FIFO is empty. Break, framing, parity and overrun conditions raise errors. Poll often enough to avoid overruns. Reconfiguring UART clears pending receive data. `write_byte` and `write` wait for transmission to finish, with a deadline of ten bit times per byte plus 100 ms for the call. Ctrl-C can interrupt the wait.

For a real device, remove the jumper, connect the Pico’s TX to the device’s RX and its RX to the device’s TX, then set the same baud rate at both ends. Use a suitable level converter for RS-232 or other incompatible signal levels. Keep an unused RX input at its idle high level.
