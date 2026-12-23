use super::*;
use crate::{cst, grammar, resolver::Resolver, types::SignatureType};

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
fn named(mut program: Program) -> Program {
    Resolver::new().resolve(&mut program).unwrap();
    program
}
fn typed(mut program: Program) -> Program {
    TypeResolver::new().resolve(&mut program).unwrap();
    assert!(program.has_declaration_types());
    for (&node, &ty) in program.node_types() {
        assert!(program.node(node).is_some());
        assert!(program.types().get(ty).is_some());
    }
    for (&symbol, &ty) in program.symbol_types() {
        assert!(program.declaration(symbol).is_some());
        assert!(program.types().get(ty).is_some());
    }
    program
}
fn resolve(text: &str) -> Program {
    typed(named(Program::new(file(text))))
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
fn builtin(program: &Program, ty: TypeId, expected: ast::BuiltinTypeKind) {
    assert_eq!(program.types().get(ty), Some(&Type::Builtin(expected)));
}
fn self_type() -> ast::Type {
    ast::Builder::new().ty(&cst("TYPE_SELF", "Self")).unwrap()
}

#[test]
fn declarations_and_function_signatures_reuse_the_existing_ast_and_name_resources() {
    let named = named(Program::new(file(
        "struct User {age:u8;}async fn is_adult(user: retain read User) bool {return 1==1;}fn main(value:User) bool {return is_adult(value);}",
    )));
    let before = named.clone();
    let program = typed(named);
    let user = root(&program, "User");
    let function = root(&program, "is_adult");
    let signature = program.signature(function).unwrap();
    assert!(signature.is_async);
    assert!(signature.receiver.is_none());
    assert!(signature.generic_parameters.is_empty());
    assert_eq!(signature.parameters.len(), 1);
    assert_eq!(
        signature.parameters[0].contract,
        ParameterContract {
            send: false,
            retain: true,
            read: true
        }
    );
    let user_type = program.type_of_symbol(user).unwrap();
    assert_eq!(
        signature.parameters[0].ty,
        SignatureType::Resolved(user_type)
    );
    assert_eq!(
        program.type_of_symbol(signature.parameters[0].symbol),
        Some(user_type)
    );
    builtin(
        &program,
        signature.return_type.unwrap(),
        ast::BuiltinTypeKind::Bool,
    );
    let age = member(&program, user, "age");
    builtin(
        &program,
        program.type_of_symbol(age).unwrap(),
        ast::BuiltinTypeKind::U8,
    );
    assert_eq!(
        program.type_of(program.symbols().symbol(age).unwrap().declaration),
        program.type_of_symbol(age)
    );
    let ast::Item::Function(original) = &program.ast().items[1] else {
        panic!()
    };
    assert_eq!(signature.declaration, id(original));
    assert_eq!(signature.header, id(&original.header));
    assert_eq!(program.signature_of(id(original)), Some(signature));
    assert_eq!(program.signature_of(id(&original.header)), Some(signature));
    let usage = program
        .node_ids()
        .find(|&node| {
            program
                .node(node)
                .unwrap()
                .as_any()
                .is::<ast::NameExpression>()
                && program.symbol_of(node) == Some(function)
        })
        .unwrap();
    assert_eq!(program.signature_of(usage), Some(signature));
    assert_eq!(program.type_of(usage), None); // Expression typing is a later pass.
    assert!(std::ptr::eq(
        program.declaration(signature.parameters[0].symbol).unwrap(),
        original.header.parameters[0].as_component()
    ));
    assert_eq!(program.ast(), before.ast());
    assert_eq!(program.symbols(), before.symbols());
    assert_eq!(program.resolutions(), before.resolutions());
    assert_eq!(program.node_scopes(), before.node_scopes());
}

#[test]
fn generic_definitions_receivers_and_variants_keep_formal_types_without_expanding_fields() {
    let program = resolve(
        "#(type:T)struct Box {value:T;fn get(self) T {return;}}enum Choice<U> {Some(U),Empty}struct Node {next:Node;}",
    );
    let box_symbol = root(&program, "Box");
    let t = program
        .symbols()
        .symbol(box_symbol)
        .unwrap()
        .generic_parameters[0];
    let t_type = program.type_of_symbol(t).unwrap();
    let box_type = program.type_of_symbol(box_symbol).unwrap();
    assert_eq!(
        program.types().get(box_type),
        Some(&Type::Struct {
            symbol: box_symbol,
            arguments: vec![t_type]
        })
    );
    assert_eq!(
        program.type_of_symbol(member(&program, box_symbol, "value")),
        Some(t_type)
    );
    let get = program
        .signature(member(&program, box_symbol, "get"))
        .unwrap();
    assert_eq!(
        get.receiver.as_ref().unwrap().ty,
        SignatureType::Resolved(box_type)
    );
    assert_eq!(get.return_type, Some(t_type));
    let choice = root(&program, "Choice");
    let u = program.symbols().symbol(choice).unwrap().generic_parameters[0];
    let some = program
        .signatures()
        .variant(member(&program, choice, "Some"))
        .unwrap();
    assert_eq!(some.enum_type, program.type_of_symbol(choice).unwrap());
    assert_eq!(some.payload, [program.type_of_symbol(u).unwrap()]);
    assert!(
        program
            .signatures()
            .variant(member(&program, choice, "Empty"))
            .unwrap()
            .payload
            .is_empty()
    );
    let node = root(&program, "Node");
    assert_eq!(
        program.type_of_symbol(member(&program, node, "next")),
        program.type_of_symbol(node)
    );
}

#[test]
fn specializations_nested_arguments_and_generic_constructors_have_distinct_canonical_types() {
    let program = resolve(
        "struct Foo {}#(type:T)struct Box {value:T;}#(type:T)#(type:Container<T>)fn apply(value:Container<(T,Box<Foo>)>) Box<u8> {return;}",
    );
    let signature = program.signature(root(&program, "apply")).unwrap();
    assert_eq!(signature.generic_parameters.len(), 2);
    let t = signature.generic_parameters[0];
    assert!(
        matches!(program.types().get(t), Some(Type::Parameter {arguments, ..}) if arguments.is_empty())
    );
    let Some(Type::Parameter {
        symbol: constructor,
        arguments,
    }) = program.types().get(signature.generic_parameters[1])
    else {
        panic!()
    };
    assert!(arguments.is_empty());
    let Some(Type::Parameter { symbol, arguments }) = program
        .types()
        .get(signature.parameters[0].ty.type_id().unwrap())
    else {
        panic!()
    };
    assert_eq!(symbol, constructor);
    let Some(Type::Tuple(elements)) = program.types().get(arguments[0]) else {
        panic!()
    };
    assert_eq!(elements[0], t);
    let Some(Type::Struct {
        symbol: box_symbol,
        arguments,
    }) = program.types().get(elements[1])
    else {
        panic!()
    };
    assert_eq!(*box_symbol, root(&program, "Box"));
    assert_eq!(
        arguments,
        &[program.type_of_symbol(root(&program, "Foo")).unwrap()]
    );
    let Some(Type::Struct { symbol, arguments }) =
        program.types().get(signature.return_type.unwrap())
    else {
        panic!()
    };
    assert_eq!(symbol, box_symbol);
    builtin(&program, arguments[0], ast::BuiltinTypeKind::U8);
    assert_ne!(elements[1], signature.return_type.unwrap());
}

#[test]
fn self_types_use_saved_feature_bindings_and_receivers_use_the_same_owner() {
    let mut ast =
        file("#(type:T with {fn clone(self) u8;})struct Box {value:T;fn get(self) u8 {}}");
    let ast::Item::Struct(structure) = &mut ast.items[0] else {
        panic!()
    };
    let ast::Annotation::FeatureType(feature) = &mut structure.annotations[0] else {
        panic!()
    };
    let ast::FeatureTypeMember::Method(clone) = &mut feature.blocks[0].members[0] else {
        panic!()
    };
    clone.return_type = Some(self_type());
    let ast::StructMember::Method(get) = &mut structure.members[1] else {
        panic!()
    };
    get.header.return_type = Some(self_type());
    let program = typed(named(Program::new(ast)));
    let box_symbol = root(&program, "Box");
    let t = program
        .symbols()
        .symbol(box_symbol)
        .unwrap()
        .generic_parameters[0];
    let clone_scope = program.symbols().symbol(t).unwrap().constraint_scopes[0];
    let clone_symbol = program
        .symbols()
        .lookup_local(clone_scope, "clone")
        .unwrap();
    let signature = program.signature(clone_symbol).unwrap();
    assert_eq!(signature.return_type, program.type_of_symbol(t));
    assert_eq!(
        signature.receiver.as_ref().unwrap().ty.type_id(),
        program.type_of_symbol(t)
    );
    let get = program
        .signature(member(&program, box_symbol, "get"))
        .unwrap();
    assert_eq!(get.return_type, program.type_of_symbol(box_symbol));
    assert_eq!(
        get.receiver.as_ref().unwrap().ty.type_id(),
        program.type_of_symbol(box_symbol)
    );
}

#[test]
fn imported_types_constants_and_typed_tuple_locals_keep_symbol_specific_types() {
    let mut program = Program::new(file(
        "use util::Foo;const LIMIT:u8=1;fn main(value:Foo) u8 {let (left,right):(u8,bool)=(1,1==1);return left;}",
    ));
    let module = program
        .add_module("util", file("pub struct Foo {pub value:u8;}"))
        .unwrap();
    let program = typed(named(program));
    let function = program.signature(root(&program, "main")).unwrap();
    let foo = program
        .resolved_type(function.parameters[0].declaration)
        .unwrap()
        .symbol()
        .unwrap();
    assert_eq!(program.symbols().symbol(foo).unwrap().module, module);
    builtin(
        &program,
        program.type_of_symbol(root(&program, "LIMIT")).unwrap(),
        ast::BuiltinTypeKind::U8,
    );
    let variable = program
        .node_ids()
        .find_map(|node| {
            program
                .node(node)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::VariableDeclaration>()
        })
        .unwrap();
    let symbols = program.declared_symbols(id(variable)).unwrap();
    assert_eq!(symbols.len(), 2);
    builtin(
        &program,
        program.type_of_symbol(symbols[0]).unwrap(),
        ast::BuiltinTypeKind::U8,
    );
    builtin(
        &program,
        program.type_of_symbol(symbols[1]).unwrap(),
        ast::BuiltinTypeKind::Bool,
    );
    assert!(
        matches!(program.resolved_type(id(variable)), Some(Type::Tuple(elements)) if elements.len() == 2)
    );
}

#[test]
fn partial_parameters_and_receivers_retain_explicit_deferred_selections() {
    let program = resolve(
        "struct Foo {data:u8;fn get(self: read{data}) u8 {return 1;}}fn take(value: read Foo{data.config}) u8 {return 1;}",
    );
    let take = program.signature(root(&program, "take")).unwrap();
    let parameter = &take.parameters[0];
    let SignatureType::Partial(partial) = &parameter.ty else {
        panic!()
    };
    assert_eq!(
        partial.base,
        program.type_of_symbol(root(&program, "Foo")).unwrap()
    );
    assert!(parameter.contract.read);
    assert!(!parameter.contract.retain);
    assert_eq!(program.type_of(parameter.declaration), None);
    assert_eq!(program.type_of_symbol(parameter.symbol), None);
    assert_eq!(
        program.signatures().parameter(parameter.symbol),
        Some(parameter)
    );
    assert_eq!(program.type_of(partial.node_id), None);
    assert_eq!(
        program.signatures().partial_type(partial.node_id),
        Some(partial)
    );
    let fields = program
        .node(partial.fields)
        .unwrap()
        .as_any()
        .downcast_ref::<ast::PartialFields>()
        .unwrap();
    assert_eq!(
        fields.paths[0]
            .segments
            .iter()
            .map(|name| name.text.as_str())
            .collect::<Vec<_>>(),
        ["data", "config"]
    );
    let get = program
        .signature(member(&program, root(&program, "Foo"), "get"))
        .unwrap();
    let SignatureType::Partial(receiver) = &get.receiver.as_ref().unwrap().ty else {
        panic!()
    };
    assert_eq!(receiver.base, partial.base);
    assert_eq!(program.signatures().partial_types().len(), 2);
}

#[test]
fn prerequisite_failures_and_missing_saved_bindings_do_not_trigger_earlier_stages() {
    let mut program = Program::new(file("struct Foo {}fn main(value:Foo) u8 {return 1;}"));
    let ty = program
        .intern_type(Type::Builtin(ast::BuiltinTypeKind::Char))
        .unwrap();
    program.assign_type(program.root_node(), ty).unwrap();
    let before = program.clone();
    let errors = TypeResolver::new().resolve(&mut program).unwrap_err();
    assert_eq!(
        errors[0].kind,
        TypeResolutionErrorKind::NameResolutionRequired
    );
    assert_eq!(program.ast(), before.ast());
    assert_eq!(program.types(), before.types());
    assert_eq!(program.node_types(), before.node_types());

    let mut program = named(program);
    // Simulate incomplete previous-stage resources. A hidden resolver rerun would
    // repair this by looking up Foo, but this pass must report the missing link.
    program.install_resolution(
        program.symbols().clone(),
        program.node_scopes().clone(),
        crate::symbol::ResolutionTable::default(),
        HashSet::new(),
    );
    let named_type = program
        .node_ids()
        .find(|&node| program.node(node).unwrap().as_any().is::<ast::NamedType>())
        .unwrap();
    let before = program.clone();
    let errors = TypeResolver::new().resolve(&mut program).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].node_id, named_type);
    assert_eq!(errors[0].span, program.node(named_type).unwrap().span());
    assert_eq!(errors[0].kind, TypeResolutionErrorKind::MissingNameBinding);
    assert_eq!(program.types(), before.types());
    assert_eq!(program.resolutions(), before.resolutions());
}

