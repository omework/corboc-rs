//! Inherent ownership-delta producers. They read AST fields only: no context
//! object, source parsing, type resolution, state mutation or callee-body walk.
//! NodeIds name inputs/output bindings in the active ownership scope. A missing
//! saved fact stays explicit for the upper stage; it is never a successful None.

use super::*;
use crate::ownership::{Initialization, OwnershipBindingState, UnresolvedOwnershipMutation};

/// Keep the concrete missing fact and source coordinate together. This does not
/// attempt resolution; the upper stage reads its already successful resources.
fn unresolved(
    node_id: Option<NodeId>,
    span: Span,
    reason: &'static str,
) -> Option<OwnershipScopeMutation> {
    Some(OwnershipScopeMutation::Unresolved(
        UnresolvedOwnershipMutation {
            node_id,
            span,
            reason,
            rhs: None,
        },
    ))
}

fn unresolved_rhs(
    node_id: Option<NodeId>,
    span: Span,
    source: Option<NodeId>,
    receiver: Option<NodeId>,
    reason: &'static str,
) -> Option<OwnershipScopeMutation> {
    Some(OwnershipScopeMutation::Unresolved(
        UnresolvedOwnershipMutation {
            node_id,
            span,
            reason,
            rhs: source
                .zip(receiver)
                .map(|(source, receiver)| crate::ownership::RhsMutationInput { source, receiver }),
        },
    ))
}

/// Bind a prepared value temporarily. The predecessor stays live below the new
/// top; no independent masking flag or consumed-source update is introduced.
fn temporary_binding(
    value_node_id: NodeId,
    source_binding_node_id: NodeId,
    destination_binding_node_id: NodeId,
    read: bool,
) -> OwnershipScopeMutation {
    OwnershipScopeMutation::Batch(vec![
        OwnershipScopeMutation::SetBinding {
            binding_node_id: destination_binding_node_id,
            value_node_id,
            state: OwnershipBindingState::Live,
        },
        OwnershipScopeMutation::PushOwner {
            value_node_id,
            owner_binding_node_id: destination_binding_node_id,
            restitution_binding_node_id: source_binding_node_id,
            read,
        },
    ])
}

/// Handoff keeps the existing value and contained debts. Only the old binding is
/// consumed; replacing its top must not delete predecessors or recreate payloads.
fn definitive_binding(
    value_node_id: NodeId,
    source_binding_node_id: NodeId,
    destination_binding_node_id: NodeId,
) -> OwnershipScopeMutation {
    OwnershipScopeMutation::Batch(vec![
        OwnershipScopeMutation::SetBinding {
            binding_node_id: destination_binding_node_id,
            value_node_id,
            state: OwnershipBindingState::Live,
        },
        OwnershipScopeMutation::ReplaceTopOwner {
            value_node_id,
            expected_binding_node_id: source_binding_node_id,
            replacement_binding_node_id: destination_binding_node_id,
        },
        OwnershipScopeMutation::SetBindingState {
            binding_node_id: source_binding_node_id,
            state: OwnershipBindingState::Consumed,
        },
    ])
}

/// New independent results have their own evaluation identity. Their type/shape
/// and value computation are supplied separately, never recovered from source.
fn fresh_binding(value_node_id: NodeId, binding_node_id: NodeId) -> OwnershipScopeMutation {
    OwnershipScopeMutation::Batch(vec![
        OwnershipScopeMutation::CreateValue {
            value_node_id,
            owner_binding_node_id: binding_node_id,
        },
        OwnershipScopeMutation::SetBinding {
            binding_node_id,
            value_node_id,
            state: OwnershipBindingState::Live,
        },
    ])
}

/// A fresh builtin scalar temporary has no predecessor, children or custom clean.
/// End that known source after its independent assignment result is established.
/// Do not use this for an input alias or a potentially acquired call result.
fn end_fresh_scalar(node: NodeId) -> OwnershipScopeMutation {
    OwnershipScopeMutation::Batch(vec![
        OwnershipScopeMutation::PopOwner {
            value_node_id: node,
            expected_binding_node_id: node,
        },
        OwnershipScopeMutation::SetBindingState {
            binding_node_id: node,
            state: OwnershipBindingState::Ended,
        },
        OwnershipScopeMutation::SetValueInitialization {
            value_node_id: node,
            initialization: Initialization::Ended,
        },
    ])
}

