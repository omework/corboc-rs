//! Check declared return relationships against successful common-engine proof
//! resources. This is a boundary proof query, not another ownership interpreter.
use super::*;
use crate::body_typer::BodyKey;
use crate::types::ReturnContract;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReturnOriginSource {
    Stored {
        position: OwnershipPosition,
        storage: AddressId,
    },
    Restitution {
        holder: OwnershipPosition,
        predecessor: SavedPredecessor,
    },
}
#[derive(Clone, Debug)]
pub struct ReturnOriginWitness {
    pub event: usize,
    pub input: InputRegion,
    pub source: ReturnOriginSource,
    /// A factored relation in ReturnContractProof::guards, with an explicit
    /// substitution from the original body's immutable predicate equations.
    pub when: GuardId,
}
#[derive(Clone)]
pub struct ReturnContractProof {
    pub body: BodyKey,
    pub contract: ReturnContract,
    pub origins: Vec<ReturnOriginWitness>,
    pub guards: GuardProof,
    pub predicate_bindings: BTreeMap<PredicateId, GuardId>,
    proof: std::sync::Arc<GuardedBodyProof>,
}
impl std::fmt::Debug for ReturnContractProof {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("ReturnContractProof")
            .field("body", &self.body)
            .field("contract", &self.contract)
            .field("origins", &self.origins)
            .field("guards", &self.guards)
            .field("predicate_bindings", &self.predicate_bindings)
            .finish()
    }
}
impl ReturnContractProof {
    pub fn proof(&self) -> &std::sync::Arc<GuardedBodyProof> {
        &self.proof
    }
}

struct Predicates<'a> {
    source: &'a GuardProof,
    arena: GuardArena,
    variables: HashMap<PredicateId, GuardId>,
    mapped: HashMap<GuardId, GuardId>,
}
impl<'a> Predicates<'a> {
    fn new(source: &'a GuardProof) -> Self {
        Self {
            source,
            arena: GuardArena::new(),
            variables: HashMap::new(),
            mapped: HashMap::new(),
        }
    }
    fn guard(&mut self, source: GuardId) -> Result<GuardId, ValidationError> {
        if let Some(&known) = self.mapped.get(&source) {
            return Ok(known);
        }
        let mut pending = vec![source];
        let mut seen = HashSet::new();
        while let Some(guard) = pending.pop() {
            if !seen.insert(guard) {
                continue;
            }
            if let Some(decision) = self.source.decision(guard).map_err(gap)? {
                if !self.variables.contains_key(&decision.predicate) {
                    self.variables
                        .insert(decision.predicate, self.arena.new_predicate());
                }
                if !self.mapped.contains_key(&guard) {
                    pending.extend([decision.yes, decision.no]);
                }
            }
        }
        let mapped = self
            .source
            .instantiate(&mut self.arena, source, &self.variables)
            .map_err(gap)?;
        self.mapped.insert(source, mapped);
        Ok(mapped)
    }
    fn conjunction(&mut self, terms: &[GuardId]) -> Result<GuardId, ValidationError> {
        let mut result = self.arena.truth();
        for &term in terms {
            let term = self.guard(term)?;
            result = self.arena.and(result, term).map_err(gap)?;
        }
        Ok(result)
    }
}

