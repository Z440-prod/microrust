use microrust::{Action, Event, LED, MAX_SOURCE, Mode, TEMPERATURE, Value, Vm, incomplete};
use std::{
    env, fs,
    io::{self, BufRead, Write},
    process::ExitCode,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

mod serial;

static STOP: AtomicBool = AtomicBool::new(false);
const USAGE: &str = "microRust 0.1 · interactive Pico scripting

  microrust                       Desktop prompt with simulated pins
  microrust run FILE              Run locally
  microrust check FILE            Compile without I/O
  microrust repl PORT             Connect to a board
  microrust send PORT FILE        Run on the board without saving
  microrust save PORT FILE        Install a startup script without running it

Use a USB serial path such as /dev/ttyACM0 or COM4. Press Ctrl-C to stop a loop.";

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Desktop {
    start: Instant,
    pins: [Option<Mode>; 29],
    levels: [bool; 29],
    led: bool,
}

impl Desktop {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            pins: [None; 29],
            levels: [false; 29],
            led: false,
        }
    }

    fn perform(&mut self, vm: &Vm, action: Action) -> Result<Value> {
        match action {
            Action::Print(v) => writeln!(io::stdout().lock(), "{}", vm.display(v))?,
            Action::Micros => return Ok(Value::Int(self.start.elapsed().as_micros() as i32)),
            Action::Millis => return Ok(Value::Int(self.start.elapsed().as_millis() as i32)),
            Action::Sleep(ms) => {
                let mut left = ms;
                while left > 0 && !STOP.load(Ordering::Relaxed) {
                    let step = left.min(10);
                    thread::sleep(Duration::from_millis(step.into()));
                    left -= step;
                }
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

    fn execute(&mut self, vm: &mut Vm, source: &str) -> Result<()> {
        vm.compile(source).map_err(|e| e.to_string())?;
        STOP.store(false, Ordering::Relaxed);
        let mut reply = Value::Unit;
        loop {
            if STOP.load(Ordering::Relaxed) {
                vm.stop();
                return Err("interrupted".into());
            }
            reply = match vm.run(reply).map_err(|e| e.to_string())? {
                Event::Done => return Ok(()),
                Event::Yield => Value::Unit,
                Event::Io(action) => self.perform(vm, action).map_err(|msg| {
                    let at = vm.position();
                    format!("{}:{}: {msg}", at.line, at.column)
                })?,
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
                ":help" => println!(
                    ":reset  clear session\n:quit   exit\nTry: let led = Pin::led();\n     led.toggle();\n     led.read()"
                ),
                "" => {}
                _ => {
                    if let Err(e) = self.execute(vm, &source) {
                        eprintln!("error {e}");
                    }
                }
            }
            source.clear();
        }
        Ok(())
    }
}

fn read_source(path: &str) -> Result<String> {
    let source = fs::read_to_string(path)?;
    if source.len() > MAX_SOURCE {
        return Err("source exceeds 3840 bytes".into());
    }
    Ok(source)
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
        [cmd, file] if cmd == "run" => Desktop::new().execute(&mut vm, &read_source(file)?),
        [cmd, file] if cmd == "check" => {
            vm.compile(&read_source(file)?)
                .map_err(|e| format!("{file}:{e}"))?;
            println!("{file}: OK");
            Ok(())
        }
        [cmd, port] if cmd == "repl" => serial::terminal(port),
        [cmd, port, file] if cmd == "send" || cmd == "save" => {
            let source = read_source(file)?;
            vm.compile(&source).map_err(|e| format!("{file}:{e}"))?;
            serial::transfer(port, &source, cmd == "save")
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
