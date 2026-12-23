use super::*;

const HEADER: &str = concat!(
    "struct Item{value:i64;new(value:read i64){self.value=value;}}",
    "fn choose(flag:read bool,a:Item,b:Item)Item #(return: a | b) {if flag{return a;}return b;}"
);
fn slot(p: &Program, body: &BodyOwnership, name: &str) -> SlotId {
    body.effects
        .graph
        .blocks
        .iter()
        .flat_map(|b| &b.instructions)
        .find_map(|i| match &i.instruction {
            FlowInstruction::Reserve {
                slot,
                origin: LabelOrigin::Binding(s),
                ..
            } if p.symbols().symbol(*s).is_some_and(|s| s.name == name) => Some(*slot),
            _ => None,
        })
        .unwrap()
}

#[test]
fn source_independent_acquisitions_preserve_four_correlated_restitution_pairs() {
    let mut p = typed(&format!(
        "{HEADER}fn scenario(g:read bool,h:read bool){{let a=Item::new(1);let b=Item::new(2);let c=Item::new(3);let d=Item::new(4);let x=choose(g,a,b);let y=choose(h,c,d);let v=x.value;let w=y.value;}}fn main(){{}}"
    ));
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let declaration = p
        .symbols()
        .symbol(symbol(&p, "scenario"))
        .unwrap()
        .declaration;
    let body = p
        .ownership()
        .unwrap()
        .bodies()
        .find(|b| b.effects.key.declaration == declaration)
        .unwrap();
    let x = Place::whole(slot(&p, body, "x"));
    let y = Place::whole(slot(&p, body, "y"));
    let identities = p.ownership().unwrap().identities();
    let label_name = |position: &OwnershipPosition| {
        identities
            .owner_label(position.owner)
            .and_then(|label| identities.label_origin(label))
            .and_then(|origin| match origin {
                LabelOrigin::Binding(symbol) => p.symbols().symbol(symbol).map(|s| s.name.as_str()),
                _ => None,
            })
    };
    let mut combinations = std::collections::BTreeSet::new();
    for row in body
        .proof
        .steps
        .iter()
        .filter(|row| row.calls.is_empty() && row.source.body == body.effects.key)
    {
        for &(_, point) in &row.endings {
            let links = body.proof.restitution_facts_at(point).unwrap();
            let roots = |name| {
                links
                    .iter()
                    .filter(|link| {
                        link.value.holder.path.is_empty()
                            && label_name(&link.value.holder) == Some(name)
                    })
                    .collect::<Vec<_>>()
            };
            for left in roots("x") {
                for right in roots("y") {
                    let (SavedPredecessor::Owner(a), SavedPredecessor::Owner(b)) =
                        (&left.value.predecessor, &right.value.predecessor)
                    else {
                        panic!()
                    };
                    assert!(matches!(label_name(a), Some("a" | "b")));
                    assert!(matches!(label_name(b), Some("c" | "d")));
                    let terms = left
                        .condition
                        .terms()
                        .iter()
                        .chain(right.condition.terms())
                        .copied()
                        .collect::<Vec<_>>();
                    if body.proof.resources.guards.all_compatible(&terms).unwrap() {
                        combinations.insert((a.address, b.address));
                    }
                }
            }
        }
    }
    assert_eq!(combinations.len(), 4);
    // These are operand identities, not an enumerated environment projection.
    assert_ne!(x.slot, y.slot);
    let choose = p
        .symbols()
        .symbol(symbol(&p, "choose"))
        .unwrap()
        .declaration;
    assert_eq!(
        p.ownership()
            .unwrap()
            .effects()
            .contract(&crate::body_typer::BodyKey {
                declaration: choose,
                arguments: vec![]
            })
            .unwrap()
            .return_sites()
            .len(),
        2
    );
    assert!(
        body.proof
            .steps
            .iter()
            .any(|row| row.calls.len() >= 1 && row.source.body != body.effects.key)
    );
}