pub(super) fn verify(
    proof: &std::sync::Arc<GuardedBodyProof>,
    code: &CallableEffects,
    ids: &OwnershipIdentities,
) -> Result<Option<ReturnContractProof>, ValidationError> {
    let Some(contract) = &code.return_contract else {
        return Ok(None);
    };
    if contract
        .alternatives
        .iter()
        .flatten()
        .any(|source| source.parameter >= code.parameters.len())
    {
        return Err(gap("return contract source outside formal input interface"));
    }
    if proof.key != code.key {
        return Err(gap("foreign return relationship body proof"));
    }
    let resources = &proof.resources;
    let mut predicates = Predicates::new(&resources.guards);
    let mut witnesses = vec![];
    for &event in &proof.root_returns {
        let returned = proof
            .events
            .get(event)
            .ok_or_else(|| gap("missing return event"))?;
        let GuardedWitness::Return {
            when, positions, ..
        } = &returned.witness
        else {
            return Err(gap("invalid return event"));
        };
        let mut present = BTreeMap::<InputRegion, GuardId>::new();
        let mut reached = BTreeMap::<OwnershipPosition, GuardId>::new();
        let mut pending = vec![];
        for (selected, root) in positions {
            let physical = std::iter::once(root).chain(
                resources
                    .descendants
                    .get(root)
                    .into_iter()
                    .flatten()
                    .filter(|position| *position != root),
            ).map(|position| (vec![], position.clone()));
            let members = resources.member_positions_at(root, returned.point, *when).map_err(gap)?;
            let candidates = physical.chain(members.into_iter().map(|member| (member.condition.terms().to_vec(), member.value)));
            for (membership, position) in candidates {
                for (stored, &storage) in resources
                    .storage
                    .at(&resources.guards, &position, returned.point, *when)
                    .map_err(gap)?
                {
                    for (live, ()) in resources
                        .active
                        .at(&resources.guards, &position, returned.point, *when)
                        .map_err(gap)?
                    {
                        for (ready, ()) in resources
                            .initialized
                            .at(&resources.guards, &position, returned.point, *when)
                            .map_err(gap)?
                        {
                            let mut terms = vec![*when, *selected, stored, live, ready];
                            terms.extend_from_slice(&membership);
                            let condition = predicates.conjunction(&terms)?;
                            if predicates.arena.is_false(condition).map_err(gap)? {
                                continue;
                            }
                            if let Some(input) = proof.entry.input_origin(ids, storage) {
                                record_origin(
                                    event,
                                    input,
                                    ReturnOriginSource::Stored {
                                        position: position.clone(),
                                        storage,
                                    },
                                    condition,
                                    &mut predicates,
                                    &mut present,
                                    &mut witnesses,
                                )?;
                            }
                            enqueue(
                                position.clone(),
                                condition,
                                &mut reached,
                                &mut pending,
                                &mut predicates,
                            )?;
                        }
                    }
                }
            }
        }
        // Reachability over saved predecessor relationships. Each position has
        // one growing guard equation; paths/worlds are never enumerated.
        while let Some(holder) = pending.pop() {
            let reachable = reached[&holder];
            for (under, predecessor) in resources
                .predecessor
                .at(&resources.guards, &holder, returned.point, *when)
                .map_err(gap)?
            {
                let under = predicates.guard(under)?;
                let condition = predicates.arena.and(reachable, under).map_err(gap)?;
                if predicates.arena.is_false(condition).map_err(gap)? {
                    continue;
                }
                let origin = match predecessor {
                    SavedPredecessor::Definitive => None,
                    SavedPredecessor::Input(input) => Some(input.clone()),
                    SavedPredecessor::Owner(target) => {
                        enqueue(
                            target.clone(),
                            condition,
                            &mut reached,
                            &mut pending,
                            &mut predicates,
                        )?;
                        proof.entry.input_position_origin(ids, target)
                    }
                };
                if let Some(input) = origin {
                    record_origin(
                        event,
                        input,
                        ReturnOriginSource::Restitution {
                            holder: holder.clone(),
                            predecessor: predecessor.clone(),
                        },
                        condition,
                        &mut predicates,
                        &mut present,
                        &mut witnesses,
                    )?;
                }
            }
        }
        let reach = predicates.guard(*when)?;
        check_sources(code, contract, ids, &mut predicates.arena, reach, &present)?;
    }
    Ok(Some(ReturnContractProof {
        body: code.key.clone(),
        contract: contract.clone(),
        origins: witnesses,
        guards: predicates.arena.save_proof(),
        predicate_bindings: predicates.variables.into_iter().collect(),
        proof: proof.clone(),
    }))
}
/// Shared definition-level source-set check. Live-state checking and the
/// historical saved proof reader use the same policy and diagnostics.
pub(super) fn check_sources(
    code: &CallableEffects,
    contract: &crate::types::ReturnContract,
    ids: &OwnershipIdentities,
    arena: &mut GuardArena,
    reach: GuardId,
    present: &BTreeMap<InputRegion, GuardId>,
) -> Result<(), ValidationError> {
    let mut accepted = arena.falsehood();
    let mut alternatives = contract.alternatives.clone();
    // Explicit relationships permit, but never require, an input source on
    // every return path. Independent returns are always admitted.
    alternatives.push(vec![]);
    for alternative in alternatives {
        let mut matching = reach;
        for source in &alternative {
            let mut whole = arena.falsehood();
            for (origin, &under) in present {
                if same_source(origin, source, ids) {
                    whole = arena.or(whole, under).map_err(gap)?;
                }
            }
            matching = arena.and(matching, whole).map_err(gap)?;
        }
        for (origin, &under) in present {
            // Returning a parent also contains its descendants; returning
            // only a descendant does not establish its parent's identity.
            if !alternative
                .iter()
                .any(|source| contained_source(origin, source))
            {
                let absent = arena.not(under).map_err(gap)?;
                matching = arena.and(matching, absent).map_err(gap)?;
            }
        }
        accepted = arena.or(accepted, matching).map_err(gap)?;
    }
    if !arena.implies(reach, accepted).map_err(gap)? {
        return Err(ValidationError::ReturnRelationship {
            declaration: code.key.declaration,
            expected: contract.alternatives.clone(),
            possible_inputs: present
                .keys()
                .cloned()
                .map(|mut origin| {
                    // Diagnostic coordinates are resolved here while the saved
                    // selection metadata is available. Proof witnesses retain
                    // the original selection identities unchanged.
                    for component in &mut origin.path {
                        if let Component::Selected(selection) | Component::Element(selection) =
                            *component
                        {
                            *component = match ids.selection_region(selection) {
                                Some(SelectionRegion::Element(Some(index))) => {
                                    Component::Index(index)
                                }
                                Some(SelectionRegion::Bytes(Some(bounds))) => {
                                    Component::Interval(bounds, selection)
                                }
                                _ => *component,
                            };
                        }
                    }
                    origin
                })
                .collect(),
        });
    }
    Ok(())
}

