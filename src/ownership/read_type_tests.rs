use super::*;

fn validate(source: &str) -> Program {
    let mut p = typed(source);
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    p
}
fn rejected(source: &str) {
    let mut p = typed(source);
    let ast = p.ast().clone();
    let types = p.typing().clone();
    let errors = match OwnershipAnalyzer::new().resolve(&mut p) {
        Err(errors) => errors,
        Ok(()) => panic!("unexpected acceptance: {source}"),
    };
    assert!(
        errors.iter().any(|e| matches!(
            e.error,
            ValidationError::ReadOnly(_) | ValidationError::InitializationInProgress(_)
        )),
        "{source}: {errors:?}"
    );
    assert_eq!(p.ast(), &ast);
    assert_eq!(p.typing(), &types);
    assert!(!p.has_ownership_validation());
}

#[test]
fn read_types_activate_after_construction_and_keep_source_qualified_metadata() {
    let p = validate(
        "struct Config:read{port:u16;new(port:u16){self.port=port;self.port=42;}}fn run(){let config=Config::new(8080);let copied=config.port;copied=3;}",
    );
    let definition = p
        .node_ids()
        .find(|&n| p.node(n).unwrap().as_any().is::<ast::StructDefinition>())
        .unwrap();
    let ty = p
        .type_of_symbol(p.declared_symbols(definition).unwrap()[0])
        .unwrap();
    assert!(p.types().is_read(ty));
    let origin = p.types().read_origin(ty).unwrap();
    assert!(p.node(origin).unwrap().as_any().is::<ast::ReadQualifier>());
    assert_eq!(
        p.node(origin).unwrap().syntax().production_name(),
        "READ_QUALIFIER"
    );
    rejected(
        "struct Config:read{port:u16;new(){self.port=1;}}fn run(){let config=Config::new();config.port=2;}",
    );
}

#[test]
fn read_propagates_through_nested_fields_calls_partials_and_temporary_holders() {
    rejected(
        "struct Inner{number:i64;new(){self.number=1;}fn update(self){self.number=2;}}struct Outer:read{inner:Inner;new(){self.inner=Inner::new();self.inner.number=3;}}fn run(){let object=Outer::new();object.inner.number=4;}",
    );
    rejected(
        "struct Inner{number:i64;new(){self.number=1;}fn update(self){self.number=2;}}struct Outer:read{inner:Inner;new(){self.inner=Inner::new();}}fn run(){let object=Outer::new();object.inner.update();}",
    );
    rejected(
        "struct Inner{number:i64;new(){self.number=1;}}struct Outer:read{inner:Inner;new(){self.inner=Inner::new();}}fn change(value:Outer{inner}){value.inner.number=2;}",
    );
    rejected(
        "struct Item:read{number:i64;new(){self.number=1;}}fn run(){let item=Item::new();let temporary:=item;temporary.number=2;}",
    );
}

#[test]
fn construction_does_not_override_external_or_stored_read_restrictions() {
    rejected("struct Item:read{number:i64;new(value:read i64){value=2;self.number=value;}}");
    rejected(
        "struct Inner:read{number:i64;new(){self.number=1;}}struct Outer{inner:Inner;new(){self.inner=Inner::new();self.inner.number=2;}}",
    );
    rejected(
        "struct Item:read{number:i64;new(){self.number=1;inspect(self);self.number=2;}}fn inspect(value:Item){}",
    );
}

#[test]
fn read_types_allow_ownership_transport_replacement_and_temporary_restitution() {
    validate(
        "struct Item:read{number:i64;new(){self.number=1;}}fn identity(value:Item)Item #(return: value) {return value;}fn consume(value:retain Item){}fn run(){let item=Item::new();{let temporary:=item;}let result=identity(item);}",
    );
    validate(
        "struct Item:read{number:i64;new(){self.number=1;}}fn run(){let item=Item::new();item=Item::new();}",
    );
    validate(
        "struct Inner{number:i64;new(){self.number=1;}}struct View:read{inner:Inner;new(value:retain Inner) #(return: value) {self.inner=value;}}fn run(value:retain Inner){let view=View::new(value);{let inner:=view.inner;}let n=view.inner.number;}",
    );
    rejected(
        "struct Inner{number:i64;new(){self.number=1;}}struct View:read{inner:Inner;new(value:retain Inner) #(return: value) {self.inner=value;}}fn run(value:retain Inner){let view=View::new(value);view.inner.number=2;}",
    );
}

