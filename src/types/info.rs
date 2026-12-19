//! Owned semantic type resources. This stores results and controls their
//! invalidation; it performs no parsing, name resolution or analysis passes.
use super::{
    ExpressionTypeTable, FeatureTable, FieldResolutionTable, FunctionSignature, GenericTable,
    OperatorTypeTable, SignatureTable, Type, TypeId, TypeTable, TypeTableError,
};
use crate::{ast::NodeId, symbol::SymbolId};
use std::collections::HashMap;

/// Type-analysis resources for one compilation, owned by Program. IDs refer to
/// that Program's existing AST and symbols. Accessors read already-built data.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TypeInfo {
    error_sets: Option<super::ErrorSets>,
    send: super::SendTable,
    generation: std::sync::Arc<()>,
    complete: bool,
    bodies: crate::body_typer::BodyTable,
    numeric: crate::numeric_validator::NumericTable,
    values: super::ValueTable,
    calls: super::CallTable,
    calls_complete: bool,
    callables: super::CallableTable,
    callables_complete: bool,
    members: super::MemberTable,
    members_complete: bool,
    types: TypeTable,
    node_types: HashMap<NodeId, TypeId>,
    symbol_types: HashMap<SymbolId, TypeId>,
    signatures: SignatureTable,
    declaration_types_complete: bool,
    generics: GenericTable,
    generics_complete: bool,
    field_resolutions: FieldResolutionTable,
    partial_types_complete: bool,
    features: FeatureTable,
    features_complete: bool,
    expressions: ExpressionTypeTable,
    expressions_complete: bool,
    operators: OperatorTypeTable,
    operators_complete: bool,
}
impl TypeInfo {
    pub fn error_sets(&self) -> Option<&super::ErrorSets> {
        self.error_sets.as_ref()
    }
    pub(crate) fn install_error_sets(&mut self, sets: super::ErrorSets) {
        self.error_sets = Some(sets);
        self.generation = std::sync::Arc::new(());
    }
    pub fn send_types(&self) -> &super::SendTable {
        &self.send
    }
    pub(crate) fn install_send_types(&mut self, types: TypeTable, send: super::SendTable) {
        self.install_type_extension(types);
        self.send = send;
        self.complete = false;
        self.generation = std::sync::Arc::new(());
    }
    pub(crate) fn generation(&self) -> &std::sync::Arc<()> {
        &self.generation
    }

