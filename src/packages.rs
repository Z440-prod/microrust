use crate::{
    Project, Result,
    manifest::{self, Package},
    project,
};
use microrust::{Lexer, Vm, library::signatures};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};

const DRIVERS: &[(&str, &str)] = &[
    ("ads1115", include_str!("../libraries/ads1115.mr")),
    ("apa102", include_str!("../libraries/apa102.mr")),
    ("bh1750", include_str!("../libraries/bh1750.mr")),
    ("bme280", include_str!("../examples/environment/bme280.mr")),
    ("debounce", include_str!("../libraries/debounce.mr")),
    ("ds3231", include_str!("../libraries/ds3231.mr")),
    ("ina219", include_str!("../libraries/ina219.mr")),
    ("max31855", include_str!("../libraries/max31855.mr")),
    ("max7219", include_str!("../libraries/max7219.mr")),
    ("mcp23017", include_str!("../libraries/mcp23017.mr")),
    ("mcp3008", include_str!("../libraries/mcp3008.mr")),
    ("mpu6050", include_str!("../libraries/mpu6050.mr")),
    ("pca9685", include_str!("../libraries/pca9685.mr")),
    ("serial_line", include_str!("../libraries/serial_line.mr")),
    ("sht31", include_str!("../libraries/sht31.mr")),
    ("ssd1306", include_str!("../libraries/ssd1306.mr")),
    ("tmp102", include_str!("../libraries/tmp102.mr")),
];

fn driver(name: &str) -> Option<&'static str> {
    DRIVERS
        .iter()
        .find_map(|&(id, source)| (id == name).then_some(source))
}

fn description(source: &str) -> &str {
    source
        .lines()
        .next()
        .unwrap_or_default()
        .trim_start_matches("// ")
}

pub fn list(name: Option<&str>, vm: &mut Vm) -> Result<()> {
    let mut out = io::stdout().lock();
    let Some(name) = name else {
        let mut counts = BTreeMap::new();
        for (module, _, _) in signatures() {
            *counts.entry(module).or_insert(0) += 1;
        }
        writeln!(out, "Native namespaces (ready to use)")?;
        for (module, count) in counts {
            let suffix = if count == 1 { "" } else { "s" };
            writeln!(out, "  {module:<12} {count} function{suffix}")?;
        }
        writeln!(
            out,
            "\n{} bundled source modules (microrust add NAME [DIR])",
            DRIVERS.len()
        )?;
        for &(name, source) in DRIVERS {
            writeln!(out, "  {name:<12} {}", description(source))?;
        }
        writeln!(out, "\nRun microrust libs NAME for function signatures.")?;
        writeln!(
            out,
            "Use microrust libs ./DIR for a local package's public API."
        )?;
        return Ok(());
    };

    let mut found = false;
    for (module, function, signature) in signatures().filter(|&(module, _, _)| module == name) {
        if !found {
            writeln!(out, "Native namespace {module} (ready to use)")?;
            found = true;
        }
        writeln!(out, "  {module}::{function}{signature}")?;
    }
    if let Some(source) = driver(name) {
        writeln!(
            out,
            "{name}.mr ({} bytes) — {}",
            source.len(),
            description(source)
        )?;
        for line in source
            .lines()
            .map(str::trim_start)
            .filter(|s| s.starts_with("fn "))
        {
            if let Some((header, _)) = line.split_once('{') {
                writeln!(out, "  {}", header.trim_end())?;
            }
        }
        writeln!(
            out,
            "Run microrust add {name} [DIR], then insert `mod {name};` before use."
        )?;
    } else if !found && local(name) && Path::new(name).is_dir() {
        let project = Project::library(Path::new(name))?;
        project.compile(vm)?;
        let package = &project.packages[0];
        writeln!(
            out,
            "{} {} (use {};)",
            package.name, package.version, package.name
        )?;
        for (dep, pin) in &package.requires {
            writeln!(out, "  requires {dep} {pin}")?;
        }
        api(&package.source, &mut out)?;
    } else if !found {
        return Err(format!(
            "unknown library {name:?}. Run microrust libs to see available names."
        )
        .into());
    }
    Ok(())
}

fn local(input: &str) -> bool {
    !input.contains("://") && !input.starts_with("//") && !input.starts_with(r"\\")
}

