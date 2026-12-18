//! Feature satisfaction is a pass within type resolution. It consumes saved
//! symbols/types/signatures and never invokes an earlier compiler pass.
use crate::{
    ast::{NodeId, ScopeId, Span},
    program::Program,
    symbol::SymbolId,
    types::{self, FeatureTable},
};
use std::{collections::HashSet, fmt};
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemberMismatch {
    MissingMember,
    NotCallable,
    PrivateMember,
    MissingSignature,
    Async,
    Receiver,
    ParameterCount,
    GenericParameters,
    GenericBounds,
    Contract,
    ParameterType,
    ReturnType,
    PartialSelection { node_id: NodeId, message: String },
    TypeData(String),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureMemberFailure {
    pub requirement: SymbolId,
    pub implementation: Option<SymbolId>,
    pub reason: MemberMismatch,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureAlternativeFailure {
    pub required_block: ScopeId,
    pub provided_block: Option<ScopeId>,
    pub members: Vec<FeatureMemberFailure>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeatureErrorKind {
    PartialTypesRequired,
    TypeRestriction {
        parameter: SymbolId,
        restriction: NodeId,
    },
    Unsatisfied {
        parameter: SymbolId,
        alternatives: Vec<FeatureAlternativeFailure>,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureError {
    pub node_id: NodeId,
    pub span: Span,
    pub kind: FeatureErrorKind,
}
impl fmt::Display for FeatureError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}:{}: ", self.span.line, self.span.column)?;
        match &self.kind {
            FeatureErrorKind::TypeRestriction {
                parameter,
                restriction,
            } => write!(
                out,
                "type argument for parameter {} is outside the allowed types declared at node {}",
                parameter.index(),
                restriction.index()
            ),
            FeatureErrorKind::PartialTypesRequired => write!(
                out,
                "feature checking requires completed partial type resolution"
            ),
            FeatureErrorKind::Unsatisfied {
                parameter,
                alternatives,
            } => {
                write!(
                    out,
                    "feature requirements for parameter {} are not satisfied",
                    parameter.index()
                )?;
                for alternative in alternatives {
                    for member in &alternative.members {
                        write!(
                            out,
                            "; requirement {}: {:?}",
                            member.requirement.index(),
                            member.reason
                        )?;
                    }
                }
                Ok(())
            }
        }
    }
}
impl std::error::Error for FeatureError {}

#[derive(Clone, Copy, Debug, Default)]
pub struct FeatureChecker;
impl FeatureChecker {
    pub fn new() -> Self {
        Self
    }
    pub fn check(&self, program: &mut Program) -> Result<(), Vec<FeatureError>> {
        if !program.has_partial_types() {
            return Err(vec![FeatureError {
                node_id: program.root_node(),
                span: program.ast().span,
                kind: FeatureErrorKind::PartialTypesRequired,
            }]);
        }
        let mut pass = types::feature_ops::Pass {
            program,
            types: program.types().clone(),
            output: FeatureTable {
                selections: program.field_resolutions().clone(),
                ..FeatureTable::default()
            },
            active: HashSet::new(),
            universal: HashSet::new(),
            errors: vec![],
        };
        pass.run();
        if !pass.errors.is_empty() {
            return Err(pass.errors);
        }
        let types::feature_ops::Pass { types, output, .. } = pass;
        program.install_features(types, output);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
