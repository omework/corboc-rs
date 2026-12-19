use super::*;

pub(super) trait ChildNodes {
    /// True for a component or a transparent enum wrapper containing one node.
    const SINGLE: bool;
    fn count(&self) -> usize;
    fn at(&self, index: usize) -> Option<&dyn Component>;
    fn at_mut(&mut self, index: usize) -> Option<&mut dyn Component>;
    fn append<'a>(&'a self, nodes: &mut Vec<&'a dyn Component>);
    fn append_mut<'a>(&'a mut self, nodes: &mut Vec<&'a mut dyn Component>);
}

impl<T: ChildNodes> ChildNodes for Vec<T> {
    const SINGLE: bool = false;
    fn count(&self) -> usize {
        if T::SINGLE {
            self.len()
        } else {
            self.iter().map(ChildNodes::count).sum()
        }
    }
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
    fn append<'a>(&'a self, nodes: &mut Vec<&'a dyn Component>) {
        for node in self {
            node.append(nodes);
        }
    }
    fn append_mut<'a>(&'a mut self, nodes: &mut Vec<&'a mut dyn Component>) {
        for node in self {
            node.append_mut(nodes);
        }
    }
}

impl<T: ChildNodes> ChildNodes for Option<T> {
    const SINGLE: bool = false;
    fn count(&self) -> usize {
        self.as_ref().map_or(0, ChildNodes::count)
    }
    fn at(&self, index: usize) -> Option<&dyn Component> {
        self.as_ref()?.at(index)
    }
    fn at_mut(&mut self, index: usize) -> Option<&mut dyn Component> {
        self.as_mut()?.at_mut(index)
    }
    fn append<'a>(&'a self, nodes: &mut Vec<&'a dyn Component>) {
        if let Some(node) = self {
            node.append(nodes);
        }
    }
    fn append_mut<'a>(&'a mut self, nodes: &mut Vec<&'a mut dyn Component>) {
        if let Some(node) = self {
            node.append_mut(nodes);
        }
    }
}

impl<T: ChildNodes> ChildNodes for Box<T> {
    const SINGLE: bool = T::SINGLE;
    fn count(&self) -> usize {
        self.as_ref().count()
    }
    fn at(&self, index: usize) -> Option<&dyn Component> {
        self.as_ref().at(index)
    }
    fn at_mut(&mut self, index: usize) -> Option<&mut dyn Component> {
        self.as_mut().at_mut(index)
    }
    fn append<'a>(&'a self, nodes: &mut Vec<&'a dyn Component>) {
        self.as_ref().append(nodes);
    }
    fn append_mut<'a>(&'a mut self, nodes: &mut Vec<&'a mut dyn Component>) {
        self.as_mut().append_mut(nodes);
    }
}

impl ChildNodes for QuestionAction {
    const SINGLE: bool = false;
    fn count(&self) -> usize {
        match self {
            Self::Return { value } => value.count(),
            _ => 0,
        }
    }
    fn at(&self, index: usize) -> Option<&dyn Component> {
        match self {
            Self::Return { value } => value.at(index),
            _ => None,
        }
    }
    fn at_mut(&mut self, index: usize) -> Option<&mut dyn Component> {
        match self {
            Self::Return { value } => value.at_mut(index),
            _ => None,
        }
    }
    fn append<'a>(&'a self, nodes: &mut Vec<&'a dyn Component>) {
        if let Self::Return { value } = self {
            value.append(nodes);
        }
    }
    fn append_mut<'a>(&'a mut self, nodes: &mut Vec<&'a mut dyn Component>) {
        if let Self::Return { value } = self {
            value.append_mut(nodes);
        }
    }
}

macro_rules! component_children {
    ($component:ident { $($field:ident),* $(,)? }) => {
        impl Component for $component {
            fn as_any(&self) -> &dyn std::any::Any { self }
            #[allow(unused_mut)]
            fn child(&self, mut index: usize) -> Option<&dyn Component> {
                $(let count = self.$field.count();
                if index < count { return self.$field.at(index); }
                index -= count;)*
                let _ = index;
                None
            }
            #[allow(unused_mut)]
            fn child_mut(&mut self, mut index: usize) -> Option<&mut dyn Component> {
                $(let count = self.$field.count();
                if index < count { return self.$field.at_mut(index); }
                index -= count;)*
                let _ = index;
                None
            }
            fn children(&self) -> Vec<&dyn Component> {
                #[allow(unused_mut)]
                let mut nodes = Vec::new();
                $(self.$field.append(&mut nodes);)*
                nodes
            }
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
    return_type
});
component_children!(ConstructorDefinition {
    name,
    receiver,
    parameters,
    body
});
component_children!(MethodDefinition { header, body });
component_children!(MethodHeaderDefinition {
    name,
    annotations,
    receiver,
    parameters,
    return_type
});
component_children!(GenericTypeDeclaration { name, parameters });
component_children!(ConstantDefinition { header, value });
component_children!(ConstantHeader {
    name,
    ty,
    configurable
});
component_children!(NonSendQualifier {});
component_children!(ReadQualifier {});
component_children!(StructDefinition {
    name,
    annotations,
    not_send,
    read,
    members
});
component_children!(StructFieldDefinition { name, ty });
component_children!(EnumDefinition {
    annotations,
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
