//! Source-driven contracts for the new producer interface. These tests inspect
//! deltas after the ordinary parser/CST/AST/resolution/type stages. They do not
//! claim that the evolving state consumes the new vocabulary yet.

use super::*;
use crate::{Program, resolver::Resolver, type_analysis::TypeAnalyzer};

/// Prepare the actual saved stage prerequisites without manufacturing node IDs
/// or replaying a previous pass inside an AST ownership method.
fn typed(source: &str) -> Program {
    let mut grammar = crate::grammar::Parser::new(include_str!("../../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut input = crate::cst::consumer::Source::new(source);
    let cst = crate::cst::consumer::Parser::new(grammar.grammar, &mut input)
        .parse()
        .unwrap();
    let mut program = Program::new(Builder::new().source_file(&cst).unwrap());
    Resolver::new().resolve(&mut program).unwrap();
    TypeAnalyzer::new().resolve(&mut program).unwrap();
    program
}

/// Retrieve the existing declaration occurrence; the source-use ID must remain
/// distinct from this binding declaration's identity in a transfer descriptor.
fn variable<'a>(program: &'a Program, name: &str) -> &'a VariableDeclaration {
    program
        .node_ids()
        .find_map(|id| {
            let variable = program
                .node(id)?
                .as_any()
                .downcast_ref::<VariableDeclaration>()?;
            matches!(&variable.binding, Binding::Name(binding) if binding.text == name)
                .then_some(variable)
        })
        .unwrap()
}

#[test]
fn temporary_scalar_initialization_pushes_an_owner_without_consuming_the_source() {
    let program = typed("fn main(){let source=1;let receiver:=source;}");
    let declaration = variable(&program, "receiver");
    let Binding::Name(destination) = &declaration.binding else {
        panic!()
    };
    let source = declaration.initializer.node_id().unwrap();
    assert_ne!(
        source,
        variable(&program, "source").binding.node_id().unwrap()
    );
    let delta = declaration.scope_mutation().unwrap();
    assert_eq!(
        delta,
        temporary_binding(source, source, destination.node_id.unwrap(), false)
    );
    assert!(delta.ensure_resolved().is_ok());
    let OwnershipScopeMutation::Batch(updates) = delta else {
        panic!()
    };
    assert!(matches!(updates[1], OwnershipScopeMutation::PushOwner {
        value_node_id, restitution_binding_node_id, read: false, ..
    } if value_node_id == source && restitution_binding_node_id == source));
    assert!(!updates.iter().any(|update| matches!(
        update,
        OwnershipScopeMutation::SetBindingState {
            state: OwnershipBindingState::Consumed,
            ..
        }
    )));
}

#[test]
fn ordinary_assignment_does_not_consume_a_source_before_its_type_is_selected_above() {
    let program = typed("fn main(){let source=1;let target=2;target=source;}");
    let assignment = program
        .node_ids()
        .find_map(|id| program.node(id)?.as_any().downcast_ref::<Assignment>())
        .unwrap();
    let delta = assignment.scope_mutation().unwrap();
    let pending = delta.ensure_resolved().unwrap_err();
    assert_eq!(pending.node_id, assignment.node_id);
    assert_eq!(pending.span, assignment.span);
    assert!(pending.reason.contains("right-operand type"));
    assert!(matches!(delta, OwnershipScopeMutation::Unresolved(_)));
}

#[test]
fn a_known_scalar_rhs_keeps_the_destination_owner_and_only_ends_its_fresh_source() {
    let program = typed("fn main(){let target=1;target=2;}");
    let assignment = program
        .node_ids()
        .find_map(|id| program.node(id)?.as_any().downcast_ref::<Assignment>())
        .unwrap();
    assert_eq!(
        assignment.scope_mutation().unwrap(),
        OwnershipScopeMutation::Batch(vec![
            OwnershipScopeMutation::SetBooleanValueFrom {
                value_node_id: assignment.target.node_id.unwrap(),
                source_value_node_id: assignment.value.node_id().unwrap(),
            },
            end_fresh_scalar(assignment.value.node_id().unwrap()),
        ])
    );
}

#[test]
fn known_noncopy_result_forms_are_not_blindly_deferred_for_rhs_type_lookup() {
    let program = typed("fn main(){let pair=(1,2);let callback=|value:i64|{};}");
    for name in ["pair", "callback"] {
        let declaration = variable(&program, name);
        let Binding::Name(binding) = &declaration.binding else {
            panic!()
        };
        let source = declaration.initializer.node_id().unwrap();
        assert_eq!(
            declaration.scope_mutation().unwrap(),
            definitive_binding(source, source, binding.node_id.unwrap())
        );
        // The child's own preparation still needs its concrete component or
        // capture facts. A ready parent never certifies that preparation.
        assert!(
            declaration
                .initializer
                .scope_mutation()
                .unwrap()
                .ensure_resolved()
                .is_err()
        );
    }
}

