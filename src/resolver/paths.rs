use super::*;

impl Pass {
    pub(super) fn path(&mut self, path: &ast::Path, scope: ScopeId) -> Option<SymbolId> {
        let first = path.segments.first()?;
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
        for segment in path.segments.iter().skip(1) {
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
        self.resolutions.bind(id(path), symbol);
        Some(symbol)
    }
}
