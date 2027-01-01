# Moving a MicroPython project to microRust

Start with one input, one transformation and one expected output. Check the calculation on the desktop, then connect a device. microRust uses `.mr` source. Files ending in `.py` or `.mpy` need a manual port.

## Compare a packet on the desktop

Suppose an existing MicroPython program sends a signed temperature in tenths of a degree and a 16-bit sample count. Its two field types, byte order and units are part of the protocol. Preserve those first.

```python
import struct
import binascii

packet = struct.pack(">hH", -125, 1024)
print(binascii.hexlify(packet).decode())
```

Save the following microRust program as `packet.mr` and run `microrust run packet.mr`. Both programs print `ff830400`. Here the destination is allocated once and can be reused for each message.

```rust
let fields = [-125, 1024];
let mut packet = [0; 4];
let mut decoded = [0; 2];
struct::pack_into(">hH", packet, 0, fields);
print(binascii::hexlify(packet));
struct::unpack_from(">hH", packet, 0, decoded);
assert(array::equals(fields, decoded));
```

See [MicroPython struct](https://docs.micropython.org/en/v1.29.0/library/struct.html) and the [microRust binary formats](stdlib.md#binary-formats). For larger protocols, test the smallest, largest and first out-of-range values before sending bytes to a device.

## Choose a replacement

| MicroPython on RP2 | microRust 0.4.0 | Porting detail |
| --- | --- | --- |
| `Pin("LED", Pin.OUT)` | `Pin::led()` | The board selects the onboard LED driver. |
| `Pin(15, Pin.IN, Pin.PULL_UP).value()` | `Pin::pull_up(15).read()` | The result is a boolean. A button connected to ground is active low. |
| `ADC(Pin(26)).read_u16()` | `Adc::new(26).read()` | The native sample range is 0–4095. See scaling below. |
| `PWM(Pin(0), freq=1000, duty_u16=32768)` | `let p = Pwm::new(0, 1000); p.duty(500);` | Duty is in thousandths. PWM is currently on GP0. |
| `i2c.readfrom_mem_into(addr, reg, buf)` | `bus.read_reg_into(addr, reg, buf)` | Use I²C0 on GP4/GP5 and an 8-bit register. |
| `i2c.writeto(addr, buf)` | `bus.write(addr, buf)` | The complete array is sent. Check the register or command byte. |
| `spi.write_readinto(tx, rx)` | `spi.transfer(buf)` | Replies replace outgoing bytes in the same mutable array. SPI0 is mode 0. |
| `uart.read(1)` | `uart.read_byte()` | Returns an integer byte or −1 immediately. Use `serial_line` for a timeout and lines. |
| `time.ticks_diff(end, start)` | `time::ticks_diff(end, start)` | Use readings from one clock. Counters wrap. |
| `math.sqrt(9)` | `math::sqrt(9.0)` | Use `f32(n)` for an integer variable. |
| `len(buf)` and `sum(buf)` | `buf.len()` and `buf.sum()` | Integer addition is checked for overflow. |
| `json.loads(s)["id"]` | `json::get_i32(s, "id")` | Choose the getter matching the field. This operation reads an outer key. |
| `import driver` | `microrust add NAME` in a shell, then `mod name;` in a project | The CLI inserts a sibling source file. Bundled driver functions have a prefix. |
| Package with private helpers | `use sensor;` and `sensor::read()` | Vendor a [versioned package](packages.md) before uploading. |
| A class with methods | `struct` and `impl` | [Define typed fields and methods](language.md#records-methods-and-enums). There is no inheritance. |
| Catch an I/O failure | `try { read() } catch message { -1 }` | Handle a runtime message. An interrupt always stops execution. |
| Wireless station and sockets | `wifi` and `net` | Pico 2 W supports [DHCP and bounded IPv4 requests](network.md). Check the protocol and confidentiality limits. |
| Copy `main.py` to the device | `microrust send main.mr` for one run or `microrust save main.mr` for startup | Saving replaces the boot program. Keep the source on your computer. |

See the [RP2 reference](https://docs.micropython.org/en/v1.29.0/rp2/quickref.html), [MicroPython I²C API](https://docs.micropython.org/en/v1.29.0/library/machine.I2C.html), [clock arithmetic](https://docs.micropython.org/en/v1.29.0/library/time.html), [microRust peripherals](peripherals.md) and [bus settings](buses.md). Check wiring, pull-ups, pin reservations and logic levels before using a new target.

## Keep the units consistent

The [MicroPython ADC API](https://docs.micropython.org/en/v1.29.0/library/machine.ADC.html) scales readings to 16 bits. For a threshold defined against `read_u16()`, the [RP2 implementation](https://github.com/micropython/micropython/blob/v1.29.0/ports/rp2/machine_adc.c#L37-L43) repeats the high bits of a 12-bit reading. [MicroPython PWM](https://docs.micropython.org/en/v1.29.0/library/machine.PWM.html) uses 65,535 for full duty. This desktop example preserves the ADC scale and rounds a PWM setting to the nearest thousandth.

```rust
fn scaled_sample(raw: i32) -> i32 {
    assert(raw >= 0 && raw <= 4095);
    (raw << 4) | (raw >> 8)
}

fn duty_permille(value: i32) -> i32 {
    assert(value >= 0 && value <= 65535);
    (value * 1000 + 32767) / 65535
}

assert(scaled_sample(0) == 0 && scaled_sample(4095) == 65535);
assert(duty_permille(0) == 0 && duty_permille(65535) == 1000);
print(scaled_sample(2048));
print(duty_permille(32768));
```

Expect `32776` and `500`. For voltage calculations, keep the raw 12-bit result and use `machine::adc_uv(raw, reference_uv)` with the measured reference. Recheck thresholds against your physical hardware.

## Combine a sensor and display

The [SHT31](drivers.md#sht31-temperature-and-humidity) and [SSD1306](drivers.md#ssd1306-monochrome-graphics) can share I²C0 at distinct addresses. Review the wiring and display assumptions in the two driver guides first. This example uses a 128×64 display configured for its internal charge pump.

```sh
microrust init station
microrust add sht31 station
microrust add ssd1306 station
```

Replace `station/main.mr` with this program. It reads one sample, checks both sensor CRCs, sends JSON to USB and draws a bar proportional to humidity. On a failed CRC, it skips the display update.

```rust
mod sht31;
mod ssd1306;

let bus = I2c::new(4, 5);
sleep(20);
if sht31_read(bus, 0x44) {
    let rh = i32(math::round(sht31_humidity()));
    let data = json::add_f32("{}", "celsius", sht31_celsius());
    print(json::add_i32(data, "rh_percent", rh));
    ssd1306_init(bus, 0x3c);
    let columns = (rh * 128 + 50) / 100;
    for x in 0..columns {
        ssd1306_column(x, 0xff);
    }
    ssd1306_show(bus, 0x3c, 3);
} else {
    print("SHT31 checksum failed");
}
```

Run `microrust check station/main.mr` first. After connecting the two devices to a board with matching firmware, use `microrust send station/main.mr`. A missing acknowledgement stops the program. Check the address straps and pull-ups before retrying.

## Limits to plan for

- Integer division truncates toward zero. For negative operands, Python floor division can give a different result. Signed overflow raises an error. Add explicit range checks and use `bits::signed` to interpret sensor bitfields.
- Use fixed integer arrays for buffers. A read-only binding can share the original storage. Use `array::copy` for an independent copy. Port comprehensions to loops. There are no wildcard imports, general dictionaries or Python exception classes.
- `microrust libs` shows the actual catalog. The current firmware has no general filesystem, Bluetooth scripting, interrupt callback API or `asyncio` runtime. Projects depending on them require a different design or future runtime support.
