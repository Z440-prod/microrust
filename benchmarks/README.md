# microRust 0.4.0 measurements

These tests compare the desktop interpreters on one Linux x86-64 machine. A separate firmware analysis measures flash and static RAM. The MicroPython comparison ran entirely on the desktop. The desktop timings and process memory cannot establish an on-board advantage over MicroPython.

## Three desktop workloads

| Workload, 20,000 iterations | microRust median µs (min–max) | MicroPython median µs (min–max) | MicroPython time / microRust time |
| --- | ---: | ---: | ---: |
| Multiply, XOR and mask | 772 (765–3,184) | 1,048 (1,033–2,333) | 1.36 |
| Call a small function each iteration | 1,150 (1,144–3,186) | 2,658.5 (2,624–4,851) | 2.31 |
| Rolling average over 16 simulated ADC samples | 2,067.5 (2,045–4,427) | 2,691 (2,660–5,304) | 1.30 |

All 240 passes across both runtimes returned **63,985**, **36,993** and **2,528** respectively. The [raw observations](desktop.csv) include warm-ups and all outliers. For each interpreter, exclude the first two passes in each of ten processes, then take the median, minimum and maximum of the remaining 100 observations per workload. Ratios use unrounded medians.

The host was an Intel Xeon E5-1650 v3 on Linux. Both executables ran sequentially pinned to logical CPU 3 with the system’s normal frequency policy. Ten pairs of fresh processes alternated which interpreter ran first. Clock frequency and system load can vary between runs. The timer inside each program measures just the call to `mix`, `calls` or `rolling`. Parsing, process startup, output and USB are excluded. Timer read overhead remains. The rolling test includes clearing its window and generating the samples.