#[test]
fn inconsistent_tuple_declarations_fail_transactionally_with_existing_locations() {
    let mut program = named(Program::new(file(
        "fn main() u8 {let (left,right):(u8,bool,u16)=(1,1==1);return 1;}",
    )));
    let old_type = program
        .intern_type(Type::Builtin(ast::BuiltinTypeKind::Char))
        .unwrap();
    program.assign_type(program.root_node(), old_type).unwrap();
    let before = program.clone();
    let errors = TypeResolver::new().resolve(&mut program).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(
        errors[0].kind,
        TypeResolutionErrorKind::TupleBindingArity {
            bindings: 2,
            types: 3
        }
    );
    assert_eq!(
        errors[0].span,
        program.node(errors[0].node_id).unwrap().span()
    );
    assert_eq!(program.types(), before.types());
    assert_eq!(program.node_types(), before.node_types());
    assert_eq!(program.symbol_types(), before.symbol_types());
    assert_eq!(program.signatures(), before.signatures());
    assert_eq!(program.ast(), before.ast());
    assert_eq!(program.resolutions(), before.resolutions());
    assert!(!program.has_declaration_types());
}

#[test]
fn reruns_clones_and_manual_mutations_preserve_or_invalidate_the_correct_resources() {
    let mut program = resolve("struct User {age:u8;}fn main(value:User) bool {return 1==1;}");
    let before = program.clone();
    TypeResolver::new().resolve(&mut program).unwrap();
    assert_eq!(program.types(), before.types());
    assert_eq!(program.node_types(), before.node_types());
    assert_eq!(program.symbol_types(), before.symbol_types());
    assert_eq!(program.signatures(), before.signatures());
    assert_eq!(program.ast(), before.ast());
    let mut cloned = program.clone();
    cloned
        .intern_type(Type::Builtin(ast::BuiltinTypeKind::Char))
        .unwrap();
    assert!(cloned.has_declaration_types());
    assert_eq!(cloned.signatures(), program.signatures());
    let node = cloned.root_node();
    let missing = TypeId::new(9999);
    assert!(cloned.assign_type(node, missing).is_err());
    assert!(cloned.has_declaration_types());
    let existing = cloned.type_of_symbol(root(&cloned, "User")).unwrap();
    cloned.assign_type(node, existing).unwrap();
    assert!(!cloned.has_declaration_types());
    assert!(cloned.signatures().is_empty());
    assert!(cloned.symbol_types().is_empty());
    assert!(program.has_declaration_types());
    assert!(!program.signatures().is_empty());
    let mut cloned = program.clone();
    Resolver::new().resolve(&mut cloned).unwrap();
    assert!(!cloned.has_declaration_types());
    assert!(cloned.types().is_empty());
    assert!(cloned.symbol_types().is_empty());
    assert!(cloned.signatures().is_empty());
}

