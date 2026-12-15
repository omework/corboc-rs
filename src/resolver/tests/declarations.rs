use super::*;

fn type_symbol<'a>(program: &'a Program, name: &str) -> &'a Symbol {
    let id = program
        .symbols()
        .lookup_local(program.root_scope(), name)
        .unwrap();
    program.symbols().symbol(id).unwrap()
}

fn member<'a>(program: &'a Program, owner: &Symbol, name: &str) -> &'a Symbol {
    let id = program
        .symbols()
        .lookup_local(owner.member_scope.unwrap(), name)
        .unwrap();
    program.symbols().symbol(id).unwrap()
}

#[test]
fn file_types_are_predeclared_and_link_to_existing_ast_nodes() {
    let program = resolve("fn main() {return Box();} pub struct Box {} enum Choice {Some,None}");
    let structure = type_symbol(&program, "Box");
    let enumeration = type_symbol(&program, "Choice");
    assert_eq!(structure.kind, SymbolKind::Struct);
    assert_eq!(enumeration.kind, SymbolKind::Enum);
    assert_eq!(symbols_used(&program, "Box")[0].id, structure.id);
    let ast::Item::Struct(original) = &program.ast().items[1] else {
        panic!()
    };
    let declared = program
        .declaration(structure.id)
        .unwrap()
        .as_any()
        .downcast_ref::<ast::StructDefinition>()
        .unwrap();
    assert!(std::ptr::eq(original, declared));
    assert_eq!(declared.visibility, ast::Visibility::Public);
    assert_eq!(declared.scope_id, Some(program.root_scope()));
    assert!(
        program
            .declaration(enumeration.id)
            .unwrap()
            .as_any()
            .is::<ast::EnumDefinition>()
    );
    assert_eq!(
        program.declared_symbols(id(original)).unwrap(),
        &[structure.id]
    );
}

#[test]
fn fields_methods_and_associated_constants_occupy_their_types_member_scope() {
    let program = resolve("struct Foo {pub value:u8;const LIMIT:u8=1;fn get(self) {return;}}");
    let owner = type_symbol(&program, "Foo");
    let field = member(&program, owner, "value");
    let method = member(&program, owner, "get");
    let constant = member(&program, owner, "LIMIT");
    for (symbol, kind) in [
        (field, SymbolKind::Field),
        (method, SymbolKind::Method),
        (constant, SymbolKind::Constant),
    ] {
        assert_eq!(symbol.kind, kind);
        assert_eq!(Some(symbol.scope_id), owner.member_scope);
        assert_eq!(program.scope_of(symbol.declaration), owner.member_scope);
        assert_eq!(
            program.symbols().lookup(program.root_scope(), &symbol.name),
            None
        );
        assert_eq!(symbol.member_scope, None);
    }
    let ast::Item::Struct(structure) = &program.ast().items[0] else {
        panic!()
    };
    let ast::StructMember::Field(original) = &structure.members[0] else {
        panic!()
    };
    let declared = program
        .declaration(field.id)
        .unwrap()
        .as_any()
        .downcast_ref::<ast::StructFieldDefinition>()
        .unwrap();
    assert!(std::ptr::eq(original, declared));
    assert_eq!(declared.visibility, ast::Visibility::Public);
    assert!(
        program
            .declaration(method.id)
            .unwrap()
            .as_any()
            .is::<ast::MethodDefinition>()
    );
    assert!(
        program
            .declaration(constant.id)
            .unwrap()
            .as_any()
            .is::<ast::ConstantDefinition>()
    );
}

