use super::*;
use crate::{
    ast::{self, BuiltinTypeKind as B},
    types::Type,
};

#[test]
fn builtin_layout_properties_are_typed_constants() {
    let mut p = tests::typed("fn run(){let size=u8::SIZE;let align=u64::ALIGN;}");
    assert!(p.layout_constants().is_none());
    let saved = p.expression_types().layout_queries().collect::<Vec<_>>();
    assert_eq!(saved.len(), 2);
    for (node, _) in &saved {
        assert_eq!(
            p.types().get(p.type_of(*node).unwrap()),
            Some(&Type::Builtin(B::Usize))
        );
    }
    MemoryPlanner::new().plan(&mut p).unwrap();
    for (node, query) in saved {
        let v = p.layout_constants().unwrap().get(node).unwrap();
        assert_eq!(v.query, query);
        assert_eq!(
            v.value,
            match p.types().get(query.target).unwrap() {
                Type::Builtin(B::U8) => 1,
                Type::Builtin(B::U64) => 8,
                t => panic!("unexpected {t:?}"),
            }
        );
    }
}

#[test]
fn nominal_compound_and_const_initializers_use_the_compiler_layout() {
    let mut p = tests::typed("struct Item{a:u8;b:u64;}const STRIDE:usize=Item::SIZE;fn run(){let a=Item::ALIGN;let b=[u8]::SIZE;let c=(u8,u64)::ALIGN;}");
    assert_eq!(p.expression_types().layout_queries().count(), 4);
    MemoryPlanner::new().plan(&mut p).unwrap();
    for (node, query) in p.expression_types().layout_queries() {
        if let Some(name) = p
            .node(node)
            .unwrap()
            .as_any()
            .downcast_ref::<ast::NameExpression>()
        {
            assert!(p.symbol_of(node).is_none());
            assert!(p.symbol_of(name.path.node_id.unwrap()).is_none());
        }
        assert_eq!(
            p.layout_constants().unwrap().get(node).unwrap().value,
            p.memory().unwrap().layouts.constant(query).unwrap()
        );
    }
    let item = p
        .types()
        .iter()
        .find(|(_, t)| matches!(t, Type::Struct { .. }))
        .unwrap()
        .0;
    assert_eq!(p.memory().unwrap().layouts.size_of(item), Some(32));
    assert_eq!(p.memory().unwrap().layouts.align_of(item), Some(8));
    assert!(p.node_ids().any(|n| p
        .node(n)
        .unwrap()
        .as_any()
        .is::<ast::TypeLayoutExpression>()));
}

#[test]
fn every_builtin_has_target_size_and_alignment() {
    for (name, size, align) in [
        ("u8", 1, 1),
        ("i8", 1, 1),
        ("bool", 1, 1),
        ("u16", 2, 2),
        ("i16", 2, 2),
        ("u32", 4, 4),
        ("i32", 4, 4),
        ("f32", 4, 4),
        ("char", 4, 4),
        ("u64", 8, 8),
        ("i64", 8, 8),
        ("f64", 8, 8),
        ("usize", 8, 8),
        ("isize", 8, 8),
        ("str", 16, 8),
    ] {
        let mut p = tests::typed(&format!(
            "fn run(){{let a={name}::SIZE;let b={name}::ALIGN;}}"
        ));
        MemoryPlanner::new().plan(&mut p).unwrap();
        for (node, query) in p.expression_types().layout_queries() {
            assert_eq!(
                p.layout_constants().unwrap().get(node).unwrap().value,
                match query.property {
                    ast::LayoutProperty::Size => size,
                    ast::LayoutProperty::Align => align,
                },
                "{name}"
            );
        }
    }
}

#[test]
fn generic_queries_are_resolved_separately_for_each_concrete_body() {
    let mut source = parsed("#(type:T)fn size(v:T)usize{return T::SIZE;}")
        .ast()
        .clone();
    for text in ["fn a(v:u8){let x=size(v);}", "fn b(v:u64){let x=size(v);}"] {
        source.items.extend(parsed(text).ast().items.clone());
    }
    let mut p = crate::Program::new(source);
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
    let template = p.expression_types().layout_queries().next().unwrap().0;
    assert!(crate::types::inference::dependent(
        p.types(),
        p.expression_types().layout_query(template).unwrap().target
    ));
    MemoryPlanner::new().plan(&mut p).unwrap();
    assert!(p.layout_constants().unwrap().get(template).is_none());
    let mut values = p
        .body_types()
        .contexts()
        .filter_map(|body| {
            p.layout_constants()
                .unwrap()
                .in_body(&body.key, template)
                .map(|c| c.value)
        })
        .collect::<Vec<_>>();
    values.sort();
    assert_eq!(values, vec![1, 8]);
}