#[test]
fn inactive_sections_keep_their_ast_but_produce_no_types_or_signatures() {
    let mut ast = file("fn main() u8 {return 1;}");
    let span = Span::default();
    let syntax = cst::Node::from_tree("conditional_package_section", vec![], span);
    let condition = ast::SystemCondition::Comparison(ast::SystemComparison {
        property: ast::SystemProperty::Os,
        operator: ast::SystemEquality::Equal,
        value: ast::SystemValue::Windows,
        syntax: syntax.clone(),
        node_id: None,
        scope_id: None,
        span,
    });
    ast.items
        .push(ast::Item::Conditional(ast::ConditionalPackageSection {
            condition: ast::ConditionalAnnotation {
                condition,
                syntax: syntax.clone(),
                node_id: None,
                scope_id: None,
                span,
            },
            items: file("fn excluded(value:Missing) u16 {return 1;}").items,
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
    let program = typed(named(program));
    assert_eq!(program.signatures().functions().len(), 1);
    let excluded: Vec<_> = program
        .node_ids()
        .filter(|&node| program.is_active(node) == Some(false))
        .collect();
    assert!(!excluded.is_empty());
    for node in excluded {
        assert_eq!(program.type_of(node), None);
        assert_eq!(program.signature_of(node), None);
        assert!(program.node(node).is_some());
    }
}

#[test]
fn absent_annotations_and_inferred_locals_are_preserved_without_body_inference() {
    let program = resolve("fn main() {let inferred=1;return inferred;}");
    let signature = program.signature(root(&program, "main")).unwrap();
    assert_eq!(signature.return_type, None);
    let local = program
        .symbols()
        .symbols()
        .iter()
        .find(|symbol| symbol.name == "inferred")
        .unwrap();
    assert_eq!(program.type_of_symbol(local.id), None);
    assert_eq!(program.type_of(local.declaration), None);
    assert_eq!(program.type_of_symbol(signature.symbol), None);
}

#[test]
fn provisional_return_annotations_resolve_to_declaration_parameter_positions() {
    let program = resolve(
        "struct Data{new(){}}fn choose(flag:bool,a:Data,b:Data)Data #(return:a|b){if flag{return a;}return b;}",
    );
    let signature = program.signature(root(&program, "choose")).unwrap();
    assert_eq!(
        signature.return_contract.alternatives,
        vec![
            vec![crate::types::ReturnSource::input(1)],
            vec![crate::types::ReturnSource::input(2)]
        ]
    );
    let annotation = program
        .node(signature.return_annotation.unwrap())
        .unwrap()
        .as_any()
        .downcast_ref::<ast::ReturnAnnotation>()
        .unwrap();
    for (source, parameter) in annotation.sources.iter().zip(&signature.parameters[1..]) {
        assert_eq!(
            program.resolutions().get(id(source)),
            Some(parameter.symbol)
        );
        assert_eq!(
            program.node_scopes().get(&id(source)).copied(),
            Some(parameter.declaration).and_then(|node| program.node_scopes().get(&node).copied())
        );
    }
    let program = resolve("struct Data{new(){}fn keep(self)Self #(return:self){return self;}}");
    let signature = program
        .signatures()
        .functions()
        .find(|signature| signature.receiver.is_some())
        .unwrap();
    assert_eq!(
        signature.return_contract.alternatives,
        vec![vec![crate::types::ReturnSource::input(0)]]
    );
}

#[test]
fn provisional_return_annotation_rejects_unknown_outer_duplicate_and_unit_sources() {
    for source in [
        "fn f(value:i64)i64 #(return:missing){return value;}",
        "fn outer()i64{return 1;}fn f()i64 #(return:outer){return 1;}",
    ] {
        let mut program = Program::new(file(source));
        let errors = Resolver::new().resolve(&mut program).unwrap_err();
        assert!(errors.iter().any(|error| matches!(
            error.kind,
            crate::resolver::ResolutionErrorKind::InvalidReturnSource { .. }
        )));
        assert!(!program.is_resolved());
    }
    for source in [
        "fn f(value:i64)i64 #(return:value|value){return value;}",
        "fn f(value:i64) #(return:value){}",
    ] {
        let mut program = named(Program::new(file(source)));
        let errors = TypeResolver::new().resolve(&mut program).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|error| error.kind == TypeResolutionErrorKind::InvalidReturnRelationship)
        );
        assert!(!program.has_declaration_types());
    }
}

#[test]
fn provisional_return_contract_is_saved_in_calls_and_checked_in_feature_signatures() {
    let source = "#(type:T with {fn stay(self)Self #(return:self);})fn call(value:T)T #(return:value){return value.stay();}struct Data{new(){}fn stay(self)Self #(return:self){return self;}}fn main(){let item=Data::new();let result=call<Data>(item);}";
    let mut program = Program::new(file(source));
    Resolver::new().resolve(&mut program).unwrap();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut program)
        .unwrap();
    assert!(program.call_types().resolved().any(|call| {
        call.return_contract.as_ref().is_some_and(|contract| {
            contract.alternatives == vec![vec![crate::types::ReturnSource::input(0)]]
        })
    }));
    let source = source.replace(
        "struct Data{new(){}fn stay(self)Self #(return:self)",
        "struct Data{new(){}fn stay(self)Self",
    );
    let mut program = Program::new(file(&source));
    Resolver::new().resolve(&mut program).unwrap();
    assert!(
        crate::type_analysis::TypeAnalyzer::new()
            .resolve(&mut program)
            .is_err()
    );
    assert!(!program.has_type_resolution());
}

