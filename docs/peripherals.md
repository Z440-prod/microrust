# Pins, sensors and outputs

Start with the onboard LED and temperature sensor. Both work without external wiring. For external circuits, use **GP numbers**, check your exact [Raspberry Pi board pinout and electrical specifications](https://www.raspberrypi.com/documentation/microcontrollers/pico-series.html), disconnect power while wiring and share a ground with the device. Use 3.3 V logic and a suitable current-limiting resistor for an external LED.

## Digital pins

```rust
let led = Pin::led();
led.on();
sleep(100);
led.off();
print(led.read());
```

| Call | Effect or result |
| --- | --- |
| `Pin::led()` | GP25 on Pico and Pico 2, or CYW43439 GPIO 0 on Pico 2 W |
| `Pin::out(n)` | Configure GP0–22 as a digital output, initially low |
| `Pin::input(n)` | Configure GP0–22 as a digital input with no internal pull |
| `Pin::pull_up(n)`, `Pin::pull_down(n)` | Configure input with the corresponding pull resistor |
| `pin.read()` | Input level or logical output state as a boolean |
| `pin.on()`, `pin.off()`, `pin.toggle()`, `pin.set(bool)` | Control a digital output |

An immutable binding still controls its output. The LED reports its last commanded state. Changing a pin’s mode can invalidate earlier handles. The [button example](../examples/button.mr) expects a switch between GP15 and ground. The [blink example](../examples/blink.mr) runs until Ctrl-C.

## Analog input

`Adc::new(26).read()` returns one raw 12-bit sample in the range 0–4095. GP26, GP27 and GP28 are available. `Adc::temp().read()` uses the chip’s internal sensor.

The [monitor](../examples/monitor/main.mr) averages 16 readings, scales the result by 3.3 V divided by 4,096 and uses [Raspberry Pi’s nominal temperature conversion](https://github.com/raspberrypi/pico-examples/blob/master/adc/onboard_temperature/onboard_temperature.c). It reports the temperature of the chip. Ambient air can be cooler. The ADC reference and individual sensor offset limit accuracy. The [integer version](../examples/temperature.mr) reports tenths of a degree Celsius.

## PWM

```rust
let lamp = Pwm::new(0, 1000);
lamp.duty(500);
sleep(500);
lamp.duty(0);
```

This reserves GP0 and sets a 1 kHz PWM signal to 50% duty for half a second. Frequencies range from 10 to 100,000 Hz. The hardware rounds the period and duty to counter ticks. Duty uses parts per thousand, with 0 fully off and 1,000 fully on. The [fade example](../examples/pwm.mr) sweeps both ways. A second constructor reconfigures the same output.

## I²C

```rust
let bus = I2c::new(4, 5);
let id = bus.read_reg(0x76, 0xd0);
print(id);
```

I²C0 uses GP4 for SDA and GP5 for SCL at 100 kHz. Supply suitable external pull-ups to 3.3 V if the module does not already provide them. The driver disables internal pulls. Use unshifted 7-bit addresses from `0x08` to `0x77` and one-byte registers and data from 0 to 255.

`read_reg(address, register)` writes the register number then reads one byte with a repeated start. `write_reg(address, register, value)` sends the register number and a byte. Check the target device’s documentation before writing. Transfers time out after 25 ms for up to two data bytes and 50 ms for larger buffers. A missing acknowledgement can indicate a wrong address, an unpowered device or a wiring problem.

The [example](../examples/i2c.mr) expects a BME280 configured for I²C at `0x76`. The chip ID at register `0xd0` should print as 96 (`0x60`). Check the [Bosch datasheet, sections 5.4 and 6.2](https://www.bosch-sensortec.com/media/boschsensortec/downloads/datasheets/bst-bme280-ds002.pdf) for the register and address selection. Some modules use `0x77`. The [environment project](../examples/environment/) in the source checkout goes on to read factory calibration and convert a complete BME280 or BMP280 sample.

## SPI, UART and block transfers

Use `Spi::new(1_000_000)` for SPI0 on GP18/GP19/GP16 and `Uart::new(115_200)` for UART0 on GP12/GP13. `bus.write` and `bus.read_into` handle I²C arrays. The [bus guide](buses.md) covers byte limits, conflicts, timeouts, probes and loopback tests. Find [I²C and button modules](drivers.md) or [SPI and UART modules](serial-drivers.md) in the CLI with `microrust libs`.

## Stopping and resetting

PWM and ordinary GPIO cannot both claim GP0. GPIO cannot share pins with an active I²C, SPI or UART controller. Use `:reset` to release the pins before changing roles. A new `send` or `:run` also starts a fresh hardware session.

Ctrl-C during execution, an uncaught error or a device I/O fault stops PWM. With a device I/O fault the board stops PWM before entering a `catch` block. Catching an arithmetic error can leave PWM running, as can normal completion or Ctrl-C at an idle prompt. Use `:reset` to release the controller. Digital outputs and the onboard LED can retain their state after a program stops. Set outputs explicitly to the desired level. A session reset returns configured external digital outputs to inputs. Use `Pin::led().off();` to turn the LED off.

The desktop simulates digital levels, checks pin conflicts and prints PWM settings. Real ADC readings and bus transfers require a board. See [verification](verification.md) for the exact test coverage.