#[test]
fn member_names_can_repeat_in_different_types_without_leaking_to_the_root() {
    let program = resolve(
        "struct Left {value:u8;} struct Right {value:u8;} enum First {Some,None} enum Second {Some,None}",
    );
    let left = type_symbol(&program, "Left");
    let right = type_symbol(&program, "Right");
    assert_ne!(left.member_scope, right.member_scope);
    assert_ne!(
        member(&program, left, "value").id,
        member(&program, right, "value").id
    );
    let first = type_symbol(&program, "First");
    let second = type_symbol(&program, "Second");
    assert_ne!(
        member(&program, first, "Some").id,
        member(&program, second, "Some").id
    );
    assert_eq!(program.symbols().lookup(program.root_scope(), "Some"), None);
    assert_eq!(
        program.symbols().lookup(left.member_scope.unwrap(), "Some"),
        None
    );
}

#[test]
fn enum_variants_preserve_payloads_annotations_and_declaration_identity() {
    let program = resolve("pub enum Choice {Some(u8,u16),#(?) None}");
    let owner = type_symbol(&program, "Choice");
    let some = member(&program, owner, "Some");
    let none = member(&program, owner, "None");
    assert_eq!(some.kind, SymbolKind::Variant);
    assert_eq!(none.kind, SymbolKind::Variant);
    let ast::Item::Enum(enumeration) = &program.ast().items[0] else {
        panic!()
    };
    assert_eq!(enumeration.visibility, ast::Visibility::Public);
    let variant = program
        .declaration(some.id)
        .unwrap()
        .as_any()
        .downcast_ref::<ast::EnumVariant>()
        .unwrap();
    assert!(std::ptr::eq(variant, &enumeration.variants[0]));
    assert_eq!(variant.payload.len(), 2);
    assert_eq!(variant.span, variant.syntax.span());
    assert!(enumeration.variants[1].question.is_some());
    assert_eq!(
        enumeration.variants[1].question.as_ref().unwrap().scope_id,
        owner.member_scope
    );
    for ty in &variant.payload {
        assert_eq!(program.symbol_of(id(ty)), None);
    }
}

#[test]
fn inline_enum_parameters_are_isolated_and_bound_in_payload_types() {
    let program = resolve("enum Choice<T,U> {Some(T),Other(U),None} enum Another<T> {Some(T)}");
    let ast::Item::Enum(enumeration) = &program.ast().items[0] else {
        panic!()
    };
    let owner = type_symbol(&program, "Choice");
    let members = owner.member_scope.unwrap();
    let context = program.symbols().scope(members).unwrap().parent.unwrap();
    assert_eq!(
        program.symbols().scope(context).unwrap().parent,
        Some(program.root_scope())
    );
    for name in &enumeration.declaration.parameters {
        let symbol = program.symbols().lookup_local(context, &name.text).unwrap();
        let symbol = program.symbols().symbol(symbol).unwrap();
        assert_eq!(symbol.kind, SymbolKind::TypeParameter);
        assert_eq!(symbol.declaration, id(name));
        assert_eq!(name.scope_id, Some(context));
        assert_eq!(
            program.symbols().lookup(members, &name.text),
            Some(symbol.id)
        );
        assert_eq!(
            program.symbols().lookup(program.root_scope(), &name.text),
            None
        );
        assert_eq!(program.symbol_of(id(name)), None);
    }
    let another = type_symbol(&program, "Another");
    assert_ne!(
        program.symbols().lookup(members, "T"),
        program.symbols().lookup(another.member_scope.unwrap(), "T")
    );
    let payload = &enumeration.variants[0].payload[0];
    assert_eq!(program.scope_of(id(payload)), Some(members));
    assert_eq!(
        program.symbol_of(id(payload)),
        program.symbols().lookup(members, "T")
    );
}

#[test]
fn local_types_follow_statement_order_and_shadow_enclosing_type_names() {
    let program = resolve(
        "struct Foo {} fn main() {let before=Foo();struct Foo {}let after=Foo();{enum Choice {Some,None}}}",
    );
    let uses = symbols_used(&program, "Foo");
    assert_eq!(uses.len(), 2);
    assert_eq!(uses[0].id, type_symbol(&program, "Foo").id);
    assert_ne!(uses[0].id, uses[1].id);
    assert_eq!(uses[1].kind, SymbolKind::Struct);
    assert_eq!(
        program.symbols().lookup(program.root_scope(), "Choice"),
        None
    );
    assert!(
        program
            .symbols()
            .symbols()
            .iter()
            .any(|symbol| symbol.name == "Choice" && symbol.kind == SymbolKind::Enum)
    );
}

