use super::*;

#[test]
fn annotations_declare_constructor_parameters_and_reference_preceding_arguments() {
    let program =
        resolve("#(type:T) #(type:Container<T>) fn apply(value:Container<T>) T {return value;}");
    let function = program
        .symbols()
        .lookup(program.root_scope(), "apply")
        .unwrap();
    let parameters = &program
        .symbols()
        .symbol(function)
        .unwrap()
        .generic_parameters;
    assert_eq!(parameters.len(), 2);
    let t = program.symbols().symbol(parameters[0]).unwrap();
    let container = program.symbols().symbol(parameters[1]).unwrap();
    assert_eq!(t.name, "T");
    assert_eq!(container.name, "Container");
    assert_eq!(container.generic_parameters, [t.id]);
    let declaration = program
        .declaration(container.id)
        .unwrap()
        .as_any()
        .downcast_ref::<ast::GenericTypeDeclaration>()
        .unwrap();
    assert_eq!(
        program.symbol_of(id(&declaration.parameters[0])),
        Some(t.id)
    );
    assert_eq!(program.symbols().lookup(program.root_scope(), "T"), None);
}

#[test]
fn missing_later_or_duplicate_generic_arguments_are_diagnosed() {
    for (input, later) in [
        ("#(type:Container<T>) fn apply() {}", false),
        ("#(type:Container<T>) #(type:T) fn apply() {}", false),
        ("#(type:Container<Foo>) fn apply() {}struct Foo {}", true),
    ] {
        let mut program = make_program(input);
        let errors = Resolver::new().resolve(&mut program).unwrap_err();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(
            matches!(
                errors[0].kind,
                ResolutionErrorKind::UseBeforeDeclaration { .. }
            ),
            later
        );
        assert!(program.symbols().symbols().is_empty());
    }
    let mut program = make_program("#(type:T) #(type:T) fn apply() {}");
    let errors = Resolver::new().resolve(&mut program).unwrap_err();
    assert!(matches!(
        errors[0].kind,
        ResolutionErrorKind::DuplicateDeclaration { .. }
    ));
    resolve("struct Foo {}#(type:Container<Foo>) fn apply() {}");
}

#[test]
fn struct_and_method_generic_scopes_are_separate_and_inherit_preceding_parameters() {
    let program =
        resolve("#(type:T) struct Box {value:T;#(type:Container<T>) fn get(self) {return;}}");
    let owner = program
        .symbols()
        .lookup(program.root_scope(), "Box")
        .unwrap();
    let owner = program.symbols().symbol(owner).unwrap();
    assert_eq!(owner.generic_parameters.len(), 1);
    let members = owner.member_scope.unwrap();
    let method = program.symbols().lookup_local(members, "get").unwrap();
    let method = program.symbols().symbol(method).unwrap();
    assert_eq!(method.generic_parameters.len(), 1);
    assert_eq!(
        program
            .symbols()
            .symbol(method.generic_parameters[0])
            .unwrap()
            .generic_parameters,
        owner.generic_parameters
    );
    assert_eq!(program.symbols().lookup(members, "Container"), None);
}

#[test]
fn feature_alternatives_keep_independent_signature_scopes_and_symbols() {
    let program = resolve("#(type:T with {fn get(self) u8;}|{fn get(self) u16;}) fn apply() {}");
    let owner = program
        .symbols()
        .symbol(
            program
                .symbols()
                .lookup(program.root_scope(), "apply")
                .unwrap(),
        )
        .unwrap();
    let parameter = program
        .symbols()
        .symbol(owner.generic_parameters[0])
        .unwrap();
    assert_eq!(parameter.constraint_scopes.len(), 2);
    let a = program
        .symbols()
        .lookup_local(parameter.constraint_scopes[0], "get")
        .unwrap();
    let b = program
        .symbols()
        .lookup_local(parameter.constraint_scopes[1], "get")
        .unwrap();
    assert_ne!(a, b);
    assert!(
        program
            .declaration(a)
            .unwrap()
            .as_any()
            .is::<ast::MethodHeaderDefinition>()
    );
    assert_eq!(parameter.member_scope, None);
}

