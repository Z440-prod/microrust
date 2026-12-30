# Find and install libraries

```sh
microrust libs
microrust libs math
microrust libs debounce
```

`libs` lists the libraries shipped with this CLI. Give it a name to see function signatures. [Native namespaces](stdlib.md) are ready to call in a script or at the prompt. For example, `math::sqrt(9.0)` returns `3.0`.

The **16 bundled modules** are editable [microRust source files](../libraries/). The CLI includes them in the executable, so you can copy one into a project offline. See the guides for [I²C devices and buttons](drivers.md) and [SPI displays, sensors and UART lines](serial-drivers.md).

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

```sh
microrust check buttons/main.mr
microrust run buttons/main.mr
```

The first call prints `false`. The second prints `true` because the input has held its new value for the required interval.

## Share your own module

Save a helper in `scale.mr` alongside the `buttons` directory.

```rust
fn scale_double(n: i32) -> i32 { n * 2 }
```

Run `microrust add ./scale.mr buttons`. Put `mod scale;` on its own line in `buttons/main.mr` before calling `print(scale_double(21));`. It prints `42`. Imported files [share one scope](cli.md#reuse-a-helper), so give your functions distinct names.

- `add NAME [DIR]` copies a bundled module. `add FILE.mr [DIR]` copies the specified local file, even if its name matches a bundled module. Omit `DIR` to use the current directory.
- Use an existing directory and a regular UTF-8 file. Neither may be a symbolic link. The filename before `.mr` must start with an ASCII letter or underscore and contain up to 32 ASCII letters, digits or underscores.
- `add` never overwrites a file, changes `main.mr`, downloads code or runs the module. It copies only the named file. Add any sibling modules separately. Review the source before running it because top-level statements execute on import.
- Check the complete project with `microrust check FILE`. Each file and the combined source must fit in 3,840 bytes including comments and whitespace. `send` and `save` include imported source automatically.
