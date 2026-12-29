#![cfg(feature = "host")]

use std::process::Command;

const HELLO: &str = "Hello, microRust!\n1\n4\n9\n16\n";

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

#[test]
fn desktop_hello() {
    assert_eq!(run(&["run", "examples/hello.mr"]), HELLO);
}

#[test]
fn check_accepts_hardware_code_without_running_it() {
    assert_eq!(
        run(&["check", "examples/temperature.mr"]),
        "examples/temperature.mr: OK\n"
    );
}

#[test]
#[ignore = "interrupts the script on MICRORUST_PORT and toggles the onboard LED"]
fn usb_hello() {
    let device =
        std::env::var("MICRORUST_PORT").expect("set MICRORUST_PORT to a microRust console");
    assert_eq!(run(&["send", &device, "examples/hello.mr"]), HELLO);
}
