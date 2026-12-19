use super::*;
use crate::{
    ast::NodeId,
    types::{ErrorTerm, ErrorVariable, ErrorVariableId},
};

fn parsed(source: &str) -> Program {
    let mut grammar = crate::grammar::Parser::new(include_str!("../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut source = crate::cst::consumer::Source::new(source);
    let syntax = crate::cst::consumer::Parser::new(grammar.grammar, &mut source)
        .parse()
        .unwrap();
    Program::new(ast::Builder::new().source_file(&syntax).unwrap())
}
fn typed() -> Program {
    let mut p = parsed("enum Reason{One}fn leaf(){}fn outer(){}");
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    p
}
fn body(p: &Program, name: &str) -> BodyKey {
    let symbol = p.symbols().lookup(p.root_scope(), name).unwrap();
    BodyKey {
        declaration: p.symbols().symbol(symbol).unwrap().declaration,
        arguments: vec![],
    }
}
fn equations(p: &Program) -> (ErrorEquations, ErrorVariableId) {
    let leaf = body(p, "leaf");
    let outer = body(p, "outer");
    let symbol = p.symbols().lookup(p.root_scope(), "Reason").unwrap();
    let ty = p.type_of_symbol(symbol).unwrap();
    let mut graph = ErrorEquations::default();
    let input = graph.variable(ErrorVariable {
        context: leaf.clone(),
        node_id: leaf.declaration,
    });
    let output = graph.variable(ErrorVariable {
        context: outer.clone(),
        node_id: outer.declaration,
    });
    graph
        .add(
            input,
            ErrorTerm::Concrete {
                origin: leaf.declaration,
                ty,
            },
        )
        .unwrap();
    graph
        .add(
            output,
            ErrorTerm::Forward {
                origin: outer.declaration,
                source: input,
            },
        )
        .unwrap();
    (graph, output)
}

#[test]
fn error_inference_publishes_saved_equations_and_types_without_rebuilding_resources() {
    let mut p = typed();
    let ast = p.ast().clone();
    let symbols = p.symbols().clone();
    let resolutions = p.resolutions().clone();
    let types = p.types().clone();
    let (graph, output) = equations(&p);
    ErrorInference::new().resolve(&mut p, &graph).unwrap();
    let saved = p.error_sets().unwrap();
    assert_eq!(saved.equations(), &graph);
    assert_eq!(saved.types(saved.domain(output).unwrap()).unwrap().len(), 1);
    assert_eq!(p.ast(), &ast);
    assert_eq!(p.symbols(), &symbols);
    assert_eq!(p.resolutions(), &resolutions);
    assert_eq!(p.types(), &types);
    assert!(p.has_type_resolution());
    assert_eq!(p.typing().error_sets(), p.error_sets());
    let generation = p.typing().generation().clone();
    assert_eq!(p.error_sets().unwrap(), saved);
    assert!(std::sync::Arc::ptr_eq(&generation, p.typing().generation()));
}

#[test]
fn error_inference_rejects_bad_source_or_type_facts_transactionally() {
    let mut p = typed();
    let (graph, _) = equations(&p);
    ErrorInference::new().resolve(&mut p, &graph).unwrap();
    crate::ownership::OwnershipAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    let before = p.typing().clone();
    let ownership = p.ownership().unwrap() as *const _;
    let mut bad = graph.clone();
    bad.variable(ErrorVariable {
        context: body(&p, "outer"),
        node_id: NodeId::new(usize::MAX),
    });
    assert!(matches!(
        ErrorInference::new()
            .resolve(&mut p, &bad)
            .unwrap_err()
            .kind,
        ErrorInferenceErrorKind::UnknownNode
    ));
    assert_eq!(p.typing(), &before);
    assert_eq!(p.ownership().unwrap() as *const _, ownership);
    bad = graph.clone();
    let variable = bad.variable(ErrorVariable {
        context: body(&p, "outer"),
        node_id: body(&p, "outer").declaration,
    });
    bad.add(
        variable,
        ErrorTerm::Concrete {
            origin: body(&p, "outer").declaration,
            ty: TypeId::new(usize::MAX),
        },
    )
    .unwrap();
    assert!(ErrorInference::new().resolve(&mut p, &bad).is_err());
    assert_eq!(p.typing(), &before);
    assert_eq!(p.ownership().unwrap() as *const _, ownership);
}

#[test]
fn error_inference_changes_invalidate_dependent_proofs_and_upstream_changes_clear_errors() {
    let mut p = typed();
    let (graph, _) = equations(&p);
    crate::ownership::OwnershipAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    assert!(p.has_ownership_validation());
    ErrorInference::new().resolve(&mut p, &graph).unwrap();
    assert!(!p.has_ownership_validation());
    assert!(p.memory().is_none());
    assert!(p.constants().is_none());
    assert!(p.backend().is_none());
    assert!(p.error_sets().is_some());
    crate::type_resolver::TypeResolver::new()
        .resolve(&mut p)
        .unwrap();
    assert!(p.error_sets().is_none());
}

#[test]
fn error_inference_requires_complete_types_and_existing_body_contexts() {
    let mut p = parsed("fn main(){}");
    assert!(matches!(
        ErrorInference::new()
            .resolve(&mut p, &ErrorEquations::default())
            .unwrap_err()
            .kind,
        ErrorInferenceErrorKind::TypeResolutionRequired
    ));
    let mut p = typed();
    let mut graph = ErrorEquations::default();
    graph.variable(ErrorVariable {
        context: BodyKey {
            declaration: p.root_node(),
            arguments: vec![],
        },
        node_id: p.root_node(),
    });
    let before = p.typing().clone();
    assert!(matches!(
        ErrorInference::new()
            .resolve(&mut p, &graph)
            .unwrap_err()
            .kind,
        ErrorInferenceErrorKind::MissingBodyContext(_)
    ));
    assert_eq!(p.typing(), &before);
}
