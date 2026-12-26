//! Construct precedence-resolved expression trees from recognized CST structure.
//! Forwarding grammar levels are unwrapped iteratively; meaningful operands and
//! postfix operations remain separate located components. Numeric values are not
//! eagerly rounded/parsed, and desugared range calls are built exactly once so later
//! passes can consume the normal saved call rather than reconstruct syntax.

use super::*;

/// Normalize meaningful expression nesting once while preserving original token values and source
/// provenance.
impl Builder {
    /// Remove CST-only forwarding layers, then construct the selected expression form.
    /// Calls/postfix chains, native address operations and layout queries retain normal
    /// subexpressions and locations. This is structural conversion, not a type/callee
    /// resolver, numeric evaluator or native safety check.
    pub fn expression(&self, node: &cst::Node) -> Result<Expression> {
        let node = expression_component(node)?;
        match node.production_name() {
            "unit_expression" => Ok(Expression::Unit(UnitExpression {
                syntax: node.clone(),
                node_id: None,
                scope_id: None,
                span: node.span(),
            })),
            "LITERAL_INT" | "LITERAL_FLOAT" | "LITERAL_BOOL" | "LITERAL_CHAR" | "LITERAL_STR"
            | "TRUE" | "FALSE" => Ok(Expression::Literal(self.literal(node)?)),
            "addrof_expression" => {
                let mut cursor = Cursor::new(node);
                cursor.expect("ADDROF")?;
                cursor.expect("LEFT_PARENT")?;
                let source = Box::new(self.expression(cursor.expect("place_expression")?)?);
                cursor.expect("RIGHT_PARENT")?;
                cursor.finish()?;
                Ok(Expression::AddressOf(AddressOfExpression {
                    source,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                }))
            }
            "valueof_expression" => {
                let mut cursor = Cursor::new(node);
                cursor.expect("VALUEOF")?;
                cursor.expect("LEFT_CHEVRON")?;
                let ty = self.ty(cursor.expect("TYPE")?)?;
                cursor.expect("RIGHT_CHEVRON")?;
                cursor.expect("LEFT_PARENT")?;
                let address = Box::new(self.expression(cursor.expect("expression")?)?);
                cursor.expect("RIGHT_PARENT")?;
                cursor.finish()?;
                Ok(Expression::ValueOf(ValueOfExpression {
                    ty,
                    address,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                }))
            }
            "type_layout_expression" => {
                let mut cursor = Cursor::new(node);
                let target = cursor.next()?;
                let ty = if target.production_name() == "PARTIAL_TYPE" {
                    LayoutType::Partial(self.partial_type(target)?)
                } else {
                    LayoutType::Whole(self.ty(target)?)
                };
                cursor.expect("DOUBLE_COLON")?;
                let property = LayoutProperty::from_name(&text(cursor.expect("LAYOUT_PROPERTY")?))
                    .ok_or_else(|| error(node, "unknown layout property"))?;
                cursor.finish()?;
                Ok(Expression::TypeLayout(TypeLayoutExpression {
                    ty,
                    property,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                }))
            }
            "NAME" | "CONST_NAME" | "STRUCT_NAME" | "SELF_CONST" | "REMOTE_CONST"
            | "variant_value" | "variant_path" | "SPECIALIZED_STRUCT" => {
                let path = self.path(node)?;
                Ok(Expression::Name(NameExpression {
                    path,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                }))
            }
            "SELF" => Ok(Expression::SelfValue(SelfExpression {
                syntax: node.clone(),
                node_id: None,
                scope_id: None,
                span: node.span(),
            })),
            "deref_expression" => {
                // Both explicit forms use the ordinary call and member pipeline.
                // Keep the star as the member's provenance to require a checked deref target.
                let mut cursor = Cursor::new(node);
                let star = cursor.expect("STAR")?;
                let receiver = if cursor.take("LEFT_PARENT").is_some() {
                    let inner = self.expression(cursor.expect("expression")?)?;
                    cursor.expect("RIGHT_PARENT")?;
                    inner
                } else {
                    self.expression(cursor.next()?)?
                };
                cursor.finish()?;
                let member = Expression::FieldAccess(FieldAccessExpression {
                    receiver: Box::new(receiver),
                    field: Identifier {
                        text: "deref".into(),
                        syntax: star.clone(),
                        span: star.span(),
                        node_id: None,
                        scope_id: None,
                    },
                    type_arguments: vec![],
                    syntax: node.clone(),
                    span: node.span(),
                    node_id: None,
                    scope_id: None,
                });
                Ok(Expression::Call(CallExpression {
                    callee: Box::new(member),
                    arguments: vec![],
                    syntax: node.clone(),
                    span: node.span(),
                    node_id: None,
                    scope_id: None,
                }))
            }
            "reference_expression" => self.reference(node),
            "place_expression" | "indexed_place_expression" | "assignment_target" => {
                let place = self.place(node)?;
                let mut value = match place.base {
                    OwnershipTarget::Name(name) => self.name_value(name),
                    OwnershipTarget::SelfValue(value) => Expression::SelfValue(value),
                };
                for projection in place.projections {
                    value = match projection {
                        PlaceProjection::Field(field) => {
                            Expression::FieldAccess(FieldAccessExpression {
                                syntax: node.clone(),
                                node_id: None,
                                scope_id: None,
                                span: value.span().through(field.span),
                                receiver: Box::new(value),
                                field: field.name,
                                type_arguments: vec![],
                            })
                        }
                        PlaceProjection::Index(index) => Expression::Index(IndexExpression {
                            syntax: node.clone(),
                            node_id: None,
                            scope_id: None,
                            span: value.span().through(index.span),
                            receiver: Box::new(value),
                            index: Box::new(index.index),
                        }),
                    };
                }
                Ok(value)
            }
            "range_call" => {
                let mut cursor = Cursor::new(node);
                let mut receiver = self.expression(cursor.expect("reference_expression")?)?;
                if let Some(arguments) = cursor.take("call_arguments") {
                    receiver = Expression::Call(CallExpression {
                        span: receiver.span().through(arguments.span()),
                        callee: Box::new(receiver),
                        arguments: self.call_arguments(arguments)?,
                        syntax: node.clone(),
                        node_id: None,
                        scope_id: None,
                    });
                }
                let expression =
                    self.range_access(receiver, cursor.expect("range_access")?, node)?;
                cursor.finish()?;
                Ok(expression)
            }
            "call" => {
                let mut cursor = Cursor::new(node);
                let callee = self.expression(cursor.expect("call_target")?)?;
                let arguments = self.call_arguments(cursor.expect("call_arguments")?)?;
                cursor.finish()?;
                Ok(Expression::Call(CallExpression {
                    callee: Box::new(callee),
                    arguments,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                }))
            }
            "tuple_expression" => {
                let mut cursor = Cursor::new(node);
                cursor.expect("LEFT_PARENT")?;
                let mut elements = vec![self.expression(cursor.next()?)?];
                while cursor.take("COMMA").is_some() {
                    elements.push(self.expression(cursor.next()?)?);
                }
                cursor.expect("RIGHT_PARENT")?;
                cursor.finish()?;
                if elements.len() < 2 {
                    return Err(error(node, "tuple requires at least two elements"));
                }
                Ok(Expression::Tuple(TupleExpression {
                    elements,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                }))
            }
            "closure_expression" => {
                let mut cursor = Cursor::new(node);
                let parameters = self.closure_parameters(cursor.expect("closure_parameters")?)?;
                let body = self.block(cursor.expect("bloc")?)?;
                cursor.finish()?;
                Ok(Expression::Closure(ClosureExpression {
                    parameters,
                    body,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                }))
            }
            "await_expression" => {
                let mut cursor = Cursor::new(node);
                let operand = if cursor.take("LEFT_PARENT").is_some() {
                    let operand = self.expression(cursor.expect("expression")?)?;
                    cursor.expect("RIGHT_PARENT")?;
                    operand
                } else {
                    self.expression(cursor.next()?)?
                };
                cursor.expect("DOT")?;
                cursor.expect("AWAIT")?;
                cursor.finish()?;
                Ok(Expression::Await(AwaitExpression {
                    operand: Box::new(operand),
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                }))
            }
            "question_expression" => {
                let mut cursor = Cursor::new(node);
                let mut operand = self.expression(cursor.expect("question_operand")?)?;
                let mut span = node
                    .children()
                    .first()
                    .map(cst::Node::span)
                    .unwrap_or(node.span());
                let mut count = 0;
                while let Some(suffix) = cursor.take("question_suffix") {
                    span = span.through(suffix.span());
                    operand = Expression::Question(QuestionExpression {
                        operand: Box::new(operand),
                        suffix: self.question_suffix(suffix)?,
                        syntax: node.clone(),
                        node_id: None,
                        scope_id: None,
                        span,
                    });
                    count += 1;
                }
                cursor.finish()?;
                if count == 0 {
                    return Err(error(node, "missing question suffix"));
                }
                Ok(operand)
            }
            "unary_numeric_expression"
            | "const_unary_numeric_expression"
            | "bool_not_expression" => {
                let mut cursor = Cursor::new(node);
                let first = cursor.next()?;
                let kind = match text(first).as_str() {
                    "-" => UnaryOperatorKind::Negate,
                    "~" => UnaryOperatorKind::BitwiseNot,
                    "!" => UnaryOperatorKind::LogicalNot,
                    _ => return Err(error(first, "unknown unary operator")),
                };
                let operand = self.expression(cursor.next()?)?;
                cursor.finish()?;
                Ok(Expression::Unary(UnaryExpression {
                    operator: UnaryOperator {
                        kind,
                        syntax: first.clone(),
                        node_id: None,
                        scope_id: None,
                        span: first.span(),
                    },
                    operand: Box::new(operand),
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                }))
            }
            "bool_or_expression"
            | "bool_and_expression"
            | "equality_expression"
            | "relational_expression"
            | "bitwise_or_expression"
            | "bitwise_xor_expression"
            | "bitwise_and_expression"
            | "shift_expression"
            | "additive_expression"
            | "multiplicative_expression"
            | "const_bitwise_or_expression"
            | "const_bitwise_xor_expression"
            | "const_bitwise_and_expression"
            | "const_shift_expression"
            | "const_additive_expression"
            | "const_multiplicative_expression" => self.binary(node),
            _ => Err(error(node, "unsupported expression production")),
        }
    }

