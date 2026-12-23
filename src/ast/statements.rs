//! Executable instruction syntax and lexical/control boundaries. The builder
//! preserves ordered instructions, explicit assignment operators and optional block
//! tails; it does not execute them or implement a second ownership validator.
//! Later lowering turns these resolved components into shared flow/mutation primitives.
//!
//! Places retain each field/index projection for one-time target evaluation. Native
//! blocks retain opaque text plus separately indexed Corbo operands. Compile-time
//! conditional sections stay distinct from runtime branch instructions.

use super::*;

/// A lexical instruction sequence with optional configuration and a final value
/// expression. Statements and the tail are separate so a terminated expression
/// statement is not confused with a block result. Resolution records the scope
/// opened here; ownership lowers every reachable exit through common settlement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// Block-scoped configuration syntax interpreted by the responsible later pass.
    pub annotations: Vec<Annotation>,
    /// Instructions in source execution order, including nested declarations where permitted.
    pub statements: Vec<Statement>,
    /// Optional unterminated value expression evaluated after the statements; function/constructor
    /// rules check whether it is admissible.
    pub tail: Option<Box<Expression>>,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// Instruction forms valid within a block. This enum delegates component identity
/// to the concrete instruction; it does not introduce an additional scope or node.
/// Compile-time sections, lexical blocks and runtime control flow remain distinct
/// because their activation and exit responsibilities differ in later stages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Statement {
    /// Introduces one or several local names with an explicit initialization operation.
    Variable(VariableDeclaration),
    /// Updates an existing place; its operator determines copy/definitive/temporary semantics.
    Assignment(Assignment),
    /// Evaluates a terminated expression for effects without supplying the block tail value.
    Expression(ExpressionStatement),
    /// Nested lexical scope whose live values must settle at every reachable exit.
    Block(Block),
    /// Runtime condition and selected branch blocks; not an expression-valued if.
    If(Box<IfInstruction>),
    /// Repeated condition and body with explicit back-edge/exit behavior.
    While(Box<WhileInstruction>),
    /// Unconditional repetition until an explicit exit or nonreturning path.
    Loop(LoopInstruction),
    /// Binding plus range/iterator syntax lowered through saved iteration contracts.
    For(Box<ForInstruction>),
    /// Ordered pattern arms with independently scoped bindings and exits.
    Match(Box<MatchInstruction>),
    /// Loop exit requiring cleanup/restitution of crossed scopes.
    Break(BreakInstruction),
    /// Iteration exit requiring the same ordinary boundary settlement.
    Continue(ContinueInstruction),
    /// Async suspension that preserves live scopes and must admit cancellation validation.
    Yield(YieldInstruction),
    /// Callable exit with an optional value and its carried obligations.
    Return(ReturnInstruction),
    /// Explicit contract-acquisition scope for named whole or partial values.
    With(WithInstruction),
    /// Lexical native/unchecked responsibility boundary, not permission to skip all ordinary
    /// ownership checks.
    Unchecked(UncheckedInstruction),
    /// Opaque C/C++/assembly text with explicit Corbo operand children.
    Native(NativeInstruction),
    /// Compile-time target-conditional instruction group.
    Conditional(ConditionalSection),
    /// Local nominal declaration handled by the same declaration/type pipeline.
    Struct(StructDefinition),
    /// Local sum declaration retained as syntax rather than executed as a value operation.
    Enum(EnumDefinition),
}

/// A let initialization, retaining = versus := as a located operator component.
/// The optional written type can constrain inference, but no declaration is valid
/// merely because its name exists: typing and ownership must establish the
/// initializer and destination state before later reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariableDeclaration {
    /// One local name or an ordered tuple of names introduced by this declaration.
    pub binding: Binding,
    /// Optional source type constraint; None leaves ordinary contextual inference to typing.
    pub ty: Option<Type>,
    /// Initialization operation preserved exactly; = and := have different ownership effects.
    pub operator: AssignmentOperator,
    /// Expression evaluated before the resulting value is installed in the new binding(s).
    pub initializer: Expression,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// Declaration destinations supported by let syntax. This is separate from
