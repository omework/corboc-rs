use super::*;

fn builtin(table: &mut TypeTable, kind: BuiltinTypeKind) -> TypeId {
    table.intern(Type::Builtin(kind)).unwrap()
}

#[test]
fn builtins_and_unit_are_interned_once_with_stable_indexed_access() {
    use BuiltinTypeKind::*;
    let mut table = TypeTable::new();
    assert!(table.is_empty());
    let unit = table.intern(Type::Unit).unwrap();
    for kind in [
        U8, U16, U32, U64, Usize, I8, I16, I32, I64, Isize, F32, F64, Str, Bool, Char,
    ] {
        let id = builtin(&mut table, kind);
        assert_eq!(table.get(id), Some(&Type::Builtin(kind)));
        assert_eq!(builtin(&mut table, kind), id);
    }
    assert_eq!(table.intern(Type::Unit), Ok(unit));
    assert_eq!(table.len(), 16);
    for (index, (id, ty)) in table.iter().enumerate() {
        assert_eq!(id.index(), index);
        assert_eq!(table.get(id), Some(ty));
    }
    assert_eq!(table.get(TypeId::new(usize::MAX)), None);
}

#[test]
fn nominal_declaration_identity_and_ordered_arguments_distinguish_types() {
    let mut table = TypeTable::new();
    let u8 = builtin(&mut table, BuiltinTypeKind::U8);
    let u16 = builtin(&mut table, BuiltinTypeKind::U16);
    let first = SymbolId::new(0);
    let second = SymbolId::new(1);
    let box_u8 = Type::Struct {
        symbol: first,
        arguments: vec![u8],
    };
    let id = table.intern(box_u8.clone()).unwrap();
    assert_eq!(table.intern(box_u8), Ok(id));
    for different in [
        Type::Struct {
            symbol: first,
            arguments: vec![u16],
        },
        Type::Struct {
            symbol: second,
            arguments: vec![u8],
        },
        Type::Struct {
            symbol: first,
            arguments: vec![],
        },
        Type::Enum {
            symbol: first,
            arguments: vec![u8],
        },
        Type::Struct {
            symbol: first,
            arguments: vec![u8, u16],
        },
        Type::Struct {
            symbol: first,
            arguments: vec![u16, u8],
        },
    ] {
        assert_ne!(table.intern(different).unwrap(), id);
    }
    let ordered = table
        .intern(Type::Struct {
            symbol: first,
            arguments: vec![u8, u16],
        })
        .unwrap();
    let reversed = table
        .intern(Type::Struct {
            symbol: first,
            arguments: vec![u16, u8],
        })
        .unwrap();
    assert_ne!(ordered, reversed);
    let parameter = table
        .intern(Type::Parameter {
            symbol: second,
            arguments: vec![],
        })
        .unwrap();
    let constructor = Type::Parameter {
        symbol: SymbolId::new(2),
        arguments: vec![parameter],
    };
    let applied = table.intern(constructor.clone()).unwrap();
    assert_eq!(table.intern(constructor), Ok(applied));
    assert_ne!(parameter, applied);
    assert_eq!(table.get(applied).unwrap().symbol(), Some(SymbolId::new(2)));
    assert_eq!(table.get(id).unwrap().symbol(), Some(first));
    assert_eq!(table.get(u8).unwrap().symbol(), None);
}

#[test]
fn tuples_preserve_element_order_and_nesting() {
    let mut table = TypeTable::new();
    let number = builtin(&mut table, BuiltinTypeKind::U8);
    let boolean = builtin(&mut table, BuiltinTypeKind::Bool);
    let pair = table.intern(Type::Tuple(vec![number, boolean])).unwrap();
    assert_eq!(table.intern(Type::Tuple(vec![number, boolean])), Ok(pair));
    let reversed = table.intern(Type::Tuple(vec![boolean, number])).unwrap();
    assert_ne!(pair, reversed);
    let nested = table.intern(Type::Tuple(vec![number, pair])).unwrap();
    let flat = table
        .intern(Type::Tuple(vec![number, number, boolean]))
        .unwrap();
    assert_ne!(nested, flat);
    assert_eq!(table.get(nested).unwrap().symbol(), None);
}

#[test]
fn partial_field_sets_are_canonical_but_each_nested_path_keeps_its_order() {
    let mut table = TypeTable::new();
    let base = table
        .intern(Type::Struct {
            symbol: SymbolId::new(0),
            arguments: vec![],
        })
        .unwrap();
    let a = PartialFieldPath {
        fields: vec![SymbolId::new(1)],
    };
    let bc = PartialFieldPath {
        fields: vec![SymbolId::new(2), SymbolId::new(3)],
    };
    let first = table
        .intern(Type::Partial {
            base,
            fields: vec![bc.clone(), a.clone(), a.clone()],
        })
        .unwrap();
    let reordered = table
        .intern(Type::Partial {
            base,
            fields: vec![a.clone(), bc.clone()],
        })
        .unwrap();
    assert_eq!(first, reordered);
    assert_eq!(
        table.get(first),
        Some(&Type::Partial {
            base,
            fields: vec![a, bc]
        })
    );
    let reversed = table
        .intern(Type::Partial {
            base,
            fields: vec![PartialFieldPath {
                fields: vec![SymbolId::new(3), SymbolId::new(2)],
            }],
        })
        .unwrap();
    assert_ne!(first, reversed);
    assert_eq!(table.get(first).unwrap().symbol(), None);
}

