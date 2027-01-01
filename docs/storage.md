# Saved programs on Pico

Use `microrust send main.mr` to test from RAM. Use `microrust save main.mr` to make that program start at power-up. Both commands include the expanded project, so you can unplug the computer after a successful save. Keep the original files on your computer. The source stored on the board is one combined program.

Connect with `microrust repl`. Enter `:show` to inspect the saved source, `:run` to run it in a fresh session or `:unsave` to store an empty startup program. A new boot waits 750 ms for Ctrl-C before running a valid saved script. Disconnect equipment that could move or switch unexpectedly before updating firmware.

## Upgrading from 0.2 or 0.3

1. [Back up the full flash and verify it](boards.md#protect-existing-flash). Preserve this backup privately. It can contain credentials and past versions of your programs.
2. Check your project with the new CLI, then install the matching firmware. A valid older startup script can run immediately after the update.
3. Use `:show` to see which program the board selected. Test the current project with `send`, then use `save` to store it in the new format.

Reading older flash causes no writes. The firmware checks both new slots first. If neither validates, it checks the two legacy sectors. Within each format the highest valid generation wins. Even an empty valid new program takes precedence over both legacy slots.

**Disabling startup leaves previous copies in flash.** Installing older firmware again can run the legacy program. Corruption of the latest copy can expose an earlier valid script on the next boot. Keep a backup and inspect the saved source after an interrupted save.

## Program limits

Each submission can contain **16,128 UTF-8 bytes**, including comments, whitespace and imported source. The [compiler and VM limits](language.md#runtime-boundaries) also apply. The USB client waits for `READY` before sending the source. The board allows 15 seconds for the payload.

While a script runs, the console can queue up to 4,096 bytes of additional input. A longer paste stops the script and discards the queued commands. Press Ctrl-C to reclaim the prompt, then send the program as a file. The idle prompt accepts the full submission size.

## Layout for board ports

Offsets are in KiB from the beginning of external flash. Each new slot occupies 16 KiB. Each legacy slot occupies 4 KiB.

| Board | New A | New B | Legacy A | Legacy B | End, exclusive |
| --- | ---: | ---: | ---: | ---: | ---: |
| Pico | 600 | 616 | 632 | 636 | 640 |
| Pico 2 | 984 | 1,000 | 1,016 | 1,020 | 1,024 |
| Pico 2 W | 1,496 | 1,512 | 1,528 | 1,532 | 1,536 |

The [console](../firmware/src/console.rs) passes the offset of legacy A **in bytes** to [`storage::load` and `storage::save`](../src/storage.rs). On a custom board, reserve the entire 40 KiB range before enabling saves. The code checks sector alignment, flash bounds and page sizes. It cannot determine which blank sectors a different filesystem owns. The [Pico](../firmware/pico.x) and [RP2350](../firmware/pico2.x) linker scripts cap the executable before the first writable offset for their target family.

In a new slot the source starts at offset zero and the header occupies the final 256 bytes. Legacy slots start with a 256-byte header followed by at most 3,840 source bytes. Header integers use little-endian byte order.

| Offset | Bytes | Contents |
| ---: | ---: | --- |
| 0 | 8 | `MRUST02` followed by a zero byte, or `MRUST01` and zero for legacy |
| 8 | 4 | Generation |
| 12 | 4 | Length in source bytes |
| 16 | 4 | CRC-32/ISO-HDLC of the source |
| 20 | 4 | CRC-32/ISO-HDLC of header bytes 0 through 19 |
| 24 | 232 | Erased bytes, all `0xff` |

The firmware erases only an inactive, recognized new slot. It verifies the erase, writes the header first and reads back each programmed page. A valid header establishes which payload bytes belong to microRust, so an interrupted payload can be replaced on retry. The loader requires a valid header, matching payload checksum, complete UTF-8 and erased padding. A missing source byte reads as `0xff` and fails UTF-8 validation. The checks detect accidental damage. They do not authenticate code.

The firmware protects unrecognized data, including an ambiguous partial header. Both slots must be recognized or blank before saving a program. If one is unknown, `:unsave` can still write an empty startup record to the other blank slot to suppress legacy boot. If a save reports unknown data, stop and [back up the board](boards.md#protect-existing-flash) before investigating. RAM uploads still work. The [storage tests](../tests/storage.rs) inject interrupted erases, torn writes, invalid text, read errors and damaged checksums into a NOR flash model.
