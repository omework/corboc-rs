//! Value-producing source components after CST forwarding layers are removed.
//! Operator nesting already captures grammar precedence and associativity; later
//! stages consume this structure rather than parsing the retained spelling again.
//! Types, resolved callees, captures and storage identities are saved separately by
//! their responsible passes against these components and concrete generic contexts.
//!
//! Every node keeps its CST origin and a precise source range. A folded binary or
//! postfix node can share an enclosing CST with sibling/intermediate AST nodes;
//! that shared syntax does not imply shared NodeIds, evaluation or ownership.

use super::*;

/// Source alternatives that can produce a value or perform postfix selection.
/// This wrapper is transparent for indexing: identity and location belong to the
/// concrete node. Statement-only control constructs such as if are deliberately
/// not manufactured into expression forms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expression {
    /// Explicit no-payload value (), distinct from a tuple expression.
    Unit(UnitExpression),
    /// A decoded primitive literal or preserved numeric spelling.
    Literal(Literal),
    /// An unresolved value/callable/associated path; its declaration is selected by later
    /// resolution.
    Name(NameExpression),
    /// An explicit type SIZE/ALIGN query whose numeric answer is published after target layout
    /// planning.
    TypeLayout(TypeLayoutExpression),
    /// Unchecked-only formation of an actual storage address; not a source reference value.
    AddressOf(AddressOfExpression),
    /// Unchecked-only typed access to an address under the author's explicit responsibility.
    ValueOf(ValueOfExpression),
    /// The current receiver or construction destination, resolved by its enclosing callable
    /// context.
    SelfValue(SelfExpression),
    /// A located prefix operation over one operand.
    Unary(UnaryExpression),
    /// A precedence-resolved two-operand operation, retaining short-circuit operator distinctions.
    Binary(BinaryExpression),
    /// Invocation of a value/name/member expression with ordered argument occurrences.
    Call(CallExpression),
    /// Member selection; typing later distinguishes stored fields from methods or bound callable
    /// values.
    FieldAccess(FieldAccessExpression),
    /// Single-element bracket selection using its saved indexing interface.
    Index(IndexExpression),
    /// Two-endpoint bracket syntax already carrying one ordinary range method call.
    RangeAccess(RangeAccessExpression),
    /// An ordered aggregate expression with positional components.
    Tuple(TupleExpression),
    /// A callable descriptor expression whose captures and concrete signature are established
    /// later.
    Closure(ClosureExpression),
    /// Variant-dependent propagation or control action on an operand result.
    Question(QuestionExpression),
    /// Consumption of a future inside an async body; suspension/return obligations are validated
    /// later.
    Await(AwaitExpression),
}

impl Expression {
    /// These expressions always create independent scalars under the builtin
    /// operator rules. Names, calls and selections need saved type and origin
    /// facts even when their eventual type is scalar.
    pub(super) fn is_fresh_scalar(&self) -> bool {
        matches!(
            self,
            Self::Literal(
                Literal::Integer(_) | Literal::Float(_) | Literal::Boolean(_) | Literal::Character(_)
            ) | Self::Unary(_) | Self::Binary(_)
        )
    }
}

/// Primitive literal syntax accepted in values and match tests. String/character
/// escapes and Boolean words have already been interpreted from CST values, while
/// numeric magnitudes retain spelling until contextual type/range analysis. No
/// machine-sized integer or float conversion is forced by this enum.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Literal {
    /// An unsigned integer magnitude; a leading minus belongs to an operator/pattern node.
    Integer(IntegerLiteral),
    /// A floating spelling retained without rounding to a host floating-point value.
    Float(FloatLiteral),
    /// An already recognized reserved true/false word and its logical value.
    Boolean(BooleanLiteral),
    /// Exactly one decoded Unicode scalar value.
    Character(CharacterLiteral),
    /// Decoded text content; source delimiters/escapes remain recoverable from the owned CST.
    String(StringLiteral),
}

/// The numeric-only subset used when syntax supplies a separate sign, notably
/// negative match patterns. Keeping integer and floating representations distinct
/// lets type checking apply their different default types and range rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NumericLiteral {
    /// Preserved integer magnitude before signedness/width selection.
    Integer(IntegerLiteral),
    /// Preserved floating representation before precision selection.
    Float(FloatLiteral),
}