#[test]
fn duplicate_types_members_variants_and_generic_parameters_report_previous_nodes_once() {
    for (input, name) in [
        ("struct Foo {} enum Foo {Some}", "Foo"),
        ("fn main() {struct Foo {} struct Foo {}}", "Foo"),
        ("struct Foo {value:u8;value:u16;}", "value"),
        ("struct Foo {value:u8;fn value() {}}", "value"),
        ("struct Foo {fn get() {}fn get() {}}", "get"),
        ("struct Foo {const LIMIT:u8=1;const LIMIT:u8=2;}", "LIMIT"),
        ("enum Foo {Some,Some}", "Some"),
        ("enum Foo<T,T> {Some}", "T"),
    ] {
        let mut program = make_program(input);
        let before = program.clone();
        let errors = Resolver::new().resolve(&mut program).unwrap_err();
        assert_eq!(errors.len(), 1, "{input}: {errors:?}");
        let ResolutionErrorKind::DuplicateDeclaration {
            name: ref actual,
            previous,
        } = errors[0].kind
        else {
            panic!("{input}: {errors:?}")
        };
        assert_eq!(actual, name);
        assert!(program.node(previous).is_some());
        assert_eq!(
            errors[0].span,
            program.node(errors[0].node_id).unwrap().span()
        );
        assert_eq!(program.ast(), before.ast());
        assert_eq!(program.symbols(), before.symbols());
        assert_eq!(program.node_scopes(), before.node_scopes());
        assert_eq!(program.resolutions(), before.resolutions());
    }
}

#[test]
fn methods_resolve_global_functions_and_parameters_without_implicit_field_lookup() {
    let program = resolve(
        "fn helper(value:u8) {return value;} struct Foo {value:u8;fn get(self) {return helper(1);}}",
    );
    assert_eq!(
        symbols_used(&program, "helper")[0].kind,
        SymbolKind::Function
    );
    let owner = type_symbol(&program, "Foo");
    let method = member(&program, owner, "get");
    let ast_method = program
        .declaration(method.id)
        .unwrap()
        .as_any()
        .downcast_ref::<ast::MethodDefinition>()
        .unwrap();
    let scope = ast_method.body.scope_id.unwrap();
    let context = program
        .symbols()
        .scope(owner.member_scope.unwrap())
        .unwrap()
        .parent;
    assert_eq!(program.symbols().scope(scope).unwrap().parent, context);
    assert_eq!(program.symbols().lookup(scope, "value"), None);
    let receiver = program.symbols().lookup_local(scope, "self").unwrap();
    assert!(
        program
            .declaration(receiver)
            .unwrap()
            .as_any()
            .is::<ast::WholeSelfParameter>()
    );

    let mut invalid = make_program("struct Foo {value:u8;fn get(self) {return value;}}");
    let errors = Resolver::new().resolve(&mut invalid).unwrap_err();
    assert!(matches!(&errors[0].kind, ResolutionErrorKind::UnknownName {name} if name == "value"));
}

fn self_expression() -> ast::Expression {
    // Keep reserved-word ambiguity out of this resolver fixture.
    let span = ast::Span {
        start: 50,
        end: 54,
        line: 2,
        column: 3,
    };
    ast::Builder::new()
        .expression(&crate::cst::Node::from_word("SELF", "self", span))
        .unwrap()
}