pub fn add(input: &str, dir: &str, vm: &mut Vm) -> Result<()> {
    if let Some(source) = driver(input) {
        return install(input, source, dir);
    }
    if signatures().any(|(module, _, _)| module == input) {
        return Err(format!(
            "{input} is built in. Run microrust libs {input} for available calls."
        )
        .into());
    }
    if !local(input) {
        return Err("expected a local .mr file or package directory".into());
    }
    let path = Path::new(input);
    if path.is_dir() {
        let project = Project::library(path)?;
        project.compile(vm)?;
        return vendor(&project.packages, Path::new(dir));
    }
    let Some(name) = path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_suffix(".mr"))
    else {
        return Err(format!(
            "unknown library {input:?}. Run microrust libs or pass a local .mr file or package directory."
        )
        .into());
    };
    if !project::valid_module_name(name) {
        return Err(format!(
            "invalid module name {name:?}. Use 1–32 ASCII letters, digits or underscores. Start with a letter or underscore."
        ).into());
    }
    let source = project::read_source(path, false)?;
    if source
        .bytes()
        .any(|b| b.is_ascii_control() && !matches!(b, b'\n' | b'\r' | b'\t'))
    {
        return Err(format!("{input}: unexpected control character").into());
    }
    install(name, &source, dir)
}

fn install(name: &str, source: &str, dir: &str) -> Result<()> {
    let dir = manifest::directory(Path::new(dir))?;
    let dest = dir.join(format!("{name}.mr"));
    if manifest::has_package(&dir.join("vendor"), name)? {
        return Err(format!("{} conflicts with package {name}", dest.display()).into());
    }
    create(&[(dest.clone(), Some(source.to_owned()))])?;
    writeln!(
        io::stdout(),
        "Added {}. Insert `mod {name};` for shared definitions or `use {name};` for a module with pub items.",
        dest.display()
    )?;
    Ok(())
}

pub fn bundle(source: String, output: &str) -> Result<()> {
    if !output.ends_with(".mr") {
        return Err("expected a new .mr output file".into());
    }
    let len = source.len();
    create(&[(PathBuf::from(output), Some(source))])?;
    println!("Bundled {len} bytes in {output}");
    Ok(())
}

pub fn init(path: &str, vm: &mut Vm) -> Result<()> {
    let dir = Path::new(path);
    let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if !project::valid_module_name(name) || name == "test" {
        return Err(
            "choose a module name for the directory, e.g. sensor (test is reserved)".into(),
        );
    }
    let source = "fn double(value: i32) -> i32 { value * 2 }\n\npub fn scale(value: i32) -> i32 { double(value) }\n";
    let test = format!("use {name};\n\nassert({name}::scale(21) == 42);\n");
    vm.compile(&format!(
        "mod {name} {{\n{source}}}\nassert({name}::scale(21) == 42);"
    ))
    .map_err(|e| format!("cannot use {name} as a namespace: {}", e.message))?;
    create(&[
        (dir.to_owned(), None),
        (
            dir.join(manifest::MANIFEST),
            Some(format!("package {name} 0.1.0\n")),
        ),
        (dir.join(format!("{name}.mr")), Some(source.to_owned())),
        (dir.join("test.mr"), Some(test)),
        (
            dir.join("README.md"),
            Some(format!(
                "# {name}\n\nRun `microrust test` here. Import this package with `use {name};`.\n\nDocument the units, inputs, outputs and license before distribution.\n"
            )),
        ),
    ])?;
    println!("Created {path}. Try microrust test {path:?}");
    Ok(())
}

pub fn tests(dir: &Path) -> Result<Vec<PathBuf>> {
    let dir = manifest::directory(dir)?;
    let owner = if manifest::exists(&dir.join(manifest::MANIFEST))? {
        Some(Package::read(dir)?.name)
    } else {
        None
    };
    test_files(dir, owner.as_deref())
}

