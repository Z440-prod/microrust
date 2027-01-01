#![cfg(feature = "host")]

use microrust::library::signatures;
use std::{collections::BTreeSet, fs, path::PathBuf, process::Command};

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("microrust-libs-{}-{name}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn cli(&self, args: &[&str], success: bool) -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_microrust"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.success(), success, "{args:?}: {output:?}");
        String::from_utf8(if success {
            output.stdout
        } else {
            output.stderr
        })
        .unwrap()
        .replace("\r\n", "\n")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn native_catalog_matches_compiler() {
    let dir = Scratch::new("native");
    let catalog = dir.cli(&["libs"], true);
    for module in signatures().map(|(m, _, _)| m).collect::<BTreeSet<_>>() {
        assert!(catalog.contains(module));
        let details = dir.cli(&["libs", module], true);
        for (_, function, signature) in signatures().filter(|&(m, _, _)| m == module) {
            assert!(
                details.contains(&format!("{module}::{function}{signature}")),
                "{details}"
            );
        }
    }
    assert!(
        dir.cli(&["libs", "math"], true)
            .contains("math::sqrt(f32) -> f32")
    );
    assert!(dir.cli(&["add", "math"], false).contains("built in"));
    assert!(
        dir.cli(&["libs", "missing"], false)
            .contains("microrust libs")
    );
    assert!(dir.0.read_dir().unwrap().next().is_none());
}

#[test]
fn published_driver_examples_import_and_standard_library_examples_run() {
    let dir = Scratch::new("examples");
    let mut modules = BTreeSet::new();
    for guide in [
        "drivers",
        "serial-drivers",
        "buses",
        "stdlib",
        "packages",
        "porting",
    ] {
        let text = fs::read_to_string(format!("docs/{guide}.md")).unwrap();
        for block in text.split("```rust\n").skip(1) {
            let (program, _) = block.split_once("```").unwrap();
            for line in program.lines() {
                if let Some(name) = line.strip_prefix("mod ").and_then(|s| s.strip_suffix(';'))
                    && modules.insert(name.to_owned())
                {
                    dir.cli(&["add", name], true);
                }
            }
            fs::write(dir.0.join("main.mr"), program).unwrap();
            let mode = if matches!(guide, "stdlib" | "packages")
                || (guide == "porting" && !program.starts_with("mod "))
            {
                "run"
            } else {
                "check"
            };
            dir.cli(&[mode, "main.mr"], true);
        }
    }
    let shipped: BTreeSet<_> = fs::read_dir("libraries")
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "mr"))
        .map(|p| p.file_stem().unwrap().to_str().unwrap().to_owned())
        .collect();
    assert_eq!(modules, shipped);
}

#[test]
fn bundled_modules_list_their_functions_install_exactly_and_import() {
    let dir = Scratch::new("bundled");
    let catalog = dir.cli(&["libs"], true);
    assert!(catalog.contains("17 bundled source modules"));
    dir.cli(&["add", "bme280"], true);
    assert_eq!(
        fs::read_to_string(dir.0.join("bme280.mr")).unwrap(),
        include_str!("../examples/environment/bme280.mr")
    );
    for entry in fs::read_dir("libraries").unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|ext| ext != "mr") {
            continue;
        }
        let name = path.file_stem().unwrap().to_str().unwrap();
        let source = fs::read_to_string(&path).unwrap();
        let summary = source
            .lines()
            .next()
            .unwrap()
            .strip_prefix("//")
            .unwrap()
            .trim();
        assert!(
            catalog.contains(name) && catalog.contains(summary),
            "{name}"
        );
        let details = dir.cli(&["libs", name], true);
        let headers: Vec<_> = source
            .lines()
            .map(str::trim_start)
            .filter(|s| s.starts_with("fn "))
            .map(|s| {
                s.split_once('{')
                    .expect("keep the signature on one line")
                    .0
                    .trim_end()
            })
            .collect();
        assert!(!headers.is_empty(), "{name}");
        assert_eq!(
            details
                .lines()
                .map(str::trim)
                .filter(|s| s.starts_with("fn "))
                .collect::<Vec<_>>(),
            headers
        );
        let import = format!("mod {name};");
        assert!(dir.cli(&["add", name], true).contains(&import));
        assert_eq!(
            fs::read_to_string(dir.0.join(format!("{name}.mr"))).unwrap(),
            source
        );
        fs::write(dir.0.join("main.mr"), import).unwrap();
        dir.cli(&["check", "main.mr"], true);
    }
    fs::write(
        dir.0.join("main.mr"),
        "mod debounce;
let mut key = [0; 3];
print(debounce_update(key, true, 0, 20));
print(debounce_update(key, true, 20, 20));
",
    )
    .unwrap();
    assert_eq!(dir.cli(&["run", "main.mr"], true), "false\ntrue\n");
}

