use super::*;
use crate::{ast, cst, grammar};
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

fn resolved(text: &str) -> Program {
    let mut p = Program::new(file(text));
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    p
}
fn analyze(text: &str) -> Program {
    let mut p = resolved(text);
    TypeAnalyzer::new().resolve(&mut p).unwrap();
    p
}
fn errors(text: &str) -> Vec<TypeAnalysisError> {
    let mut p = resolved(text);
    let old = p.clone();
    let err = TypeAnalyzer::new().resolve(&mut p).unwrap_err();
    assert_eq!(p.typing(), old.typing());
    assert_eq!(p.ast(), old.ast());
    assert_eq!(p.symbols(), old.symbols());
    assert_eq!(p.resolutions(), old.resolutions());
    err
}

#[test]
fn sequence_push_saves_ordinary_argument_types_and_retain_contracts() {
    let p = analyze("fn append(values:[u8],item:retain u8){values.push(item);}");
    let call = p
        .call_types()
        .resolved()
        .find(|call| p.call_types().sequence_push(call.node_id).is_some())
        .unwrap();
    let primitive = p.call_types().sequence_push(call.node_id).unwrap();
    assert_eq!(call.parameters, [primitive.element]);
    assert!(
        matches!(p.types().get(primitive.owner), Some(types::Type::Sequence(element)) if *element == primitive.element)
    );
    assert_eq!(
        call.contracts,
        [types::ParameterContract {
            retain: true,
            read: false,
            send: false
        }]
    );
    assert!(matches!(
        p.types().get(call.return_type),
        Some(types::Type::Unit)
    ));
}

#[test]
fn sequence_push_checks_item_arity_type_and_direct_invocation() {
    for source in [
        "fn append(values:[u8]){values.push();}",
        "fn append(values:[u8]){values.push(1,2);}",
        "fn append(values:[u8]){values.push(true);}",
        "fn append(values:[u8]){let method=values.push;}",
        "fn append(values:[u8]){values.push<u8>(1);}",
    ] {
        assert!(!errors(source).is_empty(), "{source}");
    }
}

