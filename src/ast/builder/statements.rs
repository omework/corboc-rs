//! Build instructions, places, conditions and match patterns from recognized CSTs.
//! Assignment operators and selected-place structure remain explicit for subsequent
//! shared ownership lowering. Native text/operands are consumed as already recognized
//! fragments; constructors/locals and conditional sections reuse the same declaration
//! and annotation converters rather than introducing another parsing path.

use super::*;

/// Build executable/control syntax while preserving places and scope boundaries for the shared
/// semantic stages.
impl Builder {
    /// Classify the exact recognized =, := or compound-update token while retaining
    /// its own location. Keeping this component on declarations as well as assignments
    /// prevents later ownership lowering from confusing definitive/scalar-copy
    /// initialization with temporary acquisition.
    fn assignment_operator(&self, node: &cst::Node) -> Result<AssignmentOperator> {
        let kind = match text(node).as_str() {
            "=" => AssignmentOperatorKind::Assign,
            ":=" => AssignmentOperatorKind::Temporary,
            "+=" => AssignmentOperatorKind::Add,
            "-=" => AssignmentOperatorKind::Subtract,
            "*=" => AssignmentOperatorKind::Multiply,
            "/=" => AssignmentOperatorKind::Divide,
            "%=" => AssignmentOperatorKind::Remainder,
            "&=" => AssignmentOperatorKind::BitwiseAnd,
            "|=" => AssignmentOperatorKind::BitwiseOr,
            "^=" => AssignmentOperatorKind::BitwiseXor,
            "<<=" => AssignmentOperatorKind::ShiftLeft,
            ">>=" => AssignmentOperatorKind::ShiftRight,
            _ => return Err(error(node, "unknown assignment operator")),
        };
        Ok(AssignmentOperator {
            kind,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }
    /// Build ordered block annotations, instruction children and an optional final
    /// unterminated expression. The tail stays separate from expression statements;
    /// the caller/type stage checks whether that tail is admissible in its callable
    /// context. No lexical scope is created or exited by constructing this node.
    pub fn block(&self, node: &cst::Node) -> Result<Block> {
        require(node, "bloc")?;
        let mut cursor = Cursor::new(node);
        let mut annotations = vec![];
        while let Some(annotation) = cursor.take("bloc_annotation") {
            annotations.push(self.annotation(annotation)?);
        }
        cursor.expect("LEFT_BRACE")?;
        let mut statements = vec![];
        while let Some(statement) = cursor.take("instruction") {
            statements.push(self.statement(statement)?);
        }
        let tail = if !cursor.is("RIGHT_BRACE") {
            Some(Box::new(self.expression(cursor.expect("expression")?)?))
        } else {
            None
        };
        cursor.expect("RIGHT_BRACE")?;
        cursor.finish()?;
        Ok(Block {
            annotations,
            statements,
            tail,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    /// Convert one recognized instruction, preserving explicit control boundaries,
    /// assignment destinations, native fragments and target-conditional sections.
    /// Expression-statement semicolons are consumed here, while native operand fragments
    /// are already recognized CST children. No body is executed or ownership case rule
    /// implemented by this dispatch.
    pub fn statement(&self, node: &cst::Node) -> Result<Statement> {
        let mut cursor = Cursor::new(node);
        Ok(match node.production_name() {
            "instruction" => {
                let component = cursor.next()?;
                if matches!(
                    component.production_name(),
                    "call" | "question_expression" | "await_expression"
                ) {
                    let expression = self.expression(component)?;
                    cursor.expect("SEMICOLON")?;
                    cursor.finish()?;
                    Statement::Expression(ExpressionStatement {
                        expression,
                        syntax: node.clone(),
                        node_id: None,
                        scope_id: None,
                        span: node.span(),
                    })
                } else {
                    cursor.finish()?;
                    return self.statement(component);
                }
            }
            "range_instruction" => {
                let expression = self.expression(cursor.expect("range_call")?)?;
                cursor.expect("SEMICOLON")?;
                cursor.finish()?;
                Statement::Expression(ExpressionStatement {
                    expression,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                })
            }
            "yield_instruction" => {
                cursor.expect("YIELD")?;
                cursor.expect("SEMICOLON")?;
                cursor.finish()?;
                Statement::Yield(YieldInstruction {
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                })
            }
            "bloc" => Statement::Block(self.block(node)?),
            "var_declaration" => {
                // Local const addrof is a runtime binding with an intrinsically
                // immutable type. Keep it separate from compile-time constants.
                let address = cursor.take("CONST").is_some();
                if !address {
                    cursor.expect("LET")?;
                }
                let binding = if let Some(opening) = cursor.take("LEFT_PARENT") {
                    let mut names = vec![self.identifier(cursor.expect("NAME")?)?];
                    while cursor.take("COMMA").is_some() {
                        names.push(self.identifier(cursor.expect("NAME")?)?);
                    }
                    let closing = cursor.expect("RIGHT_PARENT")?;
                    if names.len() < 2 {
                        return Err(error(node, "tuple binding requires at least two names"));
                    }
                    Binding::Tuple(TupleBinding {
                        names,
                        syntax: node.clone(),
                        node_id: None,
                        scope_id: None,
                        span: opening.span().through(closing.span()),
                    })
                } else {
                    Binding::Name(self.identifier(cursor.expect("NAME")?)?)
                };
                let ty = if cursor.take("COLON").is_some() {
                    if let Some(opening) = cursor.take("LEFT_PARENT") {
                        let mut elements = vec![self.ty(cursor.next()?)?];
                        while cursor.take("COMMA").is_some() {
                            elements.push(self.ty(cursor.next()?)?);
                        }
                        let closing = cursor.expect("RIGHT_PARENT")?;
                        Some(Type::Tuple(TupleType {
                            elements,
                            syntax: node.clone(),
                            node_id: None,
                            scope_id: None,
                            span: opening.span().through(closing.span()),
                        }))
                    } else {
                        Some(self.ty(cursor.next()?)?)
                    }
                } else {
                    None
                };
                let operator = self.assignment_operator(cursor.expect(if address {
                    "EQUAL"
                } else {
                    "INITIALIZATION_OPERATOR"
                })?)?;
                let initializer = self.expression(cursor.next()?)?;
                cursor.expect("SEMICOLON")?;
                cursor.finish()?;
                Statement::Variable(VariableDeclaration {
                    binding,
                    ty,
                    operator,
                    initializer,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                })
            }
            "assignment" => {
                let target = self.place(cursor.expect("assignment_target")?)?;
                let operator = self.assignment_operator(cursor.expect("ASSIGNMENT_OPERATOR")?)?;
                let value = self.expression(cursor.expect("assignment_value")?)?;
                cursor.expect("SEMICOLON")?;
                cursor.finish()?;
                Statement::Assignment(Assignment {
                    target,
                    operator,
                    value,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                })
            }
            "return_instruction" => {
                cursor.expect("RETURN")?;
                let value = if !cursor.is("SEMICOLON") {
                    Some(self.expression(cursor.next()?)?)
                } else {
                    None
                };
                cursor.expect("SEMICOLON")?;
                cursor.finish()?;
                Statement::Return(ReturnInstruction {
                    value,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                })
            }
            "break_instruction" | "continue_instruction" => {
                let is_break = node.production_name() == "break_instruction";
                cursor.expect(if is_break { "BREAK" } else { "CONTINUE" })?;
                cursor.expect("SEMICOLON")?;
                cursor.finish()?;
                if is_break {
                    Statement::Break(BreakInstruction {
                        syntax: node.clone(),
                        node_id: None,
                        scope_id: None,
                        span: node.span(),
                    })
                } else {
                    Statement::Continue(ContinueInstruction {
                        syntax: node.clone(),
                        node_id: None,
                        scope_id: None,
                        span: node.span(),
                    })
                }
            }
            "question_instruction" => {
                let expression = self.expression(cursor.expect("question_expression")?)?;
                cursor.expect("SEMICOLON")?;
                cursor.finish()?;
                Statement::Expression(ExpressionStatement {
                    expression,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                })
            }
            "if_instruction" => {
                cursor.expect("IF")?;
                let condition = self.condition(cursor.expect("control_condition")?)?;
                let body = self.block(cursor.expect("bloc")?)?;
                let otherwise = if cursor.take("ELSE").is_some() {
                    let branch = cursor.next()?;
                    if branch.production_name() == "bloc" {
                        Some(ElseBranch::Block(self.block(branch)?))
                    } else if let Statement::If(branch) = self.statement(branch)? {
                        Some(ElseBranch::If(branch))
                    } else {
                        return Err(error(branch, "expected an else block or if"));
                    }
                } else {
                    None
                };
                cursor.finish()?;
                Statement::If(Box::new(IfInstruction {
                    condition,
                    body,
                    otherwise,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                }))
            }
            "while_instruction" => {
                cursor.expect("WHILE")?;
                let condition = self.condition(cursor.expect("control_condition")?)?;
                let body = self.block(cursor.expect("bloc")?)?;
                cursor.finish()?;
                Statement::While(Box::new(WhileInstruction {
                    condition,
                    body,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                }))
            }
            "loop_instruction" => {
                cursor.expect("LOOP")?;
                let body = self.block(cursor.expect("bloc")?)?;
                cursor.finish()?;
                Statement::Loop(LoopInstruction {
                    body,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                })
            }
            "for_instruction" => {
                cursor.expect("FOR")?;
                let binding = self.identifier(cursor.expect("NAME")?)?;
                cursor.expect("IN")?;
                let iterator = cursor.next()?;
                let iterator = if iterator.production_name() == "range_expression" {
                    ForIterator::Range(self.range(iterator)?)
                } else {
                    ForIterator::Expression(self.expression(iterator)?)
                };
                let body = self.block(cursor.expect("bloc")?)?;
                cursor.finish()?;
                Statement::For(Box::new(ForInstruction {
                    binding,
                    iterator,
                    body,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                }))
            }
            "match_instruction" => {
                cursor.expect("MATCH")?;
                let value = self.expression(cursor.next()?)?;
                cursor.expect("LEFT_BRACE")?;
                let mut arms = vec![];
                loop {
                    let arm = cursor.expect("match_arm")?;
                    let mut parts = Cursor::new(arm);
                    let pattern = self.pattern(parts.expect("match_pattern")?)?;
                    parts.expect("FAT_ARROW")?;
                    let body = self.block(parts.expect("bloc")?)?;
                    parts.finish()?;
                    arms.push(MatchArm {
                        pattern,
                        body,
                        syntax: arm.clone(),
                        node_id: None,
                        scope_id: None,
                        span: arm.span(),
                    });
                    if cursor.take("COMMA").is_none() || cursor.is("RIGHT_BRACE") {
                        break;
                    }
                }
                cursor.expect("RIGHT_BRACE")?;
                cursor.finish()?;
                Statement::Match(Box::new(MatchInstruction {
                    value,
                    arms,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                }))
            }
            "with_instruction" => {
                cursor.expect("WITH")?;
                cursor.expect("LEFT_PARENT")?;
                let mut bindings = vec![];
                loop {
                    let binding = cursor.expect("WITH_PARAM")?;
                    let mut parts = Cursor::new(binding);
                    let contract = parts.next()?;
                    let target = self.ownership_target(parts.next()?)?;
                    bindings.push(if contract.production_name() == "PARTIAL_WITH_CONTRACT" {
                        WithBinding::Partial(PartialWithBinding {
                            contract: self.partial_contract(contract)?,
                            target,
                            fields: self.partial_fields(parts.expect("PARTIAL_FIELDS")?)?,
                            syntax: binding.clone(),
                            node_id: None,
                            scope_id: None,
                            span: binding.span(),
                        })
                    } else if contract.production_name() == "WITH_CONTRACT" {
                        WithBinding::Whole(WholeWithBinding {
                            contract: self.contract(contract)?,
                            target,
                            syntax: binding.clone(),
                            node_id: None,
                            scope_id: None,
                            span: binding.span(),
                        })
                    } else {
                        return Err(error(contract, "expected a with ownership contract"));
                    });
                    parts.finish()?;
                    if cursor.take("COMMA").is_none() {
                        break;
                    }
                }
                cursor.expect("RIGHT_PARENT")?;
                let body = self.block(cursor.expect("bloc")?)?;
                cursor.finish()?;
                Statement::With(WithInstruction {
                    bindings,
                    body,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                })
            }
            "native_instruction" => {
                // The @ marker is an ordinary terminal; the opaque body has
                // already been split into text and operands by the lexer.
                let marker = cursor.next()?;
                if text(marker) != "@" {
                    return Err(error(marker, "expected native marker"));
                }
                let language_node = cursor.expect("NATIVE_LANGUAGE")?;
                let language = match text(language_node).as_str() {
                    "c" => NativeLanguage::C,
                    "c++" => NativeLanguage::Cpp,
                    "asm" => NativeLanguage::Assembly,
                    _ => return Err(error(language_node, "unknown native language")),
                };
                let mut includes = vec![];
                if let Some(headers) = cursor.take("NATIVE_INCLUDES") {
                    for child in headers.children() {
                        if child.production_name() == "LITERAL_STR" {
                            let Expression::Literal(Literal::String(header)) =
                                self.expression(child)?
                            else {
                                unreachable!()
                            };
                            if header.value.is_empty()
                                || !header
                                    .value
                                    .chars()
                                    .all(|c| c.is_ascii_alphanumeric() || "_./:-+".contains(c))
                            {
                                return Err(error(child, "invalid literal native header path"));
                            }
                            includes.push(header);
                        }
                    }
                }
                let body = cursor.expect("NATIVE_BODY")?;
                let body = body
                    .children()
                    .iter()
                    .find(|c| c.production_name() == "__native_body")
                    .ok_or_else(|| error(body, "missing recognized native body"))?;
                let mut parts = vec![];
                for child in body.children() {
                    match child.production_name() {
                        "__native_text" => parts.push(NativePart::Text(NativeText {
                            text: text(child),
                            syntax: child.clone(),
                            node_id: None,
                            scope_id: None,
                            span: child.span(),
                        })),
                        "__native_operand" => {
                            let name = child
                                .children()
                                .iter()
                                .find(|c| c.production_name() == "NAME")
                                .ok_or_else(|| error(child, "missing recognized native operand"))?;
                            let value = if text(name) == "self" {
                                Expression::SelfValue(SelfExpression {
                                    syntax: name.clone(),
                                    node_id: None,
                                    scope_id: None,
                                    span: name.span(),
                                })
                            } else {
                                self.name_value(self.identifier(name)?)
                            };
                            parts.push(NativePart::Operand(value));
                        }
                        _ if child.is_trivia() => {}
                        _ => return Err(error(child, "invalid recognized native body fragment")),
                    }
                }
                cursor.finish()?;
                Statement::Native(NativeInstruction {
                    language,
                    includes,
                    parts,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                })
            }
            "unchecked_instruction" => {
                cursor.expect("UNCHECKED")?;
                let body = self.block(cursor.expect("bloc")?)?;
                cursor.finish()?;
                Statement::Unchecked(UncheckedInstruction {
                    body,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                })
            }
            "conditional_section" => {
                let condition =
                    self.conditional_annotation(cursor.expect("CONDITIONAL_ANNOTATION")?)?;
                let mut statements = vec![];
                while !cursor.is("SHARP") {
                    statements.push(self.statement(cursor.expect("instruction")?)?);
                }
                declarations::closing_conditional(&mut cursor)?;
                cursor.finish()?;
                Statement::Conditional(ConditionalSection {
                    condition,
                    statements,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                })
            }
            "struct_definition" => Statement::Struct(self.structure(node)?),
            "enum_definition" => Statement::Enum(self.enumeration(node)?),
            _ => return Err(error(node, "unsupported statement production")),
        })
    }

    /// Convert only a recognized name/self root for a place or with acquisition.
    /// This keeps arbitrary expression values out of destination-root syntax; the
    /// resolver later identifies the actual declaration in its lexical context.
    pub(super) fn ownership_target(&self, node: &cst::Node) -> Result<OwnershipTarget> {
        if node.production_name() == "SELF" {
            Ok(OwnershipTarget::SelfValue(SelfExpression {
                syntax: node.clone(),
                node_id: None,
                scope_id: None,
                span: node.span(),
            }))
        } else {
            Ok(OwnershipTarget::Name(self.identifier(node)?))
        }
    }

    /// Preserve a destination root and ordered field/index projections, including
    /// index expression subtrees. Projection spans come from the original CST; no
    /// computed coordinate, writable address or owner identity is guessed. Later
    /// lowering must evaluate/freeze the selected receiver/index before competing effects.
    pub fn place(&self, node: &cst::Node) -> Result<PlaceExpression> {
        if node.production_name() == "assignment_target" {
            return self.place(single(node)?);
        }
        if !matches!(
            node.production_name(),
            "place_expression" | "indexed_place_expression"
        ) {
            return Err(error(node, "expected a place expression"));
        }
        let mut cursor = Cursor::new(node);
        let base = self.ownership_target(cursor.next()?)?;
        let mut projections = vec![];
        while cursor.peek().is_some() {
            if let Some(dot) = cursor.take("DOT") {
                let name = self.identifier(cursor.expect("NAME")?)?;
                projections.push(PlaceProjection::Field(FieldProjection {
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: dot.span().through(name.span),
                    name,
                }));
            } else {
                let index = cursor.expect("index_access")?;
                let mut parts = Cursor::new(index);
                parts.expect("LEFT_BRACKET")?;
                let value = self.expression(parts.next()?)?;
                parts.expect("RIGHT_BRACKET")?;
                parts.finish()?;
                projections.push(PlaceProjection::Index(IndexProjection {
                    index: value,
                    syntax: index.clone(),
                    node_id: None,
                    scope_id: None,
                    span: index.span(),
                }));
            }
        }
        Ok(PlaceExpression {
            base,
            projections,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    /// Distinguish Boolean expressions from the supported let-name-equals-call form.
    /// Require a real ordinary/range call for the latter and preserve its binding
    /// occurrence; variant selection, Boolean typing and successful-path scope binding
    /// are performed by the normal later passes.
    fn condition(&self, node: &cst::Node) -> Result<Condition> {
        let node = if node.production_name() == "control_condition" {
            single(node)?
        } else {
            node
        };
        if node.production_name() == "let_condition" {
            let mut cursor = Cursor::new(node);
            cursor.expect("LET")?;
            let binding = self.identifier(cursor.expect("NAME")?)?;
            cursor.expect("EQUAL")?;
            let call = self.expression(cursor.next()?)?;
            if !matches!(call, Expression::Call(_) | Expression::RangeAccess(_)) {
                return Err(error(node, "let condition requires a call"));
            }
            cursor.finish()?;
            Ok(Condition::Let(LetCondition {
                binding,
                call,
                syntax: node.clone(),
                node_id: None,
                scope_id: None,
                span: node.span(),
            }))
        } else {
            Ok(Condition::Expression(self.expression(node)?))
        }
    }

    /// Retain integer for-range endpoint syntax and distinguish .. from ..=.
    /// Parenthesized wrappers contribute their existing syntax/range without changing
    /// the endpoint tree. No loop count, numeric conversion or storage slice is computed.
    fn range(&self, node: &cst::Node) -> Result<RangeExpression> {
        let mut cursor = Cursor::new(node);
        if cursor.take("LEFT_PARENT").is_some() {
            let mut range = self.range(cursor.expect("range_expression")?)?;
            cursor.expect("RIGHT_PARENT")?;
            cursor.finish()?;
            range.span = node.span();
            range.syntax = node.clone();
            return Ok(range);
        }
        let start = self.expression(cursor.next()?)?;
        let operator = cursor.expect("RANGE_OPERATOR")?;
        let inclusive = match text(operator).as_str() {
            ".." => false,
            "..=" => true,
            _ => return Err(error(operator, "unknown range operator")),
        };
        let end = self.expression(cursor.next()?)?;
        cursor.finish()?;
        Ok(RangeExpression {
            start,
            end,
            inclusive,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    /// Build wildcard/name/literal/variant tests, recursively preserving positional
    /// payload patterns. Negative numeric tests keep a separate magnitude so later
    /// typing can handle signed minima. Pattern binding, exhaustiveness and actual
    /// payload acquisitions remain later semantic responsibilities.
    pub fn pattern(&self, node: &cst::Node) -> Result<Pattern> {
        if node.production_name() == "variant_pattern" {
            let mut cursor = Cursor::new(node);
            let path = self.path(cursor.expect("variant_path")?)?;
            let mut arguments = vec![];
            if cursor.take("LEFT_PARENT").is_some() {
                arguments.push(self.pattern(cursor.expect("match_pattern")?)?);
                while cursor.take("COMMA").is_some() {
                    arguments.push(self.pattern(cursor.expect("match_pattern")?)?);
                }
                cursor.expect("RIGHT_PARENT")?;
            }
            cursor.finish()?;
            return Ok(Pattern::Variant(VariantPattern {
                path,
                arguments,
                syntax: node.clone(),
                node_id: None,
                scope_id: None,
                span: node.span(),
            }));
        }
        require(node, "match_pattern")?;
        let mut cursor = Cursor::new(node);
        let first = cursor.next()?;
        let pattern = match first.production_name() {
            "UNDERSCORE" => Pattern::Wildcard(WildcardPattern {
                syntax: first.clone(),
                node_id: None,
                scope_id: None,
                span: first.span(),
            }),
            "NAME" => Pattern::Binding(BindingPattern {
                name: self.identifier(first)?,
                syntax: first.clone(),
                node_id: None,
                scope_id: None,
                span: first.span(),
            }),
            "LITERAL" => Pattern::Literal(LiteralPattern {
                literal: self.literal(first)?,
                syntax: first.clone(),
                node_id: None,
                scope_id: None,
                span: first.span(),
            }),
            "variant_pattern" => self.pattern(first)?,
            "MINUS" => {
                let numeric = self.literal(cursor.expect("LITERAL_NUMERIC")?)?;
                let literal = match numeric {
                    Literal::Integer(value) => NumericLiteral::Integer(value),
                    Literal::Float(value) => NumericLiteral::Float(value),
                    _ => return Err(error(node, "negative pattern requires a numeric literal")),
                };
                Pattern::Negative(NegativePattern {
                    literal,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                })
            }
            _ => return Err(error(node, "unsupported pattern production")),
        };
        cursor.finish()?;
        Ok(pattern)
    }
}