/// A scalar initialization establishes its own value identity. Copy the saved
/// Boolean field before ending the fresh source; non-Boolean scalars have no such
/// field. This copies facts without interpreting an assignment or sharing storage.
fn scalar_initialization(source: NodeId, destination: NodeId) -> OwnershipScopeMutation {
    OwnershipScopeMutation::Batch(vec![
        fresh_binding(destination, destination),
        OwnershipScopeMutation::SetBooleanValueFrom {
            value_node_id: destination,
            source_value_node_id: source,
        },
        end_fresh_scalar(source),
    ])
}

/// These components carry syntax/configuration or route control. Their enclosing
/// evaluation schedules child mutations; returning None never skips those children.
macro_rules! no_scope_mutation {
    ($($component:ty),+ $(,)?) => {$(
        impl $component {
            /// This component has no direct ownership-record update. Its syntax,
            /// type/configuration data and any child evaluations remain available
            /// to their responsible stages; None is not a validation certificate.
            pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation> { None }
        }
    )+};
}

// Static declarations do not execute their callable bodies or acquire arguments.
// Calls/entry processing use their saved signatures separately.
no_scope_mutation!(
    SourceFile,
    Import,
    ImportPath,
    ImportGroup,
    FunctionDefinition,
    FunctionHeaderDefinition,
    MethodDefinition,
    MethodHeaderDefinition,
    ConstructorDefinition,
    GenericTypeDeclaration,
    ConstantDefinition,
    ConstantHeader,
    StructDefinition,
    StructFieldDefinition,
    EnumDefinition,
    EnumVariant,
    ConditionalPackageSection,
    ReadQualifier,
    NonSendQualifier,
);

// Spelling, type syntax, qualifiers and selectors do not themselves acquire data.
no_scope_mutation!(
    Identifier,
    Path,
    PathSegment,
    Visibility,
    BuiltinType,
    BuiltinTypeKind,
    NamedType,
    SelfType,
    TupleType,
    SequenceType,
    PartialType,
    PartialFields,
    FieldPath,
    OwnershipContract,
    PartialContract,
    UnitType,
    AssignmentOperator,
    AssignmentOperatorKind,
    PlaceExpression,
    FieldProjection,
    IndexProjection,
    UnaryOperator,
    UnaryOperatorKind,
    BinaryOperator,
    BinaryOperatorKind,
    SizeSuffix,
    LayoutProperty,
    TypeLayoutExpression,
);

// SizeLiteral is configuration syntax. Runtime literal expressions have their
// own temporary descriptor/value identity; named constants remain value operands.
no_scope_mutation!(SizeLiteral);

/// A literal expression creates its ordinary temporary value/descriptor. This is
/// distinct from a use of a named immutable constant, which has no owner to push.
macro_rules! literal_scope_mutation {
    ($($component:ty),+ $(,)?) => {$(
        impl $component {
            /// Preserve the source expression's own result identity. Decoding,
            /// numeric typing and static text backing remain saved stage data.
            pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation> {
                match self.node_id {
                    Some(node) => Some(fresh_binding(node, node)),
                    None => unresolved(None, self.span, "the indexed literal result"),
                }
            }
        }
    )+};
}
literal_scope_mutation!(
    IntegerLiteral,
    FloatLiteral,
    CharacterLiteral,
    StringLiteral
);

impl BooleanLiteral {
    /// Keep the already decoded Boolean with its fresh result identity so the
    /// ordinary branch machinery retains true/false facts without reparsing text.
    pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation> {
        match self.node_id {
            Some(node) => Some(OwnershipScopeMutation::Batch(vec![
                fresh_binding(node, node),
                OwnershipScopeMutation::SetBooleanValue {
                    value_node_id: node,
                    value: self.value,
                },
            ])),
            None => unresolved(None, self.span, "the indexed Boolean result"),
        }
    }
}

// Branch routing and unchecked syntax confer no additional ownership privilege.
// The flow layer selects/schedules conditions, bindings, blocks and exit checks.
no_scope_mutation!(
    IfInstruction,
    WhileInstruction,
    LoopInstruction,
    MatchInstruction,
    MatchArm,
    RangeExpression,
    UncheckedInstruction,
    ConditionalSection,
    NativeLanguage,
    NativeText,
    CallArgument,
    WildcardPattern,
    LiteralPattern,
    NegativePattern,
);