fn enqueue(
    position: OwnershipPosition,
    condition: GuardId,
    reached: &mut BTreeMap<OwnershipPosition, GuardId>,
    pending: &mut Vec<OwnershipPosition>,
    predicates: &mut Predicates<'_>,
) -> Result<(), ValidationError> {
    let old = *reached
        .get(&position)
        .unwrap_or(&predicates.arena.falsehood());
    let new = predicates.arena.or(old, condition).map_err(gap)?;
    if old != new {
        reached.insert(position.clone(), new);
        pending.push(position);
    }
    Ok(())
}
#[allow(clippy::too_many_arguments)]
fn record_origin(
    event: usize,
    input: InputRegion,
    source: ReturnOriginSource,
    condition: GuardId,
    predicates: &mut Predicates<'_>,
    present: &mut BTreeMap<InputRegion, GuardId>,
    witnesses: &mut Vec<ReturnOriginWitness>,
) -> Result<(), ValidationError> {
    let old = *present.get(&input).unwrap_or(&predicates.arena.falsehood());
    present.insert(
        input.clone(),
        predicates.arena.or(old, condition).map_err(gap)?,
    );
    if let Some(old) = witnesses
        .iter_mut()
        .find(|old| old.event == event && old.input == input && old.source == source)
    {
        old.when = predicates.arena.or(old.when, condition).map_err(gap)?;
    } else {
        witnesses.push(ReturnOriginWitness {
            event,
            input,
            source,
            when: condition,
        });
    }
    Ok(())
}
fn contained_source(origin: &InputRegion, source: &crate::types::ReturnSource) -> bool {
    origin.parameter == source.parameter
        && origin
            .path
            .iter()
            .zip(&source.fields)
            .all(|(component, field)| *component == Component::Field(*field))
        && origin.path.len() >= source.fields.len()
        && (!source.partial || origin.path.len() > source.fields.len())
}
fn same_source(
    origin: &InputRegion,
    source: &crate::types::ReturnSource,
    ids: &OwnershipIdentities,
) -> bool {
    contained_source(origin, source)
        && (source.partial || only_byte_selections(&origin.path[source.fields.len()..], ids))
}

