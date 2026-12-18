use super::*;

impl Builder {
    pub fn source_file(&self, node: &cst::Node) -> Result<SourceFile> {
        if node.production_name() != "source_file" {
            return Err(error(node, "expected source_file"));
        }
        let mut items = vec![];
        for child in Cursor::new(node).children {
            if self.comment(child) {
                continue;
            }
            items.push(self.item(child)?);
        }
        Ok(SourceFile {
            items,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    fn comment(&self, node: &cst::Node) -> bool {
        node.production_name() == "LINE_COMMENT"
            || (node.production_name() == "package_instruction"
                && single(node).is_ok_and(|node| node.production_name() == "LINE_COMMENT"))
    }

    pub fn item(&self, node: &cst::Node) -> Result<Item> {
        Ok(match node.production_name() {
            "package_instruction" => return self.item(single(node)?),
            "import" => {
                let mut cursor = Cursor::new(node);
                cursor.expect("USE")?;
                let path = self.import_path(cursor.expect("PACKAGE_PATH")?)?;
                cursor.expect("SEMICOLON")?;
                cursor.finish()?;
                Item::Import(Import {
                    path,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                })
            }
            "function_definition" => {
                let mut cursor = Cursor::new(node);
                let header = self.function_header(cursor.expect("function_header_definition")?)?;
                let body = self.block(cursor.expect("bloc")?)?;
                cursor.finish()?;
                Item::Function(FunctionDefinition {
                    header,
                    body,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                })
            }
            "const_definition" => Item::Constant(self.constant(node)?),
            "struct_definition" => Item::Struct(self.structure(node)?),
            "enum_definition" => Item::Enum(self.enumeration(node)?),
            "global_annotation" => Item::Annotation(self.annotation(node)?),
            "conditional_package_section" => {
                let mut cursor = Cursor::new(node);
                let condition =
                    self.conditional_annotation(cursor.expect("CONDITIONAL_ANNOTATION")?)?;
                let mut items = vec![];
                while !cursor.is("SHARP") {
                    let item = cursor.next()?;
                    if !self.comment(item) {
                        items.push(self.item(item)?);
                    }
                }
                closing_conditional(&mut cursor)?;
                cursor.finish()?;
                Item::Conditional(ConditionalPackageSection {
                    condition,
                    items,
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                })
            }
            _ => return Err(error(node, "unsupported item production")),
        })
    }

    fn import_path(&self, node: &cst::Node) -> Result<ImportPath> {
        let mut cursor = Cursor::new(node);
        let mut segments = vec![self.identifier(cursor.next()?)?];
        let mut group = None;
        while cursor.take("DOUBLE_COLON").is_some() {
            let part = cursor.next()?;
            if part.production_name() == "PACKAGE_SYMBOL_GROUP" {
                let mut parts = Cursor::new(part);
                parts.expect("LEFT_BRACE")?;
                let mut paths = vec![self.import_path(parts.expect("PACKAGE_PATH")?)?];
                while parts.take("COMMA").is_some() {
                    paths.push(self.import_path(parts.expect("PACKAGE_PATH")?)?);
                }
                parts.expect("RIGHT_BRACE")?;
                parts.finish()?;
                group = Some(ImportGroup {
                    paths,
                    syntax: part.clone(),
                    node_id: None,
                    scope_id: None,
                    span: part.span(),
                });
                break;
            }
            segments.push(self.identifier(part)?);
        }
        cursor.finish()?;
        Ok(ImportPath {
            segments,
            group,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    pub(super) fn function_header(&self, node: &cst::Node) -> Result<FunctionHeaderDefinition> {
        let mut cursor = Cursor::new(node);
        let mut annotations = vec![];
        while let Some(annotation) = cursor.take("function_annotation") {
            annotations.push(self.annotation(annotation)?);
        }
        let visibility = visibility(&mut cursor);
        let is_async = cursor.take("ASYNC").is_some();
        cursor.expect("FN")?;
        let name = self.identifier(cursor.expect("NAME")?)?;
        cursor.expect("LEFT_PARENT")?;
        let parameters = self.parameters(cursor.expect("FUNCTION_PARAMS")?)?;
        cursor.expect("RIGHT_PARENT")?;
        let return_type = self.return_type(cursor.expect("FUNCTION_RETURN_TYPE")?)?;
        cursor.finish()?;
        Ok(FunctionHeaderDefinition {
            name,
            visibility,
            is_async,
            annotations,
            parameters,
            return_type,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    pub(super) fn method_header(&self, node: &cst::Node) -> Result<MethodHeaderDefinition> {
        let mut cursor = Cursor::new(node);
        let mut annotations = vec![];
        while let Some(annotation) = cursor.take("method_annotation") {
            annotations.push(self.annotation(annotation)?);
        }
        let visibility = visibility(&mut cursor);
        let is_async = cursor.take("ASYNC").is_some();
        cursor.expect("FN")?;
        let name = self.identifier(cursor.expect("NAME")?)?;
        cursor.expect("LEFT_PARENT")?;
        let list = cursor.expect("METHOD_PARAMS")?;
        let mut list = Cursor::new(list);
        let (receiver, parameters) = if let Some(parameters) = list.take("FUNCTION_PARAMS") {
            (None, self.parameters(parameters)?)
        } else {
            let receiver = self.self_parameter(list.expect("METHOD_SELF_PARAM")?)?;
            let mut parameters = vec![];
            while list.take("COMMA").is_some() {
                parameters.push(self.parameter(list.expect("METHOD_IDENTIFIER_PARAM")?)?);
            }
            (Some(receiver), parameters)
        };
        list.finish()?;
        cursor.expect("RIGHT_PARENT")?;
        let return_type = self.return_type(cursor.expect("FUNCTION_RETURN_TYPE")?)?;
        cursor.finish()?;
        Ok(MethodHeaderDefinition {
            name,
            visibility,
            is_async,
            annotations,
            receiver,
            parameters,
            return_type,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    fn return_type(&self, node: &cst::Node) -> Result<Option<Type>> {
        let mut cursor = Cursor::new(node);
        let ty = cursor.peek().map(|_| self.ty(cursor.next()?)).transpose()?;
        cursor.finish()?;
        Ok(ty)
    }

    pub(super) fn generic_declaration(&self, node: &cst::Node) -> Result<GenericTypeDeclaration> {
        let mut cursor = Cursor::new(node);
        let name = self.identifier(cursor.expect("STRUCT_NAME")?)?;
        let mut parameters = vec![];
        if cursor.take("LEFT_CHEVRON").is_some() {
            parameters.push(self.identifier(cursor.expect("STRUCT_NAME")?)?);
            while cursor.take("COMMA").is_some() {
                parameters.push(self.identifier(cursor.expect("STRUCT_NAME")?)?);
            }
            cursor.expect("RIGHT_CHEVRON")?;
        }
        cursor.finish()?;
        Ok(GenericTypeDeclaration {
            name,
            parameters,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    pub(super) fn constant(&self, node: &cst::Node) -> Result<ConstantDefinition> {
        let mut cursor = Cursor::new(node);
        let header = cursor.expect("CONST_DEFINITION_HEADER")?;
        let mut parts = Cursor::new(header);
        let configurable =
            parts
                .take("CONFIGURABLE_ANNOTATION")
                .map(|node| ConfigurableAnnotation {
                    syntax: node.clone(),
                    node_id: None,
                    scope_id: None,
                    span: node.span(),
                });
        let visibility = visibility(&mut parts);
        parts.expect("CONST")?;
        let name = self.identifier(parts.expect("CONST_NAME")?)?;
        parts.expect("COLON")?;
        let ty = self.ty(parts.next()?)?;
        parts.finish()?;
        let header = ConstantHeader {
            name,
            visibility,
            ty,
            configurable,
            syntax: header.clone(),
            node_id: None,
            scope_id: None,
            span: header.span(),
        };
        cursor.expect("EQUAL")?;
        let value = self.expression(cursor.expect("const_expression")?)?;
        cursor.expect("SEMICOLON")?;
        cursor.finish()?;
        Ok(ConstantDefinition {
            header,
            value,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    fn non_send_qualifier(&self, node: &cst::Node) -> Result<NonSendQualifier> {
        let mut cursor = Cursor::new(node);
        if node.production_name() == "NON_SEND_QUALIFIER" {
            cursor.expect("COLON")?;
        } else {
            require(node, "NON_SEND_MARKER")?;
        }
        cursor.expect("EXCLAMATION")?;
        cursor.expect("SEND")?;
        cursor.finish()?;
        Ok(NonSendQualifier {
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    fn type_qualifiers(
        &self,
        cursor: &mut Cursor<'_>,
    ) -> Result<(Option<ReadQualifier>, Option<NonSendQualifier>)> {
        let Some(node) = cursor.take("TYPE_QUALIFIERS") else {
            return Ok((None, None));
        };
        let mut parts = Cursor::new(node);
        let read = if let Some(node) = parts.take("READ_QUALIFIER") {
            let mut qualifier = Cursor::new(node);
            qualifier.expect("COLON")?;
            qualifier.expect("READ")?;
            qualifier.finish()?;
            Some(ReadQualifier {
                syntax: node.clone(),
                node_id: None,
                scope_id: None,
                span: node.span(),
            })
        } else {
            None
        };
        let not_send = if parts.peek().is_some() {
            Some(self.non_send_qualifier(parts.next()?)?)
        } else {
            None
        };
        parts.finish()?;
        Ok((read, not_send))
    }

    pub(super) fn structure(&self, node: &cst::Node) -> Result<StructDefinition> {
        let mut cursor = Cursor::new(node);
        let mut annotations = vec![];
        while let Some(annotation) = cursor.take("struct_annotation") {
            annotations.push(self.annotation(annotation)?);
        }
        let struct_visibility = visibility(&mut cursor);
        cursor.expect("TYPE_STRUCT")?;
        let name = self.identifier(cursor.expect("STRUCT_NAME")?)?;
        let (read, not_send) = self.type_qualifiers(&mut cursor)?;
        cursor.expect("LEFT_BRACE")?;
        let mut members = vec![];
        while !cursor.is("RIGHT_BRACE") {
            let member = cursor.next()?;
            members.push(match member.production_name() {
                "const_definition" => StructMember::Constant(self.constant(member)?),
                "STRUCT_FIELD_DEFINITION" => {
                    let mut field = Cursor::new(member);
                    let visibility = visibility(&mut field);
                    let name = self.identifier(field.expect("NAME")?)?;
                    field.expect("COLON")?;
                    let ty = self.ty(field.next()?)?;
                    field.expect("SEMICOLON")?;
                    field.finish()?;
                    StructMember::Field(StructFieldDefinition {
                        name,
                        visibility,
                        ty,
                        syntax: member.clone(),
                        node_id: None,
                        scope_id: None,
                        span: member.span(),
                    })
                }
                "constructor_definition" => {
                    let mut constructor = Cursor::new(member);
                    let visibility = visibility(&mut constructor);
                    let keyword = constructor.expect("NEW")?;
                    let name = self.identifier(keyword)?;
                    constructor.expect("LEFT_PARENT")?;
                    let parameters = self.parameters(constructor.expect("FUNCTION_PARAMS")?)?;
                    constructor.expect("RIGHT_PARENT")?;
                    let body = self.block(constructor.expect("bloc")?)?;
                    constructor.finish()?;
                    StructMember::Constructor(ConstructorDefinition {
                        name,
                        visibility,
                        parameters,
                        body,
                        receiver: WholeSelfParameter {
                            contract: OwnershipContract {
                                retain: false,
                                read: false,
                                send: false,
                                syntax: keyword.clone(),
                                node_id: None,
                                scope_id: None,
                                span: keyword.span(),
                            },
                            syntax: keyword.clone(),
                            node_id: None,
                            scope_id: None,
                            span: keyword.span(),
                        },
                        syntax: member.clone(),
                        node_id: None,
                        scope_id: None,
                        span: member.span(),
                    })
                }
                "method_definition" => {
                    let mut method = Cursor::new(member);
                    let header = self.method_header(method.expect("method_header_definition")?)?;
                    let body = self.block(method.expect("bloc")?)?;
                    method.finish()?;
                    StructMember::Method(MethodDefinition {
                        header,
                        body,
                        syntax: member.clone(),
                        node_id: None,
                        scope_id: None,
                        span: member.span(),
                    })
                }
                _ => return Err(error(member, "unsupported struct member")),
            });
        }
        cursor.expect("RIGHT_BRACE")?;
        cursor.finish()?;
        Ok(StructDefinition {
            name,
            visibility: struct_visibility,
            annotations,
            not_send,
            read,
            members,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }

    pub(super) fn enumeration(&self, node: &cst::Node) -> Result<EnumDefinition> {
        let mut cursor = Cursor::new(node);
        let mut annotations = vec![];
        while let Some(node) = cursor.take("enum_annotation") {
            annotations.push(self.annotation(node)?);
        }
        let visibility = visibility(&mut cursor);
        cursor.expect("ENUM")?;
        let declaration = self.generic_declaration(cursor.expect("GENERIC_TYPE_DECLARATION")?)?;
        let (read, not_send) = self.type_qualifiers(&mut cursor)?;
        cursor.expect("LEFT_BRACE")?;
        let mut variants = vec![];
        loop {
            let variant = cursor.expect("enum_variant")?;
            let mut parts = Cursor::new(variant);
            let question =
                parts
                    .take("QUESTION_VARIANT_ANNOTATION")
                    .map(|node| QuestionVariantAnnotation {
                        syntax: node.clone(),
                        node_id: None,
                        scope_id: None,
                        span: node.span(),
                    });
            let name = self.identifier(parts.expect("STRUCT_NAME")?)?;
            let mut payload = vec![];
            if parts.take("LEFT_PARENT").is_some() {
                payload.push(self.ty(parts.next()?)?);
                while parts.take("COMMA").is_some() {
                    payload.push(self.ty(parts.next()?)?);
                }
                parts.expect("RIGHT_PARENT")?;
            }
            parts.finish()?;
            variants.push(EnumVariant {
                name,
                payload,
                question,
                syntax: variant.clone(),
                node_id: None,
                scope_id: None,
                span: variant.span(),
            });
            if cursor.take("COMMA").is_none() || cursor.is("RIGHT_BRACE") {
                break;
            }
        }
        cursor.expect("RIGHT_BRACE")?;
        cursor.finish()?;
        Ok(EnumDefinition {
            annotations,
            not_send,
            read,
            visibility,
            declaration,
            variants,
            syntax: node.clone(),
            node_id: None,
            scope_id: None,
            span: node.span(),
        })
    }
}

fn visibility(cursor: &mut Cursor<'_>) -> Visibility {
    if cursor.take("PUB").is_some() {
        Visibility::Public
    } else {
        Visibility::Private
    }
}

pub(super) fn closing_conditional(cursor: &mut Cursor<'_>) -> Result<()> {
    cursor.expect("SHARP")?;
    cursor.expect("LEFT_PARENT")?;
    cursor.expect("ENDIF")?;
    cursor.expect("RIGHT_PARENT")?;
    Ok(())
}