// Annotation payloads describe interfaces/policy, not executable state changes.
no_scope_mutation!(
    ReturnAnnotation,
    ReturnSource,
    ReturnRelationship,
    DataStackAnnotation,
    DataStackRegionSpec,
    DataStackProperty,
    AsyncPoolAnnotation,
    AsyncPoolConfiguration,
    TypeAnnotation,
    FeatureTypeAnnotation,
    TypeRestriction,
    FeatureTypeBlock,
    LockAnnotation,
    LockOnAnnotation,
    FreePagesAnnotation,
    ConfigurableAnnotation,
    StackRegionAnnotation,
    ConditionalAnnotation,
    SystemComparison,
    SystemProperty,
    SystemEquality,
    SystemValue,
    SystemAndCondition,
    SystemOrCondition,
    OverrideAnnotation,
    OverrideEntry,
    QuestionVariantAnnotation,
);

/// State the exact prerequisite rather than treating an effectful node as inert.
/// This produces no body traversal, speculative delta or generic resolution pass.
macro_rules! saved_scope_mutation {
    ($($component:ty => $reason:literal),+ $(,)?) => {$(
        impl $component {
            /// The upper stage must supply the specific saved binding/effect
            /// identified in this marker before a state update can be applied.
            /// Existing identities and source locations stay attached to the request.
            pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation> {
                unresolved(self.node_id, self.span, $reason)
            }
        }
    )+};
}

saved_scope_mutation!(
    TupleBinding => "selected tuple element values for these bindings",
    NameExpression => "saved value/constant/callable origin of this name",
    FieldAccessExpression => "saved field versus bound-method selection",
    IndexExpression => "saved index call and selected element binding",
    CallExpression => "saved concrete callable contract and actual input/result bindings",
    TupleExpression => "evaluated tuple component bindings and their ownership dispositions",
    ClosureExpression => "saved captured values and scalar-copy/temporary/retain capture modes",
    QuestionExpression => "saved selected variant/payload and propagation boundary bindings",
    AwaitExpression => "saved consumed-future, output and restitution bindings",
    ValueOfExpression => "saved native value provenance and acquisition contract",
    ExpressionStatement => "whether the evaluated result is an alias or an ending temporary",
    LetCondition => "saved selected payload bindings for the successful let condition",
    ForInstruction => "saved iterator/range cursor and per-iteration item bindings",
    BindingPattern => "the actual matched value for this binding",
    VariantPattern => "saved selected variant payloads and their binding identities",
    PartialWithBinding => "the evaluated exact field selection and its partial-value binding",
    WholeSelfParameter => "the incoming receiver binding distinct from the new self binding",
    PartialSelfParameter => "the incoming selected receiver fields and their self binding",
    ReturnInstruction => "saved outgoing value binding and crossed-scope finalization",
    BreakInstruction => "the exited scopes and loop successor for this break",
    ContinueInstruction => "the exited scopes and loop successor for this continue",
    YieldInstruction => "saved live suspension bindings and cancellation finalization",
    NativeInstruction => "saved native operand access and mutable-value effects",
);

impl VariableDeclaration {
    /// := always introduces a temporary owner. For =, scalar literals already
    /// establish an independent scalar; other RHS types are resolved above this
    /// context-free API. Tuple element aliases must be supplied explicitly.
    pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation> {
        let Binding::Name(name) = &self.binding else {
            return unresolved(
                self.node_id,
                self.span,
                "selected tuple element values for initialization",
            );
        };
        let (Some(node), Some(source), Some(destination)) =
            (self.node_id, self.initializer.node_id(), name.node_id)
        else {
            return unresolved(
                self.node_id,
                self.span,
                "indexed initializer and destination nodes",
            );
        };
        match self.operator.kind {
            AssignmentOperatorKind::Temporary => {
                Some(temporary_binding(source, source, destination, false))
            }
            AssignmentOperatorKind::Assign => match &self.initializer {
                Expression::Literal(
                    Literal::Integer(_)
                    | Literal::Float(_)
                    | Literal::Boolean(_)
                    | Literal::Character(_),
                )
                | Expression::Unary(_)
                | Expression::Binary(_) => Some(scalar_initialization(source, destination)),
                Expression::TypeLayout(_) => Some(fresh_binding(destination, destination)),
                Expression::Literal(Literal::String(_))
                | Expression::Unit(_)
                | Expression::Tuple(_)
                | Expression::Closure(_) => Some(definitive_binding(source, source, destination)),
                _ => unresolved_rhs(
                    Some(node),
                    self.span,
                    self.initializer.node_id(),
                    name.node_id,
                    "resolved right-operand type and value origin: independent scalar initialization or definitive handoff",
                ),
            },
            _ => unresolved(
                Some(node),
                self.span,
                "an initialization operator (= or :=)",
            ),
        }
    }
}

