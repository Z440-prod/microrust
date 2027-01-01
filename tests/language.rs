use microrust::{Action, Event, LED, MAX_SOURCE, Mode, Value, Vm, incomplete};

fn execute(vm: &mut Vm, code: &str) -> Result<Vec<String>, String> {
    vm.compile(code).map_err(|e| e.to_string())?;
    let mut output = Vec::new();
    let mut reply = Value::Unit;
    for _ in 0..10000 {
        reply = match vm.run(reply).map_err(|e| e.to_string())? {
            Event::Done => return Ok(output),
            Event::Yield => Value::Unit,
            Event::Io(action) => match action {
                Action::Print(value) => {
                    output.push(vm.display(value).to_string());
                    Value::Unit
                }
                Action::Configure(pin, mode) => Value::Pin(pin, mode),
                _ => return Err(format!("unexpected action {action:?}")),
            },
        };
    }
    Err("program did not terminate".into())
}

fn output(code: &str) -> Vec<String> {
    execute(&mut Vm::new(), code).unwrap()
}

#[test]
fn arithmetic_and_precedence() {
    assert_eq!(
        output("print(3+4*5); print(10-3-2); print(0xff & 0b110); -20 % 3"),
        ["23", "5", "6", "-2"]
    );
    assert_eq!(
        output("print(!false && true || 1/0 == 0); false && 1/0 == 2"),
        ["true", "false"]
    );
    assert_eq!(output("min(-4, abs(-8)) + max(2, 1)"), ["-2"]);
    assert_eq!(output("1_000 + (1 << 4) + (16 >> 2)"), ["1020"]);
}

#[test]
fn functions_and_lexical_scope() {
    let code = "
        fn fib(n) {
            if n < 2 { return n; }
            fib(n-1) + fib(n-2)
        }
        let x = 10;
        fn sum(mut n) {
            let mut s = 0;
            while n > 0 { s += n; n -= 1; }
            s
        }
        { let x = 6; print(fib(x)); }
        print(sum(x));
        fib(12)
    ";
    assert_eq!(output(code), ["8", "55", "144"]);
}

#[test]
fn nested_break_and_continue_unwind_only_loop_locals() {
    let code = "
        let mut total = 0;
        for i in 0..100 {
            let a = i;
            if a % 2 == 0 { let unused = 0; continue; }
            for j in 0..6 {
                let b = j;
                if b > 1 { let unused = 1; break; }
                total += a;
            }
        }
        for i in 5..2 { total = 0; }
        total
    ";
    assert_eq!(output(code), ["5000"]);
    assert_eq!(
        output("let mut i=0; loop { i+=1; if i==4 {break;} } i"),
        ["4"]
    );
}

#[test]
fn session_retains_functions_but_drops_temporary_code() {
    let mut vm = Vm::new();
    execute(&mut vm, "let mut n=0; fn inc() {n+=1; n}").unwrap();
    for i in 1..=5000 {
        assert_eq!(execute(&mut vm, "inc()").unwrap(), [i.to_string()]);
    }
    assert!(
        vm.compile("let n=1; fn temp(){1} print(\"oops\"); @")
            .is_err()
    );
    assert!(vm.compile("temp()").is_err());
    assert_eq!(execute(&mut vm, "n").unwrap(), ["5000"]);
    vm.clear();
    assert!(vm.compile("inc()").is_err());
}

#[test]
fn errors_are_local_and_recoverable() {
    let mut vm = Vm::new();
    execute(&mut vm, "let n=12;").unwrap();
    for (src, error) in [
        ("let n = ;", "expected an expression"),
        ("n=3", "immutable"),
        ("1/0", "division by zero"),
        ("2147483647+1", "overflow"),
        ("-2147483648 / -1", "overflow"),
        ("-2147483648 % -1", "overflow"),
        ("1 << -1", "shift"),
        ("if 1 { print(2); }", "condition"),
        ("false || 2", "boolean"),
        ("Pin::out(25)", "GP0"),
        ("Adc::new(29)", "ADC"),
        ("Pin::input(2).on()", "output"),
        ("sleep(-1)", "negative"),
        ("fn f() { f() } f()", "depth"),
        ("fn x(a,a) {a}", "duplicate"),
        ("break;", "loop"),
        ("return 2;", "function"),
        ("Pin::led().set(1)", "true or false"),
    ] {
        let msg = execute(&mut vm, src).unwrap_err();
        assert!(msg.contains(error), "{src}: {msg}");
        assert_eq!(execute(&mut vm, "n").unwrap(), ["12"]);
    }
    assert_eq!(
        execute(&mut vm, "let a=1;\n  a / 0").unwrap_err(),
        "2:5: division by zero"
    );
}

