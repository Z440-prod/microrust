# Two desktop workloads

These are measurements of two interpreters on one Linux x86-64 computer. They describe only the operations below. The Pico 2 W ran microRust hardware checks separately. There is no on-board speed comparison.

| Workload, 20,000 iterations | microRust median µs (min–max) | MicroPython median µs (min–max) | MicroPython time / microRust time |
| --- | ---: | ---: | ---: |
| Integer multiply, XOR and mask | 779 (771–1,357) | 1,062 (1,039–2,160) | 1.36 |
| Call a small function each iteration | 1,051 (1,012–1,865) | 2,678.5 (2,626–4,740) | 2.55 |

All 240 passes returned **63,985** for the mix and **36,993** for the call loop. The [raw observations](desktop.csv) include warm-ups and outliers. For each runtime, exclude the first two passes in each of ten processes, then take the median, minimum and maximum of the remaining 100 samples per workload. The ratio uses unrounded medians.

## Method

The host was an Intel Xeon E5-1650 v3 on Linux. Both executables ran sequentially pinned to logical CPU 3 with the system’s normal frequency policy. Ten pairs of fresh processes alternated which interpreter ran first. The timer inside each program measures just the call to `mix` or `calls`. Parsing, process startup, output and USB are excluded. Timer read overhead remains. The input values fit both small-integer models.

- microRust 0.1.0, Rust 1.99.1, Cargo release profile with LTO. [Script](compute.mr)
- [MicroPython v1.29.0](https://github.com/micropython/micropython/tree/0fd6c573ea815774668bbb16b8e197c8822368b2/ports/unix), standard Unix variant built with GCC 13.3.0, ordinary bytecode. No native or Viper decorators.

The interpreters differ in language features, integer semantics, dispatch and build flags. These timings do not predict GPIO latency, radio behavior, memory efficiency or overall language performance.

## Reproduce

From the repository root, build `cargo build --locked --release`. Build the [MicroPython Unix port](https://github.com/micropython/micropython/blob/v1.29.0/ports/unix/README.md) at the version above and save this companion program as `compare.py`.

```python
from time import ticks_us, ticks_diff

def mix(n):
    acc = 17
    for i in range(n):
        acc = ((acc * 31) ^ i) & 65535
    return acc

def step(n):
    return (n * 7 + 3) & 65535

def calls(n):
    acc = 1
    for i in range(n):
        acc = step(acc)
    return acc

n = 20_000
for _ in range(12):
    start = ticks_us()
    a = mix(n)
    elapsed = ticks_diff(ticks_us(), start)
    print(a)
    print(elapsed)
    start = ticks_us()
    b = calls(n)
    elapsed = ticks_diff(ticks_us(), start)
    print(b)
    print(elapsed)
```

Run each command ten times, alternating the order for each pair. Choose an available logical CPU on your computer. Each line of output from `paste` contains the two results interleaved with their elapsed microseconds.

```sh
taskset -c 3 target/release/microrust run benchmarks/compute.mr | paste - - - -
taskset -c 3 /path/to/ports/unix/build-standard/micropython compare.py | paste - - - -
```

## Firmware size

| Target | UF2 file bytes | Flash span, bytes | Static RAM span, bytes |
| --- | ---: | ---: | ---: |
| Pico | 152,576 | 76,204 | 49,788 |
| Pico 2 | 153,600 | 76,796 | 49,780 |
| Pico 2 W | 697,856 | 348,768 | 67,316 |

Sizes come from the release ELF program headers and converted UF2 files. Flash span ends at the last initialized load byte, including initial RAM data. Static RAM spans from the RAM base through the final statically allocated byte, including alignment. The VM occupies 35,372 bytes within that figure on the tested Arm builds. The Pico 2 W image includes the CYW43439 chip firmware. UF2 adds block headers and padding. Stack high-water marks and peak live RAM were not measured.
