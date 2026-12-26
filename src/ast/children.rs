//! Direct-child enumeration used by Component and Program's node-path index.
//! This module is the authoritative list of which fields are AST children and in
//! what order. Adding a child-bearing field requires updating its macro invocation;
//! CST provenance, locations, flags and semantic metadata are never traversed as AST.
//!
//! ChildNodes flattens Rust Vec/Option/Box and transparent syntax enums into direct
//! component slots. It does not recursively flatten the language tree. The SINGLE
//! fast path avoids repeatedly summing/scanning a Vec whose elements each contribute
//! one node; mutable and immutable traversal must retain identical slot ordering.

use super::*;

/// Internal adapter for fields that contribute zero, one or multiple direct AST
/// children. This lets Component implementations enumerate optional/list/boxed
/// syntax uniformly without copying nodes. count/at/append must describe the same
/// sequence, since Program records paths with these indexes and revisits them later.
pub(super) trait ChildNodes {
    /// Whether this adapter always contributes exactly one direct component.
    /// Vec uses this guarantee for direct indexing; Option and the conditional
    /// QuestionAction payload cannot make that guarantee.
    const SINGLE: bool;
    /// Return the flattened width this field contributes to its parent's direct
    /// child sequence. This is not a recursive descendant count: an ordinary concrete
    /// component contributes one, absent optional syntax zero, and collections sum
    /// their contained direct-node widths.
    fn count(&self) -> usize;
    /// Borrow the existing child at a flattened field-relative index, or None.
    /// SINGLE components allow Vec to index directly; otherwise offsets are reduced
    /// by each element's width. No syntax, wrapper node or traversal buffer is allocated.
    fn at(&self, index: usize) -> Option<&dyn Component>;
    /// Borrow the same indexed concrete child mutably without cloning containers.
    /// Index interpretation matches at()/append order, which Program relies on to
    /// revisit its saved node paths after initial enumeration.
    fn at_mut(&mut self, index: usize) -> Option<&mut dyn Component>;
    /// Extend a caller-owned buffer with this field's existing direct children.
    /// Containers flatten only their structural wrappers; they do not recursively walk
    /// the children of each concrete AST node or include metadata/CST provenance.
    fn append<'a>(&'a self, nodes: &mut Vec<&'a dyn Component>);
    /// Append disjoint mutable views in precisely the immutable traversal order.
    /// This exposes children for indexing/resolution updates without itself changing
    /// their shape, node identities or containing scopes.
    fn append_mut<'a>(&'a mut self, nodes: &mut Vec<&'a mut dyn Component>);
}

/// Concatenate element child sequences in source order. SINGLE elements permit
/// constant-time indexed element selection; non-single wrappers require flattening
/// by their widths. Neither path adds a Vec node to the language AST.
impl<T: ChildNodes> ChildNodes for Vec<T> {
    /// Container/payload width depends on its contents; parent indexing must
    /// use count() rather than assume this Rust wrapper is one AST component.
    const SINGLE: bool = false;
    /// Return the flattened width this field contributes to its parent's direct
    /// child sequence. This is not a recursive descendant count: an ordinary concrete
    /// component contributes one, absent optional syntax zero, and collections sum
    /// their contained direct-node widths.
    fn count(&self) -> usize {
        if T::SINGLE {
            self.len()
        } else {
            self.iter().map(ChildNodes::count).sum()
        }
    }
    /// Borrow the existing child at a flattened field-relative index, or None.
    /// SINGLE components allow Vec to index directly; otherwise offsets are reduced
    /// by each element's width. No syntax, wrapper node or traversal buffer is allocated.
    fn at(&self, mut index: usize) -> Option<&dyn Component> {
        if T::SINGLE {
            return self.get(index)?.at(0);
        }
        for node in self {
            let count = node.count();
            if index < count {
                return node.at(index);
            }
            index -= count;
        }
        None
    }
    /// Borrow the same indexed concrete child mutably without cloning containers.
    /// Index interpretation matches at()/append order, which Program relies on to
    /// revisit its saved node paths after initial enumeration.
    fn at_mut(&mut self, mut index: usize) -> Option<&mut dyn Component> {
        if T::SINGLE {
            return self.get_mut(index)?.at_mut(0);
        }
        for node in self {
            let count = node.count();
            if index < count {
                return node.at_mut(index);
            }
            index -= count;
        }
        None
    }
    /// Extend a caller-owned buffer with this field's existing direct children.
    /// Containers flatten only their structural wrappers; they do not recursively walk
    /// the children of each concrete AST node or include metadata/CST provenance.
    fn append<'a>(&'a self, nodes: &mut Vec<&'a dyn Component>) {
        for node in self {
            node.append(nodes);
        }
    }
    /// Append disjoint mutable views in precisely the immutable traversal order.
    /// This exposes children for indexing/resolution updates without itself changing
    /// their shape, node identities or containing scopes.
    fn append_mut<'a>(&'a mut self, nodes: &mut Vec<&'a mut dyn Component>) {
        for node in self {
            node.append_mut(nodes);
        }
    }
}