#[test]
fn local_path_selects_one_source_even_when_names_overlap() {
    let dir = Scratch::new("local");
    dir.cli(&["init", "my project"], true);
    let source =
        "mod factor;\r\nprint(\"local module\");\r\nfn double(n: i32) -> i32 { n * SCALE }";
    fs::write(dir.0.join("factor.mr"), "const SCALE: i32 = 2;").unwrap();
    fs::write(dir.0.join("tmp102.mr"), source).unwrap();
    let added = dir.cli(&["add", "./tmp102.mr", "my project"], true);
    assert!(!added.contains("local module"));
    assert!(!dir.0.join("my project/factor.mr").exists());
    dir.cli(&["add", "factor.mr", "my project"], true);
    dir.cli(&["add", "tmp102", "my project"], false);
    assert_eq!(
        fs::read_to_string(dir.0.join("my project/tmp102.mr")).unwrap(),
        source
    );
    fs::write(
        dir.0.join("my project/main.mr"),
        "mod tmp102;\nprint(double(21));",
    )
    .unwrap();
    assert_eq!(
        dir.cli(&["run", "my project/main.mr"], true),
        "local module\n42\n"
    );
}

#[test]
fn invalid_sources_never_create_a_module() {
    let dir = Scratch::new("invalid");
    let dest = dir.0.join("out");
    fs::create_dir(&dest).unwrap();
    for name in [
        "1st.mr",
        "not-valid.mr",
        "café.mr",
        "a.b.mr",
        "abcdefghijklmnopqrstuvwxyzabcdefg.mr",
        "helper.txt",
    ] {
        fs::write(dir.0.join(name), "1").unwrap();
        dir.cli(&["add", name, "out"], false);
    }
    fs::create_dir(dir.0.join("folder.mr")).unwrap();
    for input in [
        "folder.mr",
        "missing.mr",
        "unknown",
        "../tmp102",
        "https://example.org/part.mr",
    ] {
        dir.cli(&["add", input, "out"], false);
    }
    for content in [vec![0xff], vec![0], vec![b' '; microrust::MAX_SOURCE + 1]] {
        fs::write(dir.0.join("part.mr"), content).unwrap();
        dir.cli(&["add", "part.mr", "out"], false);
    }
    assert!(dest.read_dir().unwrap().next().is_none());
    dir.cli(&["add", "debounce", "absent"], false);
    assert!(!dir.0.join("absent").exists());
}

#[cfg(unix)]
#[test]
fn reject_symlink_sources_directories_and_dangling_targets() {
    use std::os::unix::fs::symlink;
    let dir = Scratch::new("links");
    fs::create_dir(dir.0.join("out")).unwrap();
    fs::write(dir.0.join("real.mr"), "1").unwrap();
    symlink("real.mr", dir.0.join("link.mr")).unwrap();
    symlink("out", dir.0.join("elsewhere")).unwrap();
    dir.cli(&["add", "link.mr", "out"], false);
    dir.cli(&["add", "real.mr", "elsewhere/"], false);
    assert!(dir.0.join("out").read_dir().unwrap().next().is_none());
    for target in ["real.mr", "missing.mr"] {
        let link = dir.0.join("debounce.mr");
        symlink(target, &link).unwrap();
        dir.cli(&["add", "debounce"], false);
        assert!(link.is_symlink());
        fs::remove_file(link).unwrap();
    }
    assert!(!dir.0.join("missing.mr").exists());
    assert_eq!(fs::read_to_string(dir.0.join("real.mr")).unwrap(), "1");
}

