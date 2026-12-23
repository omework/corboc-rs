//! Shared finite field-selection operation over already-built compilation data.
//! This runs no compiler stage and performs no parsing or lexical resolution.
use crate::{
    ast::{self, Identified, NodeId, Span},
    program::Program,
    symbol::{SymbolId, SymbolKind},
    types::{
        DeferredFieldPath, DeferredPartialType, FieldResolutionTable, PartialFieldPath,
        PartialTypeResolution, PartialTypeSignature, ResolvedField, ResolvedFieldPath,
        Substitution, SubstitutionError, Type, TypeId, TypeTable, TypeTableError,
    },
};
use std::{collections::HashMap, fmt};
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartialFieldErrorKind {
    GenericTypesRequired,
    InvalidSelectionMetadata,
    UnknownType(TypeId),
    NotStruct {
        type_name: String,
    },
    UnknownField {
        owner: SymbolId,
        name: String,
    },
    NotField(SymbolId),
    PrivateField {
        symbol: SymbolId,
        declaration: NodeId,
    },
    MissingFieldType(SymbolId),
    InvalidGenericArguments {
        symbol: SymbolId,
        expected: usize,
        actual: usize,
    },
    Substitution(SubstitutionError),
    InvalidType(TypeTableError),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartialFieldError {
    pub node_id: NodeId,
    pub span: Span,
    pub kind: PartialFieldErrorKind,
}
impl fmt::Display for PartialFieldError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}:{}: ", self.span.line, self.span.column)?;
        match &self.kind {
            PartialFieldErrorKind::GenericTypesRequired => write!(
                out,
                "partial field resolution requires completed generic resolution"
            ),
            PartialFieldErrorKind::InvalidSelectionMetadata => write!(
                out,
                "partial selection does not identify existing field-path data"
            ),
            PartialFieldErrorKind::UnknownType(ty) => {
                write!(out, "unknown semantic type {}", ty.index())
            }
            PartialFieldErrorKind::NotStruct { type_name } => {
                write!(out, "{type_name} has no struct fields")
            }
            PartialFieldErrorKind::UnknownField { owner, name } => {
                write!(out, "unknown field {name:?} on type {}", owner.index())
            }
            PartialFieldErrorKind::NotField(symbol) => {
                write!(out, "symbol {} is not a field", symbol.index())
            }
            PartialFieldErrorKind::PrivateField { symbol, .. } => write!(
                out,
                "field {} is private to its defining module",
                symbol.index()
            ),
            PartialFieldErrorKind::MissingFieldType(symbol) => {
                write!(out, "missing saved type for field {}", symbol.index())
            }
            PartialFieldErrorKind::InvalidGenericArguments {
                symbol,
                expected,
                actual,
            } => write!(
                out,
                "type {} expects {expected} arguments, got {actual}",
                symbol.index()
            ),
            PartialFieldErrorKind::Substitution(error) => error.fmt(out),
            PartialFieldErrorKind::InvalidType(error) => error.fmt(out),
        }
    }
}
impl std::error::Error for PartialFieldError {}

/// Shared declaration/visibility operation for partial types and return sources.
/// The caller supplies already-typed owner data; this invokes no compiler pass.
pub(crate) fn field_declaration(
    program: &Program,
    symbol: SymbolId,
    name: &ast::Identifier,
) -> Result<SymbolId, PartialFieldErrorKind> {
    let scope = program
        .symbols()
        .symbol(symbol)
        .and_then(|s| s.member_scope)
        .ok_or(PartialFieldErrorKind::InvalidSelectionMetadata)?;
    let field = program
        .symbols()
        .lookup_local(scope, &name.text)
        .ok_or_else(|| PartialFieldErrorKind::UnknownField {
            owner: symbol,
            name: name.text.clone(),
        })?;
    let declaration = program.symbols().symbol(field).unwrap();
    if declaration.kind != SymbolKind::Field {
        return Err(PartialFieldErrorKind::NotField(field));
    }
    if declaration.visibility != ast::Visibility::Public
        && Some(declaration.module) != program.module_of(id(name))
    {
        return Err(PartialFieldErrorKind::PrivateField {
            symbol: field,
            declaration: declaration.declaration,
        });
    }
    Ok(field)
}

/// Instantiates a saved field type in the selected nominal owner's environment.
pub(crate) fn specialize_field(
    program: &Program,
    types: &mut TypeTable,
    symbol: SymbolId,
    arguments: &[TypeId],
    source: TypeId,
) -> Result<TypeId, PartialFieldErrorKind> {
    let parameters = &program.symbols().symbol(symbol).unwrap().generic_parameters;
    if parameters.len() != arguments.len() {
        return Err(PartialFieldErrorKind::InvalidGenericArguments {
            symbol,
            expected: parameters.len(),
            actual: arguments.len(),
        });
    }
    let mut substitution = Substitution::default();
    for (&parameter, &argument) in parameters.iter().zip(arguments) {
        substitution.insert(parameter, argument);
    }
    substitution
        .apply_inner(types, source, &mut HashMap::new())
        .map_err(PartialFieldErrorKind::Substitution)
}

