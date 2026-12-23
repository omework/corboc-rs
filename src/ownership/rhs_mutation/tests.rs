use super::*;
use crate::{Program, ast::*, body_typer::BodyKey};

fn checked(source: &str) -> Program {
    let mut program = crate::ownership::integration_tests::typed(source);
    OwnershipAnalyzer::new().resolve(&mut program).unwrap();
    assert!(program.has_ownership_validation());
    program
}

fn plans(program: &Program) -> Vec<&PreparedRhsMutation> {
    let info = program.ownership().unwrap();
    let mut plans = vec![];
    for body in info.bodies() {
        for (block, saved) in body.effects.graph.blocks.iter().enumerate() {
            for (index, instruction) in saved.instructions.iter().enumerate() {
                if matches!(instruction.instruction, FlowInstruction::Assign { .. }) {
                    let plan = info
                        .effects()
                        .rhs_mutation(&body.effects.key, BlockId(block), index)
                        .expect("every production assignment must have its prepared RHS");
                    plan.mutation.ensure_resolved().unwrap();
                    plans.push(plan);
                }
            }
        }
    }
    plans
}

#[test]
fn named_scalar_rhs_has_a_concrete_copy_and_keeps_both_variables_available() {
    let program = checked("fn main()i64{let a=1;let b=a;return a+b;}");
    let copy = plans(&program)
        .into_iter()
        .find(|plan| {
            program
                .node(plan.source)
                .is_some_and(|node| node.as_any().is::<NameExpression>())
        })
        .unwrap();
    assert!(
        matches!(copy.mutation, OwnershipScopeMutation::CreateValueFrom { source_value_node_id, .. } if source_value_node_id == copy.source)
    );
    assert_ne!(copy.source, copy.receiver);
    let variable = program
        .node_ids()
        .find_map(|node| {
            let variable = program
                .node(node)?
                .as_any()
                .downcast_ref::<VariableDeclaration>()?;
            (variable.initializer.node_id() == Some(copy.source)).then_some(variable)
        })
        .unwrap();
    let Some(OwnershipScopeMutation::Unresolved(request)) = variable.scope_mutation() else {
        panic!("expected the source AST's explicit typed-RHS request")
    };
    let input = request.rhs.unwrap();
    assert_eq!((input.source, input.receiver), (copy.source, copy.receiver));
}

#[test]
fn literal_call_constant_and_field_rhs_use_saved_concrete_copy_updates() {
    let program = checked(
        "const N:i64=3;struct Item{value:i64;new(){self.value=4;}}fn make()i64{return 2;}fn main()i64{let item=Item::new();let a=1;let b=make();let c=N;let d=item.value;let z=0;z=a;return b+c+d+z;}",
    );
    let plans = plans(&program);
    for plan in plans {
        if matches!(
            program.types().get(plan.ty),
            Some(crate::types::Type::Builtin(BuiltinTypeKind::I64))
        ) {
            assert!(matches!(
                plan.mutation,
                OwnershipScopeMutation::CreateValueFrom { .. }
            ));
        }
    }
}

#[test]
fn explicit_temporary_and_named_definitive_rhs_have_distinct_updates() {
    let program =
        checked("struct Item{new(){}}fn main(){let a=Item::new();{let temporary:=a;}let b=a;}");
    let plans = plans(&program);
    assert!(
        plans
            .iter()
            .any(|plan| matches!(plan.mutation, OwnershipScopeMutation::PushOwner { .. }))
    );
    assert!(plans.iter().any(|plan| matches!(
        plan.mutation,
        OwnershipScopeMutation::ReplaceDefinitiveTopOwner { .. }
    )));
    assert!(plans.iter().any(|plan| matches!(
        plan.mutation,
        OwnershipScopeMutation::ReplaceTopOwner { .. }
    )));
}

#[test]
fn returned_acquisitions_keep_their_debt_through_produced_rhs_updates() {
    checked(
        "struct Item{new(){}}fn identity(value:Item)Item #(return:value){return value;}fn inspect(value:read Item){}fn main(){let original=Item::new();{let result=identity(original);inspect(result);}inspect(original);}",
    );
    let mut invalid = crate::ownership::integration_tests::typed(
        "struct Item{new(){}}fn main(){let original=Item::new();let temporary:=original;let invalid=temporary;}",
    );
    assert!(OwnershipAnalyzer::new().resolve(&mut invalid).is_err());
}

#[test]
fn tuple_destinations_and_boolean_copies_keep_resolved_rhs_batches() {
    let program = checked(
        "fn main()i64{let flag=true;let saved=flag;flag=false;let (a,b)=(1,2);if saved{return a+b;}return 0;}",
    );
    assert!(plans(&program).len() >= 5);
}

