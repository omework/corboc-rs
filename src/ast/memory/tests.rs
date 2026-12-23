//! Exercise the inherent methods on occurrences indexed by the normal pipeline.
use super::*;
use crate::{
    Program,
    ast::test_support::{typed, variable},
    ownership::OwnershipAnalyzer,
};

fn first<T: 'static>(program: &Program) -> &T {
    program
        .node_ids()
        .find_map(|id| program.node(id)?.as_any().downcast_ref::<T>())
        .unwrap()
}

#[test]
fn wrappers_preserve_one_binding_to_the_evaluated_source() {
    let program = typed("fn main(){let x=1;let y:=x;}");
    let y = variable(&program, "y");
    let source = y.initializer.node_id().unwrap();
    assert_ne!(Some(source), variable(&program, "x").binding.node_id());
    let expected = Some(Mutation::SetBinding {
        binding_node_id: y.binding.node_id().unwrap(),
        value_node_id: source,
    });
    let statement = Statement::Variable(y.clone());
    assert_eq!(y.memory_scope_mutation(), expected);
    assert_eq!(statement.memory_scope_mutation(), expected);
    assert_eq!(Node::Statement(statement).memory_scope_mutation(), expected);
}

#[test]
fn independent_values_request_storage_before_initialization() {
    let program = typed(
        "fn main(){let n=1;let flag=true;let total=1+2;let size=[u8]::SIZE;let named=u64::SIZE;}",
    );
    for (name, kind) in [
        ("n", AllocationKind::Copy),
        ("flag", AllocationKind::Copy),
        ("total", AllocationKind::Copy),
        ("size", AllocationKind::Materialize),
    ] {
        let local = variable(&program, name);
        let id = local.binding.node_id().unwrap();
        let source = local.initializer.node_id();
        assert_eq!(
            local.memory_scope_mutation(),
            Some(Mutation::Batch(vec![
                Mutation::Reserve {
                    value_node_id: id,
                    kind
                },
                Mutation::SetInitialized {
                    value_node_id: id,
                    source_node_id: source
                },
                Mutation::SetBinding {
                    binding_node_id: id,
                    value_node_id: id
                },
            ]))
        );
    }
    let literal = &variable(&program, "n").initializer;
    let id = literal.node_id().unwrap();
    let delta = Node::Expression(literal.clone())
        .memory_scope_mutation()
        .unwrap();
    let Mutation::Batch(items) = delta else {
        panic!()
    };
    assert_eq!(
        items[0],
        Mutation::Reserve {
            value_node_id: id,
            kind: AllocationKind::Create
        }
    );
    assert_eq!(
        items[1],
        Mutation::SetInitialized {
            value_node_id: id,
            source_node_id: None
        }
    );
    assert_eq!(items[2], bind(id, id));

    // Named layout constants are regular paths until semantic resolution.
    let named = variable(&program, "named")
        .initializer
        .memory_scope_mutation()
        .unwrap();
    assert_eq!(
        named.ensure_resolved().unwrap_err().input,
        MemoryInput::ValueOrigin
    );
    assert!(
        variable(&program, "size")
            .initializer
            .memory_scope_mutation()
            .is_none()
    );
}

#[test]
fn handoff_uses_the_result_once_and_aggregate_completion_needs_its_contents() {
    let program = typed(
        r#"fn main(){let text="hello";let unit=();let pair=(1,2);let callback=|value:i64|{};}"#,
    );
    for (name, input) in [
        ("text", None),
        ("unit", None),
        ("pair", Some(MemoryInput::Components)),
        ("callback", Some(MemoryInput::Captures)),
    ] {
        let local = variable(&program, name);
        let value = local.initializer.node_id().unwrap();
        assert_eq!(
            local.memory_scope_mutation(),
            Some(Mutation::SetBinding {
                binding_node_id: local.binding.node_id().unwrap(),
                value_node_id: value,
            })
        );
        let delta = local.initializer.memory_scope_mutation().unwrap();
        assert_eq!(
            delta.ensure_resolved().err().map(|request| &request.input),
            input.as_ref()
        );
    }
}