/// Integer magnitude retained as digits until semantic analysis chooses a target
/// type and checks its range. Leading negation remains a UnaryExpression or
/// NegativePattern, so a minimum signed value is not rejected by an earlier host
/// integer conversion. Later passes reuse the saved numeric typing payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntegerLiteral {
    /// CST-derived integer spelling; this node does not parse it into usize or another host
    /// integer.
    pub digits: String,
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

/// Floating representation preserved until contextual type selection. The builder
/// does not round through a host f64 on the way to f32 or otherwise discard source
/// precision. Checked semantic literal conversion belongs to numeric typing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FloatLiteral {
    /// Complete CST-derived numeric spelling used for the selected semantic floating type.
    pub spelling: String,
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

/// A recognized reserved true/false word. The builder stores the logical value
/// once; later analysis can establish Boolean value predicates without searching
/// for an identifier named true or re-reading token text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BooleanLiteral {
    /// The recognized truth value; the original word and its location remain in syntax.
    pub value: bool,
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

/// One decoded Unicode scalar from a character literal. Construction rejects
/// empty or multiple-character contents. The source range and CST still include
/// quotes and escape spelling for diagnostics without changing the decoded value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterLiteral {
    /// Decoded character, not an assumed one-byte string or UTF-8 byte index.
    pub value: char,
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

/// Decoded string content already obtained from recognized CST values. Later
/// passes must consume this value and its saved source rather than lex the quoted
/// text again. This is literal syntax, not a constructed std String instance or
/// permission to bypass the provisional constant/read policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StringLiteral {
    /// Decoded text, with escape sequences interpreted once by the AST builder.
    pub value: String,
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

/// Configuration-size spelling with an explicit scale suffix, used by datastack
/// and region annotations. Digits and suffix remain separate so the responsible
/// configuration/layout pass can use checked arithmetic and the specified units;
/// this syntax node does not reserve or commit memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SizeLiteral {
    /// Unsigned magnitude spelling retained for later checked configuration conversion.
    pub digits: String,
    /// Explicit K/M/G multiplier token, preserved separately from the magnitude.
    pub suffix: SizeSuffix,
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

/// Scale markers for configuration sizes, separate from ordinary numeric literal
/// types. The consuming memory/configuration pass interprets the multiplier and
/// checks overflow; recognizing a suffix does not make the builder host-size dependent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeSuffix {
    /// Binary kilobyte scale: multiply the magnitude by 2^10 during checked policy conversion.
    K,
    /// Binary megabyte scale: multiply the magnitude by 2^20 with checked arithmetic.
    M,
    /// Binary gigabyte scale: multiply the magnitude by 2^30 without premature host-size
    /// truncation.
    G,
}

/// A value-like named path, which can later resolve to a variable, constant,
/// function, variant or associated layout query. Keeping it as syntax avoids
/// committing to a declaration kind before name/type resolution has its scope and
/// generic context. Reading the node itself performs no declaration lookup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameExpression {
    /// Ordered qualified spelling and per-segment type arguments used by subsequent saved
    /// resolution.
    pub path: Path,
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

/// Compiler-owned layout queries whose values use Corbo's selected target ABI.
/// SIZE counts the fixed value representation, excluding sequence backing capacity
/// and forbidden tails. ALIGN is a required address alignment, not an amount of
/// padding already inserted before every value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LayoutProperty {
    /// Fixed representation size in bytes for the concrete compiler layout.
    Size,
    /// Required alignment in bytes for that same concrete layout.
    Align,
}
/// Classify the small reserved layout-query vocabulary independently of owner
/// resolution, target layout computation and numeric constant publication.
impl LayoutProperty {
    /// Recognize only the reserved uppercase layout property spellings SIZE and ALIGN.
    /// None leaves an unknown spelling rejected by the builder/resolver; this helper
    /// does not look up a type owner, compute a layout or interpret a generic argument.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "SIZE" => Some(Self::Size),
            "ALIGN" => Some(Self::Align),
            _ => None,
        }
    }
}