    /// Left-fold one recognized precedence level while keeping each operator token's
    /// own span. Nested grammar levels provide precedence; forwarding nodes are handled
    /// separately. Intermediate folded nodes retain the enclosing CST but a progressively
    /// larger precise span, rather than inventing CSTs or reassociating the operation.
    fn binary(&self, node: &cst::Node) -> Result<Expression> {
        let mut cursor = Cursor::new(node);
        let first = cursor.next()?;
        let mut span = first.span();
        let mut left = self.expression(first)?;
        while let Some(operator) = cursor.peek() {
            cursor.next()?;
            let kind = match text(operator).as_str() {
                "+" => BinaryOperatorKind::Add,
                "-" => BinaryOperatorKind::Subtract,
                "*" => BinaryOperatorKind::Multiply,
                "/" => BinaryOperatorKind::Divide,
                "%" => BinaryOperatorKind::Remainder,
                "<<" => BinaryOperatorKind::ShiftLeft,
                ">>" => BinaryOperatorKind::ShiftRight,
                "&" => BinaryOperatorKind::BitwiseAnd,
                "^" => BinaryOperatorKind::BitwiseXor,
                "|" => BinaryOperatorKind::BitwiseOr,
                "==" => BinaryOperatorKind::Equal,
                "!=" => BinaryOperatorKind::NotEqual,
                "<" => BinaryOperatorKind::LessThan,
                "<=" => BinaryOperatorKind::LessOrEqual,
                ">" => BinaryOperatorKind::GreaterThan,
                ">=" => BinaryOperatorKind::GreaterOrEqual,
                "&&" => BinaryOperatorKind::LogicalAnd,
                "||" => BinaryOperatorKind::LogicalOr,
                _ => return Err(error(operator, "unknown binary operator")),
            };
            let right = cursor.next()?;
            span = span.through(right.span());
            left = Expression::Binary(BinaryExpression {
                left: Box::new(left),
                operator: BinaryOperator {
                    kind,
                    syntax: operator.clone(),
                    node_id: None,
                    scope_id: None,
                    span: operator.span(),
                },
                right: Box::new(self.expression(right)?),
                syntax: node.clone(),
                node_id: None,
                scope_id: None,
                span,
            });
        }
        Ok(left)
    }