/// Pattern so tuple destructuring cannot accidentally inherit enum matching or
/// conditional-binding semantics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Binding {
    /// One newly introduced local identifier.
    Name(Identifier),
    /// Multiple new identifiers corresponding to tuple result positions.
    Tuple(TupleBinding),
}

/// An ordered group of at least two declaration names. It retains each name as
/// its own component so resolution, duplicate-name diagnostics and later tuple
/// component ownership use stable declaration identities.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TupleBinding {
    /// New identifiers in tuple component order, before their types are inferred.
    pub names: Vec<Identifier>,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// An update of an existing source place with an explicit operator and RHS.
/// The target's projections must be evaluated/frozen correctly across RHS calls;
/// semantic lowering supplies that ordering to the shared assignment operation.
/// Syntax alone does not establish writability or an uninitialized destination.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assignment {
    /// Structured destination place, including every field/index expression that selects it.
    pub target: PlaceExpression,
    /// Exact assignment/update token governing the later common state transition.
    pub operator: AssignmentOperator,
    /// RHS expression whose resolved value is installed or used in the update.
    pub value: Expression,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// Located assignment token retained even on a variable declaration. Its kind
/// lets later passes distinguish initialization, definitive replacement, scalar copy
/// and compound updates without re-reading punctuation from the CST.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignmentOperator {
    /// Syntactic operation; type and current ownership state determine whether it is legal.
    pub kind: AssignmentOperatorKind,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// Normalized assignment syntax. = performs definitive assignment or builtin
/// scalar copying; := requests temporary initialization into an eligible vacant
/// position and cannot replace an initialized value. Compound forms are typed
/// updates, not implicit temporary acquisitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssignmentOperatorKind {
    /// = initialization/replacement under definitive-transfer or scalar-copy rules.
    Assign,
    /// := temporary acquisition requiring an accessible uninitialized destination and valid
    /// restitution origin.
    Temporary,
    /// += arithmetic update through the current destination contract.
    Add,
    /// -= arithmetic update with ordinary type/write checks.
    Subtract,
    /// *= multiplication update, retaining required failure/overflow behavior.
    Multiply,
    /// /= division update rather than an independent assignment source transfer.
    Divide,
    /// %= integer remainder update under current builtin rules.
    Remainder,
    /// &= integer bitwise conjunction update.
    BitwiseAnd,
    /// |= integer bitwise disjunction update.
    BitwiseOr,
    /// ^= integer exclusive-OR update.
    BitwiseXor,
    /// <<= left shift update; count eligibility follows shift typing.
    ShiftLeft,
    /// >>= right shift update; the destination retains its left-operand type.
    ShiftRight,
}

/// A syntactically addressable destination with a name/self root and ordered
/// field/index selections. A place is not a source pointer/reference. Later passes
/// resolve its declarations and save evaluated selection coordinates so assignment
/// or restitution does not recompute a mutable index expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaceExpression {
    /// Root local identifier or self occurrence to resolve in the current lexical scope.
    pub base: OwnershipTarget,
    /// Selections in written order; each index keeps its original expression and source identity.
    pub projections: Vec<PlaceProjection>,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// Roots permitted by place and acquisition syntax. The selected symbol/receiver
/// is established by resolution; the AST does not equate equal spellings from
/// different scopes or turn the root into a raw address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnershipTarget {
    /// An ordinary identifier use whose lexical declaration must be resolved.
    Name(Identifier),
    /// The explicit receiver/construction-destination occurrence in this callable context.
    SelfValue(SelfExpression),
}

/// One step from a place root toward a destination component. Static field names
/// and evaluated indices remain different because field declarations have stable
/// identities while an index needs its own saved evaluation/selection evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlaceProjection {
    /// A named component selected through the current owner.
    Field(FieldProjection),
    /// An element selected by an expression, whose value must not be re-evaluated at restitution.
    Index(IndexProjection),
}

/// A destination member name together with the range covering its projection.
/// Resolution binds the actual field declaration and checks visibility before
/// ownership/memory stages derive a region or component-cell location.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldProjection {
    /// Written field occurrence; equal text alone does not identify a declaration.
    pub name: Identifier,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// An indexed step in an assignment/acquisition place. Keeping the full expression
