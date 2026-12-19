use super::*;
use crate::ast::Scoped;
use crate::symbol::Symbol;

fn cst(root: &str, input: &str) -> crate::cst::Node {
    let mut grammar = crate::grammar::Parser::new(include_str!("../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut source = crate::cst::consumer::Source::new(input);
    crate::cst::consumer::Parser::new(grammar.grammar, &mut source)
        .parse_production(root)
        .unwrap_or_else(|error| panic!("{input}: {error}"))
}

fn make_program(input: &str) -> Program {
    let ast = ast::Builder::new()
        .source_file(&cst("source_file", input))
        .unwrap();
    Program::new(ast)
}

fn resolve(input: &str) -> Program {
    resolve_program(make_program(input))
}

fn resolve_program(mut program: Program) -> Program {
    Resolver::new().resolve(&mut program).unwrap();
    assert_eq!(program.node_ids().len(), program.node_scopes().len());
    for id in program.node_ids() {
        let scope = program
            .scope_of(id)
            .expect("every node has a containing scope");
        assert_eq!(program.node(id).unwrap().scope_id(), Some(scope));
        assert!(program.symbols().scope(scope).is_some());
    }
    for (usage, symbol) in program.resolutions().iter() {
        assert!(program.node(usage).is_some());
        assert!(program.declaration(symbol).is_some());
    }
    program
}

fn usages(program: &Program, name: &str) -> Vec<NodeId> {
    program
        .node_ids()
        .filter(|&id| {
            program
                .node(id)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::NameExpression>()
                .is_some_and(|node| {
                    node.path.segments.len() == 1 && node.path.segments[0].name.text == name
                })
        })
        .collect()
}

fn symbols_used<'a>(program: &'a Program, name: &str) -> Vec<&'a Symbol> {
    usages(program, name)
        .into_iter()
        .map(|usage| {
            program
                .symbols()
                .symbol(program.symbol_of(usage).unwrap())
                .unwrap()
        })
        .collect()
}

#[test]
fn functions_support_forward_calls_recursion_and_direct_declaration_navigation() {
    let program = resolve("fn first() {return second();} fn second() {return first();}");
    for (name, index) in [("first", 0), ("second", 1)] {
        let symbol = program
            .symbols()
            .lookup(program.root_scope(), name)
            .unwrap();
        assert_eq!(
            program.symbols().symbol(symbol).unwrap().kind,
            SymbolKind::Function
        );
        let usage = usages(&program, name)[0];
        assert_eq!(program.symbol_of(usage), Some(symbol));
        let declared = program
            .resolved_declaration(usage)
            .unwrap()
            .as_any()
            .downcast_ref::<ast::FunctionDefinition>()
            .unwrap();
        let ast::Item::Function(original) = &program.ast().items[index] else {
            panic!()
        };
        assert!(std::ptr::eq(declared, original));
        assert_eq!(declared.scope_id, Some(program.root_scope()));
    }
}

#[test]
fn parameters_and_locals_are_registered_with_their_actual_ast_declarations() {
    let program = resolve("fn main(value: read u8) u8 {let copy=value;return copy;}");
    let parameter = symbols_used(&program, "value")[0];
    let local = symbols_used(&program, "copy")[0];
    assert_eq!(parameter.kind, SymbolKind::Parameter);
    assert_eq!(local.kind, SymbolKind::Variable);
    assert!(
        program
            .declaration(parameter.id)
            .unwrap()
            .as_any()
            .is::<ast::WholeParameter>()
    );
    assert!(
        program
            .declaration(local.id)
            .unwrap()
            .as_any()
            .is::<ast::VariableDeclaration>()
    );
    assert_eq!(
        program.symbols().scope(local.scope_id).unwrap().parent,
        Some(parameter.scope_id)
    );
    let ast::Item::Function(function) = &program.ast().items[0] else {
        panic!()
    };
    assert_eq!(function.body.scope_id, Some(parameter.scope_id));
    assert_eq!(function.body.statements[0].scope_id(), Some(local.scope_id));
}

#[test]
fn earlier_usages_and_initializers_keep_outer_binding_when_a_local_shadows_it() {
    let program = resolve("fn main(value:u8) {let before=value;let value=value+1;return value;}");
    let uses = symbols_used(&program, "value");
    assert_eq!(uses.len(), 3);
    assert_eq!(uses[0].kind, SymbolKind::Parameter);
    assert_eq!(uses[1].id, uses[0].id);
    assert_eq!(uses[2].kind, SymbolKind::Variable);
    assert_ne!(uses[2].id, uses[0].id);
    let early = usages(&program, "value")[0];
    assert_eq!(
        program
            .symbols()
            .lookup(program.scope_of(early).unwrap(), "value"),
        Some(uses[2].id)
    );
    assert_eq!(program.symbol_of(early), Some(uses[0].id));
}

