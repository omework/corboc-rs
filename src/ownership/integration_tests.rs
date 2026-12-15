use super::*;
use crate::{
    Program,
    ast::{self, NodeId},
    symbol::SymbolId,
    types::{Type, TypeId},
};

fn typed(text: &str) -> Program {
    let mut grammar = crate::grammar::Parser::new(include_str!("../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut source = crate::cst::consumer::Source::new(text);
    let cst = crate::cst::consumer::Parser::new(grammar.grammar, &mut source)
        .parse_production("source_file")
        .unwrap();
    let file = ast::Builder::new().source_file(&cst).unwrap();
    let mut program = Program::new(file);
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
    let mut p = typed("fn bad(a:str){let b=a;let c=a;}");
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
    let mut good = typed("fn inspect(x:i64){}fn run(read a:i64){inspect(a);}");
    OwnershipAnalyzer::new().resolve(&mut good).unwrap();
    let mut bad = typed("fn mutate(x:i64){x=1;}fn run(read a:i64){mutate(a);}");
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
    let p = typed("struct S{a:i64;fn clean(self){}}fn run(retain s:S){}");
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
        "struct S{fn get(read self)i64{return 1;}}fn run(value:S){let f=value.get;let n=f();}",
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
    let mut owned = typed("struct Node{next:Node;}fn take(retain value:Node){}");
    let errors = OwnershipAnalyzer::new().resolve(&mut owned).unwrap_err();
    assert!(errors.iter().any(|e|matches!(&e.error,ValidationError::ImplementationGap(m) if m.contains("recursive storage finalization"))));
    assert!(!owned.has_ownership_validation());
}

#[test]
fn unknown_recursive_and_constant_effects_cannot_publish_a_partial_certificate() {
    let mut recursive = typed("fn recurse(value:i64){recurse(value);}");
    assert!(OwnershipAnalyzer::new().resolve(&mut recursive).unwrap_err().iter().any(|e|matches!(&e.error,ValidationError::ImplementationGap(m) if m.contains("recursive ownership effects"))));
    assert!(!recursive.has_ownership_validation());
    let mut constant = typed("const COUNT:i64=1;");
    assert!(OwnershipAnalyzer::new().resolve(&mut constant).unwrap_err().iter().any(|e|matches!(&e.error,ValidationError::ImplementationGap(m) if m.contains("constant initialization"))));
    assert!(!constant.has_ownership_validation());
}
