use super::*;
use crate::types::{FunctionSignature, SignatureTable, Type, TypeId, TypeInfo, TypeTable};

impl Program {
    pub fn error_representation(&self) -> Option<&crate::types::GeneratedErrorEnum> {
        Some(self.error_sets()?.representation())
    }
    /// Saved error domains only; no inference is run by this accessor.
    pub fn error_sets(&self) -> Option<&crate::types::ErrorSets> {
        self.typing.error_sets()
    }
    pub(crate) fn install_error_sets(&mut self, sets: crate::types::ErrorSets) {
        self.typing.install_error_sets(sets);
        self.ownership = None;
        self.execution = None;
        self.memory = None;
        self.constants = None;
        self.backend = None;
    }
    pub fn send_types(&self) -> &crate::types::SendTable {
        self.typing.send_types()
    }
    pub(crate) fn install_send_types(&mut self, types: TypeTable, send: crate::types::SendTable) {
        self.typing.install_send_types(types, send);
    }
    /// The compilation's owned type-analysis resource. Reading it runs no pass.
    pub fn typing(&self) -> &TypeInfo {
        &self.typing
    }
    pub fn types(&self) -> &TypeTable {
        self.typing.types()
    }
    pub fn node_types(&self) -> &HashMap<NodeId, TypeId> {
        self.typing.node_types()
    }
    pub fn type_of(&self, node: NodeId) -> Option<TypeId> {
        self.typing.type_of(node)
    }
    pub fn resolved_type(&self, node: NodeId) -> Option<&Type> {
        self.typing.resolved_type(node)
    }
    pub fn symbol_types(&self) -> &HashMap<SymbolId, TypeId> {
        self.typing.symbol_types()
    }
    pub fn type_of_symbol(&self, symbol: SymbolId) -> Option<TypeId> {
        self.typing.type_of_symbol(symbol)
    }
    pub fn signatures(&self) -> &SignatureTable {
        self.typing.signatures()
    }
    pub fn function_return_type(&self, symbol: SymbolId) -> Option<TypeId> {
        self.typing.function_return_type(symbol)
    }
    pub fn signature(&self, symbol: SymbolId) -> Option<&FunctionSignature> {
        self.typing.signature(symbol)
    }
    pub fn constructor_of(&self, node: NodeId) -> Option<&crate::types::ConstructorSignature> {
        self.signatures().constructor_at(node)
    }
    pub fn signature_of(&self, node: NodeId) -> Option<&FunctionSignature> {
        self.typing
            .signature_at(node)
            .or_else(|| self.typing.signature(self.symbol_of(node)?))
    }
    pub fn has_declaration_types(&self) -> bool {
        self.typing.has_declaration_types()
    }
    pub fn generics(&self) -> &crate::types::GenericTable {
        self.typing.generics()
    }
    pub fn has_generic_types(&self) -> bool {
        self.typing.has_generic_types()
    }
    pub fn field_resolutions(&self) -> &crate::types::FieldResolutionTable {
        self.typing.field_resolutions()
    }
    pub fn has_partial_types(&self) -> bool {
        self.typing.has_partial_types()
    }
    pub fn features(&self) -> &crate::types::FeatureTable {
        self.typing.features()
    }
    pub fn has_feature_checks(&self) -> bool {
        self.typing.has_feature_checks()
    }
    pub fn has_deferred_features(&self) -> bool {
        self.typing.has_deferred_features()
    }
    pub fn expression_types(&self) -> &crate::types::ExpressionTypeTable {
        self.typing.expression_types()
    }
    pub fn has_expression_types(&self) -> bool {
        self.typing.has_expression_types()
    }
    pub fn has_deferred_expressions(&self) -> bool {
        self.typing.has_deferred_expressions()
    }
    pub fn operator_types(&self) -> &crate::types::OperatorTypeTable {
        self.typing.operator_types()
    }
    pub fn has_operator_types(&self) -> bool {
        self.typing.has_operator_types()
    }
    pub fn has_deferred_operators(&self) -> bool {
        self.typing.has_deferred_operators()
    }
    pub fn has_type_resolution(&self) -> bool {
        self.typing.is_complete()
    }
    pub(crate) fn mark_type_resolution_complete(&mut self) {
        self.typing.mark_complete();
    }
    pub fn body_types(&self) -> &crate::body_typer::BodyTable {
        self.typing.body_types()
    }
    pub fn has_body_types(&self) -> bool {
        self.typing.has_body_types()
    }
    pub(crate) fn install_body_types(
        &mut self,
        types: crate::types::TypeTable,
        bodies: crate::body_typer::BodyTable,
    ) {
        self.typing.install_body_types(types, bodies);
    }
    pub fn numeric_values(&self) -> &crate::numeric_validator::NumericTable {
        self.typing.numeric_values()
    }
    pub fn has_numeric_values(&self) -> bool {
        self.typing.has_numeric_values()
    }
    pub(crate) fn install_numeric_values(
        &mut self,
        values: crate::numeric_validator::NumericTable,
    ) {
        self.typing.install_numeric_values(values);
    }
    pub fn value_types(&self) -> &crate::types::ValueTable {
        self.typing.value_types()
    }
    pub fn has_value_types(&self) -> bool {
        self.typing.has_value_types()
    }
    pub(crate) fn install_value_types(
        &mut self,
        types: crate::types::TypeTable,
        expressions: crate::types::ExpressionTypeTable,
        operators: crate::types::OperatorTypeTable,
        members: crate::types::MemberTable,
        callables: crate::types::CallableTable,
        calls: crate::types::CallTable,
        values: crate::types::ValueTable,
    ) {
        self.typing.install_value_types(
            types,
            expressions,
            operators,
            members,
            callables,
            calls,
            values,
        );
    }
    pub fn call_types(&self) -> &crate::types::CallTable {
        self.typing.call_types()
    }
    pub fn has_call_types(&self) -> bool {
        self.typing.has_call_types()
    }
    pub fn has_deferred_calls(&self) -> bool {
        self.typing.has_deferred_calls()
    }
    pub(crate) fn install_call_types(
        &mut self,
        types: crate::types::TypeTable,
        expressions: crate::types::ExpressionTypeTable,
        operators: crate::types::OperatorTypeTable,
        members: crate::types::MemberTable,
        callables: crate::types::CallableTable,
        calls: crate::types::CallTable,
    ) {
        self.typing
            .install_call_types(types, expressions, operators, members, callables, calls);
    }
    pub fn callable_types(&self) -> &crate::types::CallableTable {
        self.typing.callable_types()
    }
    pub fn has_callable_types(&self) -> bool {
        self.typing.has_callable_types()
    }
    pub fn has_deferred_callables(&self) -> bool {
        self.typing.has_deferred_callables()
    }
    pub fn member_types(&self) -> &crate::types::MemberTable {
        self.typing.member_types()
    }
    pub fn has_member_types(&self) -> bool {
        self.typing.has_member_types()
    }
    pub fn has_deferred_members(&self) -> bool {
        self.typing.has_deferred_members()
    }
    pub fn member_symbol(&self, node: NodeId) -> Option<SymbolId> {
        Some(self.typing.member_types().get(node)?.symbol)
    }
    pub fn field_symbol(&self, node: NodeId, base: TypeId) -> Option<SymbolId> {
        self.typing.field_symbol(node, base)
    }
    pub fn resolved_field_declaration(&self, node: NodeId, base: TypeId) -> Option<&dyn Component> {
        self.declaration(self.field_symbol(node, base)?)
    }

