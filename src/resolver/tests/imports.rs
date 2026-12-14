use super::*;

fn file(input: &str) -> ast::SourceFile {
    ast::Builder::new()
        .source_file(&cst("source_file", input))
        .unwrap()
}

#[test]
fn imports_bind_the_original_module_declarations_without_copying_them() {
    let mut program = make_program("use util::helper;fn main() {return helper();}");
    let module = program
        .add_module("util", file("pub fn helper() {return 1;}"))
        .unwrap();
    let program = resolve_program(program);
    let usage = usages(&program, "helper")[0];
    let target = program.symbol_of(usage).unwrap();
    let declaration = program
        .resolved_declaration(usage)
        .unwrap()
        .as_any()
        .downcast_ref::<ast::FunctionDefinition>()
        .unwrap();
    let ast::Item::Function(original) = &program.module_ast(module).unwrap().items[0] else {
        panic!()
    };
    assert!(std::ptr::eq(original, declaration));
    assert_eq!(program.module_of(id(declaration)), Some(module));
    assert_eq!(
        program.symbols().symbol(target).unwrap().kind,
        SymbolKind::Function
    );
    let import = id(&program.ast().items[0]);
    assert_eq!(program.resolutions().import_targets(import), &[target]);
}

#[test]
fn nested_module_groups_and_imported_type_namespaces_resolve() {
    let mut program =
        make_program("use pkg::util::{helper,Foo};fn main() {return Foo::get(helper());}");
    program.add_module("pkg", file("")).unwrap();
    program
        .add_module(
            "pkg::util",
            file(
                "pub fn helper() {return 1;}pub struct Foo {pub fn get(value:u8) {return value;}}",
            ),
        )
        .unwrap();
    let program = resolve_program(program);
    assert_eq!(
        symbols_used(&program, "helper")[0].kind,
        SymbolKind::Function
    );
    let qualified = program
        .node_ids()
        .find(|&node| {
            program
                .node(node)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::NameExpression>()
                .is_some_and(|name| name.path.segments.len() == 2)
        })
        .unwrap();
    assert_eq!(
        program
            .symbols()
            .symbol(program.symbol_of(qualified).unwrap())
            .unwrap()
            .kind,
        SymbolKind::Method
    );
    assert_eq!(
        program
            .resolutions()
            .import_targets(id(&program.ast().items[0]))
            .len(),
        2
    );
}

#[test]
fn chained_imports_reach_a_fixed_point_regardless_of_module_visit_order() {
    let mut program =
        make_program("use alias::helper;use source::alias;fn main() {return helper();}");
    program.add_module("source", file("")).unwrap();
    program
        .add_module("source::alias", file("pub fn helper() {return 1;}"))
        .unwrap();
    let program = resolve_program(program);
    assert_eq!(
        symbols_used(&program, "helper")[0].kind,
        SymbolKind::Function
    );
}

#[test]
fn module_boundaries_prevent_implicit_access_to_parent_module_names() {
    let mut program = make_program("pub fn helper() {return 1;}");
    program
        .add_module("util", file("fn run() {return helper();}"))
        .unwrap();
    let errors = Resolver::new().resolve(&mut program).unwrap_err();
    assert!(matches!(&errors[0].kind, ResolutionErrorKind::UnknownName {name} if name=="helper"));
    let mut program = make_program("pub fn helper() {return 1;}");
    program
        .add_module("util", file("use helper;fn run() {return helper();}"))
        .unwrap();
    resolve_program(program);
}

#[test]
fn missing_cyclic_and_conflicting_imports_are_transactional() {
    for cyclic in [false, true] {
        let mut program = make_program("use left::missing;");
        program
            .add_module(
                "left",
                file(if cyclic { "use right::missing;" } else { "" }),
            )
            .unwrap();
        if cyclic {
            program
                .add_module("right", file("use left::missing;"))
                .unwrap();
        }
        let before = program.clone();
        let errors = Resolver::new().resolve(&mut program).unwrap_err();
        assert!(
            errors
                .iter()
                .all(|error| matches!(error.kind, ResolutionErrorKind::UnresolvedImport { .. }))
        );
        assert_eq!(program.symbols(), before.symbols());
        assert_eq!(program.node_scopes(), before.node_scopes());
    }
    let mut program = make_program("use left::helper;use right::helper;");
    for path in ["left", "right"] {
        program
            .add_module(path, file("pub fn helper() {}"))
            .unwrap();
    }
    let errors = Resolver::new().resolve(&mut program).unwrap_err();
    assert!(matches!(
        errors[0].kind,
        ResolutionErrorKind::DuplicateDeclaration { .. }
    ));
}

#[test]
fn module_registration_keeps_existing_ids_and_invalidates_only_analysis_results() {
    let mut program = resolve("fn main() {} ");
    let root_ids: Vec<_> = program.node_ids().collect();
    let ast_before = program.ast().clone();
    let module = program
        .add_module("util", file("pub fn helper() {}"))
        .unwrap();
    for node in root_ids {
        assert_eq!(program.node(node).unwrap().node_id(), Some(node));
    }
    assert_eq!(program.ast().syntax, ast_before.syntax);
    assert!(program.symbols().symbols().is_empty());
    assert_eq!(
        program.module_of(program.module_root(module).unwrap()),
        Some(module)
    );
    let count = program.node_ids().len();
    assert!(matches!(
        program.add_module("util", file("")),
        Err(crate::program::ProgramError::DuplicateModule(_))
    ));
    assert!(matches!(
        program.add_module("missing::child", file("")),
        Err(crate::program::ProgramError::MissingParentModule(_))
    ));
    assert_eq!(program.node_ids().len(), count);
    let mut program = resolve_program(program);
    let before = program.clone();
    Resolver::new().resolve(&mut program).unwrap();
    assert_eq!(program.symbols(), before.symbols());
    assert_eq!(program.node_scopes(), before.node_scopes());
}
