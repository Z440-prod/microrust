# Find, build and share libraries

| What you have | How to use it |
| --- | --- |
| [Native function](stdlib.md) | Call `math::sqrt(9.0)` directly, including at the prompt. |
| Bundled driver or a helper with shared names | Run `microrust add debounce app`, then put `mod debounce;` in a project file. |
| File with public and private definitions | Put `sensor.mr` beside `main.mr` and write `use sensor;`. |
| Versioned source package | Run `microrust add ./sensor app`, then write `use sensor;`. |
| Rust crate to run inside the interpreter | See the [native porting guide](native.md) for the bindings and build steps. |

`microrust libs` lists native functions by namespace and the **17 bundled modules**. Try `microrust libs math` or `microrust libs debounce` for signatures. The CLI includes editable [source files](../libraries/) for [I²C devices and buttons](drivers.md) and [SPI displays, sensors and UART lines](serial-drivers.md). The [Bosch sensor module](../examples/environment/) ships alongside its simulator and supports both BME280 and BMP280.

## Build your first package

From a fresh working directory, run the following commands.

```sh
microrust init --lib sensor
microrust test sensor
microrust libs ./sensor
microrust init app
microrust add ./sensor app
microrust test app/vendor/sensor
```

`init --lib` creates `sensor/microrust.pkg`, `sensor/sensor.mr`, `sensor/test.mr` and `sensor/README.md`. The starter exports `scale` and keeps its helper `double` private. `libs ./sensor` compiles the package and lists its version, dependencies, public functions, constants, fields, variants and methods. It skips implementation bodies. A path beginning with `./` selects a local directory even when a bundled driver has the same name.

Replace `app/main.mr` with this program.

```microrust
use sensor;

print(sensor::scale(21));
```

Run `microrust check app/main.mr` and `microrust run app/main.mr`. The program prints `42`. Calling `sensor::double(21)` produces a compile error. After [installing compatible firmware](boards.md), run `microrust send app/main.mr` to try the same program in RAM on a Pico.

### Names and visibility

The CLI loads `use sensor;` from either a sibling `sensor.mr` or `vendor/sensor/`. Choose one location. It rejects ambiguous names, cycles and attempts to import the same file with both `mod` and `use`. Write each import on its own line at the top level, before using that module. A trailing `//` comment is fine.

Each `use` file becomes one module. Define functions, scalar constants, structs, enums and methods there. Mark the API with `pub`. Struct fields and methods each need their own `pub` to be available to clients. A public enum exports its variants. Refer to earlier definitions inside the same module by their short names. Import other modules with `use`. Put executable setup in a function so the caller decides when to initialize hardware.

## Pin dependencies

The [probe example](../examples/packages/) consists of two packages and three programs. Its [manifest](../examples/packages/vendor/probe/microrust.pkg) pins the conversion package to an exact release.

```text
package probe 1.1.0
requires adc_scale 1.0.0
```

Start a manifest with `package NAME X.Y.Z`. For each dependency, add one `requires NAME X.Y.Z` line and a matching `use NAME;` in your source. The CLI checks pins throughout the dependency tree. Versions contain three unsigned 32-bit decimal numbers without leading zeroes, ranges or suffixes. Blank lines and `#` comments are allowed. Names contain 1–32 ASCII letters, digits or underscores and start with a letter or underscore. Avoid reserved words and built-in namespaces. The package name `test` is reserved.

When developing `probe`, keep `probe.mr` beside `microrust.pkg`. Run `microrust add ./adc_scale probe` to install its dependency in `probe/vendor/adc_scale/`. A consumer running `microrust add ./probe app` gets both packages as peers under `app/vendor/`. The CLI loads each dependency once. A version conflict stops installation before any new files are written.

Run the included example from the source checkout or CLI bundle.

```sh
microrust libs ./examples/packages/vendor/probe
microrust test examples/packages/vendor/adc_scale
microrust test examples/packages/vendor/probe
microrust run examples/packages/main.mr
microrust check examples/packages/onboard.mr
microrust run examples/packages/monitor.mr
```

