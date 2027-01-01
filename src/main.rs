use microrust::{Action, Event, LED, MAX_SOURCE, Mode, TEMPERATURE, Value, Vm, incomplete};
use project::Project;
use std::{
    env,
    io::{self, BufRead, Write},
    path::Path,
    process::ExitCode,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

mod manifest;
mod packages;
mod project;
mod serial;

static STOP: AtomicBool = AtomicBool::new(false);
const USAGE: &str = concat!(
    "microRust ",
    env!("CARGO_PKG_VERSION"),
    " · interactive Pico scripting

  microrust                       Desktop prompt with simulated pins
  microrust init NAME             Create a starter project in a new directory
  microrust init --lib NAME       Create a versioned library and starter test
  microrust test [DIR]            Run test.mr and test_*.mr on the desktop
  microrust libs [NAME|DIR]       Browse built-ins, bundled modules or a package API
  microrust add NAME|FILE.mr|DIR [DEST]  Install a module or vendor a package
  microrust run FILE              Run locally
  microrust check FILE            Compile without I/O
  microrust bundle FILE OUT.mr    Export a self-contained source file
  microrust repl [PORT]           Connect to a board
  microrust send [PORT] FILE      Run on the board without saving
  microrust save [PORT] FILE      Replace the startup script without running it

Linux can select a single microRust console. Otherwise give /dev/ttyACM0 or COM4.
Connecting interrupts the current script. Press Ctrl-C to stop a loop."
);

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Desktop {
    start: Instant,
    pins: [Option<Mode>; 29],
    levels: [bool; 29],
    led: bool,
    pwm: bool,
    i2c: bool,
    spi: bool,
    uart: bool,
}

impl Desktop {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            pins: [None; 29],
            levels: [false; 29],
            led: false,
            pwm: false,
            i2c: false,
            spi: false,
            uart: false,
        }
    }

    fn perform(&mut self, vm: &Vm, action: Action) -> Result<Value> {
        match action {
            Action::Print(v) => writeln!(io::stdout().lock(), "{}", vm.display(v))?,
            Action::Micros => return Ok(Value::Int(self.start.elapsed().as_micros() as i32)),
            Action::Millis => return Ok(Value::Int(self.start.elapsed().as_millis() as i32)),
            Action::ClockHz => return Err("system clock requires a Pico".into()),
            Action::Network(microrust::Network::Available | microrust::Network::Connected) => {
                return Ok(Value::Bool(false));
            }
            Action::Network(microrust::Network::Disconnect) => return Ok(Value::Unit),
            Action::Network(_) => return Err("network operations require a Pico 2 W".into()),
            Action::Sleep(_) | Action::SleepUs(_) => {
                let mut left = match action {
                    Action::Sleep(ms) => u64::from(ms) * 1000,
                    Action::SleepUs(us) => u64::from(us),
                    _ => unreachable!(),
                };
                while left > 0 && !STOP.load(Ordering::Relaxed) {
                    let step = left.min(10_000);
                    thread::sleep(Duration::from_micros(step));
                    left -= step;
                }
            }
            Action::Pwm(hertz) => {
                if self.pins[0].is_some() {
                    return Err("GP0 is already configured as GPIO".into());
                }
                self.pwm = true;
                writeln!(io::stderr(), "[sim] GP0 PWM {hertz} Hz")?;
                return Ok(Value::Pwm);
            }
            Action::Duty(duty) => {
                if !self.pwm {
                    return Err("configure PWM first".into());
                }
                writeln!(io::stderr(), "[sim] duty {duty}/1000")?;
            }
            Action::I2c => {
                if self.pins[4].is_some() || self.pins[5].is_some() {
                    return Err("GP4 or GP5 is already configured as GPIO".into());
                }
                self.i2c = true;
                return Ok(Value::I2c);
            }
            Action::I2cRead(..)
            | Action::I2cWrite(..)
            | Action::I2cReadInto(..)
            | Action::I2cWriteFrom(..)
            | Action::I2cProbe(_) => {
                return Err("I2C transfer needs a real Pico".into());
            }
            Action::Spi(_) => {
                if [16, 18, 19].iter().any(|&p| self.pins[p].is_some()) {
                    return Err("SPI pins are already configured as GPIO".into());
                }
                self.spi = true;
                return Ok(Value::Spi);
            }
            Action::Uart(_) => {
                if self.pins[12].is_some() || self.pins[13].is_some() {
                    return Err("UART pins are already configured as GPIO".into());
                }
                self.uart = true;
                return Ok(Value::Uart);
            }
            Action::SpiByte(_) | Action::SpiBuffer(..) => {
                return Err("SPI transfer needs a real Pico".into());
            }
            Action::UartRead | Action::UartWrite(_) | Action::UartWriteFrom(_) => {
                return Err("UART transfer needs a real Pico".into());
            }
            Action::Configure(16 | 18 | 19, _) if self.spi => {
                return Err("GPIO in use by SPI".into());
            }
            Action::Configure(12 | 13, _) if self.uart => return Err("GPIO in use by UART".into()),
            Action::Configure(0, _) if self.pwm => return Err("GP0 is in use by PWM".into()),
            Action::Configure(4 | 5, _) if self.i2c => {
                return Err("GP4 and GP5 are in use by I2C".into());
            }
            Action::Configure(pin, mode) => {
                self.pins[pin as usize] = Some(mode);
                self.levels[pin as usize] = mode == Mode::PullUp;
                return Ok(Value::Pin(pin, mode));
            }
            Action::Read(LED, _) => return Ok(Value::Bool(self.led)),
            Action::Read(TEMPERATURE, _) => return Err("temperature ADC needs a real Pico".into()),
            Action::Read(pin, mode) => {
                if self.pins[pin as usize] != Some(mode) {
                    return Err("pin mode changed".into());
                }
                if mode == Mode::Analog {
                    return Err("analog input needs a real Pico".into());
                }
                return Ok(Value::Bool(self.levels[pin as usize]));
            }
            Action::Write(pin, state) => {
                let level = if pin == LED {
                    &mut self.led
                } else {
                    if self.pins[pin as usize] != Some(Mode::Output) {
                        return Err("pin mode changed".into());
                    }
                    &mut self.levels[pin as usize]
                };
                *level = state.unwrap_or(!*level);
                let label = if pin == LED {
                    "LED".into()
                } else {
                    format!("GP{pin}")
                };
                writeln!(
                    io::stderr(),
                    "[sim] {label} {}",
                    if *level { "on" } else { "off" }
                )?;
            }
        }
        Ok(Value::Unit)
    }

    fn execute(&mut self, vm: &mut Vm, project: Option<&Project>) -> Result<()> {
        let report = |at: microrust::Position, message: &str| match project {
            Some(p) => p.explain(at, message),
            None => format!("{}:{}: {message}", at.line, at.column),
        };
        STOP.store(false, Ordering::Relaxed);
        let mut reply = Value::Unit;
        loop {
            if STOP.load(Ordering::Relaxed) {
                vm.stop();
                return Err("interrupted".into());
            }
            reply = match vm.run(reply).map_err(|e| report(e.at, e.message))? {
                Event::Done => return Ok(()),
                Event::Yield => Value::Unit,
                Event::Io(action) => match self.perform(vm, action) {
                    Ok(value) => value,
                    Err(msg) if vm.io_error(&msg.to_string()) => Value::Unit,
                    Err(msg) => return Err(report(vm.position(), &msg.to_string()).into()),
                },
            };
        }
    }

    fn prompt(&mut self, vm: &mut Vm) -> Result<()> {
        println!(
            "microRust {} · desktop simulation · :help",
            env!("CARGO_PKG_VERSION")
        );
        let stdin = io::stdin();
        let mut input = stdin.lock();
        let mut source = String::new();
        loop {
            print!("{}", if source.is_empty() { "mr> " } else { "..> " });
            io::stdout().flush()?;
            if input.read_line(&mut source)? == 0 {
                break;
            }
            if source.len() <= MAX_SOURCE && incomplete(&source) {
                continue;
            }
            match source.trim() {
                ":quit" | ":q" => break,
                ":reset" => {
                    vm.clear();
                    *self = Self::new();
                }
                ":mem" => println!("{}", vm.resources()),
                ":help" => println!(
                    ":mem    show retained memory\n:reset  clear session\n:quit   exit\nTry: let led = Pin::led();\n     led.toggle();\n     led.read()"
                ),
                "" => {}
                _ => {
                    if let Err(e) = vm.compile(&source) {
                        let number = usize::from(e.at.line);
                        let line = source
                            .split('\n')
                            .nth(number.saturating_sub(1))
                            .unwrap_or_default();
                        eprintln!(
                            "{}",
                            project::diagnostic(
                                Path::new("<prompt>"),
                                number,
                                line,
                                e.at.column,
                                e.message
                            )
                        );
                    } else if let Err(e) = self.execute(vm, None) {
                        vm.stop();
                        eprintln!("error {e}");
                    }
                }
            }
            source.clear();
        }
        Ok(())
    }
}