#[test]
fn nested_blocks_shadow_without_leaking_into_outer_or_sibling_blocks() {
    let program = resolve(
        "fn main() {let value=1;{let value=2;let first=value;}{let second=value;}return value;}",
    );
    let uses = symbols_used(&program, "value");
    assert_eq!(uses.len(), 3);
    assert_ne!(uses[0].id, uses[1].id);
    assert_eq!(uses[1].id, uses[2].id);
    let mut invalid = make_program("fn main() {{let private=1;} {return private;}}");
    let errors = Resolver::new().resolve(&mut invalid).unwrap_err();
    assert!(
        matches!(&errors[0].kind, ResolutionErrorKind::UnknownName { name } if name == "private")
    );
}

#[test]
fn later_locals_and_unbound_self_initialization_are_rejected() {
    for input in [
        "fn main() {let copy=later;let later=1;}",
        "fn main() {let later=later;}",
    ] {
        let mut program = make_program(input);
        let errors = Resolver::new().resolve(&mut program).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert!(
            matches!(&errors[0].kind, ResolutionErrorKind::UnknownName { name } if name == "later")
        );
        assert!(program.symbols().symbols().is_empty());
        assert!(program.resolutions().is_empty());
    }
}

#[test]
fn duplicate_functions_locals_and_tuple_names_are_diagnosed() {
    for input in [
        "fn main() {} fn main() {}",
        "fn main() {let value=1;let value=2;}",
        "fn main() {let (value,value)=(1,2);}",
    ] {
        let mut program = make_program(input);
        let errors = Resolver::new().resolve(&mut program).unwrap_err();
        assert_eq!(errors.len(), 1, "{input}: {errors:?}");
        let ResolutionErrorKind::DuplicateDeclaration { previous, .. } = errors[0].kind else {
            panic!()
        };
        assert!(program.node(previous).is_some());
        assert!(errors[0].span.start > program.node(previous).unwrap().span().start);
    }
}

#[test]
fn tuple_bindings_register_distinct_symbols_for_one_declaration() {
    let program = resolve("fn main() {let (left,right)=(1,2);return left+right;}");
    let left = symbols_used(&program, "left")[0];
    let right = symbols_used(&program, "right")[0];
    assert_ne!(left.id, right.id);
    assert_eq!(left.declaration, right.declaration);
    assert_eq!(
        program.declared_symbols(left.declaration).unwrap(),
        &[left.id, right.id]
    );
}

fn file_with_second_parameter(name: &str) -> ast::SourceFile {
    // Keep multi-parameter header parsing separate from symbol resolution.
    let builder = ast::Builder::new();
    let mut file = builder
        .source_file(&cst("source_file", "fn main(value:u8) {}"))
        .unwrap();
    let ast::Item::Function(function) = &mut file.items[0] else {
        panic!()
    };
    function.header.parameters.push(
        builder
            .parameter(&cst("METHOD_IDENTIFIER_PARAM", &format!("{name}:u8")))
            .unwrap(),
    );
    file
}

#[test]
fn multiple_parameters_share_function_scope_and_resolve_to_distinct_declarations() {
    let mut file = file_with_second_parameter("other");
    let ast::Item::Function(function) = &mut file.items[0] else {
        panic!()
    };
    function.body.statements.push(
        ast::Builder::new()
            .statement(&cst("return_instruction", "return value+other;"))
            .unwrap(),
    );
    let program = resolve_program(Program::new(file));
    let value = symbols_used(&program, "value")[0];
    let other = symbols_used(&program, "other")[0];
    assert_ne!(value.id, other.id);
    assert_ne!(value.declaration, other.declaration);
    assert_eq!(value.scope_id, other.scope_id);
}

#[test]
fn duplicate_parameter_names_report_the_previous_parameter_declaration() {
    let mut program = Program::new(file_with_second_parameter("value"));
    let ast::Item::Function(function) = &program.ast().items[0] else {
        panic!()
    };
    let previous = id(&function.header.parameters[0]);
    let errors = Resolver::new().resolve(&mut program).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(
        errors[0].kind,
        ResolutionErrorKind::DuplicateDeclaration {
            name: "value".into(),
            previous
        }
    );
}

#[test]
fn typed_and_inferred_closures_resolve_parameters_and_lexical_captures() {
    let program = resolve(
        "fn main(outer:u8) {let first=|value|{value+outer};let second=|value: read u8|{value+outer};return first(second(1));}",
    );
    let captures = symbols_used(&program, "outer");
    assert_eq!(captures.len(), 2);
    assert_eq!(captures[0].id, captures[1].id);
    let parameters = symbols_used(&program, "value");
    assert_eq!(parameters.len(), 2);
    assert_ne!(parameters[0].id, parameters[1].id);
    assert_ne!(parameters[0].scope_id, parameters[1].scope_id);
    assert!(
        program
            .declaration(parameters[0].id)
            .unwrap()
            .as_any()
            .is::<ast::InferredParameter>()
    );
    assert!(
        program
            .declaration(parameters[1].id)
            .unwrap()
            .as_any()
            .is::<ast::WholeParameter>()
    );
}

