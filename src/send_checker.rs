//! Validates send marker requirements from saved type/name/capture data.
//! This pass neither performs ownership transfers nor invokes earlier passes.
use crate::{
    Program,
    ast::{self, Identified, NodeId, Span},
    body_typer::{BodyKey, BodyTyping},
    types::{SendCheck, SendStatus, SendTable, Substitution, Type, TypeId, TypeTable},
};
use std::{
    collections::{BTreeMap, HashSet},
    fmt,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendError {
    pub node_id: NodeId,
    pub span: Span,
    pub context: Option<BodyKey>,
    pub ty: Option<TypeId>,
    pub not_send: Option<NodeId>,
    pub message: String,
}
impl fmt::Display for SendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}: send validation: {}",
            self.span.line, self.span.column, self.message
        )
    }
}
impl std::error::Error for SendError {}

#[derive(Clone, Copy, Debug, Default)]
pub struct SendChecker;

impl SendChecker {
    pub fn new() -> Self {
        Self
    }
    pub fn check(&self, program: &mut Program) -> Result<(), Vec<SendError>> {
        let mut pass = Pass {
            program,
            types: program.types().clone(),
            table: SendTable::default(),
            requirements: vec![],
            errors: vec![],
        };
        if !program.has_body_types() {
            return Err(vec![pass.error(
                program.root_node(),
                None,
                None,
                None,
                "completed body typing is required",
            )]);
        }
        pass.collect();
        pass.classify();
        for requirement in &pass.requirements {
            let status = pass
                .table
                .types
                .get(&requirement.ty)
                .cloned()
                .unwrap_or(SendStatus::Dependent);
            if let SendStatus::NotSend { declaration } = status {
                pass.errors.push(pass.error(
                    requirement.node,
                    requirement.context.clone(),
                    Some(requirement.ty),
                    Some(declaration),
                    "parameter requires send, but its supplied type contains a non-send value",
                ));
            }
            if status == SendStatus::Dependent
                && (requirement.context.is_some()
                    || !crate::type_analysis::template(pass.program, requirement.node))
            {
                pass.errors.push(pass.error(
                    requirement.node,
                    requirement.context.clone(),
                    Some(requirement.ty),
                    None,
                    "cannot establish send for a concrete contract requirement",
                ));
            }
            pass.table.checks.push(SendCheck {
                node_id: requirement.node,
                context: requirement.context.clone(),
                ty: requirement.ty,
                status,
            });
        }
        if !pass.errors.is_empty() {
            pass.errors.sort_by_key(|e| {
                (
                    e.node_id,
                    e.context
                        .as_ref()
                        .map(|k| (k.declaration, k.arguments.clone())),
                    e.ty,
                    e.message.clone(),
                )
            });
            pass.errors.dedup();
            return Err(pass.errors);
        }
        pass.table.checks.sort_by_key(|check| {
            (
                check.node_id,
                check
                    .context
                    .as_ref()
                    .map(|key| (key.declaration, key.arguments.clone())),
                check.ty,
            )
        });
        pass.table.checks.dedup();
        pass.table.complete = true;
        let types = pass.types;
        let table = pass.table;
        program.install_send_types(types, table);
        Ok(())
    }
}

struct Requirement {
    node: NodeId,
    context: Option<BodyKey>,
    ty: TypeId,
}

struct MarkerNode {
    direct: SendStatus,
    children: Vec<TypeId>,
}

struct Pass<'a> {
    program: &'a Program,
    types: TypeTable,
    table: SendTable,
    requirements: Vec<Requirement>,
    errors: Vec<SendError>,
}

