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
    assert!(catalog.contains("16 bundled source modules"));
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