#[test]
fn whole_and_partial_method_receivers_resolve_self_in_the_method_body() {
    for receiver in ["self", "self: read{data}"] {
        let builder = ast::Builder::new();
        let mut file = builder.source_file(&cst("source_file", "")).unwrap();
        let mut item = builder
            .item(&cst(
                "struct_definition",
                &format!("struct Foo {{fn get({receiver}) {{}}}}"),
            ))
            .unwrap();
        let ast::Item::Struct(structure) = &mut item else {
            panic!()
        };
        let ast::StructMember::Method(method) = &mut structure.members[0] else {
            panic!()
        };
        method.body.tail = Some(Box::new(self_expression()));
        file.items.push(item);
        let program = resolve_program(Program::new(file));
        let usage = program
            .node_ids()
            .find(|&node| {
                program
                    .node(node)
                    .unwrap()
                    .as_any()
                    .is::<ast::SelfExpression>()
            })
            .unwrap();
        let symbol = program.symbol_of(usage).unwrap();
        let declaration = program.resolved_declaration(usage).unwrap();
        if receiver == "self" {
            assert!(declaration.as_any().is::<ast::WholeSelfParameter>());
        } else {
            assert!(declaration.as_any().is::<ast::PartialSelfParameter>());
        }
        assert_eq!(
            program.symbols().symbol(symbol).unwrap().kind,
            SymbolKind::Parameter
        );
    }
}

#[test]
fn methods_without_receivers_do_not_implicitly_declare_self() {
    let builder = ast::Builder::new();
    let mut file = builder
        .source_file(&cst("source_file", "struct Foo {fn get() {}}"))
        .unwrap();
    let ast::Item::Struct(structure) = &mut file.items[0] else {
        panic!()
    };
    let ast::StructMember::Method(method) = &mut structure.members[0] else {
        panic!()
    };
    method.body.tail = Some(Box::new(self_expression()));
    let mut program = Program::new(file);
    let errors = Resolver::new().resolve(&mut program).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert!(matches!(&errors[0].kind, ResolutionErrorKind::UnknownName {name} if name == "self"));
}

#[test]
fn associated_constant_usages_resolve_after_members_are_predeclared() {
    let program = resolve("struct Foo {const SECOND:u8=FIRST+1;const FIRST:u8=1;}");
    let owner = type_symbol(&program, "Foo");
    assert_eq!(
        symbols_used(&program, "FIRST")[0].id,
        member(&program, owner, "FIRST").id
    );
    let mut invalid = make_program("struct Foo {const LIMIT:u8=MISSING;}");
    let errors = Resolver::new().resolve(&mut invalid).unwrap_err();
    assert!(
        matches!(&errors[0].kind, ResolutionErrorKind::UnknownName {name} if name == "MISSING")
    );
}

#[test]
fn struct_type_annotations_register_generic_parameters() {
    let program = resolve("#(type:T) struct Box {value:T;}");
    let owner = type_symbol(&program, "Box");
    assert!(
        program
            .symbols()
            .lookup(owner.member_scope.unwrap(), "T")
            .is_some()
    );
    let ast::Item::Struct(structure) = &program.ast().items[0] else {
        panic!()
    };
    assert_eq!(structure.annotations.len(), 1);
    assert!(structure.annotations[0].scope_id().is_some());
}

#[test]
fn reruns_preserve_member_scope_links_and_actual_declaration_nodes() {
    let mut program =
        resolve("struct Foo {value:u8;fn get(self) {return;}} enum Choice<T> {Some(T),None}");
    let before = program.clone();
    Resolver::new().resolve(&mut program).unwrap();
    assert_eq!(program.ast(), before.ast());
    assert_eq!(program.symbols(), before.symbols());
    assert_eq!(program.node_scopes(), before.node_scopes());
    assert_eq!(program.resolutions(), before.resolutions());
    let cloned = program.clone();
    drop(program);
    let owner = type_symbol(&cloned, "Foo");
    assert!(
        cloned
            .declaration(member(&cloned, owner, "value").id)
            .unwrap()
            .as_any()
            .is::<ast::StructFieldDefinition>()
    );
}
