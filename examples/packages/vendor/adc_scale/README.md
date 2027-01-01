# adc_scale 1.0.0

`adc_scale::millivolts(raw, reference_mv)` converts a 12-bit ADC reading to nominal millivolts. It rounds `raw * reference_mv / 4096` to the nearest integer with half steps rounded up. Valid codes are 0 through `adc_scale::MAX_CODE` (4095) and the reference must be 1 through 5,000 mV. Invalid inputs trigger an assertion.

`microrust test` in this folder checks all 4,096 codes at a reference of 3,300 mV. The function performs no hardware I/O. Use a measured reference for calibrated data.

Licensed under [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0).