#[test]
fn errors_in_stored_functions_report_their_definition() {
    let mut vm = Vm::new();
    execute(&mut vm, "fn div(n) {\n   12 / n\n}").unwrap();
    assert_eq!(
        execute(&mut vm, "div(0)").unwrap_err(),
        "2:7: division by zero"
    );
    assert_eq!(execute(&mut vm, "div(3)").unwrap(), ["4"]);
}

#[test]
fn ranges_evaluate_bounds_once_and_handle_extremes() {
    assert_eq!(
        output("let mut n=2; for i in -1..n {n-=1;print(i);} n"),
        ["-1", "0", "1", "-1"]
    );
    assert_eq!(
        output("for i in 2147483646..2147483647 {print(i);}"),
        ["2147483646"]
    );
    assert!(
        execute(&mut Vm::new(), "for i in true..2 {}")
            .unwrap_err()
            .contains("range")
    );
    assert_eq!(
        output("for i in 0..3 {if i == 1 {continue;} print(i);}"),
        ["0", "2"]
    );
}

#[test]
fn reclaim_temporary_strings_without_losing_live_values() {
    let mut vm = Vm::new();
    execute(&mut vm, "fn msg() { \"one\" } let mut text = \"two\";").unwrap();
    for _ in 0..800 {
        assert_eq!(
            execute(&mut vm, "print(\"discard\");").unwrap(),
            ["discard"]
        );
    }
    assert_eq!(
        execute(&mut vm, "print(msg()); text").unwrap(),
        ["one", "two"]
    );
    execute(&mut vm, "text = \"three\";").unwrap();
    assert_eq!(execute(&mut vm, "text").unwrap(), ["three"]);
}

#[test]
fn input_limits_and_utf8() {
    assert_eq!(
        output("print(\"🦀 café\\n\\\"hi\\\"\"); \"abc\" == \"abc\""),
        ["🦀 café\n\"hi\"", "true"]
    );
    assert!(incomplete("fn blink(n) { // }"));
    assert!(!incomplete("print(\"{\")"));
    assert!(!incomplete("if true { }"));
    let mut vm = Vm::new();
    for bad in [
        " ".repeat(MAX_SOURCE + 1),
        "(".repeat(80),
        "{".repeat(80),
        "let ".to_owned() + &"x".repeat(33) + "=2;",
        "1;".repeat(2049),
        "文".into(),
        "\"a\\z\"".into(),
        "0xffffffffff".into(),
        "fn broken(".into(),
        "print(\"\x1eDONE\");".into(),
        "//\x03:bootsel".into(),
    ] {
        assert!(vm.compile(&bad).is_err());
    }
    assert_eq!(execute(&mut vm, "1+2").unwrap(), ["3"]);
}

#[test]
fn actions_and_interruption() {
    let mut vm = Vm::new();
    vm.compile("let led = Pin::led(); loop { led.toggle(); sleep(500); }")
        .unwrap();
    assert_eq!(vm.run(Value::Unit), Ok(Event::Io(Action::Write(LED, None))));
    assert_eq!(vm.run(Value::Unit), Ok(Event::Io(Action::Sleep(500))));
    vm.stop();
    vm.compile("led.off();").unwrap();
    assert_eq!(
        vm.run(Value::Unit),
        Ok(Event::Io(Action::Write(LED, Some(false))))
    );
    assert_eq!(vm.run(Value::Unit), Ok(Event::Done));
    vm.compile("loop {}").unwrap();
    assert_eq!(vm.run(Value::Unit), Ok(Event::Yield));
    vm.stop();
    assert_eq!(execute(&mut vm, "3 * 7").unwrap(), ["21"]);
    vm.compile("let s = Adc::new(27); print(s.read());")
        .unwrap();
    assert_eq!(
        vm.run(Value::Unit),
        Ok(Event::Io(Action::Configure(27, Mode::Analog)))
    );
    assert_eq!(
        vm.run(Value::Pin(27, Mode::Analog)),
        Ok(Event::Io(Action::Read(27, Mode::Analog)))
    );
    assert_eq!(
        vm.run(Value::Int(123)),
        Ok(Event::Io(Action::Print(Value::Int(123))))
    );
}

