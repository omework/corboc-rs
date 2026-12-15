use super::*;
use crate::{cst, grammar, resolver::Resolver, type_resolver::TypeResolver, types::SignatureType};

fn cst(root: &str, text: &str) -> cst::Node {
    let mut grammar = grammar::Parser::new(include_str!("../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut source = cst::consumer::Source::new(text);
    cst::consumer::Parser::new(grammar.grammar, &mut source)
        .parse_production(root)
        .unwrap_or_else(|e| panic!("{text}: {e}"))
}
fn file(text: &str) -> ast::SourceFile {
    ast::Builder::new()
        .source_file(&cst("source_file", text))
        .unwrap()
}
fn declared(mut program: Program) -> Program {
    Resolver::new().resolve(&mut program).unwrap();
    TypeResolver::new().resolve(&mut program).unwrap();
    program
}
fn resolved(text: &str) -> Program {
    let mut p = declared(Program::new(file(text)));
    GenericResolver::new().resolve(&mut p).unwrap();
    p
}
fn root(program: &Program, name: &str) -> SymbolId {
    program
        .symbols()
        .lookup(program.root_scope(), name)
        .unwrap()
}
fn member(program: &Program, owner: SymbolId, name: &str) -> SymbolId {
    program
        .symbols()
        .lookup_local(
            program
                .symbols()
                .symbol(owner)
                .unwrap()
                .member_scope
                .unwrap(),
            name,
        )
        .unwrap()
}
fn parameter_type(program: &Program, function: &str) -> TypeId {
    program
        .signature(root(program, function))
        .unwrap()
        .parameters[0]
        .ty
        .type_id()
        .unwrap()
}
fn is_builtin(program: &Program, ty: TypeId, kind: ast::BuiltinTypeKind) {
    assert_eq!(program.types().get(ty), Some(&Type::Builtin(kind)));
}

#[test]
fn ordinary_substitution_specializes_fields_static_methods_self_and_partial_bases() {
    let mut ast = file(
        "#(type:T)struct Box {value:T;fn set(value: retain read T) T {return value;}fn get(self: read) u8 {return 1;}#(type:T)fn shadow(self) T {return;}fn part(self: read{value}) u8 {return 1;}}fn usebox(value:Box<u8>) u8 {return 1;}",
    );
    let ast::Item::Struct(structure) = &mut ast.items[0] else {
        panic!()
    };
    let ast::StructMember::Method(get) = &mut structure.members[2] else {
        panic!()
    };
    get.header.return_type = Some(ast::Builder::new().ty(&cst("TYPE_SELF", "Self")).unwrap());
    let mut program = declared(Program::new(ast));
    let before = program.clone();
    GenericResolver::new().resolve(&mut program).unwrap();
    assert!(program.has_generic_types());
    let owner = root(&program, "Box");
    let applied = parameter_type(&program, "usebox");
    let specialization = program.generics().specialization(applied).unwrap();
    let t = program.symbols().symbol(owner).unwrap().generic_parameters[0];
    let u8 = specialization.substitution.get(t).unwrap();
    is_builtin(&program, u8, ast::BuiltinTypeKind::U8);
    assert_eq!(
        specialization.member_type(member(&program, owner, "value")),
        Some(u8)
    );
    let set = specialization
        .method(member(&program, owner, "set"))
        .unwrap();
    assert!(set.receiver.is_none());
    assert_eq!(set.return_type, Some(u8));
    assert_eq!(set.parameters[0].ty, SignatureType::Resolved(u8));
    assert_eq!(
        set.parameters[0].contract,
        types::ParameterContract {
            send: false,
            retain: true,
            read: true
        }
    );
    let get = specialization
        .method(member(&program, owner, "get"))
        .unwrap();
    assert_eq!(get.return_type, Some(applied));
    assert_eq!(
        get.receiver.as_ref().unwrap().ty,
        SignatureType::Resolved(applied)
    );
    let shadow_symbol = member(&program, owner, "shadow");
    let shadow = specialization.method(shadow_symbol).unwrap();
    let local_t = program.signature(shadow_symbol).unwrap().generic_parameters[0];
    assert_eq!(shadow.return_type, Some(local_t));
    assert_ne!(local_t, u8);
    let part_symbol = member(&program, owner, "part");
    let part = specialization.method(part_symbol).unwrap();
    let SignatureType::Partial(partial) = &part.receiver.as_ref().unwrap().ty else {
        panic!()
    };
    assert_eq!(partial.base, applied);
    let SignatureType::Partial(original) = &program
        .signature(part_symbol)
        .unwrap()
        .receiver
        .as_ref()
        .unwrap()
        .ty
    else {
        panic!()
    };
    assert_eq!(partial.fields, original.fields);
    assert_eq!(program.ast(), before.ast());
    assert_eq!(program.symbols(), before.symbols());
    assert_eq!(program.resolutions(), before.resolutions());
    assert_eq!(program.node_types(), before.node_types());
    assert_eq!(program.symbol_types(), before.symbol_types());
    assert_eq!(program.signatures(), before.signatures());
}

#[test]
fn constructor_arguments_validate_kinds_and_replace_parameter_heads() {
    let program = resolved(
        "#(type:E)struct Vec {value:E;}#(type:T)#(type:Container<T>)struct Box {value:Container<T>;fn get(self) Container<T> {return;}}fn usebox(value:Box<u8,Vec>) u8 {return 1;}",
    );
    let owner = root(&program, "Box");
    let vec = root(&program, "Vec");
    assert_eq!(
        program.generics().kind(owner),
        Some(&TypeKind::Constructor(vec![
            TypeKind::Type,
            TypeKind::Constructor(vec![TypeKind::Type])
        ]))
    );
    let application = parameter_type(&program, "usebox");
    let specialization = program.generics().specialization(application).unwrap();
    let field_type = specialization
        .member_type(member(&program, owner, "value"))
        .unwrap();
    let Some(Type::Struct { symbol, arguments }) = program.types().get(field_type) else {
        panic!()
    };
    assert_eq!(*symbol, vec);
    is_builtin(&program, arguments[0], ast::BuiltinTypeKind::U8);
    assert_eq!(
        specialization
            .method(member(&program, owner, "get"))
            .unwrap()
            .return_type,
        Some(field_type)
    );
    let constructor = program.symbols().symbol(owner).unwrap().generic_parameters[1];
    let bound = specialization.substitution.get(constructor).unwrap();
    assert!(
        matches!(program.types().get(bound), Some(Type::Struct {symbol, arguments}) if *symbol == vec && arguments.is_empty())
    );
}

#[test]
fn arity_and_kind_errors_preserve_all_previous_resources_and_source_locations() {
    for (source, kind_error) in [
        (
            "#(type:T)struct Box {value:T;}fn f(value:Box) u8 {return 1;}",
            false,
        ),
        (
            "#(type:T)struct Box {value:T;}fn f(value:Box<u8,u16>) u8 {return 1;}",
            false,
        ),
        ("struct Foo {}fn f(value:Foo<u8>) u8 {return 1;}", false),
        ("#(type:T)fn f(value:T<u8>) u8 {return 1;}", false),
        (
            "#(type:T)#(type:C<T>)struct Box {value:T;}fn f(value:Box<u8,u16>) u8 {return 1;}",
            true,
        ),
        (
            "enum Pair<A,B> {One(A),Two(B)}#(type:T)#(type:C<T>)struct Box {value:T;}fn f(value:Box<u8,Pair>) u8 {return 1;}",
            true,
        ),
    ] {
        let mut program = declared(Program::new(file(source)));
        let before = program.clone();
        let errors = GenericResolver::new().resolve(&mut program).unwrap_err();
        assert_eq!(errors.len(), 1, "{source}: {errors:?}");
        assert_eq!(
            matches!(errors[0].kind, GenericErrorKind::Kind { .. }),
            kind_error
        );
        assert_eq!(
            errors[0].span,
            program.node(errors[0].node_id).unwrap().span()
        );
        assert_eq!(program.types(), before.types());
        assert_eq!(program.signatures(), before.signatures());
        assert_eq!(program.node_types(), before.node_types());
        assert_eq!(program.generics(), before.generics());
        assert!(!program.has_generic_types());
        assert!(program.has_declaration_types());
    }
}

#[test]
fn enum_payloads_and_nested_tuples_are_specialized_without_changing_original_signatures() {
    let program = resolved(
        "enum Choice<T> {Some(T),Both((T,u8)),None}fn f(value:Choice<u16>) u8 {return 1;}",
    );
    let owner = root(&program, "Choice");
    let application = parameter_type(&program, "f");
    let specialization = program.generics().specialization(application).unwrap();
    let some_symbol = member(&program, owner, "Some");
    let some = specialization.variant(some_symbol).unwrap();
    assert_eq!(some.enum_type, application);
    is_builtin(&program, some.payload[0], ast::BuiltinTypeKind::U16);
    assert_ne!(
        some.payload,
        program.signatures().variant(some_symbol).unwrap().payload
    );
    let both = specialization
        .variant(member(&program, owner, "Both"))
        .unwrap();
    let Some(Type::Tuple(elements)) = program.types().get(both.payload[0]) else {
        panic!()
    };
    is_builtin(&program, elements[0], ast::BuiltinTypeKind::U16);
    is_builtin(&program, elements[1], ast::BuiltinTypeKind::U8);
    assert!(
        specialization
            .variant(member(&program, owner, "None"))
            .unwrap()
            .payload
            .is_empty()
    );
}

#[test]
fn substitution_is_simultaneous_and_preserves_caller_variables() {
    let program = resolved("#(type:T)#(type:U)struct Pair {value:(T,U);next:Pair<U,u8>;}");
    let pair = root(&program, "Pair");
    let parameters = &program.symbols().symbol(pair).unwrap().generic_parameters;
    let u = program.type_of_symbol(parameters[1]).unwrap();
    let next = program
        .type_of_symbol(member(&program, pair, "next"))
        .unwrap();
    let specialization = program.generics().specialization(next).unwrap();
    let value = specialization
        .member_type(member(&program, pair, "value"))
        .unwrap();
    let Some(Type::Tuple(elements)) = program.types().get(value) else {
        panic!()
    };
    assert_eq!(elements[0], u);
    is_builtin(&program, elements[1], ast::BuiltinTypeKind::U8);
    let mut table = program.types().clone();
    assert_eq!(
        specialization
            .substitution
            .apply(&mut table, program.type_of_symbol(parameters[0]).unwrap()),
        Ok(u)
    );
}

#[test]
fn recursive_generic_fields_produce_a_bounded_snapshot_of_specializations() {
    let mut program = declared(Program::new(file(
        "#(type:T)struct Node {next:Node<Node<T>>;}fn f(value:Node<u8>) u8 {return 1;}",
    )));
    let initial = program.types().len();
    GenericResolver::new().resolve(&mut program).unwrap();
    assert!(program.types().len() < initial + 12);
    let node = root(&program, "Node");
    let applied = parameter_type(&program, "f");
    let next = program
        .generics()
        .specialization(applied)
        .unwrap()
        .member_type(member(&program, node, "next"))
        .unwrap();
    assert_ne!(applied, next);
    let count = program.types().len();
    assert!(program.generics().specialization(next).is_none());
    assert_eq!(program.types().len(), count); // Read-only lookup does no expansion.
    let before = program.clone();
    GenericResolver::new().resolve(&mut program).unwrap();
    assert_eq!(program.types(), before.types());
    assert_eq!(program.generics(), before.generics());
}

#[test]
fn explicit_constructor_calls_are_validated_and_dot_method_arguments_stay_deferred() {
    let mut ast = file(
        "#(type:T)struct Box {value:T;}#(type:E)struct Vec {value:E;}fn f(value:u8) u8 {let created=Box<u8>();return value.method();}",
    );
    let ast::Item::Function(function) = &mut ast.items[2] else {
        panic!()
    };
    let ast::Statement::Return(instruction) = &mut function.body.statements[1] else {
        panic!()
    };
    let ast::Expression::Call(call) = instruction.value.as_mut().unwrap() else {
        panic!()
    };
    let ast::Expression::FieldAccess(field) = call.callee.as_mut() else {
        panic!()
    };
    field
        .type_arguments
        .push(ast::Builder::new().ty(&cst("TYPE", "Vec")).unwrap());
    let mut program = declared(Program::new(ast));
    GenericResolver::new().resolve(&mut program).unwrap();
    let call_segment = program
        .node_ids()
        .find(|&node| {
            program
                .node(node)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::PathSegment>()
                .is_some_and(|s| s.name.text == "Box")
        })
        .unwrap();
    let application = program.generics().application(call_segment).unwrap();
    let owner = root(&program, "Box");
    let value = program
        .generics()
        .specialization(application.ty)
        .unwrap()
        .member_type(member(&program, owner, "value"))
        .unwrap();
    is_builtin(&program, value, ast::BuiltinTypeKind::U8);
    assert_eq!(program.generics().deferred_applications().len(), 1);
    let deferred = program.generics().deferred_applications().next().unwrap();
    assert_eq!(program.type_of(deferred.node_id), None);
    assert!(
        matches!(program.types().get(deferred.arguments[0]), Some(Type::Struct {arguments, ..}) if arguments.is_empty())
    );
}

#[test]
fn prerequisites_reruns_clones_and_invalidation_keep_stage_boundaries() {
    let mut not_typed = Program::new(file("fn f() u8 {return 1;}"));
    Resolver::new().resolve(&mut not_typed).unwrap();
    assert_eq!(
        GenericResolver::new().resolve(&mut not_typed).unwrap_err()[0].kind,
        GenericErrorKind::DeclarationTypesRequired
    );
    assert!(!not_typed.has_declaration_types());
    let mut program = resolved("#(type:T)struct Box {value:T;}fn f(value:Box<u8>) u8 {return 1;}");
    let before = program.clone();
    GenericResolver::new().resolve(&mut program).unwrap();
    assert_eq!(program.generics(), before.generics());
    assert_eq!(program.types(), before.types());
    let mut cloned = program.clone();
    cloned
        .intern_type(Type::Builtin(ast::BuiltinTypeKind::U8))
        .unwrap();
    assert!(cloned.has_generic_types());
    assert!(
        cloned
            .intern_type(Type::Struct {
                symbol: SymbolId::new(9999),
                arguments: vec![]
            })
            .is_err()
    );
    assert!(cloned.has_generic_types());
    cloned
        .intern_type(Type::Builtin(ast::BuiltinTypeKind::Char))
        .unwrap();
    assert!(!cloned.has_generic_types());
    assert!(cloned.generics().is_empty());
    assert!(cloned.has_declaration_types());
    assert!(program.has_generic_types());
    TypeResolver::new().resolve(&mut cloned).unwrap();
    assert!(!cloned.has_generic_types());
    assert_eq!(program.ast(), before.ast());
}

#[test]
fn module_declarations_with_the_same_name_keep_distinct_specializations() {
    let mut program = Program::new(file(
        "fn left_use(value:left::Box<u8>) u8 {return 1;}fn right_use(value:right::Box<u8>) u8 {return 1;}",
    ));
    for module in ["left", "right"] {
        program
            .add_module(module, file("#(type:T)pub struct Box {pub value:T;}"))
            .unwrap();
    }
    let mut program = declared(program);
    GenericResolver::new().resolve(&mut program).unwrap();
    let left = parameter_type(&program, "left_use");
    let right = parameter_type(&program, "right_use");
    assert_ne!(left, right);
    let l = program.types().get(left).unwrap().symbol().unwrap();
    let r = program.types().get(right).unwrap().symbol().unwrap();
    assert_ne!(l, r);
    assert!(
        program
            .generics()
            .specialization(left)
            .unwrap()
            .member_type(member(&program, l, "value"))
            .is_some()
    );
    assert!(
        program
            .generics()
            .specialization(left)
            .unwrap()
            .member_type(member(&program, r, "value"))
            .is_none()
    );
}

#[test]
fn inactive_type_applications_are_not_validated_or_materialized() {
    let mut ast = file("#(type:T)struct Box {value:T;}fn f(value:Box<u8>) u8 {return 1;}");
    let span = Span::default();
    let syntax = cst::Node::from_tree("conditional_package_section", vec![], span);
    ast.items
        .push(ast::Item::Conditional(ast::ConditionalPackageSection {
            condition: ast::ConditionalAnnotation {
                condition: ast::SystemCondition::Comparison(ast::SystemComparison {
                    property: ast::SystemProperty::Os,
                    operator: ast::SystemEquality::Equal,
                    value: ast::SystemValue::Windows,
                    syntax: syntax.clone(),
                    node_id: None,
                    scope_id: None,
                    span,
                }),
                syntax: syntax.clone(),
                node_id: None,
                scope_id: None,
                span,
            },
            items: file("fn excluded(value:Box<u8,u16>) u8 {return 1;}").items,
            syntax,
            node_id: None,
            scope_id: None,
            span,
        }));
    let mut program = Program::new(ast);
    program.set_target(crate::program::Target {
        os: crate::program::OperatingSystem::Linux,
        arch: crate::program::Architecture::X86_64,
    });
    let mut program = declared(program);
    GenericResolver::new().resolve(&mut program).unwrap();
    for node in program
        .node_ids()
        .filter(|&node| program.is_active(node) == Some(false))
    {
        assert!(program.generics().application(node).is_none());
    }
}
