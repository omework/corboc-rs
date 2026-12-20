use super::*;
#[path = "async_tests.rs"]
mod asynchronous;
#[path = "constructor_tests.rs"]
mod constructors;
#[path = "read_type_tests.rs"]
mod read_types;
use crate::{
    Program,
    ast::{self, NodeId},
    symbol::SymbolId,
    types::{Type, TypeId},
};

fn parsed(text: &str) -> ast::SourceFile {
    let mut grammar = crate::grammar::Parser::new(include_str!("../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut source = crate::cst::consumer::Source::new(text);
    let cst = crate::cst::consumer::Parser::new(grammar.grammar, &mut source)
        .parse_production("source_file")
        .unwrap();
    ast::Builder::new().source_file(&cst).unwrap()
}
fn typed(text: &str) -> Program {
    let mut program = Program::new(parsed(text));
    crate::resolver::Resolver::new()
        .resolve(&mut program)
        .unwrap();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut program)
        .unwrap();
    program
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
        "struct Item{counter:i64;new(counter:i64){self.counter:=counter;}}struct Store{items:[Item];new(){}}fn run(){let a=0;let b=0;{let store=Store::new();store.items.push(Item::new(a));store.items.push(Item::new(b));{let first:=store.items[0];let second:=store.items[1];first.counter+=1;second.counter+=1;}}let restored=(a,b);}",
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
        "fn inspect(data:[u8],i:usize,j:usize){let first:=data[i];let second:=data[j];}",
        "fn inspect(data:[u8],i:usize){let first:=data[i];let second=data[0];}",
        "fn inspect(data:read [u8]){data[0]=1;}",
        "fn inspect(data:[u8]){let part:=data[2..4];let bad=part[2];}",
        "struct Store{items:[u8];new(){}}fn run(){let store=Store::new();let bad=store.items[0];}",
        "struct Item{counter:i64;new(counter:i64){self.counter:=counter;}}struct Store{items:[Item];new(){}}fn inspect(i:usize){let n=0;let store=Store::new();store.items.push(Item::new(n));let item:=store.items[i];}",
    ] {
        let mut p = typed_array(source);
        assert!(
            OwnershipAnalyzer::new().resolve(&mut p).is_err(),
            "{source}"
        );
        assert!(p.ownership().is_none());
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
            .flat_map(|b| &b.proof.steps)
            .flat_map(|row| row.after.path.scopes())
            .flat_map(|scope| scope.ownership().owners().values())
            .filter_map(|owners| owners.active())
            .flat_map(|owner| owner.tree().nodes())
            .any(|tree| tree
                .sequence_contents()
                .is_some_and(|contents| !contents.inserted().is_empty()))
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
fn source_push_preserves_nested_obligations_through_return_and_cleanup() {
    let mut p = typed(concat!(
        "struct Item{counter:i64;new(counter:i64){self.counter:=counter;}fn clean(self){self.counter+=1;}}",
        "struct Store{items:[Item];new(){}}",
        "fn pack(counter:i64)Store{let store=Store::new();store.items.push(Item::new(counter));return store;}",
        "fn main(){let counter=0;{let store=pack(counter);}let restored=counter;}"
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
    assert_eq!(
        body.proof
            .steps
            .iter()
            .filter(|row| row.calls.is_empty())
            .flat_map(|row| &row.actions)
            .filter(|(_, action)| action.kind == ActionKind::Clean && action.ty == item_type)
            .count(),
        1
    );
}

#[test]
fn source_push_reports_repeated_contents_without_expanding_dynamic_instances() {
    for body in ["loop{values.push(1);}", "loop{append(values,1);}"] {
        let mut p = typed(&format!(
            "fn append(values:[i64],item:retain i64){{values.push(item);}}fn run(values:[i64]){{{body}}}"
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
    // Source builds the ordinary type/constructor/cleanup contracts. The new
    // storage primitive is exercised directly until source push is wired.
    let mut p = typed(concat!(
        "struct Item{counter:i64;new(counter:i64){self.counter:=counter;}",
        "fn clean(self){self.counter+=1;}}",
        "struct Store{items:[Item];new(){}}",
        "fn prepare(counter:i64){let store=Store::new();let item=Item::new(counter);}"
    ));
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let ownership = p.ownership().unwrap();
    let item_ty = named_type(&p, "Item");
    let counter_field = member(&p, "Item", "counter");
    let scalar = p.type_of_symbol(counter_field).unwrap();
    let sequence_ty = p.type_of_symbol(member(&p, "Store", "items")).unwrap();
    let mut ids = OwnershipIdentities::new();
    let origin = LabelOrigin::Temporary(p.root_node());
    let sequence = ids.fresh_label(origin);
    let counter = ids.fresh_label(origin);
    let acquired = ids.fresh_label(origin);
    let item = ids.fresh_label(origin);
    let selection = ids.fresh_selection(p.root_node());
    let mut path = PathState::new(p.symbols());
    let mut engine = Engine::new(&mut ids, p.symbols(), p.types());
    engine
        .apply(
            &mut path,
            &Operation::Reserve {
                destination: sequence,
                shape: ValueShape::leaf(sequence_ty),
            },
        )
        .unwrap();
    engine
        .apply(
            &mut path,
            &Operation::InitializeSequence {
                source: Region::whole(sequence),
            },
        )
        .unwrap();
    let counter_address = engine
        .apply(
            &mut path,
            &Operation::Create {
                destination: counter,
                shape: ValueShape::leaf(scalar),
            },
        )
        .unwrap()
        .value
        .unwrap()
        .address;
    engine
        .apply(
            &mut path,
            &Operation::Transfer {
                source: Region::whole(counter),
                destination: acquired,
                contract: crate::types::ParameterContract {
                    retain: false,
                    read: false,
                    send: false,
                },
            },
        )
        .unwrap();
    engine
        .apply(
            &mut path,
            &Operation::Compose {
                destination: item,
                ty: item_ty,
                components: [(Component::Field(counter_field), Region::whole(acquired))].into(),
            },
        )
        .unwrap();
    engine
        .apply(
            &mut path,
            &Operation::AppendSequence {
                sequence: Region::whole(sequence),
                item: Region::whole(item),
                selection,
            },
        )
        .unwrap();
    let mut seed = FlowState::new(path);
    seed.bindings.insert(SlotId(0), sequence);
    let graph = FlowGraph {
        entry: BlockId(0),
        blocks: vec![FlowBlock {
            instructions: vec![LocatedInstruction {
                node: p.root_node(),
                instruction: FlowInstruction::Finalize(Place::whole(SlotId(0))),
            }],
            terminator: Terminator::Exit {
                unwind: 0,
                value: None,
            },
        }],
    };
    let proof = FlowRunner::new(engine)
        .with_effects(ownership.effects())
        .run(&graph, seed)
        .unwrap();
    let output = &proof.exits[0].state;
    assert!(output.path.obligations().is_empty());
    assert_eq!(
        output
            .path
            .lookup(counter)
            .unwrap()
            .owners
            .unwrap()
            .stack
            .active()
            .unwrap()
            .label(),
        counter
    );
    let cleanup = ownership.effects().cleanup(item_ty).unwrap();
    assert!(
        proof
            .steps
            .iter()
            .any(|row| row.context.as_ref() == Some(cleanup))
    );
    assert_eq!(
        proof
            .steps
            .iter()
            .filter(|row| row.calls.is_empty())
            .flat_map(|row| &row.actions)
            .filter(|(_, action)| action.kind == ActionKind::Clean && action.ty == item_ty)
            .count(),
        1
    );
    assert!(
        proof
            .steps
            .iter()
            .flat_map(|row| &row.actions)
            .any(
                |(_, action)| action.kind == ActionKind::Mutate && action.region == counter_address
            )
    );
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
    assert!(info.bodies().any(|b| !b.proof.exits.is_empty()));
    assert!(
        info.bodies()
            .flat_map(|b| &b.proof.steps)
            .flat_map(|s| &s.actions)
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
    assert_eq!(proof.exits.len(), 2);
    assert!(proof.exits.iter().all(|e| e.state.path.scopes().len() == 1));
}

#[test]
fn analyzer_loop_converges_with_fresh_scoped_locals() {
    let mut p = typed("fn run(){loop{let a=1;continue;}}");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let proof = &p.ownership().unwrap().bodies().next().unwrap().proof;
    assert!(proof.exits.is_empty());
    assert!(proof.visited_states < 10);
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
    assert!(
        proof
            .exits
            .iter()
            .any(|e| e.state.history.iter().any(|a| a.kind == ActionKind::Mutate))
    );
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
    assert!(proof.exits.iter().all(|e| e.state.path.scopes().len() == 1));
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
            .exits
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
            .exits
            .len(),
        2
    );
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
    assert_eq!(proof.exits.len(), 1);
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
    assert!(info.bodies().flat_map(|b| &b.proof.exits).any(|e| {
        e.state
            .history
            .iter()
            .any(|a| a.kind == ActionKind::FinalizeRecursive)
    }));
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
            .all(|body| body.proof.exits.is_empty())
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
            .exits
            .iter()
            .any(|e| e.state.history.iter().any(|a| a.kind == ActionKind::Retain))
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
    assert!(proof.exits.iter().any(|e| {
        e.state
            .history
            .iter()
            .any(|a| a.kind == ActionKind::Restore)
    }));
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
        "fn identity(value:str)str{return value;}fn run(value:str){let result=identity(value);}",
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
            .exits
            .iter()
            .all(|e| e.state.path.obligations().is_empty())
    );
    let mut masked = typed(
        "fn identity(value:str)str{return value;}fn run(value:str){let result=identity(value);let other:=value;}",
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
            .exits
            .iter()
            .any(|e| e.state.history.iter().any(|a| a.kind == ActionKind::Mutate))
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
        "struct Items{data:str;fn index(self,position:usize)str{return \"old\";}}fn run(items:Items){items[0]=\"new\";}",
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
    assert!(proof.exits.iter().any(|e| {
        e.state
            .history
            .iter()
            .any(|a| a.kind == ActionKind::Rebind && a.position.path == vec![data])
    }));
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
    assert!(
        OwnershipAnalyzer::new()
            .resolve(&mut computed)
            .unwrap_err()
            .iter()
            .any(|e| matches!(e.error, ValidationError::NotAssignmentPlace(_)))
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
        "const TEXT:str=\"text\";fn identity(x:str)str{return x;}fn run(){let equal=identity(TEXT)==\"text\";}",
        "const COUNT:i64=1;fn run(){let n=COUNT;let next=COUNT+1;}",
        "const TEXT:str=\"text\";fn materialize(data: read str)str{return \"owned\";}fn run(){let owned=materialize(TEXT);}",
        "const COUNT:i64=1;fn get()i64{return COUNT;}fn run(){let n=get();}",
    ] {
        let mut p = typed_constant_fixture(source);
        OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    }
    for source in [
        "const TEXT:str=\"text\";fn run(){let text=TEXT;}",
        "const TEXT:str=\"text\";fn identity(x:str)str{return x;}fn run(){let text=identity(TEXT);}",
        "const TEXT:str=\"text\";fn mutate(x:str){x=\"changed\";}fn run(){mutate(TEXT);}",
        "const TEXT:str=\"text\";fn consume(x: retain str){}fn run(){consume(TEXT);}",
        "const COUNT:i64=1;fn mutate(x:i64){x=2;}fn run(){mutate(COUNT);}",
        "const COUNT:i64=1;fn run(){let n:=COUNT;}",
        "const COUNT:i64=1;fn get()i64{return COUNT;}fn mutate(n:i64){n=2;}fn run(){mutate(get());}",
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
    let mut file = parsed("fn choose(a:str)str{return a;}");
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
    let mut p = recursive_fixture(true);
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let info = p.ownership().unwrap();
    let contract = info
        .effects()
        .iter()
        .filter_map(|code| info.effects().contract(&code.key))
        .find(|c| c.recursive)
        .unwrap();
    assert!(contract.proved);
    assert!(contract.returning_outcomes().len() >= 2);
    let body = info
        .bodies()
        .find(|b| info.effects().contract(&b.effects.key).unwrap().recursive)
        .unwrap();
    let origins: std::collections::BTreeSet<_> = body
        .proof
        .exits
        .iter()
        .map(|exit| {
            let slot = exit.value.unwrap();
            let view = exit.state.path.lookup(exit.state.bindings[&slot]).unwrap();
            let tree = view.owners.unwrap().stack.active().unwrap().tree();
            let Possession::Temporary(target) = tree.possession() else {
                panic!()
            };
            exit.state
                .inputs
                .iter()
                .position(|a| *a == target.position.address)
                .unwrap()
        })
        .collect();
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
            choose
                .body
                .statements
                .extend(run.body.statements[2..].iter().cloned());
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
        assert!(OwnershipAnalyzer::new().resolve(&mut p).is_err());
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
    assert!(info.bodies().all(|b| !b.proof.exits.is_empty()));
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
    let source = "struct Data{value:i64;fn range(self,start:i64,end:i64)i64{return self.value;}}fn read(data:Data) {let value=data[0..1];let again=data[1..2];}";
    let mut p = typed(source);
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    for pieces in [
        vec![
            "struct Data{value:i64;fn range(self,start:i64,end:i64)i64{return self.value;}}",
            "fn inspect(data:Data)i64{return 1;}",
            "fn read(data:Data){let value=data[0..inspect(data)];}",
        ],
        vec![
            "struct Data{value:i64;fn range(self,start:i64,end:i64)i64{self.value+=1;return self.value;}}",
            "fn read(data:read Data){let value=data[0..1];}",
        ],
        vec![
            "struct Data{value:i64;fn range(self,start:i64,end:i64)i64{return self.value;}}",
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
    let mut p = typed("fn slice(bytes:[u8])[u8]{return bytes[1..3];}");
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
        assert_eq!(contract.returning_outcomes().len(), 1);
        assert_eq!(contract.checked_prefixes().len(), 0);
        if !code.parameters.is_empty() {
            assert!(!contract.writes.is_empty());
        }
    }
    let mut invalid =
        typed("fn forever(value:i64){loop{value+=1;}}fn inspect(value:read i64){forever(value);}");
    assert!(OwnershipAnalyzer::new().resolve(&mut invalid).is_err());
}
