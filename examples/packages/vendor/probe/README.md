# probe 1.1.0

This package requires `adc_scale` 1.0.0. Call `probe::measure(Adc::temp(), 3300)` on a Pico or `probe::Sample::from_code(2048, 3300)` on any target. Use the same input conventions as `adc_scale`, a 12-bit raw code and a reference in millivolts.

`sample.millivolts` contains a nominal voltage. `sample.band()` returns `probe::Band::Low` for code 0, `High` for code 4095 and `InRange` for every other valid code. A rail reading alone cannot diagnose a sensor fault. Test with `microrust test` in this folder.

Licensed under [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0).
