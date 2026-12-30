# How MicroPython runs on the Pico family

MicroPython puts the compiler, the code that runs programs and the hardware drivers on the Pico. You can try a line over USB without rebuilding the firmware. That feedback loop is the key behavior to carry into microRust.

These findings use [MicroPython v1.29.0](https://github.com/micropython/micropython/releases/tag/v1.29.0) and its [Pico 2 W firmware listing](https://micropython.org/download/RPI_PICO2_W/). A board in BOOTSEL mode still needs a separate check to identify its installed software.

## How a command reaches the LED

Imagine you have already set up the onboard LED. At the MicroPython prompt you type `led.toggle()`. The next prompt appears after the command runs or reports an error.

1. **Receive the line.** The USB serial driver buffers incoming bytes. The interactive prompt, often called a REPL, collects a command and waits for more input if it is incomplete. A separate raw mode lets programs send code and read results. [USB serial driver](https://github.com/micropython/micropython/blob/v1.29.0/shared/tinyusb/mp_usbd_cdc.c#L69-L93) · [Interactive and raw modes](https://docs.micropython.org/en/v1.29.0/reference/repl.html)
2. **Read the source.** A lexer splits the input into names, punctuation and other tokens. A parser checks the grammar and builds a tree. The same execution path can accept a command, a file or a stream. [Execution entry point](https://github.com/micropython/micropython/blob/v1.29.0/shared/runtime/pyexec.c#L59-L140)
3. **Compile it.** Four passes determine which names belong to which scope, how much stack space the code needs, how many bytes the instructions take, then write the instructions. The usual output is bytecode, a compact set of instructions for a virtual machine. [Compiler passes](https://docs.micropython.org/en/v1.29.0/develop/compiler.html#compiler-passes)
4. **Run it.** The virtual machine finds the object named `led`, looks up its method and calls it. It keeps temporary values on a stack. On an error it can add a file and line number to the traceback. [Virtual machine](https://github.com/micropython/micropython/blob/v1.29.0/py/vm.c) · [Runtime operations](https://github.com/micropython/micropython/blob/v1.29.0/py/runtime.c)
5. **Change the output.** The Pico port calls its driver for a normal pin or an external pin. On Pico 2 W, toggling the LED goes through the wireless chip. [Pin implementation](https://github.com/micropython/micropython/blob/v1.29.0/ports/rp2/machine_pin.c#L340-L393)

A pasted block and a stream of individual commands have different effects. A whole block can fail a syntax check before it runs. A later error cannot undo a pin change from an earlier command. MicroPython’s [raw paste protocol](https://docs.micropython.org/en/v1.29.0/reference/repl.html#raw-mode-and-raw-paste-mode) also lets a computer pace a transfer as the board takes input.

### Looking at one compiled function

We compiled the following example on Linux with [mpy-cross v1.29.0](https://github.com/micropython/micropython/tree/v1.29.0/mpy-cross) and decoded it with the matching [mpy-tool](https://github.com/micropython/micropython/blob/v1.29.0/tools/mpy-tool.py). From a MicroPython source checkout, run these commands after building the cross-compiler.

```sh
printf 'def flip(led):\n    led.toggle()\n' > trace.py
mpy-cross/build/mpy-cross trace.py
python3 tools/mpy-tool.py -d trace.mpy
```

In the resulting `.mpy` v6.3 file, the module creates the function and binds its name. The function itself has a 13-byte raw bytecode record including the prelude and line information. These are its six operations.

| Instruction | Effect |
| --- | --- |
| `LOAD_FAST 0` | Put the argument on the stack |
| `LOAD_METHOD toggle` | Resolve the method on that object |
| `CALL_METHOD 0` | Call it without extra arguments |
| `POP_TOP` | Discard the result |
| `LOAD_CONST_NONE` | Put the implicit return value on the stack |
| `RETURN_VALUE` | Return to the caller |

In microRust, `fn flip(led: Output) { led.toggle(); }` lets the [compiler](../src/compiler.rs) check a known argument type and select a built-in operation directly. The [VM](../src/vm.rs) yields a write request to the board. The [driver](../firmware/src/board.rs) handles the physical pin or CYW43. This saves a dynamic method lookup, at the cost of a fixed set of methods. Measuring the performance effect requires a separate timed workload.

## From power-on to a saved program

The [RP2 startup code](https://github.com/micropython/micropython/blob/v1.29.0/ports/rp2/main.c#L137-L288) sets up the hardware and memory, including the radio driver on wireless builds. It starts the language runtime, initializes pins, runs the built-in storage setup and then looks for `boot.py`. USB starts after that setup. In normal interactive mode, successful startup can then run `main.py`. When the program ends, control returns to the prompt.

A soft reset clears the Python session. A soft reset through raw mode skips `main.py`, which lets a tool regain control. The [mpremote run command](https://docs.micropython.org/en/v1.29.0/reference/mpremote.html) can execute a file from the computer while leaving the saved program in place. Other tool commands can interrupt a running program or reset the session. [Reset and boot behavior](https://docs.micropython.org/en/v1.29.0/reference/reset_boot.html)

The [RP2 storage setup](https://github.com/micropython/micropython/blob/v1.29.0/ports/rp2/modules/_boot.py) can format its LittleFS volume when it cannot mount it. That is a risk when two firmware images disagree about flash layout. microRust uses [two reserved sectors](boards.md#prompt-and-startup), checks their contents before erasing and separates testing in RAM from saving for the next boot. [Storage tests](../tests/storage.rs) exercise loss of power during a save using a flash model.

## Memory, libraries and timing

**Values and memory.** MicroPython can store small integers directly in a tagged value. Larger objects often live on a heap. The collector finds objects still in use and reclaims the rest. Repeated names share entries in a string pool called QSTR. This saves space, but collection takes time and a long interactive session can accumulate names. [Object layout and collection](https://docs.micropython.org/en/v1.29.0/develop/memorymgt.html) · [String pools](https://docs.micropython.org/en/v1.29.0/develop/qstr.html)

**Imports.** The loader checks modules it already knows, built-ins and modules it can find on the configured paths. It registers loaded modules so a later import can reuse them. [Import logic](https://github.com/micropython/micropython/blob/v1.29.0/py/builtinimport.c#L334-L480)

**Stored code.** A source file needs parsing and compilation. A precompiled `.mpy` file skips much of that work but has version and, for native code, processor constraints. Modules built into the firmware can run bytecode from read-only storage. [File format](https://docs.micropython.org/en/v1.29.0/reference/mpyfiles.html) · [Frozen modules](https://docs.micropython.org/en/v1.29.0/reference/manifest.html)

**Stopping a loop.** Ctrl-C schedules an interrupt that the virtual machine handles at a later check. A long driver call can delay that check. The interpreter, timers and drivers all affect how quickly someone can regain control. [Virtual machine checks](https://github.com/micropython/micropython/blob/v1.29.0/py/vm.c#L1254-L1282) · [Scheduler](https://github.com/micropython/micropython/blob/v1.29.0/py/scheduler.c)

**Events and concurrency.** Hard interrupt handlers must keep work short and avoid heap allocation. They can signal the main program to do more work. Cooperative tasks share an event loop and yield when they wait. The RP2 thread implementation can also start work on the second core, which adds stack use and coordination. [Interrupt rules](https://docs.micropython.org/en/v1.29.0/reference/isr_rules.html) · [Async tasks](https://docs.micropython.org/en/v1.29.0/library/asyncio.html) · [Second core](https://github.com/micropython/micropython/blob/v1.29.0/ports/rp2/mpthreadport.c#L78-L140)

## What changes across the three boards

The [Raspberry Pi board guide](https://www.raspberrypi.com/documentation/microcontrollers/pico-series.html) lists total memory and maximum clock rates. The figures below for the filesystem come from each board’s default MicroPython build. Available script memory is smaller than the chip’s total RAM.

- **Pico** uses an RP2040 with two Arm Cortex-M0+ cores, up to 133 MHz, 264 kB RAM and 2 MB flash. It has eight programmable I/O state machines. Its [LED is on GP25](https://github.com/micropython/micropython/blob/v1.29.0/ports/rp2/boards/RPI_PICO/pins.csv) and its [filesystem defaults to 1,408 KiB](https://github.com/micropython/micropython/blob/v1.29.0/ports/rp2/boards/RPI_PICO/mpconfigboard.cmake).
- **Pico 2** uses an RP2350 with a choice of two Cortex-M33 or two Hazard3 RISC-V cores, up to 150 MHz, 520 kB RAM and 4 MB flash. It has twelve programmable I/O state machines. Its [LED is on GP25](https://github.com/micropython/micropython/blob/v1.29.0/ports/rp2/boards/RPI_PICO2/pins.csv) and its [filesystem defaults to 3 MiB](https://github.com/micropython/micropython/blob/v1.29.0/ports/rp2/boards/RPI_PICO2/mpconfigboard.cmake).
- **Pico 2 W** has the same processor and memory capacities as Pico 2. Its [LED is on external GPIO 0](https://github.com/micropython/micropython/blob/v1.29.0/ports/rp2/boards/RPI_PICO2_W/pins.csv) of the CYW43439 wireless chip. Its [wireless build reserves 2.5 MiB for files](https://github.com/micropython/micropython/blob/v1.29.0/ports/rp2/boards/RPI_PICO2_W/mpconfigboard.cmake).

**Pins and peripherals.** The [RP2 interface](https://docs.micropython.org/en/v1.29.0/rp2/quickref.html) exposes digital pins, analog input, pulse-width modulation for outputs such as dimming, timers and serial buses such as I²C, SPI and UART. Programmable I/O (PIO) runs short hardware programs with precise timing. A fast PIO waveform tests that hardware more than the script interpreter. [PIO state machines](https://github.com/micropython/micropython/blob/v1.29.0/ports/rp2/rp2_pio.c#L515-L529)

**Wireless.** The [MicroPython build](https://github.com/micropython/micropython/blob/v1.29.0/ports/rp2/CMakeLists.txt) combines USB support with optional networking and Bluetooth components. [Joining a network](https://docs.micropython.org/en/v1.29.0/library/network.WLAN.html), getting an address, exchanging data and recovering from a dropped connection each need separate tests. The onboard LED works without joining a network.

## What to carry into microRust

**Use the same language on the desktop and the board.** A compact Rust interpreter can translate a block once and run the same instructions many times. Keep source text for user programs so that changing an internal instruction format does not strand a saved script. The Rust-style syntax does not promise that arbitrary Rust packages will compile on the Pico.

**Protect the prompt.** Give the interpreter short turns to run. Check for cancellation during tight loops, long sleeps and heavy output. Make limits on source size, variables, stack depth and compiled instructions explicit. Test that an invalid program leaves the next command usable. Interactive control matters even for a program that is meant to run forever.

**Keep the board differences behind one interface.** [Embassy’s Rust drivers](https://docs.embassy.dev/embassy-rp/git/rp235xa/index.html) cover both chips. The original Pico needs a second-stage bootloader. RP2350 firmware needs a valid image definition. The [Pico 2 W LED example](https://github.com/embassy-rs/embassy/blob/main/examples/rp235x/src/bin/blinky_wifi.rs) combines a Rust driver with [separately licensed chip firmware](https://github.com/embassy-rs/embassy/tree/main/cyw43-firmware).

**Protect existing files.** The USB boot drive identifies the chip. Confirm the board model and save a verified private copy of all flash before installation. The default [picotool save operation](https://github.com/raspberrypi/picotool#save) covers the program only. Keep backups, credentials and device identifiers out of the public repository.

## How to test the performance claim

Use the same physical board, clock rate and input for both systems. Compare ordinary MicroPython bytecode first. Label [native and Viper results](https://docs.micropython.org/en/v1.29.0/develop/compiler.html#emitting-native-code) separately because machine integers can overflow. Check outputs before comparing times. The [MicroPython benchmark runner](https://github.com/micropython/micropython/blob/v1.29.0/tests/run-perfbench.py) is a useful reference.

- Time a bounded integer loop and calls to a small function. Keep USB transfer, printing and deliberate delays outside the timed section.
- Separate the first compilation from repeated execution. Report the median and spread over repeated runs, including slow runs.
- Record peak RAM, firmware size, the time to the first prompt and the time to stop a loop. A reported Python heap size covers only part of total RAM.
- Test real peripheral latency separately. Label each board as built or physically tested, and include the firmware versions and clock setting with any timings.

Writing the interpreter in Rust does not guarantee a speedup. A smaller instruction set, less work inside loops and predictable memory use are hypotheses to test.