#[test]
fn generic_sequence_push_uses_the_concrete_saved_body_context() {
    let p = analyze(concat!(
        "#(type:T)struct Vector{data:[T];new(){}",
        "pub fn push(self,item:retain T){self.data.push(item);}}",
        "fn main(){let vector:Vector<i64>=Vector::new();vector.push(1);}"
    ));
    assert!(
        p.body_types()
            .contexts()
            .any(|body| body.calls.resolved().any(|call| {
                body.calls
                    .sequence_push(call.node_id)
                    .is_some_and(|primitive| {
                        matches!(
                            p.types().get(primitive.element),
                            Some(types::Type::Builtin(ast::BuiltinTypeKind::I64))
                        )
                    })
            }))
    );
}
#[test]
fn full_type_stage_covers_calls_members_closures_patterns_and_body_contexts() {
    // Build source components individually to keep this a semantic regression,
    // independent of general-parser alternative growth on long fixtures.
    let mut source = file(
        "fn main(value:Item)u8{let action=|n|{double(n)};let result:u8=action(2);return value[1]+result;}",
    );
    let mut definitions = file("struct Item{value:u8;fn index(self: read,pos:usize)u8{}}").items;
    definitions.extend(file("#(type:T)fn double(value:T)T{return value+value;}").items);
    definitions.append(&mut source.items);
    source.items = definitions;
    let mut p = Program::new(source);
    p.set_target(crate::program::Target {
        os: crate::program::OperatingSystem::Linux,
        arch: crate::program::Architecture::Aarch64,
    });
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    let ast = p.ast().clone();
    let symbols = p.symbols().clone();
    TypeAnalyzer::new().resolve(&mut p).unwrap();
    assert!(p.has_type_resolution());
    assert!(p.typing().is_complete());
    assert_eq!(p.ast(), &ast);
    assert_eq!(p.symbols(), &symbols);
    assert!(p.body_types().contexts().count() > 0);
    assert!(!p.has_deferred_calls());
    assert!(!p.has_deferred_members());
}
#[test]
fn templates_wait_for_instantiation_and_concrete_nominal_operators_are_rejected() {
    let p = analyze("#(type:T)fn sum(value:T)T{return value+value;}fn main(){}");
    assert!(p.has_type_resolution());
    assert!(p.body_types().templates().count() > 0);
    assert_eq!(p.body_types().contexts().len(), 0);
    assert!(
        errors("struct Item{}fn main(a:Item)Item{return a+a;}")
            .iter()
            .any(|e| e.message.contains("operators on nominal"))
    );
    assert!(errors("struct Item{}#(type:T)fn sum(value:T)T{return value+value;}fn main(value:Item){let n=sum(value);}").iter().any(|e|e.context.is_some()));
}
#[test]
fn incomplete_values_do_not_silently_complete_the_stage() {
    assert!(
        errors("fn main(){let action=|n|{};}")
            .iter()
            .any(|e| e.stage == "completion")
    );
    assert!(
        errors("fn main(){let n:usize=1;}")
            .iter()
            .any(|e| e.message.contains("Target"))
    );
    assert!(errors("#(type:T with {fn missing(self)u8;})struct Required{value:T;}fn main(value:Required<u8>){}").iter().any(|e|e.message.contains("feature requirement")));
}
#[test]
fn generic_literal_errors_include_the_instantiation_and_preserve_existing_results() {
    let err = errors("#(type:T)fn number()T{return 256;}fn main(){let n:u8=number();}");
    assert!(
        err.iter()
            .any(|e| e.context.is_some() && e.stage == "generic bodies")
    );
    errors("fn main(){return 1;}");
    errors("fn main()u8{return;}");
}
#[test]
fn orchestration_requires_saved_name_resolution_and_is_repeatable() {
    let mut p = Program::new(file("fn main(){}"));
    let old = p.clone();
    assert_eq!(
        TypeAnalyzer::new().resolve(&mut p).unwrap_err()[0].stage,
        "prerequisite"
    );
    assert_eq!(p.typing(), old.typing());
    assert_eq!(p.ast(), old.ast());
    assert_eq!(p.symbols(), old.symbols());
    assert_eq!(p.resolutions(), old.resolutions());
    let mut p =
        analyze("#(type:T)fn identity(value:T)T{return value;}fn main(){let n=identity(1);}");
    let old = p.clone();
    TypeAnalyzer::new().resolve(&mut p).unwrap();
    assert_eq!(p.typing(), old.typing());
    assert_eq!(p.ast(), old.ast());
    assert_eq!(p.symbols(), old.symbols());
    assert_eq!(p.resolutions(), old.resolutions());
    crate::expression_typer::ExpressionTyper::new()
        .resolve(&mut p)
        .unwrap();
    assert!(!p.has_type_resolution());
    assert!(old.has_type_resolution());
}
#[test]
fn generic_callback_use_supplies_context_to_inferred_closure_parameters() {
    let p = analyze(
        "#(type:F)fn apply(action:F)u8{return action(1);}fn main(){let action=|n|{n};let result=apply(action);}",
    );
    assert!(p.has_type_resolution());
    assert!(p.body_types().contexts().count() > 0);
    assert!(!p.has_deferred_callables());
    let p = analyze(
        "#(type:F)fn apply(action:F){action(1);}fn main(){let action=|n|{};apply(action);}",
    );
    assert!(p.has_type_resolution());
}
#[test]
fn polymorphic_function_items_can_be_passed_to_generic_callers() {
    let p = analyze(
        "#(type:T)fn identity(value:T)T{return value;}#(type:F)fn apply(action:F)u8{return action(1);}fn main(){let result=apply(identity);}",
    );
    assert!(p.has_type_resolution());
    assert_eq!(p.body_types().contexts().len(), 2);
    assert!(errors("#(type:T)fn identity(value:T)T{return value;}#(type:F)fn apply(action:F)u8{return action(1.0);}fn main(){let result=apply(identity);}").iter().any(|e|e.context.is_some()));
}
#[test]
fn unit_and_instantiated_return_types_are_stored_without_backend_normalization() {
    let p = analyze("fn main(){}");
    let signature = p.signatures().functions().next().unwrap();
    assert_eq!(signature.return_type, None);
    let result = p.function_return_type(signature.symbol).unwrap();
    assert_eq!(p.types().get(result), Some(&types::Type::Unit));
    let p = analyze("#(type:T)fn identity(value:T)T{return value;}fn main(){let n=identity(1);}");
    let body = p.body_types().contexts().next().unwrap();
    assert_eq!(
        p.types().get(body.return_type.unwrap()),
        Some(&types::Type::Builtin(ast::BuiltinTypeKind::I64))
    );
}

#[test]
fn is_constraints_apply_to_inferred_calls_and_enum_payloads() {
    analyze("#(type:I is i64|u8)fn identity(value:I)I{return value;}fn main(){let v=identity(1);}");
    let errors = errors(
        "#(type:I is u8)fn identity(value:I)I{return value;}fn main(value:bool){let v=identity(value);}",
    );
    assert!(
        errors.iter().any(|e| e.message.contains("allowed types")),
        "{errors:?}"
    );
    analyze(
        "#(type:I is i64|u8)enum Bound{Included(I),Unbounded}fn main(){let b:Bound<i64>=Bound<i64>::Included(1);}",
    );
}

