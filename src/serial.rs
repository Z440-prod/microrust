use crate::{Result, STOP};
use microrust::storage::checksum;
use serialport::SerialPort;
use std::{
    io::{self, BufRead, Write},
    sync::{atomic::Ordering, mpsc},
    thread,
    time::{Duration, Instant},
};

fn open(path: &str) -> Result<Box<dyn SerialPort>> {
    let mut port = serialport::new(path, 115200)
        .timeout(Duration::from_millis(40))
        .open()?;
    port.write_data_terminal_ready(true)?;
    port.clear(serialport::ClearBuffer::Input)?;
    port.write_all(b"\x03:hello\n")?;
    wait(&mut *port, "microRust/1", true)?;
    Ok(port)
}

fn read_count(read: io::Result<usize>) -> Result<usize> {
    match read {
        Ok(0) => Err("device disconnected".into()),
        Ok(n) => Ok(n),
        // SIGINT can interrupt the read before the handler sets STOP.
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
            ) =>
        {
            Ok(0)
        }
        Err(e) => Err(e.into()),
    }
}

fn wait(port: &mut dyn SerialPort, marker: &str, bounded: bool) -> Result<()> {
    let mut deadline = bounded.then(|| Instant::now() + Duration::from_secs(8));
    let mut line = Vec::new();
    loop {
        if STOP.swap(false, Ordering::Relaxed) {
            port.write_all(b"\x03")?;
            deadline = Some(Instant::now() + Duration::from_secs(2));
        }
        if deadline.is_some_and(|t| Instant::now() >= t) {
            return Err(format!("timed out waiting for {marker}").into());
        }
        // Read exactly through the marker. Output may follow in the same USB packet.
        let mut b = [0];
        if read_count(port.read(&mut b))? == 0 {
            continue;
        }
        if b[0] == 0x1e {
            line.clear();
        }
        if line.len() >= 8192 {
            return Err("invalid device response".into());
        }
        line.push(b[0]);
        if b[0] != b'\n' {
            continue;
        }
        if let Some(record) = line.strip_prefix(&[0x1e]) {
            let status = std::str::from_utf8(record)?.trim_end();
            if status == marker {
                return Ok(());
            }
            if status.starts_with("ERR ") && marker != "microRust/1" {
                return Err(status[4..].to_string().into());
            }
        } else if marker == "DONE" {
            io::stdout().write_all(&line)?;
            io::stdout().flush()?;
        }
        line.clear();
    }
}

pub fn transfer(path: &str, source: &str, save: bool) -> Result<()> {
    if source.is_empty() {
        return Err("empty file; use :unsave to disable startup".into());
    }
    let mut port = open(path)?;
    let cmd = if save { "save" } else { "run" };
    writeln!(
        port,
        ":upload {cmd} {} {:08x}",
        source.len(),
        checksum(source.as_bytes())
    )?;
    wait(&mut *port, "READY", true)?;
    port.write_all(source.as_bytes())?;
    if save {
        wait(&mut *port, "SAVED", true)?;
        println!(
            "Saved {} bytes. Use :run or power-cycle the board.",
            source.len()
        );
    } else {
        wait(&mut *port, "RUNNING", true)?;
        wait(&mut *port, "DONE", false)?;
    }
    Ok(())
}

pub fn terminal(path: &str) -> Result<()> {
    let mut port = open(path)?;
    println!("Connected to {path}. Ctrl-C interrupts a script. Type :quit to exit.");
    port.write_all(b":info\n")?;
    let (tx, rx) = mpsc::sync_channel(4);
    thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut buf = [0; 512];
    loop {
        if STOP.swap(false, Ordering::Relaxed) {
            port.write_all(b"\x03")?;
        }
        match rx.try_recv() {
            Ok(line) => {
                let line = line?;
                if matches!(line.trim(), ":q" | ":quit") {
                    break;
                }
                writeln!(port, "{line}")?;
            }
            Err(mpsc::TryRecvError::Disconnected) => break,
            Err(mpsc::TryRecvError::Empty) => {}
        }
        let n = read_count(port.read(&mut buf))?;
        if n != 0 {
            io::stdout().write_all(&buf[..n])?;
            io::stdout().flush()?;
        }
    }
    Ok(())
}

#[test]
fn interrupted_reads_return_to_the_ctrl_c_check() {
    assert_eq!(
        read_count(Err(io::ErrorKind::Interrupted.into())).unwrap(),
        0
    );
    assert_eq!(read_count(Err(io::ErrorKind::TimedOut.into())).unwrap(), 0);
    assert!(read_count(Ok(0)).is_err());
    assert!(read_count(Err(io::ErrorKind::BrokenPipe.into())).is_err());
}