    /// Append-only type-data extension produced by a later pass. Existing type
    /// identities and previously validated type bindings must remain unchanged.
    pub(crate) fn install_type_extension(&mut self, types: TypeTable) {
        assert!(self.types.iter().all(|(id, ty)| types.get(id) == Some(ty)));
        if self.types.len() != types.len() {
            self.generation = std::sync::Arc::new(());
            self.types = types;
        }
    }
    pub fn new() -> Self {
        Self::default()
    }
    pub fn is_complete(&self) -> bool {
        self.complete
    }
    pub(crate) fn mark_complete(&mut self) {
        assert!(
            self.send.is_complete(),
            "send contracts must be validated before type completion"
        );
        self.complete = true;
    }
    pub fn body_types(&self) -> &crate::body_typer::BodyTable {
        &self.bodies
    }
    pub fn has_body_types(&self) -> bool {
        self.bodies.complete
    }
    pub(crate) fn install_body_types(
        &mut self,
        types: TypeTable,
        bodies: crate::body_typer::BodyTable,
    ) {
        self.error_sets = None;
        self.types = types;
        self.bodies = bodies;
        self.send = super::SendTable::default();
        self.complete = false;
        self.generation = std::sync::Arc::new(());
    }
    pub fn numeric_values(&self) -> &crate::numeric_validator::NumericTable {
        &self.numeric
    }
    pub fn has_numeric_values(&self) -> bool {
        self.numeric.complete
    }
    pub(crate) fn install_numeric_values(
        &mut self,
        values: crate::numeric_validator::NumericTable,
    ) {
        self.error_sets = None;
        self.numeric = values;
        self.bodies = crate::body_typer::BodyTable::default();
        self.send = super::SendTable::default();
        self.complete = false;
        self.generation = std::sync::Arc::new(());
    }
    pub fn value_types(&self) -> &super::ValueTable {
        &self.values
    }
    pub fn has_value_types(&self) -> bool {
        self.values.complete
    }
    pub fn call_types(&self) -> &super::CallTable {
        &self.calls
    }
    pub fn has_call_types(&self) -> bool {
        self.calls_complete
    }
    pub fn has_deferred_calls(&self) -> bool {
        self.calls.deferred().next().is_some()
    }
    pub fn callable_types(&self) -> &super::CallableTable {
        &self.callables
    }
    pub fn has_callable_types(&self) -> bool {
        self.callables_complete
    }
    pub fn has_deferred_callables(&self) -> bool {
        self.callables.deferred().next().is_some()
    }
    pub fn member_types(&self) -> &super::MemberTable {
        &self.members
    }
    pub fn has_member_types(&self) -> bool {
        self.members_complete
    }
    pub fn has_deferred_members(&self) -> bool {
        self.members.deferred().next().is_some()
    }
    pub fn types(&self) -> &TypeTable {
        &self.types
    }
    pub fn node_types(&self) -> &HashMap<NodeId, TypeId> {
        &self.node_types
    }
    pub fn type_of(&self, node: NodeId) -> Option<TypeId> {
        self.node_types.get(&node).copied()
    }
    pub fn resolved_type(&self, node: NodeId) -> Option<&Type> {
        self.types.get(self.type_of(node)?)
    }
    pub fn symbol_types(&self) -> &HashMap<SymbolId, TypeId> {
        &self.symbol_types
    }
    pub fn type_of_symbol(&self, symbol: SymbolId) -> Option<TypeId> {
        self.symbol_types.get(&symbol).copied()
    }
    pub fn signatures(&self) -> &SignatureTable {
        &self.signatures
    }
    pub fn function_return_type(&self, symbol: SymbolId) -> Option<TypeId> {
        self.signatures.return_type(symbol)
    }
    pub fn signature(&self, symbol: SymbolId) -> Option<&FunctionSignature> {
        self.signatures.function(symbol)
    }
    pub fn signature_at(&self, node: NodeId) -> Option<&FunctionSignature> {
        self.signatures.function_at(node)
    }
    pub fn has_declaration_types(&self) -> bool {
        self.declaration_types_complete
    }
    pub fn generics(&self) -> &GenericTable {
        &self.generics
    }
    pub fn has_generic_types(&self) -> bool {
        self.generics_complete
    }
    pub fn field_resolutions(&self) -> &FieldResolutionTable {
        &self.field_resolutions
    }
    pub fn has_partial_types(&self) -> bool {
        self.partial_types_complete
    }
    pub fn features(&self) -> &FeatureTable {
        &self.features
    }
    pub fn has_feature_checks(&self) -> bool {
        self.features_complete
    }
    pub fn has_deferred_features(&self) -> bool {
        self.features.deferred().next().is_some()
    }
    pub fn expression_types(&self) -> &ExpressionTypeTable {
        &self.expressions
    }
    pub fn has_expression_types(&self) -> bool {
        self.expressions_complete
    }
    pub fn has_deferred_expressions(&self) -> bool {
        self.expressions.deferred().next().is_some()
    }
    pub fn operator_types(&self) -> &OperatorTypeTable {
        &self.operators
    }
    pub fn has_operator_types(&self) -> bool {
        self.operators_complete
    }
    pub fn has_deferred_operators(&self) -> bool {
        self.operators.deferred().next().is_some()
    }
    pub fn field_symbol(&self, node: NodeId, base: TypeId) -> Option<SymbolId> {
        Some(self.field_resolutions.field(node, base)?.symbol)
    }
    /// Program validates declaration-symbol links before this storage operation.
    pub(crate) fn intern_type(&mut self, ty: Type) -> Result<TypeId, TypeTableError> {
        let previous = self.types.len();
        let ty = self.types.intern(ty)?;
        if self.types.len() != previous {
            self.clear_generics();
        }
        Ok(ty)
    }

    pub(crate) fn assign_type(&mut self, node: NodeId, ty: TypeId) -> Result<(), TypeTableError> {
        if self.types.get(ty).is_none() {
            return Err(TypeTableError::InvalidType(ty));
        }
        self.clear_expressions();
        self.node_types.insert(node, ty);
        self.symbol_types.clear();
        self.signatures = SignatureTable::default();
        self.declaration_types_complete = false;
        self.clear_generics();
        Ok(())
    }

    pub(crate) fn clear(&mut self) {
        self.types = TypeTable::new();
        self.node_types.clear();
        self.symbol_types.clear();
        self.signatures = SignatureTable::default();
        self.declaration_types_complete = false;
        self.clear_generics();
    }

