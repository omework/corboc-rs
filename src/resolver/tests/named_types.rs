use super::*;

fn named_types(program: &Program) -> Vec<&ast::NamedType> {
    program
        .node_ids()
        .filter_map(|node| {
            program
                .node(node)?
                .as_any()
                .downcast_ref::<ast::NamedType>()
        })
        .collect()
}

fn symbol<'a>(program: &'a Program, node: &dyn Component) -> &'a Symbol {
    program
        .symbols()
        .symbol(program.symbol_of(id(node)).expect("resolved type usage"))
        .unwrap()
}

fn file(input: &str) -> ast::SourceFile {
    ast::Builder::new()
        .source_file(&cst("source_file", input))
        .unwrap()
}

fn ty(root: &str, input: &str) -> ast::Type {
    ast::Builder::new().ty(&cst(root, input)).unwrap()
}

#[test]
fn fields_signatures_and_local_types_link_to_the_original_forward_declarations() {
    let program = resolve(
        "struct Holder {value:User;}fn process(value:User) User {let copy:User=value;return copy;}struct User {name:str;}",
    );
    let user = program
        .symbols()
        .lookup(program.root_scope(), "User")
        .unwrap();
    let ast::Item::Struct(original) = &program.ast().items[2] else {
        panic!()
    };
    let uses = named_types(&program);
    assert_eq!(uses.len(), 4);
    for usage in uses {
        assert_eq!(symbol(&program, usage).id, user);
        assert!(std::ptr::eq(
            program
                .resolved_declaration(id(usage))
                .unwrap()
                .as_any()
                .downcast_ref::<ast::StructDefinition>()
                .unwrap(),
            original
        ));
        assert_eq!(program.symbol_of(id(&usage.path)), Some(user));
        assert_eq!(program.symbol_of(id(&usage.path.segments[0])), Some(user));
        assert_eq!(
            program.symbol_of(id(&usage.path.segments[0].name)),
            Some(user)
        );
        assert_eq!(usage.span, usage.syntax.span());
    }
}

#[test]
fn nested_type_arguments_bind_constructors_and_each_argument_independently() {
    let program = resolve(
        "#(type:T) #(type:Container<T>) fn apply(value:Container<Container<T>>) Container<T> {return value;}",
    );
    let apply = program
        .symbols()
        .symbol(
            program
                .symbols()
                .lookup(program.root_scope(), "apply")
                .unwrap(),
        )
        .unwrap();
    let parameters = &apply.generic_parameters;
    assert_eq!(parameters.len(), 2);
    let mut counts = [0, 0];
    for usage in named_types(&program) {
        let target = symbol(&program, usage);
        let index = parameters.iter().position(|&id| id == target.id).unwrap();
        counts[index] += 1;
        assert_eq!(target.kind, SymbolKind::TypeParameter);
        assert!(
            program
                .resolved_declaration(id(usage))
                .unwrap()
                .as_any()
                .is::<ast::GenericTypeDeclaration>()
        );
    }
    assert_eq!(counts, [2, 3]);
}

#[test]
fn struct_method_and_enum_generics_keep_their_own_bindings() {
    let program = resolve(
        "#(type:T) struct Box {value:T;#(type:T) fn get(self) T {return;}}enum Choice<T> {Some(T),Other(Box<T>)}",
    );
    let uses = named_types(&program);
    let t: Vec<_> = uses
        .iter()
        .filter(|ty| ty.path.segments[0].name.text == "T")
        .map(|ty| symbol(&program, *ty).id)
        .collect();
    assert_eq!(t.len(), 4);
    assert_ne!(t[0], t[1]);
    assert_ne!(t[1], t[2]);
    assert_ne!(t[0], t[2]);
    assert_eq!(t[2], t[3]);
}

#[test]
fn recursive_struct_and_enum_payload_types_resolve_without_expansion() {
    let program = resolve(
        "struct First {next:Second;}struct Second {next:First;}enum Chain<T> {More(Chain<T>),Value(T)}",
    );
    for usage in named_types(&program) {
        let name = &usage.path.segments[0].name.text;
        assert_eq!(&symbol(&program, usage).name, name);
    }
    assert_eq!(named_types(&program).len(), 5);
}

