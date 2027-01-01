use microrust::{Error, Event, Value, Vm};

fn execute(vm: &mut Vm, source: &str) -> Result<(), Error> {
    vm.compile(source)?;
    for _ in 0..100 {
        match vm.run(Value::Unit)? {
            Event::Done => return Ok(()),
            Event::Yield => (),
            Event::Io(action) => panic!("unexpected I/O {action:?}"),
        }
    }
    panic!("native example failed to terminate");
}

#[test]
fn published_port_example_matches_the_rust_crate() {
    let mut vm = Vm::new();
    let source = include_str!("../docs/native.md")
        .split_once("```microrust\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    execute(&mut vm, source).unwrap();
    execute(
        &mut vm,
        r#"
        let a = [3,-4];
        assert(signal::fir(a, a, 1) == -24);
        assert(signal::crossed(a, 0, text::concat("fall", "ing")));
    "#,
    )
    .unwrap();
}

#[test]
fn filtering_needs_no_spare_array_storage() {
    let n = microrust::ARRAY_WORDS / 2;
    let program = format!(
        "let samples=[7;{n}]; let mut dst=[0;{n}];
        signal::low_pass(samples, dst, 0.25);
        assert(dst.sum() == 7 * {n});"
    );
    execute(&mut Vm::new(), &program).unwrap();
}

#[test]
fn compiler_and_dynamic_checks_agree_on_argument_types() {
    let mut vm = Vm::new();
    execute(&mut vm, "let samples = [1,2]; fn id(v) { v }").unwrap();
    for bad in [
        "signal::peak(samples, 0);",
        "signal::peak(samples);",
        "signal::low_pass(samples, false, 1.0);",
        "signal::low_pass(samples, samples, 1);",
        "signal::fir(samples, samples, 1, 2);",
        "signal::crossed(samples, 1, false);",
    ] {
        assert!(vm.compile(bad).is_err(), "{bad}");
    }
    let err = execute(&mut vm, "signal::peak(samples, id(1));").unwrap_err();
    assert!(err.message.contains("boolean"));
    execute(&mut vm, "assert(signal::peak(samples, id(false)) == 1);").unwrap();
}

#[test]
fn rejected_writes_preserve_the_destination_and_allow_recovery() {
    let mut vm = Vm::new();
    execute(
        &mut vm,
        "let mut dst=[7,9]; let view=dst; let mut alias=view; let data=[1,3];",
    )
    .unwrap();
    for (call, expected) in [
        ("signal::low_pass(data, alias, 0.5);", "read-only"),
        ("signal::low_pass(view, dst, 0.5);", "disjoint"),
        ("signal::low_pass(dst, dst, 0.5);", "disjoint"),
        ("signal::low_pass(data, dst, 1.5);", "alpha"),
        ("signal::fir(data, view, 0);", "divisor"),
    ] {
        let error = execute(&mut vm, call).unwrap_err();
        assert!(error.message.contains(expected), "{call} gave {error}");
        assert_eq!((error.at.line, error.at.column), (1, 1));
        execute(&mut vm, "assert(dst[0]==7 && dst[1]==9);").unwrap();
    }
    execute(
        &mut vm,
        "signal::low_pass(data, dst, 0.5); assert(view[1] == 2);",
    )
    .unwrap();
}
