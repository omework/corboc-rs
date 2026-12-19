//! Monotone equations for compiler-composed error sets.
//!
//! Inputs are saved type/node identities, not source text. Equations retain
//! propagation and cause provenance separately from normalized type membership.
//! This resource does not choose a value layout or implement ownership changes.
use super::{GeneratedErrorEnum, TypeId, TypeTable};
use crate::{ast::NodeId, body_typer::BodyKey};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ErrorVariableId(usize);
impl ErrorVariableId {
    pub fn index(self) -> usize {
        self.0
    }
}

/// A value's error domain in its exact concrete body context. Distinct input,
/// expression and return positions can have independent domains in one body.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ErrorVariable {
    pub context: BodyKey,
    pub node_id: NodeId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorTerm {
    Concrete {
        origin: NodeId,
        ty: TypeId,
    },
    Forward {
        origin: NodeId,
        source: ErrorVariableId,
    },
    /// Adding context to an existing error preserves its possible cause types.
    /// If the source domain is empty, this mapping cannot produce an error.
    Context {
        origin: NodeId,
        reason: TypeId,
        source: ErrorVariableId,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorEquation {
    pub variable: ErrorVariable,
    pub terms: Vec<ErrorTerm>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorEquationError {
    UnknownVariable(ErrorVariableId),
    InvalidType { origin: NodeId, ty: TypeId },
}
impl fmt::Display for ErrorEquationError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownVariable(variable) => {
                write!(out, "unknown error variable {}", variable.index())
            }
            Self::InvalidType { origin, ty } => write!(
                out,
                "unknown error type {} at node {}",
                ty.index(),
                origin.index()
            ),
        }
    }
}
impl std::error::Error for ErrorEquationError {}

/// Built by semantic lowering. Merely calling a fallible function creates no
/// forwarding edge: only error values that escape contribute to an output.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ErrorEquations {
    equations: Vec<ErrorEquation>,
    variables: HashMap<ErrorVariable, ErrorVariableId>,
}
impl ErrorEquations {
    pub fn variable(&mut self, variable: ErrorVariable) -> ErrorVariableId {
        if let Some(&id) = self.variables.get(&variable) {
            return id;
        }
        let id = ErrorVariableId(self.equations.len());
        self.variables.insert(variable.clone(), id);
        self.equations.push(ErrorEquation {
            variable,
            terms: vec![],
        });
        id
    }

    pub fn equation(&self, id: ErrorVariableId) -> Option<&ErrorEquation> {
        self.equations.get(id.0)
    }

    pub fn find(&self, variable: &ErrorVariable) -> Option<ErrorVariableId> {
        self.variables.get(variable).copied()
    }

    pub fn equations(&self) -> impl ExactSizeIterator<Item = &ErrorEquation> {
        self.equations.iter()
    }

    pub fn add(
        &mut self,
        target: ErrorVariableId,
        term: ErrorTerm,
    ) -> Result<(), ErrorEquationError> {
        if self.equation(target).is_none() {
            return Err(ErrorEquationError::UnknownVariable(target));
        }
        if let ErrorTerm::Forward { source, .. } | ErrorTerm::Context { source, .. } = &term {
            if self.equation(*source).is_none() {
                return Err(ErrorEquationError::UnknownVariable(*source));
            }
        }
        self.equations[target.0].terms.push(term);
        Ok(())
    }

    /// Computes the least fixed point over the finite, supplied type universe.
    /// No depth cutoff, new type construction or preceding pass is involved.
    /// Inputs remain unchanged and no partial result is published on failure.
    pub fn solve(&self, types: &TypeTable) -> Result<ErrorSets, ErrorEquationError> {
        let count = self.equations.len();
        let mut values = vec![BTreeSet::new(); count];
        let mut dependants = vec![BTreeSet::new(); count];
        for (target, equation) in self.equations.iter().enumerate() {
            for term in &equation.terms {
                let (origin, ty) = match term {
                    ErrorTerm::Concrete { origin, ty } => (*origin, Some(*ty)),
                    ErrorTerm::Context { origin, reason, .. } => (*origin, Some(*reason)),
                    ErrorTerm::Forward { origin, .. } => (*origin, None),
                };
                if let Some(ty) = ty {
                    if types.get(ty).is_none() {
                        return Err(ErrorEquationError::InvalidType { origin, ty });
                    }
                }
                match term {
                    ErrorTerm::Concrete { ty, .. } => {
                        values[target].insert(*ty);
                    }
                    ErrorTerm::Forward { source, .. } | ErrorTerm::Context { source, .. } => {
                        dependants[source.0].insert(target);
                    }
                }
            }
        }
        let mut pending: VecDeque<_> = (0..count).collect();
        let mut queued = vec![true; count];
        while let Some(target) = pending.pop_front() {
            queued[target] = false;
            let mut next = values[target].clone();
            for term in &self.equations[target].terms {
                match term {
                    ErrorTerm::Concrete { .. } => {}
                    ErrorTerm::Forward { source, .. } => {
                        next.extend(&values[source.0]);
                    }
                    ErrorTerm::Context { reason, source, .. } => {
                        if !values[source.0].is_empty() {
                            next.insert(*reason);
                            next.extend(&values[source.0]);
                        }
                    }
                }
            }
            if next != values[target] {
                values[target] = next;
                for &dependant in &dependants[target] {
                    if !queued[dependant] {
                        queued[dependant] = true;
                        pending.push_back(dependant);
                    }
                }
            }
        }
        // Type normalization must not merge causal sites or erase their links.
        let mut canonical = BTreeMap::new();
        let mut sets = vec![];
        let domains = values
            .into_iter()
            .map(|value| {
                if let Some(&id) = canonical.get(&value) {
                    id
                } else {
                    let id = ErrorSetId(sets.len());
                    canonical.insert(value.clone(), id);
                    sets.push(value);
                    id
                }
            })
            .collect();
        let representation = GeneratedErrorEnum::from_types(
            sets.iter()
                .flat_map(|set: &BTreeSet<TypeId>| set.iter().copied()),
        );
        Ok(ErrorSets {
            equations: self.clone(),
            sets,
            domains,
            representation,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ErrorSetId(usize);
impl ErrorSetId {
    pub fn index(self) -> usize {
        self.0
    }
}

/// A self-contained solution with saved equations and canonical type sets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorSets {
    equations: ErrorEquations,
    sets: Vec<BTreeSet<TypeId>>,
    domains: Vec<ErrorSetId>,
    representation: GeneratedErrorEnum,
}
impl ErrorSets {
    /// One enum for all absorbed domains in this compilation, not a layout per
    /// function. Per-position domains remain available independently.
    pub fn representation(&self) -> &GeneratedErrorEnum {
        &self.representation
    }
    pub fn equations(&self) -> &ErrorEquations {
        &self.equations
    }

    pub fn domain(&self, variable: ErrorVariableId) -> Option<ErrorSetId> {
        self.domains.get(variable.0).copied()
    }

    pub fn types(&self, set: ErrorSetId) -> Option<&BTreeSet<TypeId>> {
        self.sets.get(set.0)
    }
}

#[cfg(test)]
mod tests;
