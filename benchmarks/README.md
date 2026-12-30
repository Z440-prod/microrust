# microRust 0.3.0 measurements

These tests compare the desktop interpreters on one Linux x86-64 machine. A separate firmware analysis measures flash and static RAM. The MicroPython comparison ran entirely on the desktop. The desktop timings and process memory cannot establish an on-board advantage over MicroPython.

## Three desktop workloads

| Workload, 20,000 iterations | microRust median µs (min–max) | MicroPython median µs (min–max) | MicroPython time / microRust time |
| --- | ---: | ---: | ---: |
| Multiply, XOR and mask | 743 (732–1,395) | 1,058.5 (1,032–2,230) | 1.42 |
| Call a small function each iteration | 1,104 (1,080–2,131) | 2,686.5 (2,625–4,179) | 2.43 |
| Rolling average over 16 simulated ADC samples | 2,229.5 (2,185–3,551) | 2,723 (2,665–3,990) | 1.22 |

All 240 passes across both runtimes returned **63,985**, **36,993** and **2,528** respectively. The [raw observations](desktop.csv) include warm-ups and all outliers. For each interpreter, exclude the first two passes in each of ten processes, then take the median, minimum and maximum of the remaining 100 observations per workload. Ratios use unrounded medians.

The host was an Intel Xeon E5-1650 v3 on Linux. Both executables ran sequentially pinned to logical CPU 3 with the system’s normal frequency policy. Ten pairs of fresh processes alternated which interpreter ran first. Clock frequency and system load can vary between runs. The timer inside each program measures just the call to `mix`, `calls` or `rolling`. Parsing, process startup, output and USB are excluded. Timer read overhead remains. The rolling test includes clearing its window and generating the samples.

- microRust 0.3.0, Rust 1.99.1, Cargo release profile with LTO. [Script](compute.mr)
- [MicroPython v1.29.0](https://github.com/micropython/micropython/tree/0fd6c573ea815774668bbb16b8e197c8822368b2/ports/unix), standard Unix variant built with GCC 13.3.0, ordinary bytecode. No native or Viper decorators.

The interpreters differ in language features, integer semantics, dispatch and build flags. These inputs fit both small-integer models. These timings do not predict GPIO latency, radio behavior, parsing time or overall language performance.

## Desktop memory

| Median per process after the workloads | microRust | MicroPython |
| --- | ---: | ---: |
| Resident set (RSS), KiB | 2,490 | 2,312 |
| Proportional set (PSS), KiB | 797 | 726 |
| Private clean + private dirty, KiB | 782 | 714 |

microRust had **68 KiB more private memory** and **178 KiB more total resident memory** at the median. RSS counts all resident shared mappings. PSS apportions shared pages between processes. These figures include the executable, host libraries, runtime and CLI. They measure a snapshot after the work, with no claim about peak RAM or the cost of a single object. The microRust VM itself occupies 30,584 bytes on this host. See the [12 snapshots](memory.csv).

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

The [on-board program](../examples/monitor/batches.mr) ran on a physical Pico 2 W using the published microRust 0.3.0 image at 150 MHz. Each of 32 batches generated 1,000 deterministic 12-bit samples, checked their range and updated a 16-sample rolling average. Every batch returned 2,248 and a window sum of 35,976. The median time was **27,873 µs** per batch, ranging from **27,833 to 27,977 µs**. All [32 readings](pico2w.csv) are included without warm-up exclusions.

Reproduce it with `microrust send examples/monitor/batches.mr` from the main-branch source checkout. The timer includes sample generation and the filter calls. Real ADC conversion, the final result assertions and USB printing are outside the timed region. The same board ran only microRust. This test makes no speed comparison with another firmware.

## Firmware size

| Target | UF2 file bytes | Flash span, bytes | Static RAM, bytes | Static RAM in 0.2.0, bytes |
| --- | ---: | ---: | ---: | ---: |
| Pico | 470,528 | 235,016 | 40,756 | 40,436 |
| Pico 2 | 469,504 | 234,732 | 40,748 | 40,428 |
| Pico 2 W | 1,013,248 | 506,436 | 58,292 | 58,132 |

On Pico 2 W, the 0.3.0 standard library and bus support bring the static RAM span up by **160 bytes** (0.28%) compared with 0.2.0. The Arm VM occupies 29,632 bytes, up from 29,628. The flash span grew by 92,436 bytes. The [instruction format](../src/code.rs) packs each instruction into four bytes and each source location into three, with a separate pool for wide literals. See the [0.2.0 measurements](https://github.com/Z440-prod/microrust/blob/v0.2.0/benchmarks/README.md#firmware-size) and [verification record](../docs/verification.md).

Sizes come from release ELF program headers and converted UF2 files. After each [board build](../docs/boards.md#build-from-source), inspect `readelf -lW target/$target/release/microrust-pico`. Flash span ends at the last initialized load byte including initial RAM data. For nonempty LOAD segments use the highest physical address plus file size, minus `0x10000000`. For RAM take the highest RAM virtual address plus memory size, minus `0x20000000`. This includes alignment and the fixed VM allocation. UF2 adds block headers and padding. The Pico 2 W image includes the CYW43439 chip firmware. Physical stack high-water marks and peak live RAM were not measured.

## Emulated stack use

These observations use the **original Pico RP2040 firmware** in the [emulator harness described in the verification record](../docs/verification.md#pico-in-an-emulator). They are separate from physical Pico 2 W timings. After the USB handshake, the harness sampled the main core’s stack pointer after each emulated instruction from the beginning of each upload until the next prompt. Each transfer used the release UF2 with its normal compiler and USB protocol. The starting stack address from the image is `0x20042000`.

| Submitted program | Expanded source bytes | Lowest observed SP | Stack distance, bytes |
| --- | ---: | --- | ---: |
| [Math](../tests/board/math.mr) | 1,087 | `0x20040be8` | 5,144 |
| [Messages](../tests/board/messages.mr) | 1,817 | `0x20040598` | 6,760 |
| [Samples](../tests/board/samples.mr) | 1,340 | `0x20040b94` | 5,228 |
| [Clocks](../tests/board/clock.mr) | 496 | `0x20040c6c` | 5,012 |
| [Telemetry](../examples/telemetry.mr) | 752 | `0x20040960` | 5,792 |
| [Bosch sensor demo](../examples/environment/demo.mr) | 3,293 | `0x20040c70` | 5,008 |

The largest stack distance in this set was **6,760 bytes**. Adding the 40,756-byte static span gives 47,516 bytes for that modeled run. The stack pointer can reserve unwritten space. The measurement excludes startup, other application paths and unmodeled hardware activity. It is neither a worst-case bound nor a comparison to another interpreter.