/// Expose the inner sequence only when optional syntax is present. Absence has
/// width zero, not a placeholder component, so later child indexes naturally follow
/// the actual written tree.
impl<T: ChildNodes> ChildNodes for Option<T> {
    /// Container/payload width depends on its contents; parent indexing must
    /// use count() rather than assume this Rust wrapper is one AST component.
    const SINGLE: bool = false;
    /// Return the flattened width this field contributes to its parent's direct
    /// child sequence. This is not a recursive descendant count: an ordinary concrete
    /// component contributes one, absent optional syntax zero, and collections sum
    /// their contained direct-node widths.
    fn count(&self) -> usize {
        self.as_ref().map_or(0, ChildNodes::count)
    }
    /// Borrow the existing child at a flattened field-relative index, or None.
    /// SINGLE components allow Vec to index directly; otherwise offsets are reduced
    /// by each element's width. No syntax, wrapper node or traversal buffer is allocated.
    fn at(&self, index: usize) -> Option<&dyn Component> {
        self.as_ref()?.at(index)
    }
    /// Borrow the same indexed concrete child mutably without cloning containers.
    /// Index interpretation matches at()/append order, which Program relies on to
    /// revisit its saved node paths after initial enumeration.
    fn at_mut(&mut self, index: usize) -> Option<&mut dyn Component> {
        self.as_mut()?.at_mut(index)
    }
    /// Extend a caller-owned buffer with this field's existing direct children.
    /// Containers flatten only their structural wrappers; they do not recursively walk
    /// the children of each concrete AST node or include metadata/CST provenance.
    fn append<'a>(&'a self, nodes: &mut Vec<&'a dyn Component>) {
        if let Some(node) = self {
            node.append(nodes);
        }
    }
    /// Append disjoint mutable views in precisely the immutable traversal order.
    /// This exposes children for indexing/resolution updates without itself changing
    /// their shape, node identities or containing scopes.
    fn append_mut<'a>(&'a mut self, nodes: &mut Vec<&'a mut dyn Component>) {
        if let Some(node) = self {
            node.append_mut(nodes);
        }
    }
}

