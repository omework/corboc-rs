//! Shared shape/layout coverage only; this does not claim Error native execution.
use super::*;
use crate::{Program, ast, ownership::ShapeBuilder, types::Type};

fn parsed(source: &str) -> ast::SourceFile {
    let mut grammar = crate::grammar::Parser::new(include_str!("../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut source = crate::cst::consumer::Source::new(source);
    let cst = crate::cst::consumer::Parser::new(grammar.grammar, &mut source)
        .parse()
        .unwrap();
    ast::Builder::new().source_file(&cst).unwrap()
}
fn typed(declarations: &str) -> Program {
    let mut p = Program::new(parsed(declarations));
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    crate::type_analysis::TypeAnalyzer::new()
        .resolve(&mut p)
        .unwrap();
    p
}
fn enum_type(p: &Program) -> crate::types::TypeId {
    p.type_of_symbol(p.symbols().lookup(p.root_scope(), "ErrorValue").unwrap())
        .unwrap()
}

#[test]
fn declared_error_cases_use_the_largest_inline_variant() {
    let p = typed(
        "struct Small{code:u8;}struct Large{data:(u64,u64,u64);}enum ErrorValue{First(Small),Second(Large)}",
    );
    let enum_ty = enum_type(&p);
    let mut types = p.types().clone();
    let mut shapes = ShapeBuilder::new(&p, &mut types);
    let shape = shapes.shape(enum_ty).unwrap();
    let shapes = shapes.into_table();
    let mut layouts = layout::Builder::new(&p, &shapes, Abi::default()).unwrap();
    let enumeration = layouts.build(enum_ty).unwrap();
    assert_eq!(enumeration.kind, LayoutKind::Enum);
    let tags = &enumeration.enumeration.as_ref().unwrap().variants;
    assert_eq!(tags.len(), 2);
    let mut maximum = 4;
    let mut alignment = 4;
    for (&component, child) in &shape.children {
        let Component::Alternative(symbol, _) = component else {
            continue;
        };
        assert!(tags.contains_key(&symbol));
        let payload = layouts.build(child.ty).unwrap().layout;
        let field = &enumeration.fields[&component];
        assert_eq!(field.inline_layout, Some(payload));
        assert_eq!(field.link_offset, 8); // Existing Corbo component-cell ABI.
        maximum = maximum.max(field.inline_offset.unwrap() + payload.charge());
        alignment = alignment.max(payload.align).max(8);
    }
    assert_eq!(
        enumeration.layout,
        Layout {
            size: Layout::align_up(maximum, alignment).unwrap(),
            align: alignment
        }
    );
}

#[test]
fn an_error_containing_an_error_chain_has_finite_sequence_descriptor_layout() {
    let p = typed(
        "struct Error{chain:[ErrorValue];}struct Context{cause:Error;}enum ErrorValue{Reason(Context)}",
    );
    let enum_ty = enum_type(&p);
    let mut types = p.types().clone();
    let mut shapes = ShapeBuilder::new(&p, &mut types);
    shapes.shape(enum_ty).unwrap();
    let shapes = shapes.into_table();
    let mut layouts = layout::Builder::new(&p, &shapes, Abi::default()).unwrap();
    let enumeration = layouts.build(enum_ty).unwrap();
    assert!(enumeration.layout.size > 0);
    let carrier = layouts
        .build(
            p.type_of_symbol(p.symbols().lookup(p.root_scope(), "Error").unwrap())
                .unwrap(),
        )
        .unwrap();
    let chain = carrier
        .fields
        .values()
        .find(|f| matches!(p.types().get(f.ty), Some(Type::Sequence(_))))
        .unwrap();
    assert_eq!(chain.inline_layout, Some(Layout { size: 16, align: 8 }));
}

#[test]
fn declaring_a_direct_inline_recursive_type_does_not_create_implicit_indirection() {
    let p = typed("struct Recursive{next:Recursive;}enum ErrorValue{Reason(Recursive)}");
    let enum_ty = enum_type(&p);
    let mut types = p.types().clone();
    let mut shapes = ShapeBuilder::new(&p, &mut types);
    shapes.shape(enum_ty).unwrap();
    let shapes = shapes.into_table();
    assert!(matches!(
        layout::Builder::new(&p, &shapes, Abi::default())
            .unwrap()
            .build(enum_ty),
        Err(MemoryErrorKind::RecursiveLayout(_))
    ));
}
