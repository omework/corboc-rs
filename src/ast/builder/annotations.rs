//! Normalize recognized annotation payloads into located AST components.
//! This module checks shape, delimiters and supported spellings but performs no
//! configuration evaluation, type lookup or ownership execution. In particular
//! return annotations preserve declared relationships without inspecting bodies,
//! and recognized lock syntax remains subject to explicit later support checks.

use super::*;

/// Build structured annotation payloads; leave target selection, signature registration and policy
/// support to later passes.
impl Builder {
    /// Build the provisional suffix's alternative/joint grouping and exact located
    /// formal/self field paths. Source relationships contain no conditional clauses.
    /// The builder neither resolves sources to parameters nor infers relationships
    /// from the implementation body; later conformance checks the declared promise.
    pub(super) fn return_annotation(&self, node: &cst::Node) -> Result<ReturnAnnotation> {
        let mut cursor = prefix(node, "return", true)?;
        let relation = cursor.expect("return_relationship")?;
        let mut parts = Cursor::new(relation);
        let relationship = if parts.take("LEFT_PARENT").is_some() {
            ReturnRelationship::Together
        } else {
            ReturnRelationship::OneOf
        };
        let mut sources = vec![];
        loop {
            let source = parts.expect("return_source")?;
            let mut item = Cursor::new(source);
            let partial = item.take("RETURN_PARTIAL").is_some();
            let path = self.return_path(item.expect("return_path")?)?;
            let unique = if let Some(scope) = item.take("return_scope") {
                let mut key = Cursor::new(scope);
                key.expect("IN")?;
                key.expect("RETURN_SCOPE")?;
                key.expect("LEFT_PARENT")?;
                let expression = self.expression(key.expect("expression")?)?;
                key.expect("COLON")?;
                key.expect("RETURN_UNIQUE")?;
                key.expect("RIGHT_PARENT")?;
                key.finish()?;
                Some(expression)
            } else {
                None
            };
            item.finish()?;
            sources.push(ReturnSource {
                path,
                partial,
                unique,
                syntax: source.clone(),
                node_id: None,
                scope_id: None,
                span: source.span(),
            });
            let separator = if relationship == ReturnRelationship::Together {
                "COMMA"
            } else {
                "PIPE"
            };
            if parts.take(separator).is_none() {
                break;
            }
        }
        if relationship == ReturnRelationship::Together {
            parts.expect("RIGHT_PARENT")?;
        }
        parts.finish()?;
        end(cursor)?;
        Ok(ReturnAnnotation {
            relationship,
            sources,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    /// Preserve every segment of a formal/self or nested-field return path.
    /// The first segment uses the recognized identifier/self production; subsequent
    /// segments are field names. No field identity or receiver type is guessed here.
    fn return_path(&self, node: &cst::Node) -> Result<FieldPath> {
        let mut path = Cursor::new(node);
        let mut segments = vec![self.identifier(path.next()?)?];
        while path.take("DOT").is_some() {
            segments.push(self.identifier(path.expect("NAME")?)?);
        }
        path.finish()?;
        Ok(FieldPath {
            segments,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    /// Consume a nonempty is list into ordinary written Type components.
    /// The alternatives are resolved/substituted once by the type stages; this builder
    /// does not test compatibility or silently treat the names as newly declared generics.
    fn type_restriction(&self, node: &cst::Node) -> Result<TypeRestriction> {
        let mut cursor = Cursor::new(node);
        cursor.word("is")?;
        let mut alternatives = vec![self.ty(cursor.expect("TYPE")?)?];
        while cursor.take("PIPE").is_some() {
            alternatives.push(self.ty(cursor.expect("TYPE")?)?);
        }
        cursor.finish()?;
        Ok(TypeRestriction {
            alternatives,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    /// Dispatch recognized annotation syntax, preserving configuration values and
    /// reusing ordinary header/type/expression builders for their contents. Complete
    /// consumption rejects obsolete/unknown forms. Recognition is not a claim that a
    /// later execution stage supports lock/reclamation/runtime policy requests.
    pub fn annotation(&self, node: &cst::Node) -> Result<Annotation> {
        let span = node.span();
        Ok(match node.production_name() {
            "function_annotation"
            | "method_annotation"
            | "struct_annotation"
            | "enum_annotation"
            | "bloc_annotation"
            | "global_annotation" => return self.annotation(single(node)?),
            "TYPE_ANNOTATION" => {
                let mut cursor = prefix(node, "type", true)?;
                let declaration =
                    self.generic_declaration(cursor.expect("GENERIC_TYPE_DECLARATION")?)?;
                let restriction = cursor
                    .take("type_restriction")
                    .map(|node| self.type_restriction(node))
                    .transpose()?;
                end(cursor)?;
                Annotation::Type(TypeAnnotation {
                    declaration,
                    restriction,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span,
                })
            }
            "feature_type_annotation" => {
                let mut cursor = prefix(node, "type", true)?;
                let declaration =
                    self.generic_declaration(cursor.expect("GENERIC_TYPE_DECLARATION")?)?;
                let restriction = cursor
                    .take("type_restriction")
                    .map(|node| self.type_restriction(node))
                    .transpose()?;
                cursor.word("with")?;
                let mut blocks = vec![];
                loop {
                    let block = cursor.expect("feature_type_block")?;
                    let mut parts = Cursor::new(block);
                    parts.expect("LEFT_BRACE")?;
                    let mut members = vec![];
                    while !parts.is("RIGHT_BRACE") {
                        let member = parts.expect("feature_type_member")?;
                        let mut signature = Cursor::new(member);
                        let header = signature.next()?;
                        members.push(match header.production_name() {
                            "function_header_definition" => {
                                FeatureTypeMember::Function(self.function_header(header)?)
                            }
                            "method_header_definition" => {
                                FeatureTypeMember::Method(self.method_header(header)?)
                            }
                            _ => return Err(error(header, "expected a feature signature")),
                        });
                        signature.expect("SEMICOLON")?;
                        signature.finish()?;
                    }
                    parts.expect("RIGHT_BRACE")?;
                    parts.finish()?;
                    blocks.push(FeatureTypeBlock {
                        members,
                        syntax: block.clone(),
                        node_id: None,
                        scope_id: None,
                        span: block.span(),
                    });
                    if cursor.take("PIPE").is_none() {
                        break;
                    }
                }
                end(cursor)?;
                Annotation::FeatureType(FeatureTypeAnnotation {
                    declaration,
                    restriction,
                    blocks,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span,
                })
            }
            "LOCK_ANNOTATION" => {
                end(prefix(node, "lock", false)?)?;
                Annotation::Lock(LockAnnotation {
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span,
                })
            }
            "FREE_PAGES_ANNOTATION" => {
                end(prefix(node, "free_pages", false)?)?;
                Annotation::FreePages(FreePagesAnnotation {
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span,
                })
            }
            "CONFIGURABLE_ANNOTATION" => {
                end(prefix(node, "configurable", false)?)?;
                Annotation::Configurable(ConfigurableAnnotation {
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span,
                })
            }
            "QUESTION_VARIANT_ANNOTATION" => {
                end(prefix(node, "?", false)?)?;
                Annotation::QuestionVariant(QuestionVariantAnnotation {
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span,
                })
            }
            "LOCK_ON_ANNOTATION" => {
                let mut cursor = prefix(node, "lock", true)?;
                cursor.word("on")?;
                cursor.expect("EQUAL")?;
                let target = self.ownership_target(cursor.next()?)?;
                let through_result = if cursor.take("COMMA").is_some() {
                    cursor.word("through_result")?;
                    cursor.expect("EQUAL")?;
                    cursor.word("true")?;
                    true
                } else {
                    false
                };
                end(cursor)?;
                Annotation::LockOn(LockOnAnnotation {
                    target,
                    through_result,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span,
                })
            }
            "STACK_REGION_ANNOTATION" => {
                let mut cursor = prefix(node, "stack_region", true)?;
                cursor.word("max_size")?;
                cursor.expect("EQUAL")?;
                let max_size = self.size(cursor.expect("LITERAL_SIZE")?)?;
                let count = if cursor.take("COMMA").is_some() {
                    cursor.word("count")?;
                    cursor.expect("EQUAL")?;
                    Some(self.integer(cursor.expect("LITERAL_INT")?))
                } else {
                    None
                };
                end(cursor)?;
                Annotation::StackRegion(StackRegionAnnotation {
                    max_size,
                    count,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span,
                })
            }
            "DATASTACK_ANNOTATION" => {
                let mut cursor = prefix(node, "datastack", true)?;
                let mut regions = vec![];
                loop {
                    let spec = cursor.expect("DATASTACK_REGION_SPEC")?;
                    let mut parts = Cursor::new(spec);
                    let key = parts.next()?;
                    let property = match text(key).as_str() {
                        "size" => DataStackProperty::Size,
                        "region_stack_size" => DataStackProperty::RegionStackSize,
                        "region_size" => DataStackProperty::RegionSize,
                        "reclaim_threshold" => DataStackProperty::ReclaimThreshold,
                        "region_reclaim_threshold" => DataStackProperty::RegionReclaimThreshold,
                        _ => return Err(error(key, "unknown data stack property")),
                    };
                    parts.expect("EQUAL")?;
                    let value = self.size(parts.expect("LITERAL_SIZE")?)?;
                    parts.finish()?;
                    regions.push(DataStackRegionSpec {
                        property,
                        value,
                        syntax: spec.clone(),
                        node_id: None,
                        scope_id: None,
                        span: spec.span(),
                    });
                    if cursor.take("COMMA").is_none() {
                        break;
                    }
                }
                end(cursor)?;
                Annotation::DataStack(DataStackAnnotation {
                    regions,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span,
                })
            }
            "ASYNC_POOL_ANNOTATION" => {
                let mut cursor = prefix(node, "async_pool", true)?;
                let mut configurations = vec![];
                loop {
                    let conf = cursor.expect("ASYNC_POOL_CONF")?;
                    let mut parts = Cursor::new(conf);
                    let ty = match self.ty(parts.expect("REMOTE_TYPE")?)? {
                        Type::Named(ty) => ty,
                        _ => return Err(error(conf, "pool type must be named")),
                    };
                    parts.expect("EQUAL")?;
                    let count = self.integer(parts.expect("LITERAL_INT")?);
                    parts.finish()?;
                    configurations.push(AsyncPoolConfiguration {
                        ty,
                        count,
                        syntax: conf.clone(),
                        node_id: None,
                        scope_id: None,
                        span: conf.span(),
                    });
                    if cursor.take("COMMA").is_none() {
                        break;
                    }
                }
                end(cursor)?;
                Annotation::AsyncPool(AsyncPoolAnnotation {
                    configurations,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span,
                })
            }
            "CONDITIONAL_ANNOTATION" => Annotation::Conditional(self.conditional_annotation(node)?),
            "override_annotation" => {
                let mut cursor = prefix(node, "override", true)?;
                let mut overrides = vec![];
                loop {
                    let target = cursor.expect("REMOTE_CONST")?;
                    let path = self.path(target)?;
                    cursor.expect("EQUAL")?;
                    let value = cursor.expect("const_expression")?;
                    overrides.push(OverrideEntry {
                        target: path,
                        value: self.expression(value)?,
                        syntax: node.clone(),
                        node_id: None,
                        scope_id: None,
                        span: target.span().through(value.span()),
                    });
                    if cursor.take("COMMA").is_none() {
                        break;
                    }
                }
                end(cursor)?;
                Annotation::Override(OverrideAnnotation {
                    overrides,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span,
                })
            }
            _ => return Err(error(node, "unsupported annotation production")),
        })
    }

    /// Build a located target-condition annotation using the dedicated system
    /// condition tree. The compilation target is intentionally not evaluated here;
    /// inactive-section selection belongs to later configuration/resolution.
    pub(super) fn conditional_annotation(&self, node: &cst::Node) -> Result<ConditionalAnnotation> {
        let mut cursor = prefix(node, "if", true)?;
        let condition = self.system(cursor.expect("SYSTEM_BOOL_OPERATION")?)?;
        end(cursor)?;
        Ok(ConditionalAnnotation {
            condition,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    /// Convert recognized target comparisons and precedence-grouped AND/OR operands.
    /// Property/value compatibility is checked structurally, while selecting the
    /// actual target is deferred. This never introduces a runtime Boolean expression.
    fn system(&self, node: &cst::Node) -> Result<SystemCondition> {
        let mut cursor = Cursor::new(node);
        match node.production_name() {
            "SYSTEM_BOOL_OPERATION" => self.system(single(node)?),
            "SYSTEM_BOOL_OR_EXPRESSION" | "SYSTEM_BOOL_AND_EXPRESSION" => {
                let first = self.system(cursor.next()?)?;
                if cursor.peek().is_none() {
                    return Ok(first);
                }
                let is_or = node.production_name() == "SYSTEM_BOOL_OR_EXPRESSION";
                let mut operands = vec![first];
                while cursor
                    .take(if is_or {
                        "DOUBLE_PIPE_OPERATOR"
                    } else {
                        "DOUBLE_AMPERSAND_OPERATOR"
                    })
                    .is_some()
                {
                    operands.push(self.system(cursor.next()?)?);
                }
                cursor.finish()?;
                Ok(if is_or {
                    SystemCondition::Or(SystemOrCondition {
                        operands,
                        syntax: node.clone(),
                        node_id: None,
                        scope_id: None,
                        span: node.span(),
                    })
                } else {
                    SystemCondition::And(SystemAndCondition {
                        operands,
                        syntax: node.clone(),
                        node_id: None,
                        scope_id: None,
                        span: node.span(),
                    })
                })
            }
            "SYSTEM_BOOL_OPERAND" => {
                if cursor.take("LEFT_PARENT").is_some() {
                    let condition = self.system(cursor.next()?)?;
                    cursor.expect("RIGHT_PARENT")?;
                    cursor.finish()?;
                    return Ok(condition);
                }
                cursor.word("target")?;
                cursor.expect("DOT")?;
                let property = cursor.next()?;
                let property = match text(property).as_str() {
                    "os" => SystemProperty::Os,
                    "family" => SystemProperty::Family,
                    "arch" => SystemProperty::Arch,
                    _ => return Err(error(property, "unknown system property")),
                };
                let operator = cursor.next()?;
                let operator = match text(operator).as_str() {
                    "==" => SystemEquality::Equal,
                    "!=" => SystemEquality::NotEqual,
                    _ => return Err(error(operator, "unknown system comparison")),
                };
                let value = cursor.next()?;
                let value = match (property, text(value).as_str()) {
                    (SystemProperty::Os, "\"windows\"") => SystemValue::Windows,
                    (SystemProperty::Os, "\"macos\"") => SystemValue::Macos,
                    (SystemProperty::Os, "\"linux\"") => SystemValue::Linux,
                    (SystemProperty::Family, "\"unix\"") => SystemValue::Unix,
                    (SystemProperty::Arch, "\"x86_64\"") => SystemValue::X86_64,
                    (SystemProperty::Arch, "\"aarch64\"") => SystemValue::Aarch64,
                    _ => return Err(error(value, "unknown value for system property")),
                };
                cursor.finish()?;
                Ok(SystemCondition::Comparison(SystemComparison {
                    property,
                    operator,
                    value,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                }))
            }
            _ => Err(error(node, "unsupported system condition production")),
        }
    }
}

/// Validate the shared sharp/parenthesis annotation opening and exact label.
/// The caller specifies whether a colon is required, avoiding divergent ad-hoc
/// prefix handling for otherwise related annotation forms.
fn prefix<'a>(node: &'a cst::Node, label: &str, colon: bool) -> Result<Cursor<'a>> {
    let mut cursor = Cursor::new(node);
    cursor.expect("SHARP")?;
    cursor.expect("LEFT_PARENT")?;
    cursor.word(label)?;
    if colon {
        cursor.expect("COLON")?;
    }
    Ok(cursor)
}

/// Consume the closing annotation parenthesis and reject remaining children.
/// A supported annotation name cannot hide extra unsupported arguments after its
/// recognized payload.
fn end(mut cursor: Cursor<'_>) -> Result<()> {
    cursor.expect("RIGHT_PARENT")?;
    cursor.finish()
}