/// A narrowed byte interval keeps its source identity. Indexing and field
/// descent always name different source positions.
pub(super) fn only_byte_selections(path: &[Component], ids: &OwnershipIdentities) -> bool {
    path.iter().all(|component| match component {
        Component::Interval(..) => true,
        Component::Selected(selection) => matches!(
            ids.selection_region(*selection),
            Some(SelectionRegion::Bytes(_))
        ),
        _ => false,
    })
}
fn gap(error: impl std::fmt::Debug) -> ValidationError {
    ValidationError::ImplementationGap(format!("return contract proof: {error:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn verify_source(
        source: &str,
        name: &str,
    ) -> Result<Option<ReturnContractProof>, ValidationError> {
        let mut program = crate::Program::new(super::super::integration_tests::parsed(source));
        program.set_target(crate::program::Target {
            os: crate::program::OperatingSystem::Linux,
            arch: crate::program::Architecture::X86_64,
        });
        crate::resolver::Resolver::new()
            .resolve(&mut program)
            .unwrap();
        crate::type_analysis::TypeAnalyzer::new()
            .resolve(&mut program)
            .unwrap();
        let mut types = program.types().clone();
        let mut shapes = ShapeTable::default();
        let mut effects = EffectTable::default();
        for signature in program.signatures().functions() {
            let key = crate::body_typer::BodyKey {
                declaration: signature.declaration,
                arguments: vec![],
            };
            let code = super::super::lowering::Lowerer::compile(
                &program,
                &mut types,
                &mut shapes,
                key.clone(),
            )?;
            effects.entries.insert(key, std::sync::Arc::new(code));
        }
        effects.generate_finalizers(&shapes);
        let symbol = program
            .symbols()
            .lookup(program.root_scope(), name)
            .unwrap();
        let declaration = program.symbols().symbol(symbol).unwrap().declaration;
        let code = effects
            .iter()
            .find(|code| code.key.declaration == declaration)
            .unwrap();
        let mut ids = OwnershipIdentities::new();
        let proof = super::super::analysis::evaluate_equation(
            &program,
            &mut types,
            &mut shapes,
            &mut ids,
            &effects,
            code,
            std::sync::Arc::new(ContractModels::new()),
            false,
        )?;
        verify(&proof, code, &ids)
    }
    #[test]
    fn provisional_return_normal_producer_rejects_missing_or_false_relationships_transactionally() {
        for source in [
            "fn identity(value:i64)i64{return value;}",
            "fn wrong(a:i64,b:i64)i64 #(return:a){return b;}",
            "struct Data{new(){}}fn pair(a:Data,b:Data)(Data,Data) #(return:a|b){return (a,b);}",
        ] {
            let mut program = super::super::integration_tests::typed(source);
            let errors = OwnershipAnalyzer::new().resolve(&mut program).unwrap_err();
            assert!(
                errors
                    .iter()
                    .any(|error| matches!(error.error, ValidationError::ReturnRelationship { .. })),
                "{errors:?}"
            );
            assert!(program.has_type_resolution());
            assert!(program.ownership().is_none());
        }
        let mut program =
            super::super::integration_tests::typed("fn sum(a:i64,b:i64)i64{return a+b;}");
        OwnershipAnalyzer::new().resolve(&mut program).unwrap();
        assert!(program.has_ownership_validation());
        let ownership = program.ownership().unwrap();
        assert!(ownership.bodies().all(|body| {
            ownership
                .effects()
                .contract(&body.effects.key)
                .unwrap()
                .return_proof
                .as_ref()
                .is_some_and(|certificate| std::sync::Arc::ptr_eq(certificate.proof(), &body.proof))
        }));
    }
    #[test]
    fn provisional_return_contract_checks_identity_and_independent_default() {
        let source = "fn identity(value:i64)i64 #(return:value){return value;}";
        let proof = verify_source(source, "identity").unwrap().unwrap();
        assert!(!proof.origins.is_empty());
        assert!(
            proof
                .origins
                .iter()
                .all(|origin| origin.input.parameter == 0)
        );
        let source = "fn identity(value:i64)i64{return value;}";
        assert!(matches!(
            verify_source(source, "identity"),
            Err(ValidationError::ReturnRelationship { .. })
        ));
        let source = "fn independent(value:i64)i64{let copy=value;return copy;}";
        assert!(verify_source(source, "independent").is_ok());
    }
    #[test]
    fn provisional_return_contract_keeps_alternative_and_together_relationships_distinct() {
        let source =
            "fn choose(flag:bool,a:i64,b:i64)i64 #(return:a|b){if flag{return a;}return b;}";
        assert!(verify_source(source, "choose").is_ok());
        let source = "fn wrong(a:i64,b:i64)i64 #(return:a){return b;}";
        assert!(matches!(
            verify_source(source, "wrong"),
            Err(ValidationError::ReturnRelationship { .. })
        ));
        let together =
            "struct Data{new(){}}fn pair(a:Data,b:Data)(Data,Data) #(return:(a,b)){return (a,b);}";
        let source = together;
        assert!(verify_source(source, "pair").is_ok());
        let changed = together.replace("#(return:(a,b))", "#(return:a|b)");
        let source = changed.as_str();
        assert!(matches!(
            verify_source(source, "pair"),
            Err(ValidationError::ReturnRelationship { .. })
        ));
    }
    #[test]
    fn provisional_return_contract_contains_input_with_its_existing_restitution() {
        let source = "fn wrap(value:str)(str,i64) #(return:value){return (value,1);}";
        let proof = verify_source(source, "wrap").unwrap().unwrap();
        assert!(
            proof
                .origins
                .iter()
                .any(|origin| origin.input.parameter == 0)
        );
        let source =
            "struct Data{new(){}}fn retained(value:retain Data)Data #(return:value){return value;}";
        assert!(verify_source(source, "retained").is_ok());
    }
    #[test]
    fn provisional_return_reassignment_distinguishes_settled_and_outstanding_links() {
        // Ordinary definitive rebinding finalizes/restitutes its previous
        // possession, then owns a new independent value.
        let source = "struct Data{value:i64;new(){self.value=1;}}fn replace(value:Data)Data{value=Data::new();return value;}";
        assert!(verify_source(source, "replace").is_ok());
        // An acquired assignment target instead updates the original indexed
        // slot. The subsequent result owes that slot its new value, whose
        // storage identity is different from the entry's original payload.
        let source = "struct Data{value:i64;new(){self.value=1;}}struct Holder{item:Data;fn index(self,i:usize)Data{return self.item;}}fn replace(holder:Holder)Data{holder[0]=Data::new();return holder[0];}";
        let outcome = verify_source(source, "replace");
        assert!(
            matches!(outcome, Err(ValidationError::ReturnRelationship { .. })),
            "{:?}",
            outcome.map(|proof| proof.map(|proof| proof.origins))
        );
    }

    #[test]
    fn provisional_return_field_relationship_preserves_replaced_slot_debt() {
        let source = "struct Data{value:i64;new(){self.value=1;}}struct Holder{item:Data;fn index(self,i:usize)Data #(return:self.item){return self.item;}}fn replace(holder:Holder)Data #(return:holder.item){holder[0]=Data::new();return holder[0];}";
        let proof = verify_source(source, "replace").unwrap().unwrap();
        assert!(proof.origins.iter().any(|origin| matches!(
            origin.source,
            ReturnOriginSource::Restitution { .. }
        ) && !origin.input.path.is_empty()));
    }

    #[test]
    fn provisional_return_contract_keeps_parent_identity_separate_from_a_returned_field() {
        let source = "struct Data{value:i64;fn get(self)i64 #(return:self){return self.value;}}";
        let mut program = super::super::integration_tests::typed(source);
        let errors = OwnershipAnalyzer::new().resolve(&mut program).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|error| matches!(&error.error, ValidationError::ReturnRelationship { .. }))
        );
        assert!(
            errors
                .iter()
                .any(|error| error
                    .detail
                    .as_ref()
                    .is_some_and(|message| message.contains("#(return: self)")
                        && message.contains("self.value")))
        );
        assert!(program.ownership().is_none());
        let source = source.replace("#(return:self)", "#(return:self.value)");
        let mut program = super::super::integration_tests::typed(&source);
        OwnershipAnalyzer::new().resolve(&mut program).unwrap();
    }
    #[test]
    fn provisional_return_contract_allows_independent_paths_without_relaxing_together() {
        let source = "struct Data{new(){}}fn choose(flag:bool,value:Data)Data #(return:value){if flag{return value;}return Data::new();}";
        assert!(verify_source(source, "choose").is_ok());
        let source = "struct Data{new(){}}fn choose(flag:bool,a:Data,b:Data)(Data,Data) #(return:(a,b)){if flag{return (a,b);}return (Data::new(),Data::new());}";
        assert!(verify_source(source, "choose").is_ok());
    }
}

