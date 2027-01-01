# Building, installing and recovering microRust

## Choose the board

Use the model printed on the board. Pico 2 and Pico 2 W both report RP2350 in BOOTSEL mode. They require different firmware for the LED. The original Pico W is outside this set of targets.

| Model | Cargo feature | Rust target | UF2 family | Flash bytes | Backup end, exclusive |
| --- | --- | --- | --- | ---: | --- |
| [Pico](https://github.com/raspberrypi/pico-sdk/blob/master/src/boards/include/boards/pico.h) | `pico` | `thumbv6m-none-eabi` | `rp2040` | 2,097,152 | `0x10200000` |
| [Pico 2](https://github.com/raspberrypi/pico-sdk/blob/master/src/boards/include/boards/pico2.h) | `pico2` | `thumbv8m.main-none-eabihf` | `rp2350-arm-s` | 4,194,304 | `0x10400000` |
| [Pico 2 W](https://github.com/raspberrypi/pico-sdk/blob/master/src/boards/include/boards/pico2_w.h) | `pico2w` | `thumbv8m.main-none-eabihf` | `rp2350-arm-s` | 4,194,304 | `0x10400000` |

## Use a prebuilt image

Download [the firmware archive and checksums](https://github.com/Z440-prod/microrust/releases/tag/v0.4.0). From the folder where you saved both files, run the following commands. Use the board feature from the table. The example uses Pico 2 W.

```sh
set -eu
grep '  microrust-0.4.0-firmware.zip$' SHA256SUMS | sha256sum -c -
unzip microrust-0.4.0-firmware.zip
cd microrust-0.4.0-firmware
sha256sum -c SHA256SUMS
board=pico2w
picotool info -a "microrust-$board.uf2"
```

Check the board name, then skip to [Protect existing flash](#protect-existing-flash). The separate [Linux x86-64 download](https://github.com/Z440-prod/microrust/releases/download/v0.4.0/microrust-0.4.0-linux-x86_64.tar.gz) contains the CLI and examples. Run `./microrust` in that extracted folder in place of `target/release/microrust`.

Use the 0.4.0 CLI and firmware together. The board can still read startup programs saved by 0.2 and 0.3. It writes new saves to a separate area. See [storage and upgrades](storage.md). Test a saved project against the new compiler before updating the board. An existing valid startup program can run on the next boot.

## Build from source

Use [rustup](https://rustup.rs/) and [Raspberry Pi picotool](https://github.com/raspberrypi/picotool). The tested versions were Rust 1.99.1 and picotool 2.3.1. From the repository root, set `board` to one feature from the table. These commands use a POSIX shell and the default Cargo target directory.

```sh
set -eu
board=pico2w
case "$board" in
    pico) target=thumbv6m-none-eabi; family=rp2040 ;;
    pico2|pico2w) target=thumbv8m.main-none-eabihf; family=rp2350-arm-s ;;
    *) exit 1 ;;
esac
rustup target add "$target"
cargo build --locked --release
cargo build --locked --profile firmware -p microrust-pico --target "$target" --features "$board"
picotool uf2 convert "target/$target/firmware/microrust-pico" -t elf "microrust-$board.uf2" --family "$family"
picotool info -a "microrust-$board.uf2"
```

The `firmware` profile optimizes the interpreter for speed and the board code and dependencies for size. Use this profile to reproduce the release images. A regular `--release` board build can extend farther into flash. Convert immediately after each build. Both Pico 2 variants use the same ELF path. Confirm the full model name in the UF2 description. The build rejects a mismatched target or more than one board feature.

## Protect existing flash

Installing a UF2 replaces executable flash and can affect data from another layout. A BOOTSEL volume contains bootloader information. Copying that volume does not back up the program or its files.

1. Disconnect other Pico boards, close serial clients and hold **BOOTSEL** while plugging this board into USB. Release when the boot drive appears. Run `picotool info -a`. Check the chip and physical model.
2. Keep the backup private and outside the repository. It can contain credentials. The example uses a fresh directory, a restrictive file mode, an explicit address range and two comparisons against the device. Run it in the same shell as the build. The address range is for the stock board shown in the table.
3. Stop on any error or unexpected size. An inaccessible device needs local USB access. Use [picotool’s Linux setup instructions](https://github.com/raspberrypi/picotool#building) or obtain temporary access to that specific device. Avoid running builds as root.

```sh
set -eu
umask 077
backup_dir=$(mktemp -d ../pico-backup.XXXXXXXX)
backup="$backup_dir/before.bin"
case "$board" in
    pico) end=0x10200000; bytes=2097152 ;;
    pico2|pico2w) end=0x10400000; bytes=4194304 ;;
    *) exit 1 ;;
esac
picotool save -r 0x10000000 "$end" -v "$backup"
test "$(wc -c < "$backup")" -eq "$bytes"
picotool verify "$backup"
(cd "$backup_dir" && sha256sum before.bin > SHA256SUMS && sha256sum -c SHA256SUMS)
echo "Backup verified at $backup"
```

The [save command](https://github.com/raspberrypi/picotool#save) defaults to program-only. The explicit range also handles devices where `save -a` cannot determine capacity. Keep the backup directory in a secure place. A raw flash image excludes on-chip OTP and RAM.

## Install

Only proceed after checking the backup, board and image. Keep the same board attached. Run the following in the same shell.

```sh
(cd "$backup_dir" && sha256sum -c SHA256SUMS) &&
    picotool verify "$backup" &&
    picotool load -v -x "microrust-$board.uf2"
```

`-v` verifies the written image and `-x` boots it. On Linux, look for a new `/dev/ttyACM*` device with the USB product name `microRust USB console`. The serial port may need separate permission after reconnection. The firmware uses development USB IDs `c0de:cafe`, following the [Embassy USB example](https://github.com/embassy-rs/embassy/blob/84444a19eb57d978e3c09fcdc8e60cdd7278eb03/examples/rp/src/bin/usb_serial.rs). Choose appropriate IDs before distributing a hardware product.

```sh
target/release/microrust send /dev/ttyACM0 examples/hello.mr
target/release/microrust repl /dev/ttyACM0
```

The first command should print a greeting then `1`, `4`, `9` and `16`. The second prints the model, clock and VM size. In a separate serial terminal enable DTR, local echo and a newline on Enter. The USB CDC connection accepts a nominal 115200 baud.

## Prompt and startup

| Input | Effect |
| --- | --- |
| `:help`, `:info` | List commands or identify the running firmware |
| `:mem` | Show the VM size and current code, globals, functions, text and array use |
| Ctrl-C | Stop the current script or abandon an incomplete line |
| `:reset` or Ctrl-D | Clear definitions and release configured external outputs |
| `:show` | Display the latest valid saved script |
| `:run` | Start the saved script from a clean session |
| `:unsave` | Commit an empty script to disable automatic startup |
| `:bootsel` | Return to the ROM bootloader |
| `:quit` | Exit the desktop client |

USB starts before the saved program. With a valid saved script, the firmware waits 750 ms after board setup for Ctrl-C, then runs the script even without a host. Opening the CLI sends Ctrl-C to reclaim the prompt. After a loop stops, set any outputs to the intended state. Disabling startup leaves an older copy in flash until it is reused.

The new startup area begins at 600 KiB on Pico, 984 KiB on Pico 2 and 1,496 KiB on Pico 2 W. Two 16 KiB slots each hold a 256-byte header and up to 16,128 bytes of UTF-8. Two legacy 4 KiB sectors follow and remain read-only. Save writes to an inactive slot. The loader chooses a valid record using its generation, checksums and text. Unrecognized data blocks a new program save. Back up the entire device before investigating. Read the [storage layout and recovery rules](storage.md) before downgrading firmware.

## Recovery

Hold BOOTSEL while reconnecting the board if the console is unavailable. To restore a backup, first preserve any newer work, check the board identity, check the original digest and use the exact full-size backup for that device. Restoration overwrites the entire external flash, including saved microRust scripts.

```sh
cd /path/to/your/pico-backup
sha256sum -c SHA256SUMS && picotool load -v -x before.bin
```

## USB protocol for tools

The host sets DTR and sends Ctrl-C twice followed by `:hello\n`. The second Ctrl-C clears any pending discard state after an interrupted upload. Status lines begin with byte `0x1e` and end with CRLF. Ordinary print lines have no status prefix.

1. Wait for `microRust/1`. Send `:upload run LENGTH CRC\n` or `:upload save LENGTH CRC\n`. Use a decimal byte length and hexadecimal CRC-32/ISO-HDLC over the exact source bytes.
2. Wait for `READY` before sending the source with no extra newline. The board allows 15 seconds for the payload. On a timeout or checksum error use Ctrl-C to re-synchronize.
3. For `run`, wait for `RUNNING`, read program output and finish on `DONE` or `ERR message`. For `save`, wait for `SAVED` or `ERR message`. A transfer compiles in a fresh session. The protocol is intended for a trusted local USB connection. The CRC detects accidental corruption and provides no authentication.
