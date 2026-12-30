use crate::{Result, project};
use microrust::library::signatures;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Write},
    path::Path,
};

const DRIVERS: &[(&str, &str)] = &[
    ("ads1115", include_str!("../libraries/ads1115.mr")),
    ("apa102", include_str!("../libraries/apa102.mr")),
    ("bh1750", include_str!("../libraries/bh1750.mr")),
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

pub fn list(name: Option<&str>) -> Result<()> {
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
    } else if !found {
        return Err(format!(
            "unknown library {name:?}. Run microrust libs to see available names."
        )
        .into());
    }
    Ok(())
}

pub fn add(input: &str, dir: &str) -> Result<()> {
    if let Some(source) = driver(input) {
        return install(input, source, dir);
    }
    if signatures().any(|(module, _, _)| module == input) {
        return Err(format!(
            "{input} is built in. Run microrust libs {input} for available calls."
        )
        .into());
    }
    if input.contains("://") || input.starts_with("//") || input.starts_with(r"\\") {
        return Err("expected a local .mr file".into());
    }
    let path = Path::new(input);
    let Some(name) = path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_suffix(".mr"))
    else {
        return Err(format!(
            "unknown library {input:?}. Run microrust libs or pass a local .mr file."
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
    // A trailing slash can make symlink_metadata follow a directory link.
    let dir = Path::new(dir).components().as_path();
    if !dir
        .symlink_metadata()
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .is_dir()
    {
        return Err(format!(
            "{}: expected a directory, symlinks are not allowed",
            dir.display()
        )
        .into());
    }
    let dest = dir.join(format!("{name}.mr"));
    let mut file =
        File::create_new(&dest).map_err(|e| format!("cannot create {}: {e}", dest.display()))?;
    if let Err(e) = file
        .write_all(source.as_bytes())
        .and_then(|_| file.sync_all())
    {
        drop(file);
        fs::remove_file(&dest).map_err(|cleanup| {
            format!(
                "cannot write {}: {e}. Could not remove incomplete file: {cleanup}",
                dest.display()
            )
        })?;
        return Err(format!("cannot write {}: {e}", dest.display()).into());
    }
    writeln!(
        io::stdout(),
        "Added {}. Insert `mod {name};` before use.",
        dest.display()
    )?;
    Ok(())
}