#[test]
fn all_examples_compile() {
    for entry in std::fs::read_dir("examples").unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|s| s == "mr") {
            Vm::new()
                .compile(&std::fs::read_to_string(path).unwrap())
                .unwrap();
        }
    }
}

#[test]
fn bounded_memory() {
    assert!(std::mem::size_of::<Vm>() <= 60 * 1024);
    println!("VM size on host: {}", std::mem::size_of::<Vm>());
}

#[test]
fn typed_functions_and_finite_sensor_math() {
    assert_eq!(
        output(
            "
        fn voltage(raw: i32) -> f32 { f32(raw) * 3.3 / 4096.0 }
        let v: f32 = voltage(2048);
        print(i32(v * 100.0));
        print(-1.5 * 2.0);
        print(clamp(501, 0, 500));
        ticks_diff(-2147483648, 2147483647)
    "
        ),
        ["165", "-3", "500", "1"]
    );
    for bad in [
        "1.0 / 0.0",
        "i32(2147483648.0)",
        "clamp(0, 10, 5)",
        "fn loose(x) {x} let n: i32 = loose(false);",
        "fn loose(x) {x} fn strict(n: i32) -> i32 { n } strict(loose(true))",
        "fn missing(b: bool) -> f32 { if b {return 1.0;} } missing(false)",
        "let mut n=10000000000.0; for i in 0..10 {n*=n;}",
    ] {
        assert!(execute(&mut Vm::new(), bad).is_err(), "{bad}");
    }
}

#[test]
fn known_bad_programs_fail_before_the_first_hardware_effect() {
    for bad in [
        "1 + true",
        "Pin::input(3).toggle()",
        "Pin::out(23)",
        "Pin::out(-1)",
        "sleep(-1)",
        "Adc::new(25)",
        "let speed: i32 = false;",
        "let mut speed=10; speed=true;",
        "let a = [1,2]; a[1] = 4;",
        "let mut x = [0; 1025];",
        "let x=[0;0];",
        "if 1 {}",
        "fn f(n:i32)->i32 {n+1} f(false)",
        "1.0 + 1",
        "fn f()->bool {2}",
        "fn f()->i32 {}",
        "const F=9; Pwm::new(0,F)",
        "Pwm::new(1,500)",
        "Pwm::new(0,500).duty(1001)",
        "I2c::new(1,2)",
        "I2c::new(4,5).write_reg(0x20,1,256)",
        "I2c::new(4,5).read_reg(2,0)",
        "let a=[1,2]; a[false]",
        "let mut a=[1;2]; a[0]=true",
    ] {
        let code = format!("Pin::led().on(); {bad}");
        let mut vm = Vm::new();
        assert!(vm.compile(&code).is_err(), "{bad}");
        assert_eq!(vm.run(Value::Unit), Ok(Event::Done), "{bad}");
    }
}