/// allows normal evaluation order and typing before the selected position is frozen.
/// A later stage must use its saved coordinate rather than evaluate this syntax again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexProjection {
    /// Expression selecting the target element; not an already computed byte offset.
    pub index: Expression,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// A semicolon-terminated expression evaluated as an instruction. This wrapper
/// preserves the statement boundary/location even when its child is a call, question
/// or await expression. Its value is not the enclosing block's tail result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpressionStatement {
    /// Value/effect expression evaluated by this statement and settled under ordinary lifetime
    /// rules.
    pub expression: Expression,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// Runtime control tests shared by if and while. A Boolean expression and a
/// let-call variant selection have different binding behavior; preserving that
/// choice lets later typing/lowering introduce a binding only on its valid path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Condition {
    /// Ordinary condition expression that typing must establish as Boolean.
    Expression(Expression),
    /// Call-result variant selection with a name scoped to the successful branch/body.
    Let(LetCondition),
}

/// The `let name = call(...)` form used by if/while. The builder requires an
/// ordinary call or normalized range call. Typing selects its eligible variant and
/// payload, and resolution limits the new name to the successful control path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LetCondition {
    /// Name introduced only when the call result satisfies the let condition.
    pub binding: Identifier,
    /// Already-built call expression evaluated once for this condition test.
    pub call: Expression,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// Statement-only runtime branch with an optional else/else-if continuation.
/// The AST retains nesting and source order; later control lowering attaches guards
/// and scopes, while the shared ownership engine validates effects on every
/// reachable branch without treating if as an expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IfInstruction {
    /// Boolean or let-call test that controls entry to the body.
    pub condition: Condition,
    /// Then branch with its own lexical block and path-specific bindings.
    pub body: Block,
    /// Optional subsequent condition or final else block, evaluated only on the failed condition
    /// path.
    pub otherwise: Option<ElseBranch>,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// Distinguishes another conditional test from an unconditional final else block.
/// An else-if keeps an IfInstruction child rather than flattening away its condition,
/// which preserves evaluation order and each conditional binding's scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ElseBranch {
    /// Another if evaluated after the preceding condition fails.
    If(Box<IfInstruction>),
    /// Final unconditional alternative on the failed condition path.
    Block(Block),
}

/// A loop that re-evaluates its condition before each iteration. A let condition
/// can introduce a fresh selected binding per successful iteration. Later ownership
/// flow must check the back edge and all exits; a single checked body visit is not
/// proof of arbitrary repetition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhileInstruction {
    /// Repeated Boolean/let-call test, including any per-iteration acquisition.
    pub condition: Condition,
    /// Iteration scope whose ordinary exits/continue paths settle before the next test.
    pub body: Block,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// An unconditional loop with no hidden condition expression. Break, return and
/// nonreturning behavior are explicit descendants. Convergence and scope cleanup
/// are semantic proof obligations rather than an assumed property of this node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoopInstruction {
    /// Repeated lexical body; later flow lowering supplies the back edge and explicit exits.
    pub body: Block,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// Iteration over a range or a value with the resolved iter/next interface.
/// The AST preserves the binding and iterator form; it does not infer a protocol
/// from a type's spelling or manufacture element ownership rules outside the
/// ordinary call/acquisition machinery.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForInstruction {
    /// Per-iteration item declaration visible inside the body.
    pub binding: Identifier,
    /// Source range or iterator-producing expression evaluated under the for-loop typing rules.
    pub iterator: ForIterator,
    /// Iteration scope, including cleanup and restitution before advancing/exiting.
    pub body: Block,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// The two source forms accepted after in. Integer ranges have explicit endpoint
/// semantics; other expressions require the saved nominal/generic iter/next contract.
/// Neither form is represented as an implicit source reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForIterator {
    /// A value whose iteration interface is resolved by the normal type/call stages.
    Expression(Expression),
    /// Explicit integer endpoint syntax with an inclusive/exclusive upper-bound flag.
    Range(RangeExpression),
}