/// Reuses a cached context or instantiates a new finite selection from saved data.
/// The caller owns draft tables and is responsible for transactional publication.
pub(crate) fn resolve_selection(
    program: &Program,
    types: &mut TypeTable,
    output: &mut FieldResolutionTable,
    partial: PartialTypeSignature,
) -> Result<Option<TypeId>, Vec<PartialFieldError>> {
    if let Some(resolved) = output.partial_type(partial.node_id, partial.base) {
        return Ok(Some(resolved.ty));
    }
    if output
        .deferred_partial(partial.node_id, partial.base)
        .is_some()
    {
        return Ok(None);
    }
    let key = (partial.node_id, partial.base);
    let mut operation = Selection {
        program,
        types,
        output,
        errors: vec![],
    };
    operation.resolve_partial(partial);
    if !operation.errors.is_empty() {
        return Err(operation.errors);
    }
    Ok(operation.output.resolved.get(&key).map(|p| p.ty))
}
struct Selection<'a> {
    program: &'a Program,
    types: &'a mut TypeTable,
    output: &'a mut FieldResolutionTable,
    errors: Vec<PartialFieldError>,
}
impl Selection<'_> {
    fn error(&mut self, node: NodeId, kind: PartialFieldErrorKind) {
        self.errors.push(PartialFieldError {
            node_id: node,
            span: self.program.node(node).unwrap().span(),
            kind,
        });
    }
    fn member_type(
        &mut self,
        owner: TypeId,
        symbol: SymbolId,
        arguments: &[TypeId],
        field: SymbolId,
        node: NodeId,
    ) -> Option<TypeId> {
        if let Some(&ty) = self.output.member_types.get(&(owner, field)) {
            return Some(ty);
        }
        let ty = if let Some(ty) = self
            .program
            .generics()
            .specialization(owner)
            .and_then(|s| s.member_type(field))
        {
            ty
        } else {
            let Some(source) = self.program.type_of_symbol(field) else {
                self.error(node, PartialFieldErrorKind::MissingFieldType(field));
                return None;
            };
            match specialize_field(self.program, self.types, symbol, arguments, source) {
                Ok(ty) => ty,
                Err(error) => {
                    self.error(node, error);
                    return None;
                }
            }
        };
        self.output.member_types.insert((owner, field), ty);
        Some(ty)
    }
    fn resolve_partial(&mut self, partial: PartialTypeSignature) {
        let Some(fields) = self
            .program
            .node(partial.fields)
            .and_then(|n| n.as_any().downcast_ref::<ast::PartialFields>())
        else {
            self.error(
                partial.node_id,
                PartialFieldErrorKind::InvalidSelectionMetadata,
            );
            return;
        };
        let mut paths = Vec::new();
        let mut unresolved = Vec::new();
        let before = self.errors.len();
        for path in &fields.paths {
            let mut owner = partial.base;
            let mut steps = Vec::new();
            let mut deferred = false;
            for name in &path.segments {
                let node = id(name);
                let (symbol, arguments) = match self.types.get(owner).cloned() {
                    Some(Type::Parameter { .. }) => {
                        unresolved.push(DeferredFieldPath {
                            node_id: id(path),
                            at: node,
                            ty: owner,
                            prefix: steps.clone(),
                        });
                        deferred = true;
                        break;
                    }
                    Some(Type::Struct { symbol, arguments }) => (symbol, arguments),
                    Some(value) => {
                        let type_name = match value {
                            Type::Builtin(kind) => format!("{kind:?}"),
                            Type::Unit => "unit".into(),
                            Type::Callable(_) => "callable".into(),
                            Type::Tuple(_) => "tuple".into(),
                            Type::Sequence(_) => "sequence".into(),
                            Type::Enum { symbol, .. } => format!(
                                "enum {}",
                                self.program.symbols().symbol(symbol).unwrap().name
                            ),
                            Type::Partial { .. } => "partial type".into(),
                            _ => unreachable!(),
                        };
                        self.error(node, PartialFieldErrorKind::NotStruct { type_name });
                        break;
                    }
                    None => {
                        self.error(node, PartialFieldErrorKind::UnknownType(owner));
                        break;
                    }
                };
                let field = match field_declaration(self.program, symbol, name) {
                    Ok(field) => field,
                    Err(error) => {
                        self.error(node, error);
                        break;
                    }
                };
                let Some(ty) = self.member_type(owner, symbol, &arguments, field, node) else {
                    break;
                };
                let step = ResolvedField {
                    node_id: node,
                    symbol: field,
                    owner,
                    ty,
                };
                self.output
                    .fields
                    .insert((node, partial.base), step.clone());
                steps.push(step);
                owner = ty;
            }
            if !deferred && steps.len() == path.segments.len() {
                paths.push(ResolvedFieldPath {
                    node_id: id(path),
                    fields: steps,
                    ty: owner,
                });
            }
        }
        if self.errors.len() != before {
            return;
        }
        if !unresolved.is_empty() {
            self.output.deferred.insert(
                (partial.node_id, partial.base),
                DeferredPartialType {
                    partial,
                    paths,
                    unresolved,
                },
            );
            return;
        }
        let selected = paths
            .iter()
            .map(|path| PartialFieldPath {
                fields: path.fields.iter().map(|field| field.symbol).collect(),
            })
            .collect();
        match self.types.intern(Type::Partial {
            base: partial.base,
            fields: selected,
        }) {
            Ok(ty) => {
                self.output.resolved.insert(
                    (partial.node_id, partial.base),
                    PartialTypeResolution { partial, ty, paths },
                );
            }
            Err(error) => self.error(partial.node_id, PartialFieldErrorKind::InvalidType(error)),
        }
    }
}
fn id<T: Identified + ?Sized>(node: &T) -> NodeId {
    node.node_id().expect("Program indexes the AST")
}