#[cfg(test)]
mod field_tests {
    use super::*;
    fn checked(source: &str) -> Result<(), Vec<OwnershipError>> {
        let mut program = super::super::integration_tests::typed(source);
        OwnershipAnalyzer::new().resolve(&mut program)
    }
    #[test]
    fn provisional_return_fields_keep_exact_nested_sources_alternatives_and_groups() {
        let source = "struct Data{value:i64;}struct Pair{left:Data;right:Data;}fn pick(flag:bool,a:Pair,b:Pair)i64 #(return:a.left.value|b.right.value){if flag{return a.left.value;}return b.right.value;}";
        checked(source).unwrap();
        for replacement in [
            "a.right.value|b.right.value",
            "a.left|b.right",
            "a|b",
            "(a.left.value,b.right.value)",
        ] {
            let wrong = source.replace("a.left.value|b.right.value", replacement);
            let errors = checked(&wrong).unwrap_err();
            assert!(
                errors
                    .iter()
                    .any(|e| matches!(e.error, ValidationError::ReturnRelationship { .. })),
                "{errors:?}"
            );
        }
        let source = "struct Data{value:i64;}struct Pair{left:Data;right:Data;}fn pair(a:Pair,b:Pair)(Data,Data) #(return:(a.left,b.right)){return (a.left,b.right);}";
        checked(source).unwrap();
        checked(&source.replace("(a.left,b.right))", "a.left|b.right)")).unwrap_err();
    }
    #[test]
    fn provisional_return_fields_do_not_admit_siblings_or_ancestors() {
        for source in [
            "struct Data{left:i64;right:i64;fn pick(self)i64 #(return:self.left){return self.right;}}",
            "struct Data{left:i64;fn pick(self)Self #(return:self.left){return self;}}",
        ] {
            checked(source).unwrap_err();
        }
    }
    #[test]
    fn provisional_return_field_contract_keeps_generic_field_identity() {
        // Concrete instantiation is exercised without introducing a constructor
        // for the fixture's uninitialized fields.
        checked("#(type:T) struct Box{value:T;}#(type:T) fn get(box:Box<T>)T #(return:box.value){return box.value;}fn apply(box:Box<i64>)i64 #(return:box.value){return get(box);}").unwrap();
    }
}