impl Pass<'_> {
    fn classify(&mut self) {
        let mut graph = BTreeMap::new();
        let mut cursor = 0;
        // Type-data substitution may intern concrete child types. Inspect each
        // distinct identity once, retaining cycles as edges rather than expanding
        // recursive values or accepting a depth-limited approximation.
        while cursor < self.types.len() {
            if cursor >= 4096 {
                self.errors.push(self.error(
                    self.program.root_node(),
                    None,
                    None,
                    None,
                    "send schema convergence limit exceeded",
                ));
                return;
            }
            let ty = TypeId::new(cursor);
            cursor += 1;
            match self.marker_node(ty) {
                Ok(node) => {
                    self.table.types.insert(ty, node.direct.clone());
                    graph.insert(ty, node);
                }
                Err(message) => {
                    self.errors.push(self.error(
                        self.program.root_node(),
                        None,
                        Some(ty),
                        None,
                        message,
                    ));
                    return;
                }
            }
        }
        loop {
            let previous = self.table.types.clone();
            for (&ty, node) in &graph {
                let mut status = node.direct.clone();
                let mut blocked = match &previous[&ty] {
                    SendStatus::NotSend { declaration } => Some(*declaration),
                    _ => None,
                };
                for child in &node.children {
                    match &previous[child] {
                        SendStatus::NotSend { declaration } => {
                            blocked =
                                Some(blocked.map_or(*declaration, |old| old.min(*declaration)))
                        }
                        SendStatus::Dependent if status == SendStatus::Send => {
                            status = SendStatus::Dependent
                        }
                        _ => {}
                    }
                }
                if let SendStatus::NotSend { declaration } = node.direct {
                    status = SendStatus::NotSend { declaration };
                } else if let Some(declaration) = blocked {
                    status = SendStatus::NotSend { declaration };
                }
                self.table.types.insert(ty, status);
            }
            if previous == self.table.types {
                break;
            }
        }
    }

    fn opt_out(&self, ty: TypeId) -> Option<NodeId> {
        let symbol = match self.types.get(ty)? {
            Type::Struct { symbol, .. } | Type::Enum { symbol, .. } => *symbol,
            _ => return None,
        };
        let declaration = self.program.symbols().symbol(symbol)?.declaration;
        let node = self.program.node(declaration)?.as_any();
        let qualifier = if let Some(node) = node.downcast_ref::<ast::StructDefinition>() {
            node.not_send.as_ref()
        } else if let Some(node) = node.downcast_ref::<ast::EnumDefinition>() {
            node.not_send.as_ref()
        } else {
            None
        };
        qualifier.and_then(Identified::node_id)
    }

    fn environment(&self, ty: TypeId) -> Substitution {
        let mut environment = Substitution::default();
        if let Some(
            Type::Struct { symbol, arguments }
            | Type::Enum { symbol, arguments }
            | Type::Parameter { symbol, arguments },
        ) = self.types.get(ty)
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
                environment.insert(formal, actual);
            }
        }
        environment
    }

    fn field_type(&mut self, ty: TypeId, field: crate::symbol::SymbolId) -> Result<TypeId, String> {
        if let Some(found) = self
            .program
            .generics()
            .specialization(ty)
            .and_then(|s| s.member_type(field))
            .or_else(|| self.program.field_resolutions().member_type(ty, field))
        {
            return Ok(found);
        }
        let source = self
            .program
            .type_of_symbol(field)
            .ok_or_else(|| "missing saved field type for send validation".to_string())?;
        self.environment(ty)
            .apply(&mut self.types, source)
            .map_err(|e| e.to_string())
    }

    fn stored_future_fields(
        &mut self,
        ty: TypeId,
        future: &crate::types::CallableType,
    ) -> Result<Vec<TypeId>, String> {
        let mut children = vec![];

        let inputs =
            crate::types::asynchronous::capture_types(self.program, &mut self.types, future)?;
        children.extend(inputs.iter().copied());
        let mut stored: Vec<_> = inputs.iter().map(|&ty| (future.declaration, ty)).collect();
        // Named locals whose lexical lifetime spans a suspension are
        // stored fields, including values needed only for destruction.
        let mut env = Substitution::default();
        for &(s, t) in &future.arguments {
            env.insert(s, t);
        }
        let context = self.program.body_types().contexts().find(|c| {
            c.key.declaration == future.declaration
                && c.key.arguments.iter().all(|(s, t)| env.get(*s) == Some(*t))
        });
        for node in self.program.node_ids() {
            if self.program.is_active(node) == Some(false) {
                continue;
            }
            let any = self.program.node(node).unwrap().as_any();
            if !any.is::<ast::AwaitExpression>() && !any.is::<ast::YieldInstruction>() {
                continue;
            }
            let mut ancestor = self.program.parent(node);
            let mut scopes = vec![];
            let mut belongs = false;
            while let Some(n) = ancestor {
                if n == future.declaration {
                    belongs = true;
                    break;
                }
                if self
                    .program
                    .node(n)
                    .unwrap()
                    .as_any()
                    .is::<ast::ClosureExpression>()
                    || self.program.signature_of(n).is_some()
                {
                    break;
                }
                if let Some(scope) = self.program.scope_of(n) {
                    scopes.push(scope);
                }
                scopes.extend(self.program.introduced_scopes(n).iter().copied());
                ancestor = self.program.parent(n);
            }
            if !belongs {
                continue;
            }
            let saved_type = |n: NodeId| {
                context
                    .and_then(|c| c.type_of(n))
                    .or_else(|| self.program.type_of(n))
            };
            let mut live = vec![];
            if let Some(a) = any.downcast_ref::<ast::AwaitExpression>() {
                live.push(id(&*a.operand));
            }
            // Previously evaluated operands stay prepared while a later
            // operand suspends. Their saved types are also state fields.
            let mut child = node;
            let mut parent = self.program.parent(child);
            while let Some(p) = parent {
                if p == future.declaration {
                    break;
                }
                let value = self.program.node(p).unwrap().as_any();
                if let Some(call) = value.downcast_ref::<ast::CallExpression>() {
                    if let Some(index) = call.arguments.iter().position(|a| id(a) == child) {
                        live.push(id(&*call.callee));
                        live.extend(call.arguments[..index].iter().map(|a| id(&a.value)));
                    }
                } else if let Some(tuple) = value.downcast_ref::<ast::TupleExpression>() {
                    if let Some(index) = tuple.elements.iter().position(|v| id(v) == child) {
                        live.extend(tuple.elements[..index].iter().map(id));
                    }
                } else if let Some(index) = value.downcast_ref::<ast::IndexExpression>() {
                    if id(&*index.index) == child {
                        live.push(id(&*index.receiver));
                    }
                } else if let Some(loop_) = value.downcast_ref::<ast::ForInstruction>() {
                    if let ast::ForIterator::Range(range) = &loop_.iterator {
                        let iteration = context
                            .and_then(|c| c.values.iteration(p))
                            .or_else(|| self.program.value_types().iteration(p))
                            .ok_or_else(|| "missing saved range element type".to_owned())?;
                        let element = env
                            .apply(&mut self.types, iteration.element)
                            .map_err(|e| e.to_string())?;
                        // The executable range cursor and copied upper bound are
                        // compiler locals with these stable source identities.
                        children.push(element);
                        stored.push((id(range), element));
                        children.push(element);
                        stored.push((p, element));
                    }
                } else if let Some(binary) = value.downcast_ref::<ast::BinaryExpression>() {
                    if id(&*binary.right) == child {
                        live.push(id(&*binary.left));
                    }
                }
                child = p;
                parent = self.program.parent(p);
            }
            for n in live {
                if let Some(ty) = saved_type(n) {
                    let ty = env.apply(&mut self.types, ty).map_err(|e| e.to_string())?;
                    children.push(ty);
                    stored.push((n, ty));
                }
            }
            if let Some(scope) = self.program.scope_of(node) {
                scopes.push(scope);
            }
            for symbol in self.program.symbols().symbols() {
                if symbol.declaration.index() >= node.index() || !scopes.contains(&symbol.scope_id)
                {
                    continue;
                }
                if !matches!(
                    symbol.kind,
                    crate::symbol::SymbolKind::Variable | crate::symbol::SymbolKind::Parameter
                ) {
                    continue;
                }
                if let Some(ty) = context
                    .and_then(|c| c.type_of_symbol(symbol.id))
                    .or_else(|| self.program.type_of_symbol(symbol.id))
                {
                    let ty = env.apply(&mut self.types, ty).map_err(|e| e.to_string())?;
                    children.push(ty);
                    stored.push((symbol.declaration, ty));
                }
            }
        }
        stored.sort();
        stored.dedup();
        self.table.future_fields.insert(ty, stored);
        Ok(children)
    }

    fn marker_node(&mut self, ty: TypeId) -> Result<MarkerNode, String> {
        let mut direct = self
            .opt_out(ty)
            .map(|declaration| SendStatus::NotSend { declaration })
            .unwrap_or(SendStatus::Send);
        let mut children = vec![];
        match self.types.get(ty).unwrap().clone() {
            Type::Unit | Type::NativeAddress | Type::Builtin(_) => {}
            Type::Parameter { .. } => direct = SendStatus::Dependent,
            Type::Tuple(elements) => children = elements,
            Type::Sequence(element) => children.push(element),
            Type::Struct { symbol, .. } | Type::Enum { symbol, .. } => {
                if matches!(direct, SendStatus::NotSend { .. }) {
                    return Ok(MarkerNode { direct, children });
                }
                let namespace = self
                    .program
                    .symbols()
                    .symbol(symbol)
                    .unwrap()
                    .member_scope
                    .ok_or_else(|| "missing stored type namespace".to_string())?;
                let environment = self.environment(ty);
                let dependent = crate::types::inference::dependent(&self.types, ty);
                for &member in self.program.symbols().scope(namespace).unwrap().symbols() {
                    match self.program.symbols().symbol(member).unwrap().kind {
                        crate::symbol::SymbolKind::Field => children.push(if dependent {
                            self.program
                                .type_of_symbol(member)
                                .ok_or_else(|| "missing saved generic field type".to_string())?
                        } else {
                            self.field_type(ty, member)?
                        }),
                        crate::symbol::SymbolKind::Variant => {
                            let variant = self
                                .program
                                .signatures()
                                .variant(member)
                                .ok_or_else(|| "missing saved enum payload".to_string())?;
                            for &payload in &variant.payload {
                                children.push(if dependent {
                                    payload
                                } else {
                                    environment
                                        .apply(&mut self.types, payload)
                                        .map_err(|e| e.to_string())?
                                });
                            }
                        }
                        _ => {}
                    }
                }
            }
            Type::Partial { base, fields } => {
                if let Some(declaration) = self.opt_out(base) {
                    direct = SendStatus::NotSend { declaration };
                } else if matches!(self.types.get(base), Some(Type::Parameter { .. })) {
                    direct = SendStatus::Dependent;
                }
                for path in fields {
                    let mut current = base;
                    for field in path.fields {
                        current = self.field_type(current, field)?;
                    }
                    children.push(current);
                }
            }
            Type::Future(future) => children = self.stored_future_fields(ty, &future)?,
            Type::Callable(callable) => {
                let mut environment = Substitution::default();
                for &(s, t) in &callable.arguments {
                    environment.insert(s, t);
                }
                let mut captures = vec![];
                let mut captures_complete = true;
                if let Some(signature) = self.program.signatures().function_at(callable.declaration)
                {
                    if callable.parameters.len() == signature.parameters.len() {
                        if let Some(receiver) = &signature.receiver {
                            if let Some(source) = receiver.ty.type_id() {
                                let actual = environment
                                    .apply(&mut self.types, source)
                                    .map_err(|e| e.to_string())?;
                                captures.push((receiver.symbol, actual));
                            } else if crate::type_analysis::template(
                                self.program,
                                callable.declaration,
                            ) {
                                direct = SendStatus::Dependent;
                                captures_complete = false;
                            } else {
                                return Err("missing saved bound receiver type".into());
                            }
                        }
                    }
                }
                for symbol in closure_captures(self.program, callable.declaration) {
                    let source = self
                        .program
                        .body_types()
                        .contexts()
                        .find_map(|body| {
                            (body.type_of(callable.declaration) == Some(ty))
                                .then(|| body.type_of_symbol(symbol))
                                .flatten()
                        })
                        .or_else(|| self.program.type_of_symbol(symbol));
                    let Some(source) = source else {
                        if crate::type_analysis::template(self.program, callable.declaration) {
                            direct = SendStatus::Dependent;
                            captures_complete = false;
                            continue;
                        }
                        return Err("missing saved closure capture type".into());
                    };
                    let actual = environment
                        .apply(&mut self.types, source)
                        .map_err(|e| e.to_string())?;
                    captures.push((symbol, actual));
                }
                children.extend(captures.iter().map(|(_, ty)| *ty));
                if captures_complete {
                    self.table.captures.insert(ty, captures);
                }
            }
        }
        Ok(MarkerNode { direct, children })
    }
    fn error(
        &self,
        node: NodeId,
        context: Option<BodyKey>,
        ty: Option<TypeId>,
        not_send: Option<NodeId>,
        message: impl Into<String>,
    ) -> SendError {
        SendError {
            node_id: node,
            span: self.program.node(node).unwrap().span(),
            context,
            ty,
            not_send,
            message: message.into(),
        }
    }

    fn require(&mut self, node: NodeId, context: Option<BodyKey>, ty: TypeId) {
        self.requirements.push(Requirement { node, context, ty });
    }

    fn collect(&mut self) {
        // Header requirements are meaningful even without a call site.
        for signature in self.program.signatures().functions() {
            if self.program.is_active(signature.declaration) == Some(false) {
                continue;
            }
            for parameter in signature.receiver.iter().chain(&signature.parameters) {
                if parameter.contract.send {
                    if let Some(ty) = parameter.ty.type_id() {
                        self.require(parameter.declaration, None, ty);
                    } else if !crate::type_analysis::template(self.program, parameter.declaration) {
                        self.errors.push(self.error(
                            parameter.declaration,
                            None,
                            None,
                            None,
                            "missing saved parameter type for send validation",
                        ));
                    }
                }
            }
        }
        self.collect_calls(None);
        for context in self.program.body_types().contexts() {
            self.collect_calls(Some(context));
        }
        // Closure parameter contracts and specialized callable interfaces reuse
        // the same already inferred canonical parameter types.
        let interfaces: Vec<_> = self
            .types
            .iter()
            .filter_map(|(_, ty)| {
                if let Type::Callable(c) = ty {
                    Some(c.clone())
                } else {
                    None
                }
            })
            .collect();
        for callable in interfaces {
            for (&ty, contract) in callable.parameters.iter().zip(&callable.contracts) {
                if contract.send {
                    self.require(callable.declaration, None, ty);
                }
            }
        }
    }

    fn collect_calls(&mut self, context: Option<&BodyTyping>) {
        let table = context
            .map(|c| &c.calls)
            .unwrap_or_else(|| self.program.call_types());
        for call in table.resolved() {
            let key = context.map(|c| c.key.clone());
            let syntax = self
                .program
                .node(call.node_id)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::CallExpression>()
                .unwrap();
            for (index, (&ty, contract)) in call.parameters.iter().zip(&call.contracts).enumerate()
            {
                if contract.send {
                    self.require(syntax.arguments[index].node_id().unwrap(), key.clone(), ty);
                }
            }
            // Bound receivers are omitted from the argument list, but their
            // source contract still applies under the saved substitution.
            if let Some(receiver) = self
                .program
                .member_types()
                .get(call.callee)
                .filter(|_| context.is_none())
                .or_else(|| context.and_then(|c| c.members.get(call.callee)))
                .and_then(|member| member.signature.as_ref())
                .or_else(|| self.program.signature_of(call.declaration))
                .and_then(|s| s.receiver.as_ref())
            {
                if receiver.contract.send {
                    if let Some(source) = receiver.ty.type_id() {
                        match call.substitution.apply(&mut self.types, source) {
                            Ok(ty) => self.require(call.callee, key, ty),
                            Err(e) => self.errors.push(self.error(
                                call.callee,
                                key,
                                None,
                                None,
                                e.to_string(),
                            )),
                        }
                    } else if key.is_some()
                        || !crate::type_analysis::template(self.program, call.callee)
                    {
                        self.errors.push(self.error(
                            call.callee,
                            key,
                            None,
                            None,
                            "missing saved send receiver type",
                        ));
                    }
                }
            }
        }
    }
}

