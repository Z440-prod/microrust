use microrust::{Action, Error, Event, Value, Vm};
use std::f64::consts::{E, FRAC_PI_2, FRAC_PI_4, PI, TAU};

#[track_caller]
fn run(source: &str) -> Result<Vec<Value>, Error> {
    let mut vm = Vm::new();
    vm.compile(source)?;
    let mut output = Vec::new();
    for _ in 0..10_000 {
        match vm.run(Value::Unit)? {
            Event::Done => return Ok(output),
            Event::Yield => (),
            Event::Io(Action::Print(v)) => output.push(v),
            Event::Io(other) => panic!("unexpected I/O {other:?}"),
        }
    }
    panic!("program did not terminate");
}

#[track_caller]
fn floats(cases: &[(&str, f64)]) {
    let source: String = cases
        .iter()
        .map(|(expr, _)| format!("print({expr});\n"))
        .collect();
    let values = run(&source).unwrap();
    assert_eq!(values.len(), cases.len());
    for (&(expr, expected), actual) in cases.iter().zip(values) {
        let Value::Float(value) = actual else {
            panic!("{expr} gave {actual:?}")
        };
        let tolerance = 0.000002 * expected.abs().max(0.000001);
        assert!(
            (f64::from(value) - expected).abs() <= tolerance,
            "{expr} gave {value}, expected {expected}"
        );
    }
}

#[test]
fn math_functions_agree_with_double_precision_references() {
    floats(&[
        ("math::pi()", PI),
        ("math::tau()", TAU),
        ("math::e()", E),
        ("math::sin(0.75)", 0.75_f64.sin()),
        ("math::cos(-0.25)", (-0.25_f64).cos()),
        ("math::tan(0.5)", 0.5_f64.tan()),
        ("math::asin(-1.0)", -FRAC_PI_2),
        ("math::acos(0.5)", PI / 3.0),
        ("math::atan(1.0)", FRAC_PI_4),
        ("math::atan2(1.0, -1.0)", 3.0 * FRAC_PI_4),
        ("math::sinh(-0.5)", (-0.5_f64).sinh()),
        ("math::cosh(2.0)", 2.0_f64.cosh()),
        ("math::tanh(0.5)", 0.5_f64.tanh()),
        ("math::degrees(1.0)", 180.0 / PI),
        ("math::radians(-90.0)", -FRAC_PI_2),
        ("math::sqrt(2.0)", 2.0_f64.sqrt()),
        ("math::cbrt(-27.0)", -3.0),
        ("math::hypot(-3.0, 4.0)", 5.0),
        ("math::pow(-2.0, 3.0)", -8.0),
        ("math::exp(-1.0)", 1.0 / E),
        ("math::expm1(0.000001)", 0.000001_f64.exp_m1()),
        ("math::log(0.25)", 0.25_f64.ln()),
        ("math::log2(128.0)", 7.0),
        ("math::log10(1000.0)", 3.0),
        ("math::log1p(-0.000001)", (-0.000001_f64).ln_1p()),
        ("math::fabs(-4.25)", 4.25),
        ("math::copysign(2.5, -0.0)", -2.5),
        ("math::fmod(-7.5, 2.0)", -1.5),
        ("math::floor(-2.75)", -3.0),
        ("math::ceil(-2.75)", -2.0),
        ("math::round(-2.5)", -3.0),
        ("math::trunc(2.75)", 2.0),
    ]);
}

#[test]
fn domain_errors_and_overflow_never_return_nonfinite_numbers() {
    for expr in [
        "math::sqrt(-1.0)",
        "math::log(0.0)",
        "math::log1p(-1.0)",
        "math::acos(-1.01)",
        "math::asin(2.0)",
        "math::pow(-2.0, 0.5)",
        "math::exp(1000.0)",
        "math::fmod(1.0, 0.0)",
    ] {
        assert_eq!(
            run(expr).unwrap_err().message,
            "math domain error or overflow",
            "{expr}"
        );
    }
}