/// Loop-range endpoints and inclusion syntax. This node belongs to for iteration,
/// not bracket range method access. Typing establishes compatible integer endpoints;
/// lowering preserves their evaluation and later executable bounds/failure checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeExpression {
    /// First endpoint expression; no host integer conversion occurs in the builder.
    pub start: Expression,
    /// Upper endpoint expression, interpreted according to inclusive.
    pub end: Expression,
    /// True for ..= and false for ..; retains the source endpoint convention.
    pub inclusive: bool,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// Pattern selection over one evaluated scrutinee with ordered arms. Resolution
/// introduces each arm's bindings, typing checks alternatives/exhaustiveness, and
/// ownership lowers selected payload acquisition plus all arm exits through the
/// same region/finalizer primitives as other control flow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchInstruction {
    /// Scrutinee evaluated once before arm selection.
    pub value: Expression,
    /// Patterns and bodies in source order; earlier matching arms take precedence.
    pub arms: Vec<MatchArm>,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// One pattern/body pair with its own successful binding scope. The pattern is
/// not a body expression and must be visited before its declarations are made
/// available to the body. Its outer location includes the arm syntax for diagnostics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchArm {
    /// Selection test and any payload bindings introduced for this arm.
    pub pattern: Pattern,
    /// Instructions run only on this arm's selected path.
    pub body: Block,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// Value-less exit from the enclosing loop. The AST records the source token;
/// flow resolution chooses its actual destination and the shared scope-exit engine
/// performs all required crossed-scope cleanup and restitution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BreakInstruction {
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// Exit from the current loop iteration to its next condition/advance step.
/// It is not a shortcut around finalization: later lowering must settle scopes
/// crossed by the edge through the same engine as ordinary exits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContinueInstruction {
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// Callable exit with an optional expression. The enclosing callable, including a
/// nested closure, determines the return boundary. Ownership preserves obligations
/// carried by the result and finalizes other ending values; absence of a payload is
/// checked against the saved Unit/construction convention.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReturnInstruction {
    /// Optional returned expression evaluated on this exit; None denotes a value-less return.
    pub value: Option<Expression>,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// Explicit acquisition scope `with(...) { ... }`. Each binding carries its written
/// contract and is established before body use. Later lowering uses ordinary
/// acquire/retain/read and scope-exit operations; this is executable syntax rather
/// than an annotation on a block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WithInstruction {
    /// Written whole/partial acquisitions applied for the body's lifetime.
    pub bindings: Vec<WithBinding>,
    /// Lexical scope that uses the acquired values and settles them on every reachable exit.
    pub body: Block,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// Whole-value or exact-field acquisition inside a with instruction. Keeping the
/// forms distinct prevents a partial acquisition from accidentally accepting retain
/// or granting access to the whole underlying object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WithBinding {
    /// A whole target with ordinary acquisition qualifiers.
    Whole(WholeWithBinding),
    /// Selected target fields with restitution-required partial qualifiers.
    Partial(PartialWithBinding),
}

/// One whole-value acquisition in a with header. The target is a resolved local
/// or self occurrence; flags preserve the written retain/read request without
/// changing the ordinary exclusivity and contained-obligation rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WholeWithBinding {
    /// Existing identifier/receiver acquired for the block.
    pub target: OwnershipTarget,
    /// Written whole acquisition contract; with keeps its existing acquisition syntax.
    pub contract: OwnershipContract,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// A with-header acquisition restricted to selected fields. Its source target
/// remains the original value and the field paths restrict accessible regions;
/// resolution/ownership later retain their exact identities and restitution links.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartialWithBinding {
    /// Existing owner whose components are selected.
    pub target: OwnershipTarget,
    /// Read/send partial-contract representation; source with syntax supports its permitted subset.
    pub contract: PartialContract,
    /// Exact selected paths; no implicit grant to the parent or omitted siblings.
    pub fields: PartialFields,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// Lexical boundary authorizing native/address operations whose author assumes
/// responsibility for unchecked validity. The body still traverses ordinary typing,
/// ownership and memory stages; unchecked is not a separate compiler pipeline or
/// permission for the compiler to silently erase known obligations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UncheckedInstruction {
    /// Instructions under the explicit responsibility boundary, including any native fragments.
    pub body: Block,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// Selects the explicitly written native fragment language. Recognition here does