#[test]
fn specialized_nominals_self_enums_and_explicit_descriptors_have_fixed_properties() {
    let mut p = tests::typed("#(type:T)struct Box{value:T;fn stride()usize{return Self::SIZE;}}enum Choice{Small(u8),Large(u64)}struct Link{children:[Link];}fn run(){let a=Box<u8>::SIZE;let b=Box<u64>::ALIGN;let c=Choice::SIZE;let d=Link::SIZE;let e=Box<u8>::stride();}");
    MemoryPlanner::new().plan(&mut p).unwrap();
    assert_eq!(p.layout_constants().unwrap().iter().count(), 4);
    assert!(p
        .body_types()
        .contexts()
        .any(|b| b.expressions.layout_queries().any(|(n, q)| p
            .layout_constants()
            .unwrap()
            .in_body(&b.key, n)
            .is_some_and(|v| v.value == p.memory().unwrap().layouts.size_of(q.target).unwrap()))));
}

#[test]
fn sizes_exclude_sequence_capacity_and_forbidden_tail_reservations() {
    for capacity in ["1K", "64K"] {
        let mut p = tests::typed(&format!("#(datastack:region_size={capacity})struct Bytes{{data:[u8];new(){{}}}}fn run(){{let value=Bytes::new();let a=Bytes::SIZE;let b=[u8]::SIZE;}}"));
        MemoryPlanner::new().plan(&mut p).unwrap();
        let mut values = p
            .layout_constants()
            .unwrap()
            .iter()
            .map(|(_, v)| v.value)
            .collect::<Vec<_>>();
        values.sort();
        assert_eq!(values, vec![16, 24]); // descriptor; link plus inline descriptor
    }
}

#[test]
fn futures_closures_partials_tuples_and_unit_share_the_same_constant_api() {
    let mut p = tests::typed("struct Item{n:u8;}async fn work(v:i64){let n=1;yield;}fn inspect(value: read Item{n}){}fn run(v:i64){let future=work(v);let f=|n:i64|{};let pair=(1,2);let size=work::SIZE;}");
    MemoryPlanner::new().plan(&mut p).unwrap();
    let layouts = &p.memory().unwrap().layouts;
    let mut kinds = std::collections::BTreeSet::new();
    for (ty, _) in p
        .types()
        .iter()
        .filter(|(ty, _)| !crate::types::inference::dependent(p.types(), *ty))
    {
        let entry = layouts
            .get(ty)
            .expect("every concrete semantic type has a layout");
        assert_eq!(layouts.size_of(ty), Some(entry.layout.size));
        assert_eq!(layouts.align_of(ty), Some(entry.layout.align));
        kinds.insert(format!("{:?}", entry.kind));
    }
    for kind in ["Future", "Callable", "Partial", "Aggregate", "Unit"] {
        assert!(kinds.contains(kind), "{kind}");
    }
    let (node, query) = p.expression_types().layout_queries().next().unwrap();
    assert!(matches!(p.types().get(query.target), Some(Type::Future(_))));
    assert!(p.layout_constants().unwrap().get(node).unwrap().value > 16);
}

