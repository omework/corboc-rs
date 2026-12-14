use super::*;

fn file(input: &str) -> ast::SourceFile {
    ast::Builder::new()
        .source_file(&cst("source_file", input))
        .unwrap()
}

fn self_type() -> ast::Type {
    // Isolate the existing TYPE_SELF/SPECIALIZED_STRUCT parser overlap.
    ast::Builder::new().ty(&cst("TYPE_SELF", "Self")).unwrap()
}

fn feature(annotation: &mut ast::Annotation) -> &mut ast::FeatureTypeAnnotation {
    let ast::Annotation::FeatureType(annotation) = annotation else {
        panic!()
    };
    annotation
}

fn method(member: &mut ast::FeatureTypeMember) -> &mut ast::MethodHeaderDefinition {
    let ast::FeatureTypeMember::Method(header) = member else {
        panic!()
    };
    header
}

fn self_targets(program: &Program) -> Vec<&Symbol> {
    program
        .node_ids()
        .filter_map(|node| {
            let component = program.node(node)?;
            if component.as_any().is::<ast::SelfType>()
                || component
                    .as_any()
                    .downcast_ref::<ast::NamedType>()
                    .is_some_and(|ty| ty.path.segments[0].name.text == "Self")
            {
                Some(
                    program
                        .symbols()
                        .symbol(program.symbol_of(node).expect("bound Self"))
                        .unwrap(),
                )
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn feature_self_binds_to_the_existing_parameter_declaration_without_a_struct_owner() {
    let builder = ast::Builder::new();
    let mut ast = file("#(type:T with {fn clone(self) u8;})fn apply() {}");
    let ast::Item::Function(apply) = &mut ast.items[0] else {
        panic!()
    };
    let annotation = feature(&mut apply.header.annotations[0]);
    let clone = method(&mut annotation.blocks[0].members[0]);
    clone.return_type = Some(self_type());

    // Resolve both standalone SelfType and the named-path representation in a
    // compound parameter type, without re-parsing the enclosing source.
    let mut parameter = builder
        .parameter(&cst("METHOD_IDENTIFIER_PARAM", "value:u8"))
        .unwrap();
    let ast::Parameter::Whole(value) = &mut parameter else {
        panic!()
    };
    let mut tuple = builder.ty(&cst("TYPE", "(u8,bool)")).unwrap();
    let ast::Type::Tuple(elements) = &mut tuple else {
        panic!()
    };
    elements.elements[0] = self_type();
    elements.elements[1] = builder.ty(&cst("STRUCT_NAME", "Self")).unwrap();
    value.ty = tuple;
    clone.parameters.push(parameter);
    // Static requirement headers have the same Self owner as receiver methods.
    let ast::Item::Function(mut factory) = file("fn make() u8 {}").items.remove(0) else {
        panic!()
    };
    factory.header.return_type = Some(self_type());
    annotation.blocks[0]
        .members
        .push(ast::FeatureTypeMember::Function(factory.header));

    let program = resolve_program(Program::new(ast));
    let ast::Item::Function(apply) = &program.ast().items[0] else {
        panic!()
    };
    let ast::Annotation::FeatureType(annotation) = &apply.header.annotations[0] else {
        panic!()
    };
    let parameter = program
        .declared_symbols(id(&annotation.declaration))
        .unwrap()[0];
    let targets = self_targets(&program);
    assert_eq!(targets.len(), 4);
    for target in targets {
        assert_eq!(target.id, parameter);
        assert_eq!(target.kind, SymbolKind::TypeParameter);
        assert!(std::ptr::eq(
            program
                .declaration(target.id)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::GenericTypeDeclaration>()
                .unwrap(),
            &annotation.declaration
        ));
    }
    // A rerun preserves existing AST/CST values and established links.
    let mut rerun = program.clone();
    Resolver::new().resolve(&mut rerun).unwrap();
    assert_eq!(rerun.ast(), program.ast());
    assert_eq!(rerun.symbols(), program.symbols());
    assert_eq!(rerun.resolutions(), program.resolutions());
}

#[test]
fn alternatives_and_successive_features_restore_the_enclosing_struct_owner() {
    let mut ast = file(
        "#(type:T with {fn clone(self) u8;}|{fn clone(self) u16;})#(type:U with {fn clone(self) u32;})struct Box {value:u8;fn get(self) u8 {}}",
    );
    let ast::Item::Struct(structure) = &mut ast.items[0] else {
        panic!()
    };
    for annotation in &mut structure.annotations {
        for block in &mut feature(annotation).blocks {
            method(&mut block.members[0]).return_type = Some(self_type());
        }
    }
    let ast::StructMember::Field(field) = &mut structure.members[0] else {
        panic!()
    };
    field.ty = self_type();
    let ast::StructMember::Method(get) = &mut structure.members[1] else {
        panic!()
    };
    get.header.return_type = Some(self_type());

    let program = resolve_program(Program::new(ast));
    let targets = self_targets(&program);
    let names: Vec<_> = targets.iter().map(|symbol| symbol.name.as_str()).collect();
    assert_eq!(names, ["T", "T", "U", "Box", "Box"]);
    assert_eq!(targets[0].id, targets[1].id);
    assert_ne!(targets[0].id, targets[2].id);
    assert_eq!(targets[3].kind, SymbolKind::Struct);
    assert_eq!(targets[3].id, targets[4].id);
}

#[test]
fn nested_features_restore_the_outer_constrained_parameter_for_remaining_signatures() {
    let mut ast = file(
        "#(type:T with {#(type:U with {fn inner(self) u8;})fn outer(self) u16;fn next(self) u32;})fn apply() {}",
    );
    let ast::Item::Function(apply) = &mut ast.items[0] else {
        panic!()
    };
    let block = &mut feature(&mut apply.header.annotations[0]).blocks[0];
    let outer = method(&mut block.members[0]);
    outer.return_type = Some(self_type());
    let nested = feature(&mut outer.annotations[0]);
    method(&mut nested.blocks[0].members[0]).return_type = Some(self_type());
    method(&mut block.members[1]).return_type = Some(self_type());

    let program = resolve_program(Program::new(ast));
    let targets = self_targets(&program);
    assert_eq!(
        targets
            .iter()
            .map(|symbol| symbol.name.as_str())
            .collect::<Vec<_>>(),
        ["U", "T", "T"]
    );
    assert_ne!(targets[0].id, targets[1].id);
    assert_eq!(targets[1].id, targets[2].id);
}

#[test]
fn invalid_feature_signatures_do_not_leak_their_self_owner_or_publish_partial_results() {
    let mut ast = file("#(type:T with {fn invalid(self) Missing;fn clone(self) u8;})fn apply() {}");
    let ast::Item::Function(apply) = &mut ast.items[0] else {
        panic!()
    };
    method(&mut feature(&mut apply.header.annotations[0]).blocks[0].members[1]).return_type =
        Some(self_type());
    apply.header.return_type = Some(self_type());
    let mut program = Program::new(ast);
    let before = program.clone();
    let errors = Resolver::new().resolve(&mut program).unwrap_err();
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(
        matches!(&errors[0].kind, ResolutionErrorKind::UnknownName {name} if name == "Missing")
    );
    assert!(matches!(&errors[1].kind, ResolutionErrorKind::UnknownName {name} if name == "Self"));
    let ast::Item::Function(apply) = &program.ast().items[0] else {
        panic!()
    };
    assert_eq!(
        errors[1].node_id,
        id(apply.header.return_type.as_ref().unwrap())
    );
    assert_eq!(program.ast(), before.ast());
    assert_eq!(program.symbols(), before.symbols());
    assert_eq!(program.resolutions(), before.resolutions());
    assert_eq!(program.node_scopes(), before.node_scopes());
}
