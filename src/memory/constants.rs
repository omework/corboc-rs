//! Target constants computed once from the same saved layouts used by placement.
use super::{LayoutTable, MemoryErrorKind};
use crate::{
    ast::{LayoutProperty, NodeId},
    body_typer::BodyKey,
    types::{ExpressionTypeTable, TypeId, TypeLayoutQuery},
    Program,
};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutConstant {
    pub query: TypeLayoutQuery,
    /// Both SIZE and ALIGN are usize, independently of the queried type.
    pub ty: TypeId,
    pub value: u64,
}

/// Template nodes have one value per concrete body context, never a global
/// guessed value. Getters only read data published by the successful layout pass.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LayoutConstantTable {
    global: HashMap<NodeId, LayoutConstant>,
    bodies: HashMap<BodyKey, HashMap<NodeId, LayoutConstant>>,
}
impl LayoutConstantTable {
    pub fn get(&self, node: NodeId) -> Option<&LayoutConstant> {
        self.global.get(&node)
    }
    pub fn in_body(&self, body: &BodyKey, node: NodeId) -> Option<&LayoutConstant> {
        self.bodies.get(body)?.get(&node)
    }
    pub fn iter(&self) -> impl Iterator<Item = (NodeId, &LayoutConstant)> {
        self.global.iter().map(|(&n, v)| (n, v))
    }
    pub(super) fn build(
        program: &Program,
        layouts: &LayoutTable,
    ) -> Result<Self, (NodeId, MemoryErrorKind)> {
        fn collect(
            program: &Program,
            layouts: &LayoutTable,
            expressions: &ExpressionTypeTable,
        ) -> Result<HashMap<NodeId, LayoutConstant>, (NodeId, MemoryErrorKind)> {
            let mut out = HashMap::new();
            for (node, query) in expressions.layout_queries() {
                if crate::types::inference::dependent(program.types(), query.target) {
                    continue;
                }
                let value = layouts
                    .constant(query)
                    .ok_or((node, MemoryErrorKind::MissingLayout(query.target)))?;
                let ty = expressions
                    .type_of(node)
                    .expect("successful typed layout expression");
                out.insert(node, LayoutConstant { query, ty, value });
            }
            Ok(out)
        }
        let global = collect(program, layouts, program.expression_types())?;
        let mut bodies = HashMap::new();
        for body in program.body_types().contexts() {
            bodies.insert(
                body.key.clone(),
                collect(program, layouts, &body.expressions)?,
            );
        }
        Ok(Self { global, bodies })
    }
}
impl LayoutTable {
    /// A compiler constant for any concrete type already present in this table.
    pub fn constant(&self, query: TypeLayoutQuery) -> Option<u64> {
        let layout = self.get(query.target)?.layout;
        Some(match query.property {
            LayoutProperty::Size => layout.size,
            LayoutProperty::Align => layout.align,
        })
    }
    pub fn size_of(&self, ty: TypeId) -> Option<u64> {
        self.constant(TypeLayoutQuery {
            target: ty,
            property: LayoutProperty::Size,
        })
    }
    pub fn align_of(&self, ty: TypeId) -> Option<u64> {
        self.constant(TypeLayoutQuery {
            target: ty,
            property: LayoutProperty::Align,
        })
    }
}
