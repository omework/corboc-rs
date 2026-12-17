//! Filesystem package resources. Loading never performs semantic analysis.
mod graph;
mod manifest;
mod sources;
pub use graph::{Graph, LoadOptions, Package};
pub use manifest::{Dependency, Manifest, binary_name, identifier};
pub use sources::{LoadedProgram, SourceFile, SourceMap, load_sources};
use std::{
    fmt,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageError {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
    pub message: String,
}
impl PackageError {
    pub(crate) fn new(path: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            line: 1,
            column: 1,
            message: message.into(),
        }
    }
    pub(crate) fn io(path: &Path, error: std::io::Error) -> Self {
        Self::new(path, error.to_string())
    }
}
impl fmt::Display for PackageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}:{}: package: {}",
            self.path.display(),
            self.line,
            self.column,
            self.message
        )
    }
}
impl std::error::Error for PackageError {}

pub fn is_source(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "crb" || e == "corbo")
}
/// Canonicalize explicit existing inputs; retain missing leaf identities for watch recovery.
pub fn absolute(path: &Path) -> Result<PathBuf, PackageError> {
    if path.exists() {
        return std::fs::canonicalize(path).map_err(|e| PackageError::io(path, e));
    }
    let joined = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()
            .map_err(|e| PackageError::io(path, e))?
            .join(path)
    };
    if let Some(parent) = joined.parent() {
        if parent.exists() {
            return Ok(std::fs::canonicalize(parent)
                .map_err(|e| PackageError::io(parent, e))?
                .join(joined.file_name().unwrap()));
        }
    }
    Ok(joined)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub root: Option<PathBuf>,
    pub file: Option<PathBuf>,
    pub input: PathBuf,
}
impl Target {
    pub fn resolve(input: &Path) -> Result<Self, PackageError> {
        let input = absolute(input)?;
        if input.is_dir() || !is_source(&input) {
            return Ok(Self {
                root: Some(input.clone()),
                file: None,
                input,
            });
        }
        let mut root = None;
        for parent in input.parent().unwrap().ancestors() {
            if parent.join("package.toml").exists() {
                if input.starts_with(parent.join("src")) {
                    root = Some(parent.to_owned());
                }
                break;
            }
        }
        Ok(Self {
            root,
            file: Some(input.clone()),
            input,
        })
    }
}
/// Exclusive scaffold creation, with no Git initialization or existing-file writes.
pub fn create(parent: &Path, name: &str) -> Result<PathBuf, PackageError> {
    if !identifier(name) || matches!(name, "std" | "runtime") {
        return Err(PackageError::new(
            parent,
            "package name must be an ASCII identifier (1..255 bytes), excluding std/runtime",
        ));
    }
    let path = parent.join(name);
    std::fs::create_dir(&path).map_err(|e| PackageError::io(&path, e))?;
    let write = |p: &Path, data: &str| std::fs::write(p, data).map_err(|e| PackageError::io(p, e));
    std::fs::create_dir(path.join("src")).map_err(|e| PackageError::io(&path, e))?;
    write(
        &path.join("package.toml"),
        &format!("[package]\nname = \"{name}\"\n"),
    )?;
    write(&path.join("src/main.crb"), "fn main() {}\n")?;
    write(&path.join(".gitignore"), "/build/\n/target/\n")?;
    write(
        &path.join("README.md"),
        &format!(
            "# {name}\n\n```sh\ncorboc-rs check\ncorboc-rs check --watch\ncorboc-rs build\n./build/{name}\n```\n"
        ),
    )?;
    Ok(path)
}

#[cfg(test)]
mod tests;
