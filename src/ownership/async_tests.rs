use super::*;

fn validate(source: &str) -> Program {
    let mut p = typed(source);
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    p
}

fn two_inputs(again: &str) -> Program {
    // Compose parsed components to isolate ownership from the parser's expensive
    // two-name argument alternatives. Every semantic pass still runs normally.
    let mut file = parsed(&format!(
        "async fn first(a:str)str #(return: a) {{yield;return a;}}async fn run(a:str){{let result=first(a).await;let again:={again};}}"
    ));
    for item in &mut file.items {
        let ast::Item::Function(function) = item else {
            panic!()
        };
        let mut parameter = function.header.parameters[0].clone();
        let ast::Parameter::Whole(p) = &mut parameter else {
            panic!()
        };
        p.name.text = "b".into();
        function.header.parameters.push(parameter);
    }
    let ast::Item::Function(run) = &mut file.items[1] else {
        panic!()
    };
    let ast::Statement::Variable(binding) = &mut run.body.statements[0] else {
        panic!()
    };
    let ast::Expression::Await(awaited) = &mut binding.initializer else {
        panic!()
    };
    let ast::Expression::Call(call) = &mut *awaited.operand else {
        panic!()
    };
    let mut argument = call.arguments[0].clone();
    argument.value = ownership_expression("NAME", "b");
    call.arguments.push(argument);
    typed_ownership_file(file)
}

#[test]
fn async_calls_have_generated_future_types_and_awaited_outputs() {
    let p = validate(
        "async fn work(value:i64)i64 #(return: value) {yield;return value;}async fn run(){let result=work(1).await;}",
    );
    let call = p
        .call_types()
        .resolved()
        .find(|c| c.declaration == p.symbols().symbol(symbol(&p, "work")).unwrap().declaration)
        .unwrap();
    assert!(matches!(
        p.types().get(call.return_type),
        Some(Type::Future(_))
    ));
    let work = p.symbols().symbol(symbol(&p, "work")).unwrap().declaration;
    assert!(
        p.ownership()
            .unwrap()
            .bodies()
            .find(|b| b.effects.key.declaration == work)
            .unwrap()
            .proof
            .suspensions
            .len()
            > 0
    );
}

#[test]
fn creation_acquires_immediately_but_does_not_execute_mutation() {
    let p = validate(
        "async fn update(value:i64){value=42;}fn run(value:read i64){let future=update(value);}",
    );
    let run = p.symbols().symbol(symbol(&p, "run")).unwrap().declaration;
    let proof = &p
        .ownership()
        .unwrap()
        .bodies()
        .find(|b| b.effects.key.declaration == run)
        .unwrap()
        .proof;
    assert!(
        proof
            .steps
            .iter()
            .flat_map(|s| proof.regional_actions(s))
            .all(|(_, a)| a.kind != ActionKind::Mutate)
    );
    let mut p = typed(
        "async fn update(value:i64){value=42;}fn run(value:i64){let future=update(value);value=2;}",
    );
    assert!(OwnershipAnalyzer::new().resolve(&mut p).is_err());
}

#[test]
fn awaiting_checks_effective_read_and_consumes_the_descriptor() {
    let mut p = typed(
        "async fn update(value:i64){value=42;}async fn run(value:read i64){update(value).await;}",
    );
    assert!(
        OwnershipAnalyzer::new()
            .resolve(&mut p)
            .unwrap_err()
            .iter()
            .any(|e| matches!(e.error, ValidationError::ReadOnly(_)))
    );
    let mut p =
        typed("async fn work(){}async fn run(){let future=work();future.await;future.await;}");
    assert!(OwnershipAnalyzer::new().resolve(&mut p).is_err());
}

#[test]
fn suspended_acquisitions_resume_and_have_shared_destruction_proofs() {
    let p = validate("async fn work(value:str){let acquired:=value;yield;}");
    let proof = &p.ownership().unwrap().bodies().next().unwrap().proof;
    let suspension = &proof.suspensions[0];
    assert!(proof.storage.frames(suspension.point).len() > 1);
    assert!(!suspension.destruction.is_empty());
    assert_eq!(
        proof
            .storage
            .frames(*suspension.endings.last().unwrap())
            .len(),
        1
    );
    assert!(
        suspension
            .destruction
            .iter()
            .all(|&index| matches!(proof.events[index].witness, GuardedWitness::Action(_)))
    );
    assert!(
        suspension
            .destruction
            .iter()
            .filter_map(|&index| match &proof.events[index].witness {
                GuardedWitness::Action(action) => Some(action),
                _ => None,
            })
            .any(|a| a.kind == ActionKind::Restore)
    );
}

