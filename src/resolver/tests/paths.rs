use super::*;

#[test]
fn forward_type_paths_bind_prefixes_and_final_members() {
    let program = resolve("fn main() {return Choice::Some(1);} enum Choice {Some(u8),None}");
    let usage = program
        .node_ids()
        .find(|&node| {
            program
                .node(node)
                .unwrap()
                .as_any()
                .is::<ast::NameExpression>()
        })
        .unwrap();
    let name = program
        .node(usage)
        .unwrap()
        .as_any()
        .downcast_ref::<ast::NameExpression>()
        .unwrap();
    let owner = program
        .symbols()
        .lookup(program.root_scope(), "Choice")
        .unwrap();
    let members = program
        .symbols()
        .symbol(owner)
        .unwrap()
        .member_scope
        .unwrap();
    let variant = program.symbols().lookup_local(members, "Some").unwrap();
    assert_eq!(
        program.symbol_of(id(&name.path.segments[0].name)),
        Some(owner)
    );
    assert_eq!(
        program.symbol_of(id(&name.path.segments[1].name)),
        Some(variant)
    );
    assert_eq!(program.symbol_of(id(&name.path)), Some(variant));
    assert_eq!(program.symbol_of(usage), Some(variant));
    assert!(
        program
            .resolved_declaration(usage)
            .unwrap()
            .as_any()
            .is::<ast::EnumVariant>()
    );
}

#[test]
fn static_methods_and_self_constants_bind_to_the_owning_type() {
    let builder = ast::Builder::new();
    let mut file = builder
        .source_file(&cst(
            "source_file",
            "fn main() {return Foo::get();} struct Foo {const LIMIT:u8=1;fn get() {}}",
        ))
        .unwrap();
    let ast::Item::Struct(structure) = &mut file.items[1] else {
        panic!()
    };
    let ast::StructMember::Method(method) = &mut structure.members[1] else {
        panic!()
    };
    method.body.tail = Some(Box::new(
        builder
            .expression(&cst("SELF_CONST", "Self::LIMIT"))
            .unwrap(),
    ));
    let program = resolve_program(Program::new(file));
    let kinds: Vec<_> = program
        .node_ids()
        .filter_map(|node| {
            program
                .node(node)?
                .as_any()
                .downcast_ref::<ast::NameExpression>()?;
            Some(program.symbols().symbol(program.symbol_of(node)?)?.kind)
        })
        .collect();
    assert_eq!(kinds, [SymbolKind::Method, SymbolKind::Constant]);
}

#[test]
fn qualified_variant_patterns_resolve_without_resolving_payload_types() {
    let program = resolve(
        "fn main(value:u8) {match value {Choice::Some(item)=>{return item;},_=>{return 0;}}} enum Choice {Some(u8),None}",
    );
    let pattern = program
        .node_ids()
        .find(|&node| {
            program
                .node(node)
                .unwrap()
                .as_any()
                .is::<ast::VariantPattern>()
        })
        .unwrap();
    assert_eq!(
        program
            .symbols()
            .symbol(program.symbol_of(pattern).unwrap())
            .unwrap()
            .kind,
        SymbolKind::Variant
    );
    assert_eq!(symbols_used(&program, "item")[0].kind, SymbolKind::Variable);
}

#[test]
fn failed_path_segments_do_not_fall_back_to_outer_names() {
    let mut program =
        make_program("fn missing() {}struct Foo {}fn main() {return Foo::missing();}");
    let errors = Resolver::new().resolve(&mut program).unwrap_err();
    assert!(
        matches!(&errors[0].kind, ResolutionErrorKind::UnknownMember {name,..} if name == "missing")
    );
    assert!(program.resolutions().is_empty());
    let mut program = make_program("fn main(value:u8) {return value::missing();}");
    let errors = Resolver::new().resolve(&mut program).unwrap_err();
    assert!(matches!(&errors[0].kind, ResolutionErrorKind::NotNamespace {name} if name == "value"));
    let mut program = make_program("fn main() {return pkg::foo();}");
    let errors = Resolver::new().resolve(&mut program).unwrap_err();
    assert!(matches!(&errors[0].kind, ResolutionErrorKind::UnknownName {name} if name == "pkg"));
}

#[test]
fn qualified_patterns_reject_non_variant_members() {
    let mut program = make_program(
        "struct Foo {const LIMIT:u8=1;}fn main(value:u8) {match value {Foo::LIMIT=>{},_=>{}}}",
    );
    let errors = Resolver::new().resolve(&mut program).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|error| matches!(error.kind, ResolutionErrorKind::ExpectedVariant { .. }))
    );
}

#[test]
fn self_type_outside_a_type_is_unknown() {
    let builder = ast::Builder::new();
    let mut file = builder
        .source_file(&cst("source_file", "fn main() {}"))
        .unwrap();
    let ast::Item::Function(function) = &mut file.items[0] else {
        panic!()
    };
    function.body.tail = Some(Box::new(
        builder
            .expression(&cst("SELF_CONST", "Self::LIMIT"))
            .unwrap(),
    ));
    let mut program = Program::new(file);
    let errors = Resolver::new().resolve(&mut program).unwrap_err();
    assert!(matches!(&errors[0].kind, ResolutionErrorKind::UnknownName {name} if name == "Self"));
}
