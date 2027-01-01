use crate::{BOARD, Board, Hardware, Usb};
use core::fmt::{Display, Write};
use embassy_futures::{
    select::{Either, select},
    yield_now,
};
use embassy_rp::{
    flash::{Blocking, Flash},
    peripherals::FLASH,
};
use embassy_time::{Duration, Timer, with_timeout};
use embassy_usb::class::cdc_acm::{CdcAcmClass, Receiver, Sender};
use heapless::{Deque, String};
use microrust::{
    Action, Error, Event, MAX_SOURCE, SOURCE_TOO_LARGE, Value, Vm, incomplete, storage,
};
use static_cell::ConstStaticCell;

type Tx = Sender<'static, Usb>;
// Buffered only while a script runs. The CLI waits for READY before uploading.
type Pending = Deque<u8, 4096>;
const FLASH_SIZE: usize = if cfg!(feature = "pico") {
    2 << 20
} else {
    4 << 20
};
type Store = Flash<'static, FLASH, Blocking, FLASH_SIZE>;
// The two writable slots immediately precede the read-only 0.3.0 sectors.
const LEGACY_BASE: u32 = if cfg!(feature = "pico") {
    632 * 1024
} else if cfg!(feature = "pico2") {
    1016 * 1024
} else {
    1528 * 1024
};
const _: () = {
    let linked_kib = if cfg!(feature = "pico") { 600 } else { 984 };
    assert!(LEGACY_BASE - storage::WRITABLE_BYTES >= linked_kib * 1024);
    assert!(LEGACY_BASE as usize + 8192 <= FLASH_SIZE);
};
const HELP: &str = "let led = Pin::led();  led.toggle();  led.read()\r\n\
:info  :mem  :reset  :run  :show  :unsave  :bootsel\r\n\
Ctrl-C interrupts. Ctrl-D resets the session. Use the CLI to send or save a file.\r\n";

struct Input {
    rx: Receiver<'static, Usb>,
    packet: [u8; 64],
    offset: usize,
    len: usize,
    queued: &'static mut Pending,
    discard: bool,
}

impl Input {
    async fn receive(&mut self) -> Option<u8> {
        while self.offset == self.len {
            self.rx.wait_connection().await;
            self.len = self.rx.read_packet(&mut self.packet).await.ok()?;
            self.offset = 0;
        }
        let byte = self.packet[self.offset];
        self.offset += 1;
        Some(byte)
    }

    async fn byte(&mut self) -> Option<u8> {
        if let Some(b) = self.queued.pop_front() {
            return Some(b);
        }
        loop {
            let b = self.receive().await?;
            if !self.discard || b == 3 {
                self.discard = false;
                return Some(b);
            }
        }
    }

    async fn interrupt(&mut self) -> &'static str {
        // A pasted command can follow the running one in the same USB packet.
        loop {
            match self.receive().await {
                Some(3) => {
                    self.queued.clear();
                    self.discard = false;
                    return "interrupted";
                }
                Some(b) if self.queued.push_back(b).is_err() => {
                    self.queued.clear();
                    self.discard = true;
                    return "input overflow; press Ctrl-C";
                }
                None => self.queued.clear(),
                _ => {}
            }
        }
    }

    async fn upload(&mut self, buf: &mut [u8], crc: u32) -> Result<(), &'static str> {
        for b in buf.iter_mut() {
            *b = self.byte().await.ok_or("upload disconnected")?;
            if *b == 3 {
                return Err("interrupted");
            }
        }
        if storage::checksum(buf) != crc {
            return Err("upload checksum mismatch");
        }
        Ok(())
    }
}

async fn send(tx: &mut Tx, message: &str) {
    if !tx.dtr() {
        return;
    }
    for packet in message.as_bytes().chunks(64) {
        if !matches!(
            with_timeout(Duration::from_millis(250), tx.write_packet(packet)).await,
            Ok(Ok(()))
        ) {
            return;
        }
    }
    if message.len().is_multiple_of(64) {
        let _ = with_timeout(Duration::from_millis(250), tx.write_packet(&[])).await;
    }
}

async fn error(tx: &mut Tx, message: impl Display) {
    let mut line = String::<240>::new();
    if write!(line, "\x1eERR {message}\r\n").is_ok() {
        send(tx, &line).await;
    } else {
        send(tx, "\x1eERR message too long\r\n").await;
    }
}

