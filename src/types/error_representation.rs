//! The program-wide generated enum shared by all cumulative error chains.
//! This is semantic data, not a host/native layout or a second type resolver.
use super::TypeId;
use crate::symbol::SymbolId;
use std::collections::{BTreeMap, BTreeSet};

/// A discriminant in the owning generated enum. Deliberately distinct from a
/// source SymbolId, TypeId or runtime index in a chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ErrorCaseId(usize);
impl ErrorCaseId {
    pub fn index(self) -> usize {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ErrorCase {
    pub id: ErrorCaseId,
    pub payload: TypeId,
    /// Generated declaration identity, attached when the canonical interface
    /// exists. Never manufacture a SymbolId by casting another kind of ID.
    pub symbol: Option<SymbolId>,
}

/// Frozen semantic cases. Equal concrete types share a case; repeated runtime
/// occurrences remain separate sequence elements. IDs belong to this resource
/// generation, which is invalidated together with its saved type analysis.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GeneratedErrorEnum {
    declaration: Option<SymbolId>,
    cases: Vec<ErrorCase>,
    by_type: BTreeMap<TypeId, ErrorCaseId>,
}
impl GeneratedErrorEnum {
    pub(super) fn from_types(types: impl IntoIterator<Item = TypeId>) -> Self {
        let types: BTreeSet<_> = types.into_iter().collect();
        let cases: Vec<_> = types
            .into_iter()
            .enumerate()
            .map(|(index, payload)| ErrorCase {
                id: ErrorCaseId(index),
                payload,
                symbol: None,
            })
            .collect();
        let by_type = cases.iter().map(|case| (case.payload, case.id)).collect();
        Self {
            declaration: None,
            cases,
            by_type,
        }
    }
    pub fn declaration(&self) -> Option<SymbolId> {
        self.declaration
    }
    pub fn cases(&self) -> impl ExactSizeIterator<Item = &ErrorCase> {
        self.cases.iter()
    }
    pub fn case_of(&self, ty: TypeId) -> Option<ErrorCaseId> {
        self.by_type.get(&ty).copied()
    }
    pub fn get(&self, case: ErrorCaseId) -> Option<&ErrorCase> {
        self.cases.get(case.0)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        ast::{BuiltinTypeKind, NodeId},
        body_typer::BodyKey,
        symbol::SymbolId,
        types::{ErrorEquations, ErrorTerm, ErrorVariable, Type, TypeTable},
    };

    #[test]
    fn one_generated_enum_unifies_distinct_domains_and_preserves_causal_occurrences() {
        let mut types = TypeTable::new();
        let u8 = types.intern(Type::Builtin(BuiltinTypeKind::U8)).unwrap();
        let u64 = types.intern(Type::Builtin(BuiltinTypeKind::U64)).unwrap();
        let error = |types: &mut TypeTable, symbol, argument| {
            types
                .intern(Type::Struct {
                    symbol: SymbolId::new(symbol),
                    arguments: vec![argument],
                })
                .unwrap()
        };
        let first = error(&mut types, 1, u8);
        let generic = error(&mut types, 1, u64);
        let other_package = error(&mut types, 2, u8);
        let mut equations = ErrorEquations::default();
        let variables: Vec<_> = (0..3)
            .map(|index| {
                equations.variable(ErrorVariable {
                    context: BodyKey {
                        declaration: NodeId::new(index),
                        arguments: vec![],
                    },
                    node_id: NodeId::new(index + 10),
                })
            })
            .collect();
        for (&variable, ty) in variables.iter().zip([first, generic, other_package]) {
            equations
                .add(
                    variable,
                    ErrorTerm::Concrete {
                        origin: NodeId::new(20),
                        ty,
                    },
                )
                .unwrap();
        }
        equations
            .add(
                variables[0],
                ErrorTerm::Context {
                    origin: NodeId::new(21),
                    reason: first,
                    source: variables[0],
                },
            )
            .unwrap();
        let saved = equations.solve(&types).unwrap();
        let generated = saved.representation();
        assert_eq!(generated.cases().len(), 3);
        let first_case = generated.case_of(first).unwrap();
        assert_eq!(generated.get(first_case).unwrap().payload, first);
        assert_ne!(generated.case_of(generic), Some(first_case));
        assert_ne!(generated.case_of(other_package), Some(first_case));
        assert!(generated.case_of(u8).is_none());
        assert_eq!(
            saved
                .equations()
                .equation(variables[0])
                .unwrap()
                .terms
                .len(),
            2
        );
        assert_eq!(
            saved.representation(),
            equations.solve(&types).unwrap().representation()
        );
    }

    #[test]
    fn no_absorbed_type_means_no_fabricated_enum_case() {
        let saved = ErrorEquations::default().solve(&TypeTable::new()).unwrap();
        assert_eq!(saved.representation().cases().len(), 0);
    }
}
