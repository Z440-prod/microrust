use crate::Result;
use microrust::{Error, Lexer, MAX_SOURCE, Position};
use std::{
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

/// One source submission plus the original file and line for each expanded line.
#[derive(Default)]
pub struct Project {
    pub source: String,
    files: Vec<PathBuf>,
    lines: Vec<(usize, usize)>,
}

impl Project {
    pub fn load(path: &str) -> Result<Self> {
        let mut project = Self::default();
        project.include(Path::new(path), &mut Vec::new())?;
        Ok(project)
    }

    fn include(&mut self, path: &Path, active: &mut Vec<usize>) -> Result<()> {
        if let Some(id) = self.files.iter().position(|p| p == path) {
            if active.contains(&id) {
                return Err(format!("module cycle involving {}", path.display()).into());
            }
            return Ok(());
        }
        // Even a graph of empty modules must have a bound.
        if self.files.len() >= 64 {
            return Err("project exceeds 64 files".into());
        }
        let source = read_source(path, active.is_empty())?;
        let id = self.files.len();
        self.files.push(path.to_owned());
        active.push(id);
        let mut depth = 0;
        for (index, line) in source.split_inclusive('\n').enumerate() {
            let number = index + 1;
            let module = directive(line, &mut depth)
                .map_err(|e| diagnostic(path, number, line, e.at.column, e.message))?;
            if let Some(name) = module {
                self.include(&path.with_file_name(format!("{name}.mr")), active)
                    .map_err(|e| format!("{e}\n  imported from {}:{number}", path.display()))?;
                continue;
            }
            if !self.source.is_empty() && !self.source.ends_with('\n') {
                self.source.push('\n');
            }
            self.source.push_str(line);
            if self.source.len() > MAX_SOURCE {
                return Err(format!(
                    "{}:{number}: expanded source exceeds {MAX_SOURCE} bytes",
                    path.display()
                )
                .into());
            }
            self.lines.push((id, number));
        }
        active.pop();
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
        diagnostic(&self.files[file], number, line, at.column, message)
    }
}

pub(crate) fn read_source(path: &Path, allow_symlink: bool) -> Result<String> {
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
        .and_then(|f| f.take(MAX_SOURCE as u64 + 1).read_to_string(&mut source))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if source.len() > MAX_SOURCE {
        return Err(format!("{}: source exceeds {MAX_SOURCE} bytes", path.display()).into());
    }
    Ok(source)
}

pub(crate) fn valid_module_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        && name.len() <= 32
}

fn directive<'a>(line: &'a str, depth: &mut usize) -> std::result::Result<Option<&'a str>, Error> {
    let mut lexer = Lexer::new(line);
    if let Some(offset) = line
        .bytes()
        .position(|b| b.is_ascii_control() && !matches!(b, b'\t' | b'\r' | b'\n'))
    {
        return Err(lexer.control_error(offset));
    }
    let mut token = lexer.next_token()?;
    if token.text == "mod" {
        let error = Error {
            at: token.pos,
            message: "use 'mod name;' on its own line at the top level",
        };
        let name = lexer.next_token()?.text;
        if *depth != 0
            || !valid_module_name(name)
            || lexer.next_token()?.text != ";"
            || !lexer.next_token()?.text.is_empty()
        {
            return Err(error);
        }
        return Ok(Some(name));
    }
    while !token.text.is_empty() {
        match token.text {
            "{" | "(" | "[" => *depth += 1,
            "}" | ")" | "]" => *depth = depth.saturating_sub(1),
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