#[test]
fn scalar_literal_initialization_keeps_a_distinct_result_and_ends_the_fresh_source() {
    let program = typed("fn main(){let number=7;let flag=true;}");
    for name in ["number", "flag"] {
        let declaration = variable(&program, name);
        let Binding::Name(binding) = &declaration.binding else {
            panic!()
        };
        assert_eq!(
            declaration.scope_mutation().unwrap(),
            scalar_initialization(
                declaration.initializer.node_id().unwrap(),
                binding.node_id.unwrap()
            )
        );
        assert!(
            declaration
                .initializer
                .scope_mutation()
                .unwrap()
                .ensure_resolved()
                .is_ok()
        );
    }
}

#[test]
fn string_and_unit_initialization_handoff_the_existing_result_without_scalar_copy() {
    let program = typed("fn main(){let text=\"hello\";let unit=();}");
    for name in ["text", "unit"] {
        let declaration = variable(&program, name);
        let Binding::Name(binding) = &declaration.binding else {
            panic!()
        };
        let source = declaration.initializer.node_id().unwrap();
        assert_eq!(
            declaration.scope_mutation().unwrap(),
            definitive_binding(source, source, binding.node_id.unwrap())
        );
    }
}

#[test]
fn boolean_literal_retains_its_decoded_value_in_a_direct_fact_update() {
    let program = typed("fn main(){let flag=true;}");
    let Expression::Literal(Literal::Boolean(value)) = &variable(&program, "flag").initializer
    else {
        panic!()
    };
    assert_eq!(
        value.scope_mutation().unwrap(),
        OwnershipScopeMutation::Batch(vec![
            fresh_binding(value.node_id.unwrap(), value.node_id.unwrap()),
            OwnershipScopeMutation::SetBooleanValue {
                value_node_id: value.node_id.unwrap(),
                value: true
            },
        ])
    );
}

#[test]
fn read_inputs_leave_a_precise_origin_marker_instead_of_creating_constant_owners() {
    let program = typed("fn observe(value:read i64){}fn main(){observe(1);}");
    let parameter = program
        .node_ids()
        .find_map(|id| program.node(id)?.as_any().downcast_ref::<WholeParameter>())
        .unwrap();
    let delta = parameter.scope_mutation().unwrap();
    let pending = delta.ensure_resolved().unwrap_err();
    assert_eq!(pending.node_id, parameter.node_id);
    assert!(pending.reason.contains("owned-versus-constant"));
}

#[test]
fn retain_with_consumes_the_old_binding_and_names_the_value_in_top_replacement() {
    let program = typed("struct Item{new(){}}fn main(){let item=Item::new();with(retain item){}}");
    let binding = program
        .node_ids()
        .find_map(|id| {
            program
                .node(id)?
                .as_any()
                .downcast_ref::<WholeWithBinding>()
        })
        .unwrap();
    let source = binding.target.node_id().unwrap();
    let destination = binding.node_id.unwrap();
    let delta = binding.scope_mutation().unwrap();
    let OwnershipScopeMutation::Batch(updates) = &delta else {
        panic!()
    };
    assert!(
        matches!(updates[1], OwnershipScopeMutation::ReplaceTopOwner {
        value_node_id, expected_binding_node_id, replacement_binding_node_id
    } if value_node_id == source && expected_binding_node_id == source
        && replacement_binding_node_id == destination)
    );
    assert!(
        matches!(updates[2], OwnershipScopeMutation::SetBindingState {
        binding_node_id, state: OwnershipBindingState::Consumed
    } if binding_node_id == source)
    );
    assert_eq!(delta, definitive_binding(source, source, destination));
}

#[test]
fn retain_read_self_adds_read_to_the_new_holder_without_clearing_existing_restrictions() {
    let program =
        typed("struct Item{new(){}fn inspect(self){with(retain read self){}}}fn main(){}");
    let binding = program
        .node_ids()
        .find_map(|id| {
            program
                .node(id)?
                .as_any()
                .downcast_ref::<WholeWithBinding>()
        })
        .unwrap();
    let source = binding.target.node_id().unwrap();
    let destination = binding.node_id.unwrap();
    assert_eq!(
        binding.scope_mutation().unwrap(),
        OwnershipScopeMutation::Batch(vec![
            definitive_binding(source, source, destination),
            OwnershipScopeMutation::SetReadRestriction {
                binding_node_id: destination
            },
        ])
    );
}

