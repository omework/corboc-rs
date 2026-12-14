use super::*;
use crate::ast;
use crate::call_typer::CallTyper;
use crate::callable_resolver::CallableResolver;
use crate::member_resolver::MemberResolver;
use crate::value_typer::ValueTyper;
use crate::{
    cst, expression_typer::ExpressionTyper, feature_checker::FeatureChecker,
    generic_resolver::GenericResolver, grammar, operator_typer::OperatorTyper,
    partial_resolver::PartialFieldResolver, resolver::Resolver, type_resolver::TypeResolver,
};
fn cst(root: &str, text: &str) -> cst::Node {
    let mut g = grammar::Parser::new(include_str!("../corbo.ebnf"));
    g.parse().unwrap();
    let mut src = cst::consumer::Source::new(text);
    cst::consumer::Parser::new(g.grammar, &mut src)
        .parse_production(root)
        .unwrap_or_else(|e| panic!("{text}: {e}"))
}
fn file(text: &str) -> ast::SourceFile {
    ast::Builder::new()
        .source_file(&cst("source_file", text))
        .unwrap()
}
fn prepared(mut p: Program) -> Program {
    Resolver::new().resolve(&mut p).unwrap();
    TypeResolver::new().resolve(&mut p).unwrap();
    GenericResolver::new().resolve(&mut p).unwrap();
    PartialFieldResolver::new().resolve(&mut p).unwrap();
    FeatureChecker::new().check(&mut p).unwrap();
    ExpressionTyper::new().resolve(&mut p).unwrap();
    OperatorTyper::new().resolve(&mut p).unwrap();
    MemberResolver::new().resolve(&mut p).unwrap();
    CallableResolver::new().resolve(&mut p).unwrap();
    CallTyper::new().resolve(&mut p).unwrap();
    ValueTyper::new().resolve(&mut p).unwrap();
    p
}

fn resolved(text: &str) -> Program {
    let mut p = prepared(Program::new(file(text)));
    NumericValidator::new().validate(&mut p).unwrap();
    p
}
fn errors(text: &str) -> Vec<NumericError> {
    let mut p = prepared(Program::new(file(text)));
    let old = p.clone();
    let err = NumericValidator::new().validate(&mut p).unwrap_err();
    assert_eq!(p.typing(), old.typing());
    assert_eq!(p.ast(), old.ast());
    err
}
#[test]
fn integer_ranges_and_signed_minima_use_existing_values_and_locations() {
    for (ty, good, bad) in [
        ("u8", "255", "256"),
        ("i8", "127", "128"),
        ("i8", "-128", "-129"),
        ("u64", "18446744073709551615", "18446744073709551616"),
        ("i64", "-9223372036854775808", "-9223372036854775809"),
    ] {
        let p = resolved(&format!("fn main(){{let n:{ty}={good};}}"));
        assert_eq!(p.numeric_values().values().len(), 1);
        let err = errors(&format!("fn main(){{let n:{ty}={bad};}}"));
        assert!(matches!(
            err[0].kind,
            NumericErrorKind::IntegerOverflow { .. }
        ));
        assert!(err[0].span.column > 1);
    }
    assert!(matches!(
        errors("fn main(){let n=9999999999999999999999999999999999999999999999999999999999;}")[0]
            .kind,
        NumericErrorKind::IntegerOverflow { .. }
    ));
}
#[test]
fn float_overflow_uses_the_selected_width() {
    resolved("fn main(){let n:f32=3.0;let m=1.5;}");
    let huge = "9".repeat(45) + ".0";
    assert!(matches!(
        errors(&format!("fn main(){{let n:f32={huge};}}"))[0].kind,
        NumericErrorKind::FloatOverflow { .. }
    ));
    resolved(&format!("fn main(){{let n:f64={huge};}}"));
}
#[test]
fn platform_numeric_ranges_use_explicit_target_and_keep_pending_without_it() {
    let p = resolved("fn main(){let n:usize=1;}");
    assert!(matches!(
        p.numeric_values().deferred().next().unwrap().1,
        PendingNumeric::Target
    ));
    let mut p = Program::new(file("fn main(){let n:usize=18446744073709551615;}"));
    p.set_target(crate::program::Target {
        os: crate::program::OperatingSystem::Linux,
        arch: Architecture::Aarch64,
    });
    let mut p = prepared(p);
    NumericValidator::new().validate(&mut p).unwrap();
    assert_eq!(p.numeric_values().values().len(), 1);
    assert_eq!(p.numeric_values().deferred().len(), 0);
}
#[test]
fn prerequisite_rerun_and_invalidation_are_explicit() {
    let mut p = Program::new(file("fn main(){}"));
    assert!(matches!(
        NumericValidator::new().validate(&mut p).unwrap_err()[0].kind,
        NumericErrorKind::ValueTypesRequired
    ));
    let mut p = resolved("fn main(){let n:i8=-128;}");
    let old = p.clone();
    NumericValidator::new().validate(&mut p).unwrap();
    assert_eq!(p.typing(), old.typing());
    ValueTyper::new().resolve(&mut p).unwrap();
    assert!(!p.has_numeric_values());
    assert!(old.has_numeric_values());
}