fn parsed(source: &str) -> crate::Program {
    let mut grammar = crate::grammar::Parser::new(include_str!("../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut input = crate::cst::consumer::Source::new(source);
    let tree = crate::cst::consumer::Parser::new(grammar.grammar, &mut input)
        .parse()
        .unwrap();
    crate::Program::new(ast::Builder::new().source_file(&tree).unwrap())
}
fn type_ready(source: &str) -> crate::Program {
    let mut p = parsed(source);
    p.set_target(crate::program::Target {
        os: crate::program::OperatingSystem::Linux,
        arch: crate::program::Architecture::Aarch64,
    });
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    p
}

#[test]
fn invalid_owners_properties_and_incomplete_type_constructors_are_rejected() {
    for source in [
        "fn run(value:u8){let n=value::SIZE;}",
        "fn run(){let n=Missing::SIZE;}",
        "fn run(){let n=u8::UNKNOWN;}",
    ] {
        let mut p = parsed(source);
        let before = p.resolutions().clone();
        assert!(
            crate::resolver::Resolver::new().resolve(&mut p).is_err(),
            "{source}"
        );
        assert_eq!(p.resolutions(), &before);
    }
    for source in [
        "#(type:T)struct Box{value:T;}fn run(){let n=Box::SIZE;}",
        "fn run(){let n:u8=u8::SIZE;}",
    ] {
        let mut p = parsed(source);
        crate::resolver::Resolver::new().resolve(&mut p).unwrap();
        assert!(
            crate::type_analysis::TypeAnalyzer::new()
                .resolve(&mut p)
                .is_err(),
            "{source}"
        );
    }
}

#[test]
fn layout_constants_use_shared_immutable_operand_rules() {
    for source in [
        "fn run(){let n:=u8::SIZE;}",
        "fn keep(n:retain usize){}fn run(){keep(u8::SIZE);}",
    ] {
        let mut p = type_ready(source);
        assert!(
            crate::ownership::OwnershipAnalyzer::new()
                .resolve(&mut p)
                .is_err(),
            "{source}"
        );
    }
    let mut p =
        type_ready("fn use_size(n: read usize){}fn run(){let n=u8::SIZE;use_size(u8::SIZE);}");
    crate::ownership::OwnershipAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    assert!(p
        .ownership()
        .unwrap()
        .bodies()
        .flat_map(|b| &b.effects.graph.blocks)
        .flat_map(|b| &b.instructions)
        .any(|loc| matches!(
            loc.instruction,
            crate::ownership::FlowInstruction::Bind {
                value: crate::ownership::ValueInit::Constant(crate::ownership::ConstantValue {
                    origin: crate::ownership::ConstantOrigin::TypeLayout(_),
                    ..
                }),
                ..
            }
        )));
}

#[test]
fn layout_publication_preserves_previous_stages_and_invalidates_with_target() {
    let mut p = tests::typed("fn run(){let n=u64::SIZE+u64::ALIGN;}");
    let ast = p.ast().clone();
    let typing = p.typing().clone();
    let ownership = p.ownership().unwrap() as *const _;
    MemoryPlanner::new().plan(&mut p).unwrap();
    let constants = p.layout_constants().unwrap().clone();
    assert_eq!(p.ast(), &ast);
    assert_eq!(p.typing(), &typing);
    assert_eq!(p.ownership().unwrap() as *const _, ownership);
    MemoryPlanner::new().plan(&mut p).unwrap();
    assert_eq!(p.layout_constants(), Some(&constants));
    p.set_target(crate::program::Target {
        os: crate::program::OperatingSystem::Linux,
        arch: crate::program::Architecture::Aarch64,
    });
    assert!(p.layout_constants().is_none());
}

#[test]
fn ordinary_module_constants_named_size_are_preserved() {
    let mut p = parsed("fn run(){let n=config::SIZE;}");
    let file = parsed("pub const SIZE:usize=7;").ast().clone();
    p.add_module("config", file).unwrap();
    p.set_target(crate::program::Target {
        os: crate::program::OperatingSystem::Linux,
        arch: crate::program::Architecture::X86_64,
    });
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    assert_eq!(p.resolutions().layout_references().count(), 0);
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    crate::ownership::OwnershipAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    MemoryPlanner::new().plan(&mut p).unwrap();
    assert_eq!(p.layout_constants().unwrap().iter().count(), 0);
}

#[test]
fn compiler_properties_cannot_be_overridden_by_type_members() {
    for source in ["struct Item{const SIZE:usize=1;}", "enum Choice{ALIGN}"] {
        let mut p = parsed(source);
        assert!(crate::resolver::Resolver::new()
            .resolve(&mut p)
            .unwrap_err()
            .iter()
            .any(|e| matches!(
                e.kind,
                crate::resolver::ResolutionErrorKind::ReservedTypeProperty { .. }
            )));
    }
}

#[test]
fn partial_and_specialized_future_spelling_reuse_saved_type_resources() {
    for source in [
        "struct Item{a:u8;b:u64;}fn run(){let n=Item{a}::SIZE;}",
        "#(type:T)async fn work(v:T){let copy=v;yield;}fn run(){let n=work<u8>::SIZE;}",
        "struct Item{const STRIDE:usize=Self::SIZE;}fn run(){let n=Item::STRIDE;}",
        "struct Empty{}fn run(){let n=Empty::SIZE;}",
    ] {
        let mut p = tests::typed(source);
        MemoryPlanner::new().plan(&mut p).unwrap();
        assert_eq!(p.layout_constants().unwrap().iter().count(), 1, "{source}");
        let (_, v) = p.layout_constants().unwrap().iter().next().unwrap();
        assert_eq!(
            v.value,
            p.memory().unwrap().layouts.size_of(v.query.target).unwrap()
        );
        if source.contains("Empty") {
            assert_eq!(v.value, 0);
        }
    }
}

#[test]
fn generic_partial_layout_queries_finish_in_the_concrete_context() {
    let mut source = parsed("#(type:T)fn size(v:T)usize{return T{a}::SIZE;}")
        .ast()
        .clone();
    source.items.extend(
        parsed("struct Item{a:u8;}fn run(v:Item){let n=size(v);}")
            .ast()
            .items
            .clone(),
    );
    let mut p = crate::Program::new(source);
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
    MemoryPlanner::new().plan(&mut p).unwrap();
    assert!(p
        .body_types()
        .contexts()
        .any(|b| b.expressions.layout_queries().any(|(n, q)| matches!(
            p.types().get(q.target),
            Some(Type::Partial { .. })
        ) && p
            .layout_constants()
            .unwrap()
            .in_body(&b.key, n)
            .is_some_and(|c| c.value == 8))));
}

#[test]
fn qualified_public_types_and_nested_generic_future_queries_resolve() {
    let mut p = parsed("fn run(){let n=data::Item::SIZE;}");
    p.add_module("data", parsed("pub struct Item{value:u64;}").ast().clone())
        .unwrap();
    p.set_target(crate::program::Target {
        os: crate::program::OperatingSystem::Linux,
        arch: crate::program::Architecture::Aarch64,
    });
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    crate::ownership::OwnershipAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    MemoryPlanner::new().plan(&mut p).unwrap();
    assert_eq!(
        p.layout_constants().unwrap().iter().next().unwrap().1.value,
        16
    );

    let mut source = parsed("#(type:T)async fn work(v:T){let copy=v;yield;}")
        .ast()
        .clone();
    source.items.extend(
        parsed("#(type:T)fn size(v:T)usize{return work<T>::SIZE;}")
            .ast()
            .items
            .clone(),
    );
    source
        .items
        .extend(parsed("fn run(v:u8){let n=size(v);}").ast().items.clone());
    let mut p = crate::Program::new(source);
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
    MemoryPlanner::new().plan(&mut p).unwrap();
    assert!(p
        .body_types()
        .contexts()
        .any(|b| b.expressions.layout_queries().any(|(n, q)| matches!(
            p.types().get(q.target),
            Some(Type::Future(_))
        ) && p
            .layout_constants()
            .unwrap()
            .in_body(&b.key, n)
            .is_some())));
}

#[test]
fn constants_require_an_explicit_target_and_failed_plans_preserve_saved_values() {
    let mut p = parsed("fn run(){let n=u8::SIZE;}");
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    crate::ownership::OwnershipAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    assert!(MemoryPlanner::new()
        .plan(&mut p)
        .unwrap_err()
        .iter()
        .any(|e| e.kind == MemoryErrorKind::TargetRequired));
    assert!(p.layout_constants().is_none());

    let mut p = tests::typed("fn run(){let n=u8::SIZE;}");
    MemoryPlanner::new().plan(&mut p).unwrap();
    let saved = p.layout_constants().unwrap().clone();
    assert!(MemoryPlanner {
        abi: Abi {
            pointer_size: 4,
            pointer_align: 4
        },
        optimize: true
    }
    .plan(&mut p)
    .is_err());
    assert_eq!(p.layout_constants(), Some(&saved));
    let clone = p.clone();
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    assert!(p.layout_constants().is_none());
    assert_eq!(clone.layout_constants(), Some(&saved));
}
