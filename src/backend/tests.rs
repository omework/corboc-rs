use super::*;
use crate::{
    Program,
    program::{Architecture, OperatingSystem, Target},
};
fn ready(source: &str) -> Program {
    let mut grammar = crate::grammar::Parser::new(include_str!("../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut input = crate::cst::consumer::Source::new(source);
    let cst = crate::cst::consumer::Parser::new(grammar.grammar, &mut input)
        .parse()
        .unwrap();
    let mut p = Program::new(ast::Builder::new().source_file(&cst).unwrap());
    p.set_target(Target {
        os: OperatingSystem::Linux,
        arch: Architecture::X86_64,
    });
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    crate::ownership::OwnershipAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    crate::memory::MemoryPlanner::new().plan(&mut p).unwrap();
    crate::constant_eval::ConstantEvaluator::new()
        .evaluate(&mut p)
        .unwrap();
    p
}
#[test]
fn saved_graph_becomes_ir_without_mutating_previous_stages() {
    let mut p = ready("fn increment(x:i64){x=x+1;}fn main()i64{let n=2;increment(n);return n;}");
    let ast = p.ast().clone();
    let types = p.typing().clone();
    let memory = p.memory_resource().unwrap();
    Backend::new().lower(&mut p).unwrap();
    assert_eq!(p.ast(), &ast);
    assert_eq!(p.typing(), &types);
    assert!(std::ptr::eq(p.memory().unwrap(), memory.as_ref()));
    let saved = p.backend().unwrap().clone();
    let text = saved.emit_cpp();
    assert!(text.contains("corbo_address_access"));
    assert!(text.contains("corbo_stack_release"));
    let main = &saved.functions[0];
    assert!(
        main.blocks
            .iter()
            .flat_map(|b| &b.instructions)
            .any(|i| matches!(i.instruction, Instruction::Call { .. }))
    );
    assert!(
        main.blocks
            .iter()
            .flat_map(|b| &b.instructions)
            .all(|i| i.span == p.node(i.node).unwrap().span())
    );
    crate::memory::MemoryPlanner::new().plan(&mut p).unwrap();
    assert!(p.backend().is_none());
    assert_eq!(saved.emit_cpp(), text);
}
#[test]
fn constant_generation_replacement_invalidates_ir() {
    let mut p = ready("fn main(){}");
    Backend::new().lower(&mut p).unwrap();
    crate::constant_eval::ConstantEvaluator::new()
        .evaluate(&mut p)
        .unwrap();
    assert!(p.backend().is_none());
}
#[test]
fn publication_is_transactional_and_requires_saved_resources() {
    let mut empty = ready("fn main(){}");
    empty.set_target(Target {
        os: OperatingSystem::Linux,
        arch: Architecture::X86_64,
    });
    assert_eq!(
        Backend::new().lower(&mut empty).unwrap_err()[0].kind,
        BackendErrorKind::ConstantsRequired
    );
    for (source, expected) in [
        ("fn helper(){}", BackendErrorKind::EntryRequired),
        ("async fn main(){}", BackendErrorKind::InvalidEntry),
    ] {
        let mut p = ready(source);
        let e = Backend::new().lower(&mut p).unwrap_err();
        assert_eq!(e[0].kind, expected);
        assert!(p.backend().is_none());
    }
}
#[test]
fn unsupported_reachable_storage_reports_source_but_unused_bodies_do_not_block() {
    let mut p = ready("struct Cell{value:i64;new(){self.value=1;}}fn main(){let c=Cell::new();}");
    let e = Backend::new().lower(&mut p).unwrap_err();
    assert!(matches!(e[0].kind, BackendErrorKind::Unsupported(_)));
    assert!(p.backend().is_none());
    let mut p = ready("struct Cell{value:i64;}fn unused(c:Cell){}fn main(){}");
    Backend::new().lower(&mut p).unwrap();
    assert_eq!(p.backend().unwrap().functions.len(), 1);
}

#[test]
fn function_values_are_rejected_until_runtime_dispatch_is_represented() {
    let mut p = ready("fn helper()i64{return 4;}fn main()i64{let f=helper;return f();}");
    let error = Backend::new().lower(&mut p).unwrap_err();
    assert!(
        matches!(&error[0].kind,BackendErrorKind::Unsupported(message) if message.contains("descriptor"))
    );
    assert!(p.backend().is_none());
}
