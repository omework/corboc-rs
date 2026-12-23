//! Complete finite ownership shapes from existing semantic data. Substitution is
//! a pure type-data operation; no earlier analysis/builder/resolver is invoked.
use super::*;
use crate::{
    Program,
    ast::NodeId,
    symbol::{SymbolId, SymbolKind},
    types::{Substitution, Type, TypeId, TypeTable},
};
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShapeTable {
    pub(super) shapes: BTreeMap<TypeId, ValueShape>,
    pub(super) sequences: BTreeMap<TypeId, TypeId>,
}
impl ShapeTable {
    pub fn sequence_element(&self, ty: TypeId) -> Option<TypeId> {
        self.sequences.get(&ty).copied()
    }
    pub fn get(&self, ty: TypeId) -> Option<&ValueShape> {
        self.shapes.get(&ty)
    }
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (TypeId, &ValueShape)> {
        self.shapes.iter().map(|(ty, shape)| (*ty, shape))
    }
}

pub struct ShapeBuilder<'a> {
    program: &'a Program,
    types: &'a mut TypeTable,
    table: ShapeTable,
    expanding: HashSet<TypeId>,
}
impl<'a> ShapeBuilder<'a> {
    pub fn new(program: &'a Program, types: &'a mut TypeTable) -> Self {
        Self {
            program,
            types,
            table: ShapeTable::default(),
            expanding: HashSet::new(),
        }
    }
    pub fn into_table(self) -> ShapeTable {
        self.table
    }
    pub(super) fn with_table(
        program: &'a Program,
        types: &'a mut TypeTable,
        table: ShapeTable,
    ) -> Self {
        Self {
            program,
            types,
            table,
            expanding: HashSet::new(),
        }
    }
    pub fn shape(&mut self, ty: TypeId) -> Result<ValueShape, ValidationError> {
        if let Some(shape) = self.table.get(ty) {
            return Ok(shape.clone());
        }
        // Recursive/indirect graphs have a finite boundary. On-demand projection
        // can expose a further finite layer without expanding an infinite graph.
        if !self.expanding.insert(ty) {
            return Ok(ValueShape::opaque(ty));
        }
        let result = self.expand(ty);
        self.expanding.remove(&ty);
        if let Ok(shape) = &result {
            self.table.shapes.insert(ty, shape.clone());
        }
        result
    }
    fn expand(&mut self, ty: TypeId) -> Result<ValueShape, ValidationError> {
        let description = self
            .types
            .get(ty)
            .cloned()
            .ok_or(ValidationError::InvalidType(ty))?;
        let mut shape = ValueShape::leaf(ty);
        match description {
            Type::Unit | Type::NativeAddress | Type::Builtin(_) => {}
            Type::Sequence(element) => {
                self.table.sequences.insert(ty, element);
                self.shape(element)?;
            }
            Type::Parameter { .. } => {
                return Err(ValidationError::ImplementationGap(
                    "a concrete ownership shape requires an instantiated semantic type".into(),
                ));
            }
            Type::Tuple(elements) => {
                for (i, element) in elements.into_iter().enumerate() {
                    shape
                        .children
                        .insert(Component::Index(i as u64), self.shape(element)?);
                }
            }
            Type::Struct { symbol, arguments } | Type::Enum { symbol, arguments } => {
                let declaration = self.program.symbols().symbol(symbol).ok_or_else(|| {
                    ValidationError::ImplementationGap("missing nominal declaration".into())
                })?;
                let namespace = declaration.member_scope.ok_or_else(|| {
                    ValidationError::ImplementationGap("missing nominal namespace".into())
                })?;
                let mut substitution = Substitution::default();
                for (&parameter, argument) in declaration.generic_parameters.iter().zip(arguments) {
                    substitution.insert(parameter, argument);
                }
                let members = self
                    .program
                    .symbols()
                    .scope(namespace)
                    .unwrap()
                    .symbols()
                    .to_vec();
                for member in members {
                    let data = self.program.symbols().symbol(member).unwrap();
                    match data.kind {
                        SymbolKind::Field => {
                            let field = self
                                .program
                                .generics()
                                .specialization(ty)
                                .and_then(|s| s.member_type(member))
                                .or_else(|| {
                                    self.program.field_resolutions().member_type(ty, member)
                                });
                            let field = if let Some(field) = field {
                                field
                            } else {
                                let source =
                                    self.program.type_of_symbol(member).ok_or_else(|| {
                                        ValidationError::ImplementationGap(
                                            "missing saved field type".into(),
                                        )
                                    })?;
                                substitution.apply(self.types, source).map_err(|e| {
                                    ValidationError::ImplementationGap(e.to_string())
                                })?
                            };
                            shape
                                .children
                                .insert(Component::Field(member), self.shape(field)?);
                        }
                        SymbolKind::Variant => {
                            let signature = self
                                .program
                                .generics()
                                .specialization(ty)
                                .and_then(|s| s.variant(member))
                                .or_else(|| self.program.signatures().variant(member))
                                .ok_or_else(|| {
                                    ValidationError::ImplementationGap(
                                        "missing saved variant signature".into(),
                                    )
                                })?;
                            for (i, source) in signature.payload.iter().copied().enumerate() {
                                let payload =
                                    substitution.apply(self.types, source).map_err(|e| {
                                        ValidationError::ImplementationGap(e.to_string())
                                    })?;
                                shape.children.insert(
                                    Component::Alternative(member, i as u64),
                                    self.shape(payload)?,
                                );
                            }
                        }
                        _ => {}
                    }
                }
            }
            Type::Partial { base, fields } => {
                let base_shape = self.shape(base)?;
                let paths: Vec<_> = fields
                    .iter()
                    .map(|p| {
                        p.fields
                            .iter()
                            .map(|s| Component::Field(*s))
                            .collect::<Vec<_>>()
                    })
                    .collect();
                shape.children = self.select_children(&base_shape, &paths)?;
            }
            Type::Future(future) => {
                for (i, ty) in
                    crate::types::asynchronous::capture_types(self.program, self.types, &future)
                        .map_err(ValidationError::ImplementationGap)?
                        .into_iter()
                        .enumerate()
                {
                    shape
                        .children
                        .insert(Component::Index(i as u64), self.shape(ty)?);
                }
            }
            Type::Callable(callable) => {
                if let Some(captures) = self.program.send_types().captures(ty) {
                    for &(symbol, capture) in captures {
                        shape
                            .children
                            .insert(Component::Field(symbol), self.shape(capture)?);
                    }
                    return Ok(shape);
                }
                let mut substitution = Substitution::default();
                for (symbol, argument) in callable.arguments {
                    substitution.insert(symbol, argument);
                }
                if let Some(signature) = self.program.signatures().function_at(callable.declaration)
                {
                    if let Some(receiver) = &signature.receiver {
                        if callable.parameters.len() == signature.parameters.len() {
                            let source = receiver.ty.type_id().ok_or_else(|| {
                                ValidationError::ImplementationGap(
                                    "missing completed receiver type".into(),
                                )
                            })?;
                            let receiver_type = substitution
                                .apply(self.types, source)
                                .map_err(|e| ValidationError::ImplementationGap(e.to_string()))?;
                            shape.children.insert(
                                Component::Field(receiver.symbol),
                                self.shape(receiver_type)?,
                            );
                        }
                    }
                }
                for symbol in closure_captures(self.program, callable.declaration) {
                    let source = self
                        .program
                        .body_types()
                        .for_node(callable.declaration)
                        .find_map(|body| {
                            (body.type_of(callable.declaration) == Some(ty))
                                .then(|| body.type_of_symbol(symbol))
                                .flatten()
                        })
                        .or_else(|| self.program.type_of_symbol(symbol))
                        .ok_or_else(|| {
                            ValidationError::ImplementationGap("missing saved capture type".into())
                        })?;
                    let capture = substitution
                        .apply(self.types, source)
                        .map_err(|e| ValidationError::ImplementationGap(e.to_string()))?;
                    shape
                        .children
                        .insert(Component::Field(symbol), self.shape(capture)?);
                }
            }
        }
        Ok(shape)
    }