#[test]
fn closure_parameters_do_not_escape_to_the_enclosing_block() {
    let mut program = make_program("fn main() {let callback=|value|{value};return value;}");
    let errors = Resolver::new().resolve(&mut program).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert!(
        matches!(&errors[0].kind, ResolutionErrorKind::UnknownName { name } if name == "value")
    );
}

#[test]
fn for_iterators_use_outer_scope_and_bindings_are_local_to_the_body() {
    let program = resolve("fn main(value:u8) {for value in value {let copy=value;}return value;}");
    let uses = symbols_used(&program, "value");
    assert_eq!(uses.len(), 3);
    assert_eq!(uses[0].kind, SymbolKind::Parameter);
    assert_eq!(uses[1].kind, SymbolKind::Variable);
    assert_ne!(uses[0].id, uses[1].id);
    assert_eq!(uses[0].id, uses[2].id);
    let mut invalid = make_program("fn main() {for value in 0..3 {}return value;}");
    assert!(Resolver::new().resolve(&mut invalid).is_err());
}

#[test]
fn if_let_and_while_let_bind_only_their_success_body() {
    for control in ["if", "while"] {
        let input = format!(
            "fn fetch() {{return 1;}} fn main() {{{control} let value=fetch() {{let copy=value;}}}}"
        );
        let program = resolve(&input);
        assert_eq!(symbols_used(&program, "value").len(), 1);
        let input = format!(
            "fn fetch() {{return 1;}} fn main() {{{control} let value=fetch() {{}}return value;}}"
        );
        let mut invalid = make_program(&input);
        let errors = Resolver::new().resolve(&mut invalid).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert!(
            matches!(&errors[0].kind, ResolutionErrorKind::UnknownName { name } if name == "value")
        );
    }
    let mut invalid = make_program(
        "fn fetch() {return 1;} fn main() {if let value=fetch() {}else{return value;}}",
    );
    assert!(Resolver::new().resolve(&mut invalid).is_err());
}

#[test]
fn match_pattern_bindings_are_isolated_between_arms() {
    let program =
        resolve("fn main(value:u8) {match value {bound=>{return bound;},_=>{return value;}}}");
    assert_eq!(
        symbols_used(&program, "bound")[0].kind,
        SymbolKind::Variable
    );
    assert!(
        program
            .declaration(symbols_used(&program, "bound")[0].id)
            .unwrap()
            .as_any()
            .is::<ast::BindingPattern>()
    );
    let mut invalid =
        make_program("fn main(value:u8) {match value {bound=>{},_=>{return bound;}}}");
    let errors = Resolver::new().resolve(&mut invalid).unwrap_err();
    assert_eq!(errors.len(), 1);
}

#[test]
fn assignment_and_index_usages_resolve_bases_without_treating_fields_as_lexical_names() {
    let program = resolve(
        "fn main(value:u8) {let other=0;value.field[other]=value.data;return value.field;}",
    );
    let target = program
        .node_ids()
        .find(|&id| {
            program
                .node(id)
                .unwrap()
                .as_any()
                .is::<ast::PlaceExpression>()
        })
        .unwrap();
    assert_eq!(
        program
            .symbols()
            .symbol(program.symbol_of(target).unwrap())
            .unwrap()
            .name,
        "value"
    );
    assert_eq!(symbols_used(&program, "other").len(), 1);
    for id in program.node_ids() {
        if let Some(name) = program
            .node(id)
            .unwrap()
            .as_any()
            .downcast_ref::<ast::Identifier>()
        {
            if matches!(name.text.as_str(), "field" | "data") {
                assert_eq!(program.symbol_of(id), None);
            }
        }
    }
}

#[test]
fn partial_parameter_and_with_contract_fields_are_labels_and_targets_are_usages() {
    let program = resolve(
        "struct Foo {}fn main(value: read Foo{data.config}) {with(read value{data}) {return value;}}",
    );
    let target = program
        .node_ids()
        .find(|&id| {
            program
                .node(id)
                .unwrap()
                .as_any()
                .is::<ast::PartialWithBinding>()
        })
        .unwrap();
    let symbol = program
        .symbols()
        .symbol(program.symbol_of(target).unwrap())
        .unwrap();
    assert_eq!(symbol.kind, SymbolKind::Parameter);
    assert!(
        program
            .declaration(symbol.id)
            .unwrap()
            .as_any()
            .is::<ast::PartialParameter>()
    );
    assert_eq!(symbols_used(&program, "value")[0].id, symbol.id);
}

