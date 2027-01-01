use crate::{
    Result,
    manifest::{self, Package},
};
use microrust::{Error, Lexer, MAX_SOURCE, Position, Vm};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub fn init(name: &str) -> Result<()> {
    let dir = Path::new(name);
    fs::create_dir(dir).map_err(|e| format!("cannot create project {name}: {e}"))?;
    for (file, source) in [
        (
            "main.mr",
            "mod blink;\n\nflash(3);\nprint(\"Hello, microRust!\");\n",
        ),
        (
            "blink.mr",
            "fn flash(count) {
    let led = Pin::led();
    for i in 0..count {
        led.on();
        sleep(100);
        led.off();
        sleep(100);
    }
}
",
        ),
    ] {
        let path = dir.join(file);
        File::create_new(&path)
            .and_then(|mut f| f.write_all(source.as_bytes()))
            .map_err(|e| format!("cannot create {}: {e}", path.display()))?;
    }
    println!(
        "Created {name}. Try microrust run {:?}",
        dir.join("main.mr")
    );
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Global,
    Named,
    Package(usize),
}

/// One source submission plus the original file and line for each expanded line.
#[derive(Default)]
pub struct Project {
    pub source: String,
    pub packages: Vec<Package>,
    vendor: PathBuf,
    files: Vec<(PathBuf, Scope)>,
    lines: Vec<(usize, usize)>,
}

