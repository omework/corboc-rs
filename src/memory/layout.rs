use super::MemoryErrorKind;
use crate::{
    Program,
    ast::BuiltinTypeKind as B,
    ownership::{Component, ShapeTable},
    types::{Type, TypeId},
};
use std::collections::{BTreeMap, BTreeSet};

/// Compiler-owned ABI, independent of the Rust host and of a native C++ struct ABI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Abi {
    pub pointer_size: u64,
    pub pointer_align: u64,
}
impl Default for Abi {
    fn default() -> Self {
        Self {
            pointer_size: 8,
            pointer_align: 8,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub size: u64,
    pub align: u64,
}
impl Layout {
    pub fn new(size: u64, align: u64) -> Result<Self, MemoryErrorKind> {
        if align == 0 || !align.is_power_of_two() || size % align != 0 {
            return Err(MemoryErrorKind::InvalidLayout);
        }
        Ok(Self { size, align })
    }
    pub fn align_up(value: u64, align: u64) -> Result<u64, MemoryErrorKind> {
        if align == 0 || !align.is_power_of_two() {
            return Err(MemoryErrorKind::InvalidLayout);
        }
        value
            .checked_add(align - 1)
            .map(|v| v & !(align - 1))
            .ok_or(MemoryErrorKind::Overflow)
    }
    pub fn charge(self) -> u64 {
        self.size.max(1)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldLayout {
    pub ty: TypeId,
    pub link_offset: u64,
    pub inline_offset: Option<u64>,
    pub inline_layout: Option<Layout>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutKind {
    Unit,
    Scalar,
    StringDescriptor,
    Aggregate,
    Enum,
    Callable,
    Future,
    Partial,
    Sequence,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumLayout {
    pub tag_offset: u64,
    pub tag_layout: Layout,
    /// Declaration order, including variants without payloads.
    pub variants: BTreeMap<crate::symbol::SymbolId, u32>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeLayout {
    pub ty: TypeId,
    pub layout: Layout,
    pub kind: LayoutKind,
    pub enumeration: Option<EnumLayout>,
    pub fields: BTreeMap<Component, FieldLayout>,
    pub state_fields: BTreeMap<crate::ast::NodeId, FieldLayout>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SequenceCellLayout {
    pub element: TypeId,
    pub cell: Layout,
    pub field: Option<FieldLayout>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LayoutTable {
    pub abi: Abi,
    pub(crate) entries: BTreeMap<TypeId, TypeLayout>,
    sequence_cells: BTreeMap<TypeId, SequenceCellLayout>,
}
impl LayoutTable {
    pub fn sequence_cell(&self, element: TypeId) -> Option<&SequenceCellLayout> {
        self.sequence_cells.get(&element)
    }
    pub fn get(&self, ty: TypeId) -> Option<&TypeLayout> {
        self.entries.get(&ty)
    }
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (TypeId, &TypeLayout)> {
        self.entries.iter().map(|(t, l)| (*t, l))
    }
}
pub(super) struct Builder<'a> {
    pub program: &'a Program,
    pub shapes: &'a ShapeTable,
    pub table: LayoutTable,
    visiting: BTreeSet<TypeId>,
}
impl<'a> Builder<'a> {
    /// Finish finite cell layouts after value layouts, so explicit sequence
    /// descriptors can break recursive storage shapes without inline recursion.
    pub(super) fn finish_sequence_cells(&mut self) -> Result<(), MemoryErrorKind> {
        loop {
            let pending: Vec<_> = self
                .table
                .entries
                .keys()
                .filter_map(|ty| match self.program.types().get(*ty) {
                    Some(Type::Sequence(element))
                        if !self.table.sequence_cells.contains_key(element) =>
                    {
                        Some(*element)
                    }
                    _ => None,
                })
                .collect();
            if pending.is_empty() {
                break;
            }
            for element in pending {
                let layout = self.build(element)?.layout;
                let raw = matches!(
                    self.program.types().get(element),
                    Some(Type::Builtin(B::U8))
                );
                let cell = if raw {
                    layout
                } else {
                    super::regions::cell_layout(layout, self.table.abi)?
                };
                let field = if raw {
                    None
                } else {
                    Some(FieldLayout {
                        ty: element,
                        link_offset: 0,
                        inline_offset: Some(Layout::align_up(
                            self.table.abi.pointer_size,
                            layout.align,
                        )?),
                        inline_layout: Some(layout),
                    })
                };
                self.table.sequence_cells.insert(
                    element,
                    SequenceCellLayout {
                        element,
                        cell,
                        field,
                    },
                );
            }
        }
        Ok(())
    }

    pub fn new(
        program: &'a Program,
        shapes: &'a ShapeTable,
        abi: Abi,
    ) -> Result<Self, MemoryErrorKind> {
        Layout::new(abi.pointer_size, abi.pointer_align)?;
        if abi.pointer_size != 8 || abi.pointer_align != 8 {
            return Err(MemoryErrorKind::InvalidLayout);
        }
        Ok(Self {
            program,
            shapes,
            table: LayoutTable {
                abi,
                ..Default::default()
            },
            visiting: BTreeSet::new(),
        })
    }
    fn future_state(
        &self,
        ty: TypeId,
    ) -> Result<BTreeMap<crate::ast::NodeId, TypeId>, MemoryErrorKind> {
        let Some(Type::Future(future)) = self.program.types().get(ty) else {
            return Err(MemoryErrorKind::MissingLayout(ty));
        };
        let mut state: BTreeMap<_, _> = self
            .program
            .send_types()
            .future_fields(ty)
            .ok_or(MemoryErrorKind::MissingLayout(ty))?
            .iter()
            .copied()
            .filter(|(node, _)| *node != future.declaration)
            .collect();
        let key = crate::body_typer::BodyKey {
            declaration: future.declaration,
            arguments: future.arguments.clone(),
        };
        if let Some(body) = self.program.execution_flow().and_then(|f| f.bodies.get(&key)) {
            for block in &body.effects.graph.blocks {
                for loc in &block.instructions {
                    if let crate::ownership::FlowInstruction::Invoke { callee, .. } =
                        &loc.instruction
                    {
                        if let Some(code) = self
                            .program
                            .execution_flow()
                            .and_then(|f| f.code.get(callee))
                            .filter(|c| c.is_async)
                        {
                            state.insert(loc.node, code.return_type);
                        }
                    }
                }
            }
        }
        Ok(state)
    }
    pub fn build(&mut self, ty: TypeId) -> Result<TypeLayout, MemoryErrorKind> {
        if let Some(l) = self.table.get(ty) {
            return Ok(l.clone());
        }
        if !self.visiting.insert(ty) {
            return Err(MemoryErrorKind::RecursiveLayout(ty));
        }
        let result = self.build_uncached(ty);
        self.visiting.remove(&ty);
        if let Ok(layout) = &result {
            self.table.entries.insert(ty, layout.clone());
        }
        result
    }
    fn build_uncached(&mut self, ty: TypeId) -> Result<TypeLayout, MemoryErrorKind> {
        let description = self
            .program
            .types()
            .get(ty)
            .ok_or(MemoryErrorKind::MissingLayout(ty))?
            .clone();
        let (kind, head) = match description {
            Type::Sequence(_) => (
                LayoutKind::Sequence,
                Some(Layout {
                    size: self
                        .table
                        .abi
                        .pointer_size
                        .checked_mul(2)
                        .ok_or(MemoryErrorKind::Overflow)?,
                    align: self.table.abi.pointer_align,
                }),
            ),
            Type::Unit => (LayoutKind::Unit, Some(Layout { size: 0, align: 1 })),
            Type::Address(_) => (
                LayoutKind::Scalar,
                Some(Layout {
                    size: self.table.abi.pointer_size,
                    align: self.table.abi.pointer_align,
                }),
            ),
            Type::Builtin(b) => {
                let l = match b {
                    B::Bool | B::U8 | B::I8 => Layout { size: 1, align: 1 },
                    B::U16 | B::I16 => Layout { size: 2, align: 2 },
                    B::Char | B::U32 | B::I32 | B::F32 => Layout { size: 4, align: 4 },
                    B::U64 | B::I64 | B::F64 => Layout { size: 8, align: 8 },
                    B::Usize | B::Isize => Layout {
                        size: self.table.abi.pointer_size,
                        align: self.table.abi.pointer_align,
                    },
                    B::Str => Layout {
                        size: self
                            .table
                            .abi
                            .pointer_size
                            .checked_mul(2)
                            .ok_or(MemoryErrorKind::Overflow)?,
                        align: self.table.abi.pointer_align,
                    },
                };
                (
                    if b == B::Str {
                        LayoutKind::StringDescriptor
                    } else {
                        LayoutKind::Scalar
                    },
                    Some(l),
                )
            }
            Type::Parameter { .. } => return Err(MemoryErrorKind::MissingLayout(ty)),
            Type::Struct { .. } | Type::Tuple(_) => (LayoutKind::Aggregate, None),
            Type::Enum { .. } => (LayoutKind::Enum, None),
            Type::Partial { .. } => (LayoutKind::Partial, None),
            Type::Callable(_) => (LayoutKind::Callable, None),
            Type::Future(_) => (LayoutKind::Future, None),
        };
        let mut result = TypeLayout {
            ty,
            layout: head.unwrap_or(Layout { size: 0, align: 1 }),
            kind,
            enumeration: None,
            fields: BTreeMap::new(),
            state_fields: BTreeMap::new(),
        };
        if let Some(Type::Address(target)) = self.program.types().get(ty) {
            result.fields.insert(
                Component::Target,
                FieldLayout {
                    ty: *target,
                    link_offset: 0,
                    inline_offset: None,
                    inline_layout: None,
                },
            );
        }
        if let Type::Enum { symbol, .. } = self.program.types().get(ty).unwrap() {
            let namespace = self
                .program
                .symbols()
                .symbol(*symbol)
                .and_then(|s| s.member_scope)
                .ok_or(MemoryErrorKind::MissingLayout(ty))?;
            let variants = self
                .program
                .symbols()
                .scope(namespace)
                .unwrap()
                .symbols()
                .iter()
                .copied()
                .filter(|s| {
                    self.program.symbols().symbol(*s).unwrap().kind
                        == crate::symbol::SymbolKind::Variant
                })
                .enumerate()
                .map(|(index, symbol)| {
                    Ok((
                        symbol,
                        u32::try_from(index).map_err(|_| MemoryErrorKind::Overflow)?,
                    ))
                })
                .collect::<Result<_, MemoryErrorKind>>()?;
            result.enumeration = Some(EnumLayout {
                tag_offset: 0,
                tag_layout: Layout { size: 4, align: 4 },
                variants,
            });
        }
        if head.is_none() {
            let shape = self
                .shapes
                .get(ty)
                .ok_or(MemoryErrorKind::MissingLayout(ty))?
                .clone();
            let mut cursor = match kind {
                LayoutKind::Enum => 4,
                LayoutKind::Callable => self.table.abi.pointer_size,
                LayoutKind::Future => self
                    .table
                    .abi
                    .pointer_size
                    .checked_mul(2)
                    .ok_or(MemoryErrorKind::Overflow)?,
                _ => 0,
            };
            let mut alignment = if cursor == 4 {
                4
            } else if cursor > 0 {
                self.table.abi.pointer_align
            } else {
                1
            };
            let mut variant_cursors = BTreeMap::new();
            for (component, child) in shape.children {
                let mut offset = if let Component::Alternative(tag, _) = component {
                    *variant_cursors.entry(tag).or_insert(cursor)
                } else {
                    cursor
                };
                offset = Layout::align_up(offset, self.table.abi.pointer_align)?;
                let link_offset = offset;
                offset = offset
                    .checked_add(self.table.abi.pointer_size)
                    .ok_or(MemoryErrorKind::Overflow)?;
                alignment = alignment.max(self.table.abi.pointer_align);
                let inline = if kind == LayoutKind::Partial {
                    None
                } else {
                    Some(self.build(child.ty)?.layout)
                };
                let inline_offset = if let Some(layout) = inline {
                    alignment = alignment.max(layout.align);
                    offset = Layout::align_up(offset, layout.align)?;
                    let start = offset;
                    offset = offset
                        .checked_add(layout.charge())
                        .ok_or(MemoryErrorKind::Overflow)?;
                    Some(start)
                } else {
                    None
                };
                result.fields.insert(
                    component,
                    FieldLayout {
                        ty: child.ty,
                        link_offset,
                        inline_offset,
                        inline_layout: inline,
                    },
                );
                if let Component::Alternative(tag, _) = component {
                    variant_cursors.insert(tag, offset);
                } else {
                    cursor = offset;
                }
            }
            for end in variant_cursors.into_values() {
                cursor = cursor.max(end);
            }
            if kind == LayoutKind::Future {
                let state = self.future_state(ty)?;
                for (node, field_ty) in state {
                    if result.state_fields.contains_key(&node) {
                        continue;
                    }
                    cursor = Layout::align_up(cursor, self.table.abi.pointer_align)?;
                    let link_offset = cursor;
                    cursor = cursor
                        .checked_add(self.table.abi.pointer_size)
                        .ok_or(MemoryErrorKind::Overflow)?;
                    alignment = alignment.max(self.table.abi.pointer_align);
                    let layout = self.build(field_ty)?.layout;
                    alignment = alignment.max(layout.align);
                    cursor = Layout::align_up(cursor, layout.align)?;
                    let inline_offset = cursor;
                    cursor = cursor
                        .checked_add(layout.charge())
                        .ok_or(MemoryErrorKind::Overflow)?;
                    result.state_fields.insert(
                        node,
                        FieldLayout {
                            ty: field_ty,
                            link_offset,
                            inline_offset: Some(inline_offset),
                            inline_layout: Some(layout),
                        },
                    );
                }
            }

            result.layout = Layout {
                size: Layout::align_up(cursor, alignment)?,
                align: alignment,
            };
        }
        Ok(result)
    }
}
