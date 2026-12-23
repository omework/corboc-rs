use super::*;
use crate::{
    ast::BuiltinTypeKind as B,
    memory::MemoryPlanner,
    ownership::OwnershipAnalyzer,
    program::{Architecture, OperatingSystem, Target},
    resolver::Resolver,
    type_analysis::TypeAnalyzer,
};

fn file(source: &str) -> ast::SourceFile {
    let mut grammar = crate::grammar::Parser::new(include_str!("../corbo.ebnf"));
    grammar.parse().unwrap();
    let mut input = crate::cst::consumer::Source::new(source);
    let cst = crate::cst::consumer::Parser::new(grammar.grammar, &mut input)
        .parse()
        .unwrap_or_else(|e| panic!("{source}: {e}"));
    ast::Builder::new().source_file(&cst).unwrap()
}
fn ready(pieces: &[&str]) -> Program {
    let mut ast = file(pieces[0]);
    for piece in &pieces[1..] {
        ast.items.extend(file(piece).items);
    }
    finish(Program::new(ast))
}
fn finish(mut program: Program) -> Program {
    program.set_target(Target {
        os: OperatingSystem::Linux,
        arch: Architecture::X86_64,
    });
    Resolver::new().resolve(&mut program).unwrap();
    TypeAnalyzer::new().resolve(&mut program).unwrap();
    OwnershipAnalyzer::new().resolve(&mut program).unwrap();
    MemoryPlanner::new().plan(&mut program).unwrap();
    program
}
fn evaluated(pieces: &[&str]) -> Program {
    let mut program = ready(pieces);
    ConstantEvaluator::new().evaluate(&mut program).unwrap();
    program
}
fn value<'a>(program: &'a Program, name: &str) -> &'a ConstantEntry {
    let symbol = program
        .symbols()
        .lookup(program.root_scope(), name)
        .unwrap();
    program.constants().unwrap().declaration(symbol).unwrap()
}
fn integer(program: &Program, name: &str) -> i128 {
    let ConstantData::Integer(v) = value(program, name).value.data else {
        panic!("expected integer")
    };
    v
}
fn error(pieces: &[&str]) -> (Program, ConstantError) {
    let mut p = ready(pieces);
    let typing = p.typing().clone();
    let ast = p.ast().clone();
    let err = ConstantEvaluator::new()
        .evaluate(&mut p)
        .unwrap_err()
        .remove(0);
    assert!(p.constants().is_none());
    assert_eq!(p.typing(), &typing);
    assert_eq!(p.ast(), &ast);
    assert_eq!(err.span, p.node(err.node_id).unwrap().span());
    (p, err)
}

#[test]
fn arithmetic_precedence_and_saved_target_layouts_compute_pool_bytes() {
    let p=evaluated(&["const COUNT:usize=64;const BYTES:usize=u64::SIZE*COUNT;const ALIGNED:usize=(BYTES+u64::ALIGN-1)&~(u64::ALIGN-1);"]);
    assert_eq!(integer(&p, "COUNT"), 64);
    assert_eq!(integer(&p, "BYTES"), 512);
    assert_eq!(integer(&p, "ALIGNED"), 512);
    let count = value(&p, "COUNT").key.clone();
    let bytes = value(&p, "BYTES");
    assert_eq!(bytes.dependencies, vec![count]);
    assert_eq!(value(&p, "ALIGNED").dependencies, vec![bytes.key.clone()]);
    assert_eq!(
        p.types().get(bytes.value.ty),
        Some(&Type::Builtin(B::Usize))
    );
}

#[test]
fn all_integer_operators_obey_precedence_and_signed_division() {
    for (expression, expected) in [
        ("2+3*4", 14),
        ("(2+3)*4", 20),
        ("20/3", 6),
        ("20%3", 2),
        ("-20/3", -6),
        ("-20%3", -2),
        ("7&3|8^1", 11),
        ("3<<2", 12),
        ("-16>>2", -4),
        ("~0", -1),
        ("-(-7)", 7),
    ] {
        let source = format!("const X:i64={expression};");
        let p = evaluated(&[&source]);
        assert_eq!(integer(&p, "X"), expected, "{expression}");
    }
}