fn test_files(dir: &Path, owner: Option<&str>) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if let Some(name) = path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_suffix(".mr"))
            && (name == "test" || name.starts_with("test_"))
            && Some(name) != owner
        {
            if files.len() == 64 {
                return Err(format!("{}: at most 64 test files", dir.display()).into());
            }
            if !project::valid_module_name(name) || !entry.file_type()?.is_file() {
                return Err(format!(
                    "{}: expected a regular test file with a valid module name",
                    path.display()
                )
                .into());
            }
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn package_files(pkg: &Package) -> Result<BTreeMap<String, String>> {
    let mut files = BTreeMap::from([
        (manifest::MANIFEST.to_owned(), pkg.manifest.clone()),
        (format!("{}.mr", pkg.name), pkg.source.clone()),
    ]);
    for path in test_files(&pkg.dir, Some(&pkg.name))? {
        let source = project::read_source(&path, false)?;
        files.insert(
            path.file_name().unwrap().to_str().unwrap().to_owned(),
            source,
        );
    }
    for file in [
        "README.md",
        "LICENSE",
        "LICENSE.txt",
        "NOTICE",
        "NOTICE.txt",
    ] {
        let path = pkg.dir.join(file);
        if manifest::exists(&path)? {
            files.insert(
                file.to_owned(),
                project::read_text(&path, false, 512 * 1024)?,
            );
        }
    }
    Ok(files)
}

fn vendor(packages: &[Package], dir: &Path) -> Result<()> {
    let dir = manifest::directory(dir)?;
    if manifest::exists(&dir.join(manifest::MANIFEST))? {
        let owner = Package::read(dir)?;
        if owner.vendor() != owner.dir.join("vendor") {
            return Err("install dependencies into the project containing vendor/".into());
        }
        for pkg in packages {
            if let Some(pin) = owner.requires.get(&pkg.name) {
                pkg.check_pin(pin)?;
            }
        }
    }
    let vendor = dir.join("vendor");
    let mut changes = Vec::new();
    if manifest::exists(&vendor)? {
        manifest::directory(&vendor)?;
    } else {
        changes.push((vendor.clone(), None));
    }
    for pkg in packages {
        let path = vendor.join(&pkg.name);
        let sibling = dir.join(format!("{}.mr", pkg.name));
        if manifest::exists(&sibling)? {
            return Err(
                format!("{} conflicts with package {}", sibling.display(), pkg.name).into(),
            );
        }
        let files = package_files(pkg)?;
        if manifest::exists(&path)? {
            let other = Package::read(&path)?;
            if files != package_files(&other)? {
                return Err(format!(
                    "{} differs from {} {}. Refusing to overwrite.",
                    path.display(),
                    pkg.name,
                    pkg.version
                )
                .into());
            }
            continue;
        }
        changes.push((path.clone(), None));
        changes.extend(
            files
                .into_iter()
                .map(|(name, data)| (path.join(name), Some(data))),
        );
    }
    create(&changes)?;
    let pkg = &packages[0];
    println!(
        "{} {} ready in {}. Insert `use {};` before use.",
        pkg.name,
        pkg.version,
        vendor.display(),
        pkg.name
    );
    Ok(())
}

// None denotes a new directory. Roll back only entries created by this command.
fn create(changes: &[(PathBuf, Option<String>)]) -> Result<()> {
    let mut created = 0;
    for (path, data) in changes {
        let result = if let Some(text) = data {
            File::create_new(path).and_then(|mut file| {
                created += 1;
                file.write_all(text.as_bytes())?;
                file.sync_all()
            })
        } else {
            fs::create_dir(path).map(|()| created += 1)
        };
        if let Err(e) = result {
            let mut message = format!("cannot create {}: {e}", path.display());
            for (p, file) in changes[..created].iter().rev() {
                let cleanup = if file.is_some() {
                    fs::remove_file(p)
                } else {
                    fs::remove_dir(p)
                };
                if let Err(e) = cleanup {
                    message.push_str(&format!("\n  cannot remove {}: {e}", p.display()));
                }
            }
            return Err(message.into());
        }
    }
    Ok(())
}

fn render(tokens: &[&str]) -> String {
    let mut text = String::new();
    let mut previous = "";
    for &token in tokens {
        if !matches!(previous, "" | "(" | "::")
            && !matches!(token, "(" | ")" | "," | ":" | "::" | ";")
        {
            text.push(' ');
        }
        text.push_str(token);
        previous = token;
    }
    text
}

// The compiler has checked syntax. Walk complete declarations, skipping function bodies.
fn api(source: &str, out: &mut impl Write) -> Result<()> {
    let mut lexer = Lexer::new(source);
    let mut public = BTreeSet::new();
    let mut header = Vec::new();
    let mut depth = 0;
    let mut context = "";
    loop {
        let token = lexer.next_token().map_err(|e| e.to_string())?.text;
        if token.is_empty() {
            break;
        }
        match token {
            "{" => {
                match (depth, &header[..]) {
                    (0, ["pub", "fn", ..]) => writeln!(out, "  {}", render(&header))?,
                    (0, ["pub", kind @ ("struct" | "enum"), name]) => {
                        public.insert(*name);
                        context = kind;
                        writeln!(out, "  {}", render(&header))?;
                    }
                    (0, ["impl", name]) if public.contains(name) => {
                        context = "impl";
                        writeln!(out, "  impl {name}")?;
                    }
                    (1, ["pub", "fn", ..]) if context == "impl" => {
                        writeln!(out, "    {}", render(&header))?
                    }
                    _ => {}
                }
                depth += 1;
                header.clear();
            }
            "}" | "," if depth == 1 && matches!(context, "struct" | "enum") => {
                if !header.is_empty() && (context == "enum" || header[0] == "pub") {
                    writeln!(out, "    {}", render(&header))?;
                }
                if token == "}" {
                    depth = 0;
                    context = "";
                }
                header.clear();
            }
            "}" => {
                depth -= 1;
                if depth == 0 {
                    context = "";
                }
                header.clear();
            }
            ";" => {
                if depth == 0 && header.starts_with(&["pub", "const"]) {
                    writeln!(out, "  {};", render(&header))?;
                }
                header.clear();
            }
            _ if depth <= 1 => header.push(token),
            _ => {}
        }
    }
    Ok(())
}
