use super::*;

fn live_result(source: &str, name: &str) -> Result<(), ValidationError> {
    let program = crate::ownership::integration_tests::typed(source);
    let report = |declaration, node, error| crate::ownership::OwnershipError {
        declaration,
        node,
        error,
        span: None,
        detail: None,
    };
    let mut prepared = crate::ownership::analysis::prepare(&program, &report).unwrap();
    prepared.effects.generate_finalizers(&prepared.shapes);
    let declaration = program
        .symbols()
        .lookup(program.root_scope(), name)
        .and_then(|s| program.symbols().symbol(s))
        .unwrap()
        .declaration;
    let key = prepared
        .keys
        .iter()
        .find(|k| k.declaration == declaration)
        .unwrap()
        .clone();
    let code = prepared.effects.entries[&key].clone();
    let mut ids = OwnershipIdentities::new();
    let mut engine = Engine::new(&mut ids, program.symbols(), &prepared.types);
    let entry = engine.body_entry_parametric_evolving(&code, &prepared.shapes)?;
    let inputs = entry.resources;
    // This finite integration oracle uses the historical controller solely to
    // reach actual exits. The checker receives only current state and the saved
    // interface; it never receives or reads that controller's proof publisher.
    let mut checked = 0;
    let mut runner = EvolvingFlowRunner::new(
        &prepared.effects,
        |engine: &Engine<'_>,
         state: &mut EvolvingScopeState,
         point: &EvolvingFlowPoint,
         _,
         event| {
            if point.body == key && point.calls.is_empty() {
                if let EvolvingFlowEvent::Return(returned) = event {
                    checked += 1;
                    engine.check_live_return(state, &code, &inputs, &returned)?;
                }
            }
            Ok(())
        },
    );
    runner
        .run(&mut engine, &code, entry.state)
        .map_err(|error| error.error)?;
    drop(runner);
    assert!(checked > 0);
    Ok(())
}

#[test]
fn live_return_check_rejects_an_undeclared_input_relationship() {
    assert!(matches!(
        live_result(
            "struct Item{new(){}}fn f(value:Item)Item{return value;}",
            "f"
        ),
        Err(ValidationError::ReturnRelationship { .. })
    ));
}

#[test]
fn live_return_check_accepts_the_declared_source_and_an_independent_path() {
    live_result("struct Item{new(){}}fn f(flag:read bool,value:Item)Item #(return:value){if flag{return value;}return Item::new();}", "f").unwrap();
}

#[test]
fn live_return_check_preserves_alternatives_and_joint_group_distinctions() {
    let body = "struct Item{new(){}}fn f(flag:read bool,a:Item,b:Item)Item CONTRACT {if flag{return a;}return b;}";
    live_result(&body.replace("CONTRACT", "#(return:a|b)"), "f").unwrap();
    assert!(matches!(
        live_result(&body.replace("CONTRACT", "#(return:(a,b))"), "f"),
        Err(ValidationError::ReturnRelationship { .. })
    ));
}
