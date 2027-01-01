use crate::{Project, Result, STOP};
use microrust::{Position, storage::checksum};
use serialport::SerialPort;
use std::{
    io::{self, BufRead, Write},
    sync::{atomic::Ordering, mpsc},
    thread,
    time::{Duration, Instant},
};

#[cfg(any(target_os = "linux", test))]
fn detect(class_tty: &std::path::Path) -> Result<String> {
    let mut ports = Vec::new();
    for entry in std::fs::read_dir(class_tty)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !name
            .strip_prefix("ttyACM")
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        {
            continue;
        }
        let Ok(device) = entry.path().join("device").canonicalize() else {
            continue;
        };
        let Some(usb) = device.ancestors().find(|p| p.join("idVendor").is_file()) else {
            continue;
        };
        let attribute = |key| std::fs::read_to_string(usb.join(key)).unwrap_or_default();
        if attribute("idVendor").trim().eq_ignore_ascii_case("c0de")
            && attribute("idProduct").trim().eq_ignore_ascii_case("cafe")
            && attribute("product").trim() == "microRust USB console"
        {
            ports.push(format!("/dev/{name}"));
        }
    }
    ports.sort();
    match ports.len() {
        0 => Err("no microRust USB console found. Connect a board or specify PORT.".into()),
        1 => Ok(ports.remove(0)),
        _ => Err(format!(
            "multiple microRust consoles found ({}). Specify PORT.",
            ports.join(", ")
        )
        .into()),
    }
}

fn select_port(path: Option<&str>) -> Result<String> {
    if let Some(path) = path {
        return Ok(path.to_owned());
    }
    #[cfg(target_os = "linux")]
    return detect(std::path::Path::new("/sys/class/tty"));
    #[cfg(not(target_os = "linux"))]
    Err("automatic USB selection requires Linux. Specify PORT.".into())
}

fn open(path: &str) -> Result<Box<dyn SerialPort>> {
    let mut port = serialport::new(path, 115200)
        .timeout(Duration::from_millis(40))
        .open()?;
    port.write_data_terminal_ready(true)?;
    port.clear(serialport::ClearBuffer::Input)?;
    handshake(&mut *port)?;
    Ok(port)
}

fn handshake(port: &mut dyn SerialPort) -> Result<()> {
    // The first Ctrl-C aborts a pending upload. The second ends fragment discard.
    port.write_all(b"\x03\x03:hello\n")?;
    wait(port, "microRust/1", None)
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

fn device_error(project: &Project, message: &str) -> Option<String> {
    let (line, rest) = message.split_once(':')?;
    let (column, text) = rest.split_once(": ")?;
    let at = Position {
        line: line.parse().ok()?,
        column: column.parse().ok()?,
    };
    Some(project.explain(at, text))
}

fn wait(port: &mut dyn SerialPort, marker: &str, project: Option<&Project>) -> Result<()> {
    let mut deadline = (marker != "DONE").then(|| Instant::now() + Duration::from_secs(8));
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
        if line.len() >= microrust::MAX_SOURCE + 256 {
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
                let message = &status[4..];
                return Err(project
                    .and_then(|p| device_error(p, message))
                    .unwrap_or_else(|| message.to_owned())
                    .into());
            }
        } else if marker == "DONE" {
            io::stdout().write_all(&line)?;
            io::stdout().flush()?;
        }
        line.clear();
    }
}

pub fn transfer(path: Option<&str>, project: &Project, save: bool) -> Result<()> {
    let source = &project.source;
    if source.is_empty() {
        return Err("empty file; use :unsave to disable startup".into());
    }
    let mut port = open(&select_port(path)?)?;
    let cmd = if save { "save" } else { "run" };
    writeln!(
        port,
        ":upload {cmd} {} {:08x}",
        source.len(),
        checksum(source.as_bytes())
    )?;
    wait(&mut *port, "READY", None)?;
    port.set_timeout(Duration::from_secs(5))?;
    port.write_all(source.as_bytes())?;
    port.set_timeout(Duration::from_millis(40))?;
    if save {
        wait(&mut *port, "SAVED", Some(project))?;
        println!(
            "Saved {} bytes. Use :run or power-cycle the board.",
            source.len()
        );
    } else {
        wait(&mut *port, "RUNNING", Some(project))?;
        wait(&mut *port, "DONE", Some(project))?;
    }
    Ok(())
}

pub fn terminal(path: Option<&str>) -> Result<()> {
    let path = select_port(path)?;
    let mut port = open(&path)?;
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

#[cfg(unix)]
#[test]
fn reconnect_during_an_unfinished_upload() {
    use std::io::Read;
    let (mut board, mut host) = serialport::TTYPort::pair().unwrap();
    board
        .write_all(b"\x1eERR interrupted\r\n\r\nmr> \x1emicroRust/1\r\nmr> ")
        .unwrap();
    handshake(&mut host).unwrap();
    let mut request = [0; 9];
    board.read_exact(&mut request).unwrap();
    assert_eq!(&request, b"\x03\x03:hello\n");
    let mut prompt = [0; 4];
    host.read_exact(&mut prompt).unwrap();
    assert_eq!(&prompt, b"mr> ");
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

#[test]
fn detect_identifies_a_single_micro_rust_console_without_opening_it() {
    use std::fs;
    let root = std::env::temp_dir().join(format!("microrust-tty-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let mock = |tty: &str, vendor: &str, product: &str, label: &str| {
        let dir = root.join(tty);
        fs::create_dir_all(dir.join("device")).unwrap();
        fs::write(dir.join("idVendor"), vendor).unwrap();
        fs::write(dir.join("idProduct"), product).unwrap();
        fs::write(dir.join("product"), label).unwrap();
    };
    let label = "microRust USB console\n";
    mock("ttyACM0", "c0de", "cafe", "other board");
    mock("ttyACM1", "c0de", "ffff", label);
    mock("ttyACM2", "ffff", "cafe", label);
    assert!(
        detect(&root)
            .unwrap_err()
            .to_string()
            .contains("no microRust")
    );
    mock("ttyACM3", "c0de\n", "cafe\n", label);
    assert_eq!(detect(&root).unwrap(), "/dev/ttyACM3");
    mock("ttyACM4", "c0de", "cafe", label);
    let error = detect(&root).unwrap_err().to_string();
    assert!(error.contains("multiple") && error.contains("ttyACM3, /dev/ttyACM4"));
    assert_eq!(select_port(Some("COM4")).unwrap(), "COM4");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn board_errors_use_the_host_location() {
    let project = Project::load("examples/hello.mr").unwrap();
    let diagnostic = device_error(&project, "1:4: invalid name").unwrap();
    assert!(diagnostic.contains("hello.mr:1:4: invalid name"));
    assert!(diagnostic.contains('^'));
    assert!(device_error(&project, "interrupted").is_none());
}