#[test]
fn tuple_partial_closure_and_expression_type_arguments_are_traversed() {
    let builder = ast::Builder::new();
    let mut ast = file(
        "struct Foo {}#(type:T) struct Box {value:T;}fn main(value: read Foo{data.config}) {}",
    );
    let ast::Item::Function(main) = &mut ast.items[2] else {
        panic!()
    };
    for input in [
        "let pair:(Foo,Box<Foo>)=(Foo(),Box<Foo>());",
        "let closure=|other:Foo|{other};",
    ] {
        main.body
            .statements
            .push(builder.statement(&cst("var_declaration", input)).unwrap());
    }
    let mut call = builder.expression(&cst("call", "value.field()")).unwrap();
    let ast::Expression::Call(expression) = &mut call else {
        panic!()
    };
    let ast::Expression::FieldAccess(field) = expression.callee.as_mut() else {
        panic!()
    };
    // Keep method-type-argument parsing separate from this AST traversal test.
    field.type_arguments.push(ty("TYPE", "Foo"));
    main.body.tail = Some(Box::new(call));
    let program = resolve_program(Program::new(ast));
    let uses = named_types(&program);
    assert_eq!(uses.len(), 8);
    for usage in uses {
        assert_eq!(
            symbol(&program, usage).name,
            usage.path.segments[0].name.text
        );
    }
    // A partial type's selected fields stay labels; its base is a resolved type.
    let partial = program
        .node_ids()
        .find_map(|node| {
            program
                .node(node)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::PartialType>()
        })
        .unwrap();
    for path in &partial.fields.paths {
        for label in &path.segments {
            assert_eq!(program.symbol_of(id(label)), None);
        }
    }
    // Builtins have no declaration symbol and retain their existing AST kind.
    let builtins = resolve("fn main(value:u8) (u8,bool) {return value;}");
    for node in builtins.node_ids().filter(|&node| {
        builtins
            .node(node)
            .unwrap()
            .as_any()
            .is::<ast::BuiltinType>()
    }) {
        assert_eq!(builtins.symbol_of(node), None);
    }
}

#[test]
fn local_type_names_follow_statement_order_and_do_not_leak() {
    let program = resolve(
        "struct Foo {}fn main() {let before:Foo=Foo();struct Foo {}let after:Foo=Foo();{struct Foo {}let inner:Foo=Foo();}let last:Foo=Foo();}",
    );
    let uses = named_types(&program);
    let symbols: Vec<_> = uses.iter().map(|ty| symbol(&program, *ty).id).collect();
    assert_eq!(symbols.len(), 4);
    let global = program
        .symbols()
        .lookup(program.root_scope(), "Foo")
        .unwrap();
    assert_eq!(symbols[0], global);
    assert_ne!(symbols[0], symbols[1]);
    assert_ne!(symbols[1], symbols[2]);
    assert_eq!(symbols[1], symbols[3]);
    // Completed scope lookup sees the later local; the early binding stays global.
    assert_eq!(
        program.symbols().lookup(uses[0].scope_id.unwrap(), "Foo"),
        Some(symbols[1])
    );

    let mut program = make_program("fn main() {let value:Later=1;struct Later {}}");
    let errors = Resolver::new().resolve(&mut program).unwrap_err();
    assert!(matches!(&errors[0].kind, ResolutionErrorKind::UnknownName {name} if name == "Later"));
}

#[test]
fn module_qualified_and_imported_types_bind_every_prefix() {
    let mut program =
        make_program("use pkg::util::Foo;fn main(value:pkg::util::Foo) Foo {return value;}");
    program.add_module("pkg", file("")).unwrap();
    let module = program
        .add_module("pkg::util", file("pub struct Foo {} "))
        .unwrap();
    let program = resolve_program(program);
    for usage in named_types(&program) {
        let target = symbol(&program, usage);
        assert_eq!(target.name, "Foo");
        assert_eq!(target.module, module);
        assert_eq!(program.module_of(target.declaration), Some(module));
        for segment in &usage.path.segments {
            let target = symbol(&program, segment);
            assert_eq!(target.name, segment.name.text);
            assert_eq!(program.symbol_of(id(&segment.name)), Some(target.id));
        }
    }
}

#[test]
fn type_lookup_enforces_visibility_on_direct_paths_and_import_aliases() {
    for (main, hidden) in [
        ("fn main(value:util::Foo) {}", "struct Foo {}"),
        ("fn main(value:bridge::Foo) {}", "pub struct Foo {}"),
    ] {
        let mut program = make_program(main);
        program.add_module("util", file(hidden)).unwrap();
        program
            .add_module("bridge", file("use util::Foo;"))
            .unwrap();
        let errors = Resolver::new().resolve(&mut program).unwrap_err();
        assert!(errors.iter().any(|error| matches!(&error.kind, ResolutionErrorKind::PrivateSymbol {name, ..} if name == "Foo")));
        assert!(program.resolutions().is_empty());
    }
}

#[test]
fn unknown_and_non_type_names_report_existing_usage_locations_transactionally() {
    for (input, not_type) in [
        ("fn main(value:Missing) {}", false),
        ("const LIMIT:u8=1;fn main(value:LIMIT) {}", true),
    ] {
        let mut program = make_program(input);
        // Verify a failed pass preserves resources already present at entry.
        program.create_scope(program.root_scope()).unwrap();
        let before = program.clone();
        let errors = Resolver::new().resolve(&mut program).unwrap_err();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(
            matches!(errors[0].kind, ResolutionErrorKind::NotType { .. }),
            not_type
        );
        assert!(
            program
                .node(errors[0].node_id)
                .unwrap()
                .as_any()
                .is::<ast::Identifier>()
        );
        assert_eq!(
            program.node(errors[0].node_id).unwrap().span(),
            errors[0].span
        );
        assert_eq!(program.ast(), before.ast());
        assert_eq!(program.symbols(), before.symbols());
        assert_eq!(program.resolutions(), before.resolutions());
        assert_eq!(program.node_scopes(), before.node_scopes());
        assert!(!program.is_resolved());
    }
}

