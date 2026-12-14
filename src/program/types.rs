use super::*;
use crate::types::{FunctionSignature, SignatureTable, Type, TypeId, TypeTable};

impl Program {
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
    pub fn signature(&self, symbol: SymbolId) -> Option<&FunctionSignature> {
        self.signatures.function(symbol)
    }
    pub fn signature_of(&self, node: NodeId) -> Option<&FunctionSignature> {
        self.signatures
            .function_at(node)
            .or_else(|| self.signature(self.symbol_of(node)?))
    }
    pub fn has_declaration_types(&self) -> bool {
        self.declaration_types_complete
    }
    pub fn generics(&self) -> &crate::types::GenericTable {
        &self.generics
    }
    pub fn has_generic_types(&self) -> bool {
        self.generics_complete
    }
    pub fn field_resolutions(&self) -> &crate::types::FieldResolutionTable {
        &self.field_resolutions
    }
    pub fn has_partial_types(&self) -> bool {
        self.partial_types_complete
    }
    pub fn features(&self) -> &crate::types::FeatureTable {
        &self.features
    }
    pub fn has_feature_checks(&self) -> bool {
        self.features_complete
    }
    pub fn has_deferred_features(&self) -> bool {
        self.features.deferred().next().is_some()
    }
    pub fn expression_types(&self) -> &crate::types::ExpressionTypeTable {
        &self.expressions
    }
    pub fn has_expression_types(&self) -> bool {
        self.expressions_complete
    }
    pub fn has_deferred_expressions(&self) -> bool {
        self.expressions.deferred().next().is_some()
    }
    pub fn operator_types(&self) -> &crate::types::OperatorTypeTable {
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
    pub fn resolved_field_declaration(&self, node: NodeId, base: TypeId) -> Option<&dyn Component> {
        self.declaration(self.field_symbol(node, base)?)
    }

    /// Validates declaration links and interns a description without deriving it
    /// from syntax, resolving names, or checking generic arity/substitution.
    pub fn intern_type(&mut self, ty: Type) -> Result<TypeId, ProgramError> {
        match &ty {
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
        let previous = self.types.len();
        let ty = self.types.intern(ty)?;
        if self.types.len() != previous {
            self.clear_generics();
        }
        Ok(ty)
    }

    /// Attaches an already-built type to an existing AST node. Does not mutate
    /// the AST or its name-resolution results. Reassignment replaces the link.
    pub fn assign_type(&mut self, node: NodeId, ty: TypeId) -> Result<(), ProgramError> {
        if self.nodes.get(node.index()).is_none() {
            return Err(ProgramError::InvalidNode(node));
        }
        if self.types.get(ty).is_none() {
            return Err(crate::types::TypeTableError::InvalidType(ty).into());
        }
        self.clear_expressions();
        self.node_types.insert(node, ty);
        self.symbol_types.clear();
        self.signatures = SignatureTable::default();
        self.declaration_types_complete = false;
        self.clear_generics();
        Ok(())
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
        self.generics = crate::types::GenericTable::default();
        self.generics_complete = false;
        self.clear_partial_fields();
    }
    pub(crate) fn install_generic_types(
        &mut self,
        types: TypeTable,
        generics: crate::types::GenericTable,
    ) {
        self.types = types;
        self.generics = generics;
        self.generics_complete = true;
        self.clear_partial_fields();
    }
    fn clear_partial_fields(&mut self) {
        self.field_resolutions = crate::types::FieldResolutionTable::default();
        self.partial_types_complete = false;
        self.clear_features();
    }
    pub(crate) fn install_partial_types(
        &mut self,
        types: TypeTable,
        mut node_types: HashMap<NodeId, TypeId>,
        mut symbol_types: HashMap<SymbolId, TypeId>,
        signatures: SignatureTable,
        generics: crate::types::GenericTable,
        fields: crate::types::FieldResolutionTable,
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
        self.features = crate::types::FeatureTable::default();
        self.features_complete = false;
        self.clear_expressions();
    }
    pub(crate) fn install_features(
        &mut self,
        types: TypeTable,
        features: crate::types::FeatureTable,
    ) {
        self.types = types;
        self.clear_expressions();
        self.features = features;
        self.features_complete = true;
    }
    fn clear_expressions(&mut self) {
        let previous = std::mem::take(&mut self.expressions);
        previous.remove_bindings(&mut self.node_types, &mut self.symbol_types);
        self.expressions_complete = false;
        self.operators = crate::types::OperatorTypeTable::default();
        self.operators_complete = false;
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
        expressions: crate::types::ExpressionTypeTable,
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
        expressions: crate::types::ExpressionTypeTable,
        operators: crate::types::OperatorTypeTable,
    ) {
        self.install_expression_types(types, expressions);
        self.operators = operators;
        self.operators_complete = true;
    }
}
