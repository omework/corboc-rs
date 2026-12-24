use super::*;
use crate::ast::{HasSyntax, Identified, Scoped, Spanned};
use std::collections::HashSet;

mod types;

fn cst(root: &str, input: &str) -> crate::cst::Node {
    let mut grammar = crate::grammar::Parser::new(include_str!("../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut source = crate::cst::consumer::Source::new(input);
    crate::cst::consumer::Parser::new(grammar.grammar, &mut source)
        .parse_production(root)
        .unwrap()
}

fn ast(input: &str) -> ast::SourceFile {
    ast::Builder::new()
        .source_file(&cst("source_file", input))
        .unwrap()
}

#[test]
fn construction_indexes_owned_ast_without_collecting_or_resolving_symbols() {
    let file = ast("fn main(value: read u8) u8 {let x=1;return value+x;}");
    let original_span = file.span;
    let original_syntax = file.syntax.clone();
    assert!(file.node_id.is_none());
    let program = Program::new(file);
    assert_eq!(program.ast().span, original_span);
    assert_eq!(program.ast().syntax, original_syntax);
    assert!(std::ptr::eq(
        program.ast().syntax.children(),
        original_syntax.children()
    ));
    assert!(program.symbols().symbols().is_empty());
    assert_eq!(program.symbols().scopes().len(), 1);
    assert_eq!(program.ast().node_id, Some(program.root_node()));
    assert_eq!(program.ast().scope_id, Some(program.root_scope()));
    assert_eq!(program.node_scopes().len(), 1);
    let mut seen = HashSet::new();
    for id in program.node_ids() {
        assert!(seen.insert(id));
        let node = program.node(id).unwrap();
        assert_eq!(node.node_id(), Some(id));
        assert_eq!(node.scope_id(), program.scope_of(id));
        for (index, child) in node.children().into_iter().enumerate() {
            assert_eq!(node.child(index).unwrap().node_id(), child.node_id());
            assert_eq!(
                program.children(id).unwrap()[index],
                child.node_id().unwrap()
            );
        }
        assert!(node.child(node.children().len()).is_none());
        if id != program.root_node() {
            assert!(node.scope_id().is_none());
            let parent = program.parent(id).unwrap();
            assert!(program.children(parent).unwrap().contains(&id));
        }
    }
    assert_eq!(seen.len(), program.node_ids().len());
    assert!(seen.len() > 15);
}

#[test]
fn declaration_navigation_returns_the_existing_typed_ast_component() {
    let mut program = Program::new(ast("fn main() {return;}"));
    let ast::Item::Function(function) = &program.ast().items[0] else {
        panic!()
    };
    let id = function.node_id().unwrap();
    let symbol = program
        .declare(program.root_scope(), "main", SymbolKind::Function, id)
        .unwrap();
    assert_eq!(
        program.symbols().lookup(program.root_scope(), "main"),
        Some(symbol)
    );
    assert_eq!(program.scope_of(id), Some(program.root_scope()));
    assert_eq!(program.declared_symbols(id), Some([symbol].as_slice()));
    let declared = program
        .declaration(symbol)
        .unwrap()
        .as_any()
        .downcast_ref::<ast::FunctionDefinition>()
        .unwrap();
    let ast::Item::Function(original) = &program.ast().items[0] else {
        panic!()
    };
    assert!(std::ptr::eq(declared, original));
    assert_eq!(declared.header.name.text, "main");
    assert_eq!(declared.syntax().production_name(), "function_definition");
    assert_eq!(declared.span(), original.span());
    assert!(program.declaration(SymbolId::new(999)).is_none());
}

#[test]
fn registered_declaration_cannot_acquire_a_conflicting_scope() {
    let mut program = Program::new(ast("fn main() {}"));
    let declaration = program.ast().items[0].node_id().unwrap();
    let root = program.root_scope();
    program
        .declare(root, "main", SymbolKind::Function, declaration)
        .unwrap();
    let child = program.create_scope(root).unwrap();
    let symbols = program.symbols().clone();
    let scopes = program.node_scopes().clone();
    let error = ProgramError::DeclarationScopeMismatch {
        declaration,
        existing: root,
        requested: child,
    };
    assert_eq!(program.assign_scope(declaration, child), Err(error.clone()));
    assert_eq!(
        program.declare(child, "main", SymbolKind::Function, declaration),
        Err(error)
    );
    assert_eq!(program.symbols(), &symbols);
    assert_eq!(program.node_scopes(), &scopes);
    assert_eq!(program.node(declaration).unwrap().scope_id(), Some(root));
}

#[test]
fn scope_assignment_updates_node_and_map_without_assigning_descendants() {
    let mut program = Program::new(ast("fn main(value:u8) {let x=1;return x;}"));
    let ast::Item::Function(function) = &program.ast().items[0] else {
        panic!()
    };
    let body = function.body.node_id().unwrap();
    let variable = function.body.statements[0].node_id().unwrap();
    let function_scope = program.create_scope(program.root_scope()).unwrap();
    let block_scope = program.create_scope(function_scope).unwrap();
    program.assign_scope(body, function_scope).unwrap();
    assert_eq!(program.node(body).unwrap().scope_id(), Some(function_scope));
    assert_eq!(program.scope_of(body), Some(function_scope));
    assert_eq!(program.scope_of(variable), None);
    program.assign_scope(body, block_scope).unwrap();
    assert_eq!(program.node(body).unwrap().scope_id(), Some(block_scope));
    assert_eq!(program.scope_of(body), Some(block_scope));
    program.assign_scope(variable, block_scope).unwrap();
    assert_eq!(program.scope_of(variable), Some(block_scope));
    assert_eq!(
        program.symbols().scope(block_scope).unwrap().parent,
        Some(function_scope)
    );
}

#[test]
fn invalid_operations_leave_symbols_and_ast_assignments_unchanged() {
    let mut program = Program::new(ast("fn main() {} fn other() {}"));
    let first = program.ast().items[0].node_id().unwrap();
    let second = program.ast().items[1].node_id().unwrap();
    let root = program.root_scope();
    let symbol = program
        .declare(root, "main", SymbolKind::Function, first)
        .unwrap();
    let symbols = program.symbols().clone();
    let scopes = program.node_scopes().clone();
    let missing = NodeId::new(usize::MAX);
    let invalid_scope = ScopeId::new(usize::MAX);
    assert_eq!(
        program.declare(root, "bad", SymbolKind::Function, missing),
        Err(ProgramError::InvalidNode(missing))
    );
    assert_eq!(
        program.assign_scope(missing, root),
        Err(ProgramError::InvalidNode(missing))
    );
    assert!(
        program
            .declare(invalid_scope, "other", SymbolKind::Function, second)
            .is_err()
    );
    assert!(program.assign_scope(second, invalid_scope).is_err());
    assert_eq!(
        program.declare(root, "main", SymbolKind::Function, second),
        Err(ProgramError::Symbols(
            SymbolTableError::DuplicateDeclaration {
                scope: root,
                name: "main".into(),
                existing: symbol
            }
        ))
    );
    assert_eq!(program.symbols(), &symbols);
    assert_eq!(program.node_scopes(), &scopes);
    assert_eq!(program.node(second).unwrap().scope_id(), None);
    assert!(program.node(missing).is_none());
    assert!(program.children(missing).is_none());
    assert_eq!(program.parent(missing), None);
}

#[test]
fn cloned_program_retains_ids_and_navigates_its_own_ast() {
    let mut program = Program::new(ast("fn main() {return 1;}"));
    let declaration = program.ast().items[0].node_id().unwrap();
    let symbol = program
        .declare(
            program.root_scope(),
            "main",
            SymbolKind::Function,
            declaration,
        )
        .unwrap();
    let cloned = program.clone();
    let a = program
        .declaration(symbol)
        .unwrap()
        .as_any()
        .downcast_ref::<ast::FunctionDefinition>()
        .unwrap();
    let b = cloned
        .declaration(symbol)
        .unwrap()
        .as_any()
        .downcast_ref::<ast::FunctionDefinition>()
        .unwrap();
    assert!(!std::ptr::eq(a, b));
    assert_eq!(a, b);
    drop(program);
    assert_eq!(
        cloned.declaration(symbol).unwrap().node_id(),
        Some(declaration)
    );
    assert_eq!(cloned.scope_of(declaration), Some(cloned.root_scope()));
}

#[test]
fn fresh_program_replaces_assignments_from_a_previous_compilation() {
    let mut file = ast("fn main() {}");
    file.node_id = Some(NodeId::new(999));
    file.scope_id = Some(ScopeId::new(999));
    file.items[0].set_node_id(Some(NodeId::new(1000)));
    file.items[0].set_scope_id(Some(ScopeId::new(1000)));
    let program = Program::new(file);
    assert_eq!(program.ast().node_id, Some(program.root_node()));
    assert_eq!(program.ast().scope_id, Some(program.root_scope()));
    assert_eq!(program.ast().items[0].scope_id(), None);
    assert!(
        program
            .node(program.ast().items[0].node_id().unwrap())
            .is_some()
    );
}

#[test]
fn index_reaches_conditional_return_payload_through_question_action() {
    let mut file = ast("fn main() {}");
    let ast::Item::Function(function) = &mut file.items[0] else {
        panic!()
    };
    let value = ast::Builder::new()
        .expression(&cst("question_expression", "foo()?.return(42)"))
        .unwrap();
    function.body.tail = Some(Box::new(value));
    let program = Program::new(file);
    let ast::Item::Function(function) = &program.ast().items[0] else {
        panic!()
    };
    let ast::Expression::Question(question) = function.body.tail.as_ref().unwrap().as_ref() else {
        panic!()
    };
    let ast::QuestionAction::Return { value: Some(value) } = &question.suffix.action else {
        panic!()
    };
    let id = value.node_id().unwrap();
    let literal = program
        .node(id)
        .unwrap()
        .as_any()
        .downcast_ref::<ast::IntegerLiteral>()
        .unwrap();
    assert_eq!(literal.digits, "42");
    assert_eq!(program.parent(id), question.suffix.node_id());
}

/// Discard only the semantic certificate after successful publication. No
/// production entry point allows planning from an unvalidated flow.
#[test]
fn memory_needs_only_the_published_flow_after_validation() {
    use crate::memory::MemoryPlanner;
    for src in [
        "fn choose(flag:bool)i64{if flag{return 11;}return 22;}fn run(flag:bool)i64{return choose(flag);}",
        "struct Item{n:i64;new(){self.n=1;}fn clean(self){self.n+=1;}}fn read_item(x:read Item)i64{let n=x.n;return n;}fn run()i64{let item=Item::new();let a=read_item(item);let b=read_item(item);return a+b;}",
        "async fn value()i64{yield;return 7;}fn run(){let future=value();}",
        "struct Store{items:[i64];new(){}}fn run(){#(stack_region:max_size=8K){let s=Store::new();s.items.push(3);let item=s.items[0];}}",
        "enum Outcome<T,E>{Ok(T),#(?)Err(E)}enum Code{Failed}fn leaf(n:i64)Outcome<i64,Code>{if n<0{return Outcome::Err(Code::Failed);}return Outcome::Ok(2);}fn repeat(n:i64)Outcome<(),Code>{loop{let v=leaf(n)?;if n==0{return Outcome::Ok(());}n-=1;}}",
    ] {
        let mut p = crate::memory::tests::typed(src);
        let planner = MemoryPlanner::new();
        planner.plan(&mut p).unwrap();
        let expected = p.memory_resource().unwrap();
        let lookups = |program: &crate::Program| {
            let mut rows = Vec::new();
            for body in expected.bodies() {
                let bindings = program.bindings(&body.key).unwrap();
                for step in &body.steps {
                    for input in &program.execution_flow().unwrap().bodies[&body.key]
                        .effects
                        .parameters
                    {
                        let place = crate::ownership::Place::whole(input.slot);
                        for side in [
                            crate::memory::BindingSide::Before,
                            crate::memory::BindingSide::After,
                        ] {
                            rows.push(bindings.resolve(&step.location, side, &place).cloned());
                        }
                    }
                }
            }
            rows
        };
        let expected_bindings = lookups(&p);
        let semantic = std::sync::Arc::downgrade(p.ownership.as_ref().unwrap());
        let witnesses = p
            .ownership()
            .unwrap()
            .bodies()
            .map(|body| {
                (
                    std::sync::Arc::downgrade(&body.proof),
                    std::sync::Arc::downgrade(&body.proof.resources),
                )
            })
            .collect::<Vec<_>>();
        p.memory = None;
        p.ownership = None;
        assert!(semantic.upgrade().is_none());
        for (proof, resources) in witnesses {
            assert!(proof.upgrade().is_none());
            assert!(resources.upgrade().is_none());
        }
        assert!(!p.has_ownership_validation());
        planner.plan(&mut p).unwrap();
        let actual = p.memory().unwrap();
        assert_eq!(expected.bodies, actual.bodies, "{src}");
        for body in expected.bodies() {
            assert_eq!(
                expected.addresses.body(&body.key),
                actual.addresses.body(&body.key)
            );
        }
        assert_eq!(expected_bindings, lookups(&p));
        p.execution = None;
        assert!(p.memory().is_none());
        assert!(planner.plan(&mut p).is_err());
    }
}

#[test]
fn indexed_paths_and_subtree_ranges_match_parents_across_added_modules() {
    let mut p = Program::new(ast("fn main(){let a=1;{let b=a;}}"));
    let first = p.add_module("a", ast("fn f(){let c=3;}")).unwrap();
    let second = p.add_module("a::b", ast("fn g(){}")).unwrap();
    assert!(p.add_module("a::b", ast("fn duplicate(){}")).is_err());
    assert_eq!(p.module_id("a"), Some(first));
    assert_eq!(p.module_id("a::b"), Some(second));
    assert_eq!(p.module_id("b"), None);
    for root in p.node_ids() {
        assert_eq!(p.node(root).unwrap().node_id(), Some(root));
        let expected = p
            .node_ids()
            .filter(|&node| std::iter::successors(Some(node), |&n| p.parent(n)).any(|n| n == root))
            .collect::<Vec<_>>();
        assert_eq!(p.nodes_under(Some(root)).collect::<Vec<_>>(), expected);
        for id in p.node_ids() {
            assert_eq!(p.within(id, root), expected.contains(&id));
        }
    }
}
