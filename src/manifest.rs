//! Offline source packages. All paths inside a package are derived from validated names.
use crate::{Result, project};
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
};

pub const MANIFEST: &str = "microrust.pkg";

pub struct Package {
    pub dir: PathBuf,
    pub name: String,
    pub version: String,
    pub requires: BTreeMap<String, String>,
    pub manifest: String,
    pub source: String,
}

pub fn exists(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("{}: {e}", path.display()).into()),
    }
}

pub fn directory(path: &Path) -> Result<&Path> {
    // Drop trailing separators before checking the link itself.
    let path = path.components().as_path();
    if !path
        .symlink_metadata()
        .map_err(|e| format!("{}: {e}", path.display()))?
        .is_dir()
    {
        return Err(format!(
            "{}: expected a directory, symlinks are not allowed",
            path.display()
        )
        .into());
    }
    Ok(path)
}

pub fn has_package(vendor: &Path, name: &str) -> Result<bool> {
    Ok(exists(vendor)? && exists(&directory(vendor)?.join(name))?)
}

fn version(text: &str) -> bool {
    let mut parts = text.split('.');
    (0..3).all(|_| {
        parts.next().is_some_and(|s| {
            (s == "0" || !s.starts_with('0'))
                && s.bytes().all(|c| c.is_ascii_digit())
                && s.parse::<u32>().is_ok()
        })
    }) && parts.next().is_none()
}

impl Package {
    pub fn read(dir: &Path) -> Result<Self> {
        let dir = directory(dir)?.canonicalize()?;
        let path = dir.join(MANIFEST);
        let manifest = project::read_source(&path, false)?;
        let mut header = None;
        let mut requires = BTreeMap::new();
        for (i, line) in manifest.lines().enumerate() {
            let line = line.split('#').next().unwrap().trim();
            if line.is_empty() {
                continue;
            }
            let mut fields = line.split_ascii_whitespace();
            let command = fields.next().unwrap();
            let name = fields.next().unwrap_or_default();
            let pin = fields.next().unwrap_or_default();
            let error = |message: &str| format!("{}:{}: {message}", path.display(), i + 1);
            if fields.next().is_some() || !project::valid_module_name(name) || !version(pin) {
                return Err(error(
                    "expected a name and a numeric version, e.g. package sensor 1.0.0",
                )
                .into());
            }
            match (command, header) {
                ("package", None) if name != "test" => header = Some((name, pin)),
                ("requires", Some((owner, _))) if owner != name => {
                    if requires.insert(name.to_owned(), pin.to_owned()).is_some() {
                        return Err(error("duplicate dependency").into());
                    }
                }
                _ => return Err(error(
                    "start with one package (except test), then list other packages with requires",
                )
                .into()),
            }
        }
        let (name, pin) =
            header.ok_or_else(|| format!("{}: missing package declaration", path.display()))?;
        let source = project::read_source(&dir.join(format!("{name}.mr")), false)?;
        Ok(Self {
            dir,
            name: name.to_owned(),
            version: pin.to_owned(),
            requires,
            manifest,
            source,
        })
    }

    pub fn entry(&self) -> PathBuf {
        self.dir.join(format!("{}.mr", self.name))
    }

    pub fn check_pin(&self, pin: &str) -> Result<()> {
        if self.version != pin {
            return Err(format!("requires {} {pin}, found {}", self.name, self.version).into());
        }
        Ok(())
    }

    pub fn vendor(&self) -> PathBuf {
        if self
            .dir
            .file_name()
            .is_some_and(|s| s == self.name.as_str())
            && let Some(parent) = self.dir.parent()
            && parent.file_name().is_some_and(|s| s == "vendor")
        {
            return parent.to_owned();
        }
        self.dir.join("vendor")
    }
}