/// Existing symbol links determine capture identity; this does not build ASTs
/// or infer types. Both marker checking and ownership shape construction use it.
pub(crate) fn closure_captures(
    program: &Program,
    declaration: NodeId,
) -> Vec<crate::symbol::SymbolId> {
    if !program
        .node(declaration)
        .is_some_and(|node| node.as_any().is::<ast::ClosureExpression>())
    {
        return vec![];
    }
    let mut pending = vec![declaration];
    let mut nodes = HashSet::new();
    let mut declared = HashSet::new();
    while let Some(node) = pending.pop() {
        nodes.insert(node);
        declared.extend(
            program
                .declared_symbols(node)
                .unwrap_or_default()
                .iter()
                .copied(),
        );
        pending.extend(program.children(node).unwrap_or_default());
    }
    let mut captures: Vec<_> = nodes
        .into_iter()
        .filter_map(|node| program.symbol_of(node))
        .filter(|s| {
            !declared.contains(s)
                && program.symbols().symbol(*s).is_some_and(|d| {
                    matches!(
                        d.kind,
                        crate::symbol::SymbolKind::Variable | crate::symbol::SymbolKind::Parameter
                    )
                })
        })
        .collect();
    captures.sort();
    captures.dedup();
    captures
}

fn id<T: Identified + ?Sized>(node: &T) -> NodeId {
    node.node_id().expect("indexed AST")
}

#[cfg(test)]
mod tests;