impl Project {
    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let dir = path.parent().unwrap_or_else(|| Path::new(""));
        if manifest::exists(&dir.join(manifest::MANIFEST))? {
            let dir = if dir.as_os_str().is_empty() {
                Path::new(".")
            } else {
                dir
            };
            let owner = Package::read(dir)?;
            let entry = owner.dir.join(path.file_name().ok_or("expected a file")?);
            return Self::open(&entry, Some(owner));
        }
        Self::open(path, None)
    }

    pub fn library(dir: &Path) -> Result<Self> {
        let owner = Package::read(dir)?;
        Self::open(&owner.entry(), Some(owner))
    }

    fn open(path: &Path, owner: Option<Package>) -> Result<Self> {
        let mut project = Self::default();
        let mut scope = Scope::Global;
        if let Some(owner) = owner {
            if path == owner.entry() {
                scope = Scope::Package(0);
            }
            project.vendor = owner.vendor();
            project.packages.push(owner);
        } else {
            project.vendor = path.with_file_name("vendor");
        }
        project.include(path, scope, &mut Vec::new())?;
        Ok(project)
    }

    pub fn compile(&self, vm: &mut Vm) -> Result<()> {
        vm.compile(&self.source)
            .map_err(|e| self.explain(e.at, e.message).into())
    }

    pub fn check_test(&self) -> Result<()> {
        if let Some(owner) = self.packages.first()
            && self.files[0].0.parent() == Some(&owner.dir)
            && !self.files.iter().any(|(_, s)| *s == Scope::Package(0))
        {
            return Err(format!(
                "{}: tests must import the package with 'use {};'",
                self.files[0].0.display(),
                owner.name
            )
            .into());
        }
        Ok(())
    }

    fn include(&mut self, path: &Path, scope: Scope, active: &mut Vec<usize>) -> Result<()> {
        if let Some(id) = self.files.iter().position(|(p, _)| p == path) {
            if active.contains(&id) {
                return Err(format!("module cycle involving {}", path.display()).into());
            }
            if self.files[id].1 != scope {
                return Err(
                    format!("{}: cannot import with both mod and use", path.display()).into(),
                );
            }
            return Ok(());
        }
        if self.files.len() >= 64 {
            return Err("project exceeds 64 files".into());
        }
        let source = if let Scope::Package(i) = scope {
            self.packages[i].source.clone()
        } else {
            read_source(path, active.is_empty())?
        };
        let id = self.files.len();
        self.files.push((path.to_owned(), scope));
        active.push(id);
        let named = scope != Scope::Global;
        let mut depth = Vec::new();
        let mut body = Vec::new();
        let mut imports = BTreeSet::new();
        for (index, line) in source.split_inclusive('\n').enumerate() {
            let number = index + 1;
            let module = directive(line, &mut depth, named)
                .map_err(|e| diagnostic(path, number, line, e.at.column, e.message))?;
            if let Some((kind, name)) = module {
                let import = if kind == "use" {
                    imports.insert(name);
                    self.import(path, scope, name, active)
                } else if named {
                    return Err(format!(
                        "{}:{number}: a namespace imports dependencies with 'use name;'",
                        path.display()
                    )
                    .into());
                } else {
                    self.include(
                        &path.with_file_name(format!("{name}.mr")),
                        Scope::Global,
                        active,
                    )
                };
                import.map_err(|e| format!("{e}\n  imported from {}:{number}", path.display()))?;
            } else if named {
                // A namespace's dependencies must precede its wrapper.
                body.push((number, line));
            } else {
                self.line(id, number, line)?;
            }
        }
        if named {
            if !depth.is_empty() {
                return Err(format!(
                    "{}:{}: unclosed delimiter in namespace",
                    path.display(),
                    source.lines().count()
                )
                .into());
            }
            if let Scope::Package(i) = scope
                && let Some(dep) = self.packages[i]
                    .requires
                    .keys()
                    .find(|n| !imports.contains(n.as_str()))
            {
                return Err(format!(
                    "{}: declared dependency {dep} needs 'use {dep};'",
                    path.display()
                )
                .into());
            }
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or("invalid module path")?;
            self.line(id, 1, &format!("mod {name} {{\n"))?;
            for (number, line) in body {
                self.line(id, number, line)?;
            }
            self.line(id, source.lines().count() + 1, "}\n")?;
        }
        active.pop();
        Ok(())
    }

    fn import(
        &mut self,
        path: &Path,
        scope: Scope,
        name: &str,
        active: &mut Vec<usize>,
    ) -> Result<()> {
        let pin = if let Scope::Package(i) = scope {
            let pkg = &self.packages[i];
            Some(pkg.requires.get(name).ok_or_else(|| {
                format!("{}: undeclared dependency {name}. Add a 'requires {name} X.Y.Z' line to {}", pkg.name, manifest::MANIFEST)
            })?.clone())
        } else {
            let sibling = path.with_file_name(format!("{name}.mr"));
            if let Some(i) = self.packages.iter().position(|p| p.entry() == sibling) {
                return self.include(&sibling, Scope::Package(i), active);
            }
            if !manifest::has_package(&self.vendor, name)? {
                return self.include(&sibling, Scope::Named, active);
            }
            if manifest::exists(&sibling)? {
                return Err(format!(
                    "ambiguous import {name}: found both a sibling file and a vendor package"
                )
                .into());
            }
            None
        };
        let i = if let Some(i) = self.packages.iter().position(|p| p.name == name) {
            i
        } else {
            if let Some(version) = &pin
                && !manifest::has_package(&self.vendor, name)?
            {
                return Err(format!(
                    "missing dependency {name} {version} in {}",
                    self.vendor.display()
                )
                .into());
            }
            let dir = manifest::directory(&self.vendor)?.join(name);
            let package = Package::read(&dir)?;
            if package.name != name {
                return Err(format!(
                    "{}: expected package {name}, found {}",
                    dir.display(),
                    package.name
                )
                .into());
            }
            self.packages.push(package);
            self.packages.len() - 1
        };
        let package = &self.packages[i];
        if let Some(pin) = pin {
            package.check_pin(&pin)?;
        }
        self.include(&package.entry(), Scope::Package(i), active)
    }

    fn line(&mut self, id: usize, number: usize, line: &str) -> Result<()> {
        if !self.source.is_empty() && !self.source.ends_with('\n') {
            self.source.push('\n');
        }
        self.source.push_str(line);
        if self.source.len() > MAX_SOURCE {
            return Err(format!(
                "{}:{number}: expanded source exceeds {MAX_SOURCE} bytes",
                self.files[id].0.display()
            )
            .into());
        }
        self.lines.push((id, number));
        Ok(())
    }

    pub fn explain(&self, at: Position, message: &str) -> String {
        let index = usize::from(at.line.saturating_sub(1));
        let (file, number) = self
            .lines
            .get(index)
            .copied()
            .or_else(|| self.lines.last().map(|&(file, line)| (file, line + 1)))
            .unwrap_or((0, 1));
        let line = self.source.split('\n').nth(index).unwrap_or_default();
        diagnostic(&self.files[file].0, number, line, at.column, message)
    }
}

