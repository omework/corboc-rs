use super::*;

#[test]
fn top_level_constants_are_hoisted_and_initializer_usages_link_to_actual_definitions() {
    let program = resolve("const SECOND:u8=FIRST+1;pub const FIRST:u8=1;");
    let first = program
        .symbols()
        .lookup(program.root_scope(), "FIRST")
        .unwrap();
    assert_eq!(symbols_used(&program, "FIRST")[0].id, first);
    let declaration = program
        .declaration(first)
        .unwrap()
        .as_any()
        .downcast_ref::<ast::ConstantDefinition>()
        .unwrap();
    assert_eq!(declaration.header.visibility, ast::Visibility::Public);
    assert_eq!(declaration.scope_id, Some(program.root_scope()));
    assert_eq!(
        program.symbols().symbol(first).unwrap().kind,
        SymbolKind::Constant
    );
}

#[test]
fn function_usages_and_associated_constants_keep_distinct_bindings() {
    let builder = ast::Builder::new();
    let mut file = builder
        .source_file(&cst(
            "source_file",
            "const LIMIT:u8=1;struct Foo {const LIMIT:u8=2;}fn main() {}",
        ))
        .unwrap();
    let ast::Item::Function(function) = &mut file.items[2] else {
        panic!()
    };
    function.body.tail = Some(Box::new(
        builder.expression(&cst("CONST_NAME", "LIMIT")).unwrap(),
    ));
    let program = resolve_program(Program::new(file));
    let global = program
        .symbols()
        .lookup(program.root_scope(), "LIMIT")
        .unwrap();
    assert_eq!(symbols_used(&program, "LIMIT")[0].id, global);
    let owner = program
        .symbols()
        .lookup(program.root_scope(), "Foo")
        .unwrap();
    let members = program
        .symbols()
        .symbol(owner)
        .unwrap()
        .member_scope
        .unwrap();
    assert_ne!(
        program.symbols().lookup_local(members, "LIMIT"),
        Some(global)
    );
}

#[test]
fn missing_constant_names_and_duplicate_constants_are_transactional_errors() {
    for (input, duplicate) in [
        ("const LIMIT:u8=MISSING;", false),
        ("const LIMIT:u8=1;const LIMIT:u8=2;", true),
    ] {
        let mut program = make_program(input);
        let before = program.clone();
        let errors = Resolver::new().resolve(&mut program).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(
            matches!(
                errors[0].kind,
                ResolutionErrorKind::DuplicateDeclaration { .. }
            ),
            duplicate
        );
        assert_eq!(program.ast(), before.ast());
        assert_eq!(program.symbols(), before.symbols());
        assert_eq!(
            errors[0].span,
            program.node(errors[0].node_id).unwrap().span()
        );
    }
}