#[test]
fn array_bounds_and_read_only_aliases() {
    let mut vm = Vm::new();
    assert_eq!(
        execute(
            &mut vm,
            "
        const SIZE: i32=4;
        let mut samples=[0; SIZE];
        let weights=[1, 2, 4, 8,];
        fn weighted(n:i32) -> i32 {
            samples[n]+=weights[n]*2;
            samples[n]
        }
        for i in 0..weights.len() { print(weighted(i)); }
        samples.sum()
    "
        )
        .unwrap(),
        ["2", "4", "8", "16", "30"]
    );
    assert_eq!(
        execute(&mut vm, "samples[2]*=4; samples[2]").unwrap(),
        ["32"]
    );
    assert_eq!(
        execute(
            &mut vm,
            "let mut j=0; fn next(){j+=1;j} samples[next()]+=5; j"
        )
        .unwrap(),
        ["1"]
    );
    for bad in [
        "samples[-1]",
        "samples[4]=100;",
        "samples[4]+=100;",
        "let mut aliased=weights; aliased[1]=100;",
        "let mut a = [2147483647,1]; a.sum()",
        "fn f(){let too_large = [0; 1025];}",
        "let a=[0;1024];",
    ] {
        assert!(execute(&mut vm, bad).is_err(), "{bad}");
    }
    assert_eq!(execute(&mut vm, "weights.sum()").unwrap(), ["15"]);
    vm.clear();
    assert_eq!(
        execute(&mut vm, "let mut full=[1;1024]; full[1023]=2; full.sum()").unwrap(),
        ["1025"]
    );
}

#[test]
fn interrupted_and_failed_declarations_never_fill_the_session() {
    let mut vm = Vm::new();
    execute(&mut vm, "let speed=7; fn twice(n:i32)->i32 {n*2}").unwrap();
    for _ in 0..1000 {
        assert!(execute(&mut vm, "fn temp(x:i32) {x} let speed=1/0;").is_err());
        assert_eq!(execute(&mut vm, "twice(speed)").unwrap(), ["14"]);
        assert!(vm.compile("temp(5)").is_err());
    }
    vm.compile("loop {} let speed=10;").unwrap();
    assert_eq!(vm.run(Value::Unit), Ok(Event::Yield));
    vm.stop();
    assert_eq!(execute(&mut vm, "speed").unwrap(), ["7"]);
}

#[test]
fn modules_protect_names_and_expose_typed_apis() {
    let mut vm = Vm::new();
    let code = include_str!("board/records.mr");
    assert_eq!(execute(&mut vm, code).unwrap(), ["OK"]);
    assert_eq!(execute(&mut vm, "t.state()").unwrap(), ["State::Active"]);
    assert_eq!(execute(&mut vm, "t.sample(51).value").unwrap(), ["3014"]);
    for bad in [
        "thermometer::OFFSET",
        "thermometer::calibrate(101)",
        "calibrate(101)",
        "t.total",
        "t.state = thermometer::State::Sleep",
        "thermometer::Device { total:0, state:thermometer::State::Sleep }",
        "let x: thermometer::Device = first;",
        "let x: thermometer::Reading = thermometer::Device::new();",
        "mod thermometer { pub fn other(){} }",
        "mod voltage { }",
        "mod math { }",
        "mod hidden { struct T { x: i32 } pub fn new() -> T { T{x:1} } }",
        "mod hidden { enum E { A } pub struct T { pub x: E } }",
        "mod hidden { fn f(){} fn f(){} }",
        "mod hidden { const C = 1; pub const C = 2; }",
        "mod hidden { let n = 1; }",
        "mod hidden { Pin::led().on(); }",
        "mod hidden { pub fn f() { last.value } }",
        "mod hidden { pub fn f() { other() } }",
        "mod hidden { pub fn f() { voltage::calibrate(8) } }",
        "mod hidden { pub const N = Pin::led().read(); }",
    ] {
        assert!(vm.compile(bad).is_err(), "{bad}");
        assert_eq!(execute(&mut vm, "first.value").unwrap(), ["1"]);
    }
}