impl Assignment {
    /// Explicit temporary initialization has a fixed stack effect. Ordinary =
    /// needs the saved RHS type before selecting copy or handoff. Compound scalar
    /// writes preserve binding/owner identities. Ownership still checks active
    /// availability; write authorization belongs to the separate Permission pass.
    pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation> {
        match self.operator.kind {
            AssignmentOperatorKind::Temporary => {
                let (Some(source), Some(destination)) = (self.value.node_id(), self.target.node_id)
                else {
                    return unresolved(self.node_id, self.span, "indexed assignment operands");
                };
                Some(temporary_binding(source, source, destination, false))
            }
            AssignmentOperatorKind::Assign => match &self.value {
                Expression::Literal(
                    Literal::Integer(_)
                    | Literal::Float(_)
                    | Literal::Boolean(_)
                    | Literal::Character(_),
                )
                | Expression::Unary(_)
                | Expression::Binary(_) => match (self.value.node_id(), self.target.node_id) {
                    (Some(source), Some(destination)) => Some(OwnershipScopeMutation::Batch(vec![
                        OwnershipScopeMutation::SetBooleanValueFrom {
                            value_node_id: destination,
                            source_value_node_id: source,
                        },
                        end_fresh_scalar(source),
                    ])),
                    _ => unresolved(
                        self.node_id,
                        self.span,
                        "indexed scalar source and destination",
                    ),
                },
                Expression::TypeLayout(_) => None,
                _ => unresolved_rhs(
                    self.node_id,
                    self.span,
                    self.value.node_id(),
                    self.target.node_id,
                    "resolved right-operand type and destination finalization before replacement",
                ),
            },
            _ => None,
        }
    }
}

impl Block {
    /// Describe entry into this block only. The state resolves the block NodeId
    /// through its saved introduced-scope link, not the AST's containing scope_id.
    /// Flow and the common finalizer still settle every actual exit separately.
    pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation> {
        match self.node_id {
            Some(scope_node_id) => Some(OwnershipScopeMutation::SetCurrentScope { scope_node_id }),
            None => unresolved(
                None,
                self.span,
                "the indexed block and its introduced scope",
            ),
        }
    }
}

impl WholeWithBinding {
    /// A with acquisition keeps its explicit retain contract, even for scalars.
    /// Read constants need a value-only binding, so their saved origin is resolved
    /// above this API instead of fabricating an owner stack for a constant.
    pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation> {
        let (Some(source), Some(destination)) = (self.target.node_id(), self.node_id) else {
            return unresolved(
                self.node_id,
                self.span,
                "indexed with source and receiving binding",
            );
        };
        if self.contract.read && matches!(self.target, OwnershipTarget::Name(_)) {
            return unresolved(
                Some(destination),
                self.span,
                "saved owned-versus-constant origin of the read input",
            );
        }
        Some(if self.contract.retain {
            let handoff = definitive_binding(source, source, destination);
            if self.contract.read {
                OwnershipScopeMutation::Batch(vec![
                    handoff,
                    OwnershipScopeMutation::SetReadRestriction {
                        binding_node_id: destination,
                    },
                ])
            } else {
                handoff
            }
        } else {
            temporary_binding(source, source, destination, self.contract.read)
        })
    }
}

impl WithInstruction {
    /// Enter the with scope and prepare its header acquisitions in written order.
    /// Do not evaluate the body's statements here. A pending binding prevents
    /// partial application of the entry batch.
    pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation> {
        let mut updates = Vec::new();
        updates.extend(self.body.scope_mutation());
        for binding in &self.bindings {
            updates.extend(binding.scope_mutation());
        }
        Some(OwnershipScopeMutation::Batch(updates))
    }
}

