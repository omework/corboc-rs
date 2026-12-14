use super::*;

fn file(input: &str) -> ast::SourceFile {
    ast::Builder::new()
        .source_file(&cst("source_file", input))
        .unwrap()
}

fn private_error(program: &mut Program, name: &str) -> ResolutionError {
    let before = program.clone();
    let errors = Resolver::new().resolve(program).unwrap_err();
    let error = errors.into_iter().find(|error| {
        matches!(&error.kind, ResolutionErrorKind::PrivateSymbol {name: actual, ..} if actual == name)
    }).unwrap_or_else(|| panic!("expected a privacy error for {name}"));
    assert_eq!(program.symbols(), before.symbols());
    assert_eq!(program.node_scopes(), before.node_scopes());
    assert_eq!(program.resolutions(), before.resolutions());
    let ResolutionErrorKind::PrivateSymbol { declaration, .. } = error.kind else {
        unreachable!()
    };
    assert!(program.node(declaration).is_some());
    assert_eq!(program.node(error.node_id).unwrap().span(), error.span);
    error
}

#[test]
fn private_members_are_accessible_throughout_the_defining_module() {
    let program = resolve(
        "struct Foo {value:u8;fn get() {return 1;}}struct Bar {fn call() {return Foo::get();}}fn main() {return Foo::get();}",
    );
    let foo = program
        .symbols()
        .lookup(program.root_scope(), "Foo")
        .unwrap();
    let owner = program.symbols().symbol(foo).unwrap();
    assert_eq!(owner.visibility, ast::Visibility::Private);
    let members = owner.member_scope.unwrap();
    for (name, kind) in [("value", SymbolKind::Field), ("get", SymbolKind::Method)] {
        let member = program
            .symbols()
            .symbol(program.symbols().lookup_local(members, name).unwrap())
            .unwrap();
        assert_eq!(member.kind, kind);
        assert_eq!(member.visibility, ast::Visibility::Private);
        assert_eq!(member.module, crate::program::ModuleId::new(0));
    }
}

#[test]
fn crossing_modules_requires_public_owner_and_public_member() {
    for (definition, private) in [
        ("struct Foo {pub fn get() {return 1;}}", "Foo"),
        ("pub struct Foo {fn get() {return 1;}}", "get"),
    ] {
        let mut program = make_program("use util::Foo;fn main() {return Foo::get();}");
        program.add_module("util", file(definition)).unwrap();
        private_error(&mut program, private);
    }
    let mut program = make_program("use util::Foo;fn main() {return Foo::get();}");
    let module = program
        .add_module("util", file("pub struct Foo {pub fn get() {return 1;}}"))
        .unwrap();
    let program = resolve_program(program);
    for symbol in program
        .symbols()
        .symbols()
        .iter()
        .filter(|s| matches!(s.kind, SymbolKind::Struct | SymbolKind::Method))
    {
        assert_eq!(symbol.visibility, ast::Visibility::Public);
        assert_eq!(symbol.module, module);
    }
}

#[test]
fn private_functions_constants_and_enums_cannot_be_used_across_modules() {
    for (definition, name) in [
        ("fn helper() {}", "helper"),
        ("enum Choice {Some(u8),None}", "Choice"),
    ] {
        let mut program = make_program(&format!("use util::{name};"));
        program.add_module("util", file(definition)).unwrap();
        private_error(&mut program, name);
    }
    let mut program = make_program("const COPY:u8=util::LIMIT;");
    program
        .add_module("util", file("const LIMIT:u8=1;"))
        .unwrap();
    private_error(&mut program, "LIMIT");
    let mut program = make_program(
        "use util::{helper,Choice};const COPY:u8=util::LIMIT;fn main() {return helper();}",
    );
    program
        .add_module(
            "util",
            file("pub fn helper() {}pub const LIMIT:u8=1;pub enum Choice {Some(u8),None}"),
        )
        .unwrap();
    resolve_program(program);
}

#[test]
fn enum_variants_inherit_the_owning_enums_visibility() {
    let mut program = make_program("use util::Choice;fn main() {return Choice::Some(1);}");
    let module = program
        .add_module("util", file("pub enum Choice {Some(u8),None}"))
        .unwrap();
    let program = resolve_program(program);
    let variants: Vec<_> = program
        .symbols()
        .symbols()
        .iter()
        .filter(|s| s.kind == SymbolKind::Variant)
        .collect();
    assert_eq!(variants.len(), 2);
    for variant in variants {
        assert_eq!(variant.visibility, ast::Visibility::Public);
        assert_eq!(variant.module, module);
    }
    let local = resolve("enum Choice {Some(u8),None}fn main() {return Choice::Some(1);}");
    assert!(
        local
            .symbols()
            .symbols()
            .iter()
            .filter(|s| s.kind == SymbolKind::Variant)
            .all(|s| s.visibility == ast::Visibility::Private)
    );
}

#[test]
fn imports_do_not_implicitly_reexport_public_symbols() {
    let mut program = make_program("use bridge::helper;");
    let bridge = program
        .add_module(
            "bridge",
            file("use source::helper;fn run() {return helper();}"),
        )
        .unwrap();
    program
        .add_module("source", file("pub fn helper() {} "))
        .unwrap();
    let error = private_error(&mut program, "helper");
    let ResolutionErrorKind::PrivateSymbol { declaration, .. } = error.kind else {
        panic!()
    };
    assert_eq!(program.module_of(declaration), Some(bridge));
    assert!(
        program
            .node(declaration)
            .unwrap()
            .as_any()
            .is::<ast::ImportPath>()
    );
}

#[test]
fn sibling_modules_share_no_private_access_privilege() {
    let mut program = make_program("");
    program.add_module("pkg", file("fn helper() {} ")).unwrap();
    program
        .add_module("pkg::child", file("use pkg::helper;"))
        .unwrap();
    private_error(&mut program, "helper");
    let mut program = make_program("");
    program.add_module("left", file("fn helper() {} ")).unwrap();
    program
        .add_module("right", file("use left::helper;"))
        .unwrap();
    private_error(&mut program, "helper");
}