    pub(crate) fn install_declaration_types(
        &mut self,
        types: TypeTable,
        node_types: HashMap<NodeId, TypeId>,
        symbol_types: HashMap<SymbolId, TypeId>,
        signatures: SignatureTable,
    ) {
        self.clear_expressions();
        self.types = types;
        self.node_types = node_types;
        self.symbol_types = symbol_types;
        self.signatures = signatures;
        self.declaration_types_complete = true;
        self.clear_generics();
    }
    fn clear_generics(&mut self) {
        self.generics = GenericTable::default();
        self.generics_complete = false;
        self.clear_partial_fields();
    }
    pub(crate) fn install_generic_types(&mut self, types: TypeTable, generics: GenericTable) {
        self.types = types;
        self.generics = generics;
        self.generics_complete = true;
        self.clear_partial_fields();
    }
    fn clear_partial_fields(&mut self) {
        self.field_resolutions = FieldResolutionTable::default();
        self.partial_types_complete = false;
        self.clear_features();
    }
    pub(crate) fn install_partial_types(
        &mut self,
        types: TypeTable,
        mut node_types: HashMap<NodeId, TypeId>,
        mut symbol_types: HashMap<SymbolId, TypeId>,
        signatures: SignatureTable,
        generics: GenericTable,
        fields: FieldResolutionTable,
    ) {
        self.expressions
            .remove_bindings(&mut node_types, &mut symbol_types);
        self.clear_expressions();
        self.types = types;
        self.node_types = node_types;
        self.symbol_types = symbol_types;
        self.signatures = signatures;
        self.generics = generics;
        self.field_resolutions = fields;
        self.partial_types_complete = true;
        self.clear_features();
    }
    fn clear_features(&mut self) {
        self.features = FeatureTable::default();
        self.features_complete = false;
        self.clear_expressions();
    }
    pub(crate) fn install_features(&mut self, types: TypeTable, features: FeatureTable) {
        self.types = types;
        self.clear_expressions();
        self.features = features;
        self.features_complete = true;
    }
    fn clear_expressions(&mut self) {
        self.error_sets = None;
        let previous = std::mem::take(&mut self.expressions);
        previous.remove_bindings(&mut self.node_types, &mut self.symbol_types);
        self.expressions_complete = false;
        self.operators = OperatorTypeTable::default();
        self.operators_complete = false;
        self.members = super::MemberTable::default();
        self.members_complete = false;
        self.callables = super::CallableTable::default();
        self.callables_complete = false;
        self.calls = super::CallTable::default();
        self.calls_complete = false;
        self.values = super::ValueTable::default();
        self.numeric = crate::numeric_validator::NumericTable::default();
        self.bodies = crate::body_typer::BodyTable::default();
        self.send = super::SendTable::default();
        self.complete = false;
        self.generation = std::sync::Arc::new(());
    }
    pub(crate) fn expression_inputs(&self) -> (HashMap<NodeId, TypeId>, HashMap<SymbolId, TypeId>) {
        let mut nodes = self.node_types.clone();
        let mut symbols = self.symbol_types.clone();
        self.expressions.remove_bindings(&mut nodes, &mut symbols);
        (nodes, symbols)
    }
    pub(crate) fn install_expression_types(
        &mut self,
        types: TypeTable,
        expressions: ExpressionTypeTable,
    ) {
        self.clear_expressions();
        self.types = types;
        self.node_types.extend(&expressions.added_nodes);
        self.symbol_types.extend(&expressions.inferred_symbols);
        self.expressions = expressions;
        self.expressions_complete = true;
    }
    pub(crate) fn install_operator_types(
        &mut self,
        types: TypeTable,
        expressions: ExpressionTypeTable,
        operators: OperatorTypeTable,
    ) {
        self.install_expression_types(types, expressions);
        self.operators = operators;
        self.operators_complete = true;
    }
    pub(crate) fn install_member_types(
        &mut self,
        types: TypeTable,
        expressions: ExpressionTypeTable,
        operators: OperatorTypeTable,
        members: super::MemberTable,
    ) {
        self.install_operator_types(types, expressions, operators);
        self.members = members;
        self.members_complete = true;
    }
    pub(crate) fn install_callable_types(
        &mut self,
        types: TypeTable,
        expressions: ExpressionTypeTable,
        operators: OperatorTypeTable,
        members: super::MemberTable,
        callables: super::CallableTable,
    ) {
        self.install_member_types(types, expressions, operators, members);
        self.callables = callables;
        self.callables_complete = true;
    }
    pub(crate) fn install_call_types(
        &mut self,
        types: TypeTable,
        expressions: ExpressionTypeTable,
        operators: OperatorTypeTable,
        members: super::MemberTable,
        callables: super::CallableTable,
        calls: super::CallTable,
    ) {
        self.install_callable_types(types, expressions, operators, members, callables);
        self.calls = calls;
        self.calls_complete = true;
    }
    pub(crate) fn install_value_types(
        &mut self,
        types: TypeTable,
        expressions: ExpressionTypeTable,
        operators: OperatorTypeTable,
        members: super::MemberTable,
        callables: super::CallableTable,
        calls: super::CallTable,
        values: super::ValueTable,
    ) {
        self.install_call_types(types, expressions, operators, members, callables, calls);
        self.values = values;
    }
}