#[test]
fn dependencies_are_order_independent_memoized_and_saved_as_a_dag() {
    let p = evaluated(&["const A:i64=B+C;const B:i64=D*2;const C:i64=D+1;const D:i64=3;"]);
    assert_eq!(integer(&p, "A"), 10);
    assert_eq!(p.constants().unwrap().entries().len(), 4);
    assert_eq!(value(&p, "A").dependencies.len(), 2);
    assert_eq!(
        value(&p, "B").dependencies[0],
        value(&p, "C").dependencies[0]
    );
    for entry in p.constants().unwrap().entries() {
        assert!(p
            .constants()
            .unwrap()
            .expression(id(&p
                .node(entry.declaration)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::ConstantDefinition>()
                .unwrap()
                .value))
            .is_some());
    }
}

#[test]
fn direct_and_indirect_cycles_report_closed_declaration_paths_and_source_locations() {
    for (source, count) in [
        ("const A:i64=A;", 2),
        ("const A:i64=B;const B:i64=A;", 3),
        ("const A:i64=B;const B:i64=C;const C:i64=A;", 4),
    ] {
        let (p, err) = error(&[source]);
        let ConstantErrorKind::Cycle(path) = err.kind else {
            panic!("{err:?}")
        };
        assert_eq!(path.len(), count);
        assert_eq!(path.first(), path.last());
        assert!(p
            .node(err.node_id)
            .unwrap()
            .as_any()
            .is::<ast::NameExpression>());
    }
}

#[test]
fn checked_integer_results_reject_overflow_at_each_operation() {
    for (ty, expression) in [
        ("u8", "255+1"),
        ("u8", "0-1"),
        ("i8", "127+1"),
        ("i8", "-128-1"),
        ("i8", "-(-128)"),
        ("u16", "256*256"),
        ("i32", "2147483647+1"),
        ("i64", "9223372036854775807+1"),
        ("u64", "18446744073709551615+1"),
        ("usize", "18446744073709551615+1"),
        ("i8", "(-128)/(-1)"),
        ("i8", "(-128)%(-1)"),
        ("u8", "128<<1"),
        ("u8", "(255+1)-1"),
    ] {
        let source = format!("const X:{ty}={expression};");
        let (_, err) = error(&[&source]);
        assert!(
            matches!(err.kind, ConstantErrorKind::Overflow(_)),
            "{source}: {err:?}"
        );
    }
}

#[test]
fn division_by_zero_and_invalid_shift_counts_are_distinct_errors() {
    for expression in ["1/0", "1%0", "1/(2-2)"] {
        let source = format!("const X:i64={expression};");
        assert_eq!(error(&[&source]).1.kind, ConstantErrorKind::DivisionByZero);
    }
    for expression in ["1<<64", "1>>64", "1<<(-1)", "1>>(-1)"] {
        let source = format!("const X:i64={expression};");
        assert_eq!(error(&[&source]).1.kind, ConstantErrorKind::InvalidShift);
    }
}

#[test]
fn signed_minima_unsigned_complements_and_large_unsigned_values_are_exact() {
    for (ty, expression, expected) in [
        ("i8", "-128", -128),
        ("i64", "-9223372036854775808", i128::from(i64::MIN)),
        ("u8", "~0", 255),
        ("u64", "18446744073709551615", i128::from(u64::MAX)),
        ("u64", "~0", i128::from(u64::MAX)),
    ] {
        let source = format!("const X:{ty}={expression};");
        let p = evaluated(&[&source]);
        assert_eq!(integer(&p, "X"), expected);
    }
}

