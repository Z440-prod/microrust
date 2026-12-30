use microrust::{Action, Error, Event, Mode, Value, Vm};
use std::fs;

fn simulate(source: &str, mut io: impl FnMut(&mut Vm, Action) -> Value) -> Result<(), Error> {
    let mut vm = Vm::new();
    vm.compile(source).unwrap();
    let mut reply = Value::Unit;
    for _ in 0..4096 {
        match vm.run(reply)? {
            Event::Done => return Ok(()),
            Event::Yield => continue,
            Event::Io(action) => reply = io(&mut vm, action),
        }
    }
    panic!("driver did not terminate");
}

fn spi(module: &str, body: &str, replies: &[&[u8]]) -> (Vec<Vec<u8>>, Result<(), Error>) {
    let driver = fs::read_to_string(format!("libraries/{module}.mr")).unwrap();
    let mut frames = vec![];
    let mut replies = replies.iter();
    let mut selected = false;
    let mut micros = 0;
    let cs = if module == "apa102" {
        ""
    } else {
        "let cs = Pin::out(17); cs.on();"
    };
    let result = simulate(
        &format!("{driver}\nlet bus = Spi::new(1000000); {cs}\n{body}"),
        |vm, action| {
            match action {
                Action::Spi(1_000_000) => return Value::Spi,
                Action::Configure(17, Mode::Output) => {
                    selected = true;
                    return Value::Pin(17, Mode::Output);
                }
                Action::Write(17, Some(high)) => {
                    assert_eq!(selected, high);
                    selected = !high;
                }
                Action::Micros => {
                    micros += 50;
                    return Value::Int(micros);
                }
                Action::SpiByte(byte) => {
                    assert!(!selected && module == "apa102");
                    frames.push(vec![byte]);
                    return Value::Int(0);
                }
                Action::SpiBuffer(buffer, transfer) => {
                    assert_eq!(selected, module != "apa102");
                    let mut bytes = vec![0; vm.buffer_len(buffer).unwrap()];
                    vm.read_buffer(buffer, &mut bytes).unwrap();
                    frames.push(bytes);
                    if transfer {
                        vm.write_buffer(buffer, replies.next().unwrap()).unwrap();
                    }
                }
                other => panic!("unexpected action {other:?}"),
            }
            Value::Unit
        },
    );
    assert!(!selected, "chip select left active");
    assert_eq!(replies.len(), 0);
    (frames, result)
}

#[test]
fn adc_channel_bits_two_high_bits_and_reference_voltage() {
    let (frames, result) = spi(
        "mcp3008",
        "
        assert(mcp3008_raw(bus, cs, 3) == 597);
        assert(mcp3008_volts(bus, cs, 7, 3.0) == 1.5);
    ",
        &[&[0, 2, 0x55], &[0, 2, 0]],
    );
    result.unwrap();
    assert_eq!(frames, [[1, 0xb0, 0], [1, 0xf0, 0]]);
    let (frames, result) = spi("mcp3008", "mcp3008_raw(bus, cs, 8);", &[]);
    assert_eq!(result.unwrap_err().message, "assertion failed");
    assert!(frames.is_empty());
    assert!(
        spi("mcp3008", "mcp3008_raw(bus, cs, 1);", &[&[0, 4, 0]])
            .1
            .is_err()
    );
}

#[test]
fn thermocouple_sign_extension_and_fault_invalidation() {
    let (frames, result) = spi(
        "max31855",
        "
        assert(max31855_read(bus, cs) == 0);
        assert(max31855_celsius() == 25.0 && max31855_junction_celsius() == 25.0);
        assert(max31855_read(bus, cs) == 0);
        assert(max31855_celsius() == -10.0 && max31855_junction_celsius() == -1.0);
        assert(max31855_read(bus, cs) == -1);
        assert(max31855_read(bus, cs) == -1);
        assert(max31855_read(bus, cs) == 1);
        assert(!max31855_valid);
    ",
        &[
            &[1, 0x90, 0x19, 0],
            &[0xff, 0x60, 0xff, 0],
            &[0, 2, 0, 0],
            &[0, 0, 0, 1],
            &[0, 1, 0, 1],
        ],
    );
    result.unwrap();
    assert_eq!(frames, [[0; 4]; 5]);
    assert!(
        spi(
            "max31855",
            "max31855_read(bus, cs); max31855_celsius();",
            &[&[0, 1, 0, 4]]
        )
        .1
        .is_err()
    );
}

