//! Executable synchronous value IR, built from saved control-flow and resources.
//! Proof witnesses establish placement/release; they are never an instruction stream.
use crate::{
    ast::{self, NodeId, Span},
    body_typer::BodyKey,
    constant_eval::ConstantInfo,
    memory::{Layout, SiteId},
    ownership::{BlockId, SlotId},
    program::Target,
};
use std::sync::Arc;
mod access;
pub use access::{AccessContract, Acquisition};
mod cpp;
mod lower;
#[cfg(test)]
mod tests;
pub use lower::Backend;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackendErrorKind {
    ConstantsRequired,
    EntryRequired,
    InvalidEntry,
    Unsupported(String),
    InconsistentEvidence(String),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendError {
    pub node: NodeId,
    pub span: Span,
    pub body: Option<BodyKey>,
    pub kind: BackendErrorKind,
}
impl std::fmt::Display for BackendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}:{}: backend: {:?}",
            self.span.line, self.span.column, self.kind
        )
    }
}
impl std::error::Error for BackendError {}

/// Executable value category. Aggregates use component cells, never scalar bit copies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueKind {
    Unit,
    Integer {
        signed: bool,
        bits: u32,
    },
    F32,
    F64,
    Bool,
    Char,
    /// A statically resolved direct callee, never a native function pointer value.
    DirectCallable,
    Aggregate,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    Unit,
    Resource(usize),
    EvidenceOnly,
    Result { offset: u64 },
    Inline { container: SiteId, offset: u64 },
    Attached { requirement: usize, offset: u64 },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Allocation {
    pub site: SiteId,
    pub layout: Layout,
    pub forbidden_tail: u64,
    pub storage: Storage,
}
/// A saved bounded component path; no names or type resolution at emission.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComponentLayout {
    pub ty: crate::types::TypeId,
    pub link_offset: u64,
    pub inline_offset: Option<u64>,
    pub layout: Layout,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub slot: SlotId,
    pub fields: Vec<ComponentLayout>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Discriminant {
    pub offset: u64,
    pub value: u32,
}
/// A saved incoming component's finalization disposition, separate from bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Disposition {
    Definitive(bool),
    Input(usize),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnershipInput {
    pub parameter: usize,
    pub path: Vec<crate::ownership::Component>,
}
impl Place {
    pub fn whole(slot: SlotId) -> Self {
        Self {
            slot,
            fields: vec![],
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocationBase {
    Resource(usize),
    Input(SlotId),
    Result,
    Attached(usize),
    Component(Box<Location>, ComponentLayout),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub base: LocationBase,
    pub offset: u64,
    pub layout: Layout,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resource {
    pub id: usize,
    pub layout: Layout,
    pub tail: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rvalue {
    Bits(u64),
    Unary {
        operator: ast::UnaryOperatorKind,
        input: ValueKind,
    },
    Binary {
        operator: ast::BinaryOperatorKind,
        left: ValueKind,
        right: ValueKind,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Instruction {
    ByteRange {
        source: Place,
        interval: Option<crate::ownership::ByteRange>,
        endpoints: Option<[(Place, ValueKind); 2]>,
        output: SlotId,
        site: SiteId,
    },
    InitializeBytes {
        target: Place,
        backing: Location,
    },
    Reserve(usize),
    Release(usize),
    /// Read before source finalization or a later operand's side effects.
    Snapshot {
        register: NodeId,
        index: usize,
        source: Place,
        kind: ValueKind,
        logical: bool,
    },
    Value {
        target: SlotId,
        site: SiteId,
        kind: ValueKind,
        value: Rvalue,
        register: NodeId,
    },
    Constant {
        target: SlotId,
        bits: u64,
    },
    Alias {
        target: Place,
        source: Place,
    },
    Vacant(SlotId),
    Cleanup {
        callee: usize,
        source: Place,
        attachments: Vec<(usize, Location)>,
        guards: Vec<(Place, Discriminant)>,
        disposition: Disposition,
        ownership: Vec<Disposition>,
    },
    BindStorage {
        target: SlotId,
        site: SiteId,
    },
    Initialize {
        target: Place,
        fields: Vec<ComponentLayout>,
    },
    Compose {
        target: SlotId,
        site: SiteId,
        fields: Vec<(ComponentLayout, Place)>,
        discriminant: Option<Discriminant>,
    },

    Copy {
        target: SlotId,
        source: Place,
        site: SiteId,
        kind: ValueKind,
    },
    Write {
        target: Place,
        source: Place,
        site: Option<SiteId>,
        materialize: Option<SiteId>,
        kind: ValueKind,
    },
    Call {
        callee: usize,
        arguments: Vec<Place>,
        output: SlotId,
        result_site: Option<SiteId>,
        attachments: Vec<(usize, Location)>,
        ownership: Vec<Disposition>,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Terminator {
    Jump(BlockId),
    Branch {
        source: Place,
        yes: BlockId,
        no: BlockId,
    },
    Variant {
        source: Place,
        discriminant: Discriminant,
        yes: BlockId,
        no: BlockId,
    },
    Equal {
        source: Place,
        kind: ValueKind,
        bits: u64,
        yes: BlockId,
        no: BlockId,
    },
    Return(Option<SlotId>),
    Unreachable,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocatedInstruction {
    pub node: NodeId,
    pub span: Span,
    pub instruction: Instruction,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub instructions: Vec<LocatedInstruction>,
    pub terminator: Terminator,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Function {
    pub access: AccessContract,
    pub key: BodyKey,
    pub entry: BlockId,
    pub parameters: Vec<SlotId>,
    pub ownership_inputs: Vec<OwnershipInput>,
    pub slots: usize,
    pub allocations: Vec<Allocation>,
    pub resources: Vec<Resource>,
    pub prologue: Vec<usize>,
    pub resource_slots: usize,
    pub requirements: Vec<usize>,
    pub blocks: Vec<Block>,
    pub return_kind: ValueKind,
    pub return_layout: Layout,
}
#[derive(Clone, Debug)]
pub struct BackendInfo {
    pub(crate) constants: Arc<ConstantInfo>,
    pub target: Target,
    pub runtime: crate::runtime::RuntimeConfig,
    pub entry: usize,
    pub functions: Vec<Function>,
}
impl BackendInfo {
    /// Self-contained emission from saved IR, without requesting AST/type/memory work.
    pub fn emit_cpp(&self) -> String {
        cpp::emit(self)
    }
}