#[test]
fn invalid_references_and_shapes_leave_the_table_unchanged() {
    let mut table = TypeTable::new();
    let number = builtin(&mut table, BuiltinTypeKind::U8);
    let base = table
        .intern(Type::Struct {
            symbol: SymbolId::new(0),
            arguments: vec![],
        })
        .unwrap();
    let missing = TypeId::new(999);
    let path = PartialFieldPath {
        fields: vec![SymbolId::new(1)],
    };
    let cases = [
        (
            Type::Struct {
                symbol: SymbolId::new(0),
                arguments: vec![missing],
            },
            TypeTableError::InvalidType(missing),
        ),
        (
            Type::Enum {
                symbol: SymbolId::new(0),
                arguments: vec![missing],
            },
            TypeTableError::InvalidType(missing),
        ),
        (
            Type::Parameter {
                symbol: SymbolId::new(0),
                arguments: vec![missing],
            },
            TypeTableError::InvalidType(missing),
        ),
        (
            Type::Tuple(vec![number, missing]),
            TypeTableError::InvalidType(missing),
        ),
        (Type::Tuple(vec![]), TypeTableError::InvalidTupleArity(0)),
        (
            Type::Tuple(vec![number]),
            TypeTableError::InvalidTupleArity(1),
        ),
        (
            Type::Partial {
                base: missing,
                fields: vec![path.clone()],
            },
            TypeTableError::InvalidType(missing),
        ),
        (
            Type::Partial {
                base: number,
                fields: vec![path],
            },
            TypeTableError::InvalidPartialBase(number),
        ),
        (
            Type::Partial {
                base,
                fields: vec![],
            },
            TypeTableError::EmptyPartialFields,
        ),
        (
            Type::Partial {
                base,
                fields: vec![PartialFieldPath { fields: vec![] }],
            },
            TypeTableError::EmptyFieldPath,
        ),
    ];
    for (ty, error) in cases {
        let before = table.clone();
        assert_eq!(table.intern(ty), Err(error));
        assert_eq!(table, before);
    }
}

#[test]
fn cloning_preserves_ids_and_owns_independent_storage() {
    let mut table = TypeTable::new();
    let u8 = builtin(&mut table, BuiltinTypeKind::U8);
    let mut cloned = table.clone();
    assert_eq!(cloned, table);
    let u16 = builtin(&mut cloned, BuiltinTypeKind::U16);
    assert_eq!(table.len(), 1);
    assert_eq!(table.get(u16), None);
    drop(table);
    assert_eq!(cloned.get(u8), Some(&Type::Builtin(BuiltinTypeKind::U8)));
    assert_eq!(cloned.get(u16), Some(&Type::Builtin(BuiltinTypeKind::U16)));
}

#[test]
fn callable_interfaces_preserve_source_contracts_and_validate_children_transactionally() {
    use crate::{
        ast::NodeId,
        types::{CallableType, ParameterContract},
    };
    let mut table = TypeTable::new();
    let u8 = table.intern(Type::Builtin(BuiltinTypeKind::U8)).unwrap();
    let unit = table.intern(Type::Unit).unwrap();
    let callable = CallableType {
        arguments: vec![],
        partial_parameters: vec![],
        declaration: NodeId::new(4),
        parameters: vec![u8],
        contracts: vec![ParameterContract {
            send: false,
            retain: true,
            read: false,
        }],
        return_type: unit,
        generic_parameters: vec![],
        is_async: false,
        return_contract: None,
    };
    let first = table.intern(Type::Callable(callable.clone())).unwrap();
    assert_eq!(
        table.intern(Type::Callable(callable.clone())).unwrap(),
        first
    );
    let mut other = callable.clone();
    other.declaration = NodeId::new(5);
    assert_ne!(table.intern(Type::Callable(other)).unwrap(), first);
    let mut other = callable.clone();
    other.contracts[0].retain = false;
    assert_ne!(table.intern(Type::Callable(other)).unwrap(), first);
    let before = table.clone();
    let mut bad = callable.clone();
    bad.contracts.clear();
    assert_eq!(
        table.intern(Type::Callable(bad)),
        Err(TypeTableError::InvalidCallableArity {
            parameters: 1,
            contracts: 0
        })
    );
    assert_eq!(table, before);
    let mut bad = callable;
    bad.return_type = TypeId::new(usize::MAX);
    assert!(table.intern(Type::Callable(bad)).is_err());
    assert_eq!(table, before);
}
#[test]
fn callable_argument_environments_are_canonical_maps_and_conflicts_are_transactional() {
    let mut table = TypeTable::new();
    let u8 = table
        .intern(Type::Builtin(crate::ast::BuiltinTypeKind::U8))
        .unwrap();
    let u16 = table
        .intern(Type::Builtin(crate::ast::BuiltinTypeKind::U16))
        .unwrap();
    let mut c = CallableType {
        declaration: crate::ast::NodeId::new(0),
        parameters: vec![],
        partial_parameters: vec![],
        contracts: vec![],
        return_type: u8,
        generic_parameters: vec![],
        arguments: vec![(SymbolId::new(2), u8), (SymbolId::new(1), u16)],
        is_async: false,
        return_contract: None,
    };
    let first = table.intern(Type::Callable(c.clone())).unwrap();
    c.arguments.reverse();
    c.arguments.push(c.arguments[0]);
    assert_eq!(table.intern(Type::Callable(c.clone())).unwrap(), first);
    c.arguments.push((SymbolId::new(1), u8));
    let old = table.clone();
    assert!(matches!(
        table.intern(Type::Callable(c)),
        Err(TypeTableError::ConflictingCallableArgument(_))
    ));
    assert_eq!(table, old);
}