[main.mr](../examples/packages/main.mr) passes a known ADC code to `probe::Sample::from_code(2048, 3300)`. The public `millivolts` field is `1650`. The `band()` method reports `probe::Band::InRange`. The raw sample stays private. [onboard.mr](../examples/packages/onboard.mr) uses `Adc::temp()` to measure the chip's internal temperature sensor input. It prints nominal millivolts, rounded to the nearest millivolt using 4,096 steps and a 3,300 mV reference. For this hardware example, run `microrust send examples/packages/onboard.mr`.

[monitor.mr](../examples/packages/monitor.mr) uses both packages, matches an enum, calls a native Rust filter and emits JSON. On the desktop the ADC call fails and the handler selects the known test input. The output labels the source `simulated`. On a working Pico ADC it reports `adc`. The `radio` field checks driver availability without connecting to a network.

## Test a release

Use `microrust test [DIR]` for applications and libraries. It finds up to 64 regular files named `test.mr` or `test_*.mr` directly in the chosen directory. Use valid module names for their stems. Each package test must import the package with `use NAME;`. Keep tests self-contained or use the package's dependencies so they travel with the source.

The CLI runs files in sorted order with fresh VM and simulated pin state for each one. `assert(false)` stops the run and reports a file, line and column. The command also fails when no tests are found. Run a dependency's tests separately. The [probe tests](../examples/packages/vendor/probe/test_limits.mr) cover both limits without accessing hardware. The [conversion test](../examples/packages/vendor/adc_scale/test.mr) checks every 12-bit code against `machine::adc_uv`. Use `check` for code requiring a real peripheral, then verify it on the target board.

## Share a release

1. Set the version in `microrust.pkg`. Include usage, wiring, units, hardware assumptions and license terms. Keep secrets and private test data out of package files.
2. Run `microrust test` in the package directory. Install the package in a clean app, inspect `microrust libs ./app/vendor/NAME` and rerun `microrust test app/vendor/NAME`.
3. To distribute a complete application instead, [export a single file](cli.md#export-one-source-file) with `microrust bundle app/main.mr demo.mr`.
4. For a reusable library, distribute the source directory with its `vendor/` dependencies. Review the files before publishing. The CLI works offline and takes local paths. It has no registry or download step.

`add` compiles the library without running it or its tests. For each package it copies the manifest, `NAME.mr`, test files and, when present, `README.md`, `LICENSE`, `LICENSE.txt`, `NOTICE` and `NOTICE.txt`. Documentation and notices may each be up to 512 KiB. These files must be regular UTF-8 files. Other files are left out. Imported package directories and files cannot be symbolic links.

`add` never overwrites an existing file or edits the application or its manifest. An identical package can be added again. A different copy, even with the same version, fails. Keep installed sources in version control. To upgrade, try the new package in a clean directory, update dependent pins and review the diff before replacing your previous copy. Pins check version strings. They cannot authenticate the publisher.

## Try a button without hardware

```sh
microrust init buttons
microrust add debounce buttons
```

Replace `buttons/main.mr` with this program. It samples a pressed button twice, 20 milliseconds apart.

```rust
mod debounce;

let mut key = [0; 3];
print(debounce_update(key, true, 0, 20));
print(debounce_update(key, true, 20, 20));
```

Run `microrust check buttons/main.mr` followed by `microrust run buttons/main.mr`. The first call prints `false`. The second prints `true` because the input has held its new value for the required interval.

## Share your own module

Save this helper in `scale.mr` alongside the `buttons` directory.

```rust
fn scale_double(n: i32) -> i32 { n * 2 }
```

Run `microrust add ./scale.mr buttons`. Put `mod scale;` on its own line in `buttons/main.mr` before calling `print(scale_double(21));`. It prints `42`. Files imported with `mod` [share one scope](cli.md#reuse-a-helper), so give their functions distinct names.

`add FILE.mr [DIR]` copies only the specified local file into an existing directory. Omit `DIR` to use the current directory. Use a valid module name and a regular UTF-8 source file. Add any sibling modules separately. Review the source before running it because top-level statements in a `mod` file execute on import.

## Project limits

Each source file and the combined program must fit in 16,128 UTF-8 bytes including comments, whitespace and generated wrappers. The CLI expands at most 64 source files. The [language limits](language.md#runtime-boundaries) also apply to the combined program. `check`, `run`, `bundle`, `send` and `save` expand the same source and map diagnostics back to the original files. The board receives the combined program. Test files, manifests and documentation stay on the host unless explicitly included as source.