#[cfg(test)]
mod conditional_body_tests {
    use super::*;
    fn checked(source: &str) -> Result<(), Vec<OwnershipError>> {
        let mut program = super::super::integration_tests::typed(source);
        OwnershipAnalyzer::new().resolve(&mut program)
    }
    #[test]
    fn return_source_set_accepts_either_body_mapping_without_declaring_a_guard() {
        let source = "struct Item{new(){}}fn choose(flag:read bool,a:Item,b:Item)Item #(return:a|b){if flag{return a;}return b;}";
        checked(source).unwrap();
        let reversed = source.replace("if flag{return a;}return b;", "if flag{return b;}return a;");
        checked(&reversed).unwrap();
        let errors = checked(&source.replace("#(return:a|b)", "#(return:a)")).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| matches!(e.error, ValidationError::ReturnRelationship { .. })),
            "{errors:?}"
        );
    }
    #[test]
    fn conditional_returns_preserve_independent_paths_and_require_complete_joint_groups() {
        checked("struct Item{new(){}}fn choose(flag:read bool,a:Item)Item #(return:a){if flag{return a;}return Item::new();}").unwrap();
        checked("struct Item{new(){}}fn pair(flag:read bool,a:Item,b:Item)(Item,Item) #(return:(a,b)){if flag{return (a,b);}return (Item::new(),Item::new());}").unwrap();
        let errors = checked("struct Item{new(){}}fn pair(flag:read bool,a:Item,b:Item)(Item,Item) #(return:(a,b)){if flag{return (a,Item::new());}return (Item::new(),Item::new());}").unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| matches!(e.error, ValidationError::ReturnRelationship { .. }))
        );
    }
    #[test]
    fn return_source_sets_do_not_depend_on_flag_writes_or_scalar_copies() {
        checked("struct Item{new(){}}fn choose(flag:bool,a:Item,b:Item)Item #(return:a|b){let saved=flag;flag=false;if saved{return a;}return b;}").unwrap();
        checked("struct Item{new(){}}fn choose(flag:bool,a:Item,b:Item)Item #(return:a|b){flag=false;if flag{return a;}return b;}").unwrap();
    }
    #[test]
    fn conditional_field_returns_keep_exact_selected_sources() {
        checked("struct Data{flag:bool;left:i64;right:i64;fn choose(self)i64 #(return:self.left|self.right){if self.flag{return self.left;}return self.right;}}").unwrap();
    }
}