#[test]
fn saved_operand_facts_are_distinct_from_destination_initialization() {
    let program = typed("fn main(){let x=1;let y=x;y=2;y+=1;}");
    let y = variable(&program, "y");
    let delta = y.memory_scope_mutation().unwrap();
    assert_eq!(
        delta.ensure_resolved().unwrap_err(),
        &UnresolvedMemoryMutation {
            node_id: y.node_id,
            span: y.span,
            input: MemoryInput::Rhs {
                source: y.initializer.node_id().unwrap(),
                destination: y.binding.node_id().unwrap()
            },
        }
    );
    let mut count = 0;
    for assign in program
        .node_ids()
        .filter_map(|id| program.node(id)?.as_any().downcast_ref::<Assignment>())
    {
        count += 1;
        if assign.operator.kind == AssignmentOperatorKind::Assign {
            assert_eq!(
                assign
                    .memory_scope_mutation()
                    .unwrap()
                    .ensure_resolved()
                    .unwrap_err()
                    .input,
                MemoryInput::Destination {
                    source: assign.value.node_id().unwrap(),
                    destination: assign.target.node_id.unwrap()
                }
            );
        } else {
            assert_eq!(assign.memory_scope_mutation(), None);
        }
    }
    assert_eq!(count, 2);
}

#[test]
fn with_entry_opens_the_child_once_and_waits_for_read_origin() {
    let program = typed("fn main(){let x=1;with(read x){let inside=2;}}");
    let entry = first::<WithInstruction>(&program);
    let delta = entry.memory_scope_mutation().unwrap();
    let Mutation::Batch(items) = &delta else {
        panic!()
    };
    assert_eq!(items.len(), 2);
    assert_eq!(
        items[0],
        Mutation::EnterScope {
            scope_node_id: entry.body.node_id.unwrap()
        }
    );
    let missing = delta.ensure_resolved().unwrap_err();
    assert_eq!(missing.input, MemoryInput::ValueOrigin);
    assert_eq!(missing.node_id, entry.bindings[0].node_id());
}

#[test]
fn incoming_formals_reuse_selected_storage() {
    let program = typed("struct S{a:i64;b:i64;}fn take(x: S{a},y:i64){}");
    let x = first::<PartialParameter>(&program);
    let y = first::<WholeParameter>(&program);
    assert_eq!(
        x.memory_scope_mutation(),
        Some(bind(x.name.node_id.unwrap(), x.node_id.unwrap()))
    );
    assert_eq!(
        y.memory_scope_mutation(),
        Some(bind(y.name.node_id.unwrap(), y.node_id.unwrap()))
    );
    assert!(
        first::<StructFieldDefinition>(&program)
            .memory_scope_mutation()
            .is_none()
    );
}

#[test]
fn calls_and_exits_preserve_their_distinct_sites_without_planning() {
    let mut program = typed("fn make()i64{return 1;}fn main()i64{return make();}");
    OwnershipAnalyzer::new().resolve(&mut program).unwrap();
    let function = first::<FunctionDefinition>(&program);
    assert_eq!(
        Node::Item(Item::Function(function.clone())).memory_scope_mutation(),
        None
    );
    let call = first::<CallExpression>(&program);
    let delta = call.memory_scope_mutation().unwrap();
    let request = delta.ensure_resolved().unwrap_err();
    assert_eq!(request.node_id, call.node_id);
    assert_eq!(
        request.input,
        MemoryInput::Call {
            callee: call.callee.node_id().unwrap()
        }
    );
    let exit = program
        .node_ids()
        .find_map(|id| {
            let ret = program
                .node(id)?
                .as_any()
                .downcast_ref::<ReturnInstruction>()?;
            (ret.value.as_ref()?.node_id() == call.node_id).then_some(ret)
        })
        .unwrap();
    assert_eq!(
        exit.memory_scope_mutation()
            .unwrap()
            .ensure_resolved()
            .unwrap_err()
            .input,
        MemoryInput::Exit {
            value: call.node_id
        }
    );
    assert!(program.has_ownership_validation());
    assert!(!program.has_memory_plan());
}

#[test]
fn range_uses_the_existing_call_and_detached_nodes_cannot_fake_success() {
    let program = typed("fn inspect(data:[u8]){let view:=data[0..2];}");
    let range = first::<RangeAccessExpression>(&program);
    let delta = range.memory_scope_mutation().unwrap();
    assert_eq!(range.call.memory_scope_mutation(), Some(delta.clone()));
    assert_eq!(
        delta.ensure_resolved().unwrap_err().node_id,
        range.call.node_id
    );
    let mut local = variable(&program, "view").clone();
    local.node_id = None;
    let delta = local.memory_scope_mutation().unwrap();
    let missing = delta.ensure_resolved().unwrap_err();
    assert_eq!(missing.node_id, None);
    assert_eq!(missing.span, local.span);
    assert_eq!(missing.input, MemoryInput::IndexedOccurrence);
}

#[test]
fn a_symbolic_binding_does_not_authorize_an_invalid_temporary() {
    let mut program = typed("fn main(){let x:=1;}");
    assert!(matches!(
        variable(&program, "x").memory_scope_mutation(),
        Some(Mutation::SetBinding { .. })
    ));
    assert!(OwnershipAnalyzer::new().resolve(&mut program).is_err());
    assert!(!program.has_memory_plan());
}