#[test]
fn with_entry_uses_the_body_scope_and_does_not_execute_its_statements() {
    let program = typed("fn main(){let source=1;with(source){let inside=2;}}");
    let instruction = program
        .node_ids()
        .find_map(|id| program.node(id)?.as_any().downcast_ref::<WithInstruction>())
        .unwrap();
    let delta = instruction.scope_mutation().unwrap();
    let OwnershipScopeMutation::Batch(updates) = delta else {
        panic!()
    };
    assert_eq!(updates.len(), 2);
    assert_eq!(
        updates[0],
        OwnershipScopeMutation::SetCurrentScope {
            scope_node_id: instruction.body.node_id.unwrap(),
        }
    );
    assert_eq!(
        updates[1],
        instruction.bindings[0].scope_mutation().unwrap()
    );
}

#[test]
fn a_deferred_child_prevents_partial_application_of_a_with_entry_batch() {
    let program = typed("fn main(){let source=1;with(read source){}}");
    let instruction = program
        .node_ids()
        .find_map(|id| program.node(id)?.as_any().downcast_ref::<WithInstruction>())
        .unwrap();
    let delta = instruction.scope_mutation().unwrap();
    assert!(delta.ensure_resolved().is_err());
}

#[test]
fn arguments_keep_temporary_acquisition_even_when_their_declared_type_is_scalar() {
    let program = typed("fn update(value:i64){value=2;}fn main(){let n=1;update(n);}");
    let parameter = program
        .node_ids()
        .find_map(|id| program.node(id)?.as_any().downcast_ref::<WholeParameter>())
        .unwrap();
    assert_eq!(
        parameter.scope_mutation().unwrap(),
        temporary_binding(
            parameter.node_id.unwrap(),
            parameter.node_id.unwrap(),
            parameter.name.node_id.unwrap(),
            false,
        )
    );
}

#[test]
fn static_declarations_are_inert_while_their_evaluated_expression_has_its_own_delta() {
    let program = typed("fn main()i64{return 1+2;}");
    let function = program
        .node_ids()
        .find_map(|id| {
            program
                .node(id)?
                .as_any()
                .downcast_ref::<FunctionDefinition>()
        })
        .unwrap();
    assert!(function.scope_mutation().is_none());
    assert!(function.header.scope_mutation().is_none());
    let Statement::Return(returned) = &function.body.statements[0] else {
        panic!()
    };
    let result = returned.value.as_ref().unwrap();
    assert_eq!(
        result.scope_mutation().unwrap(),
        fresh_binding(result.node_id().unwrap(), result.node_id().unwrap(),)
    );
    assert!(
        returned
            .scope_mutation()
            .unwrap()
            .ensure_resolved()
            .is_err()
    );
}

#[test]
fn unindexed_effectful_nodes_remain_explicit_instead_of_returning_none() {
    let program = typed("fn main(){let source=1;let receiver:=source;}");
    let mut declaration = variable(&program, "receiver").clone();
    declaration.node_id = None;
    let delta = declaration.scope_mutation().unwrap();
    assert!(delta.ensure_resolved().is_err());
    assert_eq!(delta.ensure_resolved().unwrap_err().node_id, None);
}

#[test]
fn prepared_updates_are_not_a_validation_certificate_for_an_invalid_temporary_source() {
    let mut program = typed("fn main(){let receiver:=1;}");
    assert!(
        variable(&program, "receiver")
            .scope_mutation()
            .unwrap()
            .ensure_resolved()
            .is_ok()
    );
    assert!(
        crate::ownership::OwnershipAnalyzer::new()
            .resolve(&mut program)
            .is_err()
    );
    assert!(program.ownership().is_none());
}

#[test]
fn no_binding_delta_does_not_waive_the_existing_read_write_checks() {
    let mut program = typed("fn update(value:read i64){value+=1;}fn main(){let n=1;update(n);}");
    let assignment = program
        .node_ids()
        .find_map(|id| program.node(id)?.as_any().downcast_ref::<Assignment>())
        .unwrap();
    assert!(assignment.scope_mutation().is_none());
    assert!(
        crate::ownership::OwnershipAnalyzer::new()
            .resolve(&mut program)
            .is_err()
    );
    assert!(program.ownership().is_none());
}

#[test]
fn transparent_statement_and_node_enums_delegate_without_a_context_or_new_trait() {
    let program = typed("fn main(){let source=1;let receiver:=source;}");
    let statement = Statement::Variable(variable(&program, "receiver").clone());
    let node = Node::Statement(statement.clone());
    assert_eq!(node.scope_mutation(), statement.scope_mutation());
    assert_eq!(
        statement.scope_mutation(),
        variable(&program, "receiver").scope_mutation()
    );
}

#[test]
fn empty_closure_parser_ambiguity_remains_an_explicit_source_boundary() {
    let input = include_str!("../../../docs/reproducers/ast-mutations/empty-closure.crb");
    let mut grammar = crate::grammar::Parser::new(include_str!("../../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut source = crate::cst::consumer::Source::new(input);
    let result = crate::cst::consumer::Parser::new(grammar.grammar, &mut source).parse();
    assert!(matches!(
        result,
        Err(crate::cst::consumer::ParseError::Ambiguous { .. })
    ));
}