#[test]
fn structs_reject_bad_fields_and_freeze_every_read_only_path() {
    let mut vm = Vm::new();
    execute(
        &mut vm,
        r#"
        struct A { n: i32, buf: Array }
        struct B { a: A }
        impl A {
            fn get(self) -> i32 { self.n }
            fn inc(mut self) { self.n += 1; }
            fn borrowed(self) -> A { self }
        }
        let mut b = B { a: A { buf: [1,2], n: 4 } };
        b.a.n += b.a.get();
        b.a.buf[0] += 3;
        b.a.inc();
        let frozen = b;
    "#,
    )
    .unwrap();
    for bad in [
        "A { n: 1 }",
        "A { n: 2, n: 1 }",
        "A { n: true, buf: [1] }",
        "A { x: 9, buf: [1] }",
        "A { n: 1, buf: 1 }",
        "struct T { x: i32, x: str }",
        "struct T { next: T }",
        "struct T {}",
        "enum State { A, A }",
        "frozen.a.n += 1;",
        "impl A { fn wrong(n, self) { n } }",
        "impl A { fn dup(self) {} fn dup(self) {} }",
    ] {
        assert!(vm.compile(bad).is_err(), "{bad}");
    }
    for bad in [
        "let mut alias = frozen; alias.a.n = 111;",
        "let mut alias = frozen.a.buf; alias[1] = 111;",
        "array::fill(frozen.a.buf, 111);",
        "b.a.borrowed().inc();",
        "frozen.a.inc();",
        "fn change(d){ let mut a: A=d; a.n=111; } change(b.a);",
        "fn change(x: Array){ array::fill(x,111); } change(b.a.buf);",
        "fn change(x: A){ let mut a = x; a.n=111; } change(b.a);",
        "fn change(x){ let mut a=x; a[0]=111; } change(b.a.buf);",
    ] {
        let error = execute(&mut vm, bad).unwrap_err();
        assert!(error.contains("read-only"), "{bad} produced {error}");
        assert_eq!(
            execute(&mut vm, "print(b.a.n); b.a.buf.sum()").unwrap(),
            ["9", "6"]
        );
    }
}

#[test]
fn constant_masks_scientific_notation_and_checked_integer_expressions() {
    let source = r#"
        mod packet {
            const SHIFT = 2;
            pub const COUNT: i32 = (1 << SHIFT) + 1;
            pub const NAME: str = "Probe";
            pub const ACTIVE: bool = true;
            pub const BIAS: f32 = -3.25e-2;
            pub const MASK = 0xfe & !(1 << 2);
            pub fn get() -> f32 { BIAS }
        }
        const WIDTH = packet::COUNT * 3;
        let a = [0;WIDTH + 1];
        let mut n = 0;
        n |= packet::MASK;
        n ^= 2;
        n >>= 2;
        n &= 3;
        n <<= 3;
        assert(packet::ACTIVE);
        assert(packet::get() * 1E2 == -3.25);
        assert(2.0e+3 == 2000.0);
        print(packet::NAME);
        print(n);
        print(a.len());
        match 5 { packet::COUNT => "count", _ => "no" }
    "#;
    assert_eq!(output(source), ["Probe", "16", "16", "count"]);
    let mut vm = Vm::new();
    for bad in [
        "const N = 1/0;",
        "const N = 1 << 32;",
        "const N = 2147483647 + 1;",
        "const N = -(-2147483648);",
        "const N = 2.0 + 1.0;",
        "const N = true && false;",
        "const N = math::pi();",
        "const N = 1e;",
        "const N = 1.1e+;",
        "const N = 1.0e99;",
        "let arr = [0; 1-2];",
        "mod a { const N = 1; } let arr = [0; a::N];",
    ] {
        assert!(vm.compile(bad).is_err(), "{bad}");
    }
}

#[test]
fn temporary_arrays_do_not_consume_permanent_compile_time_storage() {
    let mut vm = Vm::new();
    assert!(vm.compile("let a=[0;512]; let mut b=[0;513];").is_err());
    assert_eq!(
        execute(
            &mut vm,
            "let a=[1;1024].sum(); let b=[2;1024].sum();
             let head=[4;1024][..2]; let f=[2;1022]; print(a+b); head.sum()+f.sum()"
        )
        .unwrap(),
        ["3072", "2052"]
    );
    vm.clear();
    assert_eq!(
        execute(
            &mut vm,
            "let mut scratch=[0;900]; scratch=[1]; let other=[2;1023]; other.sum()"
        )
        .unwrap(),
        ["2046"]
    );
    assert!(execute(&mut vm, "let more=[3];").is_err());
    vm.clear();
    assert!(
        vm.compile("fn noop() {} let a=[0;512]; noop(); let b=[0;513];")
            .is_err()
    );
    execute(&mut vm, "let mut buf=[0;1023]; fn reset() { buf=[0]; }").unwrap();
    assert_eq!(
        execute(&mut vm, "reset(); let data=[1;1023]; data.sum()").unwrap(),
        ["1023"]
    );
}