#[test]
fn suspension_is_rejected_outside_async_including_synchronous_closures() {
    for source in [
        "fn run(){yield;}",
        "async fn work(){}fn run(){work().await;}",
        "async fn run(){let f=|n:i64|{yield;};}",
        "async fn run(){let value=1;value.await;}",
        "async fn work()i64{return 1;}fn run(){let value:i64=work();}",
    ] {
        let mut p = Program::new(parsed(source));
        crate::resolver::Resolver::new().resolve(&mut p).unwrap();
        assert!(
            crate::type_analysis::TypeAnalyzer::new()
                .resolve(&mut p)
                .is_err(),
            "{source}"
        );
        assert!(!p.has_ownership_validation());
    }
}

#[test]
fn awaiting_generic_future_arguments_and_question_results_preserves_boundaries() {
    validate(
        "async fn child(){yield;}#(type:F)async fn drive(task:retain F){task.await;}async fn run(){drive(child()).await;}",
    );
    validate(
        "enum Maybe{Some(str),#(?)None}async fn work(value:str)Maybe #(return:value){return Maybe::Some(value);}async fn run(value:str)Maybe #(return:value){let result=work(value).await?;return Maybe::Some(result);}",
    );
}

#[test]
fn type_and_ownership_publication_keep_async_data_self_contained() {
    let mut p = typed(
        "async fn work(value:str){yield;}fn prepare(value:str)work #(return:value){return work(value);}",
    );
    let ast = p.ast().clone();
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let before = p.clone();
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    assert_eq!(p.ast(), &ast);
    assert_eq!(p.typing(), before.typing());
    assert_eq!(
        p.ownership().unwrap().bodies().len(),
        before.ownership().unwrap().bodies().len()
    );
    let old = p.clone();
    let scalar = p
        .types()
        .iter()
        .find(|(_, t)| matches!(t, Type::Unit))
        .unwrap()
        .0;
    p.intern_type(Type::Tuple(vec![scalar, scalar])).unwrap();
    assert!(!p.has_ownership_validation());
    assert!(old.has_ownership_validation());
}

#[test]
fn prepared_child_futures_contribute_to_parent_sendness() {
    let source = "struct Local:!send{new(){}}async fn child(value:Local){yield;}async fn parent(){child(Local::new()).await;}#(type:F)fn accept(task:retain send F){}fn run(){accept(parent());}";
    let mut p = Program::new(parsed(source));
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    let errors = crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap_err();
    assert!(errors.iter().any(|e| e.stage == "send contracts"));
}

#[test]
fn synchronous_helpers_and_nested_futures_use_existing_call_contracts() {
    validate(
        "fn increment(value:i64)i64{return value+1;}async fn child(value:i64)i64{yield;return increment(value);}async fn parent(value:i64)i64{return child(value).await;}",
    );
}

#[test]
fn awaiting_a_method_captures_its_receiver_and_restores_it_afterward() {
    validate(
        "struct Counter{value:i64;async fn update(self){yield;self.value=42;}}async fn run(value:Counter){value.update().await;let again:=value;}",
    );
    let mut p = typed(
        "struct Counter{async fn update(self){yield;}}fn run(value:Counter){let future=value.update();let again:=value;}",
    );
    assert!(OwnershipAnalyzer::new().resolve(&mut p).is_err());
}

#[test]
fn awaited_results_keep_only_the_obligations_they_actually_carry() {
    let mut p = two_inputs("b");
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    let mut p = two_inputs("a");
    assert!(OwnershipAnalyzer::new().resolve(&mut p).is_err());
    validate(
        "async fn first(value:i64)i64 #(return: value) {yield;return value;}async fn run(value:i64){let result=first(value).await;value=42;result=3;}",
    );
}

#[test]
fn future_moves_preserve_capture_debt_and_unstarted_cleanup() {
    validate(
        "async fn work(value:str){yield;}fn run(value:str){{let future=work(value);let moved=future;}let again:=value;}",
    );
    let mut p = typed(
        "async fn work(value:str){yield;}async fn run(value:str){let future=work(value);let borrowed:=future;borrowed.await;}",
    );
    assert!(OwnershipAnalyzer::new().resolve(&mut p).is_err());
}

#[test]
fn constants_remain_owner_free_through_deferred_capture_and_await() {
    let mut p = typed_constant_fixture(
        "const TEXT:str=\"value\";async fn identity(value:read str)str #(return: value) {yield;return value;}async fn run(){let result=identity(TEXT).await;}",
    );
    assert!(
        OwnershipAnalyzer::new()
            .resolve(&mut p)
            .unwrap_err()
            .iter()
            .any(|e| matches!(e.error, ValidationError::ConstantAssignment(_)))
    );
    let mut p = typed_constant_fixture(
        "const TEXT:str=\"value\";async fn inspect(value:read str){yield;}async fn run(){inspect(TEXT).await;}",
    );
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
}

