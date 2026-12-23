//! Native artifact construction and atomic publication, using packaged runtime sources.
use crate::package::PackageError;
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};
struct Workspace(PathBuf);
impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn workspace(parent: &Path) -> Result<Workspace, PackageError> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    loop {
        let path = parent.join(format!(
            ".corboc-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(Workspace(path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(PackageError::io(&path, e)),
        }
    }
}
fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}
pub(super) fn write_cpp(path: &Path, cpp: &str) -> Result<(), PackageError> {
    let work = workspace(parent(path))?;
    let file = work.0.join("source.cpp");
    std::fs::write(&file, cpp).map_err(|e| PackageError::io(&file, e))?;
    std::fs::rename(file, path).map_err(|e| PackageError::io(path, e))
}
pub(super) fn build(
    path: &Path,
    cpp: &str,
    cxx: Option<&std::ffi::OsStr>,
    optimization: &super::profile::OptimizationOptions,
    target: crate::program::Target,
) -> Result<(), PackageError> {
    let setup_timing = crate::timing::Span::new("native.setup");
    let work = workspace(parent(path))?;
    let src = work.0.join("src");
    let include = work.0.join("include/corbo");
    std::fs::create_dir_all(&include)
        .and_then(|_| std::fs::create_dir(&src))
        .map_err(|e| PackageError::io(&work.0, e))?;
    let files = [
        (
            include.join("runtime.h"),
            include_str!("../../stdlib/native/runtime/include/corbo/runtime.h"),
        ),
        (
            src.join("internal.hpp"),
            include_str!("../../stdlib/native/runtime/src/internal.hpp"),
        ),
        (
            src.join("platform.cpp"),
            include_str!("../../stdlib/native/runtime/src/platform.cpp"),
        ),
        (
            src.join("memory.cpp"),
            include_str!("../../stdlib/native/runtime/src/memory.cpp"),
        ),
        (
            src.join("async.cpp"),
            include_str!("../../stdlib/native/runtime/src/async.cpp"),
        ),
        (work.0.join("program.cpp"), cpp),
    ];
    for (file, text) in files {
        std::fs::write(&file, text).map_err(|e| PackageError::io(&file, e))?;
    }
    let executable = work
        .0
        .join(format!("program{}", std::env::consts::EXE_SUFFIX));
    let compiler = cxx
        .map(|s| s.to_owned())
        .or_else(|| std::env::var_os("CXX"))
        .unwrap_or("c++".into());
    let host = super::native_target()?;
    if target != host && cxx.is_none() && std::env::var_os("CXX").is_none() {
        return Err(PackageError::new(
            path,
            "cross builds require an explicit cross C++ toolchain via --cxx or CXX",
        ));
    }
    let version = Command::new(&compiler)
        .arg("--version")
        .output()
        .map_err(|e| PackageError::new(path, format!("C++ compiler {:?}: {e}", compiler)))?;
    let version = format!(
        "{}{}",
        String::from_utf8_lossy(&version.stdout),
        String::from_utf8_lossy(&version.stderr)
    )
    .to_ascii_lowercase();
    let family = if version.contains("clang") {
        super::profile::Toolchain::Clang
    } else if version.contains("gcc")
        || version.contains("g++")
        || version.contains("free software foundation")
    {
        super::profile::Toolchain::Gcc
    } else {
        return Err(PackageError::new(
            path,
            "selected C++ toolchain must support the GCC/Clang backend profile",
        ));
    };
    let flags = optimization
        .flags(family, target, host)
        .map_err(|e| PackageError::new(path, e))?;
    drop(setup_timing);
    let compile = |sdk: Option<&Path>| -> Result<std::process::Output, PackageError> {
        let mut objects = vec![];
        for (index, source) in [
            work.0.join("program.cpp"),
            src.join("platform.cpp"),
            src.join("memory.cpp"),
            src.join("async.cpp"),
        ]
        .iter()
        .enumerate()
        {
            let object = work.0.join(format!("unit{index}.o"));
            let mut command = Command::new(&compiler);
            command
                .args(if index == 0 {
                    &flags.generated
                } else {
                    &flags.runtime
                })
                .arg("-I")
                .arg(work.0.join("include"));
            command.arg("-c").arg(source).arg("-o").arg(&object);
            if let Some(sdk) = sdk {
                command.arg("-isysroot").arg(sdk);
            }
            let stage = [
                "native.program",
                "native.runtime.platform",
                "native.runtime.memory",
                "native.runtime.async",
            ][index];
            let output = crate::timing::measure(stage, || command.output()).map_err(|e| {
                PackageError::new(path, format!("C++ compiler {:?}: {e}", compiler))
            })?;
            if !output.status.success() {
                return Ok(output);
            }
            objects.push(object);
        }
        let mut command = Command::new(&compiler);
        command
            .args(&flags.link)
            .args(&objects)
            .arg("-o")
            .arg(&executable);
        if let Some(sdk) = sdk {
            command.arg("-isysroot").arg(sdk);
        }
        crate::timing::measure("native.link", || command.output())
            .map_err(|e| PackageError::new(path, format!("C++ linker {:?}: {e}", compiler)))
    };
    let output = compile(None)?;
    #[cfg(target_os = "macos")]
    let mut output = output;
    // Same narrow installed-SDK fallback as the native test harness. Explicit
    // SDKROOT wins; source/compiler errors do not select a different SDK.
    #[cfg(target_os = "macos")]
    if !output.status.success()
        && std::env::var_os("SDKROOT").is_none()
        && String::from_utf8_lossy(&output.stderr).contains("unknown architecture")
        && String::from_utf8_lossy(&output.stderr).contains("tapi")
    {
        if let Ok(sdk) = Command::new("xcrun").arg("--show-sdk-path").output() {
            let sdk = PathBuf::from(String::from_utf8_lossy(&sdk.stdout).trim());
            if let Some(parent) = sdk.parent() {
                if let Ok(entries) = std::fs::read_dir(parent) {
                    let mut candidates = entries
                        .filter_map(|e| e.ok().map(|e| e.path()))
                        .filter(|p| {
                            p != &sdk
                                && p.file_name()
                                    .unwrap()
                                    .to_string_lossy()
                                    .starts_with("MacOSX")
                                && p.extension().is_some_and(|s| s == "sdk")
                        })
                        .collect::<Vec<_>>();
                    candidates.sort();
                    candidates.reverse();
                    for sdk in candidates {
                        output = compile(Some(&sdk))?;
                        if output.status.success() {
                            break;
                        }
                    }
                }
            }
        }
    }
    if !output.status.success() {
        return Err(PackageError::new(
            path,
            format!(
                "native C++ compilation failed ({}):\n{}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            ),
        ));
    }
    std::fs::rename(executable, path).map_err(|e| PackageError::io(path, e))
}