#[test]
fn statistics_distinguish_population_and_sample_without_mutating_the_input() {
    run("
        let mut data = [5, 9, 2, 4, 7, 4, 5, 4];
        let original = [5, 9, 2, 4, 7, 4, 5, 4];
        assert(statistics::mean(data) == 5.0);
        assert(statistics::median(data) == 4.5);
        assert(statistics::pvariance(data) == 4.0);
        assert(statistics::pstdev(data) == 2.0);
        assert(statistics::variance(data) == 32.0 / 7.0);
        let s = statistics::stdev(data);
        assert(s > 2.13808 && s < 2.13810);
        assert(array::equals(data, original));
        let high = [2147483645, 2147483647, 2147483646];
        assert(statistics::variance(high) == 1.0);
        assert(statistics::median(high) == f32(2147483646));
        let extremes = [-2147483648, 2147483647];
        assert(statistics::mean(extremes) == -0.5);
        assert(statistics::median(extremes) == -0.5);
        let one = [123];
        assert(statistics::pvariance(one) == 0.0);
    ")
    .unwrap();
    run("let full = [2147483647; 512];
        assert(statistics::median(full) == f32(2147483647));
        assert(statistics::mean(full) == f32(2147483647));")
    .unwrap();
    for name in ["variance", "stdev"] {
        let source = format!("let one = [7]; statistics::{name}(one)");
        assert!(run(&source).unwrap_err().message.contains("at least two"));
    }
}

#[test]
fn random_seeds_repeat_and_integer_ranges_include_all_signed_values() {
    run("
        let initial = random::random();
        random::seed(0);
        assert(random::random() == initial);
        let values = [-9, 0, 3, 5, 8, 20, 33, 99];
        let mut a = [0; 8];
        let mut b = [0; 8];
        array::copy(a, values);
        array::copy(b, values);
        random::seed(-1);
        let first = random::random();
        random::shuffle(a);
        random::seed(-1);
        assert(random::random() == first);
        random::shuffle(b);
        assert(array::equals(a, b) && !array::equals(a, values));
        array::sort(a);
        assert(array::equals(a, values));
        assert(random::randrange(1) == 0);
        assert(random::randint(-2147483648, -2147483648) == -2147483648);
        let mut endpoints = 0;
        let mut signs = 0;
        for i in 0..128 {
            let f = random::random();
            assert(f >= 0.0 && f < 1.0);
            let n = random::randrange(1073741825);
            assert(n >= 0 && n < 1073741825);
            let v = random::randint(-1, 0);
            assert(v == -1 || v == 0);
            endpoints = endpoints | (1 << (v + 1));
            let full = random::randint(-2147483648, 2147483647);
            if full < 0 { signs = signs | 1; } else { signs = signs | 2; }
            assert(array::find(values, random::choice(values)) >= 0);
        }
        assert(endpoints == 3 && signs == 3);
    ")
    .unwrap();
    for expr in [
        "random::randrange(0)",
        "random::randrange(-1)",
        "random::randint(4, 3)",
    ] {
        assert_eq!(run(expr).unwrap_err().message, "empty random range");
    }
}

#[test]
fn array_operations_and_bisect_preserve_order_and_duplicates() {
    run("
        let input = [4, -2, 4, 9, 4, 0];
        let mut work = [0; 6];
        let rotated = [-2, 4, 9, 4, 0, 4];
        let reversed = [0, 4, 9, 4, -2, 4];
        let sorted = [-2, 0, 4, 4, 4, 9];
        assert(array::min(input) == -2 && array::max(input) == 9);
        assert(array::find(input, 4) == 0 && array::find(input, 99) == -1);
        assert(array::count(input, 4) == 3 && array::count(input, 99) == 0);
        array::copy(work, input);
        array::copy(work, work);
        assert(array::equals(work, input));
        array::rotate_left(work, 7);
        assert(array::equals(work, rotated));
        array::rotate_left(work, -1);
        array::reverse(work);
        assert(array::equals(work, reversed));
        array::sort(work);
        assert(array::equals(work, sorted));
        assert(bisect::bisect_left(work, 4) == 2);
        assert(bisect::bisect_right(work, 4) == 5);
        assert(bisect::bisect_left(work, -99) == 0);
        assert(bisect::bisect_right(work, 99) == 6);
        assert(bisect::bisect_right(work, 1) == 2);
        array::fill(work, -7);
        for i in 0..6 { assert(work[i] == -7); }
        let short = [-7];
        assert(!array::equals(work, short));
    ")
    .unwrap();
    let mismatch = "let mut dst=[1, 2]; let src=[3]; array::copy(dst, src);";
    assert_eq!(run(mismatch).unwrap_err().message, "array lengths differ");
}

#[test]
fn array_mutators_respect_read_only_aliases() {
    for expr in [
        "array::fill(alias, 2)",
        "array::copy(alias, values)",
        "array::reverse(alias)",
        "array::rotate_left(alias, 1)",
        "array::sort(alias)",
        "random::shuffle(alias)",
    ] {
        let source = format!("let mut values=[3, 2, 1]; let alias=values; {expr};");
        assert_eq!(
            run(&source).unwrap_err().message,
            "array is read-only",
            "{expr}"
        );
    }
}

#[test]
fn bits_use_32_bit_words_and_check_shift_and_field_widths() {
    run("
        assert(bits::count_ones(-1) == 32);
        assert(bits::count_ones(0x55aa) == 8);
        assert(bits::leading_zeros(1) == 31);
        assert(bits::trailing_zeros(-8) == 3);
        assert(bits::leading_zeros(0) == 32 && bits::trailing_zeros(0) == 32);
        assert(bits::rotate_left(-2147483648, 1) == 1);
        assert(bits::rotate_right(1, 1) == -2147483648);
        assert(bits::reverse(3) == -1073741824);
        assert(bits::swap_bytes(0x12345678) == 0x78563412);
        assert(bits::shr(-1, 1) == 2147483647 && bits::shr(-1, 31) == 1);
        assert(bits::signed(0x12ff, 8) == -1);
        assert(bits::signed(0x7fff, 16) == 32767);
        for i in 0..32 {
            assert(bits::signed(1 << i, i + 1) == (-1 << i));
            assert(bits::rotate_right(bits::rotate_left(-12345, i), i) == -12345);
        }
    ")
    .unwrap();
    for bad in [
        "bits::shr(7, -1)",
        "bits::shr(7, 32)",
        "bits::signed(7, 0)",
        "bits::signed(7, 33)",
    ] {
        assert!(run(bad).unwrap_err().message.contains("must be"), "{bad}");
    }
}

#[test]
fn clocks_keep_units_and_wrap_at_the_signed_boundary() {
    let mut vm = Vm::new();
    vm.compile(
        "
        let start = time::ticks_ms();
        let now = time::ticks_us();
        assert(start == 2147483647 && now == 123456);
        assert(time::ticks_add(start, 1) == -2147483648);
        assert(time::ticks_diff(-2147483648, start) == 1);
        assert(time::ticks_diff(start, -2147483648) == -1);
        time::sleep_ms(0);
        time::sleep_ms(37);
        time::sleep_us(123);
        assert(machine::freq() == 150000000);
    ",
    )
    .unwrap();
    let mut reply = Value::Unit;
    for (action, result) in [
        (Action::Millis, Value::Int(i32::MAX)),
        (Action::Micros, Value::Int(123456)),
        (Action::Sleep(0), Value::Unit),
        (Action::Sleep(37), Value::Unit),
        (Action::SleepUs(123), Value::Unit),
        (Action::ClockHz, Value::Int(150000000)),
    ] {
        assert_eq!(vm.run(reply), Ok(Event::Io(action)));
        reply = result;
    }
    assert_eq!(vm.run(reply), Ok(Event::Done));
    for expr in ["time::sleep_ms(-1)", "time::sleep_us(-1)"] {
        assert_eq!(run(expr).unwrap_err().message, "negative sleep duration");
    }
}

#[test]
fn machine_adc_conversion_uses_4096_steps_and_a_wide_product() {
    run("
        assert(machine::adc_uv(0, 3300000) == 0);
        assert(machine::adc_uv(1, 3300000) == 805);
        assert(machine::adc_uv(2048, 3300000) == 1650000);
        assert(machine::adc_uv(4095, 3300000) == 3299194);
        assert(machine::adc_uv(4095, 2147483647) == 2146959359);
    ")
    .unwrap();
    floats(&[
        ("machine::temp_c(876)", 27.1384551133),
        ("machine::temp_c(877)", 26.6703179474),
    ]);
    for expr in ["machine::adc_uv(-1, 3300000)", "machine::temp_c(4096)"] {
        assert_eq!(run(expr).unwrap_err().message, "ADC sample must be 0..4095");
    }
    assert!(
        run("machine::adc_uv(10, 0)")
            .unwrap_err()
            .message
            .contains("positive")
    );
}

#[test]
fn native_signatures_reject_wrong_types_arity_and_unknown_names_before_io() {
    for expr in [
        "math::sqrt(1)",
        "statistics::median(false)",
        "bits::shr(5)",
        "time::ticks_ms(1)",
        "array::min(42)",
        "math::missing(1.0)",
    ] {
        let mut vm = Vm::new();
        assert!(vm.compile(&format!("print(1); {expr}")).is_err(), "{expr}");
        assert_eq!(vm.run(Value::Unit), Ok(Event::Done));
    }
}
