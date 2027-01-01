/* Reserve 32 KiB of startup storage followed by the two legacy 4 KiB sectors. */
MEMORY {
    BOOT2 : ORIGIN = 0x10000000, LENGTH = 256
    FLASH : ORIGIN = 0x10000100, LENGTH = 600K - 256
    RAM : ORIGIN = 0x20000000, LENGTH = 264K
}
SECTIONS {
    .boot_info : ALIGN(4) { KEEP(*(.boot_info)); } > FLASH
} INSERT AFTER .vector_table;
_stext = ALIGN(ADDR(.boot_info) + SIZEOF(.boot_info), 8);
SECTIONS {
    .bi_entries : ALIGN(4) {
        __bi_entries_start = .;
        KEEP(*(.bi_entries));
        . = ALIGN(4);
        __bi_entries_end = .;
    } > FLASH
} INSERT AFTER .text;
