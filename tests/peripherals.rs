use microrust::{
    Action, Event, Value, Vm,
    peripherals::{address, byte, duty, pwm_compare, pwm_hz, pwm_timing},
};

#[test]
fn pwm_covers_every_supported_frequency_at_both_system_clocks() {
    for clock in [125_000_000, 150_000_000] {
        for hz in 10..=100_000 {
            let (div, top) = pwm_timing(clock, hz).unwrap();
            let cycles = (u32::from(top) + 1) * u32::from(div);
            assert!(div > 0 && top < u16::MAX);
            // The chosen period is at most half a counter tick from ideal.
            assert!(2 * (cycles * hz).abs_diff(clock) <= u32::from(div) * hz);
        }
    }
    assert_eq!(pwm_timing(125_000_000, 1000), Ok((2, 62499)));
    assert_eq!(pwm_timing(150_000_000, 1000), Ok((3, 49999)));
    for hz in [i32::MIN, -1, 0, 9, 100001, i32::MAX] {
        assert!(pwm_hz(hz).is_err());
        assert!(pwm_timing(125_000_000, hz as u32).is_err());
    }
    assert!(pwm_timing(0, 10).is_err());
    assert!(pwm_timing(u32::MAX, 10).is_err());
}

#[test]
fn duty_includes_true_low_and_high() {
    for top in [1249, 1499, 49999, 62499, 65534] {
        assert_eq!(pwm_compare(top, 0), Ok(0));
        assert_eq!(pwm_compare(top, 1000), Ok(top + 1));
        for n in 0..=1000 {
            let compare = u32::from(pwm_compare(top, n).unwrap());
            assert!((compare * 1000).abs_diff(u32::from(n) * u32::from(top + 1)) <= 500);
        }
    }
    assert!(duty(-1).is_err());
    assert!(pwm_compare(999, 1001).is_err());
    assert!(pwm_compare(u16::MAX, 1000).is_err());
}

#[test]
fn i2c_rejects_reserved_addresses_and_truncation() {
    for n in -1..=256 {
        assert_eq!(address(n).is_ok(), (0x08..=0x77).contains(&n));
        assert_eq!(byte(n).is_ok(), (0..=255).contains(&n));
    }
}

#[test]
fn sensor_to_pwm_uses_the_register_reply() {
    let mut vm = Vm::new();
    vm.compile(
        "let bus = I2c::new(4, 5);
         let led = Pwm::new(0, 1000);
         let sample = bus.read_reg(0x76, 0xd0);
         led.duty(sample * 5);
         bus.write_reg(0x20, 1, sample);
         led.duty(0);",
    )
    .unwrap();
    let mut reply = Value::Unit;
    for (action, result) in [
        (Action::I2c, Value::I2c),
        (Action::Pwm(1000), Value::Pwm),
        (Action::I2cRead(0x76, 0xd0), Value::Int(96)),
        (Action::Duty(480), Value::Unit),
        (Action::I2cWrite(0x20, 1, 96), Value::Unit),
        (Action::Duty(0), Value::Unit),
    ] {
        assert_eq!(vm.run(reply), Ok(Event::Io(action)));
        reply = result;
    }
    assert_eq!(vm.run(reply), Ok(Event::Done));
}

#[test]
#[cfg(feature = "host")]
fn desktop_reserves_pins_until_reset() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let mut child = Command::new(env!("CARGO_BIN_EXE_microrust"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(
        b"Pwm::new(0, 1000);\nPin::out(0);\n:reset\nPin::out(0);\nPwm::new(0, 500);\n:reset\n\
          I2c::new(4, 5);\nPin::input(4);\nPin::out(5);\n:reset\nPin::input(5);\nI2c::new(4, 5);\n:reset\n\
          Spi::new(1000000);\nPin::input(16);\nPin::out(18);\nPin::out(19);\n:reset\nPin::input(19);\nSpi::new(1000000);\n:reset\n\
          Uart::new(115200);\nPin::input(13);\nPin::out(12);\n:reset\nPin::input(12);\nUart::new(115200);\n:quit\n"
    ).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(errors.contains("GP0 is in use by PWM"), "{errors}");
    assert!(
        errors.contains("GP0 is already configured as GPIO"),
        "{errors}"
    );
    assert_eq!(errors.matches("in use by I2C").count(), 2, "{errors}");
    for (name, count) in [("SPI", 3), ("UART", 2)] {
        assert_eq!(
            errors.matches(&format!("in use by {name}")).count(),
            count,
            "{errors}"
        );
        assert!(
            errors.contains(&format!("{name} pins are already configured as GPIO")),
            "{errors}"
        );
    }
    assert!(
        errors.contains("GP4 or GP5 is already configured as GPIO"),
        "{errors}"
    );
}