#[test]
fn float_evaluation_uses_saved_rounded_literals_and_target_width_results() {
    let p=evaluated(&["const A:f32=16777216.0+1.0;const B:f64=16777216.0+1.0;const C:f32=-0.0;const D:f64=9.0/2.0+1.5;"]);
    assert_eq!(
        value(&p, "A").value.data,
        ConstantData::F32(16777216.0f32.to_bits())
    );
    assert_eq!(
        value(&p, "B").value.data,
        ConstantData::F64(16777217.0f64.to_bits())
    );
    assert_eq!(
        value(&p, "C").value.data,
        ConstantData::F32((-0.0f32).to_bits())
    );
    assert_eq!(
        value(&p, "D").value.data,
        ConstantData::F64(6.0f64.to_bits())
    );
    assert_eq!(
        error(&["const X:f32=1.0/0.0;"]).1.kind,
        ConstantErrorKind::DivisionByZero
    );
    let p = evaluated(&["const A:f32=0.1;"]);
    let saved = p.numeric_values().values().next().unwrap();
    assert_eq!(saved.literal, NumericLiteralValue::F32(0.1f32.to_bits()));
}

#[test]
fn strings_booleans_and_aliases_reuse_decoded_values() {
    let p = evaluated(&[
        "const FLAG:bool=true;const ALIAS:bool=FLAG;const TEXT:str=\"a\\nb\";const OTHER:str=TEXT;",
    ]);
    assert_eq!(value(&p, "ALIAS").value.data, ConstantData::Boolean(true));
    assert_eq!(
        value(&p, "OTHER").value.data,
        ConstantData::String("a\nb".into())
    );
}

#[test]
fn module_imports_qualified_members_and_associated_dependencies_keep_original_symbols() {
    let mut p = Program::new(file(
        "use data::LIMIT_VALUE;const RESULT:i64=LIMIT_VALUE+data::LIMIT_VALUE;",
    ));
    p.add_module("data", file("pub const LIMIT_VALUE:i64=7;"))
        .unwrap();
    let mut p = finish(p);
    ConstantEvaluator::new().evaluate(&mut p).unwrap();
    assert_eq!(integer(&p, "RESULT"), 14);
    assert_eq!(value(&p, "RESULT").dependencies.len(), 1);
    let p = evaluated(&[
        "struct Item{const A:usize=Self::SIZE;const B:usize=Self::A*2;}const TOTAL:usize=Item::B;",
    ]);
    assert_eq!(integer(&p, "TOTAL"), 0);
}

#[test]
fn concrete_generic_constants_and_usages_have_separate_canonical_keys() {
    let p = evaluated(&[
        "#(type:T)struct Item{const SIZEOF:usize=T::SIZE;const PAIR:usize=Self::SIZEOF*2;}",
        "const SMALL:usize=Item<u8>::PAIR;",
        "const LARGE:usize=Item<u64>::PAIR;",
    ]);
    assert_eq!(integer(&p, "SMALL"), 2);
    assert_eq!(integer(&p, "LARGE"), 16);
    let entries = p
        .constants()
        .unwrap()
        .entries()
        .filter(|e| !e.key.arguments.is_empty())
        .collect::<Vec<_>>();
    assert_eq!(entries.len(), 4);
    assert!(entries.iter().all(|e| e.key.arguments.len() == 1));
    assert!(p.body_types().contexts().any(|b| p
        .constants()
        .unwrap()
        .in_body(
            &b.key,
            id(&p
                .node(entries[0].declaration)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::ConstantDefinition>()
                .unwrap()
                .value)
        )
        .is_some()));
}

#[test]
fn generic_owner_inside_another_generic_body_is_saved_before_evaluation() {
    let p = evaluated(&[
        "#(type:T)struct Item{const N:usize=T::SIZE;}",
        "#(type:T)fn size(v:T)usize{return Item<T>::N;}",
        "fn a(v:u8){let n=size(v);}",
        "fn b(v:u64){let n=size(v);}",
    ]);
    let mut usages = p
        .body_types()
        .contexts()
        .flat_map(|b| {
            p.node_ids().filter_map(|n| {
                let key = p.constants().unwrap().usage(Some(&b.key), n)?;
                let entry = p.constants().unwrap().get(key)?;
                if !key.arguments.is_empty() {
                    Some(entry.value.data.clone())
                } else {
                    None
                }
            })
        })
        .collect::<Vec<_>>();
    usages.sort_by_key(|v| format!("{v:?}"));
    usages.dedup();
    assert_eq!(
        usages,
        vec![ConstantData::Integer(1), ConstantData::Integer(8)]
    );
}