    /// Reuse recognized literal values, decoding text escapes once and retaining
    /// numeric spelling until typing chooses a range/precision. Boolean words must be
    /// valid and a character must decode to one scalar; malformed hand-built CST values
    /// fail even if their outer production name resembles a valid literal.
    pub fn literal(&self, node: &cst::Node) -> Result<Literal> {
        let span = node.span();
        Ok(match node.production_name() {
            "LITERAL" | "LITERAL_NUMERIC" => return self.literal(single(node)?),
            "LITERAL_INT" => Literal::Integer(self.integer(node)),
            "LITERAL_FLOAT" => {
                let spelling = if node.token_value().is_some() {
                    text(node)
                } else {
                    Cursor::new(node).children.into_iter().map(text).collect()
                };
                Literal::Float(FloatLiteral {
                    spelling,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span,
                })
            }
            "LITERAL_BOOL" => return self.literal(single(node)?),
            "TRUE" | "FALSE" => {
                let value = match text(node).as_str() {
                    "true" => true,
                    "false" => false,
                    _ => return Err(error(node, "invalid boolean value in CST")),
                };
                Literal::Boolean(BooleanLiteral {
                    value,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span,
                })
            }
            "LITERAL_STR" => Literal::String(StringLiteral {
                value: decoded(node, '"')?,
                syntax: node.clone(),
                node_id: None,
                scope_id: None,
                span,
            }),
            "LITERAL_CHAR" => {
                let value = decoded(node, '\'')?;
                let mut chars = value.chars();
                let value = chars
                    .next()
                    .ok_or_else(|| error(node, "empty character literal"))?;
                if chars.next().is_some() {
                    return Err(error(
                        node,
                        "character literal contains multiple characters",
                    ));
                }
                Literal::Character(CharacterLiteral {
                    value,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span,
                })
            }
            _ => return Err(error(node, "expected a literal")),
        })
    }