#[test]
fn imported_generic_arguments_use_the_import_site_for_declaration_order() {
    let builder = ast::Builder::new();
    let module = builder
        .source_file(&cst("source_file", "pub struct Foo {}"))
        .unwrap();
    let mut program = make_program("use util::Foo;#(type:Container<Foo>) fn apply() {}");
    program.add_module("util", module.clone()).unwrap();
    let program = resolve_program(program);
    let foo = program
        .symbols()
        .lookup(program.root_scope(), "Foo")
        .unwrap();
    let constructor = program
        .symbols()
        .symbols()
        .iter()
        .find(|symbol| symbol.name == "Container")
        .unwrap();
    assert_eq!(constructor.generic_parameters, [foo]);

    let mut program = make_program("#(type:Container<Foo>) fn apply() {}use util::Foo;");
    program.add_module("util", module).unwrap();
    let errors = Resolver::new().resolve(&mut program).unwrap_err();
    let ResolutionErrorKind::UseBeforeDeclaration { declaration, .. } = errors[0].kind else {
        panic!("{errors:?}")
    };
    assert!(
        program
            .node(declaration)
            .unwrap()
            .as_any()
            .is::<ast::ImportPath>()
    );
    assert!(program.symbols().symbols().is_empty());
}

#[test]
fn a_known_value_cannot_be_a_generic_annotation_argument() {
    let mut program = make_program("const LIMIT:u8=1;#(type:Container<LIMIT>) fn apply() {}");
    let errors = Resolver::new().resolve(&mut program).unwrap_err();
    assert!(matches!(&errors[0].kind, ResolutionErrorKind::NotType {name} if name == "LIMIT"));
    assert!(program.symbols().symbols().is_empty());
}

#[test]
fn enum_annotations_register_parameters_and_keep_constraint_nodes_navigable() {
    // Self's existing type alternatives overlap in the general parser. Use its
    // dedicated CST production, as in the other feature-Self resolver tests.
    let mut p = make_program(
        "struct Item{}#(type:I is Item with {fn get(self: read)u8;})pub enum Bound: read !send{Unbounded,Included(I)}",
    ).ast().clone();
    let ast::Item::Enum(enumeration) = &mut p.items[1] else {
        panic!()
    };
    let ast::Annotation::FeatureType(annotation) = &mut enumeration.annotations[0] else {
        panic!()
    };
    let ast::FeatureTypeMember::Method(header) = &mut annotation.blocks[0].members[0] else {
        panic!()
    };
    header.return_type = Some(ast::Builder::new().ty(&cst("TYPE_SELF", "Self")).unwrap());
    let p = resolve_program(Program::new(p));
    let owner = p
        .symbols()
        .symbol(p.symbols().lookup(p.root_scope(), "Bound").unwrap())
        .unwrap();
    let parameter = p.symbols().symbol(owner.generic_parameters[0]).unwrap();
    let origin = parameter.type_restriction.unwrap();
    assert!(
        p.node(origin)
            .unwrap()
            .as_any()
            .is::<ast::TypeRestriction>()
    );
    let block = parameter.constraint_scopes[0];
    let method = p
        .symbols()
        .symbol(p.symbols().lookup_local(block, "get").unwrap())
        .unwrap();
    let header = p
        .node(method.declaration)
        .unwrap()
        .as_any()
        .downcast_ref::<ast::MethodHeaderDefinition>()
        .unwrap();
    assert_eq!(
        p.symbol_of(id(header.return_type.as_ref().unwrap())),
        Some(parameter.id)
    );
    resolve("#(type:T is u8)enum Pair<U>{First(T),Second(U)}");
    for text in [
        "#(type:T is Missing)enum E{Value(T)}",
        "#(type:T is U)#(type:U)enum E{Value(T)}",
        "#(type:T)enum E<T>{Value(T)}",
        "#(type:T is Later)enum E{Value(T)}struct Later{}",
    ] {
        let mut p = make_program(text);
        assert!(Resolver::new().resolve(&mut p).is_err(), "{text}");
        assert!(!p.is_resolved());
    }
}

#[test]
fn allowed_types_use_local_import_order_and_foreign_declaration_identity() {
    for (input, valid) in [
        ("use lib::Item;#(type:T is Item)enum Box{Value(T)}", true),
        ("#(type:T is Item)enum Box{Value(T)}use lib::Item;", false),
    ] {
        let mut p = make_program(input);
        let mut module = make_program("pub struct Item{}").ast().clone();
        // Foreign coordinates must never be compared to the annotation's offsets.
        let ast::Item::Struct(item) = &mut module.items[0] else {
            panic!()
        };
        item.span.start = 10000;
        item.span.end = 10020;
        p.add_module("lib", module).unwrap();
        let result = Resolver::new().resolve(&mut p);
        assert_eq!(result.is_ok(), valid, "{result:?}");
    }
}
