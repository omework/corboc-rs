//! Build written types and parameter contracts from recognized CST productions.
//! All outputs keep source identity/provenance placeholders; none is a semantic
//! TypeId. This module normalizes grammar wrappers and validates qualifier structure,
//! while resolution, inference, finite layouts and ownership eligibility remain
//! later shared-stage responsibilities.

use super::*;

/// Build written type/qualifier structure without performing semantic type resolution or ownership
/// acquisition.
impl Builder {
    /// Translate recognized primitive, named, tuple, sequence and unit type syntax.
    /// Single-child grammar layers are forwarded deliberately; tuple construction
    /// requires multiple elements. The result remains source syntax: no symbol lookup,
    /// TypeId interning, target layout or generic substitution is performed here.
    pub fn ty(&self, node: &cst::Node) -> Result<Type> {
        let kind = match node.production_name() {
            "TYPE_U8" => Some(BuiltinTypeKind::U8),
            "TYPE_U16" => Some(BuiltinTypeKind::U16),
            "TYPE_U32" => Some(BuiltinTypeKind::U32),
            "TYPE_U64" => Some(BuiltinTypeKind::U64),
            "TYPE_USIZE" => Some(BuiltinTypeKind::Usize),
            "TYPE_I8" => Some(BuiltinTypeKind::I8),
            "TYPE_I16" => Some(BuiltinTypeKind::I16),
            "TYPE_I32" => Some(BuiltinTypeKind::I32),
            "TYPE_I64" => Some(BuiltinTypeKind::I64),
            "TYPE_ISIZE" => Some(BuiltinTypeKind::Isize),
            "TYPE_F32" => Some(BuiltinTypeKind::F32),
            "TYPE_F64" => Some(BuiltinTypeKind::F64),
            "TYPE_STR" => Some(BuiltinTypeKind::Str),
            "TYPE_BOOL" => Some(BuiltinTypeKind::Bool),
            "TYPE_CHAR" => Some(BuiltinTypeKind::Char),
            _ => None,
        };
        if let Some(kind) = kind {
            return Ok(Type::Builtin(BuiltinType {
                kind,
                syntax: node.clone(),
                node_id: None,
                scope_id: None,
                span: node.span(),
            }));
        }
        match node.production_name() {
            "UNIT_TYPE" => Ok(Type::Unit(UnitType {
                syntax: node.clone(),
                node_id: None,
                scope_id: None,
                span: node.span(),
            })),
            "SEQUENCE_TYPE" => {
                let mut cursor = Cursor::new(node);
                cursor.expect("LEFT_BRACKET")?;
                let element = Box::new(self.ty(cursor.next()?)?);
                cursor.expect("RIGHT_BRACKET")?;
                cursor.finish()?;
                Ok(Type::Sequence(SequenceType {
                    element,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                }))
            }
            "TYPE_SELF" => Ok(Type::SelfType(SelfType {
                syntax: node.clone(),
                node_id: None,
                scope_id: None,
                span: node.span(),
            })),
            "TYPE" | "NUMERIC_TYPE" | "COMPOUND_LAYOUT_TYPE" => {
                let mut cursor = Cursor::new(node);
                if cursor.take("LEFT_PARENT").is_some() {
                    let mut elements = vec![self.ty(cursor.next()?)?];
                    while cursor.take("COMMA").is_some() {
                        elements.push(self.ty(cursor.next()?)?);
                    }
                    cursor.expect("RIGHT_PARENT")?;
                    cursor.finish()?;
                    if elements.len() < 2 {
                        return Err(error(node, "tuple type requires at least two elements"));
                    }
                    Ok(Type::Tuple(TupleType {
                        elements,
                        syntax: node.clone(),
                        node_id: None,
                        scope_id: None,
                        span: node.span(),
                    }))
                } else {
                    self.ty(single(node)?)
                }
            }
            "SPECIALIZED_STRUCT" | "REMOTE_TYPE" | "STRUCT_NAME" | "FUTURE_TYPE" => {
                Ok(Type::Named(NamedType {
                    path: self.path(node)?,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                }))
            }
            _ => Err(error(node, "unsupported type production")),
        }
    }