async fn execute(vm: &mut Vm, board: &mut Board<'_>, tx: &mut Tx) -> Result<(), Error> {
    let mut reply = Value::Unit;
    loop {
        reply = match vm.run(reply)? {
            Event::Done => return Ok(()),
            Event::Yield => Value::Unit,
            Event::Io(Action::Print(v)) => {
                if let Some(text) = vm.text(v) {
                    send(tx, text).await;
                    send(tx, "\r\n").await;
                } else if tx.dtr() {
                    let mut line = String::<128>::new();
                    writeln!(line, "{}\r", vm.display(v)).map_err(|_| Error {
                        at: vm.position(),
                        message: "output too long",
                    })?;
                    send(tx, &line).await;
                }
                Value::Unit
            }
            Event::Io(action) => match board.perform(action, vm).await {
                Ok(value) => value,
                Err(message) if vm.io_error(message) => {
                    board.stop().await.map_err(|message| Error {
                        at: vm.position(),
                        message,
                    })?;
                    Value::Unit
                }
                Err(message) => {
                    return Err(Error {
                        at: vm.position(),
                        message,
                    });
                }
            },
        };
        // Include synchronous I/O loops in cooperative scheduling.
        yield_now().await;
    }
}

async fn run(vm: &mut Vm, board: &mut Board<'_>, tx: &mut Tx, input: &mut Input, upload: bool) {
    if upload {
        send(tx, "\x1eRUNNING\r\n").await;
    }
    match select(input.interrupt(), execute(vm, board, tx)).await {
        Either::First(reason) => {
            if let Err(e) = board.stop().await {
                error(tx, e).await;
            }
            error(tx, reason).await;
        }
        Either::Second(Err(e)) => {
            if let Err(cleanup) = board.stop().await {
                error(tx, cleanup).await;
            }
            error(tx, e).await;
        }
        Either::Second(Ok(())) if upload => send(tx, "\x1eDONE\r\n").await,
        _ => {}
    }
    vm.stop();
}

async fn run_source(vm: &mut Vm, board: &mut Board<'_>, tx: &mut Tx, input: &mut Input, src: &str) {
    match vm.compile(src) {
        Ok(()) => run(vm, board, tx, input, false).await,
        Err(e) => error(tx, e).await,
    }
}

fn upload_header(s: &str) -> Option<(bool, usize, u32)> {
    let mut fields = s.split_ascii_whitespace();
    let save = match fields.next()? {
        "run" => false,
        "save" => true,
        _ => return None,
    };
    let len = fields.next()?.parse().ok()?;
    let crc = u32::from_str_radix(fields.next()?, 16).ok()?;
    (fields.next().is_none() && (1..=MAX_SOURCE).contains(&len)).then_some((save, len, crc))
}