/// Explicit type syntax at a compound layout query such as `[u8]::SIZE`. Ordinary
/// named owners keep their name/path expression form and receive saved layout-query
/// resolution later. Both alternatives retain source syntax rather than an early
/// numeric answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutType {
    /// An ordinary explicit type whose concrete layout property is requested.
    Whole(Type),
    /// A field-restricted type query retaining the existing same-type partial selection.
    Partial(PartialType),
}
variant_spans!(LayoutType { Whole, Partial });

/// A SIZE/ALIGN query with an explicitly represented type owner. Typing resolves
/// its target once; memory planning publishes the numeric compiler-ABI value, and
/// constant evaluation consumes that saved answer. This node must not call native
/// sizeof or trigger layout computation when inspected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeLayoutExpression {
    /// Source type owner, including a partial selection where the grammar permits it.
    pub ty: LayoutType,
    /// The compiler property requested; the AST does not contain its numeric result.
    pub property: LayoutProperty,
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

/// A use of self, not its declaration. Resolution links it to the explicit
/// method receiver or implicit construction destination. Later ownership checks
/// determine which components are initialized/available and whether mutation is
/// permitted; the bare spelling grants no construction or cleanup privilege.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelfExpression {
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

/// A prefix operation preserving the exact operator occurrence and one operand.
/// The AST records syntactic grouping; typing checks the operand class and later
/// lowering applies evaluation/overflow rules. It does not evaluate negation while
/// building a signed numeric literal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnaryExpression {
    /// Located operation used for type errors and executable operator selection.
    pub operator: UnaryOperator,
    /// Operand subtree whose evaluation supplies the operation's value.
    pub operand: Box<Expression>,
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

/// A separate located token so an error can point at the operator instead of the
/// whole operand expression. Its kind is syntactic classification; supported type
/// combinations and effects are established by later semantic analysis.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnaryOperator {
    /// Prefix operation classified without resolving its operand type.
    pub kind: UnaryOperatorKind,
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

/// Builtin prefix operations currently represented by the grammar. Smart-pointer
/// or native address semantics must not be inferred from this enum; each supported
/// operator still requires the ordinary resolved type and ownership checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOperatorKind {
    /// Numeric arithmetic negation; signed range/overflow handling is checked later.
    Negate,
    /// Bit complement for supported integer operands.
    BitwiseNot,
    /// Boolean negation, distinct from integer bitwise complement.
    LogicalNot,
}

/// Two operands linked by a located operator. The CST grammar has already imposed
/// precedence, and the builder left-folds flat chains into this nested structure.
/// Logical AND/OR remain identifiable so control-flow lowering can short-circuit
/// rather than evaluating both operands eagerly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinaryExpression {
    /// Left operand in the precedence-resolved tree; evaluation order remains semantically
    /// significant.
    pub left: Box<Expression>,
    /// Exact operation token and normalized syntactic kind.
    pub operator: BinaryOperator,
    /// Right operand subtree; short-circuit operators evaluate it only on their active path.
    pub right: Box<Expression>,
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

/// A located infix token shared by expression typing and later executable lowering.
/// Kind does not imply that every numeric or nominal type supports the operation;
/// those checks are performed using the previously resolved operand types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinaryOperator {
    /// Normalized infix operation, preserving comparison and short-circuit distinctions.
    pub kind: BinaryOperatorKind,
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