#[test]
fn temporary_arrays_and_slices_survive_collection() {
    let mut vm = Vm::new();
    execute(
        &mut vm,
        r#"
        fn data(n: i32) -> Array {
            let mut a = [n; 256];
            a[10] += 7;
            a[8..13]
        }
        let mut x = data(3);
        let mut y = x[1..4];
        let z = y[..];
        y[1] = 13;
        for i in 0..2001 {
            let a = data(i);
            assert(a[2] == i+7);
        }
        assert(x[2] == 13 && z[1] == 13);
        array::copy(x[1..], x[..4]);
        assert(x[3] == 13 && y[2] == 13);
    "#,
    )
    .unwrap();
    assert!(vm.resources().to_string().contains("array 5/1024"));
    for bad in [
        "x[0..0]",
        "x[1..9]",
        "x[-1..1]",
        "x[false..]",
        "x[..false]",
        "x[2..1]",
        "let mut w = z[..]; w[0] = 2;",
        "signal::low_pass(x[..3], x[1..4], 0.1);",
    ] {
        assert!(execute(&mut vm, bad).is_err(), "{bad}");
    }
    assert_eq!(execute(&mut vm, "y[2]").unwrap(), ["13"]);
    assert!(execute(&mut vm, "let big = [0; 1024];").is_err());
    vm.clear();
    assert_eq!(
        execute(&mut vm, "binascii::hexlify([0; 512]).len()").unwrap(),
        ["1024"]
    );
    for n in [513, 768, 1024] {
        assert!(
            execute(&mut vm, &format!("binascii::hexlify([0; {n}])"))
                .unwrap_err()
                .contains("too long")
        );
    }
    assert_eq!(
        execute(&mut vm, "base64::encode([0; 768]).len()").unwrap(),
        ["1024"]
    );
    assert!(execute(&mut vm, "base64::encode([0; 769])").is_err());
}

#[test]
fn lexical_slots_are_stable_across_control_flow_expressions() {
    let code = r#"
        fn pair(a:i32,b:i32)->i32 { a * 100 + b }
        struct T { values: Array, n: i32 }
        let mut t = T { values: [9, { let n=4; n+1 }], n: if true { let x=2; x+1 } else { 6 } };
        let mut x = 0;
        for i in 0..=6 {
            t.n += { let local=i; local+1 };
            t.values[{let k=i%2; k}] += {let n = 1; n};
            x += pair(0, if i < 2 { continue; } else if i > 4 { break; } else { let j=i*2; j });
        }
        assert(x == 18);
        assert(t.n == 24);
        assert(t.values[0] == 12 && t.values[1] == 8);
        let mut sum = 0;
        for n in t.values { sum += n; }
        let v = t.values[if true {let k=1; k} else {0}];
        let y = 5 * match v { 4 => 2, 8 => { let t=sum; t/4 }, _ => 5/0 };
        print(y);
        print(pair({let x=2; x}, {let y=3; y}));
        for i in 2147483646..=2147483647 { print(i); }
        for i in 5..=2 { print("oops"); }
        if false { print("oops"); }
        let out = false && { let a = 1/0; a == 2 };
        assert(!out);
        match -2 { -1 => "bad", -2 => "ok", _ => "other" }
    "#;
    assert_eq!(
        output(code),
        ["25", "203", "2147483646", "2147483647", "ok"]
    );
}

