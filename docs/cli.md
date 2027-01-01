# microRust on your computer

## Run a first project

Start in a directory where you want to keep your projects. The commands below assume `microrust` is on your path. From a source checkout, use `cargo run --locked --` in its place.

```sh
microrust init lights
microrust check lights/main.mr
microrust run lights/main.mr
```

`init` creates a new directory containing `main.mr` and `blink.mr`. It refuses an existing path, including an empty directory. The starter flashes the simulated LED three times, leaves it off and prints `Hello, microRust!`.

`check` compiles the entire program without performing any hardware actions. Some errors depend on the input or the device and appear only when the program runs. For example, a division by zero inside a helper points back to its own file.

```text
error: lights/math.mr:2:6: division by zero
  |   42 / n
  |      ^
  help: Check that the divisor is nonzero first.
```

The desktop simulates digital pin levels and reports LED, GPIO and PWM changes on standard error. Program output goes to standard output. ADC readings, board clock queries and real I²C, SPI and UART transfers require hardware. The simulator checks pin conflicts for these buses and PWM.

## Find a library

```sh
microrust libs
microrust libs json
microrust libs debounce
microrust add debounce lights
```

Call [native functions](stdlib.md) directly, such as `json::quote("ready")`. The last command copies `debounce.mr` into `lights`. It leaves `main.mr` unchanged. To use the helper, add `mod debounce;` on its own line. [The library guide](packages.md) includes a runnable button example and explains how to add a local file.

## Create and test a library

```sh
microrust init --lib sensor
microrust test sensor
microrust libs ./sensor
microrust add ./sensor lights
microrust test lights/vendor/sensor
```

The starter library includes a manifest, source, a test and a README. `libs ./sensor` compiles the package and lists its public interface. `add ./sensor lights` copies the package and its pinned dependencies into `lights/vendor/`. To call the installed function, put `use sensor;` on its own line before `print(sensor::scale(21));` in `lights/main.mr`. It prints `42`.

`microrust test [DIR]` runs `test.mr` and `test_*.mr` in the selected directory, or the current one if omitted. Each test file starts with a fresh desktop session. A failed assertion names its source file and line and stops the command with a nonzero exit status. See [publishing a source package](packages.md#share-a-release) and [porting Rust crates](native.md).

## Export one source file

```sh
microrust bundle examples/packages/monitor.mr monitor-bundle.mr
microrust run monitor-bundle.mr
```

Run these commands from the repository root or the extracted CLI folder. `bundle` resolves imports and versions, checks the combined program without executing it and writes a new UTF-8 file. It refuses to overwrite an existing destination. The output works with `run`, `send` and `save` on its own. It includes the source of the imported libraries. Check the contents for private data and include any required notices when distributing it. Keep the original project for future edits and file-level diagnostics.

## Reuse a helper

The starter's `main.mr` uses a function defined in the neighboring `blink.mr`.

```rust
mod blink;

flash(3);
print("Hello, microRust!");
```

Put each `mod name;` on its own line at the top level, before using that file's definitions. A trailing `//` comment is fine. The CLI inserts the contents of `name.mr` at the first declaration. The files share one scope, so call `flash(3)` directly. Top-level statements in a helper run where it is first inserted.

Helpers can include other helpers from the same directory. Repeated references load a file once. The CLI rejects cycles, missing files, paths and symbolic links in imports. Use up to 32 ASCII letters, digits or underscores for the name and start with a letter or underscore.

For a helper with private implementation details, use `use name;` and call its public functions as `name::function()`. This imports either a sibling `name.mr` or a package in `vendor/name/`. The CLI rejects ambiguous imports and mixing both import styles for one file.

`check`, `run`, `bundle`, `send` and `save` all expand the same source. Keep a project within 64 source files including the entry file. Each file and the combined source must fit the board's 16,128-byte submission limit, including whitespace, comments and generated module wrappers. The CLI reports errors from the combined program against the original file and line.

## Run on a board

First follow the [backup and installation guide](boards.md). Opening a console interrupts the current script. On Linux, with exactly one microRust console connected, run the following command.

```sh
microrust send lights/main.mr
```

`send` runs the project once from RAM. Use `microrust save lights/main.mr` only when you want to replace the saved startup program. It runs on the next boot or when you enter `:run` on the board. The saved source already contains all helpers. Editing a local file does not change it until you save again.

Linux discovery reads USB metadata from `/sys/class/tty` and looks for a `ttyACM` port with vendor and product IDs `c0de:cafe` and product name `microRust USB console`. It never sends commands to candidate ports to identify them. If several boards match, choose a port from the error message. On other platforms, always specify the port.

```sh
microrust send /dev/ttyACM0 lights/main.mr
microrust repl /dev/ttyACM0
```

Replace `/dev/ttyACM0` with the correct device, such as `COM4` on Windows. The client sends Ctrl-C when it opens that port. Confirm the target before using an explicit path.

## Work interactively

Start `microrust` alone for the local prompt or `microrust repl` for the board. Try `let led = Pin::led();` followed by `led.toggle();` and `led.read()`. Enter `led.off();` to leave the LED off.

Use `:help` for available commands, `:mem` to see session storage, Ctrl-C to stop a running loop, `:reset` for a fresh session and `:quit` to close the client. The board also accepts `:info`, `:show`, `:run` and `:unsave`. The prompt accepts [microRust language](language.md) statements and inline modules. File imports such as `mod blink;` and `use sensor;` belong in a file processed by the CLI.
