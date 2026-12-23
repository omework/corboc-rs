use super::*;
#[path = "async_tests.rs"]
mod asynchronous;
#[path = "constructor_tests.rs"]
mod constructors;
#[path = "guarded_source_tests.rs"]
mod guarded_flow;
#[path = "history_tests.rs"]
mod histories;
#[path = "read_type_tests.rs"]
mod read_types;
#[path = "resource_tests.rs"]
mod resource_proofs;
#[path = "scalar_coverage_tests.rs"]
mod scalar_coverage;
use crate::{
    Program,
    ast::{self, NodeId},
    symbol::SymbolId,
    types::{Type, TypeId},
};

pub(super) fn parsed(text: &str) -> ast::SourceFile {
    let mut grammar = crate::grammar::Parser::new(include_str!("../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut source = crate::cst::consumer::Source::new(text);
    let cst = crate::cst::consumer::Parser::new(grammar.grammar, &mut source)
        .parse_production("source_file")
        .unwrap();
    ast::Builder::new().source_file(&cst).unwrap()
}
pub(super) fn typed(text: &str) -> Program {
    let mut program = Program::new(parsed(text));
    crate::resolver::Resolver::new()
        .resolve(&mut program)
        .unwrap();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut program)
        .unwrap();
    program
}

#[test]
fn simple_state_function_conformance_rejects_missing_returns_and_wrong_input_storage() {
    let mut program = typed("fn second(a:i64,b:i64)i64 #(return: b) {return b;}");
    OwnershipAnalyzer::new().resolve(&mut program).unwrap();
    let info = program.ownership().unwrap();
    let body = info.bodies().next().unwrap();
    let candidate = info
        .effects()
        .contract(&body.effects.key)
        .unwrap()
        .candidate
        .as_ref()
        .unwrap();
    assert!(ValidatedStateFunction::verify(candidate.clone(), &body.proof).is_some());

    let mut missing = body.proof.as_ref().clone();
    missing.root_returns.clear();
    assert!(
        ValidatedStateFunction::verify(candidate.clone(), &std::sync::Arc::new(missing)).is_none()
    );

    let mut wrong = body.proof.as_ref().clone();
    wrong.entry.roots.swap(0, 1);
    assert!(
        ValidatedStateFunction::verify(candidate.clone(), &std::sync::Arc::new(wrong)).is_none()
    );

    let mut wrong = candidate.as_ref().clone();
    wrong.parameters[0] = ParameterExit::Retained;
    assert!(ValidatedStateFunction::verify(std::sync::Arc::new(wrong), &body.proof).is_none());
}
fn symbol(program: &Program, name: &str) -> SymbolId {
    program
        .symbols()
        .lookup(program.root_scope(), name)
        .unwrap()
}
fn member(program: &Program, owner: &str, name: &str) -> SymbolId {
    let scope = program
        .symbols()
        .symbol(symbol(program, owner))
        .unwrap()
        .member_scope
        .unwrap();
    program.symbols().lookup_local(scope, name).unwrap()
}
fn named_type(program: &Program, name: &str) -> TypeId {
    program.type_of_symbol(symbol(program, name)).unwrap()
}

#[test]
fn sequence_scalar_reads_and_disjoint_element_ranges_keep_partial_availability() {
    for source in [
        "fn inspect(data:[u8],i:usize){let a=data[i];let b=data[0];let sum=data[0]+data[0];let whole:=data;}",
        "fn inspect(data:[u8]){let first:=data[0];let middle:=data[1..3];let last=data[3];}",
        "fn inspect(data:[u8]){let middle:=data[1..3];let first:=data[0];let last:=data[3];}",
        "fn inspect(data:[i64]){let first:=data[0];let second:=data[1];let last=data[2];}",
        "fn inspect(data:[u8]){data[0]=1;data[1]+=2;let first:=data[0];data[2]=3;}",
        "fn inspect(data:read [u8]){let copy=data[0];copy=1;}",
        "fn inspect(data:[u8]){let empty:=data[2..2];let item:=data[2];}",
        "fn inspect(data:[u8],i:usize){while i<3 {let copy=data[i];i+=1;}let whole:=data;}",
        "struct Pair{a:i64;b:i64;new(){self.a=0;self.b=0;}}fn inspect(data:[Pair]){let a:=data[0].a;let b:=data[0].b;let other:=data[1];}",
        "fn inspect(data:[u8],i:usize){{let item:=data[i];i=1;}let whole:=data;}",
        r#"
        struct Item { counter:i64; new(counter:i64) { self.counter = counter; } }
        struct Store { items:[Item]; new() {} }
        fn run() {
            let a = 0;
            let b = 0;
            let store = Store::new();
            store.items.push(Item::new(a));
            store.items.push(Item::new(b));
            {
                let first := store.items[0];
                let second := store.items[1];
                first.counter += 1;
                second.counter += 1;
            }
            let restored := store.items;
        }"#,
    ] {
        let mut p = typed_array(source);
        let result = OwnershipAnalyzer::new().resolve(&mut p);
        assert!(result.is_ok(), "{source}: {result:?}");
    }
}

#[test]
fn sequence_element_range_overlap_is_rejected_without_publishing_ownership() {
    for source in [
        "fn inspect(data:[u8]){let first:=data[0];let again=data[0];}",
        "fn inspect(data:[u8]){let first:=data[1];let overlap:=data[0..2];}",
        "fn inspect(data:[u8]){let range:=data[0..2];let overlap=data[1];}",
        "fn inspect(data:[u8]){let first:=data[0];let whole:=data;}",
        "#(datastack:region_size=1K)struct Values{data:[i64];new(){}}fn first(data:[i64])i64{return data[0];}fn main()i64{let values=Values::new();values.data.push(42);return first(values.data);}",
        "struct Item{counter:i64;}fn inspect(data:[Item],index:usize){let item:=data[index];}",
        "struct Child{data:[u8];new(){}}struct Parent{child:Child;new(){self.child=Child::new();}}fn replace(parent:Parent)usize{parent.child=Child::new();return 0;}fn main(){let parent=Parent::new();let invalid=parent.child.data[replace(parent)];}",
        "fn inspect(data:[u8],i:usize,j:usize){let first:=data[i];let second:=data[j];}",
        "fn inspect(data:[u8],i:usize){let first:=data[i];let second=data[0];}",
        "fn inspect(data:read [u8]){data[0]=1;}",
        "fn inspect(data:[u8]){let part:=data[2..4];let bad=part[2];}",
        "struct Store{items:[u8];new(){}}fn run(){let store=Store::new();let bad=store.items[0];}",
        "struct Item{counter:i64;new(counter:i64){self.counter=counter;}}struct Store{items:[Item];new(){}}fn inspect(i:usize){let n=0;let store=Store::new();store.items.push(Item::new(n));let item:=store.items[i];}",
    ] {
        let mut p = typed_array(source);
        assert!(
            OwnershipAnalyzer::new().resolve(&mut p).is_err(),
            "{source}"
        );
        assert!(p.ownership().is_none());
    }
}

#[test]
fn sequence_region_capacity_does_not_initialize_items() {
    for (scope, operations) in [
        ("", "let bad = store.items[0];"),
        ("#(stack_region:max_size=8K)", "let bad = store.items[0];"),
        ("#(stack_region:max_size=8K)", "store.items.push(1); let bad = store.items[1];"),
        ("", "store.items.push(1); let bad = store.other[0];"),
    ] {
        let mut p = typed_array(&format!(
            "#(datastack:region_size=4K)
             struct Store {{ items:[u8]; other:[u8]; new() {{}} }}
             fn main() {{ {scope} {{ let store = Store::new(); {operations} }} }}"
        ));
        let errors = OwnershipAnalyzer::new().resolve(&mut p).unwrap_err();
        assert!(errors.iter().any(|e| matches!(
            e.error,
            ValidationError::Bounds(BoundsError::OutOfBounds)
        )), "{errors:?}");
        assert!(p.ownership().is_none());
    }
}

#[test]
fn sequence_initialization_preserves_constructor_and_caller_insertions() {
    for (initializer, operations) in [
        ("", "store.items.push(1); let value = store.items[0];"),
        ("self.items.push(1);", "let value = store.items[0];"),
    ] {
        let mut p = typed_array(&format!(
            "#(datastack:region_size=4K)
             struct Store {{ items:[u8]; new() {{ {initializer} }} }}
             fn main() {{ #(stack_region:max_size=8K) {{
                 let store = Store::new();
                 {operations}
             }} }}"
        ));
        OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    }
}

fn typed_array(source: &str) -> Program {
    let mut p = Program::new(parsed(source));
    p.set_target(crate::program::Target {
        os: crate::program::OperatingSystem::Linux,
        arch: crate::program::Architecture::X86_64,
    });
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    p
}

#[test]
fn source_push_uses_saved_typed_calls_and_common_ownership_effects() {
    let mut p = typed(concat!(
        "struct Store{items:[i64];new(){}}",
        "fn append(values:[i64],item:retain i64){values.push(item);}",
        "fn main(){let store=Store::new();let value=42;append(store.items,value);}"
    ));
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    assert!(p.ownership().unwrap().bodies().any(|body| {
        body.effects
            .graph
            .blocks
            .iter()
            .flat_map(|b| &b.instructions)
            .any(|i| matches!(i.instruction, FlowInstruction::AppendSequence { .. }))
    }));
    assert!(
        p.ownership()
            .unwrap()
            .bodies()
            .all(|body| { body.proof.steps.iter().all(|row| row.insertions.is_none()) })
    );
    let prepared =
        crate::memory::MemoryOwnership::prepare(p.ownership_resource().unwrap(), p.types());
    assert!(
        prepared
            .bodies()
            .flat_map(|b| &b.proof.steps)
            .any(|row| row.insertions.as_ref().is_some_and(Result::is_ok))
    );
}

#[test]
fn source_push_rejects_reuse_read_receiver_and_existing_item_obligations() {
    for source in [
        "struct Store{items:[i64];new(){}}fn main(){let store=Store::new();let item=1;store.items.push(item);let again=item;}",
        "fn append(values:read [i64],item:retain i64){values.push(item);}",
        "fn append(values:[i64],item:i64){values.push(item);}",
    ] {
        let mut p = typed(source);
        assert!(
            OwnershipAnalyzer::new().resolve(&mut p).is_err(),
            "{source}"
        );
        assert!(p.ownership().is_none());
    }
}