#[test]
fn provisional_return_field_sources_save_exact_declaration_identities() {
    let program = resolve(
        "struct Inner{left:i64;right:i64;}struct Outer{inner:Inner;}fn get(value:Outer)i64 #(return:value.inner.left|value.inner.right){return value.inner.left;}",
    );
    let signature = program.signature(root(&program, "get")).unwrap();
    let alternatives = &signature.return_contract.alternatives;
    assert_eq!(alternatives.len(), 2);
    assert_eq!(alternatives[0][0].parameter, 0);
    assert_eq!(alternatives[1][0].parameter, 0);
    assert_eq!(alternatives[0][0].fields.len(), 2);
    assert_eq!(alternatives[0][0].fields[0], alternatives[1][0].fields[0]);
    assert_ne!(alternatives[0][0].fields[1], alternatives[1][0].fields[1]);
    for alternative in alternatives {
        for field in &alternative[0].fields {
            assert_eq!(
                program.symbols().symbol(*field).unwrap().kind,
                SymbolKind::Field
            );
        }
    }
}

#[test]
fn provisional_return_field_sources_reject_unknown_nonfield_and_duplicate_paths() {
    for source in [
        "struct Data{value:i64;}fn get(value:Data)i64 #(return:value.missing){return value.value;}",
        "struct Data{value:i64;fn other()i64{return 1;}}fn get(value:Data)i64 #(return:value.other){return value.value;}",
        "struct Data{value:i64;}fn get(value:Data)i64 #(return:value.value|value.value){return value.value;}",
    ] {
        let mut program = Program::new(file(source));
        Resolver::new().resolve(&mut program).unwrap();
        let errors = TypeResolver::new().resolve(&mut program).unwrap_err();
        assert!(
            errors.iter().any(|error| matches!(
                error.kind,
                TypeResolutionErrorKind::ReturnField(_)
                    | TypeResolutionErrorKind::InvalidReturnRelationship
            )),
            "{errors:?}"
        );
        assert!(!program.has_declaration_types());
    }
}