/// not promise that every target/backend can emit it; supported-stage and enclosing
/// unchecked checks must still succeed before code generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeLanguage {
    /// A source @c fragment with its declared native-boundary contract.
    C,
    /// A source @c++ fragment whose address operands use constant pointer bindings.
    Cpp,
    /// A source @asm fragment requiring target-specific backend support.
    Assembly,
}
/// Opaque native code recognized by the CST stage, with Corbo interpolations
/// extracted into ordinary expression components. The AST does not parse native
/// statements or hide native implementations in the compiler. Later stages resolve
/// operand contracts and emit only supported language/target combinations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeInstruction {
    /// Written native language marker; it does not bypass unsupported-stage errors.
    pub language: NativeLanguage,
    /// Literal validated header-path syntax supplied for native emission.
    pub includes: Vec<StringLiteral>,
    /// Text and operand fragments in original order, preserving interpolation boundaries.
    pub parts: Vec<NativePart>,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}
/// Interleaves opaque native bytes with independently analyzable Corbo operands.
/// Both alternatives expose their existing concrete children for indexing; native
/// text itself contributes no Corbo names or statements to resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativePart {
    /// Recognized raw native fragment preserved for eventual emission.
    Text(NativeText),
    /// Recognized interpolation expression resolved/typed/validated through normal Corbo stages.
    Operand(Expression),
}
/// An uninterpreted native fragment between Corbo interpolation boundaries.
/// Its text comes from the already recognized CST; AST construction neither
/// re-lexes it as Corbo nor interprets native ownership or control flow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeText {
    /// Native fragment contents preserved in emission order, including meaningful native
    /// whitespace.
    pub text: String,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

/// Compile-time target selection within a block. All statements and their
/// identities remain available for tooling, while resolution marks which section
/// is active for the selected target. It is not a runtime Boolean branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionalSection {
    /// Target-property expression evaluated by conditional selection.
    pub condition: ConditionalAnnotation,
    /// Ordered source instructions governed by this condition.
    pub statements: Vec<Statement>,
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

component_spans!(
    Block,
    VariableDeclaration,
    TupleBinding,
    Assignment,
    AssignmentOperator,
    PlaceExpression,
    FieldProjection,
    IndexProjection,
    ExpressionStatement,
    LetCondition,
    IfInstruction,
    WhileInstruction,
    LoopInstruction,
    ForInstruction,
    RangeExpression,
    MatchInstruction,
    MatchArm,
    BreakInstruction,
    ContinueInstruction,
    YieldInstruction,
    ReturnInstruction,
    WithInstruction,
    WholeWithBinding,
    PartialWithBinding,
    UncheckedInstruction,
    NativeInstruction,
    NativeText,
    ConditionalSection
);
variant_spans!(Statement {
    Variable,
    Assignment,
    Expression,
    Block,
    If,
    While,
    Loop,
    For,
    Match,
    Break,
    Continue,
    Yield,
    Return,
    With,
    Unchecked,
    Native,
    Conditional,
    Struct,
    Enum
});
variant_spans!(Binding { Name, Tuple });
variant_spans!(OwnershipTarget { Name, SelfValue });
variant_spans!(PlaceProjection { Field, Index });
variant_spans!(Condition { Expression, Let });
variant_spans!(ElseBranch { If, Block });
variant_spans!(ForIterator { Expression, Range });
variant_spans!(WithBinding { Whole, Partial });

/// Async suspension without ending the active lexical scopes. Later ownership
/// validation preserves their owners/obligations and checks a cancellation outcome;
/// resumption continues the same state. The AST carries no scheduler implementation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YieldInstruction {
    /// Owned CST provenance for diagnostics and tools; inspecting this component never needs the
    /// parser or source input again.
    pub syntax: crate::cst::Node,
    /// Program-assigned identity for this occurrence. Builder-produced or detached components
    /// initially have no assigned ID.
    pub node_id: Option<NodeId>,
    /// Containing lexical scope installed by resolution; a scope opened by this component is
    /// recorded separately in Program.
    pub scope_id: Option<ScopeId>,
    /// Precise source range for this component, including line/column. A folded component may cover
    /// less than its retained CST production.
    pub span: Span,
}

variant_spans!(NativePart { Text, Operand });
