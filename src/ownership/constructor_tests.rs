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
            .flat_map(|s| body.proof.regional_actions(s))
            .any(|(_, a)| a.kind == ActionKind::Reserve)
    );
    assert!(
        body.proof
            .steps
            .iter()
            .flat_map(|s| body.proof.regional_actions(s))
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
fn constructors_require_owned_fields_and_enforce_existing_contracts() {
    for source in [
        "struct Holder{value:str;new(value:str) #(return: value) {self.value=value;}}",
        "struct Holder{value:str;new(value:str) #(return: value) {self.value:=value;self.value:=value;}}",
        "struct Holder{value:i64;new(value:read i64){value=42;self.value=value;}}",
    ] {
        let mut p = typed(source);
        assert!(
            OwnershipAnalyzer::new().resolve(&mut p).is_err(),
            "{source}"
        );
    }
    validate(
        "struct Holder{value:str;new(value:retain str) #(return: value) {self.value=value;}}fn run(value:retain str){let holder=Holder::new(value);}",
    );
}

#[test]
fn constructors_support_nested_and_concrete_generic_construction() {
    validate(
        "#(type:T)struct Holder{value:T;new(value:retain T) #(return: value) {self.value=value;}}fn run(value:retain str){let holder=Holder<str>::new(value);let again:=holder.value;}",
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

#[test]
fn core07_checks_the_staged_value_before_field_initialization_or_replacement() {
    for source in [
        "struct Holder{value:str;new(value:str) #(return:value){self.value:=value;}}",
        "struct Holder{value:i64;new(value:i64){self.value:=value;}}",
        concat!(
            "struct Item{new(){}}fn identity(x:Item)Item #(return:x){return x;}",
            "struct Holder{value:Item;new(x:Item) #(return:x){self.value=identity(x);}}",
        ),
        concat!(
            "struct Item{new(){}}fn identity(x:Item)Item #(return:x){return x;}",
            "struct Holder{value:Item;new(){self.value=Item::new();}}",
            "fn replace(h:Holder,x:Item,flag:bool){if flag{h.value=identity(x);}}",
        ),
        concat!(
            "struct Item{new(){}}enum Choice{Value(Item),Empty}",
            "struct Holder{value:Choice;new(x:Item) #(return:x){self.value=Choice::Value(x);}}",
        ),
        concat!(
            "struct Item{new(){}}fn pair(a:Item,b:Item)(Item,Item) #(return:(a,b)){return (b,a);}",
            "struct Holder{value:(Item,Item);new(a:Item,b:Item) #(return:(a,b)){self.value=pair(a,b);}}",
        ),
    ] {
        let mut p = typed(source);
        let local = OwnershipAnalyzer::new().check_mutations(&p).unwrap_err();
        assert!(
            local
                .iter()
                .any(|e| matches!(e.error, ValidationError::FieldRestitution(_))),
            "{source}: {local:?}"
        );
        let errors = OwnershipAnalyzer::new().resolve(&mut p).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| matches!(e.error, ValidationError::FieldRestitution(_))
                    && e.to_string().contains("'value'")
                    && e.span.is_some()),
            "{source}: {errors:?}"
        );
        assert!(p.ownership().is_none());
    }
}

#[test]
fn core07_keeps_temporary_access_from_fields_and_definitive_replacement() {
    let p = validate(concat!(
        "struct Item{new(){}}struct Holder{value:Item;count:i64;",
        "new(x:retain Item,n:i64) #(return:x){self.value=x;self.count=n;}}",
        "fn use_holder(h:Holder){{let temp:=h.value;h.count=3;}h.value=Item::new();}",
        "fn main(){let item=Item::new();let n=1;let h=Holder::new(item,n);",
        "use_holder(h);let temp:=h.value;let copy=n;}",
    ));
    let info = p.ownership().unwrap();
    assert!(info.is_complete());
    let declaration = p.signature(symbol(&p, "use_holder")).unwrap().declaration;
    let entry = &info
        .bodies()
        .find(|b| b.effects.key.declaration == declaration)
        .unwrap()
        .proof
        .entry;
    assert!(entry.input_modes.is_empty());
    assert_eq!(entry.origins.len(), 3); // h, h.value, h.count
}

#[test]
fn core07_checks_sequence_contents_on_insert_and_on_restitution() {
    for body in [
        "store.value.push(Choice::Value(item));",
        "{let values:=store.value;values.push(Choice::Value(item));}",
    ] {
        let mut p = typed(&format!(
            "struct Item{{new(){{}}}}enum Choice{{Value(Item),Empty}}\
             struct Store{{value:[Choice];new(){{}}}}\
             fn main(){{let item=Item::new();let store=Store::new();{body}}}"
        ));
        let errors = OwnershipAnalyzer::new().resolve(&mut p).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| matches!(e.error, ValidationError::FieldRestitution(_))),
            "{body}: {errors:?}"
        );
        assert!(p.ownership().is_none());
    }
    validate(concat!(
        "enum Choice{Value(i64),Empty}struct Store{value:[Choice];new(){}}",
        "fn main(){let store=Store::new();{let values:=store.value;values.push(Choice::Value(42));}",
        "let owned:=store.value;}",
    ));
}

#[test]
fn core07_an_append_helper_cannot_leave_external_debt_in_a_field() {
    let mut p = typed(concat!(
        "struct Item{new(){}}enum Choice{Value(Item),Empty}",
        "struct Store{value:[Choice];new(){}}",
        "fn add(values:[Choice],entry:retain Choice){values.push(entry);}",
        "fn main(){let item=Item::new();let store=Store::new();add(store.value,Choice::Value(item));}",
    ));
    // The helper sees a sequence parameter. Its own exit must discharge
    // the retained payload even without knowing the caller's field path.
    let errors = OwnershipAnalyzer::new().resolve(&mut p).unwrap_err();
    assert!(
        errors.iter().any(|e| matches!(&e.error,
        ValidationError::UnsettledInput(input) if input.parameter == 1
            && matches!(input.path.as_slice(), [Component::Alternative(_, 0)]))),
        "{errors:?}"
    );
    assert!(p.ownership().is_none());
}