#[test]
fn source_push_preserves_owned_items_through_return_and_cleanup() {
    let mut p = typed(concat!(
        "struct Item{counter:i64;new(counter:i64){self.counter=counter;}fn clean(self){self.counter+=1;}}",
        "struct Store{items:[Item];new(){}}",
        "fn pack(item:retain Item)Store #(return:item){let store=Store::new();store.items.push(item);return store;}",
        "fn main(){let counter=0;let item=Item::new(counter);{let store=pack(item);}let restored=counter;}"
    ));
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let main = p.signature(symbol(&p, "main")).unwrap().declaration;
    let body = p
        .ownership()
        .unwrap()
        .bodies()
        .find(|b| b.effects.key.declaration == main)
        .unwrap();
    let item_type = named_type(&p, "Item");
    let info = p.ownership().unwrap();
    let pack = p.signature(symbol(&p, "pack")).unwrap().declaration;
    let binding = info
        .call_bindings()
        .find(|binding| {
            binding.call.caller == body.proof.key && binding.call.callee.declaration == pack
        })
        .unwrap();
    let packed = &info.body(&binding.call.callee).unwrap().proof;
    assert!(packed.steps.iter().any(|step| matches!(
        &step.operation,
        Some(ProofOperation::Instruction(LocatedInstruction {
            instruction: FlowInstruction::AppendSequence { .. },
            ..
        }))
    )));
    assert!(
        binding
            .output_regions
            .iter()
            .any(|region| matches!(region.origin, OutputOrigin::Input(_)))
    );
    assert!(info.effects().finalizer(item_type).unwrap().mutates);
    let cleanup = body.proof.all_regional_actions()
        .filter(|(_, action)| action.kind == ActionKind::FinalizeElements &&
            matches!(p.types().get(action.ty), Some(crate::types::Type::Sequence(element)) if *element == item_type))
        .map(|(_, action)| action.when.terms().to_vec()).collect::<Vec<_>>();
    assert_exactly_one_effect(&body.proof, &cleanup);
    assert!(
        body.proof
            .all_regional_actions()
            .any(|(_, action)| action.kind == ActionKind::Restore)
    );
}

/// Count executions per reachable guard, without enumerating ownership states.
fn assert_exactly_one_effect(proof: &GuardedBodyProof, guards: &[Vec<GuardId>]) {
    let arena = &proof.resources.guards;
    assert!(arena.all_imply_any_terms(&[], guards).unwrap());
    for (index, when) in guards.iter().enumerate() {
        for other in &guards[..index] {
            assert!(
                !arena
                    .all_compatible(&[when.as_slice(), other.as_slice()].concat())
                    .unwrap()
            );
        }
    }
}

#[test]
fn source_push_reports_repeated_contents_without_expanding_dynamic_instances() {
    for body in [
        "loop{values.push(1);}",
        "loop{append(values,1);}",
        "loop{outer(values);}",
    ] {
        let mut p = typed(&format!(
            "fn append(values:[i64],item:retain i64){{values.push(item);}}fn outer(items:[i64]){{append(items,1);}}fn run(values:[i64]){{{body}}}"
        ));
        let errors = OwnershipAnalyzer::new().resolve(&mut p).unwrap_err();
        assert!(errors.iter().any(|e| matches!(&e.error, ValidationError::ImplementationGap(message) if message.contains("finite contents summary"))), "{errors:?}");
        assert!(p.ownership().is_none());
    }
}

#[test]
fn source_push_allows_distinct_finite_calls_and_fresh_per_iteration_storage() {
    for source in [
        "struct Store{items:[i64];new(){}}fn append(values:[i64],item:retain i64){values.push(item);}fn main(){let store=Store::new();append(store.items,1);append(store.items,2);}",
        "struct Store{items:[i64];new(){}}fn main(){loop{let store=Store::new();store.items.push(1);}}",
        "struct Store{items:[i64];new(){}}fn main(){let store=Store::new();let again=true;while again{store.items.push(1);again=false;}}",
    ] {
        let mut p = typed(source);
        OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    }
}

#[test]
fn stored_item_finalization_reuses_source_built_cleanup_effects_and_restitution() {
    let mut p = typed(concat!(
        "struct Item{counter:i64;new(counter:i64){self.counter=counter;}",
        "fn clean(self){self.counter+=1;}}",
        "struct Store{items:[Item];new(){}}",
        "fn prepare(counter:i64){{let store=Store::new();let item=Item::new(counter);store.items.push(item);}let restored=counter;}"
    ));
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let ownership = p.ownership().unwrap();
    let item_ty = named_type(&p, "Item");
    let prepare = p
        .symbols()
        .symbol(symbol(&p, "prepare"))
        .unwrap()
        .declaration;
    let proof = &ownership
        .bodies()
        .find(|b| b.effects.key.declaration == prepare)
        .unwrap()
        .proof;
    let counter_address = proof.entry.roots[0];
    let cleanup = ownership.effects().cleanup(item_ty).unwrap();
    assert!(proof.steps.iter().any(|row| row.source.body == *cleanup));
    let cleaned = proof
        .all_regional_actions()
        .filter(|(_, action)| action.kind == ActionKind::Clean && action.ty == item_ty)
        .map(|(_, action)| action.when.terms().to_vec())
        .collect::<Vec<_>>();
    assert_exactly_one_effect(proof, &cleaned);
    let clean_body = &ownership.body(cleanup).unwrap().proof;
    assert!(
        clean_body
            .all_regional_actions()
            .any(|(_, action)| action.kind == ActionKind::Mutate)
    );
    assert!(
        ownership
            .call_bindings()
            .any(|binding| binding.call.caller == proof.key
                && binding.call.callee == *cleanup
                && binding.callee_namespace == clean_body.identity_namespace)
    );
    assert!(
        proof
            .all_regional_actions()
            .any(|(_, action)| action.kind == ActionKind::Restore
                && action.region == counter_address)
    );
    assert!(!proof.root_returns.is_empty());
}

#[test]
fn shape_builder_reuses_resolved_fields_and_complete_nested_type_structure() {
    let p = typed("struct Inner{data:str;}struct Outer{inner:Inner;count:i64;}");
    let mut types = p.types().clone();
    let mut builder = ShapeBuilder::new(&p, &mut types);
    let shape = builder.shape(named_type(&p, "Outer")).unwrap();
    let inner = Component::Field(member(&p, "Outer", "inner"));
    let data = Component::Field(member(&p, "Inner", "data"));
    assert_eq!(shape.children.len(), 2);
    assert_eq!(shape.children[&inner].children.len(), 1);
    assert_eq!(
        shape.children[&inner].children[&data].ty,
        p.type_of_symbol(member(&p, "Inner", "data")).unwrap()
    );
    assert!(p.has_type_resolution());
}

#[test]
fn shape_builder_uses_concrete_generic_types_without_invoking_resolution() {
    let p = typed("#(type:T)struct Wrap{item:T;}fn accept(value:Wrap<str>){}");
    let sig = p.signature(symbol(&p, "accept")).unwrap();
    let concrete = sig.parameters[0].ty.type_id().unwrap();
    let mut types = p.types().clone();
    let mut builder = ShapeBuilder::new(&p, &mut types);
    let shape = builder.shape(concrete).unwrap();
    let item = shape.children[&Component::Field(member(&p, "Wrap", "item"))].ty;
    drop(builder);
    assert!(matches!(
        types.get(item),
        Some(Type::Builtin(ast::BuiltinTypeKind::Str))
    ));
}

#[test]
fn shape_builder_mirrors_alternative_payloads_using_resolved_variant_identities() {
    let p = typed("enum Choice{Some(str,i64),Empty}");
    let mut types = p.types().clone();
    let mut builder = ShapeBuilder::new(&p, &mut types);
    let shape = builder.shape(named_type(&p, "Choice")).unwrap();
    let tag = member(&p, "Choice", "Some");
    assert_eq!(shape.children.len(), 2);
    assert!(shape.children.contains_key(&Component::Alternative(tag, 0)));
    assert!(shape.children.contains_key(&Component::Alternative(tag, 1)));
}

#[test]
fn shape_builder_selects_nested_partial_fields_without_including_unselected_fields() {
    let p = typed(
        "struct Inner{first:str;second:i64;}struct Outer{inner:Inner;other:str;}fn accept(value:Outer{inner.first}){}",
    );
    let ty = p.signature(symbol(&p, "accept")).unwrap().parameters[0]
        .ty
        .type_id()
        .unwrap();
    let mut types = p.types().clone();
    let mut builder = ShapeBuilder::new(&p, &mut types);
    let shape = builder.shape(ty).unwrap();
    let inner = &shape.children[&Component::Field(member(&p, "Outer", "inner"))];
    assert_eq!(shape.children.len(), 1);
    assert_eq!(inner.children.len(), 1);
    assert!(
        inner
            .children
            .contains_key(&Component::Field(member(&p, "Inner", "first")))
    );
    let inner_type = inner.ty;
    drop(builder);
    assert!(matches!(types.get(inner_type), Some(Type::Partial { .. })));
}

#[test]
fn shape_builder_stops_recursive_graph_expansion_at_a_finite_boundary() {
    let p = typed("struct Node{next:Node;}");
    let ty = named_type(&p, "Node");
    let mut types = p.types().clone();
    let shape = ShapeBuilder::new(&p, &mut types).shape(ty).unwrap();
    assert_eq!(shape.children.len(), 1);
    let nested = &shape.children[&Component::Field(member(&p, "Node", "next"))];
    assert_eq!(nested.ty, ty);
    assert!(nested.children.is_empty());
}