#[test]
fn diagnostics_accumulate_and_reuse_unicode_aware_ast_locations() {
    let mut program = make_program("fn main() {\n  let value=\"é🦀\";\n  return missing+other;\n}");
    let errors = Resolver::new().resolve(&mut program).unwrap_err();
    assert_eq!(errors.len(), 2);
    assert_eq!((errors[0].span.line, errors[0].span.column), (3, 10));
    for error in &errors {
        let node = program.node(error.node_id).unwrap();
        assert_eq!(error.span, node.span());
        assert_eq!(error.span, node.syntax().span());
    }
}

#[test]
fn failed_analysis_preserves_preexisting_program_resources() {
    let mut program = make_program("fn main() {return missing;}");
    let declaration = program.ast().items[0].node_id().unwrap();
    program
        .declare(
            program.root_scope(),
            "manual",
            SymbolKind::Function,
            declaration,
        )
        .unwrap();
    let original = program.clone();
    assert!(Resolver::new().resolve(&mut program).is_err());
    assert_eq!(program.ast(), original.ast());
    assert_eq!(program.symbols(), original.symbols());
    assert_eq!(program.node_scopes(), original.node_scopes());
    assert_eq!(program.resolutions(), original.resolutions());
}

#[test]
fn rerunning_resolution_is_deterministic_and_preserves_ast_ids_and_cst_origins() {
    let mut program = resolve("fn main(value:u8) {let copy=value;return copy;}");
    let original = program.clone();
    Resolver::new().resolve(&mut program).unwrap();
    assert_eq!(program.ast(), original.ast());
    assert_eq!(program.symbols(), original.symbols());
    assert_eq!(program.node_scopes(), original.node_scopes());
    assert_eq!(program.resolutions(), original.resolutions());
    for id in program.node_ids() {
        let a = program.node(id).unwrap();
        let b = original.node(id).unwrap();
        assert_eq!(a.span(), b.span());
        assert_eq!(a.syntax(), b.syntax());
        if !a.syntax().children().is_empty() {
            assert!(std::ptr::eq(a.syntax().children(), b.syntax().children()));
        }
    }
}

#[test]
fn missing_imports_are_explicit_errors() {
    for input in ["use foo;"] {
        let mut program = make_program(input);
        let errors = Resolver::new().resolve(&mut program).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.kind, ResolutionErrorKind::UnresolvedImport { .. })),
            "{input}: {errors:?}"
        );
        assert!(program.symbols().symbols().is_empty());
    }
}

mod declarations;

#[test]
fn conditional_question_return_payload_is_resolved_in_its_lexical_scope() {
    let mut file = ast::Builder::new()
        .source_file(&cst(
            "source_file",
            "fn fetch() {return 1;} fn main(value:u8) {}",
        ))
        .unwrap();
    let ast::Item::Function(function) = &mut file.items[1] else {
        panic!()
    };
    function.body.tail = Some(Box::new(
        ast::Builder::new()
            .expression(&cst("question_expression", "fetch()?.return(value)"))
            .unwrap(),
    ));
    let mut program = Program::new(file);
    Resolver::new().resolve(&mut program).unwrap();
    assert_eq!(
        symbols_used(&program, "fetch")[0].kind,
        SymbolKind::Function
    );
    assert_eq!(
        symbols_used(&program, "value")[0].kind,
        SymbolKind::Parameter
    );
    assert_eq!(program.node_scopes().len(), program.node_ids().len());
}

mod constants;
mod paths;

mod imports;

mod generics;

mod conditional;
mod feature_self;
mod named_types;
mod error_interface;
mod visibility;

#[test]
fn native_operations_require_unchecked_and_resolve_only_explicit_operands() {
    let p = resolve(
        "fn f(value:i64){unchecked {let p=addrof(value);let v=valueof<i64>(p);@c++ { unknown_cpp_symbol(); /* ${ignored} */ ${value}=1; }}}",
    );
    assert!(!usages(&p, "value").is_empty());
    for input in [
        "fn f(value:i64){let p=addrof(value);}",
        "fn f(p:usize){let value=valueof<i64>(p);}",
        "fn f(){@c++ { ; }}",
        "fn f(){@c { ; }}",
        "fn f(){@asm { nop }}",
    ] {
        let errors = Resolver::new()
            .resolve(&mut make_program(input))
            .unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| e.kind == ResolutionErrorKind::NativeOutsideUnchecked),
            "{errors:?}"
        );
    }
    let errors = Resolver::new()
        .resolve(&mut make_program(
            "fn f(){unchecked{@c++ { ${missing}=1; }}}",
        ))
        .unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| matches!(&e.kind, ResolutionErrorKind::UnknownName{name} if name=="missing"))
    );
}
