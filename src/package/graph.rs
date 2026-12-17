use super::{Dependency, Manifest, PackageError, absolute};
use std::{
    collections::{BTreeMap, BTreeSet},
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};
#[derive(Clone, Debug)]
pub struct LoadOptions {
    pub stdlib: Option<PathBuf>,
    pub cache: PathBuf,
}
impl Default for LoadOptions {
    fn default() -> Self {
        let cache = std::env::var_os("CORBO_CACHE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("corboc-rs-cache"));
        let stdlib = std::env::var_os("CORBO_STDLIB_DIR")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::current_exe()
                    .ok()
                    .and_then(|p| std::fs::canonicalize(p).ok())
                    .and_then(|p| {
                        p.parent()?
                            .parent()
                            .map(|p| p.join("share/corbo/stdlib/src"))
                    })
                    .filter(|p| p.is_dir())
            });
        Self { stdlib, cache }
    }
}
#[derive(Clone, Debug)]
pub struct Package {
    pub root: PathBuf,
    pub source: PathBuf,
    pub manifest: Manifest,
    pub dependencies: BTreeSet<String>,
    pub mutable: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Graph {
    pub packages: BTreeMap<String, Package>,
    pub root_name: String,
}
impl Graph {
    pub fn load(
        root: &Path,
        options: &LoadOptions,
        observe: &mut dyn FnMut(&Path) -> Result<(), PackageError>,
    ) -> Result<Self, PackageError> {
        let mut graph = Self::default();
        let mut active = vec![];
        let name = graph.visit(root, None, None, options, observe, &mut active)?;
        graph.root_name = name;
        graph.add_std(options, observe)?;
        Ok(graph)
    }
    pub fn standalone(
        options: &LoadOptions,
        observe: &mut dyn FnMut(&Path) -> Result<(), PackageError>,
    ) -> Result<Self, PackageError> {
        let mut graph = Self::default();
        graph.add_std(options, observe)?;
        Ok(graph)
    }
    fn add_std(
        &mut self,
        options: &LoadOptions,
        observe: &mut dyn FnMut(&Path) -> Result<(), PackageError>,
    ) -> Result<(), PackageError> {
        if let Some(std) = &options.stdlib {
            observe(std)?;
            let source = absolute(std)?;
            if !source.is_dir() {
                return Err(PackageError::new(
                    &source,
                    "STD source directory does not exist",
                ));
            }
            self.packages.insert(
                "std".into(),
                Package {
                    root: source.clone(),
                    source,
                    manifest: Manifest {
                        name: "std".into(),
                        binary: None,
                        dependencies: BTreeMap::new(),
                    },
                    dependencies: BTreeSet::new(),
                    mutable: true,
                },
            );
        }
        Ok(())
    }
    fn visit(
        &mut self,
        root: &Path,
        expected: Option<&str>,
        boundary: Option<&Path>,
        options: &LoadOptions,
        observe: &mut dyn FnMut(&Path) -> Result<(), PackageError>,
        active: &mut Vec<PathBuf>,
    ) -> Result<String, PackageError> {
        if boundary.is_none() {
            observe(root)?;
        }
        let root = std::fs::canonicalize(root).map_err(|e| PackageError::io(root, e))?;
        if boundary.is_some_and(|b| !root.starts_with(b)) {
            return Err(PackageError::new(
                &root,
                "path dependency escapes its pinned Git checkout",
            ));
        }
        if active.contains(&root) {
            let mut cycle = active
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>();
            cycle.push(root.display().to_string());
            return Err(PackageError::new(
                &root,
                format!("dependency cycle: {}", cycle.join(" -> ")),
            ));
        }
        let manifest_path = root.join("package.toml");
        let metadata = std::fs::symlink_metadata(&manifest_path)
            .map_err(|e| PackageError::io(&manifest_path, e))?;
        if !metadata.is_file() {
            return Err(PackageError::new(
                &manifest_path,
                "package.toml must be a regular file; symlink manifests are not followed",
            ));
        }
        let manifest = Manifest::read(&manifest_path)?;
        if expected.is_some_and(|name| name != manifest.name) {
            return Err(PackageError::new(
                root.join("package.toml"),
                format!(
                    "dependency name must match package name {:?}",
                    expected.unwrap()
                ),
            ));
        }
        if let Some(old) = self.packages.get(&manifest.name) {
            if old.root == root {
                return Ok(manifest.name);
            }
            return Err(PackageError::new(
                &root,
                format!(
                    "package {:?} has conflicting source identities",
                    manifest.name
                ),
            ));
        }
        if self.packages.len() >= 64 {
            return Err(PackageError::new(
                &root,
                "maximum package count (64) exceeded",
            ));
        }
        active.push(root.clone());
        let source = std::fs::canonicalize(root.join("src"))
            .map_err(|e| PackageError::io(&root.join("src"), e))?;
        if boundary.is_some_and(|b| !source.starts_with(b)) {
            return Err(PackageError::new(
                &source,
                "source tree escapes its pinned Git checkout",
            ));
        }
        if boundary.is_none() && source != root.join("src") {
            observe(&source)?;
        }
        let name = manifest.name.clone();
        self.packages.insert(
            name.clone(),
            Package {
                root: root.clone(),
                source,
                dependencies: manifest.dependencies.keys().cloned().collect(),
                manifest: manifest.clone(),
                mutable: boundary.is_none(),
            },
        );
        for (alias, dep) in &manifest.dependencies {
            match dep {
                Dependency::Path(path) => {
                    self.visit(
                        &root.join(path),
                        Some(alias),
                        boundary,
                        options,
                        observe,
                        active,
                    )?;
                }
                Dependency::Git { url, rev } => {
                    let url = if !url.contains(':') && !url.starts_with("git@") {
                        absolute(&root.join(url))?.to_string_lossy().to_string()
                    } else {
                        url.clone()
                    };
                    let checkout = checkout(&url, rev, &options.cache)?;
                    self.visit(
                        &checkout,
                        Some(alias),
                        Some(&checkout),
                        options,
                        observe,
                        active,
                    )?;
                }
            }
        }
        active.pop();
        Ok(name)
    }
}
fn git(path: &Path, args: &[&str]) -> Result<String, PackageError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| PackageError::io(path, e))?;
    if !output.status.success() {
        return Err(PackageError::new(
            path,
            format!("git: {}", String::from_utf8_lossy(&output.stderr).trim()),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}
fn validate(path: &Path, url: &str, rev: &str) -> Result<(), PackageError> {
    if git(path, &["remote", "get-url", "origin"])? != url
        || git(path, &["rev-parse", "--verify", "HEAD^{commit}"])? != rev
    {
        return Err(PackageError::new(
            path,
            "Git cache identity does not match the pinned source",
        ));
    }
    if !git(
        path,
        &[
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--ignored=matching",
        ],
    )?
    .is_empty()
    {
        return Err(PackageError::new(
            path,
            "pinned Git cache has local modifications",
        ));
    }
    Ok(())
}
fn checkout(url: &str, rev: &str, cache: &Path) -> Result<PathBuf, PackageError> {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut hash);
    let path = cache.join(format!("{:016x}-{rev}", hash.finish()));
    if path.exists() {
        validate(&path, url, rev)?;
        return std::fs::canonicalize(&path).map_err(|e| PackageError::io(&path, e));
    }
    std::fs::create_dir_all(cache).map_err(|e| PackageError::io(cache, e))?;
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let temp = cache.join(format!(
        ".fetch-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&temp).map_err(|e| PackageError::io(&temp, e))?;
    let result = (|| {
        if rev.len() == 64 {
            git(&temp, &["init", "--quiet", "--object-format=sha256"])?;
        } else {
            git(&temp, &["init", "--quiet"])?;
        }
        git(&temp, &["remote", "add", "origin", url])?;
        git(
            &temp,
            &["fetch", "--quiet", "--depth=1", "--no-tags", "origin", rev],
        )?;
        if git(&temp, &["rev-parse", "--verify", "FETCH_HEAD^{commit}"])? != rev {
            return Err(PackageError::new(
                &temp,
                "fetched commit does not match full pin",
            ));
        }
        git(
            &temp,
            &[
                "-c",
                "advice.detachedHead=false",
                "checkout",
                "--quiet",
                "--detach",
                rev,
            ],
        )?;
        validate(&temp, url, rev)?;
        if path.exists() {
            validate(&path, url, rev)?;
        } else {
            std::fs::rename(&temp, &path).map_err(|e| PackageError::io(&path, e))?;
        }
        Ok(())
    })();
    if temp.exists() {
        let _ = std::fs::remove_dir_all(&temp);
    }
    result?;
    std::fs::canonicalize(&path).map_err(|e| PackageError::io(&path, e))
}
