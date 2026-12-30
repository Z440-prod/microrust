use microrust::{Action, Event, Value, Vm};

fn execute(vm: &mut Vm, code: &str) -> Result<Vec<String>, String> {
    vm.compile(code).map_err(|e| e.to_string())?;
    let mut output = Vec::new();
    for _ in 0..10_000 {
        match vm.run(Value::Unit).map_err(|e| e.to_string())? {
            Event::Done => return Ok(output),
            Event::Yield => {}
            Event::Io(Action::Print(v)) => output.push(vm.display(v).to_string()),
            other => panic!("unexpected hardware request {other:?}"),
        }
    }
    panic!("execution limit exceeded")
}

fn run(code: &str) -> Vec<String> {
    execute(&mut Vm::new(), code).unwrap()
}

#[test]
fn utf8_boundaries_and_ascii_methods() {
    assert_eq!(
        run(r#"
        let s=text::trim("  café 🦀\n");
        assert(text::starts_with(s,"caf") && text::ends_with(s,"🦀"));
        assert(text::find(s,"🦀")==6 && text::find(s,"z")==-1);
        assert(text::chars(s)==6 && s.len()==10 && text::byte_at(s,3)==195);
        assert(text::ord(text::chr(129408))==129408);
        let mut b=[0;12];
        let n=text::encode(s,b);
        assert(n==10 && text::decode(b,n)==s);
        print(text::upper(text::slice(s,0,5)));
        print(text::lower("ABC"));
        print(text::from_int(text::parse_int(" -123 ")));
        print(text::from_float(text::parse_float(" 1.25 ")));
        text::from_bool(true)
    "#),
        ["CAFé", "abc", "-123", "1.25", "true"]
    );
    for bad in [
        r#"text::slice("é",1,2)"#,
        r#"text::byte_at("é",-1)"#,
        "text::chr(30)",
        "text::chr(55296)",
        r#"text::ord("xx")"#,
        r#"text::parse_float("NaN")"#,
        r#"text::parse_int("2147483648")"#,
        "let b=[30]; text::decode(b,1)",
        "let b=[255]; text::decode(b,1)",
        "let b=[195]; text::decode(b,2)",
    ] {
        assert!(execute(&mut Vm::new(), bad).is_err(), "{bad}");
    }
}

#[test]
fn computed_text_reclaims_space_and_preserves_views_and_literals() {
    let mut vm = Vm::new();
    execute(
        &mut vm,
        r#"
        fn hello(){ "🦀" }
        let mut name="hello";
        let mut current="";
        let fixed=text::concat("a","café");
        let view=text::slice(fixed,1,6);
        for i in 0..5000 {
            current=text::concat(text::from_int(i),text::concat(view,hello()));
        }
    "#,
    )
    .unwrap();
    assert_eq!(
        execute(&mut vm, "print(view); print(fixed); current").unwrap(),
        ["café", "acafé", "4999café🦀"]
    );
    for i in 0..500 {
        execute(
            &mut vm,
            &format!("name=text::concat(\"name\",text::from_int({i}));"),
        )
        .unwrap();
    }
    assert_eq!(
        execute(&mut vm, "print(hello()); print(view); name").unwrap(),
        ["🦀", "café", "name499"]
    );
    assert!(
        execute(
            &mut vm,
            &format!("text::concat(\"{}\",\"x\")", "q".repeat(1024))
        )
        .is_err()
    );
    assert_eq!(execute(&mut vm, "name").unwrap(), ["name499"]);
}

#[test]
fn common_encoding_and_crc_vectors() {
    assert_eq!(
        run(r#"
        let mut b=[0;9];
        assert(text::encode("123456789",b)==9);
        assert(binascii::crc16(b)==0x29b1);
        assert(binascii::crc32(b)==-873187034);
        let mut dest=[0;9];
        assert(binascii::unhexlify("313233343536373839",dest)==9);
        assert(array::equals(b,dest));
        print(binascii::hexlify(b));
        let s=base64::encode(b);
        array::fill(dest,0);
        assert(base64::decode(s,dest)==9 && array::equals(b,dest));
        print(s);
        let mut one=[0];
        assert(base64::decode("/w==",one)==1 && one[0]==255);
        base64::encode(one)
    "#),
        ["313233343536373839", "MTIzNDU2Nzg5", "/w=="]
    );
}

#[test]
fn binary_round_trip_both_endiannesses_and_offset() {
    assert_eq!(
        run(r#"
        let mut b=[0;11];
        let fields=[-128,65535,-32768,305419896];
        let mut out=[0;4];
        assert(struct::calcsize("<bHhxI")==10);
        assert(struct::pack_into("<bHhxI",b,1,fields)==10);
        print(binascii::hexlify(b));
        assert(struct::unpack_from("<bHhxI",b,1,out)==10 && array::equals(out,fields));
        struct::pack_into(">bHhxI",b,0,fields);
        print(binascii::hexlify(b));
        struct::unpack_from("!bHhxI",b,0,out);
        assert(array::equals(out,fields));
        assert(struct::calcsize("<2h4B")==8);
        assert(struct::float_bits(1.0)==1065353216);
        struct::from_bits(struct::float_bits(-1.25))
    "#),
        ["0080ffff00800078563412", "80ffff8000001234567812", "-1.25"]
    );
}

#[test]
fn rejected_encoding_never_leaves_a_partial_write() {
    let mut vm = Vm::new();
    execute(
        &mut vm,
        "let mut b=[1,2,3]; let v=[1,2,256]; let const_b=b;",
    )
    .unwrap();
    for bad in [
        r#"base64::decode("AQIDBA==", b)"#,
        r#"base64::decode("AZ==", b)"#,
        r#"binascii::unhexlify("aaGG", b)"#,
        r#"binascii::unhexlify("aaa", b)"#,
        r#"text::encode("four",b)"#,
        r#"struct::pack_into("<3B",b,0,v)"#,
        r#"struct::unpack_from("<3B",v,0,b)"#,
        r#"struct::pack_into("<3B",b,-1,v)"#,
        r#"struct::from_bits(2143289344)"#,
        r#"struct::calcsize("<800i")"#,
        r#"struct::calcsize("!H1")"#,
        r#"struct::calcsize("stuff")"#,
        r#"base64::decode("AA==",const_b)"#,
        r#"json::parse_array("[4, 5, false]",b)"#,
        r#"json::parse_array("[4,5,6,7]",b)"#,
    ] {
        assert!(execute(&mut vm, bad).is_err(), "{bad}");
        assert_eq!(
            execute(&mut vm, "binascii::hexlify(b)").unwrap(),
            ["010203"],
            "{bad}"
        );
    }
}

#[test]
fn typed_json_escapes_keys_handles_arrays_and_checks_the_complete_document() {
    assert_eq!(
        run(r#"
        let mut msg=json::add_i32("{}", "id", 42);
        msg=json::add_f32(msg,"temp",-0.25);
        msg=json::add_str(msg,"name","a\"b\n🦀");
        msg=json::add_bool(msg,"ok",true);
        assert(json::is_object(msg) && json::has(msg,"name") && !json::has(msg,"missing"));
        assert(json::get_str(msg,"name")=="a\"b\n🦀" && json::get_i32(msg,"id")==42);
        assert(json::get_bool(msg,"ok") && json::get_f32(msg,"temp")==-0.25);
        assert(json::get_i32("{\"x\":{\"id\":4},\"id\":9}","id")==9);
        assert(json::get_str("{\"s\":\"\\ud83e\\udd80\"}","s")=="🦀");
        let mut b=[0;3]; assert(json::parse_array("[-1,0,2]",b)==3);
        print(json::array(b));
        print(json::quote("a\"b"));
        msg
    "#),
        [
            "[-1,0,2]",
            r#""a\"b""#,
            r#"{"id":42,"temp":-0.25,"name":"a\"b\n🦀","ok":true}"#
        ]
    );
    for s in [
        "",
        "[]",
        "null",
        "{",
        "{,}",
        r#"{"x":1,}"#,
        r#"{"a":,}"#,
        r#"{"a":1}x"#,
        r#"{"a":[1,]}"#,
    ] {
        assert_eq!(run(&format!("json::is_object({s:?})")), ["false"], "{s}");
    }
    for bad in [
        r#"json::get_i32("{\"x\":1.2}","x")"#,
        r#"json::get_i32("{\"x\":1,\"x\":2}","x")"#,
        r#"json::add_bool("{\"ok\":false}","ok",true)"#,
        r#"json::get_bool("{}","ok")"#,
        r#"json::get_str("{\"s\":\"\\u001e\"}","s")"#,
        r#"json::get_i32("{\"x\":2,\"q\":bad}","x")"#,
    ] {
        assert!(execute(&mut Vm::new(), bad).is_err(), "{bad}");
    }
}