/// Formal value aliases are installed by invocation binding. Parameter passing
/// never uses the assignment scalar-copy convention. The new name and incoming
/// formal node provide distinct binding keys without inventing numerical owners.
macro_rules! parameter_scope_mutation {
    ($($component:ty),+ $(,)?) => {$(
        impl $component {
            /// Acquire the prepared formal input under its explicit qualifiers.
            /// Source/destination are active-invocation NodeId aliases; this method
            /// neither looks up a caller nor enters its callee body.
            pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation> {
                let (Some(source), Some(destination)) = (self.node_id, self.name.node_id) else {
                    return unresolved(self.node_id, self.span, "indexed formal input and local binding");
                };
                if self.contract.read {
                    return unresolved(Some(source), self.span, "saved owned-versus-constant origin of the read input");
                }
                Some(if self.contract.retain {
                    definitive_binding(source, source, destination)
                } else {
                    temporary_binding(source, source, destination, false)
                })
            }
        }
    )+};
}
parameter_scope_mutation!(WholeParameter, InferredParameter);

impl PartialParameter {
    /// A partial input already has its exact selected-region alias when entering
    /// the callable. It always retains restitution and cannot request retain.
    pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation> {
        let (Some(source), Some(destination)) = (self.node_id, self.name.node_id) else {
            return unresolved(
                self.node_id,
                self.span,
                "indexed partial formal input and binding",
            );
        };
        Some(temporary_binding(
            source,
            source,
            destination,
            self.contract.read,
        ))
    }
}

impl RangeAccessExpression {
    /// Reuse the one ordinary range call already built into this AST component.
    /// Do not rebuild its receiver/endpoints or emit a second range operation.
    pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation> {
        self.call.scope_mutation()
    }
}

impl SelfExpression {
    /// This occurrence denotes an existing receiver; using it does not itself
    /// change its owner. Acquiring/returning it is described by the enclosing node.
    pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation> {
        None
    }
}

impl BinaryExpression {
    /// Successful builtin operator typing gives an independent scalar result.
    /// Flow controls short-circuit evaluation; this delta runs when the result is
    /// established and does not execute either operand or change its ownership.
    pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation> {
        match self.node_id {
            Some(node) => Some(fresh_binding(node, node)),
            None => unresolved(None, self.span, "the indexed scalar result"),
        }
    }
}

impl UnaryExpression {
    /// The current unary forms are numeric negation, bit complement and logical
    /// negation. Successful typing establishes an independent scalar result.
    pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation> {
        match self.node_id {
            Some(node) => Some(fresh_binding(node, node)),
            None => unresolved(None, self.span, "the indexed scalar result"),
        }
    }
}

impl UnitExpression {
    /// Unit still has an ownership identity despite having no payload bytes.
    /// The delta creates its result identity without allocating physical storage.
    pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation> {
        match self.node_id {
            Some(node) => Some(fresh_binding(node, node)),
            None => unresolved(None, self.span, "the indexed unit result"),
        }
    }
}

impl AddressOfExpression {
    /// Address formation creates only its compiler/native result resource. It
    /// does not acquire or relocate the pointed-to value. Existing unchecked,
    /// provenance and source-access validation remain separate prerequisites.
    pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation> {
        match self.node_id {
            Some(node) => Some(fresh_binding(node, node)),
            None => unresolved(None, self.span, "the indexed address result"),
        }
    }
}

impl QuestionAction {
    /// This action describes an exit on a selected branch; it cannot settle an
    /// arbitrary scope before flow has established that branch and its survivors.
    pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation> {
        // The enclosing located suffix supplies the diagnostic/source identity.
        None
    }
}

impl QuestionSuffix {
    /// Keep a branch-exit request located at the actual suffix. The upper flow
    /// stage supplies its selected path and scope crossings before state updates.
    pub fn scope_mutation(&self) -> Option<OwnershipScopeMutation> {
        unresolved(
            self.node_id,
            self.span,
            "saved selected question branch, result and exit bindings",
        )
    }
}

#[cfg(test)]
mod tests;
