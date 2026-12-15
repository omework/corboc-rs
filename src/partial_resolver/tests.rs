use super::*;
use crate::{
    ast::Span,
    types::{PartialFieldPath, TypeTableError},
};
use crate::{
    cst, generic_resolver::GenericResolver, grammar, resolver::Resolver,
    type_resolver::TypeResolver,
};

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
fn generic(mut program: Program) -> Program {
    Resolver::new().resolve(&mut program).unwrap();
    TypeResolver::new().resolve(&mut program).unwrap();
    GenericResolver::new().resolve(&mut program).unwrap();
    program
}
fn resolve(text: &str) -> Program {
    let mut program = generic(Program::new(file(text)));
    PartialFieldResolver::new().resolve(&mut program).unwrap();
    program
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
fn partial_parameter<'a>(program: &'a Program, function: &str) -> &'a ParameterSignature {
    &program
        .signature(root(program, function))
        .unwrap()
        .parameters[0]
}
fn builtin(program: &Program, ty: TypeId, kind: ast::BuiltinTypeKind) {
    assert_eq!(program.types().get(ty), Some(&Type::Builtin(kind)));
}

#[test]
fn nested_paths_bind_existing_fields_and_finish_parameter_signatures() {
    let mut program = generic(Program::new(file(
        "struct Config {enabled:bool;}struct Data {config:Config;count:u8;}struct Foo {data:Data;}fn process(value: read Foo{data.config}) u8 {return 1;}",
    )));
    let before = program.clone();
    let source = program.signatures().partial_types().next().unwrap().clone();
    let param = partial_parameter(&program, "process").clone();
    PartialFieldResolver::new().resolve(&mut program).unwrap();
    assert!(program.has_partial_types());
    let result = program
        .field_resolutions()
        .partial_type(source.node_id, source.base)
        .unwrap();
    assert_eq!(result.paths.len(), 1);
    let path = &result.paths[0];
    let foo = root(&program, "Foo");
    let data = root(&program, "Data");
    assert_eq!(
        path.fields.iter().map(|f| f.symbol).collect::<Vec<_>>(),
        [
            member(&program, foo, "data"),
            member(&program, data, "config")
        ]
    );
    assert_eq!(
        path.ty,
        program.type_of_symbol(root(&program, "Config")).unwrap()
    );
    assert_eq!(
        program.types().get(result.ty),
        Some(&Type::Partial {
            base: source.base,
            fields: vec![PartialFieldPath {
                fields: path.fields.iter().map(|f| f.symbol).collect()
            }]
        })
    );
    assert_eq!(
        partial_parameter(&program, "process").ty,
        SignatureType::Resolved(result.ty)
    );
    assert_eq!(
        program.signatures().parameter(param.symbol).unwrap().ty,
        SignatureType::Resolved(result.ty)
    );
    assert_eq!(program.type_of_symbol(param.symbol), Some(result.ty));
    assert_eq!(program.type_of(param.declaration), Some(result.ty));
    assert_eq!(program.type_of(source.node_id), Some(result.ty));
    assert_eq!(program.type_of(path.node_id), Some(path.ty));
    for field in &path.fields {
        assert_eq!(
            program.field_symbol(field.node_id, source.base),
            Some(field.symbol)
        );
        assert_eq!(program.type_of(field.node_id), Some(field.ty));
        assert_eq!(
            program
                .field_resolutions()
                .field(field.node_id, source.base),
            Some(field)
        );
        assert!(
            program
                .declaration(field.symbol)
                .unwrap()
                .as_any()
                .is::<ast::StructFieldDefinition>()
        );
        assert!(std::ptr::eq(
            program
                .resolved_field_declaration(field.node_id, source.base)
                .unwrap(),
            program.declaration(field.symbol).unwrap()
        ));
    }
    assert!(partial_parameter(&program, "process").contract.read);
    assert!(!partial_parameter(&program, "process").contract.retain);
    assert_eq!(program.ast(), before.ast());
    assert_eq!(program.symbols(), before.symbols());
    assert_eq!(program.resolutions(), before.resolutions());
    assert_eq!(program.node_scopes(), before.node_scopes());
}

#[test]
fn generic_paths_use_specialized_types_and_resolve_newly_encountered_member_types() {
    let program = resolve(
        "#(type:T)struct Node {next:Node<Node<T>>;}#(type:T)struct Box {value:T;}fn process(value: read Box<Node<u8>>{value.next.next}) u8 {return 1;}",
    );
    let source = program.signatures().partial_types().next().unwrap();
    let result = program
        .field_resolutions()
        .partial_type(source.node_id, source.base)
        .unwrap();
    let fields = &result.paths[0].fields;
    assert_eq!(fields.len(), 3);
    assert_eq!(
        program.types().get(fields[0].ty).unwrap().symbol(),
        Some(root(&program, "Node"))
    );
    assert!(program.generics().specialization(fields[2].owner).is_none());
    assert_eq!(
        program
            .field_resolutions()
            .member_type(fields[2].owner, fields[2].symbol),
        Some(fields[2].ty)
    );
    assert_ne!(fields[1].ty, fields[2].ty);
    assert!(program.types().len() < 30); // Finite source path, no recursive namespace expansion.
}