    /// Build a field-selected type only from a named or contextual Self base.
    /// Rejecting other bases keeps the grammar's partial-contract domain explicit;
    /// actual field existence, visibility and disjointness are later semantic checks.
    pub fn partial_type(&self, node: &cst::Node) -> Result<PartialType> {
        require(node, "PARTIAL_TYPE")?;
        let mut cursor = Cursor::new(node);
        let base = match self.ty(cursor.next()?)? {
            Type::Named(ty) => PartialTypeBase::Named(ty),
            Type::SelfType(ty) => PartialTypeBase::SelfType(ty),
            _ => return Err(error(node, "partial type requires a named or Self type")),
        };
        let fields = self.partial_fields(cursor.expect("PARTIAL_FIELDS")?)?;
        cursor.finish()?;
        Ok(PartialType {
            base,
            fields,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    /// Preserve one located identifier and its written specialization arguments.
    /// Specialized owner syntax and ordinary bare segments share the same result form,
    /// without deciding which declaration or generic parameter the spelling resolves to.
    pub(super) fn path_segment(&self, node: &cst::Node) -> Result<PathSegment> {
        if node.production_name() == "SPECIALIZED_STRUCT" {
            let mut cursor = Cursor::new(node);
            let name = self.identifier(cursor.expect("STRUCT_NAME")?)?;
            let mut type_arguments = vec![];
            if cursor.take("LEFT_CHEVRON").is_some() {
                type_arguments.push(self.ty(cursor.next()?)?);
                while cursor.take("COMMA").is_some() {
                    type_arguments.push(self.ty(cursor.next()?)?);
                }
                cursor.expect("RIGHT_CHEVRON")?;
            }
            cursor.finish()?;
            Ok(PathSegment {
                name,
                type_arguments,
                syntax: node.clone(),
                node_id: None,
                scope_id: None,
                span: node.span(),
            })
        } else {
            Ok(PathSegment {
                name: self.identifier(node)?,
                type_arguments: vec![],
                syntax: node.clone(),
                node_id: None,
                scope_id: None,
                span: node.span(),
            })
        }
    }

    /// Normalize recognized name/type/variant/future-name paths into ordered segments.
    /// Each segment retains its own generic arguments and location. Duplicate argument
    /// lists are rejected; declaration lookup and concrete substitutions are saved by
    /// later stages rather than being repeated during path inspection.
    pub(super) fn path(&self, node: &cst::Node) -> Result<Path> {
        match node.production_name() {
            "FUTURE_TYPE" => {
                let mut cursor = Cursor::new(node);
                let mut segments = vec![];
                loop {
                    let word = cursor.next()?;
                    let word = if word.production_name() == "FUTURE_NAME" {
                        single(word)?
                    } else {
                        word
                    };
                    let mut segment = self.path_segment(word)?;
                    if let Some(args) = cursor.take("method_type_arguments") {
                        if !segment.type_arguments.is_empty() {
                            return Err(error(args, "path segment already has type arguments"));
                        }
                        segment.type_arguments = self.type_arguments(args)?;
                        segment.span = segment.span.through(args.span());
                        segment.syntax = node.clone();
                    }
                    segments.push(segment);
                    if cursor.take("DOUBLE_COLON").is_none() {
                        break;
                    }
                }
                cursor.finish()?;
                Ok(Path {
                    segments,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                })
            }
            "variant_value" => self.path(single(node)?),
            "NAME" | "CONST_NAME" | "STRUCT_NAME" | "TYPE_SELF" | "SPECIALIZED_STRUCT" => {
                Ok(Path {
                    segments: vec![self.path_segment(node)?],
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                })
            }
            "REMOTE_TYPE" | "SELF_CONST" | "REMOTE_CONST" | "variant_path" => {
                let mut cursor = Cursor::new(node);
                let mut segments = vec![self.path_segment(cursor.next()?)?];
                while cursor.take("DOUBLE_COLON").is_some() {
                    segments.push(self.path_segment(cursor.next()?)?);
                }
                cursor.finish()?;
                Ok(Path {
                    segments,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                })
            }
            _ => Err(error(node, "expected a named path")),
        }
    }

    /// Consume one explicit nonempty angle-bracket argument list and build each
    /// written Type. Full delimiter/trailing-child checks prevent accepting a valid
    /// prefix while silently dropping malformed specialization syntax.
    pub(super) fn type_arguments(&self, node: &cst::Node) -> Result<Vec<Type>> {
        let mut cursor = Cursor::new(node);
        cursor.expect("LEFT_CHEVRON")?;
        let mut arguments = vec![self.ty(cursor.next()?)?];
        while cursor.take("COMMA").is_some() {
            arguments.push(self.ty(cursor.next()?)?);
        }
        cursor.expect("RIGHT_CHEVRON")?;
        cursor.finish()?;
        Ok(arguments)
    }

    /// Build each located nested path in a brace-delimited partial selection.
    /// The builder keeps path order and segment origins; it does not resolve field
    /// symbols, merge overlapping selections or replace holes by a parent selection.
    pub(super) fn partial_fields(&self, node: &cst::Node) -> Result<PartialFields> {
        let mut cursor = Cursor::new(node);
        cursor.expect("LEFT_BRACE")?;
        let mut paths = vec![];
        loop {
            let path = cursor.expect("PARTIAL_FIELD_PATH")?;
            let mut parts = Cursor::new(path);
            let mut segments = vec![self.identifier(parts.expect("NAME")?)?];
            while parts.take("DOT").is_some() {
                segments.push(self.identifier(parts.expect("NAME")?)?);
            }
            parts.finish()?;
            paths.push(FieldPath {
                segments,
                syntax: path.clone(),
                node_id: None,
                scope_id: None,
                span: path.span(),
            });
            if cursor.take("COMMA").is_none() {
                break;
            }
        }
        cursor.expect("RIGHT_BRACE")?;
        cursor.finish()?;
        Ok(PartialFields {
            paths,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    /// Normalize permitted whole-value qualifiers in fixed retain/read/send order.
    /// with contracts use their existing source subset. Extra, duplicate or reordered
    /// children fail strict consumption; no ownership acquisition is executed here.
    pub(super) fn contract(&self, node: &cst::Node) -> Result<OwnershipContract> {
        let mut cursor = qualifier_cursor(node)?;
        let retain = cursor.take("RETAIN").is_some();
        let read = cursor.take("READ").is_some();
        let send = node.production_name() != "WITH_CONTRACT" && cursor.take("SEND").is_some();
        cursor.finish()?;
        Ok(OwnershipContract {
            retain,
            read,
            send,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    /// Normalize restitution-required read/send qualifiers without any retain form.
    /// The representation cannot accept a retaining partial by discarding a token;
    /// finish() rejects every unsupported or misordered qualifier child.
    pub(super) fn partial_contract(&self, node: &cst::Node) -> Result<PartialContract> {
        let mut cursor = qualifier_cursor(node)?;
        let read = cursor.take("READ").is_some();
        let send =
            node.production_name() != "PARTIAL_WITH_CONTRACT" && cursor.take("SEND").is_some();
        cursor.finish()?;
        Ok(PartialContract {
            read,
            send,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    /// Build one named typed parameter and require agreement between its CST contract
    /// and whole/partial type category. Keeping that match explicit prevents a partial
    /// selection from accidentally receiving whole-value retain semantics.
    pub fn parameter(&self, node: &cst::Node) -> Result<Parameter> {
        require(node, "METHOD_IDENTIFIER_PARAM")?;
        let mut cursor = Cursor::new(node);
        let name = self.identifier(cursor.expect("NAME")?)?;
        cursor.expect("COLON")?;
        let contract = cursor.next()?;
        let ty = cursor.next()?;
        cursor.finish()?;
        match (contract.production_name(), ty.production_name()) {
            ("PARAM_CONTRACT", "TYPE") => Ok(Parameter::Whole(WholeParameter {
                name,
                ty: self.ty(ty)?,
                contract: self.contract(contract)?,
                syntax: node.clone(),
                node_id: None,
                scope_id: None,
                span: node.span(),
            })),
            ("PARTIAL_PARAM_CONTRACT", "PARTIAL_TYPE") => {
                Ok(Parameter::Partial(PartialParameter {
                    name,
                    ty: self.partial_type(ty)?,
                    contract: self.partial_contract(contract)?,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                }))
            }
            _ => Err(error(
                node,
                "parameter type and ownership contract do not match",
            )),
        }
    }

    /// Read a whole or partial self contract without inventing a repeated receiver
    /// type. Partial self additionally consumes its exact field paths; enclosing
    /// nominal/feature context later supplies the resolved semantic receiver type.
    pub(super) fn self_parameter(&self, node: &cst::Node) -> Result<SelfParameter> {
        let mut cursor = Cursor::new(node);
        cursor.expect("SELF")?;
        let contract = cursor.next()?;
        let parameter = if contract.production_name() == "PARTIAL_SELF_CONTRACT" {
            SelfParameter::Partial(PartialSelfParameter {
                contract: self.partial_contract(contract)?,
                fields: self.partial_fields(cursor.expect("PARTIAL_FIELDS")?)?,
                syntax: node.clone(),
                node_id: None,
                scope_id: None,
                span: node.span(),
            })
        } else if contract.production_name() == "SELF_CONTRACT" {
            SelfParameter::Whole(WholeSelfParameter {
                contract: self.contract(contract)?,
                syntax: node.clone(),
                node_id: None,
                scope_id: None,
                span: node.span(),
            })
        } else {
            return Err(error(contract, "expected a self ownership contract"));
        };
        cursor.finish()?;
        Ok(parameter)
    }

    /// Consume the recognized comma-separated explicit parameter sequence in order.
    /// The same conversion is reused by free functions, methods and constructors so
    /// parameter positions and qualifier validation cannot drift between those forms.
    pub(super) fn parameters(&self, node: &cst::Node) -> Result<Vec<Parameter>> {
        let mut cursor = Cursor::new(node);
        let mut parameters = vec![];
        while cursor.peek().is_some() {
            parameters.push(self.parameter(cursor.expect("METHOD_IDENTIFIER_PARAM")?)?);
            if cursor.take("COMMA").is_none() {
                break;
            }
        }
        cursor.finish()?;
        Ok(parameters)
    }

    /// Distinguish empty, explicitly typed and inferred closure inputs from their
    /// recognized CST components. An inferred type does not erase its written contract
    /// or identifier origin; contextual type inference occurs in the later type pass.
    pub(super) fn closure_parameters(&self, node: &cst::Node) -> Result<Vec<ClosureParameter>> {
        let mut cursor = Cursor::new(node);
        if cursor.take("DOUBLE_PIPE_OPERATOR").is_some() {
            cursor.finish()?;
            return Ok(vec![]);
        }
        cursor.expect("PIPE")?;
        let mut parameters = vec![];
        while !cursor.is("PIPE") {
            let parameter = cursor.expect("CLOSURE_PARAM")?;
            let mut parts = Cursor::new(parameter);
            let first = parts.next()?;
            if first.production_name() == "METHOD_IDENTIFIER_PARAM" {
                parts.finish()?;
                parameters.push(ClosureParameter::Typed(self.parameter(first)?));
            } else {
                require(first, "NAME")?;
                let name = self.identifier(first)?;
                let contract = parts.expect("INFERRED_PARAM_CONTRACT")?;
                parts.finish()?;
                parameters.push(ClosureParameter::Inferred(InferredParameter {
                    name,
                    contract: self.contract(contract)?,
                    syntax: parameter.clone(),
                    node_id: None,
                    scope_id: None,
                    span: parameter.span(),
                }));
            }
            if cursor.take("COMMA").is_none() {
                break;
            }
        }
        cursor.expect("PIPE")?;
        cursor.finish()?;
        Ok(parameters)
    }
}

/// Expose the actual qualifier list inside self/inferred-parameter colon syntax.
/// Bare self/name permits an empty contract; nonempty qualifiers require the colon
/// and the matching whole/partial wrapper. Return a child cursor only after the
/// outer wrapper has been completely validated.
fn qualifier_cursor(node: &cst::Node) -> Result<Cursor<'_>> {
    let mut cursor = Cursor::new(node);
    if matches!(
        node.production_name(),
        "SELF_CONTRACT" | "PARTIAL_SELF_CONTRACT" | "INFERRED_PARAM_CONTRACT"
    ) {
        if cursor.take("COLON").is_none() {
            if let Some(extra) = cursor.peek() {
                return Err(error(extra, "parameter qualifiers require a colon"));
            }
            return Ok(cursor);
        }
        let inner = cursor.next()?;
        let expected = if node.production_name() == "PARTIAL_SELF_CONTRACT" {
            "NONEMPTY_PARTIAL_PARAM_CONTRACT"
        } else {
            "NONEMPTY_PARAM_CONTRACT"
        };
        if inner.production_name() != expected {
            return Err(error(inner, "expected parameter qualifiers after colon"));
        }
        cursor.finish()?;
        Ok(Cursor::new(inner))
    } else {
        Ok(cursor)
    }
}
