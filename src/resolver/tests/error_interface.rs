use super::*;

pub(crate) fn standard_program(source: &str) -> Program {
    let mut p = make_program(source);
    let ast = ast::Builder::new()
        .source_file(&cst(
            "source_file",
            "pub enum ErrorValue{Declared}pub struct Error{chain:[ErrorValue];}",
        ))
        .unwrap();
    let std = p.add_module("std", ast).unwrap();
    p.module_packages.insert(std, std);
    p.package_dependencies
        .insert(crate::program::ModuleId::new(0), [std].into());
    p
}

#[test]
fn standard_error_declarations_have_no_automatic_compiler_role() {
    let mut p = standard_program("use std::Error;fn f(error:Error){}");
    Resolver::new().resolve(&mut p).unwrap();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    assert!(p.error_sets().is_none());
    assert!(p.error_representation().is_none());
}

#[test]
fn undeclared_error_value_is_not_synthesized_in_the_standard_package() {
    let mut p = make_program("fn f(){}");
    let file = ast::Builder::new()
        .source_file(&cst("source_file", "pub struct Error{chain:[ErrorValue];}"))
        .unwrap();
    let std = p.add_module("std", file).unwrap();
    p.module_packages.insert(std, std);
    p.package_dependencies
        .insert(crate::program::ModuleId::new(0), [std].into());
    assert!(
        Resolver::new().resolve(&mut p).unwrap_err().iter().any(
            |e| matches!(&e.kind, ResolutionErrorKind::UnknownName{name} if name=="ErrorValue")
        )
    );
}

#[test]
fn explicit_standard_error_types_do_not_absorb_other_declared_errors() {
    let mut p = standard_program(concat!(
        "use std::Error;enum Reason{Bad}",
        "enum Outcome<T,E>{Ok(T),#(?)Err(E)}",
        "fn f()Outcome<(),Error>{return Outcome::Err(Reason::Bad);}"
    ));
    Resolver::new().resolve(&mut p).unwrap();
    assert!(
        crate::type_analysis::TypeAnalyzer::new()
            .resolve(&mut p)
            .is_err()
    );
    assert!(!p.has_type_resolution());
    assert!(p.error_sets().is_none());
    assert!(p.ownership().is_none());
}