#[test]
fn qualified_type_paths_reject_missing_members_and_value_targets() {
    for (input, expected) in [
        ("fn main(value:util::Missing) {}", "missing"),
        ("fn main(value:util::LIMIT) {}", "value"),
        ("fn main(value:u8) {let other:value::Foo=1;}", "namespace"),
    ] {
        let mut program = make_program(input);
        program
            .add_module("util", file("pub const LIMIT:u8=1;"))
            .unwrap();
        let errors = Resolver::new().resolve(&mut program).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert!(match expected {
            "missing" =>
                matches!(&errors[0].kind, ResolutionErrorKind::UnknownMember {name, ..} if name == "Missing"),
            "namespace" =>
                matches!(&errors[0].kind, ResolutionErrorKind::NotNamespace {name} if name == "value"),
            _ => matches!(&errors[0].kind, ResolutionErrorKind::NotType {name} if name == "LIMIT"),
        });
    }
}

#[test]
fn feature_signatures_resolve_type_parameters_in_their_existing_scopes() {
    let program = resolve("#(type:T with {fn clone(self) T;})fn apply() {}");
    let owner = program
        .symbols()
        .symbol(
            program
                .symbols()
                .lookup(program.root_scope(), "apply")
                .unwrap(),
        )
        .unwrap();
    let parameter = owner.generic_parameters[0];
    let uses = named_types(&program);
    assert_eq!(uses.len(), 1);
    assert_eq!(symbol(&program, uses[0]).id, parameter);
    assert!(
        program
            .resolved_declaration(id(uses[0]))
            .unwrap()
            .as_any()
            .is::<ast::GenericTypeDeclaration>()
    );
}

#[test]
fn self_types_use_the_enclosing_type_and_restore_it_after_nested_declarations() {
    // Self's existing TYPE alternatives overlap in the parser. Build that type
    // from its precise production while keeping the real typed AST and CST origin.
    let mut ast = file(
        "struct Outer {value:u8;fn get(self) {struct Inner {value:u8;}let local:u8=1;}}enum Choice {Some(u8)}",
    );
    let ast::Item::Struct(outer) = &mut ast.items[0] else {
        panic!()
    };
    let ast::StructMember::Field(field) = &mut outer.members[0] else {
        panic!()
    };
    field.ty = ty("TYPE_SELF", "Self");
    let ast::StructMember::Method(method) = &mut outer.members[1] else {
        panic!()
    };
    method.header.return_type = Some(ty("TYPE_SELF", "Self"));
    let ast::Statement::Struct(inner) = &mut method.body.statements[0] else {
        panic!()
    };
    let ast::StructMember::Field(field) = &mut inner.members[0] else {
        panic!()
    };
    field.ty = ty("TYPE_SELF", "Self");
    let ast::Statement::Variable(local) = &mut method.body.statements[1] else {
        panic!()
    };
    local.ty = Some(ty("TYPE_SELF", "Self"));
    let ast::Item::Enum(choice) = &mut ast.items[1] else {
        panic!()
    };
    choice.variants[0].payload[0] = ty("TYPE_SELF", "Self");
    let program = resolve_program(Program::new(ast));
    let names: Vec<_> = program
        .node_ids()
        .filter_map(|node| {
            let component = program.node(node)?;
            component
                .as_any()
                .is::<ast::SelfType>()
                .then(|| symbol(&program, component).name.as_str())
        })
        .collect();
    assert_eq!(names, ["Outer", "Outer", "Inner", "Outer", "Choice"]);
}

#[test]
fn self_type_outside_a_type_is_an_error_and_reruns_preserve_all_existing_data() {
    let mut ast = file("fn main() {}");
    let ast::Item::Function(main) = &mut ast.items[0] else {
        panic!()
    };
    main.header.return_type = Some(ty("TYPE_SELF", "Self"));
    let mut program = Program::new(ast);
    let errors = Resolver::new().resolve(&mut program).unwrap_err();
    assert!(matches!(&errors[0].kind, ResolutionErrorKind::UnknownName {name} if name == "Self"));
    assert!(
        program
            .node(errors[0].node_id)
            .unwrap()
            .as_any()
            .is::<ast::SelfType>()
    );

    let mut program =
        resolve("#(type:T) struct Box {value:T;}fn main(value:Box<u8>) Box<u8> {return value;}");
    let before = program.clone();
    Resolver::new().resolve(&mut program).unwrap();
    assert_eq!(program.ast(), before.ast());
    assert_eq!(program.symbols(), before.symbols());
    assert_eq!(program.resolutions(), before.resolutions());
    assert_eq!(program.node_scopes(), before.node_scopes());
    for node in program.node_ids() {
        assert_eq!(
            program.node(node).unwrap().syntax(),
            before.node(node).unwrap().syntax()
        );
    }
}