/// Builtin infix syntax classified independently from concrete operand types.
/// The established semantic pass restricts remainder to integers, permits integer
/// shift counts independently of the left operand type, and rejects nominal
/// operators for now. This enum alone is not an operator-overloading interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BinaryOperatorKind {
    /// Arithmetic sum for supported builtin numeric types.
    Add,
    /// Arithmetic difference, with checked constant evaluation when applicable.
    Subtract,
    /// Builtin numeric product.
    Multiply,
    /// Builtin quotient, retaining the language's failure behavior for invalid operands.
    Divide,
    /// Integer remainder; floating operands are not admitted by the current rules.
    Remainder,
    /// Integer left shift; the result keeps the left operand type.
    ShiftLeft,
    /// Integer right shift; count type is checked separately from the left operand.
    ShiftRight,
    /// Integer bit conjunction, not Boolean short-circuit AND.
    BitwiseAnd,
    /// Integer exclusive OR.
    BitwiseXor,
    /// Integer bit disjunction, not Boolean short-circuit OR.
    BitwiseOr,
    /// Value equality test producing a Boolean.
    Equal,
    /// Value inequality test producing a Boolean.
    NotEqual,
    /// Strict ordered comparison.
    LessThan,
    /// Ordered comparison including equality.
    LessOrEqual,
    /// Strict reversed ordered comparison.
    GreaterThan,
    /// Reversed ordered comparison including equality.
    GreaterOrEqual,
    /// Boolean AND whose right operand is evaluated only if needed.
    LogicalAnd,
    /// Boolean OR whose right operand is evaluated only if needed.
    LogicalOr,
}

/// Invocation syntax with an expression-valued callee. It covers direct functions,
/// member calls and callable values without encoding a guessed declaration. Call
/// analysis saves the selected concrete signature/contract separately. Arguments
/// remain ordered because each is evaluated/acquired before the next expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallExpression {
    /// Expression selecting the callable; may itself be a member selection or another call result.
    pub callee: Box<Expression>,
    /// Argument occurrences in source evaluation order, before formal-position binding.
    pub arguments: Vec<CallArgument>,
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

/// One source argument occurrence, with a separate identity from its value tree.
/// That identity lets typing retain the argument-to-parameter correspondence and
/// report qualifier/type errors at the call site. Construction does not decide
/// whether the value is copied, temporarily acquired or retained.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallArgument {
    /// Argument expression evaluated once before its contract-specific acquisition.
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

/// Member selection on an expression-valued receiver. The same source form can
/// select stored data, a bound method or a generic member; the resolver/type pass
/// saves that distinction instead of the builder guessing from the identifier.
/// The receiver stays a single subtree, avoiding duplicated evaluation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldAccessExpression {
    /// Expression producing the owner/descriptor whose member is selected.
    pub receiver: Box<Expression>,
    /// Written member name, kept as a located occurrence for declaration/visibility diagnostics.
    pub field: Identifier,
    /// Explicit member specialization arguments; an empty vector leaves normal inference available.
    pub type_arguments: Vec<Type>,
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

/// Bracket interval syntax normalized once into its ordinary receiver.range(start,
/// end) call. Keeping that call as the only child avoids duplicate endpoint or
/// receiver evaluation, duplicate node indexing and later reconstruction of syntax.
/// The method implementation controls interval units and same-type storage behavior.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeAccessExpression {
    /// Already-built ordinary range call consumed by the same type/ownership/call pipeline as
    /// explicit calls.
    pub call: CallExpression,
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

/// Single-element bracket selection, kept distinct from interval selection.
/// The typed interface later selects the ordinary index method or sequence primitive
/// and saves the element type/selection evidence. The AST makes no assumption that
/// an index is a byte offset or a physical address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexExpression {
    /// Value whose indexing interface is resolved by typing.
    pub receiver: Box<Expression>,
    /// One index expression evaluated with its original place/selection ordering.
    pub index: Box<Expression>,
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

/// Ordered aggregate value construction. Component positions remain explicit for
/// later type layout and per-component ownership/restitution. A tuple is not a
/// builtin scalar-copy type merely because all its components happen to be scalars.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TupleExpression {
    /// Element expressions in source evaluation and tuple-position order.
    pub elements: Vec<Expression>,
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

/// Callable descriptor creation with a body checked as its own callable boundary.
/// The AST records written inputs/body, while typing derives capture identities and
/// the concrete callable interface. Ownership acquires composite captures at creation
/// and copies scalar captures under the established initialization rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosureExpression {
    /// Written typed or inferred closure inputs; captures are not fabricated parameter syntax here.
    pub parameters: Vec<ClosureParameter>,
    /// The closure implementation, whose return/suspension boundary is separate from the enclosing
    /// body.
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

