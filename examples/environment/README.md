# BME280 and BMP280 environmental readings

This project works with the released microRust 0.3.0 CLI and firmware. It is an additional [local source module](../../docs/packages.md#share-your-own-module) in the repository. The 16 drivers embedded in the 0.3.0 CLI are unchanged.

## Try it without hardware

From the repository root, with `microrust` on your path, run the following.

```sh
microrust run examples/environment/demo.mr
microrust check examples/environment/main.mr
```

The demo decodes synthetic factory trim and sample registers. Expect approximately **25.0825 °C**, **100653.25 Pa** and **50.7268% RH**. The second command compiles the hardware program without sending anything to a board.

## Read a device

Use a compatible 3.3 V I²C breakout. Disconnect power before wiring. Connect GP4 to SDA, GP5 to SCL and common ground. Verify the voltage, 3.3 V pull-ups and I²C mode selection for your module. Set SDO low for `0x76` or high for `0x77` and change the address in [main.mr](main.mr) accordingly. See [bus connections](../../docs/buses.md#i²c) and the [Bosch BME280](https://www.bosch-sensortec.com/media/boschsensortec/downloads/datasheets/bst-bme280-ds002.pdf) and [BMP280](https://www.bosch-sensortec.com/media/boschsensortec/downloads/datasheets/bst-bmp280-ds001.pdf) datasheets.

Start with an idle sensor in sleep mode. Run `microrust send examples/environment/main.mr` once. It checks the chip ID and status, reads the device’s calibration values, requests a forced measurement with 1× oversampling and returns one JSON object. The display units are degrees Celsius and pascals. Only the BME280 reports relative humidity.

## Reuse the driver

```sh
microrust add examples/environment/bme280.mr my-project
```

Add `mod bme280;` to the top of your application and follow the [main example](main.mr). `bme280_read(bus, addr)` returns `true` for the humidity-capable BME280 (ID `0x60`) and `false` for a valid BMP280 reading (ID `0x58`). A bus error, wrong chip, busy sensor, invalid calibration divisor or skipped measurement stops the program. Read `bme280_celsius()` and `bme280_pa()` after success. Call `bme280_humidity()` only when the result was `true`.

The module keeps one reading. Use it before reading another device. It uses single-precision calculations derived from the sensor compensation equations. The [transaction tests](../../tests/drivers.rs) and simulated I²C endpoints check the register layout and sample conversion. Physical devices, environmental accuracy, and the behavior of third-party breakouts still need testing.