- microRust 0.4.0, Rust 1.99.1, Cargo release profile with LTO. [Script](compute.mr)
- [MicroPython v1.29.0](https://github.com/micropython/micropython/tree/0fd6c573ea815774668bbb16b8e197c8822368b2/ports/unix), standard Unix variant built with GCC 13.3.0, ordinary bytecode. No native or Viper decorators.

The interpreters differ in language features, integer semantics, dispatch and build flags. These inputs fit both small-integer models. These timings do not predict GPIO latency, radio behavior, parsing time or overall language performance.

## Desktop memory

| Median per process after the workloads | microRust | MicroPython |
| --- | ---: | ---: |
| Resident set (RSS), KiB | 2,658 | 2,306 |
| Proportional set (PSS), KiB | 964 | 728 |
| Private clean + private dirty, KiB | 946 | 716 |

microRust had **230 KiB more private memory** and **352 KiB more total resident memory** at the median. RSS counts all resident shared mappings. PSS apportions shared pages between processes. These figures include the executable, host libraries, runtime and CLI. They measure a snapshot after the work, with no claim about peak RAM or the cost of a single object. The microRust VM itself occupies 61,072 bytes on this host. The [12 snapshots](memory.csv) come from one complete measurement run. A previous attempt stopped when a process was still active at the sampling time. Its partial observations were discarded.

## Reproduce

From the repository root, run `cargo build --locked --release`. Build the [MicroPython Unix port](https://github.com/micropython/micropython/blob/v1.29.0/ports/unix/README.md) at the version above and save this companion program as `compare.py`.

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

window = [0] * 16
def rolling(n):
    for i in range(16):
        window[i] = 0
    total = 0
    for i in range(n):
        k = i & 15
        sample = (i * 37 + 123) & 4095
        total -= window[k]
        window[k] = sample
        total += sample
    return total // 16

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
    start = ticks_us()
    c = rolling(n)
    elapsed = ticks_diff(ticks_us(), start)
    print(c)
    print(elapsed)
```

Run each command ten times, alternating the order for each pair. Choose an available logical CPU on your computer. Each row from `paste` contains the three results interleaved with their elapsed microseconds.

```sh
taskset -c 3 target/release/microrust run benchmarks/compute.mr | paste - - - - - -
taskset -c 3 /path/to/ports/unix/build-standard/micropython compare.py | paste - - - - - -
```

For the memory test, make separate copies of the programs. Append `sleep(850);` to the microRust file and append `from time import sleep_ms` followed by `sleep_ms(850)` to the Python file. Use the same CPU and six alternating pairs. Start one process at a time with standard output piped. At 450 ms after launch, check that the process is sleeping, then record `Rss`, `Pss`, `Private_Clean` and `Private_Dirty` from `/proc/PID/smaps_rollup`. Let each run finish and check its answers. Here is a shell example for one process. Adjust the sampling time and sleep duration together if the workloads take longer on your machine.

```sh
taskset -c 3 target/release/microrust run memtest.mr > results.txt &
pid=$!
sleep 0.45
grep '^State:' "/proc/$pid/status"
grep -E '^(Rss|Pss|Private_Clean|Private_Dirty):' "/proc/$pid/smaps_rollup"
wait "$pid"
paste - - - - - - < results.txt
```

## Pico 2 W filter timing

The [on-board program](../examples/monitor/batches.mr) ran on a physical Pico 2 W using the microRust 0.4.0 image at 150 MHz. Each of 32 batches generated 1,000 deterministic 12-bit samples, checked their range and updated a 16-sample rolling average. Every batch returned 2,248 and a window sum of 35,976. The median time was **23,197.5 µs** per batch, ranging from **23,178 to 23,373 µs**. All [32 readings](pico2w.csv) are included without warm-up exclusions.

Reproduce it with `microrust send examples/monitor/batches.mr` from the 0.4.0 source checkout. The timer includes sample generation and the filter calls. Real ADC conversion, the final result assertions and USB printing are outside the timed region. The same board previously took [27,873 µs per batch on microRust 0.3.0](https://github.com/Z440-prod/microrust/blob/b3873ac51f506d0c9aebecd55e708558efce420c/benchmarks/README.md#pico-2-w-filter-timing). The 0.4.0 median was 16.8% lower in this workload. The firmware and build profiles changed together. MicroPython was never installed for the comparison.

## Firmware size

| Target | UF2 file bytes | Flash span, bytes | Static RAM, bytes | Static RAM in 0.3.0, bytes |
| --- | ---: | ---: | ---: | ---: |
| Pico | 439,296 | 219,400 | 84,716 | 40,756 |
| Pico 2 | 418,816 | 209,388 | 84,708 | 40,748 |
| Pico 2 W | 1,017,344 | 508,540 | 105,624 | 58,292 |

The 0.4.0 [firmware profile](../Cargo.toml) optimizes the interpreter for speed and the rest of the firmware for size, with link-time optimization enabled. On Pico 2 W, the new flash span exceeds [0.3.0](https://github.com/Z440-prod/microrust/blob/b3873ac51f506d0c9aebecd55e708558efce420c/benchmarks/README.md#firmware-size) by **2,104 bytes**. The static RAM span grew by **47,332 bytes**. That is a real increase. The VM reserves 60,716 bytes on Arm, up from 29,632, and the console now accepts 16,128 bytes of source instead of 3,840. Pico 2 W also reserves space for the network stack. The [instruction format](../src/code.rs) uses four bytes per instruction plus a four-byte source location and a separate pool for wide literals.

Sizes come from release ELF program headers and converted UF2 files. After each [board build](../docs/boards.md#build-from-source), inspect `readelf -lW target/$target/firmware/microrust-pico`. Flash span ends at the last initialized load byte including initial RAM data. For nonempty LOAD segments use the highest physical address plus file size, minus `0x10000000`. For RAM take the highest RAM virtual address plus memory size, minus `0x20000000`. This includes alignment and the fixed VM allocation. UF2 adds block headers and padding. The Pico 2 W image includes the CYW43439 chip firmware. Physical stack high-water marks and peak live RAM were not measured.

## Emulated stack use

These observations use the **original Pico RP2040 firmware** in the [emulator harness described in the verification record](../docs/verification.md#pico-in-an-emulator). They are separate from physical Pico 2 W timings. After the USB handshake, the harness sampled the main core’s stack pointer after each emulated instruction from the beginning of each upload until the next prompt. Each transfer used the release UF2 with its normal compiler and USB protocol. The starting stack address from the image is `0x20042000`.

| Submitted program | Expanded source bytes | Lowest observed SP | Stack distance, bytes |
| --- | ---: | --- | ---: |
| [Math](../tests/board/math.mr) | 1,087 | `0x200402ec` | 7,444 |
| [Messages](../tests/board/messages.mr) | 1,817 | `0x2003fcd0` | 9,008 |
| [Samples](../tests/board/samples.mr) | 1,340 | `0x200402bc` | 7,492 |
| [Clocks](../tests/board/clock.mr) | 496 | `0x2004037c` | 7,300 |
| [Signal processing](../tests/board/ports.mr) | 364 | `0x20040308` | 7,416 |
| [Offline networking](../tests/board/network.mr) | 730 | `0x200403e0` | 7,200 |
| [Records](../tests/board/records.mr) | 1,225 | `0x200402b8` | 7,496 |
| [Control flow](../tests/board/control.mr) | 938 | `0x200403b4` | 7,244 |
| [Telemetry](../examples/telemetry.mr) | 752 | `0x20040078` | 8,072 |
| [Bosch sensor demo](../examples/environment/demo.mr) | 3,293 | `0x20040380` | 7,296 |
| Padded program with a 1,024-element array | 16,128 | `0x20040360` | 7,328 |

The largest stack distance in this set was **9,008 bytes**. Adding the 84,716-byte static span gives 93,724 bytes for that modeled run. The stack pointer can reserve unwritten space. The measurement excludes startup, other application paths and unmodeled hardware activity. It is neither a worst-case bound nor a comparison to another interpreter.
