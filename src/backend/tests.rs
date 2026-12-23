use crate::{cst, grammar};
#[path = "../../tests/support/optimization_fixture.rs"]
mod optimization_fixture;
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
    ready_ast(ast::Builder::new().source_file(&cst).unwrap())
}
fn ready_parts(pieces: &[&str]) -> Program {
    ready_ast(syntax_parts(pieces))
}
fn syntax_parts(pieces: &[&str]) -> ast::SourceFile {
    let mut ast = None;
    for source in pieces {
        let file = optimization_fixture::syntax(source);
        if let Some(ast) = &mut ast {
            let ast: &mut crate::ast::SourceFile = ast;
            ast.items.extend(file.items);
        } else {
            ast = Some(file);
        }
    }
    ast.unwrap()
}
fn ready_ast(ast: ast::SourceFile) -> Program {
    let mut p = Program::new(ast);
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
fn enum_ir_keeps_saved_layouts_predicates_and_predecessor_resources() {
    let mut p = ready_parts(&[
        "enum Maybe{Value(i64),#(?)Empty}",
        "fn get(flag:bool)Maybe{if flag{return Maybe::Value(7);}return Maybe::Empty;}",
        "fn next(flag:bool)Maybe{let n=get(flag)?;return Maybe::Value(n+1);}",
        "fn main()i64{let result=0;let value=next(1==0);match value{Maybe::Value(8)=>{result=8;},_=>{result=3;}}return result;}",
    ]);
    let ast = p.ast().clone();
    let ownership = p.ownership_resource().unwrap();
    let memory = p.memory_resource().unwrap();
    let layout = memory
        .layouts
        .iter()
        .find_map(|(_, l)| l.enumeration.as_ref())
        .unwrap();
    assert_eq!(layout.tag_offset, 0);
    assert_eq!(layout.tag_layout, Layout { size: 4, align: 4 });
    assert_eq!(
        layout.variants.values().copied().collect::<Vec<_>>(),
        vec![0, 1]
    );
    Backend::new().lower(&mut p).unwrap();
    assert_eq!(p.ast(), &ast);
    assert!(std::ptr::eq(p.ownership().unwrap(), ownership.as_ref()));
    assert!(std::ptr::eq(p.memory().unwrap(), memory.as_ref()));
    let ir = p.backend().unwrap().clone();
    assert!(
        ir.functions
            .iter()
            .flat_map(|f| &f.blocks)
            .any(|b| matches!(b.terminator, Terminator::Variant { .. }))
    );
    assert!(
        ir.functions
            .iter()
            .flat_map(|f| &f.blocks)
            .any(|b| matches!(b.terminator, Terminator::Equal { bits: 8, .. }))
    );
    assert!(
        ir.functions
            .iter()
            .flat_map(|f| &f.blocks)
            .flat_map(|b| &b.instructions)
            .any(|i| matches!(
                i.instruction,
                Instruction::Compose {
                    discriminant: Some(_),
                    ..
                }
            ))
    );
    let cpp = ir.emit_cpp();
    assert!(cpp.contains("__restrict__"));
    assert!(cpp.contains("gnu::nonnull"));
    p.set_target(Target {
        os: OperatingSystem::Macos,
        arch: Architecture::Aarch64,
    });
    assert!(p.backend().is_none());
    assert_eq!(ir.emit_cpp(), cpp);
}

#[test]
fn unreachable_variant_arms_and_nonreturning_calls_need_no_phantom_allocations() {
    let mut p = ready_parts(&[
        "enum Choice{Value(i64),Empty}",
        "fn unsupported(){let value=\"unsupported\";}",
        "fn main()i64{let value=Choice::Empty;match value{Choice::Value(n)=>{unsupported();},_=>{}}return 3;}",
    ]);
    Backend::new().lower(&mut p).unwrap();
    assert_eq!(p.backend().unwrap().functions.len(), 1);
    let mut p = ready("fn spin(){loop{}}fn main(){spin();let unreachable=1;}");
    Backend::new().lower(&mut p).unwrap();
    let main = &p.backend().unwrap().functions[0];
    assert!(
        main.blocks
            .iter()
            .flat_map(|b| &b.instructions)
            .any(|i| matches!(i.instruction, Instruction::Call { .. }))
    );
    assert!(
        !main
            .blocks
            .iter()
            .flat_map(|b| &b.instructions)
            .any(|i| matches!(
                i.instruction,
                Instruction::Value {
                    value: Rvalue::Bits(1),
                    ..
                }
            ))
    );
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
fn reachable_string_storage_is_lowered_and_unused_bodies_do_not_block() {
    let mut p = ready("fn main(){let text=\"supported\";}");
    Backend::new().lower(&mut p).unwrap();
    assert!(
        p.backend()
            .unwrap()
            .functions
            .iter()
            .flat_map(|f| &f.blocks)
            .flat_map(|b| &b.instructions)
            .any(|i| matches!(i.instruction, Instruction::String { .. }))
    );
    let mut p = ready("struct Cell{value:i64;}fn unused(c:Cell){}fn main(){}");
    Backend::new().lower(&mut p).unwrap();
    assert_eq!(p.backend().unwrap().functions.len(), 1);
}

#[test]
fn function_values_use_materialized_saved_callable_descriptors() {
    let mut p = ready("fn helper()i64{return 4;}fn main()i64{let f=helper;return f();}");
    Backend::new().lower(&mut p).unwrap();
    assert!(
        p.backend()
            .unwrap()
            .functions
            .iter()
            .flat_map(|f| &f.blocks)
            .flat_map(|b| &b.instructions)
            .any(|i| matches!(
                i.instruction,
                Instruction::Compose {
                    callable: Some(_),
                    ..
                }
            ))
    );
}

#[test]
fn acquisitions_always_use_one_restricted_nonnull_entry_including_unchecked() {
    let mut p = ready_parts(&[
        "fn f(a:u32,b:u32)u32{let x=a;b=10;return x+a;}",
        "fn main()u32{let a:u32=2;let b:u32=3;return f(a,b);}",
    ]);
    Backend::new().lower(&mut p).unwrap();
    let ir = p.backend().unwrap();
    let f = ir
        .functions
        .iter()
        .find(|f| f.parameters.len() == 2)
        .unwrap();
    assert_eq!(f.access.acquisitions.len(), 2);
    let cpp = ir.emit_cpp();
    assert!(cpp.contains("__restrict__"));
    assert!(cpp.contains("[[gnu::nonnull(5,6)]]"));
    assert!(!cpp.contains("_checked"));
    assert!(!cpp.contains("_exclusive"));
    assert!(!cpp.contains("prepared_payload"));
    assert!(!cpp.contains("corbo_address_probe"));
    assert!(cpp.contains("argument_payload(v["));
    assert!(cpp.contains(
        "[[gnu::nonnull(1)]] inline uint64_t load_payload(const unsigned char* __restrict__"
    ));
    assert!(
        cpp.contains("[[gnu::nonnull(1)]] inline void store_payload(unsigned char* __restrict__")
    );
    assert!(cpp.contains("noexcept"));
    let mut p = ready_parts(&[
        "fn u(a:u32){unchecked {a=2;}}",
        "fn c(a:u32){u(a);}",
        "fn main(){let a:u32=1;c(a);}",
    ]);
    Backend::new().lower(&mut p).unwrap();
    let ir = p.backend().unwrap();
    let cpp = ir.emit_cpp();
    for (index, function) in ir
        .functions
        .iter()
        .enumerate()
        .filter(|(_, f)| !f.access.acquisitions.is_empty())
    {
        assert_eq!(function.access.acquisitions.len(), 1);
        assert!(cpp.contains(&format!("[[gnu::nonnull(4)]]\nstatic Ref f{index}(CorboStack* stack, Ref result, Ref a0, unsigned char* __restrict__ p0, uint64_t allocation_context) noexcept {{")));
    }
    assert!(!cpp.contains("_checked") && !cpp.contains("_exclusive"));
}
#[test]
fn overlapping_inputs_fail_before_the_backend_can_emit_a_promise() {
    // Build only the frontend for the rejected overlap; ready() deliberately
    // requires an ownership proof, so construct the earlier resources directly.
    let mut p = Program::new(syntax_parts(&[
        "fn both(a:u32,b:u32){}",
        "fn main(){let n:u32=1;both(n,n);}",
    ]));
    p.set_target(Target {
        os: OperatingSystem::Linux,
        arch: Architecture::X86_64,
    });
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    assert!(
        crate::ownership::OwnershipAnalyzer::new()
            .resolve(&mut p)
            .is_err()
    );
    assert!(p.backend().is_none());
}

#[test]
fn replacement_cleanup_checks_the_retiring_field_without_requiring_owned_self() {
    let mut p = ready(concat!(
        "struct Leaf{n:i64;new(){self.n=0;}fn clean(self){self.n+=1;}}",
        "struct Box{leaf:Leaf;new(){self.leaf=Leaf::new();}",
        "fn reset(self){self.leaf=Leaf::new();}}",
        "fn main(){let b=Box::new();b.reset();}"
    ));
    Backend::new().lower(&mut p).unwrap();
    let reset = p
        .backend()
        .unwrap()
        .functions
        .iter()
        .find(|f| {
            p.symbols()
                .symbol(p.signature_of(f.key.declaration).unwrap().symbol)
                .unwrap()
                .name
                == "reset"
        })
        .unwrap();
    let (field, checks) = reset
        .blocks
        .iter()
        .flat_map(|b| &b.instructions)
        .find_map(|i| match &i.instruction {
            Instruction::Cleanup {
                source,
                disposition: Disposition::All(checks),
                ..
            }
            | Instruction::Finalize {
                source,
                disposition: Disposition::All(checks),
                ..
            } if source.fields.len() == 1 => Some((source, checks)),
            _ => None,
        })
        .expect("replacement must retire the original leaf");
    assert_eq!(field.slot, reset.parameters[0]);
    assert!(matches!(checks.as_slice(), [Disposition::Value { source, .. }] if source == field));
}

#[test]
fn composite_ir_reuses_layouts_and_keeps_cleanup_invocation_provenance() {
    let mut p = ready_parts(&[
        "struct Leaf{n:i64;new(n:i64){self.n=n;}}",
        "struct Box{leaf:Leaf;new(){self.leaf=Leaf::new(1);self.leaf=Leaf::new(2);}}",
        "fn main()i64{let b=Box::new();let n=b.leaf.n;return n;}",
    ]);
    let ownership = p.ownership_resource().unwrap();
    let memory = p.memory_resource().unwrap();
    let ast = p.ast().clone();
    Backend::new().lower(&mut p).unwrap();
    assert!(std::ptr::eq(p.ownership().unwrap(), ownership.as_ref()));
    assert!(std::ptr::eq(p.memory().unwrap(), memory.as_ref()));
    assert_eq!(p.ast(), &ast);
    let saved = p.backend().unwrap().clone();
    assert!(saved.functions.iter().any(|f| !f.requirements.is_empty()));
    assert!(saved.functions.iter().flat_map(|f|&f.blocks).flat_map(|b|&b.instructions).any(|i|matches!(&i.instruction,Instruction::Initialize{fields,..} if !fields.is_empty())));
    for f in &saved.functions {
        assert_eq!(f.resource_slots, f.resources.len());
        for (index, r) in f.resources.iter().enumerate() {
            assert_eq!(r.id, index);
        }
    }
    let cpp = saved.emit_cpp();
    crate::memory::MemoryPlanner::new().plan(&mut p).unwrap();
    assert!(p.backend().is_none());
    assert_eq!(saved.emit_cpp(), cpp);
    let mut p = ready_parts(&[
        "struct Leaf{n:i64;new(n:i64){self.n=n;}}",
        "struct Box{leaf:Leaf;new(){self.leaf=Leaf::new(1);}fn clean(self){self.leaf=Leaf::new(2);}}",
        "fn main(){let b=Box::new();}",
    ]);
    Backend::new().lower(&mut p).unwrap();
    let clean = p
        .ownership()
        .unwrap()
        .effects()
        .iter()
        .find(|f| {
            p.symbols()
                .symbol(p.signature_of(f.key.declaration).unwrap().symbol)
                .unwrap()
                .name
                == "clean"
        })
        .unwrap();
    let main = p
        .ownership()
        .unwrap()
        .bodies()
        .find(|b| {
            b.effects.parameters.is_empty()
                && p.node(b.effects.key.declaration)
                    .unwrap()
                    .as_any()
                    .is::<ast::FunctionDefinition>()
        })
        .unwrap();
    let cleanup = main.proof.cleanups.iter().find(|call| call.key == clean.key).unwrap();
    let source = &main.proof.resources.points[cleanup.entered.ordinal()].source;
    assert!(main.proof.steps.iter().any(|step| step.source.body == clean.key
        && step.calls.first() == Some(&source.node)));
    assert!(main.proof.calls.iter().any(|call| call.key == clean.key
        && call.source.node == source.node && call.end.is_some()));
    // The caller runs a typed finalizer. Its replacement storage belongs to
    // the cleanup body and is supplied by the finalizer at invocation.
    let ir = p.backend().unwrap();
    let callback = ir
        .finalizers
        .iter()
        .find(|f| f.ty == clean.parameters[0].ty)
        .and_then(|f| f.cleanup.as_ref())
        .unwrap();
    let method = &ir.functions[callback.function];
    assert_eq!(method.key, clean.key);
    assert!(ir.functions[ir.entry].blocks.iter().flat_map(|b| &b.instructions).any(|i| {
        matches!(&i.instruction, Instruction::Finalize { ty, .. } if *ty == clean.parameters[0].ty)
    }));
    let plan = p.memory().unwrap().body(&method.key).unwrap();
    assert_eq!(callback.attachments.len(), method.requirements.len());
    assert!(callback.attachments.iter().any(|attachment| {
        let reservation = &plan.reservations[method.requirements[attachment.id]];
        let site = &plan.sites[reservation.site.0];
        site.key.body == clean.key
            && site.key.kind == crate::memory::AllocationKind::CallResult
            && attachment.size == CallbackSize::Fixed(site.layout.size)
            && attachment.alignment == site.layout.align
    }));
}