/// Postfix variant selection carrying an explicit propagation/control action.
/// The operand is evaluated once; only the selected annotated alternative activates
/// the suffix action. Typing saves variant/payload links and ownership lowering
/// uses the ordinary control-flow exits and finalizer machinery.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionExpression {
    /// Expression producing the value whose question-mark alternative is inspected.
    pub operand: Box<Expression>,
    /// Located question/action syntax, including any branch-only return expression.
    pub suffix: QuestionSuffix,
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

/// The question marker plus its selected exit behavior. This is separate from
/// the operand so diagnostics and control lowering retain the action's precise
/// source. It is not executed during AST construction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionSuffix {
    /// Default propagation, loop control, or an optional conditional return payload.
    pub action: QuestionAction,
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

/// Control behavior triggered only by the selected question-mark alternative.
/// This helper enum is not a separate indexed component: traversal exposes only an
/// optional return-value expression. The surrounding QuestionSuffix owns location
/// and identity for the action itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuestionAction {
    /// Use the established propagation behavior for the selected variant.
    Propagate,
    /// Exit the current iteration through ordinary scope cleanup before its next condition.
    Continue,
    /// Leave the enclosing loop through its normal unwind/restitution path.
    Break,
    /// Exit the current callable; evaluate the optional payload only on the triggering path.
    Return {
        /// Optional return operand evaluated only when this question action is triggered;
        /// it is not an eagerly evaluated argument of the enclosing question expression.
        value: Option<Box<Expression>>,
    },
}

component_spans!(
    IntegerLiteral,
    FloatLiteral,
    BooleanLiteral,
    CharacterLiteral,
    StringLiteral,
    SizeLiteral,
    NameExpression,
    TypeLayoutExpression,
    SelfExpression,
    UnaryExpression,
    UnaryOperator,
    BinaryExpression,
    BinaryOperator,
    CallExpression,
    CallArgument,
    FieldAccessExpression,
    IndexExpression,
    RangeAccessExpression,
    TupleExpression,
    ClosureExpression,
    AwaitExpression,
    QuestionExpression,
    QuestionSuffix
);
variant_spans!(Expression {
    Unit,
    Literal,
    Name,
    TypeLayout,
    AddressOf,
    ValueOf,
    SelfValue,
    Unary,
    Binary,
    Call,
    FieldAccess,
    Index,
    RangeAccess,
    Tuple,
    Closure,
    Await,
    Question
});
variant_spans!(Literal {
    Integer,
    Float,
    Boolean,
    Character,
    String
});
variant_spans!(NumericLiteral { Integer, Float });

/// Consuming await on a previously typed future expression. Async context checks,
/// lazy execution, suspension and cancellation proof construction occur in later
/// passes. Completion keeps result-carried acquisitions and restitutes only those
/// not carried onward; this syntax node stores no executor or replacement buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AwaitExpression {
    /// Future-producing expression consumed once by this await.
    pub operand: Box<Expression>,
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

/// Unchecked-only addrof operation over a source place expression. It requests an
/// actual compiler-managed storage address for a native boundary without creating
/// a source reference or copying/moving the payload. Enclosing unchecked status and
/// storage access eligibility are checked after AST construction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressOfExpression {
    /// Expression for the existing storage whose actual address is requested.
    pub source: Box<Expression>,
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
/// Unchecked-only `valueof<T>(address)` operation. The written type establishes
/// what the native address is asserted to designate; it does not allocate storage,
/// clone a payload or manufacture a restitution origin. Invalid native provenance
/// or contract claims remain the unchecked author's responsibility.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValueOfExpression {
    /// Written type to resolve before validating/adapting the asserted address access.
    pub ty: Type,
    /// Address-valued expression obtained inside the unchecked/native boundary.
    pub address: Box<Expression>,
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
component_spans!(AddressOfExpression, ValueOfExpression);

/// Explicit () value with no payload, distinct from a multi-element tuple.
/// The occurrence still receives identity and source metadata, allowing unit to
/// participate in generic values and Result payloads without inventing syntax or
/// reconstructing omitted function returns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitExpression {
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
component_spans!(UnitExpression);