#[test]
fn pattern_matching_is_exhaustive_and_evaluates_once() {
    assert_eq!(
        output(
            r#"
        mod sensor {
            pub enum Status { Good, Missing, Fault }
            impl Status {
                pub fn active(self) -> bool {
                    match self { Self::Good => true, Self::Missing => false, Self::Fault => false }
                }
            }
        }
        let mut calls = 0;
        fn read() -> sensor::Status { calls += 1; sensor::Status::Good }
        let active = match read() {
            sensor::Status::Missing => false,
            sensor::Status::Fault => false,
            sensor::Status::Good => true,
        };
        assert(active && calls == 1 && sensor::Status::Good.active());
        print(match true { true => "yes", false => "no" });
        print(match "café" { "tea" => 1, "café" => 2, _ => 3 });
        fn classify(x:i32) -> str {
            if x < 0 { "negative" } else if x == 0 { "zero" } else { "positive" }
        }
        classify(-4)
    "#
        ),
        ["yes", "2", "negative"]
    );
    let mut vm = Vm::new();
    for bad in [
        "enum E {A, B} match E::A { E::A => 1 }",
        "enum E {A, B} match E::A { E::A => 1, E::A => 2, _=>3 }",
        "enum E {A} enum F {A} match E::A { F::A => 1 }",
        "enum E {A} match E::A { E::B => 1 }",
        "match true { true => 1 }",
        "match true { true => 1, false => 2, _ => 3 }",
        "match 0 { 0 => 1 }",
        "match 1 { _ => 1, 0 => 2 }",
        "match 1 { 0 => false, _ => 2 }",
        "match 1 { print(2) => 1, _ => 2 }",
        "match 1 { -print(2) => 1, _ => 2 }",
        "let n = if true { 1 };",
        "let n = if true { 1 } else { false };",
    ] {
        assert!(vm.compile(bad).is_err(), "{bad}");
    }
}

#[test]
fn rollback_preserves_old_bindings_through_record_and_text_collection() {
    let mut vm = Vm::new();
    execute(
        &mut vm,
        r#"
        fn id(n) { n }
        struct T { msg: str, numbers: Array }
        let mut keep = id(T { msg: text::concat("a", "🌡"), numbers: [1,2,3] });
        fn read(t: T) -> str { t.msg }
        fn sum(t: T) -> i32 { t.numbers.sum() }
    "#,
    )
    .unwrap();
    let before = vm.resources().to_string();
    for code in [
        "mod tmp { pub struct U { pub n: i32 } } keep = tmp::U { n: 4 }; 1/0",
        "enum E {A, B} keep = E::A; for i in 0..1500 { let t=T { msg:text::from_int(i), numbers:[i;8] }; } 1/0",
        "struct Bad { n: i32 } let unused = 1; let fail = 1/0;",
    ] {
        assert!(
            execute(&mut vm, code)
                .unwrap_err()
                .contains("division by zero")
        );
        vm.stop();
        assert_eq!(vm.resources().to_string(), before);
        assert_eq!(
            execute(&mut vm, "print(read(keep)); sum(keep)").unwrap(),
            ["a🌡", "6"]
        );
    }
    vm.compile("enum E {A} keep = E::A; loop {}").unwrap();
    assert_eq!(vm.run(Value::Unit), Ok(Event::Yield));
    vm.stop();
    assert_eq!(vm.resources().to_string(), before);
    assert_eq!(execute(&mut vm, "sum(keep)").unwrap(), ["6"]);
    assert!(vm.compile("E::A").is_err());
}

#[test]
fn try_catch_handles_errors_across_calls_and_unwinds_locals_and_operands() {
    assert_eq!(
        output(
            r#"
        fn divide(n: i32) -> i32 { 100 / n }
        fn deep(n:i32)->i32 { if n == 0 { return divide(n); } deep(n-1) }
        fn guarded(n: i32) -> i32 {
            let outer = 17;
            2 * try {
                let unused = [8; 100];
                let read = divide(n);
                read + outer
            } catch e {
                assert(e == "division by zero");
                let local = outer + 1;
                local
            }
        }
        print(guarded(0));
        print(guarded(2));
        let result = try { deep(10) } catch err { print(err); -1 };
        print(result);
        try {
            try { assert(false); } catch message { assert(false); }
        } catch e {
            print("outer");
        }
        let mut ok = 0;
        for i in 0..1000 {
            let recovered = try { text::parse_int("invalid") } catch error { 3 };
            ok += recovered;
        }
        print(ok);
    "#
        ),
        ["36", "134", "division by zero", "-1", "outer", "3000"]
    );
}