#[test]
fn clean_has_no_mutation_privilege_and_nested_cleanup_keeps_read() {
    validate(
        "struct Item:read{number:i64;new(){self.number=1;}fn clean(self){let value=self.number;}}fn run(){let item=Item::new();}",
    );
    rejected(
        "struct Item:read{number:i64;new(){self.number=1;}fn clean(self){self.number=2;}}fn run(){let item=Item::new();}",
    );
    rejected(
        "struct Inner{number:i64;new(){self.number=1;}fn clean(self){self.number=2;}}struct Outer:read{inner:Inner;new(){self.inner=Inner::new();}}fn run(){let item=Outer::new();}",
    );
}

#[test]
fn generic_enum_closure_and_async_storage_keep_intrinsic_read() {
    validate(
        "#(type:T)struct Holder:read{value:T;new(value:retain T) #(return: value) {self.value=value;}}fn run(value:retain str){let holder=Holder<str>::new(value);let again:=holder.value;}",
    );
    rejected(
        "#(type:T)struct Holder:read{value:T;new(value:T){self.value=value;}}fn run(value:i64){let holder=Holder<i64>::new(value);holder.value=2;}",
    );
    validate(
        "enum Choice:read{Value(i64)}fn run(){let value=Choice::Value(1);match value{Choice::Value(number)=>{let copy=number;copy=2;}}}",
    );
    validate(
        "enum Choice:read{Value(i64)}fn run(){let value=Choice::Value(1);match value{Choice::Value(number)=>{number=2;}}}",
    );
    rejected(
        "struct Inner{number:i64;new(){self.number=1;}}enum Choice:read{Value(Inner)}fn run(){let value=Choice::Value(Inner::new());match value{Choice::Value(inner)=>{inner.number=2;}}}",
    );
    rejected(
        "struct Item:read{number:i64;new(){self.number=1;}}fn run(){let item=Item::new();let change=|ignored:i64|{item.number=2;};change(0);}",
    );
    validate(
        "struct Item:read{number:i64;new(){self.number=1;}}async fn work(value:Item){yield;let copy=value.number;copy=2;}async fn run(){work(Item::new()).await;}",
    );
    rejected(
        "struct Item:read{number:i64;new(){self.number=1;}}async fn work(value:Item){yield;value.number=2;}",
    );
}

#[test]
fn read_and_send_metadata_are_independent_and_follow_publication_invalidation() {
    let mut p = validate("struct Local:read !send{new(){}}fn run(){let value=Local::new();}");
    let definition = p
        .node_ids()
        .find(|&n| p.node(n).unwrap().as_any().is::<ast::StructDefinition>())
        .unwrap();
    let ty = p
        .type_of_symbol(p.declared_symbols(definition).unwrap()[0])
        .unwrap();
    assert!(p.types().is_read(ty));
    assert!(matches!(
        p.send_types().status(ty),
        Some(crate::types::SendStatus::NotSend { .. })
    ));
    let clone = p.clone();
    let types = p.types().clone();
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    assert!(!p.has_ownership_validation());
    assert!(p.types().is_empty());
    assert!(clone.types().is_read(ty));
    assert!(clone.has_ownership_validation());
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    assert_eq!(p.types(), &types);
}

#[test]
fn independent_return_restrictions_cannot_be_recovered_from_the_current_header() {
    let ordinary = "struct Data{value:i64;new(){self.value=1;}}fn make()Data{let value=Data::new();return value;}fn main(){let result=make();result.value=2;}";
    let p = validate(ordinary);
    let signature = p
        .signatures()
        .functions()
        .find(|f| p.symbols().symbol(f.symbol).unwrap().name == "make")
        .unwrap();
    assert!(signature.return_contract.alternatives.is_empty());
    let readonly = ordinary.replace("return value;", "with(read value){return value;}");
    let q = typed(&readonly);
    let same = q
        .signatures()
        .functions()
        .find(|f| q.symbols().symbol(f.symbol).unwrap().name == "make")
        .unwrap();
    assert_eq!(signature.return_contract, same.return_contract);
    rejected(&readonly);
}
