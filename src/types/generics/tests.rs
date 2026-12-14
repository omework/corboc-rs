use super::*;
use crate::{ast::BuiltinTypeKind, types::PartialFieldPath};

#[test]
fn substitution_traverses_nominal_tuple_and_resolved_partial_types() {
    let mut table = TypeTable::new();
    let t = SymbolId::new(0);
    let parameter = table
        .intern(Type::Parameter {
            symbol: t,
            arguments: vec![],
        })
        .unwrap();
    let number = table.intern(Type::Builtin(BuiltinTypeKind::U8)).unwrap();
    let structure = table
        .intern(Type::Struct {
            symbol: SymbolId::new(1),
            arguments: vec![parameter],
        })
        .unwrap();
    let enumeration = table
        .intern(Type::Enum {
            symbol: SymbolId::new(2),
            arguments: vec![parameter],
        })
        .unwrap();
    let fields = vec![PartialFieldPath {
        fields: vec![SymbolId::new(3)],
    }];
    let partial = table
        .intern(Type::Partial {
            base: structure,
            fields: fields.clone(),
        })
        .unwrap();
    let tuple = table
        .intern(Type::Tuple(vec![enumeration, partial]))
        .unwrap();
    let mut substitution = Substitution::default();
    substitution.insert(t, number);
    let result = substitution.apply(&mut table, tuple).unwrap();
    let Some(Type::Tuple(elements)) = table.get(result) else {
        panic!()
    };
    let Some(Type::Enum { arguments, .. }) = table.get(elements[0]) else {
        panic!()
    };
    assert_eq!(arguments, &[number]);
    let Some(Type::Partial {
        base,
        fields: selected,
    }) = table.get(elements[1])
    else {
        panic!()
    };
    assert_eq!(selected, &fields);
    assert_eq!(
        table.get(*base),
        Some(&Type::Struct {
            symbol: SymbolId::new(1),
            arguments: vec![number]
        })
    );
    let count = table.len();
    assert_eq!(substitution.apply(&mut table, tuple), Ok(result));
    assert_eq!(table.len(), count);
}

#[test]
fn constructor_identity_and_replacement_preserve_the_original_application_arguments() {
    let mut table = TypeTable::new();
    let c = SymbolId::new(0);
    let t = SymbolId::new(1);
    let constructor = table
        .intern(Type::Parameter {
            symbol: c,
            arguments: vec![],
        })
        .unwrap();
    let parameter = table
        .intern(Type::Parameter {
            symbol: t,
            arguments: vec![],
        })
        .unwrap();
    let application = table
        .intern(Type::Parameter {
            symbol: c,
            arguments: vec![parameter],
        })
        .unwrap();
    let number = table.intern(Type::Builtin(BuiltinTypeKind::U8)).unwrap();
    let mut identity = Substitution::default();
    identity.insert(c, constructor);
    identity.insert(t, number);
    let result = identity.apply(&mut table, application).unwrap();
    assert_eq!(
        table.get(result),
        Some(&Type::Parameter {
            symbol: c,
            arguments: vec![number]
        })
    );
    let enumeration = table
        .intern(Type::Enum {
            symbol: SymbolId::new(2),
            arguments: vec![],
        })
        .unwrap();
    identity.insert(c, enumeration);
    let result = identity.apply(&mut table, application).unwrap();
    assert_eq!(
        table.get(result),
        Some(&Type::Enum {
            symbol: SymbolId::new(2),
            arguments: vec![number]
        })
    );
}

#[test]
fn substitution_errors_roll_back_all_intermediate_type_insertions() {
    let mut table = TypeTable::new();
    let t = SymbolId::new(0);
    let c = SymbolId::new(1);
    let parameter = table
        .intern(Type::Parameter {
            symbol: t,
            arguments: vec![],
        })
        .unwrap();
    let number = table.intern(Type::Builtin(BuiltinTypeKind::U8)).unwrap();
    let structure = table
        .intern(Type::Struct {
            symbol: SymbolId::new(2),
            arguments: vec![parameter],
        })
        .unwrap();
    let invalid = table
        .intern(Type::Parameter {
            symbol: c,
            arguments: vec![parameter],
        })
        .unwrap();
    let tuple = table.intern(Type::Tuple(vec![structure, invalid])).unwrap();
    let partial = table
        .intern(Type::Partial {
            base: parameter,
            fields: vec![PartialFieldPath {
                fields: vec![SymbolId::new(3)],
            }],
        })
        .unwrap();
    let mut substitution = Substitution::default();
    substitution.insert(t, number);
    substitution.insert(c, number);
    let before = table.clone();
    assert_eq!(
        substitution.apply(&mut table, tuple),
        Err(SubstitutionError::NotConstructor(number))
    );
    assert_eq!(table, before);
    assert_eq!(
        substitution.apply(&mut table, partial),
        Err(SubstitutionError::Types(
            TypeTableError::InvalidPartialBase(number)
        ))
    );
    assert_eq!(table, before);
    let missing = TypeId::new(9999);
    assert_eq!(
        substitution.apply(&mut table, missing),
        Err(SubstitutionError::Types(TypeTableError::InvalidType(
            missing
        )))
    );
    assert_eq!(table, before);
}
