use super::*;

fn checked(source: &str) -> Result<StateOwnershipValidation, Vec<OwnershipError>> {
    let program = crate::ownership::integration_tests::typed(source);
    let result = OwnershipAnalyzer::new().check_mutations(&program);
    assert!(
        program.ownership().is_none(),
        "state-only validation cannot publish a legacy physical proof"
    );
    result
}

#[test]
fn source_pipeline_checks_current_state_without_a_published_proof() {
    let result = checked("fn main()i64{let value=42;return value;}").unwrap();
    assert_eq!(result.bodies, 1);
    assert_eq!(result.levels, 1);
    assert!(result.finalizers > 0);
}

#[test]
fn parameter_contract_application_and_body_conformance_are_separate_levels() {
    let result = checked("fn identity(value:i64)i64 #(return:value){return value;}fn main()i64{let value=42;let result=identity(value);return value;}").unwrap();
    assert_eq!(result.bodies, 2);
    assert_eq!(result.levels, 2);
}

#[test]
fn scalar_write_authorization_is_left_to_the_permission_pass() {
    checked("fn update(value:read i64){value+=1;}fn main(){let value=1;update(value);}").unwrap();
}

#[test]
fn a_false_declared_return_is_rejected_when_the_later_body_is_checked() {
    let errors = checked("struct Item{new(){}}fn bad(value:Item)Item{return value;}fn main(){let value=Item::new();let result=bad(value);}").unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| matches!(e.error, ValidationError::ReturnRelationship { .. }))
    );
}

#[test]
fn broad_return_sources_mask_both_candidates_without_a_flag_mapping() {
    let errors = checked("struct Item{new(){}}fn inspect(value:read Item){}fn choose(flag:read bool,a:Item,b:Item)Item #(return:a|b){if flag{return a;}return b;}fn main(){let a=Item::new();let b=Item::new();let result=choose(true,a,b);inspect(a);}").unwrap_err();
    assert!(errors.iter().any(|e| matches!(
        e.error,
        ValidationError::Inactive(_) | ValidationError::Unavailable(_)
    )));
}

#[test]
fn exact_live_loop_reentry_closes_without_instruction_recording() {
    let result = checked("fn main()i64{let n=0;while n<2{n+=1;}return n;}").unwrap();
    assert!(result.instructions < 1000);
}

#[test]
fn a_loop_cannot_consume_the_same_input_twice() {
    assert!(
        checked("fn consume(value:retain i64){}fn main(){let value=1;loop{consume(value);}}")
            .is_err()
    );
}

#[test]
fn recursion_uses_its_signature_without_reentering_the_body() {
    let result = checked("fn count(flag:bool)i64{if flag{return 1;}return count(flag);}fn main()i64{return count(true);}").unwrap();
    assert_eq!(result.bodies, 2);
    assert_eq!(result.levels, 2);
    assert!(result.instructions < 1000);
}

#[test]
fn joint_return_mapping_never_falls_back_to_the_callee_graph() {
    let result = checked("struct Item{new(){}}fn pair(a:Item,b:Item)(Item,Item) #(return:(a,b)){return (a,b);}fn main(){let a=Item::new();let b=Item::new();pair(a,b);}").unwrap();
    assert_eq!(result.bodies, 3);
    assert_eq!(result.levels, 2);
}

#[test]
fn unused_invalid_concrete_bodies_are_still_checked() {
    assert!(checked("fn consume(value:retain i64){}fn unused(){let value=1;consume(value);consume(value);}fn main(){}").is_err());
}

#[test]
fn unknown_scalar_sequence_prefix_adds_no_contained_ownership_obligations() {
    let result = checked("struct Bytes{data:[u8];new(){}}fn make()Bytes{let value=Bytes::new();return value;}fn main(){let value=make();value.data.push(1);}").unwrap();
    assert_eq!(result.bodies, 3);
}

#[test]
fn live_return_visits_only_the_selected_enum_payload() {
    checked("enum Choice{Value(i64),Empty}fn choose(flag:read bool)Choice{if flag{return Choice::Empty;}return Choice::Value(42);}fn main(){choose(true);}").unwrap();
}

#[test]
fn a_selected_payload_still_contributes_its_actual_input_debt() {
    let errors = checked("struct Item{new(){}}enum Choice{Value(Item),Empty}fn wrap(value:Item)Choice{return Choice::Value(value);}fn main(){let value=Item::new();wrap(value);}").unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| matches!(e.error, ValidationError::ReturnRelationship { .. }))
    );
}

#[test]
fn incoming_non_scalar_prefix_and_explicit_insertion_share_typed_finalization() {
    let checked = checked("struct Item{new(){}}struct Items{data:[Item];new(){}}fn make()Items{return Items::new();}fn main(){let items=make();let item=Item::new();items.data.push(item);}").unwrap();
    assert_eq!(checked.bodies, 4);
    assert!(checked.finalizers > 0);
}

#[test]
fn awaiting_collects_the_consumed_futures_body_at_the_next_level() {
    let result = checked("async fn value()i64{return 1;}async fn run()i64{return value().await;}fn main(){let future=run();}").unwrap();
    assert_eq!(result.bodies, 3);
    assert_eq!(result.levels, 2);
}
