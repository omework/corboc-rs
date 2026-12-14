use super::*;
use crate::program::{Architecture, OperatingSystem, Target};

fn comparison(property: ast::SystemProperty, value: ast::SystemValue) -> ast::SystemCondition {
    let span = Span::default();
    ast::SystemCondition::Comparison(ast::SystemComparison {
        property,
        operator: ast::SystemEquality::Equal,
        value,
        syntax: crate::cst::Node::from_word("SYSTEM_BOOL_OPERAND", "target", span),
        node_id: None,
        scope_id: None,
        span,
    })
}
fn annotation(condition: ast::SystemCondition) -> ast::ConditionalAnnotation {
    let span = Span::default();
    ast::ConditionalAnnotation {
        condition,
        syntax: crate::cst::Node::from_tree("CONDITIONAL_ANNOTATION", vec![], span),
        node_id: None,
        scope_id: None,
        span,
    }
}
fn package(condition: ast::SystemCondition, source: &str) -> ast::Item {
    let file = ast::Builder::new()
        .source_file(&cst("source_file", source))
        .unwrap();
    let span = Span::default();
    ast::Item::Conditional(ast::ConditionalPackageSection {
        condition: annotation(condition),
        items: file.items,
        syntax: crate::cst::Node::from_tree("conditional_package_section", vec![], span),
        node_id: None,
        scope_id: None,
        span,
    })
}
fn linux() -> Target {
    Target {
        os: OperatingSystem::Linux,
        arch: Architecture::X86_64,
    }
}

#[test]
fn active_package_items_are_selected_before_hoisting_and_duplicates() {
    let builder = ast::Builder::new();
    let mut file = builder
        .source_file(&cst("source_file", "fn main() {return helper();}"))
        .unwrap();
    file.items.push(package(
        comparison(ast::SystemProperty::Os, ast::SystemValue::Linux),
        "fn helper() {return 1;}",
    ));
    file.items.push(package(
        comparison(ast::SystemProperty::Os, ast::SystemValue::Windows),
        "fn helper(value:Missing) {return missing;}use unknown;",
    ));
    let mut program = Program::new(file);
    program.set_target(linux());
    let program = resolve_program(program);
    assert_eq!(
        symbols_used(&program, "helper")[0].kind,
        SymbolKind::Function
    );
    let inactive = id(&program.ast().items[2]);
    assert_eq!(program.is_active(inactive), Some(false));
    let unknown = usages(&program, "missing")[0];
    assert_eq!(program.is_active(unknown), Some(false));
    assert_eq!(program.symbol_of(unknown), None);
    let excluded_type = program
        .node_ids()
        .find(|&node| program.node(node).unwrap().as_any().is::<ast::NamedType>())
        .unwrap();
    assert_eq!(program.is_active(excluded_type), Some(false));
    assert_eq!(program.symbol_of(excluded_type), None);
    assert!(
        program
            .symbols()
            .symbols()
            .iter()
            .all(|symbol| symbol.name != "unknown")
    );
}

#[test]
fn conditional_statements_share_the_enclosing_scope_and_keep_inactive_ast() {
    let builder = ast::Builder::new();
    let mut file = builder
        .source_file(&cst("source_file", "fn main() {return value;}"))
        .unwrap();
    let ast::Item::Function(function) = &mut file.items[0] else {
        panic!()
    };
    let statement = builder
        .statement(&cst("var_declaration", "let value=1;"))
        .unwrap();
    let span = Span::default();
    function.body.statements.insert(
        0,
        ast::Statement::Conditional(ast::ConditionalSection {
            condition: annotation(comparison(
                ast::SystemProperty::Family,
                ast::SystemValue::Unix,
            )),
            statements: vec![statement],
            syntax: crate::cst::Node::from_tree("conditional_section", vec![], span),
            node_id: None,
            scope_id: None,
            span,
        }),
    );
    let mut program = Program::new(file);
    program.set_target(linux());
    let program = resolve_program(program);
    assert_eq!(
        symbols_used(&program, "value")[0].kind,
        SymbolKind::Variable
    );
}

#[test]
fn missing_targets_fail_without_publication_and_target_changes_invalidate_results() {
    let builder = ast::Builder::new();
    let mut file = builder.source_file(&cst("source_file", "")).unwrap();
    file.items.push(package(
        comparison(ast::SystemProperty::Os, ast::SystemValue::Linux),
        "fn linuxonly() {}",
    ));
    let mut program = Program::new(file);
    let node_count = program.node_ids().len();
    let errors = Resolver::new().resolve(&mut program).unwrap_err();
    assert!(matches!(errors[0].kind, ResolutionErrorKind::MissingTarget));
    assert!(!program.is_resolved());
    program.set_target(linux());
    Resolver::new().resolve(&mut program).unwrap();
    assert!(
        program
            .symbols()
            .lookup(program.root_scope(), "linuxonly")
            .is_some()
    );
    program.set_target(Target {
        os: OperatingSystem::Windows,
        arch: Architecture::Aarch64,
    });
    assert_eq!(program.is_active(program.root_node()), None);
    Resolver::new().resolve(&mut program).unwrap();
    assert_eq!(
        program.symbols().lookup(program.root_scope(), "linuxonly"),
        None
    );
    assert_eq!(program.node_ids().len(), node_count);
    assert_eq!(program.is_active(id(&program.ast().items[0])), Some(false));
}

#[test]
fn target_boolean_operations_and_inequality_use_typed_values() {
    let mut architecture = comparison(ast::SystemProperty::Arch, ast::SystemValue::Aarch64);
    let ast::SystemCondition::Comparison(value) = &mut architecture else {
        panic!()
    };
    value.operator = ast::SystemEquality::NotEqual;
    let span = Span::default();
    let condition = ast::SystemCondition::And(ast::SystemAndCondition {
        operands: vec![
            comparison(ast::SystemProperty::Family, ast::SystemValue::Unix),
            architecture,
        ],
        syntax: crate::cst::Node::from_tree("SYSTEM_BOOL_AND_EXPRESSION", vec![], span),
        node_id: None,
        scope_id: None,
        span,
    });
    assert!(linux().matches(&condition));
    assert!(
        !Target {
            os: OperatingSystem::Macos,
            arch: Architecture::Aarch64
        }
        .matches(&condition)
    );
    let alternative = ast::SystemCondition::Or(ast::SystemOrCondition {
        operands: vec![
            comparison(ast::SystemProperty::Os, ast::SystemValue::Windows),
            condition,
        ],
        syntax: crate::cst::Node::from_tree("SYSTEM_BOOL_OR_EXPRESSION", vec![], span),
        node_id: None,
        scope_id: None,
        span,
    });
    assert!(linux().matches(&alternative));
    assert!(
        Target {
            os: OperatingSystem::Windows,
            arch: Architecture::Aarch64
        }
        .matches(&alternative)
    );
    assert!(
        !Target {
            os: OperatingSystem::Macos,
            arch: Architecture::Aarch64
        }
        .matches(&alternative)
    );
}
