use super::*;

impl Pass {
    pub(super) fn layout_name(&mut self, name: &ast::NameExpression, scope: ScopeId) -> bool {
        let segments = &name.path.segments;
        let Some(property) = segments
            .last()
            .and_then(|s| ast::LayoutProperty::from_name(&s.name.text))
        else {
            return false;
        };
        if segments.len() < 2 {
            return false;
        }
        let target = &segments[segments.len() - 2];
        let builtin = if segments.len() == 2 {
            builtin(&segments[0].name.text)
        } else {
            None
        };
        if builtin.is_none() {
            let Some(owner) = self.path_segments(&segments[..segments.len() - 1], scope) else {
                return true;
            };
            let owner = self.symbols.symbol(owner).unwrap();
            if !matches!(
                owner.kind,
                SymbolKind::Struct | SymbolKind::Enum | SymbolKind::TypeParameter
            ) && !self.async_declarations.contains(&owner.declaration)
            {
                // Module constants and other ordinary paths retain their existing semantics.
                return false;
            }
        }
        self.resolutions.bind_layout(
            id(name),
            crate::symbol::LayoutReference {
                target: id(target),
                property,
                builtin,
            },
        );
        true
    }

    pub(super) fn path(&mut self, path: &ast::Path, scope: ScopeId) -> Option<SymbolId> {
        let symbol = self.path_segments(&path.segments, scope)?;
        self.resolutions.bind(id(path), symbol);
        Some(symbol)
    }

    fn path_segments(&mut self, segments: &[ast::PathSegment], scope: ScopeId) -> Option<SymbolId> {
        let first = segments.first()?;
        let mut symbol = if first.name.text == "Self" {
            match self.current_type {
                Some(symbol) => {
                    self.resolutions.bind(id(&first.name), symbol);
                    symbol
                }
                None => {
                    self.errors.push(ResolutionError {
                        node_id: id(&first.name),
                        span: first.name.span,
                        kind: ResolutionErrorKind::UnknownName {
                            name: "Self".into(),
                        },
                    });
                    return None;
                }
            }
        } else {
            self.usage(&first.name, &first.name.text, scope)?
        };
        self.resolutions.bind(id(first), symbol);
        for segment in segments.iter().skip(1) {
            let owner = self.symbols.symbol(symbol).unwrap();
            let Some(members) = owner.member_scope else {
                self.errors.push(ResolutionError {
                    node_id: id(&segment.name),
                    span: segment.name.span,
                    kind: ResolutionErrorKind::NotNamespace {
                        name: owner.name.clone(),
                    },
                });
                return None;
            };
            let Some((member, origin)) = self
                .symbols
                .lookup_local_binding(members, &segment.name.text)
            else {
                self.errors.push(ResolutionError {
                    node_id: id(&segment.name),
                    span: segment.name.span,
                    kind: ResolutionErrorKind::UnknownMember {
                        owner: owner.declaration,
                        name: segment.name.text.clone(),
                    },
                });
                return None;
            };
            if !self.check_access(member, origin, id(&segment.name), segment.name.span) {
                return None;
            }
            symbol = member;
            self.resolutions.bind(id(&segment.name), symbol);
            self.resolutions.bind(id(segment), symbol);
        }
        Some(symbol)
    }
}

fn builtin(name: &str) -> Option<ast::BuiltinTypeKind> {
    use ast::BuiltinTypeKind::*;
    Some(match name {
        "u8" => U8,
        "u16" => U16,
        "u32" => U32,
        "u64" => U64,
        "usize" => Usize,
        "i8" => I8,
        "i16" => I16,
        "i32" => I32,
        "i64" => I64,
        "isize" => Isize,
        "f32" => F32,
        "f64" => F64,
        "str" => Str,
        "bool" => Bool,
        "char" => Char,
        _ => return None,
    })
}
