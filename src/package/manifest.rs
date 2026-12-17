//! Deliberately bounded package.toml dialect, matching the reference manifest.
use super::PackageError;
use std::{collections::BTreeMap, path::Path};
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dependency {
    Path(String),
    Git { url: String, rev: String },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub name: String,
    pub binary: Option<String>,
    pub dependencies: BTreeMap<String, Dependency>,
}
pub fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 255
        && s.bytes()
            .enumerate()
            .all(|(i, b)| b.is_ascii_alphabetic() || b == b'_' || (i > 0 && b.is_ascii_digit()))
}
pub fn binary_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 255
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
        && s.bytes().any(|b| b.is_ascii_alphanumeric() || b == b'_')
}
fn pairs(text: &str) -> Result<BTreeMap<String, String>, String> {
    let mut at = 0;
    let b = text.as_bytes();
    let mut result = BTreeMap::new();
    let ws = |at: &mut usize| {
        while *at < b.len() && b[*at].is_ascii_whitespace() {
            *at += 1
        }
    };
    loop {
        ws(&mut at);
        if at == b.len() {
            break;
        }
        let start = at;
        while at < b.len() && (b[at].is_ascii_alphanumeric() || b[at] == b'_') {
            at += 1;
        }
        let key = &text[start..at];
        if !identifier(key) {
            return Err("expected a manifest key".into());
        }
        ws(&mut at);
        if b.get(at) != Some(&b'=') {
            return Err("expected '='".into());
        }
        at += 1;
        ws(&mut at);
        let quote = *b.get(at).ok_or("expected quoted value")?;
        if quote != b'\'' && quote != b'"' {
            return Err("expected quoted value".into());
        }
        at += 1;
        let start = at;
        while at < b.len() && b[at] != quote {
            if b[at] < 32 || (quote == b'"' && b[at] == b'\\') {
                return Err(
                    "control characters and escaped strings are unsupported in manifests".into(),
                );
            }
            at += 1;
        }
        if at == b.len() || at == start {
            return Err("expected a nonempty terminated string".into());
        }
        let value = text[start..at].to_string();
        at += 1;
        ws(&mut at);
        if result.insert(key.to_string(), value).is_some() {
            return Err(format!("duplicate key {key}"));
        }
        if at == b.len() {
            break;
        }
        if b[at] != b',' {
            return Err("expected ',' between properties".into());
        }
        at += 1;
        ws(&mut at);
        if at == b.len() {
            return Err("trailing comma is unsupported".into());
        }
    }
    Ok(result)
}
fn uncomment(text: &str) -> &str {
    let mut quote = None;
    for (i, c) in text.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            None if c == '\'' || c == '"' => quote = Some(c),
            None if c == '#' => return &text[..i],
            _ => {}
        }
    }
    text
}
impl Manifest {
    pub fn read(path: &Path) -> Result<Self, PackageError> {
        let text = std::fs::read_to_string(path).map_err(|e| PackageError::io(path, e))?;
        Self::parse(path, &text)
    }
    pub fn parse(path: &Path, text: &str) -> Result<Self, PackageError> {
        let mut result = Self {
            name: String::new(),
            binary: None,
            dependencies: BTreeMap::new(),
        };
        let mut section = "";
        let mut seen = std::collections::BTreeSet::new();
        for (number, line) in text.lines().enumerate() {
            let error = |s: String| PackageError {
                path: path.to_owned(),
                line: number + 1,
                column: 1,
                message: s,
            };
            let line = uncomment(line).trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') {
                if !matches!(line, "[package]" | "[dependencies]" | "[bin]") || !seen.insert(line) {
                    return Err(error(format!("unknown or duplicate section {line}")));
                }
                section = line;
                continue;
            }
            if section == "[dependencies]" {
                let (name, table) = line.split_once('=').ok_or_else(|| {
                    error(
                        "expected dependency = { path = '...' } or { git = '...', rev = '...' }"
                            .into(),
                    )
                })?;
                let name = name.trim();
                if !identifier(name) || matches!(name, "std" | "runtime") {
                    return Err(error("invalid/reserved dependency name".into()));
                }
                let table = table.trim();
                let table = table
                    .strip_prefix('{')
                    .and_then(|s| s.strip_suffix('}'))
                    .ok_or_else(|| error("expected inline dependency table".into()))?;
                let p = pairs(table).map_err(error)?;
                let dependency = if p.len() == 1 && p.contains_key("path") {
                    Dependency::Path(p["path"].clone())
                } else if p.len() == 2 && p.contains_key("git") && p.contains_key("rev") {
                    let rev = &p["rev"];
                    if !matches!(rev.len(), 40 | 64) || !rev.bytes().all(|b| b.is_ascii_hexdigit())
                    {
                        return Err(error(
                            "Git rev must be a full 40- or 64-digit commit hash".into(),
                        ));
                    }
                    Dependency::Git {
                        url: p["git"].clone(),
                        rev: rev.to_ascii_lowercase(),
                    }
                } else {
                    return Err(error(
                        "dependency must contain path only, or git and rev".into(),
                    ));
                };
                if result
                    .dependencies
                    .insert(name.into(), dependency)
                    .is_some()
                {
                    return Err(error(format!("duplicate dependency {name}")));
                }
            } else {
                let p = pairs(line).map_err(error)?;
                if p.len() != 1 || !p.contains_key("name") {
                    return Err(error(
                        "only name is supported in [package] and [bin]".into(),
                    ));
                }
                let name = &p["name"];
                match section {
                    "[package]"
                        if result.name.is_empty()
                            && identifier(name)
                            && !matches!(name.as_str(), "std" | "runtime") =>
                    {
                        result.name = name.clone()
                    }
                    "[bin]" if result.binary.is_none() && binary_name(name) => {
                        result.binary = Some(name.clone())
                    }
                    _ => return Err(error("invalid, duplicate or misplaced name".into())),
                }
            }
        }
        if result.name.is_empty() {
            return Err(PackageError::new(path, "[package].name is required"));
        }
        if result.dependencies.contains_key(&result.name) {
            return Err(PackageError::new(
                path,
                "a package cannot depend on its own name",
            ));
        }
        Ok(result)
    }
}
