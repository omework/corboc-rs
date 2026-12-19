//! Backend-facing startup values for the standalone native runtime.
//! Reads saved memory policy only; never runs a compiler stage or queries the host.
use crate::Program;

pub const ABI_VERSION: u32 = 2;
pub const HEADER: &str = include_str!("../stdlib/native/runtime/include/corbo/runtime.h");
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RuntimeConfig {
    /// Zero requests the native runtime's online CPU count.
    pub worker_count: u32,
    /// Zero requests available memory per CPU on the target machine at execution.
    pub datastack_capacity: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeConfigError {
    MemoryPlanningRequired,
    ZeroConfiguredCapacity,
}
impl std::fmt::Display for RuntimeConfigError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(match self {
            Self::MemoryPlanningRequired => {
                "runtime configuration requires current memory planning"
            }
            Self::ZeroConfiguredCapacity => "explicit datastack capacity must be positive",
        })
    }
}
impl std::error::Error for RuntimeConfigError {}
impl RuntimeConfig {
    pub fn from_program(program: &Program) -> Result<Self, RuntimeConfigError> {
        let memory = program
            .memory()
            .ok_or(RuntimeConfigError::MemoryPlanningRequired)?;
        let capacity = memory
            .policies
            .globals
            .get(&program.entry_scope().unwrap_or(program.root_scope()))
            .and_then(|p| p.datastack_size)
            .map(|p| p.bytes);
        if capacity == Some(0) {
            return Err(RuntimeConfigError::ZeroConfiguredCapacity);
        }
        Ok(Self {
            worker_count: 0,
            datastack_capacity: capacity.unwrap_or(0),
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn program(source: &str) -> Program {
        let mut grammar = crate::grammar::Parser::new(include_str!("corbo.ebnf"));
        grammar.parse().unwrap();
        let mut input = crate::cst::consumer::Source::new(source);
        let cst = crate::cst::consumer::Parser::new(grammar.grammar, &mut input)
            .parse()
            .unwrap();
        Program::new(crate::ast::Builder::new().source_file(&cst).unwrap())
    }
    fn planned(source: &str) -> Program {
        let mut p = program(source);
        p.set_target(crate::program::Target {
            os: crate::program::OperatingSystem::Linux,
            arch: crate::program::Architecture::X86_64,
        });
        crate::resolver::Resolver::new().resolve(&mut p).unwrap();
        crate::type_analysis::TypeAnalyzer::new()
            .resolve(&mut p)
            .unwrap();
        crate::ownership::OwnershipAnalyzer::new()
            .resolve(&mut p)
            .unwrap();
        crate::memory::MemoryPlanner::new().plan(&mut p).unwrap();
        p
    }
    #[test]
    fn configuration_reads_saved_policy_and_keeps_native_defaults_unresolved() {
        assert!(HEADER.contains(&format!(
            "#define CORBO_RUNTIME_ABI_VERSION {}u",
            ABI_VERSION
        )));
        assert_eq!(
            RuntimeConfig::from_program(&program("fn run(){}")),
            Err(RuntimeConfigError::MemoryPlanningRequired)
        );
        let p = planned("#(datastack:size=2M,region_size=1K)fn run(){}");
        let ast = p.ast().clone();
        let types = p.typing().clone();
        assert_eq!(
            RuntimeConfig::from_program(&p).unwrap(),
            RuntimeConfig {
                worker_count: 0,
                datastack_capacity: 2 * 1024 * 1024
            }
        );
        assert_eq!(p.ast(), &ast);
        assert_eq!(p.typing(), &types);
        assert_eq!(
            RuntimeConfig::from_program(&planned("fn run(){}")).unwrap(),
            RuntimeConfig::default()
        );
        assert_eq!(
            RuntimeConfig::from_program(&planned("#(datastack:size=0K)fn run(){}")),
            Err(RuntimeConfigError::ZeroConfiguredCapacity)
        );
    }
}
