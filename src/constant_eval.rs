//! Checked evaluation from saved typed AST, bindings, numeric values and layouts.
//! This pass neither runs an earlier stage nor manufactures runtime ownership.
use crate::{
    Program,
    ast::{self, Identified, NodeId, Span},
    body_typer::{BodyKey, BodyTyping},
    memory::MemoryInfo,
    numeric_validator::NumericLiteralValue,
    symbol::{SymbolId, SymbolKind},
    types::{Type, TypeId},
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt,
    sync::Arc,
};
pub(crate) mod arithmetic;
#[cfg(test)]
mod tests;

/// Generic binders are declaration identities, never names or usage locations.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConstantKey {
    pub symbol: SymbolId,
    pub arguments: Vec<(SymbolId, TypeId)>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConstantData {
    Integer(i128),
    F32(u32),
    F64(u64),
    Boolean(bool),
    String(String),
    Character(char),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstantValue {
    pub ty: TypeId,
    pub data: ConstantData,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstantEntry {
    pub key: ConstantKey,
    pub declaration: NodeId,
    pub span: Span,
    pub value: ConstantValue,
    pub dependencies: Vec<ConstantKey>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConstantErrorKind {
    MemoryRequired,
    MissingSaved(&'static str),
    NonConstant,
    Overflow(TypeId),
    DivisionByZero,
    InvalidShift,
    NonFinite(TypeId),
    Cycle(Vec<ConstantKey>),
    EvaluationLimit,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstantError {
    pub node_id: NodeId,
    pub span: Span,
    pub context: Option<BodyKey>,
    pub kind: ConstantErrorKind,
}
impl fmt::Display for ConstantError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}: constant evaluation: {:?}",
            self.span.line, self.span.column, self.kind
        )
    }
}
impl std::error::Error for ConstantError {}

#[derive(Debug)]
pub struct ConstantInfo {
    pub(crate) memory: Arc<MemoryInfo>,
    entries: BTreeMap<ConstantKey, ConstantEntry>,
    global: BTreeMap<NodeId, ConstantValue>,
    bodies: HashMap<BodyKey, BTreeMap<NodeId, ConstantValue>>,
    usages: HashMap<(Option<BodyKey>, NodeId), ConstantKey>,
    templates: BTreeSet<SymbolId>,
    origins: HashMap<crate::ownership::ConstantOrigin, ConstantKey>,
}
impl ConstantInfo {
    pub(crate) fn inspection(&self) -> impl std::fmt::Debug + '_ {
        struct View<'a>(&'a ConstantInfo);
        impl std::fmt::Debug for View<'_> {
            fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                let x = self.0;
                out.debug_struct("ConstantOutput")
                    .field("upstream", &"memory output")
                    .field("entries", &x.entries)
                    .field("global", &x.global)
                    .field("bodies", &x.bodies)
                    .field("usages", &x.usages)
                    .field("templates", &x.templates)
                    .field("origins", &x.origins)
                    .finish()
            }
        }
        View(self)
    }
    /// Resolve an immutable operand preserved through saved calls/materialization.
    pub fn operand(&self, operand: &crate::ownership::ConstantValue) -> Option<ConstantValue> {
        if let crate::ownership::ConstantOrigin::TypeLayout(query) = operand.origin {
            return Some(ConstantValue {
                ty: operand.ty,
                data: ConstantData::Integer(i128::from(self.memory.layouts.constant(query)?)),
            });
        }
        let entry = self.get(self.origins.get(&operand.origin)?)?;
        (entry.value.ty == operand.ty).then(|| entry.value.clone())
    }

    pub fn get(&self, key: &ConstantKey) -> Option<&ConstantEntry> {
        self.entries.get(key)
    }
    pub fn declaration(&self, symbol: SymbolId) -> Option<&ConstantEntry> {
        self.get(&ConstantKey {
            symbol,
            arguments: vec![],
        })
    }
    pub fn entries(&self) -> impl ExactSizeIterator<Item = &ConstantEntry> {
        self.entries.values()
    }
    pub fn expression(&self, node: NodeId) -> Option<&ConstantValue> {
        self.global.get(&node)
    }
    pub fn in_body(&self, body: &BodyKey, node: NodeId) -> Option<&ConstantValue> {
        self.bodies.get(body)?.get(&node)
    }
    pub fn usage(&self, body: Option<&BodyKey>, node: NodeId) -> Option<&ConstantKey> {
        self.usages.get(&(body.cloned(), node))
    }
    pub fn templates(&self) -> impl Iterator<Item = SymbolId> + '_ {
        self.templates.iter().copied()
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct ConstantEvaluator;
impl ConstantEvaluator {
    pub fn new() -> Self {
        Self
    }
    pub fn evaluate(&self, program: &mut Program) -> Result<(), Vec<ConstantError>> {
        let memory = program.memory_resource().ok_or_else(|| {
            vec![ConstantError {
                node_id: program.root_node(),
                span: program.ast().span,
                context: None,
                kind: ConstantErrorKind::MemoryRequired,
            }]
        })?;
        let mut pass = Pass {
            program,
            info: ConstantInfo {
                memory,
                entries: BTreeMap::new(),
                global: BTreeMap::new(),
                bodies: HashMap::new(),
                usages: HashMap::new(),
                templates: BTreeSet::new(),
                origins: HashMap::new(),
            },
            roots: BTreeMap::new(),
            formals: HashMap::new(),
            stack: vec![],
            dependencies: BTreeMap::new(),
            depth: 0,
        };
        pass.collect();
        let keys = pass.roots.keys().cloned().collect::<Vec<_>>();
        for key in keys {
            let declaration = pass
                .program
                .symbols()
                .symbol(key.symbol)
                .unwrap()
                .declaration;
            pass.declaration(key, declaration).map_err(|e| vec![e])?;
        }
        pass.collect_usages().map_err(|e| vec![e])?;
        let info = pass.info;
        program.install_constants(info);
        Ok(())
    }
}
struct Pass<'a> {
    program: &'a Program,
    info: ConstantInfo,
    roots: BTreeMap<ConstantKey, Option<BodyKey>>,
    formals: HashMap<SymbolId, Vec<SymbolId>>,
    stack: Vec<ConstantKey>,
    dependencies: BTreeMap<ConstantKey, BTreeSet<ConstantKey>>,
    depth: usize,
}
impl Pass<'_> {
    fn error(
        &self,
        node: NodeId,
        context: Option<&BodyKey>,
        kind: ConstantErrorKind,
    ) -> ConstantError {
        ConstantError {
            node_id: node,
            span: self.program.node(node).unwrap().span(),
            context: context.cloned(),
            kind,
        }
    }
    fn collect(&mut self) {
        for symbol in self.program.symbols().symbols().iter().filter(|s| {
            s.kind == SymbolKind::Constant && self.program.is_active(s.declaration) == Some(true)
        }) {
            let mut formals = BTreeSet::new();
            let mut node = self.program.parent(symbol.declaration);
            while let Some(n) = node {
                if let Some(symbols) = self.program.declared_symbols(n) {
                    for &s in symbols {
                        formals
                            .extend(&self.program.symbols().symbol(s).unwrap().generic_parameters);
                    }
                }
                node = self.program.parent(n);
            }
            let formals = formals.into_iter().collect::<Vec<_>>();
            if formals.is_empty() {
                self.roots.insert(
                    ConstantKey {
                        symbol: symbol.id,
                        arguments: vec![],
                    },
                    None,
                );
            } else {
                self.info.templates.insert(symbol.id);
                for body in self
                    .program
                    .body_types()
                    .contexts()
                    .filter(|b| within(self.program, symbol.declaration, b.key.declaration))
                {
                    let env = body
                        .key
                        .arguments
                        .iter()
                        .copied()
                        .collect::<BTreeMap<_, _>>();
                    if let Some(arguments) = formals
                        .iter()
                        .map(|&s| env.get(&s).copied().map(|t| (s, t)))
                        .collect::<Option<Vec<_>>>()
                    {
                        if arguments.iter().all(|(_, t)| {
                            !crate::types::inference::dependent(self.program.types(), *t)
                        }) {
                            self.roots.insert(
                                ConstantKey {
                                    symbol: symbol.id,
                                    arguments,
                                },
                                Some(body.key.clone()),
                            );
                        }
                    }
                }
            }
            self.formals.insert(symbol.id, formals);
        }
    }
    fn context(&self, context: Option<&BodyKey>) -> Option<&BodyTyping> {
        context.and_then(|k| self.program.body_types().get(k))
    }
    fn ty(&self, node: NodeId, context: Option<&BodyKey>) -> Result<TypeId, ConstantError> {
        self.context(context)
            .and_then(|b| b.type_of(node))
            .or_else(|| self.program.type_of(node))
            .ok_or_else(|| {
                self.error(
                    node,
                    context,
                    ConstantErrorKind::MissingSaved("expression type"),
                )
            })
    }
    fn declaration(
        &mut self,
        key: ConstantKey,
        at: NodeId,
    ) -> Result<ConstantValue, ConstantError> {
        if let Some(value) = self.info.entries.get(&key) {
            return Ok(value.value.clone());
        }
        if let Some(index) = self.stack.iter().position(|k| k == &key) {
            let mut path = self.stack[index..].to_vec();
            path.push(key);
            return Err(self.error(
                at,
                self.stack.last().and_then(|k| self.roots[k].as_ref()),
                ConstantErrorKind::Cycle(path),
            ));
        }
        let context = self.roots.get(&key).cloned().ok_or_else(|| {
            self.error(
                at,
                None,
                ConstantErrorKind::MissingSaved("concrete constant context"),
            )
        })?;
        let declaration = self
            .program
            .symbols()
            .symbol(key.symbol)
            .unwrap()
            .declaration;
        let constant = self
            .program
            .node(declaration)
            .unwrap()
            .as_any()
            .downcast_ref::<ast::ConstantDefinition>()
            .ok_or_else(|| self.error(at, context.as_ref(), ConstantErrorKind::NonConstant))?;
        if self.stack.len() >= 256 {
            return Err(self.error(at, context.as_ref(), ConstantErrorKind::EvaluationLimit));
        }
        self.stack.push(key.clone());
        let value = self.expression(&constant.value, context.as_ref())?;
        self.stack.pop();
        let dependencies = self
            .dependencies
            .remove(&key)
            .unwrap_or_default()
            .into_iter()
            .collect();
        if key.arguments.is_empty() {
            self.info.origins.insert(
                crate::ownership::ConstantOrigin::Symbol(key.symbol),
                key.clone(),
            );
        } else {
            for (owner, ty) in self.program.types().iter() {
                let Type::Struct { symbol, arguments } = ty else {
                    continue;
                };
                let data = self.program.symbols().symbol(*symbol).unwrap();
                if data.member_scope
                    != Some(self.program.symbols().symbol(key.symbol).unwrap().scope_id)
                {
                    continue;
                }
                let bindings = data
                    .generic_parameters
                    .iter()
                    .copied()
                    .zip(arguments.iter().copied())
                    .collect::<BTreeMap<_, _>>();
                if bindings.len() == key.arguments.len()
                    && key
                        .arguments
                        .iter()
                        .all(|(s, t)| bindings.get(s) == Some(t))
                {
                    self.info.origins.insert(
                        crate::ownership::ConstantOrigin::SpecializedSymbol {
                            symbol: key.symbol,
                            owner,
                        },
                        key.clone(),
                    );
                }
            }
        }
        self.info.entries.insert(
            key.clone(),
            ConstantEntry {
                key,
                declaration,
                span: constant.span,
                value: value.clone(),
                dependencies,
            },
        );
        Ok(value)
    }
    fn expression(
        &mut self,
        expression: &ast::Expression,
        context: Option<&BodyKey>,
    ) -> Result<ConstantValue, ConstantError> {
        let node = id(expression);
        let cached = match context {
            Some(c) => self.info.in_body(c, node),
            None => self.info.expression(node),
        };
        if let Some(value) = cached {
            return Ok(value.clone());
        }
        if self.depth >= 256 {
            return Err(self.error(node, context, ConstantErrorKind::EvaluationLimit));
        }
        self.depth += 1;
        let ty = self.ty(node, context)?;
        let layout = context
            .and_then(|c| self.info.memory.constants.in_body(c, node))
            .or_else(|| self.info.memory.constants.get(node));
        let data = if let Some(layout) = layout {
            ConstantData::Integer(i128::from(layout.value))
        } else {
            match expression {
                ast::Expression::Literal(literal) => self.literal(node, literal, context)?,
                ast::Expression::Name(name) => {
                    let key = self.usage_key(node, name, context)?;
                    if let Some(current) = self.stack.last() {
                        self.dependencies
                            .entry(current.clone())
                            .or_default()
                            .insert(key.clone());
                    }
                    self.info
                        .usages
                        .insert((context.cloned(), node), key.clone());
                    self.declaration(key, node)?.data
                }
                ast::Expression::Unary(unary) => {
                    let operand = if unary.operator.kind == ast::UnaryOperatorKind::Negate
                        && matches!(
                            &*unary.operand,
                            ast::Expression::Literal(ast::Literal::Integer(_))
                        ) {
                        let saved = self.numeric(id(&*unary.operand), context)?;
                        let NumericLiteralValue::Integer(magnitude) = saved.literal else {
                            return Err(self.error(node, context, ConstantErrorKind::NonConstant));
                        };
                        // The magnitude of a signed minimum is deliberately not a positive value of its type.
                        ConstantData::Integer(i128::from(magnitude))
                    } else {
                        self.expression(&unary.operand, context)?.data
                    };
                    arithmetic::unary(self.program.types(), ty, unary.operator.kind, operand)
                        .map_err(|k| self.error(node, context, k))?
                }
                ast::Expression::Binary(binary) => {
                    let left = self.expression(&binary.left, context)?;
                    // Logical forms are available in typed ASTs; preserve their ordinary short circuit.
                    match (&left.data, binary.operator.kind) {
                        (ConstantData::Boolean(false), ast::BinaryOperatorKind::LogicalAnd) => {
                            ConstantData::Boolean(false)
                        }
                        (ConstantData::Boolean(true), ast::BinaryOperatorKind::LogicalOr) => {
                            ConstantData::Boolean(true)
                        }
                        _ => {
                            let right = self.expression(&binary.right, context)?;
                            arithmetic::binary(
                                self.program.types(),
                                ty,
                                binary.operator.kind,
                                left,
                                right,
                            )
                            .map_err(|k| self.error(node, context, k))?
                        }
                    }
                }
                _ => return Err(self.error(node, context, ConstantErrorKind::NonConstant)),
            }
        };
        arithmetic::validate(self.program.types(), ty, &data)
            .map_err(|k| self.error(node, context, k))?;
        let value = ConstantValue { ty, data };
        match context {
            Some(c) => {
                self.info
                    .bodies
                    .entry(c.clone())
                    .or_default()
                    .insert(node, value.clone());
            }
            None => {
                self.info.global.insert(node, value.clone());
            }
        }
        self.depth -= 1;
        Ok(value)
    }
    fn numeric(
        &self,
        node: NodeId,
        context: Option<&BodyKey>,
    ) -> Result<&crate::numeric_validator::NumericValue, ConstantError> {
        self.context(context)
            .and_then(|b| b.numeric.get(node))
            .or_else(|| self.program.numeric_values().get(node))
            .ok_or_else(|| {
                self.error(
                    node,
                    context,
                    ConstantErrorKind::MissingSaved("parsed numeric literal"),
                )
            })
    }
    fn literal(
        &self,
        node: NodeId,
        literal: &ast::Literal,
        context: Option<&BodyKey>,
    ) -> Result<ConstantData, ConstantError> {
        Ok(match literal {
            ast::Literal::Integer(_) | ast::Literal::Float(_) => {
                match self.numeric(node, context)?.literal {
                    NumericLiteralValue::Integer(v) => ConstantData::Integer(i128::from(v)),
                    NumericLiteralValue::F32(v) => ConstantData::F32(v),
                    NumericLiteralValue::F64(v) => ConstantData::F64(v),
                }
            }
            ast::Literal::Boolean(v) => ConstantData::Boolean(v.value),
            ast::Literal::String(v) => ConstantData::String(v.value.clone()),
            ast::Literal::Character(v) => ConstantData::Character(v.value),
        })
    }
    fn usage_key(
        &self,
        node: NodeId,
        name: &ast::NameExpression,
        context: Option<&BodyKey>,
    ) -> Result<ConstantKey, ConstantError> {
        let static_path = self
            .context(context)
            .and_then(|b| b.callables.static_path(node))
            .or_else(|| self.program.callable_types().static_path(node));
        let symbol = static_path
            .map(|p| p.symbol)
            .or_else(|| self.program.symbol_of(node))
            .ok_or_else(|| {
                self.error(
                    node,
                    context,
                    ConstantErrorKind::MissingSaved("constant binding"),
                )
            })?;
        if self.program.symbols().symbol(symbol).unwrap().kind != SymbolKind::Constant {
            return Err(self.error(node, context, ConstantErrorKind::NonConstant));
        }
        let mut env = context
            .map(|c| c.arguments.iter().copied().collect::<BTreeMap<_, _>>())
            .unwrap_or_default();
        if let Some(owner) = static_path.map(|p| p.owner).or_else(|| {
            name.path
                .segments
                .iter()
                .rev()
                .nth(1)
                .and_then(|s| self.program.generics().application(id(s)))
                .map(|a| a.ty)
        }) {
            if let Some(Type::Struct { symbol, arguments } | Type::Enum { symbol, arguments }) =
                self.program.types().get(owner)
            {
                for (&formal, &actual) in self
                    .program
                    .symbols()
                    .symbol(*symbol)
                    .unwrap()
                    .generic_parameters
                    .iter()
                    .zip(arguments)
                {
                    env.insert(formal, actual);
                }
            }
        }
        let arguments = self.formals[&symbol]
            .iter()
            .map(|&s| {
                env.get(&s)
                    .copied()
                    .filter(|t| !crate::types::inference::dependent(self.program.types(), *t))
                    .map(|t| (s, t))
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| {
                self.error(
                    node,
                    context,
                    ConstantErrorKind::MissingSaved("constant substitution"),
                )
            })?;
        Ok(ConstantKey { symbol, arguments })
    }
    fn collect_usages(&mut self) -> Result<(), ConstantError> {
        let contexts = std::iter::once(None)
            .chain(
                self.program
                    .body_types()
                    .contexts()
                    .map(|b| Some(b.key.clone())),
            )
            .collect::<Vec<_>>();
        for context in contexts {
            for node in self.program.node_ids() {
                if self.program.is_active(node) != Some(true)
                    || context
                        .as_ref()
                        .is_some_and(|c| !within(self.program, node, c.declaration))
                {
                    continue;
                }
                if context.is_none() && crate::type_analysis::template(self.program, node) {
                    continue;
                }
                let Some(name) = self
                    .program
                    .node(node)
                    .unwrap()
                    .as_any()
                    .downcast_ref::<ast::NameExpression>()
                else {
                    continue;
                };
                let symbol = self
                    .context(context.as_ref())
                    .and_then(|b| b.callables.static_path(node))
                    .map(|p| p.symbol)
                    .or_else(|| self.program.symbol_of(node));
                if symbol.is_some_and(|s| {
                    self.program.symbols().symbol(s).unwrap().kind == SymbolKind::Constant
                }) {
                    let key = self.usage_key(node, name, context.as_ref())?;
                    let value = self.declaration(key.clone(), node)?;
                    self.info.usages.insert((context.clone(), node), key);
                    match &context {
                        Some(c) => {
                            self.info
                                .bodies
                                .entry(c.clone())
                                .or_default()
                                .insert(node, value);
                        }
                        None => {
                            self.info.global.insert(node, value);
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
fn id(n: &impl Identified) -> NodeId {
    n.node_id().expect("indexed AST")
}
fn within(program: &Program, mut node: NodeId, root: NodeId) -> bool {
    loop {
        if node == root {
            return true;
        }
        let Some(parent) = program.parent(node) else {
            return false;
        };
        node = parent;
    }
}
