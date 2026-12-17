//! Resolves known partial selections, retaining dependent generic paths as data.
//! No earlier compiler pass is invoked; all lookups use existing type namespaces.
use crate::{
    ast::{self, Identified, NodeId},
    program::Program,
    symbol::SymbolId,
    types::{
        FieldResolutionTable, GenericTable, ParameterSignature, PartialTypeResolution,
        PartialTypeSignature, SignatureTable, SignatureType, Type, TypeId, TypeTable,
    },
};
use std::collections::HashMap;

pub use crate::types::selection::{PartialFieldError, PartialFieldErrorKind};
#[derive(Clone, Copy, Debug, Default)]
pub struct PartialFieldResolver;
impl PartialFieldResolver {
    pub fn new() -> Self {
        Self
    }
    pub fn resolve(&self, program: &mut Program) -> Result<(), Vec<PartialFieldError>> {
        if !program.has_generic_types() {
            return Err(vec![PartialFieldError {
                node_id: program.root_node(),
                span: program.ast().span,
                kind: PartialFieldErrorKind::GenericTypesRequired,
            }]);
        }
        let mut pass = Pass {
            program,
            types: program.types().clone(),
            nodes: program.node_types().clone(),
            symbols: program.symbol_types().clone(),
            signatures: program.signatures().clone(),
            generics: program.generics().clone(),
            output: FieldResolutionTable::default(),
            errors: vec![],
        };
        pass.run();
        if !pass.errors.is_empty() {
            return Err(pass.errors);
        }
        let Pass {
            types,
            nodes,
            symbols,
            signatures,
            generics,
            output,
            ..
        } = pass;
        program.install_partial_types(types, nodes, symbols, signatures, generics, output);
        Ok(())
    }
}

struct Pass<'a> {
    program: &'a Program,
    types: TypeTable,
    nodes: HashMap<NodeId, TypeId>,
    symbols: HashMap<SymbolId, TypeId>,
    signatures: SignatureTable,
    generics: GenericTable,
    output: FieldResolutionTable,
    errors: Vec<PartialFieldError>,
}
impl Pass<'_> {
    fn partial_parameter(&self, parameter: &ParameterSignature) -> Option<PartialTypeSignature> {
        match &parameter.ty {
            SignatureType::Partial(partial) => Some(partial.clone()),
            SignatureType::Resolved(ty) => {
                let Type::Partial { base, .. } = self.types.get(*ty)? else {
                    return None;
                };
                let node = self.program.node(parameter.declaration)?.as_any();
                if let Some(parameter) = node.downcast_ref::<ast::PartialParameter>() {
                    Some(PartialTypeSignature {
                        node_id: id(&parameter.ty),
                        base: *base,
                        fields: id(&parameter.ty.fields),
                    })
                } else {
                    node.downcast_ref::<ast::PartialSelfParameter>()
                        .map(|p| PartialTypeSignature {
                            node_id: id(p),
                            base: *base,
                            fields: id(&p.fields),
                        })
                }
            }
        }
    }
    fn run(&mut self) {
        let originals: Vec<_> = self.program.signatures().partial_types().cloned().collect();
        let mut inputs: HashMap<_, _> = originals
            .iter()
            .map(|partial| ((partial.node_id, partial.base), partial.clone()))
            .collect();
        for specialization in self.program.generics().specializations() {
            for method in specialization.methods.values() {
                for parameter in method.receiver.iter().chain(method.parameters.iter()) {
                    if let Some(partial) = self.partial_parameter(parameter) {
                        inputs.insert((partial.node_id, partial.base), partial);
                    }
                }
            }
        }
        let mut inputs: Vec<_> = inputs.into_iter().collect();
        inputs.sort_by_key(|(key, _)| *key);
        for (_, partial) in inputs {
            self.resolve_partial(partial);
        }
        if !self.errors.is_empty() {
            return;
        }
        for partial in originals {
            if let Some(resolved) = self
                .output
                .partial_type(partial.node_id, partial.base)
                .cloned()
            {
                self.bind_original(&resolved);
            }
        }
        let resolved: Vec<_> = self
            .output
            .resolved
            .values()
            .map(|r| (r.partial.node_id, r.partial.base, r.ty))
            .collect();
        for (node, base, ty) in resolved {
            self.signatures.resolve_partial(node, base, ty);
            self.generics.resolve_partial(node, base, ty);
        }
    }
    fn resolve_partial(&mut self, partial: PartialTypeSignature) {
        if let Err(errors) = crate::types::selection::resolve_selection(
            self.program,
            &mut self.types,
            &mut self.output,
            partial,
        ) {
            self.errors.extend(errors);
        }
    }
    fn bind_original(&mut self, resolved: &PartialTypeResolution) {
        let partial = &resolved.partial;
        self.nodes.insert(partial.node_id, resolved.ty);
        self.nodes.insert(partial.fields, resolved.ty);
        let origin = self.program.node(partial.node_id).unwrap().as_any();
        let declaration = if origin.is::<ast::PartialType>() {
            let parent = self.program.parent(partial.node_id).unwrap();
            if self
                .program
                .node(parent)
                .unwrap()
                .as_any()
                .is::<ast::TypeLayoutExpression>()
            {
                partial.node_id
            } else {
                parent
            }
        } else {
            partial.node_id
        };
        self.nodes.insert(declaration, resolved.ty);
        if let Some(parameter) = self
            .program
            .node(declaration)
            .unwrap()
            .as_any()
            .downcast_ref::<ast::PartialParameter>()
        {
            self.nodes.insert(id(&parameter.name), resolved.ty);
        }
        if let Some(symbols) = self.program.declared_symbols(declaration) {
            for &symbol in symbols {
                self.symbols.insert(symbol, resolved.ty);
            }
        }
        for path in &resolved.paths {
            self.nodes.insert(path.node_id, path.ty);
            for field in &path.fields {
                self.nodes.insert(field.node_id, field.ty);
            }
        }
    }
}
fn id<T: Identified + ?Sized>(node: &T) -> NodeId {
    node.node_id().expect("Program indexes the AST")
}

#[cfg(test)]
mod tests;