    /// Retain an integer magnitude's existing token spelling and location without
    /// parsing through a host integer. Contextual signedness, minimum signed values,
    /// width and overflow are handled by the later numeric semantic pass.
    pub(super) fn integer(&self, node: &cst::Node) -> IntegerLiteral {
        IntegerLiteral {
            digits: text(node),
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        }
    }

    /// Extract a size annotation's recognized integer magnitude and K/M/G suffix.
    /// Missing/unknown parts are structural errors. Applying the scale and checking
    /// configuration capacity/overflow remain the later policy consumer's job.
    pub(super) fn size(&self, node: &cst::Node) -> Result<SizeLiteral> {
        let number = node
            .children()
            .iter()
            .find(|child| child.production_name() == "LITERAL_INT")
            .ok_or_else(|| error(node, "size literal is missing its integer"))?;
        let suffix = node
            .children()
            .iter()
            .rev()
            .find_map(|child| match child.token_value() {
                Some(TokenValue::Char('K')) => Some(SizeSuffix::K),
                Some(TokenValue::Char('M')) => Some(SizeSuffix::M),
                Some(TokenValue::Char('G')) => Some(SizeSuffix::G),
                _ => None,
            })
            .ok_or_else(|| error(node, "unknown size suffix"))?;
        Ok(SizeLiteral {
            digits: self.integer(number).digits,
            suffix,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    /// Build each recognized argument occurrence once in source order.
    /// The argument wrapper keeps its own location/identity separately from its value;
    /// formal correspondence, generic inference and immediate acquisition are saved
    /// by the later call and ownership stages.
    pub(super) fn call_arguments(&self, node: &cst::Node) -> Result<Vec<CallArgument>> {
        let mut cursor = Cursor::new(node);
        cursor.expect("LEFT_PARENT")?;
        let mut arguments = vec![];
        while !cursor.is("RIGHT_PARENT") {
            let argument = cursor.expect("call_argument")?;
            arguments.push(CallArgument {
                value: self.expression(single(argument)?)?,
                syntax: argument.clone(),
                node_id: None,
                scope_id: None,
                span: argument.span(),
            });
            if cursor.take("COMMA").is_none() {
                break;
            }
        }
        cursor.expect("RIGHT_PARENT")?;
        cursor.finish()?;
        Ok(arguments)
    }

    /// Retain default propagation versus continue/break/return actions after ?.
    /// An optional return payload stays an expression child of that action so later
    /// control lowering evaluates it only on the triggering variant's path.
    pub(super) fn question_suffix(&self, node: &cst::Node) -> Result<QuestionSuffix> {
        let mut cursor = Cursor::new(node);
        cursor.expect("QUESTION")?;
        let action = if cursor.take("DOT").is_some() {
            let action = cursor.next()?;
            match action.production_name() {
                "CONTINUE" => QuestionAction::Continue,
                "BREAK" => QuestionAction::Break,
                "RETURN" => {
                    let value = if cursor.take("LEFT_PARENT").is_some() {
                        let value = Some(Box::new(self.expression(cursor.next()?)?));
                        cursor.expect("RIGHT_PARENT")?;
                        value
                    } else {
                        None
                    };
                    QuestionAction::Return { value }
                }
                _ => return Err(error(action, "unknown question control action")),
            }
        } else {
            QuestionAction::Propagate
        };
        cursor.finish()?;
        Ok(QuestionSuffix {
            action,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    /// Wrap an already-built identifier as an ordinary one-segment value path.
    /// Reuse its CST/range for the intermediate path components; do not resolve the
    /// name, clone its declaration or reconstruct a lexical token from its text.
    pub(super) fn name_value(&self, name: Identifier) -> Expression {
        let span = name.span;
        let syntax = name.syntax.clone();
        Expression::Name(NameExpression {
            path: Path {
                segments: vec![PathSegment {
                    name,
                    type_arguments: vec![],
                    syntax: syntax.clone(),
                    node_id: None,
                    scope_id: None,
                    span,
                }],
                syntax: syntax.clone(),
                node_id: None,
                scope_id: None,
                span,
            },
            syntax: syntax.clone(),
            node_id: None,
            scope_id: None,
            span,
        })
    }

    /// Normalize `receiver[start..end]` once into the ordinary `range(start, end)` call.
    /// Receiver and endpoint expressions occur only under that call, retaining original
    /// source ranges and the range token as the selected method name's provenance.
    /// No type-name-based storage rule or interval unit is decided here.
    pub(super) fn range_access(
        &self,
        receiver: Expression,
        range: &cst::Node,
        syntax: &cst::Node,
    ) -> Result<Expression> {
        let mut cursor = Cursor::new(range);
        cursor.expect("LEFT_BRACKET")?;
        let start = cursor.expect("call_argument")?;
        let operator = cursor.expect("RANGE_ACCESS_OPERATOR")?;
        let end = cursor.expect("call_argument")?;
        cursor.expect("RIGHT_BRACKET")?;
        cursor.finish()?;
        let span = receiver.span().through(range.span());
        // Syntactic method selection is built here once. Subsequent stages use
        // the ordinary indexed call tree, never recreate or parse a call.
        let callee = Expression::FieldAccess(FieldAccessExpression {
            receiver: Box::new(receiver),
            field: Identifier {
                text: "range".into(),
                syntax: operator.clone(),
                node_id: None,
                scope_id: None,
                span: operator.span(),
            },
            type_arguments: vec![],
            syntax: syntax.clone(),
            node_id: None,
            scope_id: None,
            span,
        });
        let arguments = [start, end]
            .into_iter()
            .map(|argument| {
                Ok(CallArgument {
                    value: self.expression(single(argument)?)?,
                    syntax: argument.clone(),
                    node_id: None,
                    scope_id: None,
                    span: argument.span(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Expression::RangeAccess(RangeAccessExpression {
            call: CallExpression {
                callee: Box::new(callee),
                arguments,
                syntax: syntax.clone(),
                node_id: None,
                scope_id: None,
                span,
            },
            syntax: syntax.clone(),
            node_id: None,
            scope_id: None,
            span,
        }))
    }

    /// Build the historical reference_expression production as a name/self and
    /// ordered call/member/question/range postfix chain. Despite the production name,
    /// this creates no Corbo source reference or borrowing type. Each intermediate node
    /// reuses existing CST provenance and extends only its covered source range.
    fn reference(&self, node: &cst::Node) -> Result<Expression> {
        let mut cursor = Cursor::new(node);
        let base = cursor.next()?;
        let mut value = if base.production_name() == "LEFT_PARENT" {
            let value = self.expression(cursor.expect("deref_expression")?)?;
            cursor.expect("RIGHT_PARENT")?;
            value
        } else if base.production_name() == "SELF" {
            Expression::SelfValue(SelfExpression {
                syntax: base.clone(),
                node_id: None,
                scope_id: None,
                span: base.span(),
            })
        } else {
            let mut segments = vec![self.path_segment(base)?];
            let mut span = base.span();
            if let Some(arguments) = cursor.take("method_type_arguments") {
                let segment = segments.last_mut().unwrap();
                if !segment.type_arguments.is_empty() {
                    return Err(error(arguments, "path segment already has type arguments"));
                }
                segment.type_arguments = self.type_arguments(arguments)?;
                segment.span = segment.span.through(arguments.span());
                segment.syntax = node.clone();
                span = span.through(arguments.span());
            }
            while cursor.take("DOUBLE_COLON").is_some() {
                let segment = cursor.next()?;
                span = span.through(segment.span());
                let mut segment = self.path_segment(segment)?;
                if let Some(arguments) = cursor.take("method_type_arguments") {
                    if !segment.type_arguments.is_empty() {
                        return Err(error(arguments, "path segment already has type arguments"));
                    }
                    segment.type_arguments = self.type_arguments(arguments)?;
                    segment.span = segment.span.through(arguments.span());
                    segment.syntax = node.clone();
                    span = span.through(arguments.span());
                }
                segments.push(segment);
            }
            Expression::Name(NameExpression {
                path: Path {
                    segments,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span,
                },
                syntax: node.clone(),
                node_id: None,
                scope_id: None,
                span,
            })
        };
        while cursor.peek().is_some() {
            if let Some(arguments) = cursor.take("call_arguments") {
                value = Expression::Call(CallExpression {
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: value.span().through(arguments.span()),
                    callee: Box::new(value),
                    arguments: self.call_arguments(arguments)?,
                });
            }
            if let Some(range) = cursor.take("range_access") {
                value = self.range_access(value, range, node)?;
                continue;
            }
            while let Some(suffix) = cursor.take("question_suffix") {
                value = Expression::Question(QuestionExpression {
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: value.span().through(suffix.span()),
                    operand: Box::new(value),
                    suffix: self.question_suffix(suffix)?,
                });
            }
            cursor.expect("DOT")?;
            let field = self.identifier(cursor.expect("NAME")?)?;
            let (type_arguments, last) =
                if let Some(arguments) = cursor.take("method_type_arguments") {
                    (self.type_arguments(arguments)?, arguments.span())
                } else {
                    (vec![], field.span)
                };
            value = Expression::FieldAccess(FieldAccessExpression {
                syntax: node.clone(),
                node_id: None,
                scope_id: None,
                span: value.span().through(last),
                receiver: Box::new(value),
                field,
                type_arguments,
            });
        }
        Ok(value)
    }
}

/// Iteratively remove precedence/forwarding nodes that carry only one expression.
/// Parentheses are validated but need no extra AST node. Real operators/postfix
/// structure stop unwrapping, so recursion depth follows meaningful expression
/// nesting instead of every grammar forwarding layer.
fn expression_component(mut node: &cst::Node) -> Result<&cst::Node> {
    loop {
        match node.production_name() {
            "LITERAL"
            | "LITERAL_NUMERIC"
            | "call_target"
            | "question_operand"
            | "assignment_value"
            | "expression"
            | "arithmetical_operation"
            | "boolean_operation"
            | "const_expression"
            | "const_arithmetical_operation"
            | "SYSTEM_BOOL_OPERATION" => {
                node = single(node)?;
            }
            "primary_expression" | "const_numeric_operand" => {
                let mut cursor = Cursor::new(node);
                let child = if cursor.take("LEFT_PARENT").is_some() {
                    let child = cursor.next()?;
                    cursor.expect("RIGHT_PARENT")?;
                    child
                } else {
                    cursor.next()?
                };
                cursor.finish()?;
                node = child;
            }
            "unary_numeric_expression"
            | "const_unary_numeric_expression"
            | "bool_not_expression"
            | "bool_or_expression"
            | "bool_and_expression"
            | "equality_expression"
            | "relational_expression"
            | "bitwise_or_expression"
            | "bitwise_xor_expression"
            | "bitwise_and_expression"
            | "shift_expression"
            | "additive_expression"
            | "multiplicative_expression"
            | "const_bitwise_or_expression"
            | "const_bitwise_xor_expression"
            | "const_bitwise_and_expression"
            | "const_shift_expression"
            | "const_additive_expression"
            | "const_multiplicative_expression" => {
                let mut cursor = Cursor::new(node);
                let first = cursor.next()?;
                if cursor.peek().is_some() {
                    return Ok(node);
                }
                node = first;
            }
            _ => return Ok(node),
        }
    }
}

/// Decode supported escapes from the recognized CST's character/word values.
/// Validate the delimiters and reject invalid escape sequences without loading or
/// lexing source again. The original CST remains owned by the resulting literal
/// for spelling-sensitive diagnostics and tools.
fn decoded(node: &cst::Node, delimiter: char) -> Result<String> {
    // These are the already-recognized CST character values. Decoding escapes
    // converts their literal representation; it does not read or lex source.
    let raw = text(node);
    let mut chars = raw.chars();
    if chars.next() != Some(delimiter) || chars.next_back() != Some(delimiter) {
        return Err(error(node, "literal is missing its delimiters"));
    }
    let mut value = String::new();
    while let Some(char) = chars.next() {
        if char != '\\' {
            value.push(char);
            continue;
        }
        value.push(match chars.next() {
            Some('n') => '\n',
            Some('r') => '\r',
            Some('t') => '\t',
            Some('0') => '\0',
            Some('\\') => '\\',
            Some('"') if delimiter == '"' => '"',
            Some('\'') if delimiter == '\'' => '\'',
            _ => return Err(error(node, "invalid literal escape")),
        });
    }
    Ok(value)
}