    /// Validates declaration links and interns a description without deriving it
    /// from syntax, resolving names, or checking generic arity/substitution.
    pub fn intern_type(&mut self, ty: Type) -> Result<TypeId, ProgramError> {
        match &ty {
            Type::Callable(callable) | Type::Future(callable) => {
                if self.node(callable.declaration).is_none() {
                    return Err(ProgramError::InvalidNode(callable.declaration));
                }
                for &symbol in &callable.generic_parameters {
                    self.check_type_symbol(symbol, SymbolKind::TypeParameter)?;
                }
                for &(symbol, _) in &callable.arguments {
                    self.check_type_symbol(symbol, SymbolKind::TypeParameter)?;
                }
                for (_, partial) in &callable.partial_parameters {
                    if self.node(partial.node_id).is_none() {
                        return Err(ProgramError::InvalidNode(partial.node_id));
                    }
                    if self.node(partial.fields).is_none() {
                        return Err(ProgramError::InvalidNode(partial.fields));
                    }
                }
            }
            Type::Struct { symbol, .. } => self.check_type_symbol(*symbol, SymbolKind::Struct)?,
            Type::Enum { symbol, .. } => self.check_type_symbol(*symbol, SymbolKind::Enum)?,
            Type::Parameter { symbol, .. } => {
                self.check_type_symbol(*symbol, SymbolKind::TypeParameter)?
            }
            Type::Partial { fields, .. } => {
                for path in fields {
                    for &field in &path.fields {
                        self.check_type_symbol(field, SymbolKind::Field)?;
                    }
                }
            }
            _ => {}
        }
        Ok(self.typing.intern_type(ty)?)
    }