    fn select_children(
        &mut self,
        base: &ValueShape,
        paths: &[Vec<Component>],
    ) -> Result<BTreeMap<Component, ValueShape>, ValidationError> {
        let mut selected = BTreeMap::new();
        for (&component, child) in &base.children {
            let tails: Vec<_> = paths
                .iter()
                .filter(|p| p.first() == Some(&component))
                .map(|p| p[1..].to_vec())
                .collect();
            if tails.is_empty() {
                continue;
            }
            if tails.iter().any(|tail| tail.is_empty()) {
                selected.insert(component, child.clone());
            } else {
                let mut node = child.clone();
                let fields = tails
                    .iter()
                    .map(|path| crate::types::PartialFieldPath {
                        fields: path
                            .iter()
                            .filter_map(|c| {
                                if let Component::Field(s) = c {
                                    Some(*s)
                                } else {
                                    None
                                }
                            })
                            .collect(),
                    })
                    .collect();
                node.ty = self
                    .types
                    .intern(Type::Partial {
                        base: child.ty,
                        fields,
                    })
                    .map_err(|e| ValidationError::ImplementationGap(e.to_string()))?;
                node.children = self.select_children(child, &tails)?;
                selected.insert(component, node);
            }
        }
        Ok(selected)
    }
}

/// Capture analysis reads existing source/symbol links once during lowering.
pub(super) fn closure_captures(program: &Program, declaration: NodeId) -> Vec<SymbolId> {
    for (ty, description) in program.types().iter() {
        if matches!(description, Type::Callable(c) if c.declaration == declaration) {
            if let Some(captures) = program.send_types().captures(ty) {
                return captures.iter().map(|(symbol, _)| *symbol).collect();
            }
        }
    }
    crate::send_checker::closure_captures(program, declaration)
}
