//! Semantic-preserving toolchain configuration; no host-ISA inference for deployment targets.
use crate::program::{Architecture as A, OperatingSystem as O, Target};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BuildProfile {
    Debug,
    #[default]
    Release,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toolchain {
    Gcc,
    Clang,
}
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct OptimizationOptions {
    pub profile: BuildProfile,
    pub cpu: Option<String>,
    pub tune: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flags {
    pub generated: Vec<String>,
    pub runtime: Vec<String>,
    pub link: Vec<String>,
}
impl OptimizationOptions {
    pub fn flags(
        &self,
        toolchain: Toolchain,
        target: Target,
        host: Target,
    ) -> Result<Flags, String> {
        let valid = |s: &str| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.+-".contains(&b))
        };
        if self.cpu.as_ref().is_some_and(|s| !valid(s))
            || self.tune.as_ref().is_some_and(|s| !valid(s))
        {
            return Err("invalid CPU/tuning name".into());
        }
        if target != host
            && (self.cpu.as_deref() == Some("native") || self.tune.as_deref() == Some("native"))
        {
            return Err("native CPU/tuning is only valid for a local native target".into());
        }
        let mut common = vec![
            "-std=c++17".into(),
            "-pthread".into(),
            "-ffp-contract=off".into(),
        ];
        match self.profile {
            BuildProfile::Debug => common.extend(["-O0".into(), "-g".into()]),
            BuildProfile::Release => common.extend(["-O3".into(), "-flto".into()]),
        };
        let cpu = self.cpu.as_deref().unwrap_or("baseline");
        match (target.arch, cpu) {
            (A::X86_64, "baseline") => common.push("-march=x86-64".into()),
            (A::X86_64, cpu) => common.push(format!("-march={cpu}")),
            (A::Aarch64, "baseline") => common.push("-march=armv8-a".into()),
            (A::Aarch64, cpu) => common.push(format!("-mcpu={cpu}")),
        }
        let tune = self.tune.as_deref().or(match cpu {
            "baseline" => Some("generic"),
            "native" => Some("native"),
            _ => None,
        });
        if let Some(tune) = tune {
            common.push(format!("-mtune={tune}"));
        }
        if target != host && toolchain == Toolchain::Clang {
            common.push(format!("--target={}", triple(target)));
        }
        let mut generated = common.clone();
        generated.push("-fno-exceptions".into());
        // Runtime containers/thread launch and foreign callbacks retain internal
        // handlers. Their C ABI is noexcept and catches failures before returning.
        let mut runtime = common.clone();
        runtime.push("-fexceptions".into());
        Ok(Flags {
            generated,
            runtime,
            link: common,
        })
    }
}
pub fn parse_target(name: &str) -> Result<Target, String> {
    let (os, arch) = match name {
        "linux-x86_64" => (O::Linux, A::X86_64),
        "linux-aarch64" => (O::Linux, A::Aarch64),
        "macos-x86_64" => (O::Macos, A::X86_64),
        "macos-aarch64" => (O::Macos, A::Aarch64),
        "windows-x86_64" => (O::Windows, A::X86_64),
        "windows-aarch64" => (O::Windows, A::Aarch64),
        _ => {
            return Err(
                "target must be linux, macos or windows followed by -x86_64 or -aarch64".into(),
            );
        }
    };
    Ok(Target { os, arch })
}
fn triple(t: Target) -> &'static str {
    match (t.os, t.arch) {
        (O::Linux, A::X86_64) => "x86_64-unknown-linux-gnu",
        (O::Linux, A::Aarch64) => "aarch64-unknown-linux-gnu",
        (O::Macos, A::X86_64) => "x86_64-apple-darwin",
        (O::Macos, A::Aarch64) => "arm64-apple-darwin",
        (O::Windows, A::X86_64) => "x86_64-w64-windows-gnu",
        (O::Windows, A::Aarch64) => "aarch64-w64-windows-gnu",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn linux(arch: A) -> Target {
        Target { os: O::Linux, arch }
    }
    #[test]
    fn optimized_flags_preserve_fp_and_keep_runtime_exception_handlers() {
        let t = linux(A::X86_64);
        let f = OptimizationOptions::default()
            .flags(Toolchain::Gcc, t, t)
            .unwrap();
        for flag in [
            "-O3",
            "-flto",
            "-march=x86-64",
            "-mtune=generic",
            "-ffp-contract=off",
        ] {
            assert!(f.generated.iter().any(|s| s == flag));
        }
        assert!(f.generated.contains(&"-fno-exceptions".into()));
        assert!(f.runtime.contains(&"-fexceptions".into()));
        assert!(!f.runtime.contains(&"-fno-exceptions".into()));
        assert!(f.link.contains(&"-flto".into()));
        assert!(
            !f.generated
                .iter()
                .any(|s| matches!(s.as_str(), "-Ofast" | "-ffast-math"))
        );
    }
    #[test]
    fn debug_cross_targets_and_cpu_selection_do_not_infer_host_isa() {
        let host = linux(A::X86_64);
        let target = linux(A::Aarch64);
        let config = OptimizationOptions {
            profile: BuildProfile::Debug,
            ..Default::default()
        };
        let f = config.flags(Toolchain::Clang, target, host).unwrap();
        assert!(f.generated.contains(&"-O0".into()));
        assert!(!f.generated.contains(&"-flto".into()));
        assert!(f.generated.contains(&"-march=armv8-a".into()));
        assert!(
            f.generated
                .iter()
                .any(|s| s == "--target=aarch64-unknown-linux-gnu")
        );
        let mut config = OptimizationOptions::default();
        config.cpu = Some("native".into());
        assert!(config.flags(Toolchain::Gcc, target, host).is_err());
        assert!(
            config
                .flags(Toolchain::Gcc, host, host)
                .unwrap()
                .generated
                .contains(&"-march=native".into())
        );
        config.cpu = Some("cortex-a55".into());
        config.tune = Some("cortex-a55".into());
        let f = config.flags(Toolchain::Gcc, target, host).unwrap();
        assert!(f.generated.contains(&"-mcpu=cortex-a55".into()));
        assert!(f.generated.contains(&"-mtune=cortex-a55".into()));
        config.cpu = Some("native -ffast-math".into());
        assert!(config.flags(Toolchain::Gcc, host, host).is_err());
    }
}