pub async fn serve(
    serial: CdcAcmClass<'static, Usb>,
    hardware: &mut Hardware,
    flash: &mut Store,
) -> ! {
    let mut board = hardware.session();
    static VM: ConstStaticCell<Vm> = ConstStaticCell::new(Vm::new());
    static SOURCE: ConstStaticCell<[u8; MAX_SOURCE]> = ConstStaticCell::new([0; MAX_SOURCE]);
    static QUEUE: ConstStaticCell<Pending> = ConstStaticCell::new(Deque::new());
    let vm = VM.take();
    let (mut tx, rx) = serial.split();
    let mut input = Input {
        rx,
        packet: [0; 64],
        offset: 0,
        len: 0,
        queued: QUEUE.take(),
        discard: false,
    };
    let buf = SOURCE.take();
    if let Ok(source) = storage::load(flash, LEGACY_BASE, buf)
        && !source.is_empty()
        && select(input.interrupt(), Timer::after_millis(750))
            .await
            .is_second()
    {
        run_source(vm, &mut board, &mut tx, &mut input, source).await;
    }

    let mut used = 0;
    let mut overflow = false;
    let mut after_cr = false;
    loop {
        let Some(byte) = input.byte().await else {
            used = 0;
            overflow = false;
            after_cr = false;
            continue;
        };
        if byte == b'\n' && after_cr {
            after_cr = false;
            continue;
        }
        after_cr = byte == b'\r';
        match byte {
            3 | 4 => {
                used = 0;
                overflow = false;
                if byte == 4 {
                    if let Err(e) = board.release().await {
                        error(&mut tx, e).await;
                    }
                    vm.clear();
                    board = hardware.session();
                }
                send(&mut tx, "\r\nmr> ").await;
                continue;
            }
            8 | 127 => {
                if used > 0 {
                    used -= 1;
                    while used > 0 && buf[used] & 0xc0 == 0x80 {
                        used -= 1;
                    }
                }
                continue;
            }
            b'\r' | b'\n' => {}
            _ => {
                if used == MAX_SOURCE {
                    overflow = true;
                } else {
                    buf[used] = byte;
                    used += 1;
                }
                continue;
            }
        }
        if overflow {
            error(&mut tx, SOURCE_TOO_LARGE).await;
            used = 0;
            overflow = false;
            continue;
        }
        let Ok(line) = core::str::from_utf8(&buf[..used]) else {
            used = 0;
            error(&mut tx, "expected UTF-8").await;
            continue;
        };
        if incomplete(line) && used < MAX_SOURCE {
            buf[used] = b'\n';
            used += 1;
            send(&mut tx, "..> ").await;
            continue;
        }
        used = 0;
        let command = line.trim();
        match command {
            "" => {}
            ":hello" => send(&mut tx, "\x1emicroRust/1\r\n").await,
            ":help" => send(&mut tx, HELP).await,
            ":mem" => {
                let mut line = String::<240>::new();
                if write!(line, "{}\r\n", vm.resources()).is_ok() {
                    send(&mut tx, &line).await;
                } else {
                    error(&mut tx, "resource report too long").await;
                }
            }
            ":info" => {
                let mut info = String::<160>::new();
                let _ = write!(
                    info,
                    "microRust {} | {} | {} Hz | VM {} bytes | source {} bytes\r\n",
                    env!("CARGO_PKG_VERSION"),
                    BOARD,
                    embassy_rp::clocks::clk_sys_freq(),
                    core::mem::size_of::<Vm>(),
                    MAX_SOURCE
                );
                send(&mut tx, &info).await;
                #[cfg(feature = "pico2w")]
                if board.led.is_none() {
                    send(&mut tx, "CYW43 unavailable\r\n").await;
                }
            }
            ":reset" => {
                if let Err(e) = board.release().await {
                    error(&mut tx, e).await;
                }
                vm.clear();
                board = hardware.session();
            }
            ":bootsel" => embassy_rp::rom_data::reset_to_usb_boot(0, 0),
            ":unsave" => match storage::save(flash, LEGACY_BASE, "") {
                Ok(()) => send(&mut tx, "Startup disabled\r\n").await,
                Err(e) => error(&mut tx, e).await,
            },
            ":show" | ":run" => {
                let show = command == ":show";
                match storage::load(flash, LEGACY_BASE, buf) {
                    Ok("") => send(&mut tx, "No startup program\r\n").await,
                    Ok(source) if show => {
                        send(&mut tx, source).await;
                        send(&mut tx, "\r\n").await;
                    }
                    Ok(source) => {
                        let released = board.release().await;
                        vm.clear();
                        board = hardware.session();
                        match released {
                            Ok(()) => run_source(vm, &mut board, &mut tx, &mut input, source).await,
                            Err(e) => error(&mut tx, e).await,
                        }
                    }
                    Err(e) => error(&mut tx, e).await,
                }
            }
            _ if command.starts_with(":upload ") => {
                let Some((save, len, crc)) = upload_header(&command[8..]) else {
                    error(&mut tx, "invalid upload header").await;
                    continue;
                };
                send(&mut tx, "\x1eREADY\r\n").await;
                let data = &mut buf[..len];
                let received = with_timeout(Duration::from_secs(15), input.upload(data, crc))
                    .await
                    .unwrap_or(Err("upload timed out"));
                if let Err(e) = received {
                    // A late upload fragment must never become a console command.
                    input.queued.clear();
                    input.discard = true;
                    error(&mut tx, e).await;
                    continue;
                }
                let Ok(source) = core::str::from_utf8(data) else {
                    error(&mut tx, "expected UTF-8").await;
                    continue;
                };
                let released = board.release().await;
                vm.clear();
                board = hardware.session();
                if let Err(e) = released {
                    error(&mut tx, e).await;
                    continue;
                }
                match vm.compile(source) {
                    Err(e) => error(&mut tx, e).await,
                    Ok(()) if save => {
                        match storage::save(flash, LEGACY_BASE, source) {
                            Ok(()) => send(&mut tx, "\x1eSAVED\r\n").await,
                            Err(e) => error(&mut tx, e).await,
                        }
                        vm.clear();
                    }
                    Ok(()) => run(vm, &mut board, &mut tx, &mut input, true).await,
                }
            }
            _ if command.starts_with(':') => error(&mut tx, "unknown command; try :help").await,
            _ => run_source(vm, &mut board, &mut tx, &mut input, line).await,
        }
        send(&mut tx, "mr> ").await;
    }
}