    /// Attaches an already-built type to an existing AST node. Does not mutate
    /// the AST or its name-resolution results. Reassignment replaces the link.
    pub fn assign_type(&mut self, node: NodeId, ty: TypeId) -> Result<(), ProgramError> {
        if self.nodes.get(node.index()).is_none() {
            return Err(ProgramError::InvalidNode(node));
        }
        Ok(self.typing.assign_type(node, ty)?)
    }

    fn check_type_symbol(
        &self,
        symbol: SymbolId,
        expected: SymbolKind,
    ) -> Result<(), ProgramError> {
        let target = self
            .symbols
            .symbol(symbol)
            .ok_or(ProgramError::InvalidSymbol(symbol))?;
        if target.kind != expected {
            return Err(ProgramError::TypeSymbolKindMismatch {
                symbol,
                expected,
                actual: target.kind,
            });
        }
        Ok(())
    }

    pub(super) fn clear_types(&mut self) {
        self.memory = None;
        self.typing.clear();
    }
    pub(crate) fn install_declaration_types(
        &mut self,
        types: TypeTable,
        nodes: HashMap<NodeId, TypeId>,
        symbols: HashMap<SymbolId, TypeId>,
        signatures: SignatureTable,
    ) {
        self.typing
            .install_declaration_types(types, nodes, symbols, signatures);
    }
    pub(crate) fn install_generic_types(
        &mut self,
        types: TypeTable,
        generics: crate::types::GenericTable,
    ) {
        self.typing.install_generic_types(types, generics);
    }
    pub(crate) fn install_partial_types(
        &mut self,
        types: TypeTable,
        nodes: HashMap<NodeId, TypeId>,
        symbols: HashMap<SymbolId, TypeId>,
        signatures: SignatureTable,
        generics: crate::types::GenericTable,
        fields: crate::types::FieldResolutionTable,
    ) {
        self.typing
            .install_partial_types(types, nodes, symbols, signatures, generics, fields);
    }
    pub(crate) fn install_features(
        &mut self,
        types: TypeTable,
        features: crate::types::FeatureTable,
    ) {
        self.typing.install_features(types, features);
    }
    pub(crate) fn expression_inputs(&self) -> (HashMap<NodeId, TypeId>, HashMap<SymbolId, TypeId>) {
        self.typing.expression_inputs()
    }
    pub(crate) fn install_expression_types(
        &mut self,
        types: TypeTable,
        expressions: crate::types::ExpressionTypeTable,
    ) {
        self.typing.install_expression_types(types, expressions);
    }
    pub(crate) fn install_operator_types(
        &mut self,
        types: TypeTable,
        expressions: crate::types::ExpressionTypeTable,
        operators: crate::types::OperatorTypeTable,
    ) {
        self.typing
            .install_operator_types(types, expressions, operators);
    }
    pub(crate) fn install_member_types(
        &mut self,
        types: TypeTable,
        expressions: crate::types::ExpressionTypeTable,
        operators: crate::types::OperatorTypeTable,
        members: crate::types::MemberTable,
    ) {
        self.typing
            .install_member_types(types, expressions, operators, members);
    }
    pub(crate) fn install_callable_types(
        &mut self,
        types: TypeTable,
        expressions: crate::types::ExpressionTypeTable,
        operators: crate::types::OperatorTypeTable,
        members: crate::types::MemberTable,
        callables: crate::types::CallableTable,
    ) {
        self.typing
            .install_callable_types(types, expressions, operators, members, callables);
    }
}
