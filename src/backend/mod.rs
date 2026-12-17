//! Executable synchronous scalar IR, built from saved control-flow and resources.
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

/// Language scalar encoding; payload widths come from the compiler layout table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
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
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    Stack,
    Result { offset: u64 },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Allocation {
    pub site: SiteId,
    pub layout: Layout,
    pub forbidden_tail: u64,
    pub storage: Storage,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rvalue {
    Bits(u64),
    Unary {
        operator: ast::UnaryOperatorKind,
        input: Scalar,
    },
    Binary {
        operator: ast::BinaryOperatorKind,
        left: Scalar,
        right: Scalar,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Instruction {
    Reserve(SiteId),
    Release(SiteId),
    /// Read before source finalization or a later operand's side effects.
    Snapshot {
        register: NodeId,
        index: usize,
        source: SlotId,
        kind: Scalar,
        logical: bool,
    },
    Value {
        target: SlotId,
        site: SiteId,
        kind: Scalar,
        value: Rvalue,
        register: NodeId,
    },
    Constant {
        target: SlotId,
        bits: u64,
    },
    Alias {
        target: SlotId,
        source: SlotId,
    },
    Vacant(SlotId),
    Copy {
        target: SlotId,
        source: SlotId,
        site: SiteId,
        kind: Scalar,
    },
    Write {
        target: SlotId,
        source: SlotId,
        site: Option<SiteId>,
        materialize: Option<SiteId>,
        kind: Scalar,
    },
    Call {
        callee: usize,
        arguments: Vec<SlotId>,
        output: SlotId,
        result_site: Option<SiteId>,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Terminator {
    Jump(BlockId),
    Branch {
        source: SlotId,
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
    pub slots: usize,
    pub allocations: Vec<Allocation>,
    pub blocks: Vec<Block>,
    pub return_kind: Scalar,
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
