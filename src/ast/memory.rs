//! Storage mutations describe this occurrence's own execution role. Flow
//! schedules child evaluations and scope exits. These methods never walk a
//! callable body, query Program or compute addresses from source spelling.
use super::*;
use crate::memory::{AllocationKind, MemoryInput, UnresolvedMemoryMutation};
use MemoryScopeMutation as Mutation;

fn pending(node: &impl Component, input: MemoryInput) -> Mutation {
    Mutation::Unresolved(UnresolvedMemoryMutation {
        node_id: node.node_id(),
        span: node.span(),
        input: if node.node_id().is_some() {
            input
        } else {
            MemoryInput::IndexedOccurrence
        },
    })
}

fn unindexed(node: &impl Component) -> Option<Mutation> {
    Some(pending(node, MemoryInput::IndexedOccurrence))
}

fn bind(binding_node_id: NodeId, value_node_id: NodeId) -> Mutation {
    Mutation::SetBinding {
        binding_node_id,
        value_node_id,
    }
}

/// Keep the same construction order for scalar storage, aggregates and
/// descriptors. An aggregate establishes its contents before it becomes live.
fn fresh(
    node: NodeId,
    kind: AllocationKind,
    source: Option<NodeId>,
    contents: Option<Mutation>,
) -> Mutation {
    let mut updates = Vec::with_capacity(3 + usize::from(contents.is_some()));
    updates.push(Mutation::Reserve {
        value_node_id: node,
        kind,
    });
    updates.extend(contents);
    updates.push(Mutation::SetInitialized {
        value_node_id: node,
        source_node_id: source,
    });
    updates.push(bind(node, node));
    Mutation::Batch(updates)
}

macro_rules! inert {
    ($($ty:ty),+ $(,)?) => {$(
        impl $ty {
            /// No direct storage change here. Child evaluations, configuration
            /// and selected control-flow edges retain their own effects.
            pub fn memory_scope_mutation(&self) -> Option<MemoryScopeMutation> { None }
        }
    )+};
}

// Definitions describe interfaces. Their declaration does not enter a body,
// reserve parameter space or construct the fields of a future instance.
inert!(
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
    ScopedQualifier,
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
    SizeLiteral,
    LayoutProperty,
    TypeLayoutExpression,
);