#[test]
fn shape_builder_links_closure_capture_fields_to_existing_resolved_symbols() {
    let p = typed("fn capture(value:str){let action=|n:i64|{value};}");
    let closure = p
        .node_ids()
        .find(|&node| {
            p.node(node)
                .unwrap()
                .as_any()
                .is::<ast::ClosureExpression>()
        })
        .unwrap();
    let ty = p.type_of(closure).unwrap();
    let captures = super::shapes::closure_captures(&p, closure);
    assert_eq!(captures.len(), 1);
    let parameter = p.signature(symbol(&p, "capture")).unwrap().parameters[0].symbol;
    assert_eq!(captures, vec![parameter]);
    let mut types = p.types().clone();
    let shape = ShapeBuilder::new(&p, &mut types).shape(ty).unwrap();
    assert_eq!(shape.children.len(), 1);
    assert_eq!(
        shape.children[&Component::Field(parameter)].ty,
        p.type_of_symbol(parameter).unwrap()
    );
}

#[test]
fn alternative_presence_is_checked_before_payload_access_and_cleanup_is_guarded() {
    let p = typed("enum Choice{Some(str,i64),Empty}");
    let tag = member(&p, "Choice", "Some");
    let other = member(&p, "Choice", "Empty");
    let ty = named_type(&p, "Choice");
    let mut types = p.types().clone();
    let shape = ShapeBuilder::new(&p, &mut types).shape(ty).unwrap();
    let mut ids = OwnershipIdentities::new();
    let label = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(0)));
    let mut state = PathState::new(p.symbols());
    let mut engine = Engine::new(&mut ids, p.symbols(), &types);
    engine
        .apply(
            &mut state,
            &Operation::Create {
                destination: label,
                shape,
            },
        )
        .unwrap();
    let payload = Region::whole(label).component(Component::Alternative(tag, 0));
    assert!(
        engine
            .apply(
                &mut state,
                &Operation::Access {
                    source: payload.clone(),
                    write: false
                }
            )
            .is_err()
    );
    engine
        .apply(
            &mut state,
            &Operation::RestrictAlternatives {
                source: Region::whole(label),
                allowed: [tag].into(),
            },
        )
        .unwrap();
    engine
        .apply(
            &mut state,
            &Operation::Access {
                source: payload.clone(),
                write: false,
            },
        )
        .unwrap();
    let before = state.clone();
    assert_eq!(
        engine.apply(
            &mut state,
            &Operation::RestrictAlternatives {
                source: Region::whole(label),
                allowed: [other].into()
            }
        ),
        Err(ValidationError::ImpossibleAlternative)
    );
    assert_eq!(state, before);
    let result = engine
        .apply(
            &mut state,
            &Operation::Destroy {
                source: Region::whole(label),
            },
        )
        .unwrap();
    let payload_actions: Vec<_> = result
        .actions
        .iter()
        .filter(|a| !a.position.path.is_empty())
        .collect();
    assert!(!payload_actions.is_empty());
    assert!(
        payload_actions
            .iter()
            .all(|a| a.guards.iter().any(|(_, variant)| *variant == tag))
    );
}

#[test]
fn resolution_publishes_introduced_scopes_even_for_empty_blocks_and_closures() {
    let p = typed(
        "fn main(flag:bool){if flag {}else{}while flag {break;}loop{break;}let action=|n:i64|{};}",
    );
    for node in p.node_ids() {
        let value = p.node(node).unwrap();
        if value.as_any().is::<ast::Block>() {
            let opened = p.introduced_scopes(node);
            assert_eq!(opened.len(), 1);
            assert_eq!(
                p.symbols().scope(opened[0]).unwrap().parent,
                p.scope_of(node)
            );
        }
        if let Some(closure) = value.as_any().downcast_ref::<ast::ClosureExpression>() {
            let opened = p.introduced_scopes(node);
            assert_eq!(opened.len(), 1);
            assert_eq!(p.scope_of(closure.body.node_id.unwrap()), Some(opened[0]));
        }
    }
}

#[test]
fn analyzer_publishes_self_contained_proof_for_scalar_assignments_and_calls() {
    let mut p = typed("fn update(x:i64){x=42;}fn run(){let a=1;update(a);let b=a;}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let info = p.ownership().unwrap();
    assert!(p.has_ownership_validation());
    assert_eq!(info.bodies().len(), 2);
    assert!(info.bodies().any(|b| !b.proof.root_returns.is_empty()));
    assert!(
        info.bodies()
            .flat_map(|b| b.proof.all_regional_actions())
            .any(|(_, a)| a.kind == ActionKind::Mutate)
    );
}

#[test]
fn analyzer_rejects_suspended_labels_and_does_not_publish_partial_results() {
    let mut p = typed("fn bad(a:str){let b:=a;let c:=a;}");
    let errors = OwnershipAnalyzer::new().resolve(&mut p).unwrap_err();
    assert!(errors.iter().any(|e| matches!(
        e.error,
        ValidationError::Inactive(_) | ValidationError::Unavailable(_)
    )));
    assert!(!p.has_ownership_validation());
}

#[test]
fn analyzer_checks_all_branches_and_unwinds_early_returns() {
    let p = typed("fn f(flag:bool){}");
    let mut file = p.ast().clone();
    let ast::Item::Function(f) = &mut file.items[0] else {
        unreachable!()
    };
    let ast::Parameter::Whole(parameter) = &f.header.parameters[0] else {
        unreachable!()
    };
    let condition = ast::Expression::Name(ast::NameExpression {
        path: ast::Path {
            segments: vec![ast::PathSegment {
                name: parameter.name.clone(),
                type_arguments: vec![],
                syntax: f.syntax.clone(),
                node_id: None,
                scope_id: None,
                span: f.span,
            }],
            syntax: f.syntax.clone(),
            node_id: None,
            scope_id: None,
            span: f.span,
        },
        syntax: f.syntax.clone(),
        node_id: None,
        scope_id: None,
        span: f.span,
    });
    let returned = ast::Statement::Return(ast::ReturnInstruction {
        value: None,
        syntax: f.syntax.clone(),
        node_id: None,
        scope_id: None,
        span: f.span,
    });
    let mut body = f.body.clone();
    body.statements = vec![returned];
    f.body.statements = vec![ast::Statement::If(Box::new(ast::IfInstruction {
        condition: ast::Condition::Expression(condition),
        body,
        otherwise: None,
        syntax: f.syntax.clone(),
        node_id: None,
        scope_id: None,
        span: f.span,
    }))];
    let mut p = Program::new(file);
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let proof = &p.ownership().unwrap().bodies().next().unwrap().proof;
    assert_eq!(proof.root_returns.len(), 2);
    assert!(
        proof.root_returns.iter().all(|&index| proof
            .storage
            .frames(proof.events[index].point)
            .len()
            == 1)
    );
}

#[test]
fn analyzer_loop_converges_with_fresh_scoped_locals() {
    let mut p = typed("fn run(){loop{let a=1;continue;}}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let proof = &p.ownership().unwrap().bodies().next().unwrap().proof;
    assert!(proof.root_returns.is_empty());
    assert!(proof.visited < 10);
}

#[test]
fn analyzer_reuses_read_effects_and_rejects_a_mutating_helper() {
    let mut good = typed("fn inspect(x:i64){}fn run(a: read i64){inspect(a);}");
    OwnershipAnalyzer::new().resolve(&mut good).unwrap();
    let mut bad = typed("fn mutate(x:i64){x=1;}fn run(a: read i64){mutate(a);}");
    let errors = OwnershipAnalyzer::new().resolve(&mut bad).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| matches!(e.error, ValidationError::ReadOnly(_)))
    );
    assert!(errors.iter().all(|e| e.node.is_some() && e.span.is_some()));
}

#[test]
fn analyzer_acquires_each_argument_before_evaluating_the_next() {
    let p = typed("fn take(x:i64){}fn run(a:i64){take(a);}");
    let mut file = p.ast().clone();
    let ast::Item::Function(take) = &mut file.items[0] else {
        unreachable!()
    };
    let mut second = take.header.parameters[0].clone();
    let ast::Parameter::Whole(second_param) = &mut second else {
        unreachable!()
    };
    second_param.name.text = "y".into();
    take.header.parameters.push(second);
    let ast::Item::Function(run) = &mut file.items[1] else {
        unreachable!()
    };
    let ast::Statement::Expression(e) = &mut run.body.statements[0] else {
        unreachable!()
    };
    let ast::Expression::Call(c) = &mut e.expression else {
        unreachable!()
    };
    c.arguments.push(c.arguments[0].clone());
    let mut p = Program::new(file);
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    assert!(
        OwnershipAnalyzer::new()
            .resolve(&mut p)
            .unwrap_err()
            .iter()
            .any(|e| matches!(
                e.error,
                ValidationError::Inactive(_) | ValidationError::Unavailable(_)
            ))
    );
}

