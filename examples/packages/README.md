# From an ADC reading to JSON

This application consumes two ordinary source packages. It runs on a desktop or a Pico without rewiring. The [probe package](vendor/probe/) exposes a typed sample and a range indicator. It delegates the conversion to [adc_scale](vendor/adc_scale/). The [monitor](monitor.mr) uses the built-in Rust `signal` filter and produces a single line of JSON.

Run these commands from the repository root or extracted Linux bundle with `microrust` on your path.

```sh
microrust libs ./examples/packages/vendor/probe
microrust test examples/packages/vendor/adc_scale
microrust test examples/packages/vendor/probe
microrust run examples/packages/main.mr
microrust run examples/packages/monitor.mr
microrust bundle examples/packages/monitor.mr monitor-bundle.mr
microrust run monitor-bundle.mr
```

The first program converts a fixed 12-bit code to `1650` mV. Without an ADC, the monitor uses the same fixed input and produces the following output.

```json
{"source":"simulated","millivolts":1650,"range":"normal","radio":false}
```

With a [prepared board](../../docs/boards.md), run `microrust send monitor-bundle.mr`. The chip temperature sensor provides an analog voltage. `millivolts` is a filtered estimate using a nominal 3,300 mV reference. `range` describes the last raw code. `radio` indicates driver availability without joining a network. An ADC error selects the test input and changes `source` to `simulated`. Check that field before using a reading. For a reading with no fallback, run `microrust send examples/packages/onboard.mr`.

## Reuse the packages

```sh
microrust init meter
microrust add ./examples/packages/vendor/probe meter
microrust test meter/vendor/adc_scale
microrust test meter/vendor/probe
```

Replace `meter/main.mr` with this program and run `microrust run meter/main.mr`.

```microrust
use probe;
let sample = probe::Sample::from_code(1024, 3300);
assert(sample.band() == probe::Band::InRange);
print(sample.millivolts);
```

The result is `825`. Both pinned packages are under `meter/vendor/`. The [library guide](../../docs/packages.md) explains how to release your own package and include tests, licensing and documentation. These examples use [Apache-2.0](../../LICENSE).
