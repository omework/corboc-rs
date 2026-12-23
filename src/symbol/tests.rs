use super::*;

#[test]
fn scope_tree_records_both_directions_without_changing_existing_ids() {
    let mut table = SymbolTable::new();
    let root = table.root_scope();
    let left = table.create_scope(root).unwrap();
    let nested = table.create_scope(left).unwrap();
    let right = table.create_scope(root).unwrap();
    assert_eq!(table.scope(root).unwrap().parent, None);
    assert_eq!(table.scope(root).unwrap().children(), &[left, right]);
    assert_eq!(table.scope(left).unwrap().children(), &[nested]);
    assert_eq!(table.scope(nested).unwrap().parent, Some(left));
    assert_eq!(table.scope(right).unwrap().parent, Some(root));
    assert!(table.scope(right).unwrap().symbols().is_empty());
}

#[test]
fn lexical_lookup_prefers_nearest_declaration_and_never_searches_siblings() {
    let mut table = SymbolTable::new();
    let root = table.root_scope();
    let left = table.create_scope(root).unwrap();
    let nested = table.create_scope(left).unwrap();
    let right = table.create_scope(root).unwrap();
    let global = table
        .declare(root, "count", SymbolKind::Constant, NodeId::new(1))
        .unwrap();
    assert_eq!(table.lookup(nested, "count"), Some(global));
    assert_eq!(table.lookup_local(nested, "count"), None);
    let local = table
        .declare(left, "count", SymbolKind::Variable, NodeId::new(2))
        .unwrap();
    let private = table
        .declare(left, "local", SymbolKind::Variable, NodeId::new(3))
        .unwrap();
    assert_eq!(table.lookup(nested, "count"), Some(local));
    assert_eq!(table.lookup(nested, "local"), Some(private));
    assert_eq!(table.lookup(root, "count"), Some(global));
    assert_eq!(table.lookup(right, "count"), Some(global));
    assert_eq!(table.lookup(right, "local"), None);
    assert_eq!(table.lookup(root, "local"), None);
    assert_eq!(table.lookup(nested, "missing"), None);
}

#[test]
fn duplicate_registration_preserves_the_original_declaration() {
    let mut table = SymbolTable::new();
    let scope = table.root_scope();
    let original = table
        .declare(scope, "main", SymbolKind::Function, NodeId::new(10))
        .unwrap();
    let before = table.clone();
    assert_eq!(
        table.declare(scope, "main", SymbolKind::Variable, NodeId::new(20)),
        Err(SymbolTableError::DuplicateDeclaration {
            scope,
            name: "main".into(),
            existing: original
        }),
    );
    assert_eq!(table, before);
    assert_eq!(table.symbol(original).unwrap().declaration, NodeId::new(10));
}

#[test]
fn invalid_scopes_do_not_allocate_symbols_or_scopes() {
    let mut table = SymbolTable::new();
    let invalid = ScopeId::new(999);
    let before = table.clone();
    assert_eq!(
        table.create_scope(invalid),
        Err(SymbolTableError::InvalidScope(invalid))
    );
    assert_eq!(
        table.declare(invalid, "x", SymbolKind::Variable, NodeId::new(1)),
        Err(SymbolTableError::InvalidScope(invalid))
    );
    assert_eq!(table, before);
    assert_eq!(table.lookup(invalid, "x"), None);
    assert!(table.scope(invalid).is_none());
    assert!(table.symbol(SymbolId::new(999)).is_none());
}

#[test]
fn symbols_keep_stable_ids_and_declaration_order_as_the_table_grows() {
    let mut table = SymbolTable::new();
    let scope = table.root_scope();
    let mut expected = Vec::new();
    for index in 0..100 {
        let declaration = NodeId::new(index + 10);
        let id = table
            .declare(
                scope,
                format!("value_{index}"),
                SymbolKind::Variable,
                declaration,
            )
            .unwrap();
        expected.push((id, declaration));
    }
    assert_eq!(
        table.scope(scope).unwrap().symbols(),
        expected.iter().map(|(id, _)| *id).collect::<Vec<_>>()
    );
    for (index, (id, declaration)) in expected.into_iter().enumerate() {
        let symbol = table.symbol(id).unwrap();
        assert_eq!(symbol.id, id);
        assert_eq!(symbol.scope_id, scope);
        assert_eq!(symbol.declaration, declaration);
        assert_eq!(table.lookup(scope, &format!("value_{index}")), Some(id));
    }
}

#[test]
fn inherited_lookups_follow_late_declarations_shadowing_and_import_origins() {
    let mut symbols = SymbolTable::new();
    let root = symbols.root_scope();
    let child = symbols.create_scope(root).unwrap();
    let nested = symbols.create_scope(child).unwrap();
    let module = symbols.create_module_scope(child);
    assert_eq!(symbols.lookup(nested, "item"), None);
    let outer = symbols
        .declare(root, "item", SymbolKind::Variable, NodeId::new(1))
        .unwrap();
    assert_eq!(symbols.lookup(nested, "item"), Some(outer));
    let previous = symbols.clone();
    let inner = symbols
        .declare(child, "item", SymbolKind::Variable, NodeId::new(2))
        .unwrap();
    assert_eq!(symbols.lookup(nested, "item"), Some(inner));
    assert_eq!(previous.lookup(nested, "item"), Some(outer));
    assert_eq!(symbols.lookup(module, "item"), None);
    assert_eq!(symbols.lookup(nested, "alias"), None);
    symbols
        .alias(child, "alias", outer, NodeId::new(3))
        .unwrap();
    assert_eq!(
        symbols.lookup_binding(nested, "alias"),
        Some((outer, NodeId::new(3)))
    );
    assert_eq!(
        symbols.declared_as(NodeId::new(1), SymbolKind::Variable),
        Some(outer)
    );
    assert_eq!(
        symbols.declared_as(NodeId::new(1), SymbolKind::Function),
        None
    );
}
