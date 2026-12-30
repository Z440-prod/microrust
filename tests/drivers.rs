use microrust::{Action, Error, Event, Value, Vm};
use std::fs;

#[derive(Clone, Copy, Debug)]
enum Step<'a> {
    Read(u8, Option<u8>, &'a [u8]),
    Write(u8, &'a [u8]),
    Wait(u32),
}
use Step::*;

// Match each transaction on the wire, including repeated-start register reads.
#[track_caller]
fn run(module: &str, body: &str, steps: &[Step<'_>]) -> Result<(), Error> {
    let source = fs::read_to_string(format!("libraries/{module}.mr")).unwrap();
    run_source(module, &source, body, steps)
}

#[track_caller]
fn run_source(module: &str, source: &str, body: &str, steps: &[Step<'_>]) -> Result<(), Error> {
    let mut vm = Vm::new();
    vm.compile(&format!("{source}\nlet bus = I2c::new(4, 5);\n{body}"))
        .unwrap_or_else(|e| panic!("{module}: {e}\n{body}"));
    let mut steps = steps.iter().copied();
    let mut reply = Value::Unit;
    for _ in 0..1024 {
        let action = match vm.run(reply) {
            Ok(Event::Yield) => continue,
            Ok(Event::Io(Action::I2c)) => {
                reply = Value::I2c;
                continue;
            }
            Ok(Event::Io(action)) => action,
            end => {
                assert_eq!(steps.len(), 0, "{module}: {end:?}, next {:?}", steps.next());
                return end.map(|_| ());
            }
        };
        reply = match (action, steps.next()) {
            (Action::Sleep(ms), Some(Wait(delay))) if ms == delay => Value::Unit,
            (Action::I2cRead(a, r), Some(Read(addr, Some(reg), [byte])))
                if (a, r) == (addr, reg) =>
            {
                Value::Int(i32::from(*byte))
            }
            (Action::I2cReadInto(a, r, buf), Some(Read(addr, reg, data)))
                if (a, r) == (addr, reg) =>
            {
                vm.write_buffer(buf, data).unwrap();
                Value::Unit
            }
            (Action::I2cWrite(a, r, b), Some(Write(addr, data))) if a == addr => {
                assert_eq!([r, b], data);
                Value::Unit
            }
            (Action::I2cWriteFrom(a, buf), Some(Write(addr, data))) if a == addr => {
                let mut actual = [0; 256];
                let len = vm.read_buffer(buf, &mut actual).unwrap();
                assert_eq!(&actual[..len], data);
                Value::Unit
            }
            pair => panic!("{module}: unexpected action and expected step {pair:?}"),
        };
    }
    panic!("{module} did not terminate");
}

#[test]
fn bosch_environment_uses_factory_coefficients_and_checks_for_humidity() {
    let driver = include_str!("../examples/environment/bme280.mr");
    let trim = [
        112, 107, 67, 103, 24, 252, 125, 142, 67, 214, 208, 11, 39, 11, 140, 0, 249, 255, 140, 60,
        248, 198, 112, 23, 0, 75,
    ];
    let frame = [0x65, 0x5a, 0xc0, 0x7e, 0xed, 0, 0x75, 0x30];
    let mut steps = vec![
        Read(0x76, Some(0xd0), &[0x60]),
        Read(0x76, Some(0xf3), &[0]),
        Read(0x76, Some(0xf4), &[0]),
        Read(0x76, Some(0x88), &trim),
        Read(0x76, Some(0xe1), &[0x6a, 1, 0, 20, 0x25, 3, 30]),
        Write(0x76, &[0xf2, 1]),
        Write(0x76, &[0xf4, 0x25]),
        Wait(15),
        Read(0x76, Some(0xf3), &[0]),
        Read(0x76, Some(0xf4), &[0x24]),
        Read(0x76, Some(0xf7), &frame),
    ];
    let sample = "assert(bme280_read(bus,0x76));
        assert(math::fabs(bme280_celsius()-25.08248)<0.001);
        assert(math::fabs(bme280_pa()-100653.25)<0.1);
        assert(math::fabs(bme280_humidity()-50.72677)<0.001);";
    run_source("bme280", driver, sample, &steps).unwrap();
    steps.extend([
        Read(0x77, Some(0xd0), &[0x58]),
        Read(0x77, Some(0xf3), &[0]),
        Read(0x77, Some(0xf4), &[0]),
        Read(0x77, Some(0x88), &trim),
        Write(0x77, &[0xf4, 0x25]),
        Wait(15),
        Read(0x77, Some(0xf3), &[0]),
        Read(0x77, Some(0xf4), &[0x24]),
        Read(0x77, Some(0xf7), &frame[..6]),
    ]);
    let both = format!(
        "{sample}
        assert(!bme280_read(bus,0x77));
        assert(math::fabs(bme280_pa()-100653.25)<0.1);"
    );
    run_source("bmp280", driver, &both, &steps).unwrap();
    assert_eq!(
        run_source(
            "bmp280",
            driver,
            &format!("{both} bme280_humidity();"),
            &steps
        )
        .unwrap_err()
        .message,
        "assertion failed"
    );
    for (n, reply) in [
        (0, Read(0x76, Some(0xd0), &[0x61])),
        (1, Read(0x76, Some(0xf3), &[1])),
        (2, Read(0x76, Some(0xf4), &[3])),
        (8, Read(0x76, Some(0xf3), &[8])),
        (9, Read(0x76, Some(0xf4), &[0x25])),
        (10, Read(0x76, Some(0xf7), &[0x80, 0, 0, 0, 0, 0, 0, 0])),
        (10, Read(0x76, Some(0xf7), &[0, 0, 0, 0x80, 0, 0, 0, 0])),
        (10, Read(0x76, Some(0xf7), &[0, 0, 0, 0, 0, 0, 0x80, 0])),
    ] {
        let mut bad = steps[..n].to_vec();
        bad.push(reply);
        assert_eq!(
            run_source("bme280", driver, "bme280_read(bus,0x76);", &bad)
                .unwrap_err()
                .message,
            "assertion failed"
        );
    }
}

#[track_caller]
fn rejected(module: &str, body: &str, steps: &[Step<'_>]) {
    assert_eq!(
        run(module, body, steps).unwrap_err().message,
        "assertion failed",
        "{body}"
    );
}

#[test]
fn tmp102_signed_normal_and_extended_modes() {
    run(
        "tmp102",
        "
        assert(tmp102_celsius(bus, 0x48) == 25.0);
        assert(tmp102_celsius(bus, 0x49) == -25.0);
        assert(tmp102_celsius(bus, 0x4a) == 150.0);
        assert(tmp102_celsius(bus, 0x4b) == -0.0625);",
        &[
            Read(0x48, Some(0), &[0x19, 0x00]),
            Read(0x49, Some(0), &[0xe7, 0x00]),
            Read(0x4a, Some(0), &[0x4b, 0x01]),
            Read(0x4b, Some(0), &[0xff, 0xf9]),
        ],
    )
    .unwrap();
}

#[test]
fn bh1750_one_shot_uses_separate_commands_and_a_plain_read() {
    run(
        "bh1750",
        "assert(bh1750_lux(bus, 0x5c) == 1000.0);",
        &[
            Write(0x5c, &[1]),
            Write(0x5c, &[0x20]),
            Wait(180),
            Read(0x5c, None, &[4, 0xb0]),
        ],
    )
    .unwrap();
}

#[test]
fn sht31_checks_each_word_and_invalidates_the_previous_sample() {
    let good = [
        Write(0x44, &[0x24, 0]),
        Wait(16),
        Read(0x44, None, &[0x66, 0x66, 0x93, 0xff, 0xff, 0xac]),
    ];
    run(
        "sht31",
        "
        assert(sht31_crc(0xbeef) == 0x92);
        assert(sht31_read(bus, 0x44));
        assert(sht31_celsius() == 25.0 && sht31_humidity() == 100.0);",
        &good,
    )
    .unwrap();
    for index in [2, 5] {
        let mut bad = [0x66, 0x66, 0x93, 0xff, 0xff, 0xac];
        bad[index] ^= 1;
        run(
            "sht31",
            "assert(!sht31_read(bus, 0x44));",
            &[good[0], good[1], Read(0x44, None, &bad)],
        )
        .unwrap();
        rejected(
            "sht31",
            "
            sht31_read(bus, 0x44);
            sht31_read(bus, 0x44);
            sht31_celsius();",
            &[
                good[0],
                good[1],
                good[2],
                good[0],
                good[1],
                Read(0x44, None, &bad),
            ],
        );
    }
}

#[test]
fn ina219_discards_bus_status_and_sign_extends_the_shunt() {
    run(
        "ina219",
        "
        assert(ina219_bus_mv(bus, 0x40) == 12000);
        assert(ina219_shunt_uv(bus, 0x4f) == -40000);
        assert(ina219_shunt_uv(bus, 0x40) == 10);",
        &[
            Read(0x40, Some(2), &[0x5d, 0xc3]),
            Read(0x4f, Some(1), &[0xf0, 0x60]),
            Read(0x40, Some(1), &[0, 1]),
        ],
    )
    .unwrap();
}

#[test]
fn ads1115_checks_ready_before_start_and_before_reading_the_sample() {
    let idle = Read(0x48, Some(1), &[0x85, 0x83]);
    let busy = Read(0x48, Some(1), &[0x73, 0x83]);
    let start = Write(0x48, &[1, 0xf3, 0x83]);
    run(
        "ads1115",
        "
        assert(ads1115_volts(bus, 0x48, 3) == 2.5);
        assert(ads1115_raw(bus, 0x48, 0) == -1);",
        &[
            idle,
            start,
            Wait(3),
            busy,
            Wait(3),
            Read(0x48, Some(1), &[0xf3, 0x83]),
            Read(0x48, Some(0), &[0x4e, 0x20]),
            idle,
            Write(0x48, &[1, 0xc3, 0x83]),
            Wait(3),
            Read(0x48, Some(1), &[0xc3, 0x83]),
            Read(0x48, Some(0), &[0xff, 0xff]),
        ],
    )
    .unwrap();
    let call = "ads1115_raw(bus, 0x48, 3);";
    rejected("ads1115", call, &[busy]);
    let mut timeout = vec![idle, start];
    for _ in 0..5 {
        timeout.extend([Wait(3), busy]);
    }
    rejected("ads1115", call, &timeout);
}

#[test]
fn mpu6050_checks_identity_and_decodes_one_coherent_burst() {
    rejected(
        "mpu6050",
        "mpu6050_init(bus, 0x68);",
        &[Read(0x68, Some(0x75), &[0])],
    );
    run(
        "mpu6050",
        "
        mpu6050_init(bus, 0x69);
        mpu6050_read(bus, 0x69);
        assert(mpu6050_accel_g(0) == 1.0 && mpu6050_accel_g(1) == -0.5);
        assert(mpu6050_accel_g(2) == -2.0);
        assert(mpu6050_celsius() == 37.53);
        assert(mpu6050_gyro_dps(0) == -1.0 && mpu6050_gyro_dps(1) == 2.0);
        assert(mpu6050_raw(6) == 32767);",
        &[
            Read(0x69, Some(0x75), &[0x68]),
            Write(0x69, &[0x6b, 1]),
            Write(0x69, &[0x6c, 0]),
            Write(0x69, &[0x1b, 0]),
            Write(0x69, &[0x1c, 0]),
            Wait(100),
            Read(
                0x69,
                Some(0x3b),
                &[
                    0x40, 0, 0xe0, 0, 0x80, 0, 1, 0x54, 0xff, 0x7d, 1, 6, 0x7f, 0xff,
                ],
            ),
        ],
    )
    .unwrap();
}

#[test]
fn ds3231_writes_valid_bcd_and_reads_leap_day_in_both_hour_modes() {
    let ok = Read(0x68, Some(0x0f), &[0x08]);
    let stopped = Read(0x68, Some(0x0f), &[0x88]);
    run(
        "ds3231",
        "
        let initial = [2024, 2, 29, 4, 23, 58, 59];
        let mut time = [0; 7];
        assert(!ds3231_read(bus, time) && time.sum() == 0);
        ds3231_set(bus, initial);
        assert(ds3231_read(bus, time));
        for i in 0..7 { assert(time[i] == initial[i]); }
        assert(ds3231_read(bus, time) && time[4] == 0);
        assert(ds3231_read(bus, time) && time[4] == 12);
        assert(ds3231_read(bus, time) && time[4] == 13);",
        &[
            stopped,
            Write(0x68, &[0, 0x59, 0x58, 0x23, 4, 0x29, 2, 0x24]),
            stopped,
            Write(0x68, &[0x0f, 0x0b]),
            ok,
            Read(0x68, Some(0), &[0x59, 0x58, 0x23, 4, 0x29, 2, 0x24]),
            ok,
            Read(0x68, Some(0), &[0, 0, 0x52, 4, 0x29, 2, 0x24]),
            ok,
            Read(0x68, Some(0), &[0, 0, 0x72, 4, 0x29, 2, 0x24]),
            ok,
            Read(0x68, Some(0), &[0, 0, 0x61, 4, 0x29, 2, 0x24]),
        ],
    )
    .unwrap();
    for invalid in [
        [0x1a, 0, 0, 1, 1, 1, 0],
        [0, 0, 0x40, 1, 1, 1, 0],
        [0, 0, 0, 1, 1, 0x81, 0],
    ] {
        rejected(
            "ds3231",
            "let mut date = [0; 7]; ds3231_read(bus, date);",
            &[ok, Read(0x68, Some(0), &invalid)],
        );
    }
}

#[test]
fn mcp23017_preserves_neighbors_and_preloads_latches_on_both_ports() {
    run(
        "mcp23017",
        "
        mcp23017_output(bus, 0x20, 15, true);
        mcp23017_set(bus, 0x20, 15, false);
        mcp23017_input(bus, 0x20, 3, true);
        assert(mcp23017_read(bus, 0x20, 3));
        mcp23017_input(bus, 0x20, 9, false);
        assert(!mcp23017_read(bus, 0x20, 9));",
        &[
            Read(0x20, Some(0x15), &[0x49]),
            Write(0x20, &[0x15, 0xc9]),
            Read(0x20, Some(1), &[0xa5]),
            Write(0x20, &[1, 0x25]),
            Read(0x20, Some(0x15), &[0xc9]),
            Write(0x20, &[0x15, 0x49]),
            Read(0x20, Some(0), &[0x51]),
            Write(0x20, &[0, 0x59]),
            Read(0x20, Some(0x0c), &[0x23]),
            Write(0x20, &[0x0c, 0x2b]),
            Read(0x20, Some(0x12), &[8]),
            Read(0x20, Some(1), &[0x25]),
            Write(0x20, &[1, 0x27]),
            Read(0x20, Some(0x0d), &[0x23]),
            Write(0x20, &[0x0d, 0x21]),
            Read(0x20, Some(0x13), &[0xfd]),
        ],
    )
    .unwrap();
}

#[test]
fn pca9685_programs_prescale_while_asleep_and_handles_true_on_and_off() {
    let awake = Read(0x40, Some(0), &[0x20]);
    run(
        "pca9685",
        "
        pca9685_init(bus, 0x40, 50);
        pca9685_ticks(bus, 0x40, 0, 0);
        pca9685_ticks(bus, 0x40, 15, 4096);
        pca9685_ticks(bus, 0x40, 3, 0xabc);",
        &[
            Read(0x40, Some(0), &[0x11]),
            Write(0x40, &[0xfd, 0x10]),
            Write(0x40, &[0, 0x30]),
            Write(0x40, &[1, 4]),
            Write(0x40, &[0xfe, 121]),
            Write(0x40, &[0, 0x20]),
            Wait(1),
            awake,
            Write(0x40, &[6, 0, 0, 0, 16]),
            awake,
            Write(0x40, &[0x42, 0, 16, 0, 0]),
            awake,
            Write(0x40, &[0x12, 0, 0, 0xbc, 0xa]),
        ],
    )
    .unwrap();
    rejected(
        "pca9685",
        "pca9685_init(bus, 0x40, 50);",
        &[Read(0x40, Some(0), &[0x40])],
    );
    rejected(
        "pca9685",
        "pca9685_ticks(bus, 0x40, 1, 1024);",
        &[Read(0x40, Some(0), &[0x11])],
    );
}

#[test]
fn ssd1306_blanks_every_page_then_writes_columns_and_pixels() {
    let mut blank = [0; 129];
    blank[0] = 0x40;
    let positions: Vec<_> = (0..8).map(|p| [0, 0xb0 + p, 0, 0x10]).collect();
    let mut steps = vec![Write(
        0x3c,
        &[
            0, 0xae, 0xd5, 0x80, 0xa8, 63, 0xd3, 0, 0x40, 0x20, 2, 0xa1, 0xc8, 0xda, 0x12, 0x81,
            0x7f, 0xd9, 0xf1, 0xdb, 0x20, 0x2e, 0xa4, 0xa6,
        ],
    )];
    for cmd in &positions {
        steps.extend([Write(0x3c, cmd), Write(0x3c, &blank)]);
    }
    let mut page = [0x55; 129];
    page[0] = 0x40;
    page[1] = 0x54;
    page[64] = 0xaa;
    page[128] = 0xd5;
    steps.extend([
        Write(0x3c, &[0, 0x8d, 0x14, 0xaf]),
        Wait(100),
        Write(0x3c, &positions[7]),
        Write(0x3c, &page),
    ]);
    run(
        "ssd1306",
        "
        ssd1306_init(bus, 0x3c);
        ssd1306_fill(0x55);
        ssd1306_column(63, 0xaa);
        ssd1306_pixel(0, 0, false);
        ssd1306_pixel(127, 7, true);
        ssd1306_show(bus, 0x3c, 7);",
        &steps,
    )
    .unwrap();
}

#[test]
fn debounce_resets_the_timer_on_each_bounce_and_survives_wraparound() {
    run(
        "debounce",
        "
        let mut key = [0; 3];
        let mut other = [0; 3];
        assert(!debounce_update(key, true, 0, 20));
        assert(!debounce_update(key, false, 5, 20));
        assert(!debounce_update(key, true, 9, 20));
        assert(!debounce_update(key, true, 28, 20));
        assert(debounce_update(key, true, 29, 20));
        assert(!debounce_update(other, false, 29, 20));
        assert(debounce_update(key, false, 2147483640, 20));
        assert(debounce_update(key, false, -2147483637, 20));
        assert(!debounce_update(key, false, -2147483636, 20));
        assert(debounce_update(other, true, 30, 0));",
        &[],
    )
    .unwrap();
}

#[test]
fn out_of_range_inputs_fail_before_any_device_transfer() {
    for (name, body) in [
        ("tmp102", "tmp102_celsius(bus, 0x4c);"),
        ("bh1750", "bh1750_lux(bus, 0x24);"),
        ("sht31", "sht31_read(bus, 0x46);"),
        ("sht31", "sht31_humidity();"),
        ("ina219", "ina219_bus_mv(bus, 0x50);"),
        ("ads1115", "ads1115_raw(bus, 0x48, 4);"),
        ("mpu6050", "mpu6050_read(bus, 0x6a);"),
        ("mpu6050", "mpu6050_gyro_dps(3);"),
        ("ds3231", "let d=[2023,2,29,3,12,0,0]; ds3231_set(bus,d);"),
        ("ds3231", "let d=[2100,1,1,1,0,0,0]; ds3231_set(bus,d);"),
        ("mcp23017", "mcp23017_set(bus, 0x20, 16, false);"),
        ("mcp23017", "mcp23017_input(bus, 0x20, 7, true);"),
        ("mcp23017", "mcp23017_read(bus, 0x20, 15);"),
        ("pca9685", "pca9685_init(bus, 0x70, 50);"),
        ("pca9685", "pca9685_init(bus, 0x40, 23);"),
        ("pca9685", "pca9685_ticks(bus, 0x40, 16, 100);"),
        ("pca9685", "pca9685_ticks(bus, 0x40, 1, 4097);"),
        ("ssd1306", "ssd1306_show(bus, 0x3c, 8);"),
        ("ssd1306", "ssd1306_pixel(0, -1, true);"),
        ("ssd1306", "ssd1306_column(128, 0);"),
        ("debounce", "let mut k=[0;2]; debounce_update(k,true,0,20);"),
        ("debounce", "let mut k=[0;3]; debounce_update(k,true,0,-1);"),
    ] {
        rejected(name, body, &[]);
    }
}
