//! Type-only acquisition compatibility. Availability and restitution are later proofs.
use super::{Type, TypeId, TypeTable};
pub(crate) fn accepts(types: &TypeTable, expected: TypeId, actual: TypeId) -> bool {
    if expected == actual {
        return true;
    }
    match (types.get(expected), types.get(actual)) {
        (
            Some(Type::Partial {
                base: expected_base,
                ..
            }),
            _,
        ) if *expected_base == actual => true,
        (
            Some(Type::Partial {
                base: eb,
                fields: ef,
            }),
            Some(Type::Partial {
                base: ab,
                fields: af,
            }),
        ) if eb == ab => ef.iter().all(|required| {
            af.iter()
                .any(|available| required.fields.starts_with(&available.fields))
        }),
        _ => false,
    }
}