#[test]
fn each_generic_instantiation_keeps_its_own_selection_types_and_receiver_signature() {
    let program = resolve(
        "#(type:T)struct Box {value:T;fn get(self: read{value}) u8 {return 1;}}fn first(value:Box<u8>) u8 {return 1;}fn second(value:Box<u16>) u8 {return 1;}",
    );
    let source = program.signatures().partial_types().next().unwrap();
    let owner = root(&program, "Box");
    let method = member(&program, owner, "get");
    let mut actuals = Vec::new();
    for (function, kind) in [
        ("first", ast::BuiltinTypeKind::U8),
        ("second", ast::BuiltinTypeKind::U16),
    ] {
        let base = partial_parameter(&program, function).ty.type_id().unwrap();
        let resolved = program
            .field_resolutions()
            .partial_type(source.node_id, base)
            .unwrap();
        builtin(&program, resolved.paths[0].ty, kind);
        let receiver = program
            .generics()
            .specialization(base)
            .unwrap()
            .method(method)
            .unwrap()
            .receiver
            .as_ref()
            .unwrap();
        assert_eq!(receiver.ty, SignatureType::Resolved(resolved.ty));
        actuals.push(resolved.ty);
    }
    assert_ne!(actuals[0], actuals[1]);
    let original = program
        .field_resolutions()
        .partial_type(source.node_id, source.base)
        .unwrap();
    assert!(matches!(
        program.types().get(original.paths[0].ty),
        Some(Type::Parameter { .. })
    ));
    assert_eq!(
        program.type_of(original.paths[0].fields[0].node_id),
        Some(original.paths[0].ty)
    );
}

#[test]
fn dependent_generic_paths_remain_explicit_while_concrete_instantiations_resolve() {
    let program = resolve(
        "struct Data {inner:u8;}#(type:T)struct Box {value:T;fn get(self: read{value.inner}) u8 {return 1;}}fn process(value:Box<Data>) u8 {return 1;}",
    );
    let source = program.signatures().partial_types().next().unwrap();
    let pending = program
        .field_resolutions()
        .deferred_partial(source.node_id, source.base)
        .unwrap();
    assert_eq!(pending.unresolved.len(), 1);
    assert_eq!(pending.unresolved[0].prefix.len(), 1);
    assert!(matches!(
        program.types().get(pending.unresolved[0].ty),
        Some(Type::Parameter { .. })
    ));
    let owner = root(&program, "Box");
    let method = member(&program, owner, "get");
    assert!(matches!(
        program
            .signature(method)
            .unwrap()
            .receiver
            .as_ref()
            .unwrap()
            .ty,
        SignatureType::Partial(_)
    ));
    let actual = partial_parameter(&program, "process").ty.type_id().unwrap();
    let resolved = program
        .field_resolutions()
        .partial_type(source.node_id, actual)
        .unwrap();
    builtin(&program, resolved.paths[0].ty, ast::BuiltinTypeKind::U8);
    assert_eq!(
        program
            .generics()
            .specialization(actual)
            .unwrap()
            .method(method)
            .unwrap()
            .receiver
            .as_ref()
            .unwrap()
            .ty,
        SignatureType::Resolved(resolved.ty)
    );
}

#[test]
fn missing_fields_non_fields_and_primitive_intermediates_report_saved_locations_transactionally() {
    for (source, expected) in [
        (
            "struct Foo {}fn missing() u8 {return 1;}fn process(value: read Foo{missing}) u8 {return 1;}",
            "missing",
        ),
        (
            "struct Foo {fn method(self) u8 {return 1;}}fn process(value: read Foo{method}) u8 {return 1;}",
            "method",
        ),
        (
            "struct Foo {data:u8;}fn process(value: read Foo{data.inner}) u8 {return 1;}",
            "primitive",
        ),
        (
            "#(type:T)struct Node {next:Node<Node<T>>;}fn process(value: read Node<u8>{next.next.missing}) u8 {return 1;}",
            "missing",
        ),
    ] {
        let mut program = generic(Program::new(file(source)));
        let before = program.clone();
        let errors = PartialFieldResolver::new()
            .resolve(&mut program)
            .unwrap_err();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(match expected {
            "missing" =>
                matches!(&errors[0].kind, PartialFieldErrorKind::UnknownField {name, ..} if name == "missing"),
            "method" => matches!(errors[0].kind, PartialFieldErrorKind::NotField(_)),
            _ => matches!(errors[0].kind, PartialFieldErrorKind::NotStruct { .. }),
        });
        if let PartialFieldErrorKind::UnknownField { owner, .. } = errors[0].kind {
            assert!(program.declaration(owner).is_some());
        }
        assert_eq!(
            errors[0].span,
            program.node(errors[0].node_id).unwrap().span()
        );
        assert!(
            program
                .node(errors[0].node_id)
                .unwrap()
                .as_any()
                .is::<ast::Identifier>()
        );
        assert_eq!(program.types(), before.types());
        assert_eq!(program.node_types(), before.node_types());
        assert_eq!(program.symbol_types(), before.symbol_types());
        assert_eq!(program.signatures(), before.signatures());
        assert_eq!(program.generics(), before.generics());
        assert_eq!(program.ast(), before.ast());
        assert!(!program.has_partial_types());
        assert!(program.has_generic_types());
    }
}

