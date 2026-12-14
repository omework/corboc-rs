use super::*;

impl Pass {
    pub(super) fn condition_enabled(
        &mut self,
        node: &dyn Component,
        condition: &ast::ConditionalAnnotation,
        scope: ScopeId,
    ) -> bool {
        self.mark(node, scope);
        self.mark_only(condition, scope);
        let enabled = match self.target {
            Some(target) => target.matches(&condition.condition),
            None => {
                self.errors.push(ResolutionError {
                    node_id: id(condition),
                    span: condition.span,
                    kind: ResolutionErrorKind::MissingTarget,
                });
                false
            }
        };
        if !enabled {
            self.mark_only(node, scope);
            self.inactivate(node);
        }
        enabled
    }

    fn inactivate(&mut self, node: &dyn Component) {
        self.inactive.insert(id(node));
        for child in node.children() {
            self.inactivate(child);
        }
    }

    pub(super) fn active_items<'a>(
        &mut self,
        items: &'a [ast::Item],
        scope: ScopeId,
    ) -> Vec<&'a ast::Item> {
        let mut active = Vec::new();
        for item in items {
            if let ast::Item::Conditional(section) = item {
                if self.condition_enabled(section, &section.condition, scope) {
                    active.extend(self.active_items(&section.items, scope));
                }
            } else {
                active.push(item);
            }
        }
        active
    }
}