#[test]
fn inferred_variants_and_concrete_generic_bodies_cannot_bypass_is_bounds() {
    analyze("#(type:I is i64|u8)enum Bound{Included(I)}fn main(){let b=Bound::Included(1);}");
    let source = "#(type:I is i64|u8)enum Bound{Included(I)}fn main(value:bool){let b=Bound::Included(value);}";
    assert!(
        errors(source)
            .iter()
            .any(|e| e.message.contains("allowed types"))
    );
    let source = "#(type:I is i64|u8)enum Bound{Included(I)}#(type:T)fn wrap(value:T){let b=Bound::Included(value);}fn main(value:bool){wrap(value);}";
    assert!(
        errors(source)
            .iter()
            .any(|e| e.message.contains("allowed types"))
    );
}

#[test]
fn range_access_uses_saved_ordinary_calls_and_method_parameter_context() {
    let p = analyze(
        "struct Data{fn range(self: read,start:u8,end:u8)u8{return start+end;}}fn read(data:Data)u8{return data[1..3];}",
    );
    let range = p
        .node_ids()
        .find(|&n| {
            p.node(n)
                .unwrap()
                .as_any()
                .is::<ast::RangeAccessExpression>()
        })
        .unwrap();
    let call_id = p.value_types().range_call(range).unwrap();
    let call = p.call_types().get(call_id).unwrap();
    assert_eq!(call.parameters.len(), 2);
    assert_eq!(p.type_of(range), Some(call.return_type));
    assert!(matches!(
        p.types().get(call.return_type),
        Some(crate::types::Type::Builtin(ast::BuiltinTypeKind::U8))
    ));
    assert_ne!(range, call_id);
    assert!(
        p.node(call_id)
            .unwrap()
            .as_any()
            .is::<ast::CallExpression>()
    );
    let original = p.ast().clone();
    let mut again = p.clone();
    TypeAnalyzer::new().resolve(&mut again).unwrap();
    assert_eq!(again.ast(), &original);
    assert_eq!(again.value_types(), p.value_types());
}

fn range_resolved_parts(pieces: &[&str]) -> Program {
    let mut source = file(pieces[0]);
    for piece in &pieces[1..] {
        source.items.extend(file(piece).items);
    }
    let mut p = Program::new(source);
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    p
}

#[test]
fn range_access_infers_generic_method_arguments_and_rechecks_constraints() {
    for pieces in [
        vec![
            "struct Data{#(type:I is i64|u8)fn range(self: read,start:I,end:I)I{return start;}}",
            "fn read(data:Data)i64{return data[1..3];}",
        ],
        vec![
            "#(type:T with {fn range(self: read,start:i64,end:i64)i64;})fn read(data:T)i64{return data[1..3];}",
            "struct Data{fn range(self: read,start:i64,end:i64)i64{return end;}}",
            "fn main(data:Data)i64{return read(data);}",
        ],
    ] {
        let mut p = range_resolved_parts(&pieces);
        TypeAnalyzer::new().resolve(&mut p).unwrap();
    }
    let mut p = range_resolved_parts(&[
        "struct Data{#(type:I is u8)fn range(self: read,start:I,end:I)I{return start;}}",
        "fn read(data:Data)i64{return data[1..3];}",
    ]);
    let err = TypeAnalyzer::new().resolve(&mut p).unwrap_err();
    assert!(
        err.iter().any(|e| e.message.contains("allowed types")),
        "{err:?}"
    );
}

