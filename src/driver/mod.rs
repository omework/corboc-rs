//! Explicit filesystem/CLI orchestration; semantic stages never load predecessors.
mod cli;
pub(crate) mod dump;
mod native;
pub mod profile;
pub mod watch;
use crate::{
    ast::{NodeId, Span},
    package::{self, Graph, LoadOptions, LoadedProgram, PackageError, SourceMap},
    program::{Architecture, OperatingSystem, Target},
};
pub use cli::run;
use std::{
    fmt,
    path::{Path, PathBuf},
};
#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub path: PathBuf,
    pub span: Span,
    pub stage: String,
    pub message: String,
    pub source: Option<std::sync::Arc<str>>,
}
impl Diagnostic {
    fn at(
        sources: &SourceMap,
        node: NodeId,
        span: Span,
        stage: &str,
        message: String,
        fallback: &Path,
    ) -> Self {
        let source = sources.source(node);
        Self {
            path: source
                .map(|s| s.path.clone())
                .unwrap_or_else(|| fallback.to_owned()),
            span,
            stage: stage.into(),
            message,
            source: source.map(|s| s.text.clone()),
        }
    }
}
impl From<PackageError> for Diagnostic {
    fn from(e: PackageError) -> Self {
        Self {
            path: e.path,
            span: Span {
                line: e.line,
                column: e.column,
                ..Default::default()
            },
            stage: "package/source".into(),
            message: e.message,
            source: None,
        }
    }
}
impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "{}:{}:{}: {}: {}",
            self.path.display(),
            self.span.line.max(1),
            self.span.column.max(1),
            self.stage,
            self.message
        )?;
        if let Some(line) = self
            .source
            .as_ref()
            .and_then(|s| s.lines().nth(self.span.line.saturating_sub(1)))
        {
            writeln!(f, " {:>5} | {line}", self.span.line)?;
            writeln!(
                f,
                "       | {}^",
                " ".repeat(self.span.column.saturating_sub(1).min(line.chars().count()))
            )?;
        }
        Ok(())
    }
}
pub fn native_target() -> Result<Target, PackageError> {
    let os = if cfg!(target_os = "macos") {
        OperatingSystem::Macos
    } else if cfg!(target_os = "linux") {
        OperatingSystem::Linux
    } else if cfg!(target_os = "windows") {
        OperatingSystem::Windows
    } else {
        return Err(PackageError::new("<target>", "unsupported host OS"));
    };
    let arch = if cfg!(target_arch = "aarch64") {
        Architecture::Aarch64
    } else if cfg!(target_arch = "x86_64") {
        Architecture::X86_64
    } else {
        return Err(PackageError::new(
            "<target>",
            "unsupported host architecture",
        ));
    };
    Ok(Target { os, arch })
}
#[derive(Debug)]
pub struct Checked {
    pub loaded: LoadedProgram,
    pub graph: Graph,
    pub target: package::Target,
}
/// Run a fresh compilation context through constant evaluation. No main or native
/// compiler is needed. Tracker remains useful after failures to support recovery.
pub fn check(
    input: &Path,
    options: &LoadOptions,
    tracker: &mut watch::Tracker,
) -> Result<Checked, Vec<Diagnostic>> {
    let target = package::Target::resolve(input).map_err(|e| vec![e.into()])?;
    check_target(&target, options, tracker)
}
pub fn check_target(
    target: &package::Target,
    options: &LoadOptions,
    tracker: &mut watch::Tracker,
) -> Result<Checked, Vec<Diagnostic>> {
    check_target_for(
        target,
        options,
        tracker,
        native_target().map_err(|e| vec![e.into()])?,
    )
}
/// Shared compilation pipeline entry for a resolved input and compilation target.
/// Called by CLI `once()` and the library check wrappers above. Runs package/source
/// loading (CST, AST and Program), symbols, types, ownership, memory planning and
/// constant evaluation in order. `emit()` continues with backend IR and C++;
/// `driver::native::build()` performs native compilation and linking for CLI builds.
pub fn check_target_for(
    target: &package::Target,
    options: &LoadOptions,
    tracker: &mut watch::Tracker,
    compilation: Target,
) -> Result<Checked, Vec<Diagnostic>> {
    fn prepare(
        target: &package::Target,
        options: &LoadOptions,
        tracker: &mut watch::Tracker,
        compilation: Target,
    ) -> Result<(package::Target, Graph, LoadedProgram), PackageError> {
        let target = target.clone();
        if let Some(file) = &target.file {
            tracker.file(file)?;
        }
        let graph = crate::timing::measure("package_graph", || {
            if let Some(root) = &target.root {
                Graph::load(root, options, &mut |path| tracker.root(path))
            } else {
                Graph::standalone(options, &mut |path| tracker.root(path))
            }
        })?;
        for package in graph.packages.values().filter(|p| !p.mutable) {
            tracker.exclude(&package.root);
        }
        let loaded = crate::timing::measure("source_loading", || {
            package::load_sources(&target, &graph, compilation)
        })?;
        Ok((target, graph, loaded))
    }
    let (target, graph, mut loaded) =
        prepare(target, options, tracker, compilation).map_err(|e| vec![e.into()])?;
    let persist = |result: std::io::Result<()>| {
        result.map_err(|e| {
            vec![Diagnostic::from(PackageError::new(
                &target.input,
                format!("stage output: {e}"),
            ))]
        })
    };
    persist(dump::write("program", Some(&target.input), &loaded))?;
    let sources = &loaded.sources;
    let program = &mut loaded.program;
    let fallback = &target.input;

    crate::timing::measure("symbols", || {
        crate::resolver::Resolver::new().resolve(program)
    })
    .map_err(|errors| {
        errors
            .into_iter()
            .map(|e| {
                Diagnostic::at(
                    sources,
                    e.node_id,
                    e.span,
                    "resolution",
                    e.to_string(),
                    fallback,
                )
            })
            .collect::<Vec<_>>()
    })?;
    persist(dump::write("symbols", None, &program.symbols_inspection()))?;

    crate::timing::measure("types", || {
        crate::type_analysis::TypeAnalyzer::new().resolve(program)
    })
    .map_err(|errors| {
        errors
            .into_iter()
            .map(|e| Diagnostic::at(sources, e.node_id, e.span, e.stage, e.message, fallback))
            .collect::<Vec<_>>()
    })?;
    persist(dump::write("types", None, program.types_inspection()))?;

    crate::timing::measure("ownership", || {
        crate::ownership::OwnershipAnalyzer::new().resolve(program)
    })
    .map_err(|errors| {
        errors
            .into_iter()
            .map(|e| {
                Diagnostic::at(
                    sources,
                    e.node.or(e.declaration).unwrap_or(program.root_node()),
                    e.span.unwrap_or_default(),
                    "ownership",
                    e.to_string(),
                    fallback,
                )
            })
            .collect::<Vec<_>>()
    })?;
    persist(dump::write("ownership", None, program.ownership().unwrap()))?;

    crate::timing::measure("memory", || {
        crate::memory::MemoryPlanner::new().plan(program)
    })
    .map_err(|errors| {
        errors
            .into_iter()
            .map(|e| {
                Diagnostic::at(
                    sources,
                    e.node,
                    e.span,
                    "memory planning",
                    e.to_string(),
                    fallback,
                )
            })
            .collect::<Vec<_>>()
    })?;
    persist(dump::write(
        "memory",
        None,
        &program.memory().unwrap().inspection(),
    ))?;

    crate::timing::measure("constants", || {
        crate::constant_eval::ConstantEvaluator::new().evaluate(program)
    })
    .map_err(|errors| {
        errors
            .into_iter()
            .map(|e| {
                Diagnostic::at(
                    sources,
                    e.node_id,
                    e.span,
                    "constants",
                    e.to_string(),
                    fallback,
                )
            })
            .collect::<Vec<_>>()
    })?;
    persist(dump::write(
        "constants",
        None,
        &program.constants().unwrap().inspection(),
    ))?;

    Ok(Checked {
        loaded,
        graph,
        target,
    })
}
pub fn emit(checked: &mut Checked) -> Result<String, Vec<Diagnostic>> {
    let loaded = &mut checked.loaded;
    crate::timing::measure("backend_ir", || {
        crate::backend::Backend::new().lower(&mut loaded.program)
    })
    .map_err(|errors| {
        errors
            .into_iter()
            .map(|e| {
                Diagnostic::at(
                    &loaded.sources,
                    e.node,
                    e.span,
                    "backend limitation",
                    e.to_string(),
                    &checked.target.input,
                )
            })
            .collect::<Vec<_>>()
    })?;
    dump::write(
        "backend_ir",
        None,
        &loaded.program.backend().unwrap().inspection(),
    )
    .map_err(|e| {
        vec![Diagnostic::from(PackageError::new(
            &checked.target.input,
            format!("stage output: {e}"),
        ))]
    })?;
    Ok(crate::timing::measure("cpp_emission", || {
        loaded.program.backend().unwrap().emit_cpp()
    }))
}
pub fn default_output(checked: &Checked) -> PathBuf {
    if let Some(root) = &checked.target.root {
        let manifest = &checked.graph.packages[&checked.graph.root_name].manifest;
        let name = manifest.binary.as_ref().unwrap_or(&manifest.name);
        root.join("build")
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
    } else {
        let file = checked.target.file.as_ref().unwrap();
        file.parent().unwrap().join("build").join(format!(
            "{}{}",
            file.file_stem().unwrap().to_string_lossy(),
            std::env::consts::EXE_SUFFIX
        ))
    }
}
