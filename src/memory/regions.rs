//! Compile-time allocation policy and linked sequence backing reservations.
use super::*;
use crate::{
    Program,
    ast::{self, Identified, Scoped},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapacitySetting {
    pub bytes: u64,
    pub annotation: NodeId,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GlobalConfiguration {
    pub datastack_size: Option<CapacitySetting>,
    pub region_size: Option<CapacitySetting>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AllocationPolicies {
    pub globals: BTreeMap<ScopeId, GlobalConfiguration>,
    pub blocks: BTreeMap<ScopeId, CapacitySetting>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegionCapacity {
    Fixed(CapacitySetting),
    /// A caller supplies the compile-time policy to a reusable output template.
    Inherited {
        fallback: Option<CapacitySetting>,
    },
}
/// Sequence relationship only. Storage, bounds and lifetime are ordinary
/// Reservation and AddressResource records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackingRegion {
    pub reservation: ReservationId,
    pub site: SiteId,
    pub descriptors: Vec<AddressId>,
    pub descriptor: StoragePlace,
    pub element: TypeId,
    pub element_cell: Layout,
}

impl AllocationPolicies {
    pub(super) fn read(program: &Program) -> Result<Self, MemoryError> {
        let mut result = Self::default();
        let error = |node, kind| MemoryError {
            body: None,
            node,
            span: program.node(node).unwrap().span(),
            kind,
        };
        for node in program.node_ids() {
            if program.is_active(node) != Some(true) {
                continue;
            }
            let component = program.node(node).unwrap();
            if let Some(annotation) = component
                .as_any()
                .downcast_ref::<ast::DataStackAnnotation>()
            {
                let global = result
                    .globals
                    .entry(annotation.scope_id().unwrap())
                    .or_default();
                for property in &annotation.regions {
                    let setting = CapacitySetting {
                        bytes: size(&property.value)
                            .map_err(|kind| error(property.node_id().unwrap(), kind))?,
                        annotation: node,
                    };
                    let field = match property.property {
                        ast::DataStackProperty::Size => &mut global.datastack_size,
                        ast::DataStackProperty::RegionSize => &mut global.region_size,
                        _ => {
                            return Err(error(
                                property.node_id().unwrap(),
                                MemoryErrorKind::UnsupportedResource(node),
                            ));
                        }
                    };
                    if field.replace(setting).is_some() {
                        return Err(error(
                            node,
                            MemoryErrorKind::InvalidConfiguration(
                                "duplicate global memory property".into(),
                            ),
                        ));
                    }
                }
            } else if let Some(annotation) = component
                .as_any()
                .downcast_ref::<ast::StackRegionAnnotation>()
            {
                if annotation.count.is_some() {
                    return Err(error(node, MemoryErrorKind::UnsupportedResource(node)));
                }
                let setting = CapacitySetting {
                    bytes: size(&annotation.max_size).map_err(|kind| error(node, kind))?,
                    annotation: node,
                };
                if result
                    .blocks
                    .insert(annotation.scope_id().unwrap(), setting)
                    .is_some()
                {
                    return Err(error(
                        node,
                        MemoryErrorKind::InvalidConfiguration(
                            "duplicate block capacity policy".into(),
                        ),
                    ));
                }
            } else if component.as_any().is::<ast::AsyncPoolAnnotation>() {
                return Err(error(node, MemoryErrorKind::UnsupportedResource(node)));
            }
        }
        Ok(result)
    }
    pub fn global(&self, program: &Program, mut scope: ScopeId) -> Option<&GlobalConfiguration> {
        loop {
            if let Some(configuration) = self.globals.get(&scope) {
                return Some(configuration);
            }
            scope = program.symbols().scope(scope)?.parent?;
        }
    }
    pub fn block_at(&self, program: &Program, node: NodeId) -> Option<CapacitySetting> {
        let mut scope = program.scope_of(node)?;
        loop {
            if let Some(setting) = self.blocks.get(&scope) {
                return Some(*setting);
            }
            scope = program.symbols().scope(scope)?.parent?;
        }
    }
    pub fn at(&self, program: &Program, node: NodeId) -> Option<CapacitySetting> {
        self.block_at(program, node).or_else(|| {
            self.global(program, program.scope_of(node)?)
                .and_then(|g| g.region_size)
        })
    }
}
fn size(value: &ast::SizeLiteral) -> Result<u64, MemoryErrorKind> {
    let digits = value.digits.replace('_', "");
    let number = digits
        .parse::<u64>()
        .map_err(|_| MemoryErrorKind::Overflow)?;
    let multiplier = match value.suffix {
        ast::SizeSuffix::K => 1u64 << 10,
        ast::SizeSuffix::M => 1u64 << 20,
        ast::SizeSuffix::G => 1u64 << 30,
    };
    number
        .checked_mul(multiplier)
        .ok_or(MemoryErrorKind::Overflow)
}

pub(crate) fn sequence_cell_layout(
    element: TypeId,
    layouts: &LayoutTable,
    types: &crate::types::TypeTable,
) -> Result<Layout, MemoryErrorKind> {
    let layout = layouts
        .get(element)
        .ok_or(MemoryErrorKind::MissingLayout(element))?
        .layout;
    if matches!(
        types.get(element),
        Some(crate::types::Type::Builtin(crate::ast::BuiltinTypeKind::U8))
    ) {
        Ok(layout)
    } else {
        cell_layout(layout, layouts.abi)
    }
}
pub(super) fn cell_layout(layout: Layout, abi: Abi) -> Result<Layout, MemoryErrorKind> {
    let inline = Layout::align_up(abi.pointer_size, layout.align)?;
    let align = abi.pointer_align.max(layout.align);
    Ok(Layout {
        size: Layout::align_up(
            inline
                .checked_add(layout.charge())
                .ok_or(MemoryErrorKind::Overflow)?,
            align,
        )?,
        align,
    })
}

/// Numeric bounds contract for the runtime sequence descriptor. Construction
/// and element finalization happen outside these bookkeeping commits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SequenceBounds {
    address: VirtualAddress,
    initialized: u64,
    stride: u64,
    alignment: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SequenceBoundsError {
    InvalidLayout,
    RegionOverflow,
    InvalidCommit,
    Address(AddressError),
}
impl SequenceBounds {
    pub fn new(address: VirtualAddress, cell: Layout) -> Result<Self, SequenceBoundsError> {
        Layout::new(cell.size, cell.align).map_err(|_| SequenceBoundsError::InvalidLayout)?;
        let stride = Layout::align_up(cell.charge(), cell.align)
            .map_err(|_| SequenceBoundsError::InvalidLayout)?;
        Ok(Self {
            address,
            initialized: 0,
            stride,
            alignment: cell.align,
        })
    }
    pub fn address(&self) -> VirtualAddress {
        self.address
    }
    /// A same-type bounded selection; only the descriptor is produced here.
    /// Logical acquisition/restitution belongs to the ownership engine.
    pub fn range(
        &self,
        cursor: &CursorModel,
        start: u64,
        end: u64,
    ) -> Result<Self, SequenceBoundsError> {
        if start > end || end > self.initialized {
            return Err(SequenceBoundsError::Address(AddressError::OutOfBounds));
        }
        let offset = start
            .checked_mul(self.stride)
            .ok_or(SequenceBoundsError::Address(AddressError::Overflow))?;
        let size = (end - start)
            .checked_mul(self.stride)
            .ok_or(SequenceBoundsError::Address(AddressError::Overflow))?;
        let address = cursor
            .derive_address(self.address, offset, size, self.alignment)
            .map_err(SequenceBoundsError::Address)?;
        Ok(Self {
            address,
            initialized: end - start,
            stride: self.stride,
            alignment: self.alignment,
        })
    }
    pub fn capacity(&self) -> u64 {
        self.address.size() / self.stride
    }
    pub fn initialized(&self) -> u64 {
        self.initialized
    }
    /// Check before constructing the element or writing its cell.
    pub fn next_offset(&self, cursor: &CursorModel) -> Result<u64, SequenceBoundsError> {
        cursor
            .check_address(self.address, 0, 0, 1)
            .map_err(SequenceBoundsError::Address)?;
        if self.initialized == self.capacity() {
            return Err(SequenceBoundsError::RegionOverflow);
        }
        let offset = self.initialized * self.stride;
        cursor
            .check_address(self.address, offset, self.stride, self.alignment)
            .map_err(SequenceBoundsError::Address)?;
        Ok(offset)
    }
    /// Commit only after the element was successfully constructed.
    pub fn commit_initialization(
        &mut self,
        cursor: &CursorModel,
        offset: u64,
    ) -> Result<(), SequenceBoundsError> {
        if self.next_offset(cursor)? != offset {
            return Err(SequenceBoundsError::InvalidCommit);
        }
        cursor
            .require_committed_address(self.address, offset, self.stride, self.alignment)
            .map_err(SequenceBoundsError::Address)?;
        self.initialized += 1;
        Ok(())
    }
    /// Bookkeeping after moving out/finalizing the last initialized element.
    pub fn commit_removal(
        &mut self,
        cursor: &CursorModel,
        index: u64,
    ) -> Result<(), SequenceBoundsError> {
        cursor
            .check_address(self.address, 0, 0, 1)
            .map_err(SequenceBoundsError::Address)?;
        if self.initialized == 0 || index != self.initialized - 1 {
            return Err(SequenceBoundsError::InvalidCommit);
        }
        self.initialized -= 1;
        Ok(())
    }
}