fn prepared(
    source: &str,
) -> (
    Program,
    crate::ownership::analysis::PreparedOwnership,
    BodyKey,
) {
    let program = crate::ownership::integration_tests::typed(source);
    let report = |declaration, node, error| OwnershipError {
        declaration,
        node,
        span: None,
        error,
        detail: None,
    };
    let mut prepared = crate::ownership::analysis::prepare(&program, &report).unwrap();
    prepared.effects.generate_finalizers(&prepared.shapes);
    let key = prepared
        .keys
        .iter()
        .find(|key| {
            program
                .signature_of(key.declaration)
                .is_some_and(|sig| program.symbols().symbol(sig.symbol).unwrap().name == "main")
        })
        .unwrap()
        .clone();
    (program, prepared, key)
}

fn run(
    program: &Program,
    prepared: &crate::ownership::analysis::PreparedOwnership,
    key: &BodyKey,
) -> Result<(), FlowError> {
    let code = prepared.effects.entries[key].clone();
    let mut ids = OwnershipIdentities::new();
    let mut engine = Engine::new(&mut ids, program.symbols(), &prepared.types);
    let entry = engine.body_entry_evolving(&code, &prepared.shapes).unwrap();
    GuardedBodyProof::run(&mut engine, &prepared.effects, &code, entry).map(|_| ())
}

#[test]
fn the_normal_dispatcher_rejects_a_missing_prepared_rhs_instead_of_falling_back() {
    let (program, mut prepared, key) = prepared("fn main()i64{let a=1;let b=a;return b;}");
    let coordinate = *prepared.effects.rhs_mutations[&key]
        .iter()
        .find(|(_, plan)| {
            program
                .node(plan.source)
                .is_some_and(|node| node.as_any().is::<NameExpression>())
        })
        .unwrap()
        .0;
    prepared
        .effects
        .rhs_mutations
        .get_mut(&key)
        .unwrap()
        .remove(&coordinate);
    let error = run(&program, &prepared, &key).unwrap_err();
    assert!(
        matches!(&error.error, ValidationError::ImplementationGap(text) if text.contains("no saved typed RHS"))
    );
}

#[test]
fn the_normal_dispatcher_actually_consumes_the_prepared_mutation() {
    let (program, mut prepared, key) = prepared("fn main()i64{let a=1;let b=a;return b;}");
    let plan = prepared
        .effects
        .rhs_mutations
        .get_mut(&key)
        .unwrap()
        .values_mut()
        .find(|plan| {
            program
                .node(plan.source)
                .is_some_and(|node| node.as_any().is::<NameExpression>())
        })
        .unwrap();
    plan.mutation = OwnershipScopeMutation::Unresolved(UnresolvedOwnershipMutation {
        node_id: Some(plan.source),
        span: Span::default(),
        reason: "deliberately unresolved test batch",
        rhs: None,
    });
    let error = run(&program, &prepared, &key).unwrap_err();
    assert!(
        matches!(&error.error, ValidationError::ImplementationGap(text) if text.contains("still contains an unresolved"))
    );
}

#[test]
fn concrete_generic_bodies_resolve_the_same_rhs_to_copy_or_retain_once() {
    let program = checked(
        "struct Item{new(){}}#(type:T)fn forward(value:retain T)T #(return:value){let result=value;return result;}fn main(){let n=forward<i64>(1);let item=forward<Item>(Item::new());}",
    );
    let plans = plans(&program);
    assert!(plans.iter().any(|plan| matches!(
        plan.mutation,
        OwnershipScopeMutation::CreateValueFrom { .. }
    )));
    assert!(plans.iter().any(|plan| matches!(
        plan.mutation,
        OwnershipScopeMutation::ReplaceDefinitiveTopOwner { .. }
    )));
}

#[test]
fn completion_rejects_mismatched_ast_operands_instead_of_ignoring_the_request() {
    let program = crate::ownership::integration_tests::typed("fn main(){let a=1;let b=a;}");
    let variable = program
        .node_ids()
        .find_map(|node| {
            let variable = program
                .node(node)?
                .as_any()
                .downcast_ref::<VariableDeclaration>()?;
            matches!(&variable.initializer, Expression::Name(_)).then_some(variable)
        })
        .unwrap();
    let request = variable.scope_mutation().unwrap();
    let ty = program
        .type_of(variable.initializer.node_id().unwrap())
        .unwrap();
    assert!(
        PreparedRhsMutation::complete(
            Some(&request),
            program.root_node(),
            variable.binding.node_id().unwrap(),
            ty,
            true,
            AssignmentEffect::Definitive
        )
        .is_err()
    );
}