#[test]
fn concrete_generic_async_bodies_keep_saved_future_and_await_types() {
    validate(
        "#(type:T)async fn identity(value:T)T #(return: value) {yield;return value;}async fn run(value:str){let result=identity(value).await;}",
    );
}

#[test]
fn synchronous_factories_can_name_and_return_generated_futures() {
    validate(
        "async fn work(value:str)str #(return: value) {yield;return value;}fn prepare(value:str)work #(return:value){return work(value);}async fn run(value:str){let result=prepare(value).await;}",
    );
    validate(
        "#(type:T)async fn work(value:T)T #(return: value) {yield;return value;}#(type:U)fn prepare(value:U)work<U> #(return:value){return work(value);}async fn run(value:str){let result=prepare(value).await;}",
    );
    validate(
        "struct Counter{async fn read(self)i64{yield;return 1;}}fn prepare(value:Counter)Counter::read #(return:value){return value.read();}async fn run(value:Counter){let result=prepare(value).await;}",
    );
}

#[test]
fn synchronous_factory_effects_run_before_the_returned_future_is_driven() {
    let mut p = typed(
        "async fn work(value:read i64){yield;}fn prepare(value:i64)work{value=42;return work(value);}fn run(value:read i64){let task=prepare(value);}",
    );
    assert!(OwnershipAnalyzer::new().resolve(&mut p).is_err());
}

#[test]
fn partial_captures_keep_field_selection_and_restitution_across_suspension() {
    validate(
        "#(type:T)struct Item{first:T;second:i64;}#(type:U)async fn work(value:Item<U>{first}){yield;}async fn run(value:Item<str>){work(value).await;let again:=value;}",
    );

    validate(
        "struct Item{first:str;second:i64;}async fn work(value:Item{first}){yield;}fn prepare(value:Item)work #(return:value.first){return work(value);}async fn run(value:Item){prepare(value).await;let again:=value;}",
    );
    validate(
        "struct Item{first:str;second:i64;}async fn work(value:Item{first}){yield;}async fn run(value:Item){work(value).await;let again:=value;}",
    );
}

#[test]
fn recursive_async_effects_use_the_shared_contract_fixed_point() {
    let p = validate("async fn cycle(value:i64){yield;cycle(value).await;}");
    let info = p.ownership().unwrap();
    assert!(info.bodies().all(|b| b.proof.root_returns.is_empty()));
    assert!(
        info.effects()
            .iter()
            .all(|c| info.effects().contract(&c.key).unwrap().proved)
    );
    assert!(info.bodies().any(|b| !b.proof.suspensions.is_empty()));
}

#[test]
fn send_follows_captures_and_locals_retained_at_suspension() {
    for (body, allowed) in [
        ("yield;", true),
        ("let local=Local::new();yield;", false),
        ("{let local=Local::new();}yield;", true),
    ] {
        let source = format!(
            "struct Local:!send{{new(){{}}}}#(type:F)fn accept(task:retain send F){{}}async fn work(){{{body}}}fn run(){{accept(work());}}"
        );
        let mut p = Program::new(parsed(&source));
        crate::resolver::Resolver::new().resolve(&mut p).unwrap();
        let verdict = crate::type_analysis::TypeAnalyzer::new().resolve(&mut p);
        assert_eq!(verdict.is_ok(), allowed, "{source}: {verdict:?}");
        if !allowed {
            assert!(
                verdict
                    .unwrap_err()
                    .iter()
                    .any(|e| e.stage == "send contracts")
            );
        }
    }
    let mut p = Program::new(parsed(
        "struct Local:!send{}#(type:F)fn accept(task:retain send F){}async fn work(value:Local){yield;}fn run(value:Local){accept(work(value));}",
    ));
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    assert!(
        crate::type_analysis::TypeAnalyzer::new()
            .resolve(&mut p)
            .is_err()
    );
    validate(
        "struct Local:!send{}async fn work(value:Local){yield;}async fn run(value:Local){work(value).await;}",
    );
}

#[test]
fn bracket_range_calls_share_lazy_async_acquisition_and_await_restitution() {
    let mut source = parsed(
        "struct Data{value:i64;async fn range(self,start:i64,end:i64)i64 #(return:self.value){yield;return self.value;}}",
    );
    source.items.extend(
        parsed("async fn read(data:Data)i64{let result=data[0..1].await;return result;}").items,
    );
    let mut p = typed_ownership_file(source);
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    assert!(
        p.call_types()
            .resolved()
            .any(|c| matches!(p.types().get(c.return_type), Some(Type::Future(_))))
    );
    assert!(
        p.ownership()
            .unwrap()
            .bodies()
            .any(|b| !b.proof.suspensions.is_empty())
    );
}