#[test]
fn a_known_source_flag_does_not_narrow_the_declared_return_source_set() {
    let mut p = typed(&format!(
        "{HEADER}fn scenario(g:read bool){{let a=Item::new(1);let b=Item::new(2);{{let x=choose(g,a,b);if g{{let n=b.value;}}else{{let n=a.value;}}}}let n=a.value;let m=b.value;}}fn main(){{}}"
    ));
    let errors = OwnershipAnalyzer::new().resolve(&mut p).unwrap_err();
    assert!(errors.iter().any(|e| matches!(e.error,
        ValidationError::Inactive(_) | ValidationError::Unavailable(_))), "{errors:?}");
    assert!(p.ownership().is_none());
}

#[test]
fn source_unconditional_access_and_mutated_guard_cannot_use_an_old_acquisition_choice() {
    for body in [
        "fn scenario(g:read bool){let a=Item::new(1);let b=Item::new(2);let x=choose(g,a,b);let n=a.value;}",
        "fn scenario(g:bool){let a=Item::new(1);let b=Item::new(2);let x=choose(g,a,b);g=false;if g{}else{let n=a.value;}}",
    ] {
        let mut p = typed(&format!("{HEADER}{body}fn main(){{}}"));
        let errors = OwnershipAnalyzer::new().resolve(&mut p).unwrap_err();
        assert!(
            errors.iter().any(|e| matches!(
                e.error,
                ValidationError::Inactive(_) | ValidationError::Unavailable(_)
            )),
            "{errors:?}"
        );
        assert!(p.ownership().is_none());
    }
}

#[test]
fn a_mutable_call_forgets_boolean_contents_instead_of_importing_its_body_postvalue() {
    let mut p = typed(
        "fn set(flag:bool){flag=true;}fn scenario(g:bool){set(g);if g{}else{let n=1;}}fn main(){}",
    );
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let scenario = p
        .symbols()
        .symbol(symbol(&p, "scenario"))
        .unwrap()
        .declaration;
    let setter = p.symbols().symbol(symbol(&p, "set")).unwrap().declaration;
    let body = p
        .ownership()
        .unwrap()
        .bodies()
        .find(|b| b.effects.key.declaration == scenario)
        .unwrap();
    assert!(body.proof.steps.iter().any(|row| row.calls.is_empty() && matches!(&row.operation,Some(ProofOperation::Call{instruction:FlowInstruction::Invoke{callee,..},..})if callee.declaration==setter)));
    let (block, yes, no) = body
        .effects
        .graph
        .blocks
        .iter()
        .enumerate()
        .find_map(|(i, block)| match &block.terminator {
            Terminator::TestBoolean { yes, no, .. } => Some((BlockId(i), yes.target, no.target)),
            _ => None,
        })
        .unwrap();
    let successors: Vec<_> = body
        .proof
        .steps
        .iter()
        .filter(|row| row.calls.is_empty() && row.block == block)
        .flat_map(|row| row.edges.iter().map(|(_, target, _)| *target))
        .collect();
    assert!(successors.contains(&yes));
    // The header permits mutation but does not promise the value true.
    // Both continuations must be checked; no body-derived Boolean postvalue
    // is silently imported into this signature-only caller.
    assert!(successors.contains(&no));
}

#[test]
fn unchanged_false_recursive_flag_has_no_returning_swapped_origin_or_reachable_postcall_misuse() {
    let mut p = recursive_fixture(true);
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let info = p.ownership().unwrap();
    let body = info
        .bodies()
        .find(|b| info.effects().contract(&b.effects.key).unwrap().recursive)
        .unwrap();
    let origins = returned_input_origins(&body.proof);
    assert_eq!(origins, std::collections::BTreeSet::from([1]));
    assert!(
        !info
            .effects()
            .contract(&body.effects.key)
            .unwrap()
            .guarded_model
            .as_ref()
            .unwrap()
            .steps
            .is_empty()
    );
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
    let ast::Item::Function(choose) = &mut file.items[0] else {
        panic!()
    };
    let mut ret = choose.body.statements.pop().unwrap();
    choose
        .body
        .statements
        .extend(run.body.statements[2..].iter().cloned());
    let ast::Statement::Return(r) = &mut ret else {
        panic!()
    };
    r.value = Some(ownership_expression("NAME", "result"));
    choose.body.statements.push(ret);
    let mut p = typed_ownership_file(file);
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
}