#[test]
fn privacy_is_module_wide_and_checked_at_every_path_segment() {
    resolve(
        "struct Foo {secret:u8;}struct Other {fn process(value: read Foo{secret}) u8 {return 1;}}",
    );
    for (module, selection, name) in [
        ("pub struct Foo {secret:u8;}", "secret", "secret"),
        (
            "pub struct Inner {secret:u8;}pub struct Foo {pub data:Inner;}",
            "data.secret",
            "secret",
        ),
        (
            "pub struct Inner {pub secret:u8;}pub struct Foo {data:Inner;}",
            "data.secret",
            "data",
        ),
    ] {
        let mut program = Program::new(file(&format!(
            "use util::Foo;fn process(value: read Foo{{{selection}}}) u8 {{return 1;}}"
        )));
        let util = program.add_module("util", file(module)).unwrap();
        let mut program = generic(program);
        let errors = PartialFieldResolver::new()
            .resolve(&mut program)
            .unwrap_err();
        let PartialFieldErrorKind::PrivateField {
            symbol,
            declaration,
        } = errors[0].kind
        else {
            panic!("{errors:?}")
        };
        assert_eq!(program.symbols().symbol(symbol).unwrap().name, name);
        assert_eq!(program.module_of(declaration), Some(util));
        assert_eq!(
            program.module_of(errors[0].node_id),
            Some(crate::program::ModuleId::new(0))
        );
    }
    // A public method's own private receiver selection belongs to its defining module.
    let mut program = Program::new(file("use util::Foo;fn process(value:Foo) u8 {return 1;}"));
    program
        .add_module(
            "util",
            file("pub struct Foo {secret:u8;pub fn get(self: read{secret}) u8 {return 1;}}"),
        )
        .unwrap();
    let mut program = generic(program);
    PartialFieldResolver::new().resolve(&mut program).unwrap();
    assert!(program.has_partial_types());
}

#[test]
fn equivalent_selections_share_a_type_but_keep_their_own_source_paths() {
    let program = resolve(
        "struct Foo {first:u8;second:u16;}fn a(value: read Foo{second,first}) u8 {return 1;}fn b(value: read Foo{first,second}) u8 {return 1;}fn c(value: read Foo{first,first}) u8 {return 1;}fn d(value: read Foo{first}) u8 {return 1;}",
    );
    assert_eq!(
        partial_parameter(&program, "a").ty,
        partial_parameter(&program, "b").ty
    );
    assert_eq!(
        partial_parameter(&program, "c").ty,
        partial_parameter(&program, "d").ty
    );
    let original: Vec<_> = program.signatures().partial_types().collect();
    assert_eq!(original.len(), 4);
    let duplicates = program
        .field_resolutions()
        .resolved_partials()
        .find(|r| r.paths.len() == 2 && r.paths[0].fields[0].symbol == r.paths[1].fields[0].symbol)
        .unwrap();
    assert_ne!(duplicates.paths[0].node_id, duplicates.paths[1].node_id);
}

#[test]
fn missing_earlier_resources_are_reported_without_rebuilding_them() {
    let mut program = Program::new(file(
        "struct Foo {data:u8;}fn process(value: read Foo{data}) u8 {return 1;}",
    ));
    Resolver::new().resolve(&mut program).unwrap();
    TypeResolver::new().resolve(&mut program).unwrap();
    assert_eq!(
        PartialFieldResolver::new()
            .resolve(&mut program)
            .unwrap_err()[0]
            .kind,
        PartialFieldErrorKind::GenericTypesRequired
    );
    assert!(!program.has_generic_types());
    GenericResolver::new().resolve(&mut program).unwrap();
    let owner = root(&program, "Foo");
    let field = member(&program, owner, "data");
    let base = program.type_of_symbol(owner).unwrap();
    let mut generics = program.generics().clone();
    generics
        .specializations
        .get_mut(&base)
        .unwrap()
        .members
        .remove(&field);
    let mut symbols = program.symbol_types().clone();
    symbols.remove(&field);
    program.install_declaration_types(
        program.types().clone(),
        program.node_types().clone(),
        symbols,
        program.signatures().clone(),
    );
    program.install_generic_types(program.types().clone(), generics);
    let before = program.clone();
    let errors = PartialFieldResolver::new()
        .resolve(&mut program)
        .unwrap_err();
    assert_eq!(
        errors[0].kind,
        PartialFieldErrorKind::MissingFieldType(field)
    );
    assert_eq!(program.types(), before.types());
    assert_eq!(program.signatures(), before.signatures());
}