#[test]
fn invalid_range_protocols_fail_without_publishing_partial_types() {
    for (source, message) in [
        (
            "struct Data{}fn read(data:Data)i64{return data[1..3];}",
            "range",
        ),
        (
            "struct Data{fn range(self,start:i64)i64{return start;}}fn read(data:Data)i64{return data[1..3];}",
            "Arity",
        ),
        (
            "struct Data{fn range(self,start:f64,end:f64)f64{return start;}}fn read(data:Data)f64{return data[1.0..3.0];}",
            "integers",
        ),
        (
            "struct Data{fn range(self,start:bool,end:bool)bool{return start;}}fn read(data:Data)bool{return data[(1==1)..(1==0)];}",
            "integers",
        ),
        (
            "struct Data{fn range(self,start:u8,end:u8)u8{return start;}}fn read(data:Data)u8{return data[256..3];}",
            "IntegerOverflow",
        ),
    ] {
        let at = source.find("fn read").unwrap();
        let mut p = range_resolved_parts(&[&source[..at], &source[at..]]);
        let before = p.typing().clone();
        let err = TypeAnalyzer::new().resolve(&mut p).unwrap_err();
        assert_eq!(p.typing(), &before);
        assert!(
            err.iter().any(|e| e.message.contains(message)),
            "{source}: {err:?}"
        );
    }
    // Receiver-free two-argument headers have expensive parser alternatives.
    // Keep this a semantic check using the already built method components.
    let mut source = file("struct Data{fn range(self,start:i64,end:i64)i64{return start;}}");
    let ast::Item::Struct(data) = &mut source.items[0] else {
        panic!()
    };
    let ast::StructMember::Method(method) = &mut data.members[0] else {
        panic!()
    };
    method.header.receiver = None;
    source
        .items
        .extend(file("fn read(data:Data)i64{return data[1..3];}").items);
    let mut p = Program::new(source);
    crate::resolver::Resolver::new().resolve(&mut p).unwrap();
    let err = TypeAnalyzer::new().resolve(&mut p).unwrap_err();
    assert!(
        err.iter()
            .any(|e| e.message.to_lowercase().contains("instance")),
        "{err:?}"
    );
}

#[test]
fn range_implicit_method_selection_obeys_module_visibility() {
    for (visibility, valid) in [("", false), ("pub ", true)] {
        let mut p = Program::new(file(
            "use library::Data;fn read(data:Data)i64{return data[1..3];}",
        ));
        p.add_module("library",file(&format!("pub struct Data{{{visibility}fn range(self: read,start:i64,end:i64)i64{{return end-start;}}}}"))).unwrap();
        crate::resolver::Resolver::new().resolve(&mut p).unwrap();
        let result = TypeAnalyzer::new().resolve(&mut p);
        assert_eq!(result.is_ok(), valid, "{result:?}");
        if let Err(errors) = result {
            assert!(
                errors
                    .iter()
                    .any(|e| e.message.to_lowercase().contains("private")),
                "{errors:?}"
            );
            assert!(!p.has_type_resolution());
        }
    }
}

#[test]
fn builtin_byte_ranges_are_same_type_and_use_saved_primitive_interfaces() {
    for expression in [
        "bytes[1..3]",
        "bytes.range(1,3)",
        "bytes[0..0]",
        "bytes[1..4][0..1]",
    ] {
        let p = analyze(&format!("fn slice(bytes:[u8])[u8]{{return {expression};}}"));
        assert!(
            p.call_types()
                .resolved()
                .any(|c| p.call_types().byte_range(c.node_id).is_some())
        );
        let signature = p
            .signature(p.symbols().lookup(p.root_scope(), "slice").unwrap())
            .unwrap();
        assert_eq!(signature.parameters[0].ty.type_id(), signature.return_type);
    }
    let err = errors("fn slice(bytes:[u8])[u8]{return bytes[1.0..3.0];}");
    assert!(
        err.iter().any(|e| e.message.contains("integers")),
        "{err:?}"
    );
}

#[test]
fn native_address_and_operand_typing_consume_existing_resolutions() {
    let p = analyze(
        "fn f(value:i64){unchecked {let address=addrof(value);let item=valueof<i64>(address);@c++ { ${value} = ${item}; }}}",
    );
    for node in p.node_ids() {
        let any = p.node(node).unwrap().as_any();
        if any.is::<ast::AddressOfExpression>() {
            assert!(matches!(p.types().get(p.type_of(node).unwrap()),
                Some(crate::types::Type::Address(target)) if p.types().get(*target) == Some(&crate::types::Type::Builtin(ast::BuiltinTypeKind::I64))));
        }
        if any.is::<ast::ValueOfExpression>() {
            assert_eq!(
                p.types().get(p.type_of(node).unwrap()),
                Some(&crate::types::Type::Builtin(ast::BuiltinTypeKind::I64))
            );
        }
    }
    assert!(!errors("fn f(){unchecked{let value=valueof<i64>(true);}}").is_empty());
}

#[test]
fn native_addresses_cannot_be_consumed_by_checked_expressions() {
    assert!(
        !errors("fn main(){let get=|value:i64|{unchecked{return addrof(value);}};let p=get(1);}")
            .is_empty()
    );
}

