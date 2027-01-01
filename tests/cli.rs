#![cfg(feature = "host")]

use std::{fs, path::PathBuf, process::Command};

const HELLO: &str = "Hello, microRust!\n1\n4\n9\n16\n";
const TELEMETRY: &str = "{\"mean\":2048,\"packet\":\"0Af4BwgIMAg=\",\"crc16\":19786}\n";
const BOARD_CASES: [&str; 8] = [
    "tests/board/math.mr",
    "tests/board/samples.mr",
    "tests/board/messages.mr",
    "tests/board/clock.mr",
    "tests/board/ports.mr",
    "tests/board/records.mr",
    "tests/board/control.mr",
    "tests/board/network.mr",
];

fn run(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_microrust"))
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}

fn failure(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_microrust"))
        .args(args)
        .output()
        .unwrap();
    assert!(!output.status.success(), "{args:?} unexpectedly succeeded");
    String::from_utf8(output.stderr).unwrap()
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("microrust-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn write(&self, file: &str, text: &str) {
        fs::write(self.0.join(file), text).unwrap();
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn starter_runs_and_init_never_overwrites() {
    let temp = Scratch::new("init");
    let path = temp.0.join("first project");
    run(&["init", path.to_str().unwrap()]);
    let main = path.join("main.mr");
    assert_eq!(run(&["run", main.to_str().unwrap()]), "Hello, microRust!\n");
    fs::write(&main, "my code").unwrap();
    failure(&["init", path.to_str().unwrap()]);
    assert_eq!(fs::read_to_string(&main).unwrap(), "my code");
}

#[test]
fn modules_use_siblings_once_and_preserve_line_endings() {
    let temp = Scratch::new("imports");
    let main = temp.0.join("main.mr");
    temp.write(
        "main.mr",
        "  mod a; // outer\r\nmod shared;\r\nprint(twice(3));\r\n",
    );
    temp.write("a.mr", "mod shared;\nfn twice(n) { twice_inner(n) }");
    temp.write(
        "shared.mr",
        "// mod missing;\nprint(\"mod missing;\");\nfn twice_inner(n){n*2}// no newline",
    );
    assert_eq!(run(&["run", main.to_str().unwrap()]), "mod missing;\n6\n");
}

#[test]
fn module_errors_point_to_the_original_file() {
    let temp = Scratch::new("diagnostics");
    let path = temp.0.join("main.mr");
    let main = path.to_str().unwrap();
    temp.write("main.mr", "mod math;\nprint(quotient(0));\n");
    temp.write("math.mr", "fn quotient(n) {\n  42 / n\n}");
    let error = failure(&["run", main]);
    assert!(error.contains("math.mr:2:6: division by zero"), "{error}");
    assert!(error.contains("  |   42 / n\n  |      ^"), "{error}");
    assert!(error.contains("help:"), "{error}");
    temp.write("main.mr", "mod math;\nlet n = ;\n");
    let fake = temp.0.join("no-serial-port");
    let port = fake.to_str().unwrap();
    for error in [
        failure(&["check", main]),
        failure(&["run", main]),
        failure(&["send", port, main]),
        failure(&["save", port, main]),
    ] {
        assert!(
            error.contains("main.mr:2:9: expected an expression"),
            "{error}"
        );
    }
    temp.write("math.mr", "// ok\n  @\n");
    let error = failure(&["check", main]);
    assert!(
        error.contains("math.mr:2:3: unexpected character"),
        "{error}"
    );
    assert!(error.contains("imported from"), "{error}");
}

#[test]
fn reject_missing_recursive_unsafe_and_oversized_modules() {
    let temp = Scratch::new("invalid");
    let path = temp.0.join("main.mr");
    let check = ["check", path.to_str().unwrap()];
    temp.write("main.mr", "mod other;\n1");
    assert!(failure(&check).contains("other.mr"));
    temp.write("other.mr", "mod main;");
    assert!(failure(&check).contains("module cycle"));
    temp.write("other.mr", &" ".repeat(microrust::MAX_SOURCE));
    assert!(failure(&check).contains("expanded source exceeds"));
    for invalid in [
        "mod ../other;",
        "mod \"other\";",
        "mod other; 1",
        "{\nmod other;\n}",
    ] {
        temp.write("main.mr", invalid);
        assert!(failure(&check).contains("mod name;"), "{invalid}");
    }
    #[cfg(unix)]
    {
        temp.write("main.mr", "mod indirect;");
        std::os::unix::fs::symlink("other.mr", temp.0.join("indirect.mr")).unwrap();
        assert!(failure(&check).contains("symlink"));
    }
}

#[test]
fn desktop_hello() {
    assert_eq!(run(&["run", "examples/hello.mr"]), HELLO);
}

#[test]
fn desktop_telemetry() {
    assert_eq!(run(&["run", "examples/telemetry.mr"]), TELEMETRY);
    assert_eq!(
        run(&["check", "examples/report.mr"]),
        "examples/report.mr: OK\n"
    );
}

#[test]
fn sensor_project_runs_with_simulated_data_and_checks_with_real_adc() {
    assert_eq!(run(&["run", "examples/monitor/demo.mr"]), "2248\n");
    assert_eq!(
        run(&["check", "examples/monitor/main.mr"]),
        "examples/monitor/main.mr: OK\n"
    );
}

#[test]
fn check_accepts_hardware_code_without_running_it() {
    assert_eq!(
        run(&["check", "examples/temperature.mr"]),
        "examples/temperature.mr: OK\n"
    );
}

#[test]
fn bundled_monitor_is_independent_of_the_original_packages() {
    let dest = Scratch::new("bundle");
    let out = dest.0.join("station.mr");
    let file = out.to_str().unwrap();
    let monitor = "examples/packages/monitor.mr";
    let expected =
        "{\"source\":\"simulated\",\"millivolts\":1650,\"range\":\"normal\",\"radio\":false}\n";
    assert_eq!(run(&["run", monitor]), expected);
    run(&["bundle", monitor, file]);
    let body = fs::read_to_string(file).unwrap();
    assert_eq!(body.matches("mod adc_scale {").count(), 1);
    assert_eq!(body.matches("mod probe {").count(), 1);
    assert!(!body.contains("use probe;"));
    assert_eq!(run(&["run", file]), expected);
    failure(&["bundle", "examples/hello.mr", file]);
    assert_eq!(fs::read_to_string(file).unwrap(), body);
    dest.write("invalid.mr", "print(unknown);");
    failure(&[
        "bundle",
        dest.0.join("invalid.mr").to_str().unwrap(),
        dest.0.join("bad.mr").to_str().unwrap(),
    ]);
    assert!(!dest.0.join("bad.mr").exists());
}

#[test]
fn board_cases_cover_the_complete_native_catalog() {
    let mut source = String::new();
    for path in BOARD_CASES {
        let body = fs::read_to_string(path).unwrap();
        if body.contains("machine::freq()") {
            run(&["check", path]);
        } else {
            assert_eq!(run(&["run", path]), "OK\n", "{path}");
        }
        source.push_str(&body);
    }
    for (module, function, _) in microrust::library::signatures() {
        let call = format!("{module}::{function}(");
        assert!(source.contains(&call), "missing board case for {call}");
    }
}

#[test]
#[ignore = "interrupts MICRORUST_PORT and exercises the standard library and author APIs"]
fn usb_standard_library() {
    let device =
        std::env::var("MICRORUST_PORT").expect("set MICRORUST_PORT to a microRust console");
    for path in BOARD_CASES {
        assert_eq!(run(&["send", &device, path]), "OK\n", "{path}");
    }
    let demo = "examples/environment/demo.mr";
    assert_eq!(run(&["send", &device, demo]), run(&["run", demo]));
    assert_eq!(
        run(&["send", &device, "examples/packages/main.mr"]),
        "1650\n"
    );
    let mv = run(&["send", &device, "examples/packages/onboard.mr"]);
    assert!((0..=3300).contains(&mv.trim().parse::<i32>().unwrap()));
    let output = run(&["send", &device, "examples/packages/monitor.mr"]);
    assert!(
        output.starts_with("{\"source\":\"adc\",\"millivolts\":"),
        "{output}"
    );
    assert!(output.contains("\"range\":\"normal\""), "{output}");
    for package in ["probe/test.mr", "probe/test_limits.mr", "adc_scale/test.mr"] {
        let test = format!("examples/packages/vendor/{package}");
        assert_eq!(run(&["send", &device, &test]), "");
    }
    let project = Scratch::new("usb-modules");
    let entry = project.0.join("main.mr");
    run(&["add", "bme280", project.0.to_str().unwrap()]);
    project.write("main.mr", "mod bme280;\nprint(\"OK\");");
    assert_eq!(run(&["send", &device, entry.to_str().unwrap()]), "OK\n");
    for item in fs::read_dir("libraries").unwrap() {
        let path = item.unwrap().path();
        if path.extension().is_none_or(|s| s != "mr") {
            continue;
        }
        let name = path.file_stem().unwrap().to_str().unwrap();
        run(&["add", name, project.0.to_str().unwrap()]);
        // Check the board compiler and initializers without talking to an external part.
        project.write("main.mr", &format!("mod {name};\nprint(\"OK\");"));
        assert_eq!(
            run(&["send", &device, entry.to_str().unwrap()]),
            "OK\n",
            "{name}"
        );
    }
}

#[test]
#[ignore = "interrupts the script on MICRORUST_PORT and toggles the onboard LED"]
fn usb_hello() {
    let device =
        std::env::var("MICRORUST_PORT").expect("set MICRORUST_PORT to a microRust console");
    assert_eq!(run(&["send", &device, "examples/hello.mr"]), HELLO);
}

#[test]
#[ignore = "interrupts MICRORUST_PORT, uses the die sensor and changes the onboard LED"]
fn usb_sensor_projects_and_recovery() {
    let device =
        std::env::var("MICRORUST_PORT").expect("set MICRORUST_PORT to a microRust console");
    let scratch = Scratch::new("usb");
    scratch.write("bad.mr", "fn read_sample(n: i32) -> i32 {\n    42 / n\n}\n");
    scratch.write("main.mr", "mod bad;\nread_sample(0)");
    let main = scratch.0.join("main.mr");
    let file = main.to_str().unwrap();
    let error = failure(&["send", &device, file]);
    assert!(error.contains("bad.mr:2:8: division by zero"), "{error}");

    let mut source = String::from("print(\"🦀 café\"); //");
    source.push_str(&"x".repeat(microrust::MAX_SOURCE - source.len()));
    scratch.write("main.mr", &source);
    assert_eq!(run(&["send", &device, file]), "🦀 café\n");
    assert_eq!(run(&["send", &device, "examples/telemetry.mr"]), TELEMETRY);
    let report = run(&["send", &device, "examples/report.mr"]);
    assert!(report.starts_with("{\"clock_hz\":"), "{report}");
    assert!(
        report.contains(",\"adc\":") && report.contains(",\"die_c\":"),
        "{report}"
    );
    assert!(report.ends_with("}\n"), "{report}");
    assert_eq!(
        run(&["send", &device, "examples/monitor/demo.mr"]),
        "2248\n"
    );
    let output = run(&["send", &device, "examples/monitor/main.mr"]);
    let lines: Vec<_> = output.lines().collect();
    assert_eq!(lines.len(), 6, "{output}");
    for reading in &lines[..4] {
        assert!(reading.parse::<f32>().unwrap().is_finite());
    }
    assert_eq!(lines[4], "Elapsed ms");
    assert!(lines[5].parse::<u32>().unwrap() >= 64 * 20);
}