#[test]
fn generic_arithmetic_overflow_and_cycles_are_checked_per_concrete_instantiation() {
    let (_, err) = error(&[
        "#(type:T)struct Item{const N:usize=18446744073709551615+T::SIZE;}",
        "fn run(v:Item<u8>){}",
    ]);
    assert!(matches!(err.kind, ConstantErrorKind::Overflow(_)));
    assert!(err.context.is_some());
    let (_, err) = error(&[
        "#(type:T)struct Item{const N:usize=Self::M;const M:usize=Self::N;}",
        "fn run(v:Item<u8>){}",
    ]);
    assert!(matches!(err.kind, ConstantErrorKind::Cycle(_)));
    assert!(err.context.is_some());
}

#[test]
fn unused_templates_are_not_given_fictitious_values() {
    let p = evaluated(&["#(type:T)struct Item{const N:usize=T::SIZE;}", "fn run(){}"]);
    assert_eq!(p.constants().unwrap().entries().len(), 0);
    assert_eq!(p.constants().unwrap().templates().count(), 1);
}

#[test]
fn publication_is_transactional_and_getters_never_run_previous_passes() {
    let mut p = Program::new(file("const A:i64=3;"));
    assert!(matches!(
        ConstantEvaluator::new().evaluate(&mut p).unwrap_err()[0].kind,
        ConstantErrorKind::MemoryRequired
    ));
    assert!(!p.is_resolved());
    assert!(p.constants().is_none());
    let mut p = ready(&["const A:i64=2+3;"]);
    let ast = p.ast().clone();
    let typing = p.typing().clone();
    let memory = p.memory().unwrap() as *const _;
    ConstantEvaluator::new().evaluate(&mut p).unwrap();
    let clone = p.clone();
    assert_eq!(p.ast(), &ast);
    assert_eq!(p.typing(), &typing);
    assert_eq!(p.memory().unwrap() as *const _, memory);
    ConstantEvaluator::new().evaluate(&mut p).unwrap();
    assert_eq!(integer(&p, "A"), 5);
    MemoryPlanner::new().plan(&mut p).unwrap();
    assert!(p.constants().is_none());
    assert_eq!(integer(&clone, "A"), 5);
    ConstantEvaluator::new().evaluate(&mut p).unwrap();
    p.set_target(Target {
        os: OperatingSystem::Linux,
        arch: Architecture::Aarch64,
    });
    assert!(p.constants().is_none());
}

#[test]
fn primitive_float_overflow_and_integer_width_invariants_are_checked() {
    use ast::BinaryOperatorKind as O;
    let mut types = crate::types::TypeTable::new();
    for (kind, max) in [
        (B::U8, 255),
        (B::U16, 65535),
        (B::U32, i128::from(u32::MAX)),
        (B::U64, i128::from(u64::MAX)),
        (B::I8, 127),
        (B::I16, 32767),
        (B::I32, i128::from(i32::MAX)),
        (B::I64, i128::from(i64::MAX)),
        (B::Usize, i128::from(u64::MAX)),
        (B::Isize, i128::from(i64::MAX)),
    ] {
        let ty = types.intern(Type::Builtin(kind)).unwrap();
        let v = arithmetic::binary(
            &types,
            ty,
            O::Add,
            ConstantValue {
                ty,
                data: ConstantData::Integer(max),
            },
            ConstantValue {
                ty,
                data: ConstantData::Integer(1),
            },
        )
        .unwrap();
        assert_eq!(
            arithmetic::validate(&types, ty, &v),
            Err(ConstantErrorKind::Overflow(ty))
        );
    }
    for kind in [B::F32, B::F64] {
        let ty = types.intern(Type::Builtin(kind)).unwrap();
        let data = if kind == B::F32 {
            ConstantData::F32(f32::MAX.to_bits())
        } else {
            ConstantData::F64(f64::MAX.to_bits())
        };
        let v = arithmetic::binary(
            &types,
            ty,
            O::Add,
            ConstantValue {
                ty,
                data: data.clone(),
            },
            ConstantValue { ty, data },
        )
        .unwrap();
        assert_eq!(
            arithmetic::validate(&types, ty, &v),
            Err(ConstantErrorKind::NonFinite(ty))
        );
    }
}

