use super::*;
use crate::resolver::Resolver;
use crate::types::{PartialFieldPath, Type, TypeId, TypeTableError};

fn resolved() -> Program {
    let mut program = Program::new(ast(
        "#(type:T)struct Box {value:T;}enum Choice<U> {Some(U)}#(type:T)#(type:Container<T>)fn main(value:Box<u8>) Box<u8> {}",
    ));
    Resolver::new().resolve(&mut program).unwrap();
    program
}

fn root_symbol(program: &Program, name: &str) -> SymbolId {
    program
        .symbols()
        .lookup(program.root_scope(), name)
        .unwrap()
}

fn populate(program: &mut Program) -> TypeId {
    let ty = program
        .intern_type(Type::Builtin(ast::BuiltinTypeKind::U8))
        .unwrap();
    program.assign_type(program.root_node(), ty).unwrap();
    ty
}

#[test]
fn construction_and_name_resolution_leave_semantic_types_for_the_next_stage() {
    let program = Program::new(ast("struct Foo {}fn main(value:Foo) {}"));
    assert!(program.types().is_empty());
    assert!(program.node_types().is_empty());
    let program = resolved();
    assert!(program.is_resolved());
    for node in program.node_ids() {
        assert_eq!(program.type_of(node), None);
        assert_eq!(program.resolved_type(node), None);
    }
    assert!(program.types().is_empty());
    assert!(program.node_types().is_empty());
    assert!(!program.resolutions().is_empty());
}

#[test]
fn semantic_types_reuse_declarations_and_preserve_ast_and_name_bindings() {
    let mut program = resolved();
    let before = program.clone();
    let box_symbol = root_symbol(&program, "Box");
    let choice = root_symbol(&program, "Choice");
    let t = program
        .symbols()
        .symbol(box_symbol)
        .unwrap()
        .generic_parameters[0];
    let main = root_symbol(&program, "main");
    let constructor = program.symbols().symbol(main).unwrap().generic_parameters[1];
    let member_scope = program
        .symbols()
        .symbol(box_symbol)
        .unwrap()
        .member_scope
        .unwrap();
    let field = program
        .symbols()
        .lookup_local(member_scope, "value")
        .unwrap();
    let ast::Item::Function(main_ast) = &program.ast().items[2] else {
        panic!()
    };
    let ast::Parameter::Whole(value) = &main_ast.header.parameters[0] else {
        panic!()
    };
    let ast::Type::Named(named) = &value.ty else {
        panic!()
    };
    let usage = id(named);
    let return_usage = id(main_ast.header.return_type.as_ref().unwrap());
    let ast::Type::Builtin(builtin) = &named.path.segments[0].type_arguments[0] else {
        panic!()
    };
    let builtin_node = id(builtin);
    let kind = builtin.kind;

    let unit = program.intern_type(Type::Unit).unwrap();
    let u8 = program.intern_type(Type::Builtin(kind)).unwrap();
    let parameter = program
        .intern_type(Type::Parameter {
            symbol: t,
            arguments: vec![],
        })
        .unwrap();
    let box_u8 = program
        .intern_type(Type::Struct {
            symbol: box_symbol,
            arguments: vec![u8],
        })
        .unwrap();
    let choice_box = program
        .intern_type(Type::Enum {
            symbol: choice,
            arguments: vec![box_u8],
        })
        .unwrap();
    let applied = program
        .intern_type(Type::Parameter {
            symbol: constructor,
            arguments: vec![parameter],
        })
        .unwrap();
    let tuple = program
        .intern_type(Type::Tuple(vec![choice_box, applied]))
        .unwrap();
    let partial = program
        .intern_type(Type::Partial {
            base: box_u8,
            fields: vec![PartialFieldPath {
                fields: vec![field],
            }],
        })
        .unwrap();
    assert_eq!(program.types().len(), 8);
    assert_eq!(program.types().get(unit), Some(&Type::Unit));
    assert_eq!(
        program.types().get(tuple),
        Some(&Type::Tuple(vec![choice_box, applied]))
    );
    assert_eq!(
        program.types().get(partial),
        Some(&Type::Partial {
            base: box_u8,
            fields: vec![PartialFieldPath {
                fields: vec![field]
            }]
        })
    );
    program.assign_type(usage, box_u8).unwrap();
    program.assign_type(return_usage, box_u8).unwrap();
    program.assign_type(builtin_node, u8).unwrap();
    assert_eq!(program.type_of(usage), Some(box_u8));
    assert_ne!(usage, return_usage);
    assert_eq!(program.type_of(return_usage), Some(box_u8));
    assert_eq!(program.node_types().len(), 3);
    assert_eq!(program.resolved_type(usage), program.types().get(box_u8));
    assert_eq!(program.symbol_of(usage), Some(box_symbol));
    let target = program.resolved_type(usage).unwrap().symbol().unwrap();
    let ast::Item::Struct(original) = &program.ast().items[0] else {
        panic!()
    };
    assert!(std::ptr::eq(
        program
            .declaration(target)
            .unwrap()
            .as_any()
            .downcast_ref::<ast::StructDefinition>()
            .unwrap(),
        original
    ));
    assert_eq!(program.ast(), before.ast());
    assert_eq!(program.symbols(), before.symbols());
    assert_eq!(program.resolutions(), before.resolutions());
    assert_eq!(program.node_scopes(), before.node_scopes());
    assert!(program.is_resolved());
}