/// Make Rust allocation indirection transparent to AST traversal. Boxing breaks
/// recursive Rust type size but does not introduce a Corbo reference, additional
/// language component, lexical scope or occurrence ID.
impl<T: ChildNodes> ChildNodes for Box<T> {
    /// Boxing preserves the inner adapter's one-component guarantee.
    const SINGLE: bool = T::SINGLE;
    /// Return the flattened width this field contributes to its parent's direct
    /// child sequence. This is not a recursive descendant count: an ordinary concrete
    /// component contributes one, absent optional syntax zero, and collections sum
    /// their contained direct-node widths.
    fn count(&self) -> usize {
        self.as_ref().count()
    }
    /// Borrow the existing child at a flattened field-relative index, or None.
    /// SINGLE components allow Vec to index directly; otherwise offsets are reduced
    /// by each element's width. No syntax, wrapper node or traversal buffer is allocated.
    fn at(&self, index: usize) -> Option<&dyn Component> {
        self.as_ref().at(index)
    }
    /// Borrow the same indexed concrete child mutably without cloning containers.
    /// Index interpretation matches at()/append order, which Program relies on to
    /// revisit its saved node paths after initial enumeration.
    fn at_mut(&mut self, index: usize) -> Option<&mut dyn Component> {
        self.as_mut().at_mut(index)
    }
    /// Extend a caller-owned buffer with this field's existing direct children.
    /// Containers flatten only their structural wrappers; they do not recursively walk
    /// the children of each concrete AST node or include metadata/CST provenance.
    fn append<'a>(&'a self, nodes: &mut Vec<&'a dyn Component>) {
        self.as_ref().append(nodes);
    }
    /// Append disjoint mutable views in precisely the immutable traversal order.
    /// This exposes children for indexing/resolution updates without itself changing
    /// their shape, node identities or containing scopes.
    fn append_mut<'a>(&'a mut self, nodes: &mut Vec<&'a mut dyn Component>) {
        self.as_mut().append_mut(nodes);
    }
}

/// Expose only a conditional return payload as a child of a question suffix.
/// Propagate/break/continue actions contain no expression nodes, and the helper
/// enum itself has no independent component metadata. This prevents a return
/// payload from disappearing from indexing or being treated as an eager operand.
impl ChildNodes for QuestionAction {
    /// Container/payload width depends on its contents; parent indexing must
    /// use count() rather than assume this Rust wrapper is one AST component.
    const SINGLE: bool = false;
    /// Return the flattened width this field contributes to its parent's direct
    /// child sequence. This is not a recursive descendant count: an ordinary concrete
    /// component contributes one, absent optional syntax zero, and collections sum
    /// their contained direct-node widths.
    fn count(&self) -> usize {
        match self {
            Self::Return { value } => value.count(),
            _ => 0,
        }
    }
    /// Borrow the existing child at a flattened field-relative index, or None.
    /// SINGLE components allow Vec to index directly; otherwise offsets are reduced
    /// by each element's width. No syntax, wrapper node or traversal buffer is allocated.
    fn at(&self, index: usize) -> Option<&dyn Component> {
        match self {
            Self::Return { value } => value.at(index),
            _ => None,
        }
    }
    /// Borrow the same indexed concrete child mutably without cloning containers.
    /// Index interpretation matches at()/append order, which Program relies on to
    /// revisit its saved node paths after initial enumeration.
    fn at_mut(&mut self, index: usize) -> Option<&mut dyn Component> {
        match self {
            Self::Return { value } => value.at_mut(index),
            _ => None,
        }
    }
    /// Extend a caller-owned buffer with this field's existing direct children.
    /// Containers flatten only their structural wrappers; they do not recursively walk
    /// the children of each concrete AST node or include metadata/CST provenance.
    fn append<'a>(&'a self, nodes: &mut Vec<&'a dyn Component>) {
        if let Self::Return { value } = self {
            value.append(nodes);
        }
    }
    /// Append disjoint mutable views in precisely the immutable traversal order.
    /// This exposes children for indexing/resolution updates without itself changing
    /// their shape, node identities or containing scopes.
    fn append_mut<'a>(&'a mut self, nodes: &mut Vec<&'a mut dyn Component>) {
        if let Self::Return { value } = self {
            value.append_mut(nodes);
        }
    }
}