#[test]
fn reruns_clones_and_upstream_changes_preserve_stage_contracts() {
    let mut program = resolve(
        "#(type:T)struct Box {value:T;fn get(self: read{value}) u8 {return 1;}}fn process(value: read Box<u8>{value}) u8 {return 1;}",
    );
    let before = program.clone();
    PartialFieldResolver::new().resolve(&mut program).unwrap();
    assert_eq!(program.types(), before.types());
    assert_eq!(program.field_resolutions(), before.field_resolutions());
    assert_eq!(program.node_types(), before.node_types());
    assert_eq!(program.symbol_types(), before.symbol_types());
    assert_eq!(program.signatures(), before.signatures());
    assert_eq!(program.generics(), before.generics());
    let mut clone = program.clone();
    assert!(
        clone
            .assign_type(NodeId::new(9999), TypeId::new(9999))
            .is_err()
    );
    assert!(clone.has_partial_types());
    clone
        .intern_type(Type::Builtin(ast::BuiltinTypeKind::U8))
        .unwrap();
    assert!(clone.has_partial_types());
    clone
        .intern_type(Type::Builtin(ast::BuiltinTypeKind::Char))
        .unwrap();
    assert!(!clone.has_partial_types());
    assert!(clone.field_resolutions().is_empty());
    assert!(program.has_partial_types());
    GenericResolver::new().resolve(&mut clone).unwrap();
    assert!(!clone.has_partial_types());
    PartialFieldResolver::new().resolve(&mut clone).unwrap();
    assert!(clone.has_partial_types());
    assert_eq!(
        partial_parameter(&clone, "process").ty,
        partial_parameter(&program, "process").ty
    );
    Resolver::new().resolve(&mut clone).unwrap();
    assert!(!clone.has_partial_types());
    assert!(clone.field_resolutions().is_empty());
}

#[test]
fn empty_partial_selections_fail_with_structured_errors() {
    let mut ast = file("struct Foo {data:u8;}fn process(value: read Foo{data}) u8 {return 1;}");
    let ast::Item::Function(function) = &mut ast.items[1] else {
        panic!()
    };
    let ast::Parameter::Partial(parameter) = &mut function.header.parameters[0] else {
        panic!()
    };
    parameter.ty.fields.paths.clear();
    let mut program = generic(Program::new(ast));
    let errors = PartialFieldResolver::new()
        .resolve(&mut program)
        .unwrap_err();
    assert_eq!(
        errors[0].kind,
        PartialFieldErrorKind::InvalidType(TypeTableError::EmptyPartialFields)
    );
}

#[test]
fn unconstrained_parameter_bases_remain_deferred_without_a_false_complete_type() {
    let program = resolve("#(type:T)fn process(value: read T{inner}) u8 {return 1;}");
    let source = program.signatures().partial_types().next().unwrap();
    let pending = program
        .field_resolutions()
        .deferred_partial(source.node_id, source.base)
        .unwrap();
    assert_eq!(pending.unresolved.len(), 1);
    assert!(pending.unresolved[0].prefix.is_empty());
    assert!(
        program
            .field_resolutions()
            .partial_type(source.node_id, source.base)
            .is_none()
    );
    let parameter = partial_parameter(&program, "process");
    assert!(matches!(parameter.ty, SignatureType::Partial(_)));
    assert_eq!(program.type_of_symbol(parameter.symbol), None);
    assert_eq!(program.type_of(source.node_id), None);
}

#[test]
fn excluded_selections_keep_their_source_without_field_bindings() {
    let mut ast = file("struct Foo {data:u8;}fn process(value: read Foo{data}) u8 {return 1;}");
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
            items: file("fn excluded(value: read Foo{missing}) u8 {return 1;}").items,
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
    let mut program = generic(program);
    PartialFieldResolver::new().resolve(&mut program).unwrap();
    assert_eq!(program.field_resolutions().resolved_partials().len(), 1);
    for node in program
        .node_ids()
        .filter(|&node| program.is_active(node) == Some(false))
    {
        assert_eq!(program.type_of(node), None);
        assert!(program.node(node).is_some());
    }
}