pub(crate) fn read_source(path: &Path, allow_symlink: bool) -> Result<String> {
    read_text(path, allow_symlink, MAX_SOURCE)
}

pub(crate) fn read_text(path: &Path, allow_symlink: bool, limit: usize) -> Result<String> {
    let metadata = if allow_symlink {
        path.metadata()
    } else {
        path.symlink_metadata()
    }
    .map_err(|e| format!("{}: {e}", path.display()))?;
    if !metadata.is_file() {
        return Err(format!(
            "{}: expected a regular file. Imported modules cannot be symlinks.",
            path.display()
        )
        .into());
    }
    let mut source = String::new();
    File::open(path)
        .and_then(|f| f.take(limit as u64 + 1).read_to_string(&mut source))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if source.len() > limit {
        return Err(format!("{}: source exceeds {limit} bytes", path.display()).into());
    }
    Ok(source)
}

pub(crate) fn valid_module_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        && name.len() <= 32
}

fn directive<'a>(
    line: &'a str,
    depth: &mut Vec<&'static str>,
    named: bool,
) -> std::result::Result<Option<(&'a str, &'a str)>, Error> {
    let mut lexer = Lexer::new(line);
    if let Some(offset) = line
        .bytes()
        .position(|b| b.is_ascii_control() && !matches!(b, b'\t' | b'\r' | b'\n'))
    {
        return Err(lexer.control_error(offset));
    }
    let mut token = lexer.next_token()?;
    if matches!(token.text, "mod" | "use") {
        let error = Error {
            at: token.pos,
            message: "put 'mod name;' or 'use name;' on its own line at the top level",
        };
        let name = lexer.next_token()?.text;
        if !depth.is_empty() || !valid_module_name(name) {
            return Err(error);
        }
        let next = lexer.next_token()?;
        if next.text == ";" && lexer.next_token()?.text.is_empty() {
            return Ok(Some((token.text, name)));
        }
        if token.text != "mod" || !matches!(next.text, "{" | "") {
            return Err(error);
        }
        token = next;
    }
    while !token.text.is_empty() {
        match token.text {
            "{" => depth.push("}"),
            "(" => depth.push(")"),
            "[" => depth.push("]"),
            "}" | ")" | "]" => {
                // A source file may never close the generated module wrapper.
                let expected = depth.pop();
                if named && expected != Some(token.text) {
                    return Err(Error {
                        at: token.pos,
                        message: "unmatched delimiter in namespace",
                    });
                }
            }
            _ => {}
        }
        token = lexer.next_token()?;
    }
    Ok(None)
}

pub fn diagnostic(path: &Path, number: usize, line: &str, column: u16, message: &str) -> String {
    let text: String = line
        .trim_end_matches(['\n', '\r'])
        .chars()
        .map(|c| {
            if c.is_control() && c != '\t' {
                '�'
            } else {
                c
            }
        })
        .collect();
    let indent: String = text
        .chars()
        .take(usize::from(column.saturating_sub(1)))
        .map(|c| if c == '\t' { '\t' } else { ' ' })
        .collect();
    let hint = match message {
        "unknown variable" => "\n  help: Check the name or declare it with let before use.",
        "expected an expression" => "\n  help: Supply a value such as 0, true or a variable name.",
        "expected ';' between statements" => {
            "\n  help: End the previous statement with a semicolon."
        }
        "division by zero" => "\n  help: Check that the divisor is nonzero first.",
        "pin is not an output" => "\n  help: Use Pin::out(n) or Pin::led() to drive an output.",
        _ => "",
    };
    format!(
        "{}:{number}:{column}: {message}\n  | {text}\n  | {indent}^{hint}",
        path.display()
    )
}