fn test(dir: &str, vm: &mut Vm) -> Result<()> {
    let paths = packages::tests(Path::new(dir))?;
    if paths.is_empty() {
        return Err(format!("{dir}: no test.mr or test_*.mr files found").into());
    }
    for path in &paths {
        let project = Project::load(path)?;
        project.check_test()?;
        vm.clear();
        project.compile(vm)?;
        Desktop::new().execute(vm, Some(&project))?;
        println!("{}: OK", path.display());
    }
    println!("Passed {} test file(s).", paths.len());
    Ok(())
}

fn cli() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let mut vm = Vm::new();
    ctrlc::set_handler(|| STOP.store(true, Ordering::Relaxed))?;
    match args.as_slice() {
        [] => Desktop::new().prompt(&mut vm),
        [opt] if opt == "--help" || opt == "-h" => {
            println!("{USAGE}");
            Ok(())
        }
        [opt] if opt == "--version" => {
            println!("microRust {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        [cmd, name] if cmd == "init" && !name.starts_with('-') => project::init(name),
        [cmd, flag, name] if cmd == "init" && flag == "--lib" => packages::init(name, &mut vm),
        [cmd] if cmd == "test" => test(".", &mut vm),
        [cmd, dir] if cmd == "test" => test(dir, &mut vm),
        [cmd, file, out] if cmd == "bundle" => {
            let project = Project::load(file)?;
            project.compile(&mut vm)?;
            packages::bundle(project.source, out)
        }
        [cmd] if cmd == "libs" => packages::list(None, &mut vm),
        [cmd, name] if cmd == "libs" => packages::list(Some(name), &mut vm),
        [cmd, name] if cmd == "add" => packages::add(name, ".", &mut vm),
        [cmd, name, dir] if cmd == "add" => packages::add(name, dir, &mut vm),
        [cmd] if cmd == "repl" => serial::terminal(None),
        [cmd, port] if cmd == "repl" => serial::terminal(Some(port)),
        [cmd, rest @ ..] if matches!(cmd.as_str(), "run" | "check" | "send" | "save") => {
            let (port, file) = match rest {
                [file] => (None, file),
                [port, file] if cmd == "send" || cmd == "save" => (Some(port.as_str()), file),
                _ => return Err(USAGE.into()),
            };
            let project = Project::load(file)?;
            project.compile(&mut vm)?;
            match cmd.as_str() {
                "run" => Desktop::new().execute(&mut vm, Some(&project)),
                "check" => {
                    println!("{file}: OK");
                    Ok(())
                }
                _ => serial::transfer(port, &project, cmd == "save"),
            }
        }
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    match cli() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[test]
fn simulator_checks_pin_ownership_and_requires_real_i2c_transfers() {
    let vm = Vm::new();
    for (pin, peripheral) in [(0, Action::Pwm(1000)), (4, Action::I2c), (5, Action::I2c)] {
        let gpio = Action::Configure(pin, Mode::Input);
        for (first, second) in [(peripheral, gpio), (gpio, peripheral)] {
            let mut desktop = Desktop::new();
            desktop.perform(&vm, first).unwrap();
            assert!(desktop.perform(&vm, second).is_err());
        }
    }
    let mut desktop = Desktop::new();
    assert_eq!(desktop.perform(&vm, Action::I2c).unwrap(), Value::I2c);
    for action in [Action::I2cRead(0x20, 1), Action::I2cWrite(0x20, 1, 3)] {
        assert_eq!(
            desktop.perform(&vm, action).unwrap_err().to_string(),
            "I2C transfer needs a real Pico"
        );
    }
    assert_eq!(desktop.perform(&vm, Action::Pwm(1000)).unwrap(), Value::Pwm);
    assert_eq!(
        desktop.perform(&vm, Action::Duty(500)).unwrap(),
        Value::Unit
    );
}
