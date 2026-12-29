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
        "1;".repeat(1300),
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
    assert!(std::mem::size_of::<Vm>() <= 64 * 1024);
    println!("VM size on host: {}", std::mem::size_of::<Vm>());
}