/// Implement Component from an explicit ordered list of child-bearing fields.
/// The generated immutable/mutable APIs share the same list, preserving Program
/// path identity. An empty list describes a leaf; provenance and primitive fields
/// are omitted deliberately rather than inspected reflectively.
macro_rules! component_children {
    ($component:ident { $($field:ident),* $(,)? }) => {
        // Require both inherent APIs on every registered component. Structural
        // traversal stays independent of ownership and memory planning.
        const _: fn(&$component) -> Option<OwnershipScopeMutation> = $component::scope_mutation;
        const _: fn(&$component) -> Option<MemoryScopeMutation> = $component::memory_scope_mutation;
        impl Component for $component {
            /// Expose the concrete node for downcasting through Component's object-safe API.
            /// The node stays in its original AST; downcasting performs no semantic type
            /// resolution and produces no additional occurrence identity.
            fn as_any(&self) -> &dyn std::any::Any { self }
            /// Locate one direct child by walking the declared fields' flattened widths.
            /// The field list in this macro invocation defines stable ordering. Indexed access
            /// avoids allocating the Vec returned by children() and returns None out of range.
            #[allow(unused_mut)]
            fn child(&self, mut index: usize) -> Option<&dyn Component> {
                $(let count = self.$field.count();
                if index < count { return self.$field.at(index); }
                index -= count;)*
                let _ = index;
                None
            }
            /// Mutably locate the child using the same declared field order and widths.
            /// Program's stored paths require this to agree with child()/children(); the method
            /// does not repair indices after an unrelated structural edit.
            #[allow(unused_mut)]
            fn child_mut(&mut self, mut index: usize) -> Option<&mut dyn Component> {
                $(let count = self.$field.count();
                if index < count { return self.$field.at_mut(index); }
                index -= count;)*
                let _ = index;
                None
            }
            /// Collect the declared child fields as existing concrete components in order.
            /// Only fields explicitly listed in component_children! participate. Primitive
            /// flags, raw native text and CST/identity metadata are intentionally not AST children.
            fn children(&self) -> Vec<&dyn Component> {
                #[allow(unused_mut)]
                let mut nodes = Vec::new();
                $(self.$field.append(&mut nodes);)*
                nodes
            }
            /// Collect exclusive views of those same direct children in the same order.
            /// The generated method does not assign IDs/scopes or descend recursively; it lets
            /// the responsible visitor do that work explicitly.
            fn children_mut(&mut self) -> Vec<&mut dyn Component> {
                #[allow(unused_mut)]
                let mut nodes = Vec::new();
                $(self.$field.append_mut(&mut nodes);)*
                nodes
            }
        }
    };
}

