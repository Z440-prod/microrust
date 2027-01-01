# Bundled microcontroller drivers

Each example below is a complete `main.mr`. Choose the device you have, [copy its module](packages.md) into your project and use the matching example. For a TMP102, start with these commands.

```sh
microrust init sensor
microrust libs tmp102
microrust add tmp102 sensor
```

Replace `sensor/main.mr` with the [TMP102 example](#tmp102-temperature), then run `microrust check sensor/main.mr`. After wiring and [preparing the board](boards.md), run `microrust send sensor/main.mr`. For another driver, change the name in `libs` and `add`. Import each helper once with `mod name;`. The [source](../libraries/) shares the caller’s scope. Leave the prefixed working arrays alone. Combined source, comments and whitespace must fit in 16,128 bytes. For a Bosch pressure and temperature sensor, use `microrust add bme280 sensor` and follow the [BME280 and BMP280 example](../examples/environment/).

The [VM tests](../tests/drivers.rs) exercise every module with simulated transfers or timed button samples. Run them with `cargo test --locked --test drivers`. These checks cover protocol bytes and conversion formulas. Electrical operation, timing on physical parts and individual module calibration remain unverified.

## Before wiring

Disconnect power. Use 3.3 V-compatible breakouts and a common ground. Connect **GP4 to SDA** and **GP5 to SCL** for [I²C0 at 100 kHz](peripherals.md#i²c). Check the breakout schematic for pull-ups and supply requirements. Pull SDA and SCL up to 3.3 V only. Keep each device at a unique 7-bit address. In particular, the TMP102 and ADS1115 share a range, the INA219 and PCA9685 both commonly use `0x40`, and the DS3231 and MPU6050 can collide at `0x68`.

The examples assume the chips have power and have completed reset. A transfer error or failed assertion stops the script. External output chips can keep driving their pins even after a script stops. Account for that behavior before connecting loads.

## TMP102 temperature

```rust
mod tmp102;
let bus = I2c::new(4, 5);
sleep(20);
print(tmp102_celsius(bus, 0x48));
```

Tie ADD0 to ground for `0x48`. The other choices are `0x49` through `0x4b`. The initial delay allows the first conversion to finish. The function reads the latest temperature in °C, including negative values. It detects 12-bit or 13-bit mode from the returned word and leaves the configuration alone. See the [TI TMP102 data sheet, tables 6-2 through 6-4](https://www.ti.com/lit/ds/symlink/tmp102.pdf).

## BH1750 light

```rust
mod bh1750;
let bus = I2c::new(4, 5);
print(bh1750_lux(bus, 0x23));
```

ADDR low selects `0x23`, high selects `0x5c`. Each call powers up the sensor, starts one high-resolution conversion, waits 180 ms and returns lux. The sensor then remains in power-down mode. The scale assumes the factory measurement-time register value of 69. A cover over the sensor can alter the reading. See the [ROHM BH1750FVI data sheet, pages 5–11](https://www.mouser.com/datasheet/2/348/bh1750fvi-e-186247.pdf).

## SHT31 temperature and humidity

```rust
mod sht31;
let bus = I2c::new(4, 5);
if sht31_read(bus, 0x44) {
    print(sht31_celsius());
    print(sht31_humidity());
} else {
    print("Bad sensor checksum");
}
```

Connect ADDR low for `0x44` or high for `0x45`. Use a digital SHT31-DIS. Each single-shot measurement takes a 16 ms wait without clock stretching. The two getters return °C and percent relative humidity from that same sample. Either bad CRC makes `sht31_read` return `false` and invalidates both getters. A new measurement replaces the shared sample. See the [Sensirion SHT3x-DIS data sheet, sections 2 and 4](https://sensirion.com/media/documents/213E6A3B/6B29480F/Sensirion_Datasheet_SHT3x-DIS_EN.pdf).

## INA219 bus and shunt voltage

```rust
mod ina219;
let bus = I2c::new(4, 5);
sleep(5);
print(ina219_bus_mv(bus, 0x40));
print(ina219_shunt_uv(bus, 0x40));
```

A0 and A1 low select `0x40`. The driver accepts `0x40` through `0x4f`. For a high-side shunt breakout, connect IN+ toward the supply and IN− toward the load. Stay within the part’s 0–26 V bus range and the breakout’s shunt current and power ratings. The first call measures IN− relative to ground in millivolts. The second reports signed IN+ minus IN− in microvolts. These are separate reads of the latest continuous conversions. Neither needs the current calibration register. See the [TI INA219 data sheet, section 8.6.3](https://www.ti.com/lit/ds/symlink/ina219.pdf).

## ADS1115 single-ended ADC

```rust
mod ads1115;
let bus = I2c::new(4, 5);
print(ads1115_volts(bus, 0x48, 0));
```

Ground ADDR for `0x48` or select another address through `0x4b`. Connect the signal to AIN0–AIN3 and share its ground. Keep each input between ground and the ADC supply, even though the gain setting spans ±4.096 V. The driver requires an idle converter, selects 128 samples/s, disables the comparator and polls readiness up to five times at 3 ms intervals. A busy start, timeout or mismatched configuration stops the script. Use `ads1115_raw(bus, addr, channel)` for a signed count at 125 µV per count. Each call starts a new conversion. See the [TI ADS1115 data sheet, sections 7.4.2 and 8.1](https://www.ti.com/lit/ds/symlink/ads1115.pdf).

## MPU6050 motion

```rust
mod mpu6050;
let bus = I2c::new(4, 5);
mpu6050_init(bus, 0x68);
mpu6050_read(bus, 0x68);
for axis in 0..3 {
    print(mpu6050_accel_g(axis));
    print(mpu6050_gyro_dps(axis));
}
print(mpu6050_celsius());
```

Select `0x68` with AD0 low or `0x69` with AD0 high. Initialize each chip first. The driver checks its identity, wakes all axes and sets the ranges to ±2 g and ±250 °/s. A 14-byte burst captures acceleration, die temperature and rotation together. Getters use the latest burst, with axes 0, 1 and 2 for X, Y and Z. `mpu6050_raw(index)` exposes signed counts in register order, acceleration at 0–2, temperature at 3 and gyro at 4–6. Allow for mounting orientation and sensor bias. See the [InvenSense register map, registers 59–72, 107–108 and 117](https://invensense.tdk.com/wp-content/uploads/2015/02/MPU-6000-Register-Map.pdf).

## DS3231 real-time clock

```rust
mod ds3231;
let bus = I2c::new(4, 5);
let mut now = [0; 7];
if ds3231_read(bus, now) {
    for i in 0..7 { print(now[i]); }
} else {
    print("Set the clock first");
}
```

The address is fixed at `0x68`. Check the breakout’s backup battery and charging circuit before fitting a cell. The seven fields are **year, month, day of month, weekday, hour, minute, second**. Weekdays run from 1 through 7 in your chosen order. Reads accept either hour format and return 24-hour time. If the oscillator-stop flag is set, the call returns `false` and leaves `now` unchanged.

To set the clock once, replace the example values in `let stamp = [2024, 2, 29, 4, 13, 30, 0];` with the desired time and call `ds3231_set(bus, stamp);`. Remove that call before saving a startup program. The setter checks the calendar for 2000–2099, writes all fields in 24-hour mode and clears the stop flag. This driver leaves alarms and time zones to the caller. See the [Analog Devices DS3231 data sheet, pages 11–14](https://www.analog.com/media/en/technical-documentation/data-sheets/ds3231.pdf).

## MCP23017 digital I/O

```rust
mod mcp23017;
let bus = I2c::new(4, 5);
mcp23017_input(bus, 0x20, 0, true);
mcp23017_output(bus, 0x20, 8, false);
mcp23017_set(bus, 0x20, 8, !mcp23017_read(bus, 0x20, 0));
```

Hold RESET high and tie A0–A2 to known levels. All low selects `0x20`, all high selects `0x27`. Wire a switch from GPA0 to ground and an LED with a series resistor from GPB0 to ground. The example enables the input pull-up and copies one button sample to the LED.

Pins 0–7 map to GPA0–GPA7 and 8–15 to GPB0–GPB7. Use pins 7 and 15 for output only. Keep the reset register layout (`BANK=0`) and default input polarity. `mcp23017_output` loads the initial level before enabling output. Subsequent `mcp23017_set` calls update the latch while preserving nearby pins. Use a single writer for these read-modify-write operations. See [Microchip DS20001952D, pin descriptions and register map](https://ww1.microchip.com/downloads/aemDocuments/documents/APID/ProductDocuments/DataSheets/MCP23017-Data-Sheet-DS20001952.pdf).

## PCA9685 PWM

```rust
mod pca9685;
let bus = I2c::new(4, 5);
pca9685_init(bus, 0x40, 200);
pca9685_ticks(bus, 0x40, 0, 1024);
pca9685_ticks(bus, 0x40, 1, 2048);
sleep(1000);
pca9685_ticks(bus, 0x40, 0, 0);
pca9685_ticks(bus, 0x40, 1, 0);
```

Tie A0–A5 low for `0x40`. Supported individual addresses run through `0x77`, excluding the default broadcast address `0x70`. OE is active low. Keep loads disabled until ready, use current-limiting resistors for LEDs and provide a suitable separate supply for high-current loads.

Initialization switches **all 16 outputs off**, selects non-inverted push-pull outputs and sets a shared frequency of 24–1,526 Hz based on the nominal 25 MHz internal oscillator. The actual frequency depends on oscillator tolerance and the integer divider. Channels 0–15 accept 0–4096 ticks. The endpoints force full off and full on. See the [NXP PCA9685 data sheet, sections 7.1 and 7.3](https://www.nxp.com/docs/en/data-sheet/PCA9685.pdf).

## SSD1306 monochrome graphics

```rust
mod ssd1306;
let bus = I2c::new(4, 5);
ssd1306_init(bus, 0x3c);
for page in 0..8 {
    ssd1306_fill(0);
    for x in 0..128 {
        let y = x / 2;
        if y / 8 == page { ssd1306_pixel(x, y % 8, true); }
    }
    ssd1306_show(bus, 0x3c, page);
}
```

Use a 128×64 I²C module with the internal charge pump and onboard reset or a properly driven RESET pin. SA0 selects `0x3c` or `0x3d`. Initialization clears the display. This example draws a diagonal using one 128-column page of working memory. Each page covers eight rows. Use `ssd1306_fill(bits)` for a repeated column pattern, `ssd1306_column(x, bits)` for one byte or `ssd1306_pixel(x, y, on)` for a single point. Columns run from 0 to 127. Local row 0 is bit 0 and row 7 is bit 7. `ssd1306_show` writes the entire page and retains the working buffer. See the [Solomon Systech SSD1306 data sheet, sections 8–10 and charge pump appendix](https://cdn-shop.adafruit.com/datasheets/SSD1306.pdf).

## Debounced button

```rust
mod debounce;
let button = Pin::pull_up(15);
let led = Pin::led();
let mut key = [0; 3];
loop {
    let pressed = debounce_update(key, !button.read(), millis(), 20);
    led.set(pressed);
    sleep(2);
}
```

Wire a normally open switch from GP15 to ground. Use a separate zeroed, mutable three-element array for each button. The initial result is released. Each change must persist across sampled readings for the requested interval in milliseconds, with 0 accepting the change immediately. The function returns the stable level, so a held press stays true. `ticks_diff` handles counter wrap for elapsed times below 2³¹ ms. See [the desktop button example](packages.md#try-a-button-without-hardware) for a test without wiring.