impl Scratch {
    fn write(&self, path: &str, data: &str) {
        fs::write(self.0.join(path), data).unwrap();
    }

    fn package(&self, path: &str, manifest: &str, source: &str) {
        let dir = self.0.join(path);
        fs::create_dir_all(&dir).unwrap();
        let name = dir.file_name().unwrap().to_str().unwrap();
        self.write(&format!("{path}/microrust.pkg"), manifest);
        self.write(&format!("{path}/{name}.mr"), source);
    }
}

#[test]
fn separate_namespaces_expand_once_with_original_error_locations() {
    let dir = Scratch::new("namespaces");
    dir.write(
        "first.mr",
        "use shared;\nfn private() { 2 }\npub fn value() { shared::ratio(private()) } // eof",
    );
    dir.write(
        "second.mr",
        "use shared;\r\nfn private() { 3 }\r\npub fn value() { shared::ratio(private()) }",
    );
    dir.write(
        "shared.mr",
        "// use missing;\n\npub fn ratio(n: i32) -> i32 {\n  42 / n\n}",
    );
    dir.write("main.mr", "use first; // import\nuse second;\nuse first;\nmod local { pub fn extra() { 7 } }\nprint(first::value() + second::value() + local::extra());");
    assert_eq!(dir.cli(&["run", "main.mr"], true), "42\n");
    dir.write("main.mr", "use first;\nfirst::private();");
    let e = dir.cli(&["check", "main.mr"], false);
    assert!(e.contains("main.mr:2:") && e.contains("private"), "{e}");
    dir.write("main.mr", "use first;\nfirst::value();");
    dir.write(
        "first.mr",
        "use shared;\npub fn value() { shared::ratio(0) }",
    );
    let e = dir.cli(&["run", "main.mr"], false);
    assert!(e.contains("shared.mr:4:6: division by zero"), "{e}");
    dir.write("shared.mr", "\n\npub fn ratio(n: i32) -> i32 { n + }");
    for cmd in ["check", "run", "save", "send"] {
        let args = if matches!(cmd, "send" | "save") {
            vec![cmd, "unused-port", "main.mr"]
        } else {
            vec![cmd, "main.mr"]
        };
        assert!(dir.cli(&args, false).contains("shared.mr:3:"));
    }
}

#[test]
fn namespace_cannot_escape_its_wrapper_or_mix_import_styles() {
    let dir = Scratch::new("isolation");
    for line in [
        "use ../escape;",
        "use a; use b;",
        "fn f() {\nuse a;\n}",
        "use a { }",
    ] {
        dir.write("main.mr", line);
        assert!(dir.cli(&["check", "main.mr"], false).contains("use name;"));
    }
    dir.write("main.mr", "use driver;");
    for (source, expected) in [
        ("}\nprint(19);\nmod reopen {", "unmatched delimiter"),
        ("pub fn bad() {", "unclosed delimiter"),
        ("pub fn bad() { (1] }", "unmatched delimiter"),
        ("mod sneaky;", "use name;"),
        ("use driver;", "module cycle"),
        ("print(1);", "module"),
    ] {
        dir.write("driver.mr", source);
        let e = dir.cli(&["check", "main.mr"], false);
        assert!(e.contains(expected), "{source}: {e}");
    }
    dir.write("driver.mr", "pub fn show() { print(\"} // (\"); } // }");
    dir.write("main.mr", "use driver;\ndriver::show()");
    assert_eq!(dir.cli(&["run", "main.mr"], true), "} // (\n");
    dir.write("main.mr", "use driver;\nmod driver;");
    assert!(
        dir.cli(&["check", "main.mr"], false)
            .contains("both mod and use")
    );
    dir.write("driver.mr", &" ".repeat(microrust::MAX_SOURCE));
    dir.write("main.mr", "use driver;");
    assert!(
        dir.cli(&["check", "main.mr"], false)
            .contains("expanded source exceeds")
    );
}

