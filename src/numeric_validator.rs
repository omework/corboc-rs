//! Validates stored literal spellings against already selected semantic types.
use crate::{
    ast::{self, NodeId, Span},
    program::{Architecture, Program},
    types::{Type, TypeId},
};
use std::{collections::HashMap, fmt};
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NumericErrorKind {
    ValueTypesRequired,
    IntegerOverflow { ty: TypeId },
    FloatOverflow { ty: TypeId },
    InvalidSpelling,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumericError {
    pub node_id: NodeId,
    pub span: Span,
    pub kind: NumericErrorKind,
}
impl fmt::Display for NumericError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}: numeric validation: {:?}",
            self.span.line, self.span.column, self.kind
        )
    }
}
impl std::error::Error for NumericError {}
/// Parsed once at the selected target width. Floating values retain IEEE bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumericLiteralValue {
    Integer(u64),
    F32(u32),
    F64(u64),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumericValue {
    pub node_id: NodeId,
    pub ty: TypeId,
    pub negative: bool,
    pub literal: NumericLiteralValue,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NumericTable {
    pub(crate) values: HashMap<NodeId, NumericValue>,
    pub(crate) pending: HashMap<NodeId, PendingNumeric>,
    pub(crate) complete: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingNumeric {
    Type,
    Target,
}
impl NumericTable {
    pub fn get(&self, node: NodeId) -> Option<&NumericValue> {
        self.values.get(&node)
    }
    pub fn pending(&self, node: NodeId) -> Option<&PendingNumeric> {
        self.pending.get(&node)
    }
    pub fn values(&self) -> impl ExactSizeIterator<Item = &NumericValue> {
        self.values.values()
    }
    pub fn deferred(&self) -> impl ExactSizeIterator<Item = (&NodeId, &PendingNumeric)> {
        self.pending.iter()
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct NumericValidator;
impl NumericValidator {
    pub fn new() -> Self {
        Self
    }
    pub fn validate(&self, program: &mut Program) -> Result<(), Vec<NumericError>> {
        let error = |n, kind| NumericError {
            node_id: n,
            span: program.node(n).unwrap().span(),
            kind,
        };
        if !program.has_value_types() {
            return Err(vec![error(
                program.root_node(),
                NumericErrorKind::ValueTypesRequired,
            )]);
        }
        let output = analyze(program, program.types(), program.node_types(), None)?;
        program.install_numeric_values(output);
        Ok(())
    }
}
pub(crate) fn analyze(
    program: &Program,
    types: &crate::types::TypeTable,
    nodes: &HashMap<NodeId, TypeId>,
    root: Option<NodeId>,
) -> Result<NumericTable, Vec<NumericError>> {
    let error = |n, kind| NumericError {
        node_id: n,
        span: program.node(n).unwrap().span(),
        kind,
    };
    let mut output = NumericTable::default();
    let mut errors = vec![];
    for n in program.node_ids() {
        if program.is_active(n) != Some(true) || root.is_some_and(|root| !within(program, n, root))
        {
            continue;
        }
        let any = program.node(n).unwrap().as_any();
        let integer = any.downcast_ref::<ast::IntegerLiteral>();
        let float = any.downcast_ref::<ast::FloatLiteral>();
        if integer.is_none() && float.is_none() {
            continue;
        }
        // Configuration counts and size metadata are not expression literals.
        let expression = program.expression_types().type_of(n).is_some()
            || program.expression_types().pending(n).is_some()
            || nodes.contains_key(&n);
        if !expression {
            continue;
        }
        let Some(&ty) = nodes.get(&n) else {
            output.pending.insert(n, PendingNumeric::Type);
            continue;
        };
        let Some(Type::Builtin(kind)) = types.get(ty) else {
            output.pending.insert(n, PendingNumeric::Type);
            continue;
        };
        let negative = program.parent(n).is_some_and(|p| {
            let a = program.node(p).unwrap().as_any();
            a.downcast_ref::<ast::UnaryExpression>()
                .is_some_and(|u| u.operator.kind == ast::UnaryOperatorKind::Negate)
                || a.is::<ast::NegativePattern>()
        });
        use ast::BuiltinTypeKind as B;
        let literal;
        if let Some(value) = integer {
            let (signed, bits) = match kind {
                B::U8 => (false, 8),
                B::U16 => (false, 16),
                B::U32 => (false, 32),
                B::U64 => (false, 64),
                B::I8 => (true, 8),
                B::I16 => (true, 16),
                B::I32 => (true, 32),
                B::I64 => (true, 64),
                B::Usize | B::Isize => {
                    let Some(target) = program.target() else {
                        output.pending.insert(n, PendingNumeric::Target);
                        continue;
                    };
                    (
                        *kind == B::Isize,
                        match target.arch {
                            Architecture::X86_64 | Architecture::Aarch64 => 64,
                        },
                    )
                }
                _ => {
                    continue;
                }
            };
            let limit = if signed {
                (1u128 << (bits - 1)) - u128::from(!negative)
            } else {
                (1u128 << bits) - 1
            };
            match value.digits.parse::<u128>() {
                Ok(value) if value <= limit && (signed || !negative) => {
                    literal = NumericLiteralValue::Integer(value as u64);
                }
                _ => {
                    errors.push(error(n, NumericErrorKind::IntegerOverflow { ty }));
                    continue;
                }
            }
        } else if let Some(value) = float {
            let parsed = match kind {
                B::F32 => value
                    .spelling
                    .parse::<f32>()
                    .map(|v| (v.is_finite(), NumericLiteralValue::F32(v.to_bits()))),
                B::F64 => value
                    .spelling
                    .parse::<f64>()
                    .map(|v| (v.is_finite(), NumericLiteralValue::F64(v.to_bits()))),
                _ => continue,
            };
            match parsed {
                Ok((true, value)) => literal = value,
                Ok((false, _)) => {
                    errors.push(error(n, NumericErrorKind::FloatOverflow { ty }));
                    continue;
                }
                Err(_) => {
                    errors.push(error(n, NumericErrorKind::InvalidSpelling));
                    continue;
                }
            }
        } else {
            continue;
        }
        output.values.insert(
            n,
            NumericValue {
                node_id: n,
                ty,
                negative,
                literal,
            },
        );
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    output.complete = true;
    Ok(output)
}
fn within(program: &Program, mut node: NodeId, root: NodeId) -> bool {
    loop {
        if node == root {
            return true;
        }
        let Some(parent) = program.parent(node) else {
            return false;
        };
        node = parent;
    }
}
#[cfg(test)]
mod tests;