#[test]
fn control_transfer_never_leaves_a_stale_error_handler() {
    let mut vm = Vm::new();
    let code = r#"
        fn finish() -> i32 {
            try { return 12; } catch e { return 0; }
        }
        for i in 0..200 {
            try {
                assert(finish() == 12);
                if i < 180 { continue; }
                break;
            } catch e { print("unexpected"); }
        }
        for i in 0..80 {
            try {
                for j in 0..3 {
                    if j == 2 { break; }
                    continue;
                }
                assert(false);
            } catch e { assert(e.len() > 0); }
        }
        1/0
    "#;
    assert!(
        execute(&mut vm, code)
            .unwrap_err()
            .contains("division by zero")
    );
    vm.compile("try { loop {} } catch msg { print(msg); }")
        .unwrap();
    assert_eq!(vm.run(Value::Unit), Ok(Event::Yield));
    vm.stop();
    assert!(
        execute(&mut vm, "1/0")
            .unwrap_err()
            .contains("division by zero")
    );
    assert!(vm.compile("try { 1 } catch e { false }").is_err());
    assert!(vm.compile("try { 1+false } catch e { 2 }").is_err());
}

#[test]
fn device_errors_can_be_recovered_but_interrupts_bypass_catch() {
    let mut vm = Vm::new();
    vm.compile(
        r#"
        fn read() -> i32 { Adc::temp().read() }
        let raw = try { read() } catch e { assert(e == "timed out"); -1 };
        assert(raw == -1);
    "#,
    )
    .unwrap();
    assert!(!vm.io_error("before a call"));
    assert_eq!(
        vm.run(Value::Unit),
        Ok(Event::Io(Action::Read(
            microrust::TEMPERATURE,
            Mode::Analog
        )))
    );
    assert!(vm.io_error("timed out"));
    assert_eq!(vm.run(Value::Unit), Ok(Event::Done));
    vm.compile("Adc::temp().read()").unwrap();
    assert_eq!(
        vm.run(Value::Unit),
        Ok(Event::Io(Action::Read(
            microrust::TEMPERATURE,
            Mode::Analog
        )))
    );
    assert!(!vm.io_error("unhandled"));
    vm.stop();
    assert_eq!(execute(&mut vm, "raw").unwrap(), ["-1"]);
}

#[test]
fn units_and_tail_values_are_consistent_at_the_prompt() {
    assert_eq!(
        output("fn off() -> () {} let x: () = off(); x == ()"),
        ["true"]
    );
    assert_eq!(output("if true { 2 } else { 3 }"), ["2"]);
    assert_eq!(output("{ let a = 2; a * 3 }"), ["6"]);
    assert!(Vm::new().compile("fn bad() -> () { 2 }").is_err());
    assert!(
        Vm::new()
            .compile("fn bad() -> i32 { if true { false } else { 1 } }")
            .is_err()
    );
}

#[test]
fn identifier_pool_and_module_tables_are_bounded_and_recoverable() {
    let mut vm = Vm::new();
    execute(&mut vm, "fn previous(i: i32) -> i32 { i * 2 }").unwrap();
    let before = vm.resources().to_string();
    let mut long = String::new();
    for i in 0..75 {
        long.push_str(&format!("let item_{i:027}=1; fn func_{i:027}(){{1}}\n"));
    }
    assert!(
        vm.compile(&long)
            .unwrap_err()
            .message
            .contains("name storage")
    );
    for (count, template, message) in [
        (33, "mod mXX {}", "module limit"),
        (33, "enum TXX { A, B }", "type limit"),
        (97, "fn routineXX() {}", "function limit"),
        (97, "let gXX = 0;", "global limit"),
        (
            26,
            "struct TXX {a:i32,b:i32,c:i32,d:i32,e:i32}",
            "field and variant limit",
        ),
    ] {
        let source = (0..count)
            .map(|i| template.replace("XX", &i.to_string()))
            .collect::<String>();
        let err = vm.compile(&source).unwrap_err();
        assert!(err.message.contains(message), "{err}");
        assert_eq!(vm.resources().to_string(), before);
        assert_eq!(execute(&mut vm, "previous(6)").unwrap(), ["12"]);
    }
}