#[test]
fn generic_constant_origins_survive_calls_and_scalar_materialization() {
    let p = evaluated(&[
        "#(type:T)struct Item{const N:usize=T::SIZE;}",
        "fn id(v:usize)usize #(return:v){return v;}",
        "fn a(){let n=id(Item<u8>::N);}",
        "fn b(){let n=id(Item<u64>::N);}",
    ]);
    let mut values = BTreeSet::new();
    for body in p.ownership().unwrap().bodies() {
        for step in &body.proof.steps {
            for action in body.proof.actions(step) {
                if let Some(operand) = action.constant {
                    if matches!(
                        operand.origin,
                        crate::ownership::ConstantOrigin::SpecializedSymbol { .. }
                    ) {
                        let value = p.constants().unwrap().operand(&operand).unwrap();
                        let ConstantData::Integer(n) = value.data else {
                            panic!()
                        };
                        values.insert(n);
                    }
                }
            }
        }
    }
    assert_eq!(values, BTreeSet::from([1, 8]));
}

#[test]
fn inactive_constants_do_not_enter_the_dependency_graph() {
    // Feed the stage an indexed conditional AST, independent of the general
    // parser's existing quoted-target-token limitation.
    let mut ast = file("const GOOD:i64=7;");
    let span = Span::default();
    let syntax = crate::cst::Node::from_tree("conditional_package_section", vec![], span);
    ast.items
        .push(ast::Item::Conditional(ast::ConditionalPackageSection {
            condition: ast::ConditionalAnnotation {
                condition: ast::SystemCondition::Comparison(ast::SystemComparison {
                    property: ast::SystemProperty::Os,
                    operator: ast::SystemEquality::Equal,
                    value: ast::SystemValue::Windows,
                    syntax: syntax.clone(),
                    node_id: None,
                    scope_id: None,
                    span,
                }),
                syntax: syntax.clone(),
                node_id: None,
                scope_id: None,
                span,
            },
            items: file("const BAD:i64=BAD;").items,
            syntax,
            node_id: None,
            scope_id: None,
            span,
        }));
    let mut p = finish(Program::new(ast));
    ConstantEvaluator::new().evaluate(&mut p).unwrap();
    assert_eq!(p.constants().unwrap().entries().len(), 1);
    assert_eq!(integer(&p, "GOOD"), 7);
}

#[test]
fn float_expression_overflow_reports_the_failing_operation() {
    let (p, err) = error(&["const X:f32=10000000000.0*10000000000.0*10000000000.0*10000000000.0;"]);
    assert!(matches!(err.kind, ConstantErrorKind::NonFinite(_)));
    assert!(p
        .node(err.node_id)
        .unwrap()
        .as_any()
        .is::<ast::BinaryExpression>());
}

#[test]
fn shift_count_type_is_independent_of_the_left_operand_width() {
    let p = evaluated(&["const COUNT:u64=3;const OUT:u8=1<<COUNT;"]);
    assert_eq!(integer(&p, "OUT"), 8);
    assert_eq!(
        error(&["const ZERO:f32=-0.0;const BAD:f32=1.0/ZERO;"])
            .1
            .kind,
        ConstantErrorKind::DivisionByZero
    );
}