fn id<T: ast::Identified + ?Sized>(node: &T) -> NodeId {
    node.node_id().unwrap()
}

#[test]
fn invalid_type_operations_preserve_all_existing_resources() {
    let mut program = resolved();
    let u8 = populate(&mut program);
    let root = program.root_node();
    let main = root_symbol(&program, "main");
    let box_symbol = root_symbol(&program, "Box");
    let before = program.clone();
    let missing_node = NodeId::new(9999);
    let missing_type = TypeId::new(9999);
    let missing_symbol = SymbolId::new(9999);
    assert_eq!(
        program.assign_type(missing_node, u8),
        Err(ProgramError::InvalidNode(missing_node))
    );
    assert_eq!(
        program.assign_type(root, missing_type),
        Err(ProgramError::Types(TypeTableError::InvalidType(
            missing_type
        )))
    );
    assert_eq!(
        program.intern_type(Type::Struct {
            symbol: missing_symbol,
            arguments: vec![]
        }),
        Err(ProgramError::InvalidSymbol(missing_symbol))
    );
    assert_eq!(
        program.intern_type(Type::Struct {
            symbol: main,
            arguments: vec![]
        }),
        Err(ProgramError::TypeSymbolKindMismatch {
            symbol: main,
            expected: SymbolKind::Struct,
            actual: SymbolKind::Function
        })
    );
    assert_eq!(
        program.intern_type(Type::Enum {
            symbol: box_symbol,
            arguments: vec![]
        }),
        Err(ProgramError::TypeSymbolKindMismatch {
            symbol: box_symbol,
            expected: SymbolKind::Enum,
            actual: SymbolKind::Struct
        })
    );
    assert_eq!(
        program.intern_type(Type::Parameter {
            symbol: box_symbol,
            arguments: vec![]
        }),
        Err(ProgramError::TypeSymbolKindMismatch {
            symbol: box_symbol,
            expected: SymbolKind::TypeParameter,
            actual: SymbolKind::Struct
        })
    );
    assert_eq!(
        program.intern_type(Type::Struct {
            symbol: box_symbol,
            arguments: vec![missing_type]
        }),
        Err(ProgramError::Types(TypeTableError::InvalidType(
            missing_type
        )))
    );
    assert_eq!(program.types(), before.types());
    let base = program
        .intern_type(Type::Struct {
            symbol: box_symbol,
            arguments: vec![u8],
        })
        .unwrap();
    let with_base = program.types().clone();
    assert_eq!(
        program.intern_type(Type::Partial {
            base,
            fields: vec![PartialFieldPath { fields: vec![main] }]
        }),
        Err(ProgramError::TypeSymbolKindMismatch {
            symbol: main,
            expected: SymbolKind::Field,
            actual: SymbolKind::Function
        })
    );
    assert_eq!(program.types(), &with_base);
    assert_eq!(program.node_types(), before.node_types());
    assert_eq!(program.ast(), before.ast());
    assert_eq!(program.symbols(), before.symbols());
    assert_eq!(program.resolutions(), before.resolutions());
    assert_eq!(program.node_scopes(), before.node_scopes());
    assert!(program.is_resolved());
    assert_eq!(program.type_of(missing_node), None);
    assert_eq!(program.resolved_type(missing_node), None);
}

#[test]
fn clone_and_type_reassignment_preserve_source_origins_and_keep_maps_independent() {
    let mut program = resolved();
    let u8 = populate(&mut program);
    let mut cloned = program.clone();
    let root = program.root_node();
    let u16 = cloned
        .intern_type(Type::Builtin(ast::BuiltinTypeKind::U16))
        .unwrap();
    cloned.assign_type(root, u16).unwrap();
    assert_eq!(program.type_of(root), Some(u8));
    assert_eq!(cloned.type_of(root), Some(u16));
    assert_eq!(program.types().get(u16), None);
    assert_eq!(cloned.types().get(u8), program.types().get(u8));
    assert_eq!(cloned.ast(), program.ast());
    drop(program);
    assert_eq!(
        cloned.resolved_type(root),
        Some(&Type::Builtin(ast::BuiltinTypeKind::U16))
    );
    assert_eq!(cloned.node(root).unwrap().syntax(), &cloned.ast().syntax);
}