#[test]
fn scaffold_test_inspect_vendor_and_retest_locally() {
    let dir = Scratch::new("author");
    assert!(
        dir.cli(&["init", "--lib"], false)
            .contains("init --lib NAME")
    );
    assert!(!dir.0.join("--lib").exists());
    for name in ["test", "bad-name", "math", "if"] {
        dir.cli(&["init", "--lib", name], false);
        assert!(!dir.0.join(name).exists());
    }
    dir.cli(&["init", "--lib", "sensor"], true);
    dir.cli(&["init", "--lib", "sensor"], false);
    dir.cli(&["check", "sensor/sensor.mr"], true);
    let api = dir.cli(&["libs", "./sensor"], true);
    assert!(
        api.contains("sensor 0.1.0")
            && api.contains("pub fn scale(value: i32) -> i32")
            && !api.contains("double"),
        "{api}"
    );
    dir.write("sensor/LICENSE", "Example license\n");
    dir.write("sensor/NOTICE", "Example notices\n");
    dir.write("sensor/.env", "not a package file");
    dir.write(
        "sensor/test_extra.mr",
        "use sensor;\nassert(sensor::scale(-2) == -4);",
    );
    assert!(dir.cli(&["test", "sensor"], true).contains("Passed 2"));
    dir.cli(&["init", "app"], true);
    dir.cli(&["add", "./sensor", "app"], true);
    dir.cli(&["add", "./sensor", "app"], true);
    dir.cli(&["test", "app/vendor/sensor"], true);
    let copy = dir.0.join("app/vendor/sensor");
    for file in [
        "microrust.pkg",
        "sensor.mr",
        "test.mr",
        "test_extra.mr",
        "README.md",
        "LICENSE",
        "NOTICE",
    ] {
        assert_eq!(
            fs::read(copy.join(file)).unwrap(),
            fs::read(dir.0.join("sensor").join(file)).unwrap()
        );
    }
    assert!(!copy.join(".env").exists());
    let example = include_str!("../docs/packages.md")
        .split_once("```microrust\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    dir.write("app/main.mr", example);
    assert_eq!(dir.cli(&["run", "app/main.mr"], true), "42\n");
    dir.write("sensor/test.mr", "assert(true);");
    assert!(dir.cli(&["test", "sensor"], false).contains("use sensor;"));
    dir.write("app/vendor/sensor/test.mr", "use sensor;\nassert(false);");
    assert!(
        dir.cli(&["test", "app/vendor/sensor"], false)
            .contains("test.mr:2:")
    );
    assert!(
        dir.cli(&["add", "./sensor", "app"], false)
            .contains("Refusing to overwrite")
    );
    dir.write("app/sensor.mr", "pub fn scale() { 0 }");
    assert!(
        dir.cli(&["check", "app/main.mr"], false)
            .contains("ambiguous")
    );
    assert!(dir.cli(&["test"], false).contains("no test"));
}

#[test]
fn dependency_diamond_is_pinned_and_checked_before_writes() {
    let dir = Scratch::new("pins");
    let top = "package probe 1.2.3\nrequires left 1.0.0\nrequires right 1.0.0";
    dir.package(
        "probe",
        top,
        "use left;\nuse right;\npub fn read() -> i32 { left::read() + right::read() }",
    );
    let core = "pub fn base() -> i32 { 21 }";
    dir.package("probe/vendor/units", "package units 2.0.0", core);
    for side in ["left", "right"] {
        dir.package(
            &format!("probe/vendor/{side}"),
            &format!("package {side} 1.0.0\nrequires units 2.0.0"),
            "use units;\npub fn read() -> i32 { units::base() }",
        );
    }
    dir.cli(&["init", "app"], true);
    dir.write(
        "probe/vendor/right/microrust.pkg",
        "package right 1.0.0\nrequires units 1.0.0",
    );
    let e = dir.cli(&["add", "probe", "app"], false);
    assert!(e.contains("requires units 1.0.0, found 2.0.0"), "{e}");
    assert!(!dir.0.join("app/vendor").exists());
    dir.write(
        "probe/vendor/right/microrust.pkg",
        "package right 1.0.0\nrequires units 2.0.0",
    );
    dir.package(
        "app/vendor/units",
        "package units 2.0.0",
        "pub fn base() -> i32 { 100 }",
    );
    dir.cli(&["add", "probe", "app"], false);
    for side in ["probe", "left", "right"] {
        assert!(!dir.0.join("app/vendor").join(side).exists());
    }
    dir.write("app/vendor/units/units.mr", core);
    dir.cli(&["add", "probe", "app"], true);
    dir.write(
        "app/main.mr",
        "use probe;\nuse units;\nprint(probe::read());",
    );
    assert_eq!(dir.cli(&["run", "app/main.mr"], true), "42\n");
    dir.write("app/vendor/units/microrust.pkg", "package units 3.0.0");
    assert!(
        dir.cli(&["check", "app/main.mr"], false)
            .contains("requires units 2.0.0")
    );
    dir.write(
        "probe/vendor/units/microrust.pkg",
        "package units 2.0.0\nrequires probe 1.2.3",
    );
    dir.write("probe/vendor/units/units.mr", "use probe;\n");
    assert!(dir.cli(&["libs", "probe"], false).contains("module cycle"));
}

#[test]
fn a_library_accepts_only_matching_dependency_pins_and_can_be_vendored_again() {
    let dir = Scratch::new("author-dependency");
    dir.cli(&["init", "--lib", "sensor"], true);
    dir.package(
        "filter",
        "package filter 1.0.0\nrequires sensor 0.2.0",
        "use sensor;\npub fn scale(n: i32) -> i32 { sensor::scale(n) }",
    );
    let error = dir.cli(&["libs", "filter"], false);
    assert!(error.contains("missing dependency sensor 0.2.0"), "{error}");
    let error = dir.cli(&["add", "./sensor", "filter"], false);
    assert!(
        error.contains("requires sensor 0.2.0, found 0.1.0"),
        "{error}"
    );
    assert!(!dir.0.join("filter/vendor").exists());
    dir.write("sensor/microrust.pkg", "package sensor 0.2.0\n");
    dir.cli(&["add", "./sensor", "filter"], true);
    dir.write(
        "filter/test.mr",
        "use filter;\nassert(filter::scale(21) == 42);",
    );
    dir.cli(&["test", "filter"], true);
    dir.cli(&["init", "app"], true);
    dir.cli(&["add", "./filter", "app"], true);
    dir.cli(&["test", "app/vendor/filter"], true);
    dir.cli(&["test", "app/vendor/sensor"], true);
    dir.cli(&["add", "./sensor", "app/vendor/filter"], false);
    assert!(!dir.0.join("app/vendor/filter/vendor").exists());
    let error = dir.cli(&["add", "sensor/sensor.mr", "app"], false);
    assert!(error.contains("conflicts with package sensor"), "{error}");
    assert!(!dir.0.join("app/sensor.mr").exists());
}

#[test]
fn application_tests_use_fresh_sessions_and_stable_file_order() {
    let dir = Scratch::new("test-directory");
    for (name, value) in [("test_z", 3), ("test_a", 2), ("test", 1)] {
        dir.write(
            &format!("{name}.mr"),
            &format!("mod fixture {{ pub const N = {value}; }} print(fixture::N);"),
        );
    }
    dir.write("main.mr", "assert(false);");
    let output = dir.cli(&["test"], true);
    let values: Vec<_> = output
        .lines()
        .filter_map(|s| s.parse::<i32>().ok())
        .collect();
    assert_eq!(values, [1, 2, 3]);
    assert!(output.contains("Passed 3"));
}

#[test]
fn reject_invalid_packages_and_declarations_before_installing() {
    let dir = Scratch::new("manifest");
    dir.package("sensor", "", "pub fn scale(x) { x }");
    dir.cli(&["init", "app"], true);
    for data in [
        "",
        "# nothing here",
        "package sensor 1.0",
        "package sensor -1.0.0",
        "package sensor 01.0.0",
        "package sensor 1.0.0.0",
        "package sensor 1.4294967296.0",
        "package sensor 1.0.0 trailing",
        "package ../sensor 1.0.0",
        "package sensor 1.0.0\nrequires sensor 1.0.0",
        "package sensor 1.0.0\npackage sensor 2.0.0",
        "package sensor 1.0.0\nrequires data 1.0.0\nrequires data 1.0.0",
        "package sensor 1.0.0\nrequires data 1.0.0",
    ] {
        dir.write("sensor/microrust.pkg", data);
        dir.cli(&["add", "sensor", "app"], false);
    }
    dir.write("sensor/microrust.pkg", "package sensor 1.0.0 # release");
    dir.write("sensor/sensor.mr", "use missing;\n");
    assert!(
        dir.cli(&["add", "sensor", "app"], false)
            .contains("undeclared dependency")
    );
    dir.write("sensor/sensor.mr", "}\nprint(\"surprise\");\nmod escape {");
    dir.cli(&["add", "sensor", "app"], false);
    dir.write("sensor/sensor.mr", "pub fn read() -> i32 { false }");
    dir.cli(&["add", "sensor", "app"], false);
    assert!(!dir.0.join("app/vendor").exists());
    dir.write("sensor/sensor.mr", "pub fn read() { assert(false); }");
    dir.write("sensor/test.mr", "use sensor;\nassert(false);");
    dir.cli(&["libs", "sensor"], true);
    dir.cli(&["add", "sensor", "app"], true);
    dir.cli(&["test", "app/vendor/sensor"], false);
}

#[cfg(unix)]
#[test]
fn package_install_rejects_symbolic_links_and_preserves_destinations() {
    use std::os::unix::fs::symlink;
    let dir = Scratch::new("pkglinks");
    dir.cli(&["init", "--lib", "sensor"], true);
    dir.cli(&["init", "app"], true);
    symlink("sensor", dir.0.join("alias")).unwrap();
    dir.cli(&["add", "alias/", "app"], false);
    for file in ["microrust.pkg", "sensor.mr", "test.mr", "README.md"] {
        let path = dir.0.join("sensor").join(file);
        let hold = dir.0.join("original");
        fs::rename(&path, &hold).unwrap();
        symlink(&hold, &path).unwrap();
        dir.cli(&["add", "sensor", "app"], false);
        assert!(!dir.0.join("app/vendor").exists());
        fs::remove_file(&path).unwrap();
        fs::rename(&hold, &path).unwrap();
    }
    let vendor = dir.0.join("app/vendor");
    symlink("../sensor", &vendor).unwrap();
    dir.cli(&["add", "sensor", "app"], false);
    fs::remove_file(&vendor).unwrap();
    fs::create_dir(&vendor).unwrap();
    symlink("../../sensor", vendor.join("sensor")).unwrap();
    dir.cli(&["add", "sensor", "app"], false);
    dir.write("app/main.mr", "use sensor;\nprint(sensor::scale(1));");
    assert!(dir.cli(&["run", "app/main.mr"], false).contains("symlink"));
}

#[test]
fn portable_probe_example_exposes_only_its_public_interface() {
    let dir = Scratch::new("probe");
    let examples = fs::canonicalize("examples/packages").unwrap();
    let pkg = examples.join("vendor/probe");
    let path = pkg.to_str().unwrap();
    let api = dir.cli(&["libs", path], true);
    for part in [
        "requires adc_scale 1.0.0",
        "pub enum Band",
        "InRange",
        "pub struct Sample",
        "pub millivolts: i32",
        "pub fn band(self) -> Band",
        "pub fn from_code(raw: i32, reference_mv: i32) -> Self",
    ] {
        assert!(api.contains(part), "{part}: {api}");
    }
    assert!(
        !api.lines()
            .any(|line| line.trim_start().starts_with("raw:"))
    );
    dir.cli(&["add", path], true);
    dir.cli(&["test", "vendor/probe"], true);
    dir.cli(&["test", "vendor/adc_scale"], true);
    fs::copy(examples.join("main.mr"), dir.0.join("main.mr")).unwrap();
    fs::copy(examples.join("onboard.mr"), dir.0.join("onboard.mr")).unwrap();
    assert_eq!(dir.cli(&["run", "main.mr"], true), "1650\n");
    dir.cli(&["check", "onboard.mr"], true);
}