#[test]
fn strip_checks_every_pixel_before_clocking_and_sends_bgr() {
    let (frames, result) = spi(
        "apa102",
        "
        let rgb = [apa102_rgb(1,2,3),0xfead00];
        apa102_show(bus, rgb, 5);
    ",
        &[],
    );
    result.unwrap();
    assert_eq!(
        frames,
        [
            vec![0; 4],
            vec![0xe5, 3, 2, 1],
            vec![0xe5, 0, 0xad, 0xfe],
            vec![0]
        ]
    );
    for body in [
        "let px=[0]; apa102_show(bus,px,32);",
        "let px=[0,-1]; apa102_show(bus,px,1);",
    ] {
        let (frames, result) = spi("apa102", body, &[]);
        assert!(frames.is_empty());
        assert_eq!(result.unwrap_err().message, "assertion failed");
    }
}

#[test]
fn matrix_initializes_blanked_before_enabling_all_rows() {
    let (frames, result) = spi(
        "max7219",
        "
        max7219_init(bus, cs, 3);
        let rows=[1,2,4,8,16,32,64,128];
        max7219_show(bus, cs, rows);
    ",
        &[],
    );
    result.unwrap();
    let mut expected = vec![[12, 0], [15, 0], [9, 0], [11, 7], [10, 3]];
    expected.extend((1..=8).map(|i| [i, 0]));
    expected.push([12, 1]);
    expected.extend((0..8).map(|i| [i + 1, 1 << i]));
    assert_eq!(frames, expected);
    let (frames, result) = spi(
        "max7219",
        "let rows=[1,2,3,4,5,6,7,256]; max7219_show(bus,cs,rows);",
        &[],
    );
    assert!(frames.is_empty());
    assert!(result.is_err());
}

#[test]
fn serial_lines_resume_after_timeout_and_resync_after_overflow() {
    let driver = include_str!("../libraries/serial_line.mr");
    let mut input = "café\r\n".bytes().chain([b'x'; 129]).chain(*b"\nOK\n");
    let mut output = vec![];
    let mut ms = 0;
    simulate(
        &format!(
            r#"{driver}
        let port = Uart::new(115200);
        assert(serial_read_line(port, 3) == -1);
        assert(serial_read_line(port, 50) == 5);
        assert(serial_line_text() == "café");
        serial_write_line(port, serial_line_text());
        assert(serial_read_line(port, 200) == -2);
        assert(serial_read_line(port, 50) == 2);
        assert(serial_line_text() == "OK");
        assert(serial_read_line(port, 3) == -1);
    "#
        ),
        |_, action| match action {
            Action::Uart(115200) => Value::Uart,
            Action::Millis => {
                ms += 1;
                Value::Int(ms)
            }
            Action::UartRead => Value::Int(input.next().map_or(-1, i32::from)),
            Action::SleepUs(100) => Value::Unit,
            Action::UartWrite(byte) => {
                output.push(byte);
                Value::Unit
            }
            other => panic!("unexpected action {other:?}"),
        },
    )
    .unwrap();
    assert_eq!(output, "café\n".as_bytes());
    assert!(input.next().is_none());
}

#[test]
fn incomplete_replies_and_invalid_transfers_preserve_buffers() {
    simulate(
        "let bus=I2c::new(4,5); let mut a=[9,8]; bus.read_into(0x20,a);
        assert(a[0]==9 && a[1]==8);",
        |vm, action| match action {
            Action::I2c => Value::I2c,
            Action::I2cReadInto(0x20, None, buf) => {
                assert_eq!(vm.buffer_len(buf), Ok(2));
                assert!(vm.write_buffer(buf, &[1]).is_err());
                assert!(vm.write_buffer(buf, &[2, 3, 4]).is_err());
                let mut short = [99];
                assert!(vm.read_buffer(buf, &mut short).is_err());
                assert_eq!(short, [99]);
                Value::Unit
            }
            other => panic!("unexpected action {other:?}"),
        },
    )
    .unwrap();
    for body in [
        "let a=[1]; s.transfer(a);",
        "let mut a=[1,256]; s.transfer(a);",
        "let a=[0;257]; s.write(a);",
        "let mut invalid=-1; s.transfer_byte(invalid);",
    ] {
        assert!(
            simulate(&format!("let s=Spi::new(10000); {body}"), |_, action| {
                assert_eq!(action, Action::Spi(10000));
                Value::Spi
            })
            .is_err()
        );
    }
    for body in [
        "Spi::new(10000).transfer_byte(-1);",
        "Spi::new(false);",
        "Uart::new(115200).write(123);",
        "Spi::new(100000).transfer_byte(1.0);",
    ] {
        assert!(Vm::new().compile(body).is_err());
    }
}