#[test]
fn return_sources_save_canonical_positions_without_a_condition_mapping() {
    let program =
        resolve("fn choose(flag:bool,a:i64,b:i64)i64 #(return:a|b){if flag{return a;}return b;}");
    let signature = program.signature(root(&program, "choose")).unwrap();
    assert_eq!(
        signature.return_contract.alternatives,
        vec![
            vec![crate::types::ReturnSource::input(1)],
            vec![crate::types::ReturnSource::input(2)],
        ]
    );
}

#[test]
fn return_sources_survive_generic_specialization_and_bound_method_calls() {
    let source = "struct Data{flag:bool;left:i64;right:i64;new(){self.flag=true;self.left=1;self.right=2;}fn pick(self)i64 #(return:self.left|self.right){if self.flag{return self.left;}return self.right;}}#(type:T)fn choose(flag:read bool,a:T,b:T)T #(return:a|b){if flag{return a;}return b;}fn main()i64{let data=Data::new();{let method=data.pick;let n=method();}return choose(true,1,2);}";
    let mut program = Program::new(file(source));
    Resolver::new().resolve(&mut program).unwrap();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut program)
        .unwrap();
    let contracts: Vec<_> = program
        .call_types()
        .resolved()
        .filter_map(|call| call.return_contract.as_ref())
        .collect();
    assert!(contracts.iter().any(|contract| {
        contract.alternatives.len() == 2
            && contract.alternatives.iter().all(|alternative| {
                alternative.len() == 1
                    && alternative[0].parameter == 0
                    && alternative[0].fields.len() == 1
            })
    }));
    assert!(contracts.iter().any(|contract| contract.alternatives
        == vec![
            vec![crate::types::ReturnSource::input(1)],
            vec![crate::types::ReturnSource::input(2)],
        ]));
}