#[test]
fn successful_resolution_mutations_invalidate_semantic_types_and_keep_existing_nodes() {
    let original = resolved();
    let changes: [fn(&mut Program); 6] = [
        |p| {
            p.create_scope(p.root_scope()).unwrap();
        },
        |p| {
            p.assign_scope(p.root_node(), p.root_scope()).unwrap();
        },
        |p| {
            let declaration = id(&p.ast().items[2]);
            p.declare(p.root_scope(), "manual", SymbolKind::Function, declaration)
                .unwrap();
        },
        |p| {
            p.set_target(Target {
                os: OperatingSystem::Linux,
                arch: Architecture::X86_64,
            });
        },
        |p| {
            p.add_module("util", ast("")).unwrap();
        },
        |p| {
            Resolver::new().resolve(p).unwrap();
        },
    ];
    for change in changes {
        let mut program = original.clone();
        populate(&mut program);
        let nodes: Vec<_> = program.node_ids().collect();
        let syntax = program.ast().syntax.clone();
        change(&mut program);
        assert!(program.types().is_empty());
        assert!(program.node_types().is_empty());
        assert_eq!(program.type_of(program.root_node()), None);
        assert_eq!(program.ast().syntax, syntax);
        for node in nodes {
            assert_eq!(program.node(node).unwrap().node_id(), Some(node));
        }
    }
}

#[test]
fn failed_resolution_mutations_do_not_discard_semantic_storage() {
    let mut program = resolved();
    program.add_module("util", ast("")).unwrap();
    Resolver::new().resolve(&mut program).unwrap();
    populate(&mut program);
    let before = program.clone();
    assert!(program.create_scope(ScopeId::new(9999)).is_err());
    assert!(
        program
            .assign_scope(program.root_node(), ScopeId::new(9999))
            .is_err()
    );
    assert!(
        program
            .declare(
                ScopeId::new(9999),
                "manual",
                SymbolKind::Function,
                program.root_node()
            )
            .is_err()
    );
    assert!(program.add_module("util", ast("")).is_err());
    assert!(program.add_module("missing::child", ast("")).is_err());
    assert_eq!(program.types(), before.types());
    assert_eq!(program.node_types(), before.node_types());
    assert_eq!(program.ast(), before.ast());
    assert_eq!(program.symbols(), before.symbols());
    assert_eq!(program.resolutions(), before.resolutions());
    assert!(program.is_resolved());

    // A failed analysis also preserves the exact storage present at entry.
    let mut invalid = Program::new(ast("fn main(value:Missing) {}"));
    let stored = populate(&mut invalid);
    let before = invalid.clone();
    assert!(Resolver::new().resolve(&mut invalid).is_err());
    assert_eq!(invalid.types(), before.types());
    assert_eq!(invalid.node_types(), before.node_types());
    assert_eq!(invalid.type_of(invalid.root_node()), Some(stored));
}

#[test]
fn grouped_type_info_preserves_compilation_links_and_clone_invalidation_boundaries() {
    let mut program = Program::new(ast("fn main()u8{let value=1;return value+2;}"));
    Resolver::new().resolve(&mut program).unwrap();
    crate::type_resolver::TypeResolver::new()
        .resolve(&mut program)
        .unwrap();
    crate::generic_resolver::GenericResolver::new()
        .resolve(&mut program)
        .unwrap();
    crate::partial_resolver::PartialFieldResolver::new()
        .resolve(&mut program)
        .unwrap();
    crate::feature_checker::FeatureChecker::new()
        .check(&mut program)
        .unwrap();
    crate::expression_typer::ExpressionTyper::new()
        .resolve(&mut program)
        .unwrap();
    crate::operator_typer::OperatorTyper::new()
        .resolve(&mut program)
        .unwrap();
    let ast::Item::Function(main) = &program.ast().items[0] else {
        panic!()
    };
    let ast::Statement::Variable(local) = &main.body.statements[0] else {
        panic!()
    };
    let literal = id(&local.initializer);
    let variable_symbol = program.declared_symbols(id(local)).unwrap()[0];
    let typing: &crate::types::TypeInfo = program.typing();
    let ty = typing.type_of(literal).unwrap();
    assert_eq!(
        typing.types().get(ty),
        Some(&Type::Builtin(ast::BuiltinTypeKind::U8))
    );
    assert_eq!(typing.type_of_symbol(variable_symbol), Some(ty));
    let function = root_symbol(&program, "main");
    assert_eq!(typing.signature_at(id(main)).unwrap().symbol, function);
    assert!(typing.has_operator_types());
    assert!(!typing.has_deferred_operators());
    assert!(
        !typing
            .expression_types()
            .numeric(literal)
            .unwrap()
            .defaulted
    );

    let mut cloned = program.clone();
    assert_eq!(cloned.typing(), program.typing());
    let before = cloned.typing().clone();
    assert!(cloned.assign_type(NodeId::new(usize::MAX), ty).is_err());
    assert_eq!(cloned.typing(), &before);
    cloned.assign_type(cloned.root_node(), ty).unwrap();
    assert!(!cloned.typing().has_declaration_types());
    assert!(!cloned.typing().has_expression_types());
    assert!(!cloned.typing().has_operator_types());
    assert_eq!(cloned.typing().type_of(literal), None);
    assert!(program.typing().has_operator_types());
    assert_eq!(program.typing().type_of(literal), Some(ty));
    assert_eq!(cloned.ast(), program.ast());
    assert_eq!(cloned.symbols(), program.symbols());
    assert_eq!(cloned.resolutions(), program.resolutions());
}