#[test]
fn ownership_resource_is_immutable_and_invalidated_by_upstream_changes() {
    let mut p = typed("fn run(){let a=1;}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let saved = p.clone();
    let scalar = p
        .types()
        .iter()
        .find(|(_, t)| matches!(t, Type::Builtin(ast::BuiltinTypeKind::I64)))
        .unwrap()
        .0;
    p.intern_type(Type::Tuple(vec![scalar, scalar])).unwrap();
    assert!(p.ownership().is_none());
    assert!(saved.has_ownership_validation());
    assert_eq!(saved.ownership().unwrap().bodies().len(), 1);
    let before = p.typing().clone();
    assert!(OwnershipAnalyzer::new().resolve(&mut p).is_err());
    assert_eq!(p.typing(), &before);
}

#[test]
fn analyzer_checks_each_concrete_generic_body_and_keeps_templates_uninstantiated() {
    let mut p = typed("#(type:T)fn take(x:T){}fn run(){take(1);}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let declaration = p.symbols().symbol(symbol(&p, "take")).unwrap().declaration;
    let contexts: Vec<_> = p
        .ownership()
        .unwrap()
        .bodies()
        .filter(|b| b.effects.key.declaration == declaration)
        .collect();
    assert_eq!(contexts.len(), 1);
    assert_eq!(contexts[0].effects.key.arguments.len(), 1);
}

#[test]
fn analyzer_copies_scalar_captures_at_creation_and_keeps_composite_captures_acquired() {
    let mut p = typed("fn run(a:str){let f=|n:i64|{a};}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    assert!(
        p.ownership()
            .unwrap()
            .effects()
            .iter()
            .any(|e| !e.captures.is_empty())
    );
    let mut bad = typed("fn run(a:str){let f=|n:i64|{a};let b=a;}");
    assert!(
        OwnershipAnalyzer::new()
            .resolve(&mut bad)
            .unwrap_err()
            .iter()
            .any(|e| matches!(
                e.error,
                ValidationError::Inactive(_) | ValidationError::Unavailable(_)
            ))
    );
}

#[test]
fn analyzer_registers_and_applies_clean_effects_before_destroying_fields() {
    let p = typed("struct S{a:i64;fn clean(self){}}fn run(s: retain S){}");
    let assignment = typed("fn write(a:i64){a=1;}");
    let mut file = p.ast().clone();
    let ast::Item::Function(write) = &assignment.ast().items[0] else {
        unreachable!()
    };
    let mut statement = write.body.statements[0].clone();
    let ast::Statement::Assignment(a) = &mut statement else {
        unreachable!()
    };
    let ast::Item::Struct(s) = &mut file.items[0] else {
        unreachable!()
    };
    let ast::StructMember::Field(field) = &s.members[0] else {
        unreachable!()
    };
    a.target.base = ast::OwnershipTarget::SelfValue(ast::SelfExpression {
        syntax: s.syntax.clone(),
        node_id: None,
        scope_id: None,
        span: s.span,
    });
    a.target
        .projections
        .push(ast::PlaceProjection::Field(ast::FieldProjection {
            name: field.name.clone(),
            syntax: s.syntax.clone(),
            node_id: None,
            scope_id: None,
            span: s.span,
        }));
    let ast::StructMember::Method(clean) = &mut s.members[1] else {
        unreachable!()
    };
    clean.body.statements.push(statement);
    let mut p = Program::new(file);
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let ty = named_type(&p, "S");
    assert!(p.ownership().unwrap().effects().cleanup(ty).is_some());
    let run = p.symbols().symbol(symbol(&p, "run")).unwrap().declaration;
    let proof = &p
        .ownership()
        .unwrap()
        .body(&crate::body_typer::BodyKey {
            declaration: run,
            arguments: vec![],
        })
        .unwrap()
        .proof;
    let info = p.ownership().unwrap();
    let cleanup = info.effects().cleanup(ty).unwrap();
    let call = info
        .call_bindings()
        .find(|binding| binding.call.caller.declaration == run && &binding.call.callee == cleanup)
        .unwrap();
    let checked = info.body(cleanup).unwrap();
    assert!(
        checked
            .proof
            .all_regional_actions()
            .any(|(_, a)| a.kind == ActionKind::Mutate)
    );
    assert_eq!(call.callee_namespace, checked.proof.identity_namespace);
    assert!(proof.calls[call.call.invocation].end.is_some());
    assert!(proof.cleanups.iter().any(|saved| &saved.key == cleanup));
}

#[test]
fn analyzer_uses_saved_partial_parameter_and_with_selection_types() {
    let mut p = typed(
        "struct S{a:i64;b:i64;}fn take(x:S{a}){}fn run(s:S){take(s);with(read s{a}){let n=s.a;}}",
    );
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let with = p
        .node_ids()
        .find(|&n| p.node(n).unwrap().as_any().is::<ast::PartialWithBinding>())
        .unwrap();
    assert!(p.value_types().with_view(with).is_some());
    let run = p.symbols().symbol(symbol(&p, "run")).unwrap().declaration;
    let proof = &p
        .ownership()
        .unwrap()
        .body(&crate::body_typer::BodyKey {
            declaration: run,
            arguments: vec![],
        })
        .unwrap()
        .proof;
    assert!(
        proof.root_returns.iter().all(|&index| proof
            .storage
            .frames(proof.events[index].point)
            .len()
            == 1)
    );
}

#[test]
fn analyzer_lowers_range_loops_and_match_through_shared_exit_edges() {
    let mut p = typed("fn take(n:u8){}fn main(){for item in 0..10{take(item);}}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    assert!(
        p.ownership()
            .unwrap()
            .bodies()
            .next()
            .unwrap()
            .proof
            .root_returns
            .len()
            > 0
    );
}

#[test]
fn rebinding_a_parent_binding_keeps_its_lifetime_after_the_inner_scope_ends() {
    let mut p = typed("fn run(){let a=\"a\";{a=\"b\";}let c=a;}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    assert!(p.has_ownership_validation());
}

#[test]
fn analyzer_lowers_exhaustive_enum_match_with_saved_variant_links() {
    let mut p = typed(
        "enum Choice{Some(u8),None}fn run(value:Choice){match value{Choice::Some(item)=>{},Choice::None=>{}}}",
    );
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let run = p.symbols().symbol(symbol(&p, "run")).unwrap().declaration;
    assert_eq!(
        p.ownership()
            .unwrap()
            .body(&crate::body_typer::BodyKey {
                declaration: run,
                arguments: vec![]
            })
            .unwrap()
            .proof
            .root_returns
            .len(),
        1
    );
    let body = p
        .ownership()
        .unwrap()
        .bodies()
        .find(|b| b.effects.key.declaration == run)
        .unwrap();
    assert!(body.proof.steps.iter().any(|row| {
        row.edges
            .iter()
            .map(|(_, target, _)| target)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            == 2
    }));
}

#[test]
fn analyzer_constructs_enum_values_and_extracts_question_and_let_payloads() {
    let mut p = typed(
        "enum Maybe{Some(i64),#(?)None}fn get()Maybe{return Maybe::Some(1);}fn run(){if let n=get(){let v=n;}}",
    );
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let condition = p
        .node_ids()
        .find(|&n| p.node(n).unwrap().as_any().is::<ast::LetCondition>())
        .unwrap();
    assert!(p.value_types().question(condition).is_some());
    let mut q = typed(
        "enum Maybe{Some(i64),#(?)None}fn get()Maybe{return Maybe::Some(1);}fn run()Maybe{let n=get()?;return get();}",
    );
    OwnershipAnalyzer::new().resolve(&mut q).unwrap();
}

#[test]
fn analyzer_invokes_a_closure_without_recreating_its_captures() {
    let mut p = typed("fn run(){let a=1;let f=|n:i64|{a=2;};f(0);f(0);let b=a;}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let run = p.symbols().symbol(symbol(&p, "run")).unwrap().declaration;
    let proof = &p
        .ownership()
        .unwrap()
        .body(&crate::body_typer::BodyKey {
            declaration: run,
            arguments: vec![],
        })
        .unwrap()
        .proof;
    assert_eq!(proof.root_returns.len(), 1);
    let capture_ty = p
        .ownership()
        .unwrap()
        .effects()
        .iter()
        .find(|e| !e.captures.is_empty())
        .unwrap();
    let descriptor = &capture_ty.parameters.iter().find(|p| p.descriptor).unwrap();
    assert_eq!(
        p.ownership()
            .unwrap()
            .shapes()
            .get(descriptor.ty)
            .unwrap()
            .children
            .len(),
        1
    );
}

#[test]
fn a_surviving_capture_bypasses_an_ending_descriptor_without_erasing_external_debt() {
    let p = typed("fn run(value:str){let f=|n:i64|{value};}");
    let descriptor = p
        .node_ids()
        .find(|&n| p.node(n).unwrap().as_any().is::<ast::ClosureExpression>())
        .unwrap();
    let descriptor_ty = p.type_of(descriptor).unwrap();
    let capture = super::shapes::closure_captures(&p, descriptor)[0];
    let text = p.type_of_symbol(capture).unwrap();
    let run = p.symbols().symbol(symbol(&p, "run")).unwrap().declaration;
    let scope = p.introduced_scopes(run)[0];
    let mut ids = OwnershipIdentities::new();
    let mut path = PathState::new(p.symbols());
    let external = ids.fresh_label(LabelOrigin::Binding(capture));
    let stored = ids.fresh_label(LabelOrigin::Temporary(descriptor));
    let held = ids.fresh_label(LabelOrigin::Temporary(descriptor));
    let result = ids.fresh_label(LabelOrigin::Temporary(descriptor));
    let returned = ids.fresh_label(LabelOrigin::Temporary(descriptor));
    let mut engine = Engine::new(&mut ids, p.symbols(), p.types());
    let origin = engine
        .apply(
            &mut path,
            &Operation::Create {
                destination: external,
                shape: ValueShape::leaf(text),
            },
        )
        .unwrap()
        .value
        .unwrap();
    engine
        .apply(&mut path, &Operation::EnterScope(scope))
        .unwrap();
    engine
        .apply(
            &mut path,
            &Operation::Transfer {
                source: Region::whole(external),
                destination: held,
                contract: crate::types::ParameterContract {
                    send: false,
                    retain: false,
                    read: false,
                },
            },
        )
        .unwrap();
    engine
        .apply(
            &mut path,
            &Operation::Compose {
                destination: stored,
                ty: descriptor_ty,
                components: std::collections::BTreeMap::from([(
                    Component::Field(capture),
                    Region::whole(held),
                )]),
            },
        )
        .unwrap();
    engine
        .apply(
            &mut path,
            &Operation::Transfer {
                source: Region::whole(stored).component(Component::Field(capture)),
                destination: result,
                contract: crate::types::ParameterContract {
                    send: false,
                    retain: false,
                    read: false,
                },
            },
        )
        .unwrap();
    engine
        .exit_scope(
            &mut path,
            &[Survivor {
                source: Region::whole(result),
                destination: returned,
            }],
        )
        .unwrap();
    assert_eq!(path.obligations().len(), 1);
    assert_eq!(path.obligations()[0].target.position, origin);
    engine
        .apply(
            &mut path,
            &Operation::Finalize {
                source: Region::whole(returned),
            },
        )
        .unwrap();
    engine
        .apply(
            &mut path,
            &Operation::Access {
                source: Region::whole(external),
                write: false,
            },
        )
        .unwrap();
}

#[test]
fn uninstantiated_generic_templates_do_not_get_a_fictitious_ownership_proof() {
    let mut p = typed("#(type:T)struct S{fn unused(){}}#(type:U)fn unused(value:U){}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    assert_eq!(p.ownership().unwrap().bodies().len(), 0);
}

#[test]
fn bound_method_values_keep_their_captured_receiver_until_the_descriptor_ends() {
    let mut p = typed(
        "struct S{fn get(self: read)i64{return 1;}}fn run(value:S){let f=value.get;let n=f();}",
    );
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    assert!(p.has_ownership_validation());
}

#[test]
fn recursive_regions_are_opaque_and_never_treated_as_empty_during_finalization() {
    let mut borrowed = typed("struct Node{next:Node;}fn take(value:Node){}");
    OwnershipAnalyzer::new().resolve(&mut borrowed).unwrap();
    let shape = borrowed
        .ownership()
        .unwrap()
        .shapes()
        .get(named_type(&borrowed, "Node"))
        .unwrap();
    assert!(shape.children.values().next().unwrap().opaque);
    let mut owned = typed("struct Node{next:Node;}fn take(value: retain Node){}");
    OwnershipAnalyzer::new().resolve(&mut owned).unwrap();
    let info = owned.ownership().unwrap();
    assert!(
        info.effects()
            .finalizer(named_type(&owned, "Node"))
            .unwrap()
            .proved
    );
    assert!(
        info.bodies()
            .flat_map(|b| b.proof.all_regional_actions())
            .any(|(_, a)| a.kind == ActionKind::FinalizeRecursive)
    );
}

#[test]
fn nonreturning_recursion_and_unused_constants_have_complete_contracts() {
    let mut recursive = typed("fn recurse(value:i64){recurse(value);}");
    OwnershipAnalyzer::new().resolve(&mut recursive).unwrap();
    assert!(
        recursive
            .ownership()
            .unwrap()
            .bodies()
            .all(|body| body.proof.root_returns.is_empty())
    );
    let mut constant = typed("const COUNT:i64=1;");
    OwnershipAnalyzer::new().resolve(&mut constant).unwrap();
    assert!(constant.has_ownership_validation());
}

#[test]
fn assignment_revision_integrates_permanent_and_temporary_bindings() {
    let mut p = typed("fn run(){let a=\"a\";let b=a;{let c:=b;}let d=b;}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let proof = &p.ownership().unwrap().bodies().next().unwrap().proof;
    assert!(
        proof
            .all_regional_actions()
            .any(|(_, a)| a.kind == ActionKind::Retain)
    );
    let mut moved = typed("fn run(){let a=\"a\";let b=a;let c:=a;}");
    assert!(
        OwnershipAnalyzer::new()
            .resolve(&mut moved)
            .unwrap_err()
            .iter()
            .any(|e| matches!(
                e.error,
                ValidationError::Inactive(_) | ValidationError::Unavailable(_)
            ))
    );
}

#[test]
fn temporary_scalar_binding_acquires_and_restores_while_scalar_assignment_keeps_copying() {
    let mut p = typed("fn run(){let a=1;{let b:=a;b=2;}let c=a;}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let proof = &p.ownership().unwrap().bodies().next().unwrap().proof;
    assert!(
        proof
            .all_regional_actions()
            .any(|(_, a)| a.kind == ActionKind::Restore)
    );
    let mut masked = typed("fn run(){let a=1;let b:=a;let c=a;}");
    assert!(
        OwnershipAnalyzer::new()
            .resolve(&mut masked)
            .unwrap_err()
            .iter()
            .any(|e| matches!(
                e.error,
                ValidationError::Inactive(_) | ValidationError::Unavailable(_)
            ))
    );
}

#[test]
fn temporary_assignment_rejects_initialized_bindings_and_fields_using_position_state() {
    for source in [
        "fn run(){let a=1;let b=2;b:=a;}",
        "struct S{data:i64;}fn run(value:S){value.data:=1;}",
    ] {
        let mut p = typed(source);
        assert!(
            OwnershipAnalyzer::new()
                .resolve(&mut p)
                .unwrap_err()
                .iter()
                .any(|e| matches!(
                    e.error,
                    ValidationError::DestinationState {
                        state: PositionState::Initialized,
                        ..
                    }
                )),
            "{source}"
        );
    }
}

#[test]
fn temporary_initialization_rejects_fresh_expressions_without_a_restitution_origin() {
    for source in [
        "fn run(){let a:=1;}",
        "fn make()str{return \"fresh\";}fn run(){let a:=make();}",
    ] {
        let mut p = typed(source);
        assert!(
            OwnershipAnalyzer::new()
                .resolve(&mut p)
                .unwrap_err()
                .iter()
                .any(|e| matches!(e.error, ValidationError::NoRestitutionOrigin(_))),
            "{source}"
        );
    }
}

#[test]
fn permanent_binding_from_a_returned_acquisition_preserves_its_obligation() {
    let mut p = typed(
        "fn identity(value:str)str #(return: value) {return value;}fn run(value:str){let result=identity(value);}",
    );
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let run = p.symbols().symbol(symbol(&p, "run")).unwrap().declaration;
    let proof = &p
        .ownership()
        .unwrap()
        .body(&crate::body_typer::BodyKey {
            declaration: run,
            arguments: vec![],
        })
        .unwrap()
        .proof;
    assert!(
        proof
            .storage
            .exits
            .iter()
            .all(|exit| proof.restitution_facts_at(exit.point).unwrap().is_empty())
    );
    let mut masked = typed(
        "fn identity(value:str)str #(return: value) {return value;}fn run(value:str){let result=identity(value);let other:=value;}",
    );
    assert!(
        OwnershipAnalyzer::new()
            .resolve(&mut masked)
            .unwrap_err()
            .iter()
            .any(|e| matches!(
                e.error,
                ValidationError::Inactive(_) | ValidationError::Unavailable(_)
            ))
    );
}

#[test]
fn ordinary_arguments_remain_temporarily_acquired_under_the_assignment_revision() {
    let mut p = typed("fn change(value:i64){value=2;}fn run(){let a=1;change(a);let b=a;}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let change = p
        .symbols()
        .symbol(symbol(&p, "change"))
        .unwrap()
        .declaration;
    assert!(
        p.ownership()
            .unwrap()
            .body(&crate::body_typer::BodyKey {
                declaration: change,
                arguments: vec![]
            })
            .unwrap()
            .proof
            .all_regional_actions()
            .any(|(_, a)| a.kind == ActionKind::Mutate)
    );
}

#[test]
fn tuple_initialization_moves_the_whole_wrapper_and_temporary_destructuring_restores_it() {
    let mut p = typed("fn run(){let pair=(1,2);{let (a,b):=pair;a=3;}let (c,d)=pair;}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let mut fresh = typed("fn run(){let (a,b):=(1,2);}");
    assert!(
        OwnershipAnalyzer::new()
            .resolve(&mut fresh)
            .unwrap_err()
            .iter()
            .any(|e| matches!(e.error, ValidationError::NoRestitutionOrigin(_)))
    );
}

fn indexed_assignment_program(operator: ast::AssignmentOperatorKind, computed: bool) -> Program {
    // Compose parsed components to keep this test independent of the existing
    // self-field expression grammar ambiguity. Resolver/type analysis still run.
    let mut file = parsed(
        "struct Items{data:str;fn index(self,position:usize)str #(return:self.data){return \"old\";}}fn run(items:Items){items[0]=\"new\";}",
    );
    let ast::Item::Struct(s) = &mut file.items[0] else {
        unreachable!()
    };
    let ast::StructMember::Field(field) = &s.members[0] else {
        unreachable!()
    };
    let name = field.name.clone();
    let ast::StructMember::Method(method) = &mut s.members[1] else {
        unreachable!()
    };
    if !computed {
        let ast::Statement::Return(ret) = &mut method.body.statements[0] else {
            unreachable!()
        };
        ret.value = Some(ast::Expression::FieldAccess(ast::FieldAccessExpression {
            receiver: Box::new(ast::Expression::SelfValue(ast::SelfExpression {
                syntax: method.syntax.clone(),
                span: method.span,
                node_id: None,
                scope_id: None,
            })),
            field: name,
            type_arguments: vec![],
            syntax: method.syntax.clone(),
            span: method.span,
            node_id: None,
            scope_id: None,
        }));
    }
    let ast::Item::Function(run) = &mut file.items[1] else {
        unreachable!()
    };
    let ast::Statement::Assignment(assignment) = &mut run.body.statements[0] else {
        unreachable!()
    };
    assignment.operator.kind = operator;
    let mut p = Program::new(file);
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
fn indexed_composite_assignment_uses_the_returned_place_origin() {
    let mut p = indexed_assignment_program(ast::AssignmentOperatorKind::Assign, false);
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let data = Component::Field(member(&p, "Items", "data"));
    let run = p.symbols().symbol(symbol(&p, "run")).unwrap().declaration;
    let proof = &p
        .ownership()
        .unwrap()
        .body(&crate::body_typer::BodyKey {
            declaration: run,
            arguments: vec![],
        })
        .unwrap()
        .proof;
    assert!(
        proof
            .all_regional_actions()
            .any(|(_, a)| a.kind == ActionKind::Rebind && a.position.path == vec![data])
    );
    let mut temporary = indexed_assignment_program(ast::AssignmentOperatorKind::Temporary, false);
    assert!(
        OwnershipAnalyzer::new()
            .resolve(&mut temporary)
            .unwrap_err()
            .iter()
            .any(|e| matches!(
                e.error,
                ValidationError::DestinationState {
                    state: PositionState::Initialized,
                    ..
                }
            ))
    );
    let mut computed = indexed_assignment_program(ast::AssignmentOperatorKind::Assign, true);
    let errors = OwnershipAnalyzer::new().resolve(&mut computed).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| matches!(e.error, ValidationError::NotAssignmentPlace(_))),
        "{errors:?}"
    );
}

#[test]
fn partial_sources_require_temporary_assignment_and_named_loans_cannot_be_retained() {
    let mut temporary = typed("struct S{data:str;}fn run(value:S){let piece:=value.data;}");
    OwnershipAnalyzer::new().resolve(&mut temporary).unwrap();
    let mut permanent = typed("struct S{data:str;}fn run(value:S){let piece=value.data;}");
    assert!(
        OwnershipAnalyzer::new()
            .resolve(&mut permanent)
            .unwrap_err()
            .iter()
            .any(|e| matches!(e.error, ValidationError::PartialRetain(_)))
    );
    let mut named_loan = typed("fn run(value:str){let borrowed:=value;let owned=borrowed;}");
    assert!(
        OwnershipAnalyzer::new()
            .resolve(&mut named_loan)
            .unwrap_err()
            .iter()
            .any(|e| matches!(e.error, ValidationError::ExistingObligation(_)))
    );
}

#[test]
fn concrete_generic_initialization_keeps_the_operator_and_concrete_type() {
    let mut p = typed("#(type:T)fn take(value:T){let temporary:=value;}fn run(){let n=1;take(n);}");
    let context = p.body_types().contexts().next().unwrap();
    let declaration = p
        .node_ids()
        .find(|&n| {
            p.node(n).unwrap().as_any().is::<ast::VariableDeclaration>()
                && context.values.initialization(n).is_some()
        })
        .unwrap();
    let initialization = context.values.initialization(declaration).unwrap();
    assert_eq!(
        initialization.operator,
        ast::AssignmentOperatorKind::Temporary
    );
    assert_eq!(
        Some(initialization.ty),
        context.type_of(initialization.value)
    );
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
}

#[test]
fn a_stored_capture_remains_an_existing_origin_for_temporary_assignment() {
    let mut p = typed("fn run(){let a=1;let f=|n:i64|{let t:=a;t=2;};f(0);}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
}

#[test]
fn constant_operands_remain_read_only_across_calls_and_returns() {
    for source in [
        "const TEXT:str=\"text\";fn inspect(x:str){let equal=x==\"text\";}fn run(){inspect(TEXT);inspect(TEXT);}",
        "const TEXT:str=\"text\";fn identity(x:str)str #(return: x) {return x;}fn run(){let equal=identity(TEXT)==\"text\";}",
        "const COUNT:i64=1;fn run(){let n=COUNT;let next=COUNT+1;}",
        "const TEXT:str=\"text\";fn materialize(data: read str)str{return \"owned\";}fn run(){let owned=materialize(TEXT);}",
        "const COUNT:i64=1;fn get()i64{return COUNT;}fn run(){let n=get();}",
        "const COUNT:i64=1;fn get()i64{return COUNT;}fn mutate(n:i64){n=2;}fn run(){mutate(get());}",
    ] {
        let mut p = typed_constant_fixture(source);
        OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    }
    for source in [
        "const TEXT:str=\"text\";fn run(){let text=TEXT;}",
        "const TEXT:str=\"text\";fn identity(x:str)str #(return: x) {return x;}fn run(){let text=identity(TEXT);}",
        "const TEXT:str=\"text\";fn mutate(x:str){x=\"changed\";}fn run(){mutate(TEXT);}",
        "const TEXT:str=\"text\";fn consume(x: retain str){}fn run(){consume(TEXT);}",
        "const COUNT:i64=1;fn mutate(x:i64){x=2;}fn run(){mutate(COUNT);}",
        "const COUNT:i64=1;fn run(){let n:=COUNT;}",
    ] {
        let mut p = typed_constant_fixture(source);
        let errors = OwnershipAnalyzer::new().resolve(&mut p).unwrap_err();
        assert!(
            errors.iter().any(|e| matches!(
                e.error,
                ValidationError::ConstantAssignment(_) | ValidationError::ConstantReadOnly(_)
            )),
            "{source}: {errors:?}"
        );
        assert!(!p.has_ownership_validation());
    }
}

// Whole-file constant references currently overlap NAME/CONST_NAME in the
// grammar. Keep the fixture AST explicit, as the expression typing tests do.
fn typed_constant_fixture(source: &str) -> Program {
    let source = source
        .replace("TEXT", "text")
        .replace("COUNT", "count")
        .replace("const text:", "const TEXT:")
        .replace("const count:", "const COUNT:");
    let mut file = parsed(&source);
    for item in &mut file.items {
        if let ast::Item::Constant(c) = item {
            c.header.name.text = c.header.name.text.to_lowercase();
        }
    }
    let mut p = Program::new(file);
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    p
}

fn recursive_file(swapped: bool) -> ast::SourceFile {
    let mut file = parsed("fn choose(a:str)str #(return: a | b) {return a;}");
    let mut branch = parsed("fn f(flag:bool){if flag {}}");
    let ast::Item::Function(branch_fn) = &mut branch.items[0] else {
        panic!()
    };
    let mut if_statement = branch_fn.body.statements.remove(0);
    let ast::Item::Function(choose) = &mut file.items[0] else {
        panic!()
    };
    let mut second = choose.header.parameters[0].clone();
    let ast::Parameter::Whole(second_named) = &mut second else {
        panic!()
    };
    second_named.name.text = "b".into();
    choose.header.parameters.push(second);
    choose
        .header
        .parameters
        .insert(0, branch_fn.header.parameters[0].clone());
    let base_return = choose.body.statements[0].clone();
    let ast::Statement::If(if_instruction) = &mut if_statement else {
        panic!()
    };
    if_instruction.body.statements.push(base_return);
    choose.body.statements.insert(0, if_statement);
    let ast::Statement::Return(ret) = &mut choose.body.statements[1] else {
        panic!()
    };
    ret.value = Some(ownership_expression(
        "call",
        if swapped {
            "choose(flag,b,a)"
        } else {
            "choose(flag,a,b)"
        },
    ));
    file
}
fn recursive_fixture(swapped: bool) -> Program {
    typed_ownership_file(recursive_file(swapped))
}
fn typed_ownership_file(file: ast::SourceFile) -> Program {
    let mut p = Program::new(file);
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    p
}
fn ownership_expression(root: &str, source: &str) -> ast::Expression {
    let mut grammar = crate::grammar::Parser::new(include_str!("../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut source = crate::cst::consumer::Source::new(source);
    let cst = crate::cst::consumer::Parser::new(grammar.grammar, &mut source)
        .parse_production(root)
        .unwrap();
    ast::Builder::new().expression(&cst).unwrap()
}
#[test]
fn recursive_contracts_reach_both_return_origins_without_a_depth_bound() {
    let mut file = recursive_file(true);
    // The recursive branch must be able to reach the base case. Passing the
    // unchanged false flag would make that continuation nonreturning.
    let ast::Item::Function(choose) = &mut file.items[0] else {
        panic!()
    };
    let ast::Statement::Return(ret) = &mut choose.body.statements[1] else {
        panic!()
    };
    ret.value = Some(ownership_expression("call", "choose(true,b,a)"));
    let mut p = typed_ownership_file(file);
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let info = p.ownership().unwrap();
    let contract = info
        .effects()
        .iter()
        .filter_map(|code| info.effects().contract(&code.key))
        .find(|c| c.recursive)
        .unwrap();
    assert!(contract.proved);
    assert!(contract.return_sites().len() >= 2);
    let body = info
        .bodies()
        .find(|b| info.effects().contract(&b.effects.key).unwrap().recursive)
        .unwrap();
    let origins = returned_input_origins(&body.proof);
    assert_eq!(origins, std::collections::BTreeSet::from([1, 2]));
}

#[test]
fn indirect_recursive_contracts_validate_nonreturning_input_restrictions() {
    let mut p = typed(
        "fn first(a:i64){second(a);}fn second(a:i64){a=2;first(a);}fn run(a: read i64){first(a);}",
    );
    assert!(OwnershipAnalyzer::new().resolve(&mut p).is_err());
    let mut p = typed("fn recur(a:str){recur(a);}fn run(a: read str){recur(a);}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
}

#[test]
fn generated_finalizers_cover_mutual_recursion_and_recursive_enum_payloads() {
    for source in [
        "struct First{next:Second;}struct Second{next:First;}fn destroy(first: retain First){}",
        "enum List{End,Next(List)}fn destroy(list: retain List){}",
        "struct Node{next:Node;fn clean(self){}}fn destroy(value: retain Node){}",
        "#(type:T)struct Node{next:Node<T>;fn clean(self){}}fn destroy(value: retain Node<i64>){}",
    ] {
        let mut p = typed(source);
        OwnershipAnalyzer::new().resolve(&mut p).unwrap();
        let info = p.ownership().unwrap();
        for (ty, _) in info.shapes().iter() {
            assert!(
                info.effects().finalizer(ty).is_some_and(|f| f.proved),
                "{source}: {ty:?}"
            );
        }
    }
    let mut recursive_clean = recursive_clean_fixture(false);
    OwnershipAnalyzer::new()
        .resolve(&mut recursive_clean)
        .unwrap();
    let mut invalid = recursive_clean_fixture(true);
    assert!(OwnershipAnalyzer::new().resolve(&mut invalid).is_err());
    assert!(!invalid.has_ownership_validation());
}

fn recursive_clean_fixture(invalid: bool) -> Program {
    let mut file =
        parsed("struct Node{next:Node;fn clean(self){}}fn destroy(value: retain Node){}");
    let ast::Item::Struct(owner) = &mut file.items[0] else {
        panic!()
    };
    let ast::StructMember::Method(method) = &mut owner.members[1] else {
        panic!()
    };
    let this = ast::Expression::SelfValue(ast::SelfExpression {
        syntax: method.syntax.clone(),
        span: method.span,
        node_id: None,
        scope_id: None,
    });
    let mut template = parsed(if invalid {
        "fn f(){let stolen=value;}"
    } else {
        "fn f(){value.clean();}"
    });
    let ast::Item::Function(template) = &mut template.items[0] else {
        panic!()
    };
    let mut statement = template.body.statements.remove(0);
    if let ast::Statement::Variable(v) = &mut statement {
        v.initializer = this;
    } else if let ast::Statement::Expression(e) = &mut statement {
        let ast::Expression::Call(c) = &mut e.expression else {
            panic!()
        };
        let ast::Expression::FieldAccess(f) = c.callee.as_mut() else {
            panic!()
        };
        f.receiver = Box::new(this);
    }
    method.body.statements.push(statement);
    let mut p = Program::new(file);
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    p
}

#[test]
fn recursive_return_loans_reject_invalid_caller_and_callee_continuations() {
    for inside_callee in [false, true] {
        let mut file = recursive_file(true);
        let mut extra = parsed(
            "fn run(flag:bool){let a=\"a\";let b=\"b\";let result=\"placeholder\";let misuse:=a;}",
        );
        let ast::Item::Function(run) = &mut extra.items[0] else {
            panic!()
        };
        let ast::Statement::Variable(v) = &mut run.body.statements[2] else {
            panic!()
        };
        v.initializer = ownership_expression("call", "choose(flag,a,b)");
        if inside_callee {
            let ast::Item::Function(choose) = &mut file.items[0] else {
                panic!()
            };
            let ret = choose.body.statements.pop().unwrap();
            // Hold the recursive result, then attempt to acquire a suspended input.
            let mut continuation = run.body.statements[2..].to_vec();
            let ast::Statement::Variable(v) = &mut continuation[0] else {
                panic!()
            };
            v.initializer = ownership_expression("call", "choose(true,a,b)");
            choose.body.statements.extend(continuation);
            let mut ret = ret;
            let ast::Statement::Return(ret_value) = &mut ret else {
                panic!()
            };
            ret_value.value = Some(ownership_expression("NAME", "result"));
            choose.body.statements.push(ret);
        } else {
            file.items.append(&mut extra.items);
        }
        let mut p = typed_ownership_file(file);
        assert!(
            OwnershipAnalyzer::new().resolve(&mut p).is_err(),
            "inside_callee={inside_callee}"
        );
        assert!(!p.has_ownership_validation());
    }
}

#[test]
fn indirectly_recursive_returns_discharge_the_entire_cycle() {
    let mut file = recursive_file(false);
    let ast::Item::Function(first) = &mut file.items[0] else {
        panic!()
    };
    let mut second = first.clone();
    second.header.name.text = "second".into();
    second.body.statements.remove(0);
    let ast::Statement::Return(ret) = &mut first.body.statements[1] else {
        panic!()
    };
    ret.value = Some(ownership_expression("call", "second(flag,a,b)"));
    file.items.push(ast::Item::Function(second));
    let mut p = typed_ownership_file(file);
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let info = p.ownership().unwrap();
    assert_eq!(
        info.effects()
            .iter()
            .filter(|c| info.effects().contract(&c.key).unwrap().recursive)
            .count(),
        2
    );
    assert!(info.bodies().all(|b| !b.proof.root_returns.is_empty()));
}

#[test]
fn default_closure_capture_restitutes_before_reacquisition() {
    let mut p = typed("fn run(value:str){{let action=|n:i64|{value};}let reacquired:=value;}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    assert!(p.has_ownership_validation());
}

#[test]
fn synchronization_annotations_cannot_publish_an_unproved_ownership_certificate() {
    for source in [
        "#(lock)struct Guard{}",
        "#(type:T)#(lock)struct Guard{value:T;}",
        "struct Guard{#(lock:on=value)fn inspect(self,value:str){}}",
        "struct Guard{#(lock:on=value,through_result=true)fn inspect(self,value:str){}}",
        "struct Guard{#(lock:on=value)fn inspect(value:str){}}",
    ] {
        let mut p = typed(source);
        let before = p.clone();
        let errors = OwnershipAnalyzer::new().resolve(&mut p).unwrap_err();
        assert_eq!(p.ast(), before.ast());
        assert_eq!(p.typing(), before.typing());
        assert!(!p.has_ownership_validation());
        assert_eq!(errors.len(), 1, "{source}: {errors:?}");
        let error = &errors[0];
        assert!(
            matches!(&error.error, ValidationError::ImplementationGap(message)
            if message.contains("synchronization")),
            "{source}: {error:?}"
        );
        let annotation = p.node(error.node.unwrap()).unwrap();
        assert!(
            annotation.as_any().is::<ast::LockAnnotation>()
                || annotation.as_any().is::<ast::LockOnAnnotation>()
        );
        assert_eq!(error.span, Some(annotation.span()));
    }
}

#[test]
fn synchronization_annotations_in_block_metadata_use_the_same_support_check() {
    let mut grammar = crate::grammar::Parser::new(include_str!("../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut source = crate::cst::consumer::Source::new("#(lock)");
    let syntax = crate::cst::consumer::Parser::new(grammar.grammar, &mut source)
        .parse_production("LOCK_ANNOTATION")
        .unwrap();
    let mut file = parsed("fn run(){}");
    let ast::Item::Function(run) = &mut file.items[0] else {
        panic!()
    };
    run.body
        .annotations
        .push(ast::Builder::new().annotation(&syntax).unwrap());
    let mut p = typed_ownership_file(file);
    let errors = OwnershipAnalyzer::new().resolve(&mut p).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert!(
        p.node(errors[0].node.unwrap())
            .unwrap()
            .as_any()
            .is::<ast::LockAnnotation>()
    );
    assert!(!p.has_ownership_validation());
}

#[test]
fn unsupported_effect_checks_follow_the_saved_target_selection() {
    use crate::program::{Architecture, OperatingSystem, Target};
    // Isolate validation from conditional-terminal parsing. The resolver still
    // selects the target and publishes the active/inactive component IDs.
    let span = ast::Span::default();
    let syntax = crate::cst::Node::from_tree("conditional_package_section", vec![], span);
    let mut file = parsed("fn run(){}");
    file.items
        .push(ast::Item::Conditional(ast::ConditionalPackageSection {
            condition: ast::ConditionalAnnotation {
                condition: ast::SystemCondition::Comparison(ast::SystemComparison {
                    property: ast::SystemProperty::Os,
                    operator: ast::SystemEquality::Equal,
                    value: ast::SystemValue::Windows,
                    syntax: syntax.clone(),
                    node_id: None,
                    scope_id: None,
                    span,
                }),
                syntax: syntax.clone(),
                node_id: None,
                scope_id: None,
                span,
            },
            items: parsed("#(lock)struct Guard{}").items,
            syntax,
            node_id: None,
            scope_id: None,
            span,
        }));
    let mut p = Program::new(file);
    for (os, accepted) in [
        (OperatingSystem::Linux, true),
        (OperatingSystem::Windows, false),
    ] {
        p.set_target(Target {
            os,
            arch: Architecture::X86_64,
        });
        crate::resolver::Resolver::new().resolve(&mut p).unwrap();
        crate::type_analysis::TypeAnalyzer::new()
            .resolve(&mut p)
            .unwrap();
        let before = p.typing().clone();
        let verdict = OwnershipAnalyzer::new().resolve(&mut p);
        assert_eq!(verdict.is_ok(), accepted, "{os:?}: {verdict:?}");
        assert_eq!(p.has_ownership_validation(), accepted);
        if !accepted {
            assert_eq!(p.typing(), &before);
            let errors = verdict.unwrap_err();
            assert_eq!(errors.len(), 1);
            assert_eq!(p.is_active(errors[0].node.unwrap()), Some(true));
        }
    }
}

#[test]
fn bracket_range_calls_reuse_acquisition_order_read_and_restitution_contracts() {
    let source = "struct Data{value:i64;fn range(self,start:i64,end:i64)i64 #(return:self.value){return self.value;}}fn read(data:Data) {let value=data[0..1];let again=data[1..2];}";
    let mut p = typed(source);
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    for pieces in [
        vec![
            "struct Data{value:i64;fn range(self,start:i64,end:i64)i64 #(return:self.value){return self.value;}}",
            "fn inspect(data:Data)i64{return 1;}",
            "fn read(data:Data){let value=data[0..inspect(data)];}",
        ],
        vec![
            "struct Data{value:i64;fn range(self,start:i64,end:i64)i64 #(return:self.value){self.value+=1;return self.value;}}",
            "fn read(data:read Data){let value=data[0..1];}",
        ],
        vec![
            "struct Data{value:i64;fn range(self,start:i64,end:i64)i64 #(return:self.value){return self.value;}}",
            "fn read(data:Data){let n=1;let value=data[n..n];}",
        ],
    ] {
        let mut source = parsed(pieces[0]);
        for piece in &pieces[1..] {
            source.items.extend(parsed(piece).items);
        }
        let mut p = typed_ownership_file(source);
        assert!(p.ownership().is_none());
        assert!(
            OwnershipAnalyzer::new().resolve(&mut p).is_err(),
            "{pieces:?}"
        );
        assert!(p.ownership().is_none());
    }
}

#[test]
fn byte_range_intrinsic_uses_shared_selection_and_restitution_operations() {
    let mut p = typed("fn slice(bytes:[u8])[u8] #(return:bytes){return bytes[1..3];}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let effects = p.ownership().unwrap().bodies().next().unwrap();
    assert!(
        effects
            .effects
            .graph
            .blocks
            .iter()
            .flat_map(|b| &b.instructions)
            .any(|i| matches!(i.instruction, FlowInstruction::ByteRange { .. }))
    );
    for text in [
        "fn read(bytes:[u8]){let a:=bytes[1..3];let b:=bytes[3..5];}",
        "fn read(bytes:[u8]){let empty:=bytes[2..2];let a:=bytes[1..3];}",
    ] {
        let mut p = typed(text);
        OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    }
    let mut p = typed("fn read(bytes:[u8]){let a:=bytes[1..4];let b:=bytes[3..5];}");
    assert!(OwnershipAnalyzer::new().resolve(&mut p).is_err());
}

#[test]
fn completed_contract_witnesses_cover_exact_nested_prefixes_without_losing_effects() {
    let mut p = typed(
        "fn leaf(value:i64){value+=1;}fn middle(value:i64){leaf(value);}fn outer(value:i64){middle(value);}fn main(){let value=0;outer(value);}",
    );
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let info = p.ownership().unwrap();
    for code in info.effects().iter() {
        let contract = info.effects().contract(&code.key).unwrap();
        assert_eq!(contract.return_sites().len(), 1);
        assert_eq!(contract.checked_prefixes().len(), 0);
        if !code.parameters.is_empty() {
            assert!(!contract.writes.is_empty());
        }
    }
    let mut invalid =
        typed("fn forever(value:i64){loop{value+=1;}}fn inspect(value:read i64){forever(value);}");
    assert!(OwnershipAnalyzer::new().resolve(&mut invalid).is_err());
}

#[test]
fn sequence_queries_are_saved_read_calls_with_independent_scalar_results() {
    let mut p = typed_array(
        "fn query(data:read [u8])usize{let length=data.len();let capacity=data.capacity();return length;}",
    );
    let count = p
        .call_types()
        .resolved()
        .filter(|call| p.call_types().sequence_query(call.node_id).is_some())
        .count();
    assert_eq!(count, 2);
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let body = p.ownership().unwrap().bodies().next().unwrap();
    assert_eq!(
        body.effects
            .graph
            .blocks
            .iter()
            .flat_map(|b| &b.instructions)
            .filter(|i| matches!(i.instruction, FlowInstruction::SequenceQuery { .. }))
            .count(),
        2
    );
    assert!(
        body.proof
            .all_regional_actions()
            .all(|(_, a)| a.kind != ActionKind::Mutate)
    );
    for source in [
        "fn query(data:[u8]){data.len(1);}",
        "fn query(data:[u8]){data.capacity(1);}",
        "fn query(data:[u8]){let callable=data.len;}",
    ] {
        let mut p = Program::new(parsed(source));
        crate::resolver::Resolver::new().resolve(&mut p).unwrap();
        assert!(
            crate::type_analysis::TypeAnalyzer::new()
                .resolve(&mut p)
                .is_err(),
            "{source}"
        );
    }
}

#[path = "can_be_source_tests.rs"]
mod can_be_source;

fn returned_input_origins(proof: &GuardedBodyProof) -> std::collections::BTreeSet<usize> {
    let mut origins = std::collections::BTreeSet::new();
    for &index in &proof.root_returns {
        let event = &proof.events[index];
        let GuardedWitness::Return {
            when, positions, ..
        } = &event.witness
        else {
            continue;
        };
        for (selected, position) in positions {
            for (stored, address) in proof
                .resources
                .storage
                .at(&proof.resources.guards, position, event.point, *when)
                .unwrap()
            {
                if !proof
                    .resources
                    .guards
                    .all_compatible(&[*when, *selected, stored])
                    .unwrap()
                {
                    continue;
                }
                for link in proof.owner_restitutions_at(event.point) {
                    if link.storage == *address && link.holder.path.is_empty() {
                        if let Some(origin) = proof
                            .entry
                            .roots
                            .iter()
                            .position(|&a| a == link.target.position.address)
                        {
                            origins.insert(origin);
                        }
                    }
                }
            }
        }
    }
    origins
}

#[test]
fn production_sequential_validation_preserves_call_proofs_effects_and_restitution() {
    let source = concat!(
        "fn observe(value:read i64){}",
        "fn identity(value:i64)i64 #(return:value){return value;}",
        "fn update(value:i64){value+=1;}",
        "fn main()i64{let n=1;observe(n);{let selected:=identity(n);update(selected);}return n;}"
    );
    let mut summaries = vec![];
    for _ in 0..2 {
        let mut p = typed(source);
        OwnershipAnalyzer::new().resolve(&mut p).unwrap();
        let info = p.ownership().unwrap();
        assert!(info.is_complete());
        let mut bodies = info.bodies().collect::<Vec<_>>();
        let namespaces = bodies
            .iter()
            .map(|body| body.proof.identity_namespace)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(namespaces.len(), bodies.len());
        assert!(!namespaces.contains(&IdentityNamespace::default()));
        bodies.sort_by_key(|body| body.effects.key.declaration);
        let summary = bodies
            .iter()
            .map(|body| {
                let contract = info.effects().contract(&body.effects.key).unwrap();
                assert_eq!(contract.body_validations, 1);
                for &address in &body.proof.entry.roots {
                    assert_eq!(address.namespace(), body.proof.identity_namespace);
                    assert!(info.identities().address(address).is_some());
                }
                (
                    body.effects.key.clone(),
                    contract.reads.clone(),
                    contract.writes.clone(),
                    body.proof
                        .calls
                        .iter()
                        .map(|call| {
                            (
                                call.key.clone(),
                                call.source.node,
                                call.source.calls.clone(),
                                call.returns.len(),
                            )
                        })
                        .collect::<Vec<_>>(),
                    body.proof
                        .steps
                        .iter()
                        .map(|row| {
                            (
                                row.source.body.clone(),
                                row.block,
                                row.instruction,
                                body.proof.actions(row).map(|a| a.kind).collect::<Vec<_>>(),
                            )
                        })
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>();
        summaries.push(summary);
    }
    assert_eq!(summaries[0], summaries[1]);
}

#[test]
fn production_sequential_failure_selects_stable_source_and_preserves_program() {
    for _ in 0..2 {
        let mut p = typed("fn first(x:read i64){x=1;}fn second(x:read i64){x=2;}fn main(){}");
        let first = p
            .symbols()
            .symbol(p.symbols().lookup(p.root_scope(), "first").unwrap())
            .unwrap()
            .declaration;
        let errors = OwnershipAnalyzer::new().resolve(&mut p).unwrap_err();
        assert_eq!(errors[0].declaration, Some(first));
        assert!(matches!(errors[0].error, ValidationError::ReadOnly(_)));
        assert!(p.ownership().is_none());
    }
}

#[test]
fn native_access_requirements_remain_semantic_without_memory_preparation() {
    let mut invalid = typed(
        "fn native(value:i64){unchecked{@c++{(void)${value};}}}fn run(value:read i64){native(value);}",
    );
    let errors = OwnershipAnalyzer::new().resolve(&mut invalid).unwrap_err();
    assert!(matches!(errors[0].error, ValidationError::ReadOnly(_)));
    assert!(invalid.ownership().is_none());
    assert!(invalid.memory().is_none());
    for source in [
        "fn native(value:read i64){unchecked{@c++{(void)${value};}}}fn run(value:read i64){native(value);}",
        "fn native(flag:bool,value:i64){if flag{unchecked{@c++{(void)${value};}}}}fn run(value:read i64){native(false,value);}",
    ] {
        let mut p = typed(source);
        OwnershipAnalyzer::new().resolve(&mut p).unwrap();
        assert!(p.ownership().unwrap().is_complete());
        assert!(p.memory().is_none());
        assert!(p.ownership().unwrap().bodies().any(|body| {
            body.proof
                .steps
                .iter()
                .any(|step| !step.native_access.is_empty())
        }));
    }
}

#[test]
fn unique_key_checks_the_body_and_every_live_selection() {
    fn check(key: &str, body: &str, uses: &str) -> Result<(), ValidationError> {
        let source = format!(
            "fn get(data:[i64],i:usize)i64 #(return: partial data in scope({key}: unique)){{{body}}}
             fn run(items:[i64],j:usize){{let a:=get(items,0);{uses}}}"
        );
        let mut program = typed_array(&source);
        match OwnershipAnalyzer::new().resolve(&mut program) {
            Ok(_) => {
                assert!(program.ownership().unwrap().is_complete());
                Ok(())
            }
            Err(errors) => {
                assert!(program.ownership().is_none());
                Err(errors[0].error.clone())
            }
        }
    }

    let item = "return data[i];";
    let parity = "return data[i%2];";
    check("i", item, "let b:=get(items,1);").unwrap();
    check("i%2", parity, "let b:=get(items,3);").unwrap();
    for (key, body, second) in [
        ("i", item, "let b:=get(items,0);"),
        ("i", item, "let b:=get(items,j);"),
        ("i", item, "let b:=items[0];"),
        ("i%2", parity, "let b:=get(items,2);"),
    ] {
        let error = check(key, body, second).unwrap_err();
        assert!(
            matches!(
                error,
                ValidationError::OverlappingRegions | ValidationError::UnprovenDisjointness
            ),
            "{error:?}"
        );
    }
    for body in [
        parity,
        "i=0;return data[i];",
        "let x=data[0];return data[i];",
    ] {
        let error = check("i", body, "").unwrap_err();
        assert!(
            matches!(error, ValidationError::InvalidUniqueSelection(_)),
            "{error:?}"
        );
    }
}

#[test]
fn partial_returns_require_a_proper_descendant_and_preserve_unrelated_fields() {
    let source = concat!(
        "struct Pair{a:i64;b:bool;}",
        "fn first(data:Pair)i64 #(return: partial data){return data.a;}",
        "fn run(pair:Pair){let value:=first(pair);let flag=pair.b;}"
    );
    let mut program = typed_array(source);
    OwnershipAnalyzer::new().resolve(&mut program).unwrap();
    for invalid in [
        source.replace("let flag=pair.b;", "let second:=first(pair);"),
        source.replace("let flag=pair.b;", "let other:=pair.a;"),
        "struct Pair{a:i64;}fn wrong(data:Pair)Pair #(return:partial data){return data;}".into(),
        "fn wrong(data:[i64])i64 #(return:data){return data[0];}".into(),
    ] {
        let mut program = typed_array(&invalid);
        assert!(
            OwnershipAnalyzer::new().resolve(&mut program).is_err(),
            "{invalid}"
        );
        assert!(program.ownership().is_none());
    }
}

#[test]
fn unique_coordinates_belong_to_storage_and_end_on_restitution() {
    let source = concat!(
        "fn get(items:[i64],i:usize)i64 #(return: partial items in scope(i:unique)){return items[i];}",
        "fn run(left:[i64],right:[i64],i:usize,j:usize){",
        "let a:=get(left,0);let b:=get(right,0);",
        "{let c:=get(left,1);}let d:=get(left,1);}"
    );
    let mut program = typed_array(source);
    OwnershipAnalyzer::new().resolve(&mut program).unwrap();
    for invalid in [
        source.replace("get(right,0)", "get(left,0)"),
        source.replace("get(left,0)", "get(left,i)").replace("get(right,0)", "get(left,j)"),
        source.replace(" in scope(i:unique)", ""),
    ] {
        let mut program = typed_array(&invalid);
        assert!(OwnershipAnalyzer::new().resolve(&mut program).is_err(), "{invalid}");
        assert!(program.ownership().is_none());
    }
}