#[test]
fn return_source_named_when_remains_an_ordinary_identifier() {
    let program = resolve("fn identity(when:i64)i64 #(return:when){return when;}");
    assert_eq!(
        program
            .signature(root(&program, "identity"))
            .unwrap()
            .return_contract
            .alternatives[0][0]
            .parameter,
        0
    );
}

#[test]
fn partial_unique_signatures_keep_fields_positions_and_arithmetic() {
    use crate::types::AcquisitionKey as Key;
    let program = resolve(concat!(
        "struct Store{items:[i64];}",
        "fn at(store:Store,i:usize)i64\n",
        "#(return: partial store.items in scope(i%2: unique)){return store.items[i%2];}"
    ));
    let signature = program.signature(root(&program, "at")).unwrap();
    let source = &signature.return_contract.alternatives[0][0];
    assert!(source.partial);
    assert_eq!(source.parameter, 0);
    assert_eq!(source.fields.len(), 1);
    assert_eq!(
        program.symbols().symbol(source.fields[0]).unwrap().name,
        "items"
    );
    assert_eq!(
        source.unique,
        Some(Key::Binary(
            ast::BinaryOperatorKind::Remainder,
            Box::new(Key::Input(1)),
            Box::new(Key::Integer(2)),
        ))
    );
    for source in [
        "fn at(xs:[i64],flag:bool)i64 #(return:partial xs in scope(flag:unique)){return xs[0];}",
        "fn at(xs:retain [i64],i:usize)i64 #(return:partial xs in scope(i:unique)){return xs[i];}",
        "fn at(xs:[i64],i:usize)i64 #(return:partial xs in scope(i==0:unique)){return xs[i];}",
    ] {
        let mut program = named(Program::new(file(source)));
        let errors = TypeResolver::new().resolve(&mut program).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| e.kind == TypeResolutionErrorKind::InvalidReturnRelationship)
        );
        assert!(!program.has_declaration_types());
    }
}