// Configuration is consumed by the allocation policy for the selected scope.
// The annotation itself never advances a cursor or commits backing pages.
inert!(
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

// Selectors and routing syntax do not enter every possible branch. A use of
// self already has a receiver. A call argument's storage comes from its value.
inert!(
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
    SelfExpression,
    QuestionAction,
);

macro_rules! fresh_result {
    ($($ty:ty),+ $(,)?) => {$(
        impl $ty {
            /// Describe storage for one evaluated result. Unit keeps its own
            /// identity and a string literal creates only its descriptor here.
            pub fn memory_scope_mutation(&self) -> Option<MemoryScopeMutation> {
                let Some(id) = self.node_id else { return unindexed(self) };
                Some(fresh(id, AllocationKind::Create, None, None))
            }
        }
    )+};
}

fresh_result!(
    IntegerLiteral,
    FloatLiteral,
    BooleanLiteral,
    CharacterLiteral,
    StringLiteral,
    BinaryExpression,
    UnaryExpression,
    UnitExpression,
    AddressOfExpression,
);

macro_rules! needs {
    ($($ty:ty => $input:expr),+ $(,)?) => {$(
        impl $ty {
            /// Preserve the occurrence and the concrete missing fact. Flow
            /// must supply it before the enclosing batch can change storage.
            pub fn memory_scope_mutation(&self) -> Option<MemoryScopeMutation> {
                Some(pending(self, $input))
            }
        }
    )+};
}

needs!(
    NameExpression => MemoryInput::ValueOrigin,
    TupleBinding => MemoryInput::TupleBindings,
    FieldAccessExpression => MemoryInput::Selection,
    IndexExpression => MemoryInput::Selection,
    PartialWithBinding => MemoryInput::Selection,
    WholeSelfParameter => MemoryInput::Receiver,
    PartialSelfParameter => MemoryInput::Receiver,
    LetCondition => MemoryInput::SelectedPayload,
    BindingPattern => MemoryInput::SelectedPayload,
    VariantPattern => MemoryInput::SelectedPayload,
    ForInstruction => MemoryInput::IterationBinding,
    QuestionExpression => MemoryInput::Question,
    QuestionSuffix => MemoryInput::Question,
    AwaitExpression => MemoryInput::Suspension,
    YieldInstruction => MemoryInput::Suspension,
    ValueOfExpression => MemoryInput::NativeAccess,
    NativeInstruction => MemoryInput::NativeAccess,
    ExpressionStatement => MemoryInput::TemporaryEnd,
    BreakInstruction => MemoryInput::Exit { value: None },
    ContinueInstruction => MemoryInput::Exit { value: None },
);

impl Block {
    /// Entry saves the current cursor. Only flow knows which exit is taken.
    pub fn memory_scope_mutation(&self) -> Option<MemoryScopeMutation> {
        let Some(scope_node_id) = self.node_id else {
            return unindexed(self);
        };
        Some(Mutation::EnterScope { scope_node_id })
    }
}

impl VariableDeclaration {
    /// A declaration can attach storage already prepared by the initializer.
    /// Only known scalar copies and materializations need an independent value.
    pub fn memory_scope_mutation(&self) -> Option<MemoryScopeMutation> {
        let (Some(_), Some(source), Some(destination)) = (
            self.node_id,
            self.initializer.node_id(),
            self.binding.node_id(),
        ) else {
            return unindexed(self);
        };
        if let Binding::Tuple(_) = &self.binding {
            return Some(pending(self, MemoryInput::TupleBindings));
        }
        Some(match self.operator.kind {
            AssignmentOperatorKind::Temporary => bind(destination, source),
            AssignmentOperatorKind::Assign => match &self.initializer {
                expr if expr.is_fresh_scalar() => {
                    fresh(destination, AllocationKind::Copy, Some(source), None)
                }
                Expression::TypeLayout(_) => {
                    fresh(destination, AllocationKind::Materialize, Some(source), None)
                }
                Expression::Literal(Literal::String(_))
                | Expression::Unit(_)
                | Expression::Tuple(_)
                | Expression::Closure(_) => bind(destination, source),
                _ => pending(
                    self,
                    MemoryInput::Rhs {
                        source,
                        destination,
                    },
                ),
            },
            _ => pending(self, MemoryInput::InitializationOperator),
        })
    }
}

impl Assignment {
    /// An existing scalar write keeps its address. Even a literal can also be
    /// the first initialization of a field, so plain '=' needs destination facts.
    pub fn memory_scope_mutation(&self) -> Option<MemoryScopeMutation> {
        let (Some(_), Some(source), Some(destination)) =
            (self.node_id, self.value.node_id(), self.target.node_id)
        else {
            return unindexed(self);
        };
        match self.operator.kind {
            AssignmentOperatorKind::Temporary => Some(bind(destination, source)),
            AssignmentOperatorKind::Assign
                if self.value.is_fresh_scalar()
                    || matches!(self.value, Expression::TypeLayout(_)) =>
            {
                Some(pending(
                    self,
                    MemoryInput::Destination {
                        source,
                        destination,
                    },
                ))
            }
            AssignmentOperatorKind::Assign => Some(pending(
                self,
                MemoryInput::Rhs {
                    source,
                    destination,
                },
            )),
            _ => None,
        }
    }
}

impl CallExpression {
    /// Preserve the call occurrence separately from the callee expression.
    /// The saved call binding supplies the actual return and construction sites.
    pub fn memory_scope_mutation(&self) -> Option<MemoryScopeMutation> {
        let Some(callee) = self.callee.node_id() else {
            return unindexed(self);
        };
        Some(pending(self, MemoryInput::Call { callee }))
    }
}

impl RangeAccessExpression {
    /// Both spellings share one invocation. Do not allocate a second result.
    pub fn memory_scope_mutation(&self) -> Option<MemoryScopeMutation> {
        self.call.memory_scope_mutation()
    }
}

impl ReturnInstruction {
    /// A result can survive this scope. Keep its evaluated source for the
    /// validated exit instead of emitting an unconditional pop or release.
    pub fn memory_scope_mutation(&self) -> Option<MemoryScopeMutation> {
        let value = match &self.value {
            None => None,
            Some(expr) => {
                let Some(id) = expr.node_id() else {
                    return unindexed(self);
                };
                Some(id)
            }
        };
        Some(pending(self, MemoryInput::Exit { value }))
    }
}

macro_rules! aggregate {
    ($($ty:ty => $input:expr),+ $(,)?) => {$(
        impl $ty {
            /// The result is fresh, but its storage relationships must be
            /// resolved before initialization can complete.
            pub fn memory_scope_mutation(&self) -> Option<MemoryScopeMutation> {
                let Some(id) = self.node_id else { return unindexed(self) };
                Some(fresh(id, AllocationKind::Create, None, Some(pending(self, $input))))
            }
        }
    )+};
}

aggregate!(TupleExpression => MemoryInput::Components, ClosureExpression => MemoryInput::Captures);

macro_rules! parameter {
    ($($ty:ty),+ $(,)?) => {$(
        impl $ty {
            /// The formal input already names the caller's selected storage.
            /// A read parameter can instead designate an immutable constant.
            pub fn memory_scope_mutation(&self) -> Option<MemoryScopeMutation> {
                let (Some(source), Some(destination)) = (self.node_id, self.name.node_id)
                else { return unindexed(self) };
                Some(if self.contract.read {
                    pending(self, MemoryInput::ValueOrigin)
                } else {
                    bind(destination, source)
                })
            }
        }
    )+};
}

parameter!(WholeParameter, InferredParameter);

impl PartialParameter {
    /// The invocation already supplies the exact selected regions, including
    /// holes. A read restriction on a partial does not erase those bounds.
    pub fn memory_scope_mutation(&self) -> Option<MemoryScopeMutation> {
        let (Some(source), Some(destination)) = (self.node_id, self.name.node_id) else {
            return unindexed(self);
        };
        Some(bind(destination, source))
    }
}

impl WholeWithBinding {
    /// Temporary and retained acquisitions both preserve the storage identity.
    pub fn memory_scope_mutation(&self) -> Option<MemoryScopeMutation> {
        let (Some(source), Some(destination)) = (self.target.node_id(), self.node_id) else {
            return unindexed(self);
        };
        Some(
            if self.contract.read && matches!(self.target, OwnershipTarget::Name(_)) {
                pending(self, MemoryInput::ValueOrigin)
            } else {
                bind(destination, source)
            },
        )
    }
}

impl WithInstruction {
    /// The scope and header form one entry. Body statements are evaluated later.
    pub fn memory_scope_mutation(&self) -> Option<MemoryScopeMutation> {
        if self.node_id.is_none() {
            return unindexed(self);
        }
        let mut batch = Vec::with_capacity(self.bindings.len() + 1);
        batch.extend(self.body.memory_scope_mutation());
        batch.extend(
            self.bindings
                .iter()
                .filter_map(WithBinding::memory_scope_mutation),
        );
        Some(Mutation::Batch(batch))
    }
}

#[cfg(test)]
mod tests;