#[test]
fn tuple_call_results_publish_projected_bindings_without_retyping_the_call() {
    analyze(
        "fn pair()(i64,u64){return (1,2);}fn main()i64{let (first,second)=pair();if second!=2{return 0;}return first;}",
    );
    analyze(
        "#(type:T)fn pair(value:T)(T,bool){return (value,true);}fn main()i64{let (first,second)=pair(42);if second{return first;}return 0;}",
    );
    assert!(!errors("fn pair()(i64,u64){return (1,2);}fn main(){let (a,b,c)=pair();}").is_empty());
}

#[test]
fn explicit_unit_uses_existing_unit_identity_and_rejects_value_return_mismatch() {
    analyze(
        "enum Outcome<T>{Ok(T),#(?)Failure}fn empty()(){return ();}fn main(){let value:()=empty();let result:Outcome<()>=Outcome::Ok(());}",
    );
    assert!(!errors("fn invalid()i64{return ();}").is_empty());
    assert!(!errors("fn invalid(){return 1;}").is_empty());
}

#[test]
fn question_does_not_invoke_from_implicitly() {
    let source = "enum Outcome<T,E>{Ok(T),#(?)Err(E)}enum Inner{Bad}struct Outer{new(){}pub fn from(inner:read Inner)Outer{return Outer::new();}}fn source()Outcome<i64,Inner>{return Outcome::Err(Inner::Bad);}fn target()Outcome<i64,Outer>{let value=source()?;return Outcome::Ok(value);}";
    assert!(errors(source).iter().any(|e| {
        e.message
            .contains("construct and return the destination error explicitly")
    }));
}

#[test]
fn explicit_error_mapping_is_an_ordinary_call() {
    let p = analyze(
        "enum Outcome<T,E>{Ok(T),#(?)Err(E)}enum Inner{Bad}struct Outer{new(){}pub fn from(inner:read Inner)Outer{return Outer::new();}}fn source()Outcome<i64,Inner>{return Outcome::Err(Inner::Bad);}fn target()Outcome<i64,Outer>{let result=source();match result{Outcome::Ok(value)=>{return Outcome::Ok(value);},Outcome::Err(error)=>{return Outcome::Err(Outer::from(error));}}}",
    );
    assert!(p.error_sets().is_none());
    assert!(p.call_types().resolved().any(|c| {
        p.signature_of(c.declaration)
            .is_some_and(|s| p.symbols().symbol(s.symbol).unwrap().name == "from")
    }));
}

#[test]
fn explicit_error_mapping_checks_ordinary_call_signatures() {
    for method in [
        "pub fn from(self,inner:Inner)Outer{return Outer::new();}",
        "pub async fn from(inner:Inner)Outer{return Outer::new();}",
        "pub fn from(inner:bool)Outer{return Outer::new();}",
        "pub fn from(inner:Inner)i64{return 1;}",
    ] {
        let source = format!(
            "enum Outcome<T,E>{{Ok(T),#(?)Err(E)}}enum Inner{{Bad}}struct Outer{{new(){{}}{method}}}fn source()Outcome<i64,Inner>{{return Outcome::Err(Inner::Bad);}}fn target()Outcome<i64,Outer>{{let result=source();match result{{Outcome::Ok(value)=>{{return Outcome::Ok(value);}},Outcome::Err(error)=>{{return Outcome::Err(Outer::from(error));}}}}}}"
        );
        assert!(!errors(&source).is_empty(), "{method}");
    }
}

#[test]
fn explicit_error_mapping_respects_concrete_generic_constraints_and_send_requirements() {
    let prefix = "enum Outcome<T,E>{Ok(T),#(?)Err(E)}enum Inner{Bad}enum Other{Bad}";
    for structure in [
        "struct Outer{new(){}#(type:E is Other)pub fn from(inner:E)Outer{return Outer::new();}}",
        "struct Local:!send{new(){}}struct Outer{new(){}#(type:E)pub fn from(inner:send E)Outer{return Outer::new();}}",
    ] {
        let error_value = if structure.contains("Local") {
            "Local::new()"
        } else {
            "Inner::Bad"
        };
        let error_type = if structure.contains("Local") {
            "Local"
        } else {
            "Inner"
        };
        let source = format!(
            "{prefix}{structure}fn source()Outcome<i64,{error_type}>{{return Outcome::Err({error_value});}}fn target()Outcome<i64,Outer>{{let result=source();match result{{Outcome::Ok(value)=>{{return Outcome::Ok(value);}},Outcome::Err(error)=>{{return Outcome::Err(Outer::from<{error_type}>(error));}}}}}}"
        );
        assert!(!errors(&source).is_empty(), "{structure}");
    }
}