component_children!(BuiltinType {});
component_children!(NamedType { path });
component_children!(SelfType {});
component_children!(TupleType { elements });
component_children!(SequenceType { element });
component_children!(PartialType { base, fields });
component_children!(PartialFields { paths });
component_children!(FieldPath { segments });
component_children!(OwnershipContract {});
component_children!(PartialContract {});
component_children!(WholeParameter { name, ty, contract });
component_children!(PartialParameter { name, ty, contract });
component_children!(WholeSelfParameter { contract });
component_children!(PartialSelfParameter { contract, fields });
component_children!(InferredParameter { name, contract });
component_children!(IntegerLiteral {});
component_children!(FloatLiteral {});
component_children!(BooleanLiteral {});
component_children!(CharacterLiteral {});
component_children!(StringLiteral {});
component_children!(SizeLiteral {});
component_children!(NameExpression { path });
component_children!(TypeLayoutExpression { ty });
component_children!(SelfExpression {});
component_children!(UnaryExpression { operator, operand });
component_children!(UnaryOperator {});
component_children!(BinaryExpression {
    left,
    operator,
    right
});
component_children!(BinaryOperator {});
component_children!(CallExpression { callee, arguments });
component_children!(CallArgument { value });
component_children!(FieldAccessExpression {
    receiver,
    field,
    type_arguments
});
component_children!(IndexExpression { receiver, index });
component_children!(RangeAccessExpression { call });
component_children!(TupleExpression { elements });
component_children!(ClosureExpression { parameters, body });
component_children!(QuestionExpression { operand, suffix });
component_children!(QuestionSuffix { action });
component_children!(WildcardPattern {});
component_children!(BindingPattern { name });
component_children!(LiteralPattern { literal });
component_children!(NegativePattern { literal });
component_children!(VariantPattern { path, arguments });
component_children!(Identifier {});
component_children!(Path { segments });
component_children!(PathSegment {
    name,
    type_arguments
});
component_children!(SourceFile { items });
component_children!(Import { path });
component_children!(ImportPath { segments, group });
component_children!(ImportGroup { paths });
component_children!(FunctionDefinition { header, body });
component_children!(FunctionHeaderDefinition {
    name,
    annotations,
    parameters,
    return_type,
    return_annotation
});
component_children!(ConstructorDefinition {
    name,
    receiver,
    parameters,
    return_annotation,
    body
});
component_children!(MethodDefinition { header, body });
component_children!(MethodHeaderDefinition {
    name,
    annotations,
    receiver,
    parameters,
    return_type,
    return_annotation
});
component_children!(GenericTypeDeclaration { name, parameters });
component_children!(ConstantDefinition { header, value });
component_children!(ConstantHeader {
    name,
    ty,
    configurable
});
component_children!(NonSendQualifier {});
component_children!(ScopedQualifier {});
component_children!(ReadQualifier {});
component_children!(StructDefinition {
    name,
    annotations,
    scoped,
    not_send,
    read,
    members
});
component_children!(StructFieldDefinition { name, ty });
component_children!(EnumDefinition {
    annotations,
    scoped,
    not_send,
    read,
    declaration,
    variants
});
component_children!(EnumVariant {
    name,
    payload,
    question
});
component_children!(ConditionalPackageSection { condition, items });
component_children!(Block {
    annotations,
    statements,
    tail
});
component_children!(VariableDeclaration {
    binding,
    ty,
    operator,
    initializer
});
component_children!(TupleBinding { names });
component_children!(Assignment {
    target,
    operator,
    value
});
component_children!(AssignmentOperator {});
component_children!(PlaceExpression { base, projections });
component_children!(FieldProjection { name });
component_children!(IndexProjection { index });
component_children!(ExpressionStatement { expression });
component_children!(LetCondition { binding, call });
component_children!(IfInstruction {
    condition,
    body,
    otherwise
});
component_children!(WhileInstruction { condition, body });
component_children!(LoopInstruction { body });
component_children!(ForInstruction {
    binding,
    iterator,
    body
});
component_children!(RangeExpression { start, end });
component_children!(MatchInstruction { value, arms });
component_children!(MatchArm { pattern, body });
component_children!(BreakInstruction {});
component_children!(ContinueInstruction {});
component_children!(ReturnInstruction { value });
component_children!(YieldInstruction {});
component_children!(AwaitExpression { operand });
component_children!(WithInstruction { bindings, body });
component_children!(WholeWithBinding { target, contract });
component_children!(PartialWithBinding {
    target,
    contract,
    fields
});
component_children!(UncheckedInstruction { body });
component_children!(NativeInstruction { includes, parts });
component_children!(NativeText {});
component_children!(ConditionalSection {
    condition,
    statements
});
component_children!(DataStackAnnotation { regions });
component_children!(DataStackRegionSpec { value });
component_children!(AsyncPoolAnnotation { configurations });
component_children!(AsyncPoolConfiguration { ty, count });
component_children!(TypeAnnotation {
    declaration,
    restriction
});
component_children!(TypeRestriction { alternatives });
component_children!(FeatureTypeAnnotation {
    declaration,
    restriction,
    blocks
});
component_children!(FeatureTypeBlock { members });
component_children!(LockAnnotation {});
component_children!(LockOnAnnotation { target });
component_children!(FreePagesAnnotation {});
component_children!(ConfigurableAnnotation {});
component_children!(StackRegionAnnotation { max_size, count });
component_children!(ConditionalAnnotation { condition });
component_children!(SystemComparison {});
component_children!(SystemAndCondition { operands });
component_children!(SystemOrCondition { operands });
component_children!(OverrideAnnotation { overrides });
component_children!(OverrideEntry { target, value });
component_children!(QuestionVariantAnnotation {});

component_children!(AddressOfExpression { source });
component_children!(ValueOfExpression { ty, address });

component_children!(UnitType {});
component_children!(UnitExpression {});

component_children!(ReturnAnnotation { sources });

component_children!(ReturnSource { path, unique });
