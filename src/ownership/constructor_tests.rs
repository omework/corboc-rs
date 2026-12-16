use super::*;

fn validate(source: &str) -> Program {
    let mut p = typed(source);
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    p
}

#[test]
fn construction_reserves_self_initializes_fields_and_publishes_saved_signature() {
    let p = validate(
        "struct Config{port:u16;new(port:u16){self.port=port;}}fn run(){let config=Config::new(8080);}",
    );
    let node = p
        .node_ids()
        .find(|&n| {
            p.node(n)
                .unwrap()
                .as_any()
                .is::<ast::ConstructorDefinition>()
        })
        .unwrap();
    let constructor = p.signatures().constructor_at(node).unwrap();
    assert!(matches!(
        p.types().get(constructor.constructed_type),
        Some(Type::Struct { .. })
    ));
    assert!(p.signature_of(node).unwrap().receiver.is_none());
    assert_eq!(
        p.type_of_symbol(constructor.self_value.symbol),
        Some(constructor.constructed_type)
    );
    let body = p
        .ownership()
        .unwrap()
        .bodies()
        .find(|b| b.effects.key.declaration == node)
        .unwrap();
    assert!(
        body.proof
            .steps
            .iter()
            .flat_map(|s| &s.actions)
            .any(|(_, a)| a.kind == ActionKind::Reserve)
    );
    assert!(
        body.proof
            .steps
            .iter()
            .flat_map(|s| &s.actions)
            .any(|(_, a)| a.kind == ActionKind::CompleteInitialization)
    );
}

#[test]
fn every_successful_constructor_exit_requires_initialized_fields() {
    for source in [
        "struct Config{port:u16;new(){}}",
        "struct Config{port:u16;new(flag:bool){if flag{self.port=1;}}}",
        "struct Config{port:u16;new(){return;self.port=1;}}",
        "struct Config{port:u16;new(){let value=self.port;self.port=1;}}",
        "struct Config{port:u16;new(){inspect(self);self.port=1;}}fn inspect(value:Config){}",
    ] {
        let mut p = typed(source);
        assert!(
            OwnershipAnalyzer::new().resolve(&mut p).is_err(),
            "{source}"
        );
        assert!(!p.has_ownership_validation());
    }
    validate("struct Empty{new(){}}fn run(){let empty=Empty::new();}");
    validate(
        "struct Config{port:u16;new(flag:bool){if flag{self.port=1;return;}self.port=2;}}fn run(flag:bool){let config=Config::new(flag);}",
    );
}

#[test]
fn constructors_preserve_temporary_fields_and_enforce_existing_contracts() {
    validate(
        "struct Holder{value:str;new(value:str){self.value:=value;}}fn run(value:str){{let holder=Holder::new(value);}let again:=value;}",
    );
    for source in [
        "struct Holder{value:str;new(value:str){self.value=value;}}",
        "struct Holder{value:str;new(value:str){self.value:=value;self.value:=value;}}",
        "struct Holder{value:i64;new(value:read i64){value=42;self.value=value;}}",
    ] {
        let mut p = typed(source);
        assert!(
            OwnershipAnalyzer::new().resolve(&mut p).is_err(),
            "{source}"
        );
    }
    validate(
        "struct Holder{value:str;new(value:retain str){self.value=value;}}fn run(value:retain str){let holder=Holder::new(value);}",
    );
}

#[test]
fn constructors_support_nested_and_concrete_generic_construction() {
    validate(
        "#(type:T)struct Holder{value:T;new(value:T){self.value:=value;}}fn run(value:str){{let holder=Holder<str>::new(value);}let again:=value;}",
    );
    validate(
        "struct Inner{number:i64;new(){self.number=1;}}struct Outer{value:Inner;new(){self.value=Inner::new();}}fn run(){let value=Outer::new();}",
    );
}

#[test]
fn constructor_resolution_checks_duplicates_returns_and_required_definitions() {
    for source in [
        "struct Item{new(){}new(){}}",
        "struct Item{}fn run(){let item=Item::new();}",
    ] {
        let mut p = Program::new(parsed(source));
        assert!(
            crate::resolver::Resolver::new().resolve(&mut p).is_err(),
            "{source}"
        );
    }
    for source in [
        "struct Item{new(){return 1;}}",
        "struct Item{new(){return self;}}",
        "fn helper(){}struct Item{new(){return helper();}}",
        "struct Item{new(){1}}",
        "struct Item{new(){yield;}}",
        "async fn work(){}struct Item{new(){work().await;}}",
    ] {
        let mut p = Program::new(parsed(source));
        crate::resolver::Resolver::new().resolve(&mut p).unwrap();
        assert!(
            crate::type_analysis::TypeAnalyzer::new()
                .resolve(&mut p)
                .is_err(),
            "{source}"
        );
        assert!(!p.has_type_resolution());
    }
}

#[test]
fn construction_integrates_cleanup_async_send_and_resource_invalidation() {
    let mut p = validate(
        "struct Item{value:i64;new(){self.value=1;}fn clean(self){self.value=2;}}async fn run(){let item=Item::new();yield;}",
    );
    let saved = p.clone();
    let before = p.ast().clone();
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    assert_eq!(p.ast(), &before);
    assert!(
        p.constructor_of(
            p.node_ids()
                .find(|&n| p
                    .node(n)
                    .unwrap()
                    .as_any()
                    .is::<ast::ConstructorDefinition>())
                .unwrap()
        )
        .is_some()
    );
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    assert!(!p.has_ownership_validation());
    assert!(saved.has_ownership_validation());
    let mut p = Program::new(parsed(
        "struct Local:!send{new(){}}#(type:T)fn accept(value:retain send T){}fn run(){accept(Local::new());}",
    ));
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    assert!(
        crate::type_analysis::TypeAnalyzer::new()
            .resolve(&mut p)
            .is_err()
    );
}

#[test]
fn constructor_visibility_uses_the_existing_module_rules() {
    for (visibility, allowed) in [("", false), ("pub ", true)] {
        let mut p = Program::new(parsed("use util::Item;fn run(){let item=Item::new();}"));
        p.add_module(
            "util",
            parsed(&format!("pub struct Item{{{visibility}new(){{}}}}")),
        )
        .unwrap();
        let result = crate::resolver::Resolver::new().resolve(&mut p);
        assert_eq!(result.is_ok(), allowed, "{result:?}");
        if allowed {
            crate::type_analysis::TypeAnalyzer::new()
                .resolve(&mut p)
                .unwrap();
            OwnershipAnalyzer::new().resolve(&mut p).unwrap();
        }
    }
}
