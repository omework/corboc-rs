//! Boolean contents are value predicates over the shared guard domain. Copies
//! share the predicate, not storage/owners; a write creates a new value version.
use super::access::{guard_error, invalid};
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValueTest {
    Boolean,
    Definitive,
    Alternative(crate::symbol::SymbolId),
    Equal(crate::ast::NodeId),
    ControlAlternative(usize),
    /// An interface possibility, not a branch recovered from a callee body.
    DeclaredReturnAlternative {
        callee: crate::body_typer::BodyKey,
        alternative: usize,
    },
    /// Signature ambiguity between a whole returned position and a fresh root
    /// containing that resource. This is separate from Boolean source values.
    DeclaredReturnRoot {
        callee: crate::body_typer::BodyKey,
        source: usize,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValuePredicateSource {
    Storage(AddressId),
    /// A formal ownership-disposition field, not a source Boolean value or
    /// an execution-case selector. Actual invocation binds it to its real tail.
    InputDisposition(InputRegion),
    Constant(ConstantValue),
    Control(InstructionCursor),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValuePredicateOrigin {
    pub condition: GuardId,
    pub when: GuardId,
    pub test: ValueTest,
    pub source: ValuePredicateSource,
    pub activation: ActivationId,
    pub cursor: InstructionCursor,
}
impl EvolvingScopeState {
    pub(in crate::ownership) fn declared_root_predicate(
        &mut self,
        callee: crate::body_typer::BodyKey,
        source: usize,
    ) -> GuardId {
        self.new_predicate_from(
            ValuePredicateSource::Control(self.cursor().clone()),
            ValueTest::DeclaredReturnRoot { callee, source },
        )
    }
    pub fn value_predicates(&self) -> &[ValuePredicateOrigin] {
        &self.value_predicates
    }

    pub(super) fn declared_return_predicate(
        &mut self,
        callee: crate::body_typer::BodyKey,
        alternative: usize,
    ) -> GuardId {
        self.new_predicate_from(
            ValuePredicateSource::Control(self.cursor().clone()),
            ValueTest::DeclaredReturnAlternative {
                callee,
                alternative,
            },
        )
    }

    pub(super) fn input_disposition_predicate(&mut self, input: InputRegion) -> GuardId {
        self.new_predicate_from(
            ValuePredicateSource::InputDisposition(input),
            ValueTest::Definitive,
        )
    }

    fn new_value_predicate(&mut self, address: AddressId, test: ValueTest) -> GuardId {
        self.new_predicate_from(ValuePredicateSource::Storage(address), test)
    }
    fn new_predicate_from(&mut self, source: ValuePredicateSource, test: ValueTest) -> GuardId {
        let condition = self.guards.new_predicate();
        let index = self.value_predicates.len();
        self.value_predicates.push(ValuePredicateOrigin {
            condition,
            when: if matches!(source, ValuePredicateSource::Constant(_)) {
                self.guards.truth()
            } else {
                self.reachable()
            },
            test,
            source,
            activation: self.activation(),
            cursor: self.cursor().clone(),
        });
        self.note_edit(Edit::ValuePredicateBirth(index));
        condition
    }

    pub(super) fn entry_boolean_value(&self, address: AddressId) -> Option<GuardId> {
        self.boolean_value(address).as_known().copied().flatten()
    }

    fn boolean_value(&self, address: AddressId) -> ConditionalFact<Option<GuardId>> {
        self.boolean_values
            .get(&address)
            .cloned()
            .unwrap_or_else(|| ConditionalFact::known(None))
    }
    fn set_boolean_value(
        &mut self,
        address: AddressId,
        value: ConditionalFact<Option<GuardId>>,
    ) -> Result<(), EvolvingError> {
        let old = self.boolean_value(address);
        let value = ConditionalFact::select(&self.guards, self.reachable(), &value, &old)?;
        let previous = if value.as_known() == Some(&None) {
            self.boolean_values.remove(&address)
        } else {
            self.boolean_values.insert(address, value)
        };
        self.note_edit(Edit::BooleanValue(address, previous));
        Ok(())
    }
    fn fresh_boolean_value(&mut self, address: AddressId) -> Result<(), EvolvingError> {
        let condition = self.new_value_predicate(address, ValueTest::Boolean);
        self.set_boolean_value(address, ConditionalFact::known(Some(condition)))
    }

    fn cover_enum_value(
        &mut self,
        address: AddressId,
        under: GuardId,
    ) -> Result<(), EvolvingError> {
        let old = self
            .enum_covered
            .get(&address)
            .copied()
            .unwrap_or(self.guards.falsehood());
        let next = self.guards.or(old, under)?;
        let old = self.enum_covered.insert(address, next);
        self.note_edit(Edit::EnumCovered(address, old));
        Ok(())
    }
    fn update_enum_tag(
        &mut self,
        address: AddressId,
        tag: crate::symbol::SymbolId,
        under: GuardId,
        value: GuardId,
    ) -> Result<(), EvolvingError> {
        let old = self
            .enum_tags
            .get(&(address, tag))
            .copied()
            .unwrap_or(self.guards.falsehood());
        let next = self.guards.select(under, value, old)?;
        let old = self.enum_tags.insert((address, tag), next);
        self.note_edit(Edit::EnumTag((address, tag), old));
        Ok(())
    }
    pub(super) fn forget_enum_value(&mut self, address: AddressId) -> Result<(), EvolvingError> {
        let Some(old) = self.enum_covered.get(&address).copied() else {
            return Ok(());
        };
        let outside = self.guards.not(self.reachable())?;
        let next = self.guards.and(old, outside)?;
        let previous = self.enum_covered.insert(address, next);
        self.note_edit(Edit::EnumCovered(address, previous));
        // Tag predicates outside coverage are never queried. Reuse these field
        // keys when the new value is first selected; keep no prior value map.
        Ok(())
    }
}
impl Engine<'_> {
    pub fn constant_boolean_evolving(
        &self,
        state: &mut EvolvingScopeState,
        value: ConstantValue,
    ) -> Result<GuardId, ValidationError> {
        self.check_constant(value)?;
        if !matches!(
            self.types.get(value.ty),
            Some(crate::types::Type::Builtin(
                crate::ast::BuiltinTypeKind::Bool
            ))
        ) {
            return Err(ValidationError::ImplementationGap(
                "boolean predicate requires bool constant".into(),
            ));
        }
        if let Some(&known) = state.constant_booleans.get(&value) {
            return Ok(known);
        }
        let condition =
            state.new_predicate_from(ValuePredicateSource::Constant(value), ValueTest::Boolean);
        let previous = state.constant_booleans.insert(value, condition);
        state.note_edit(Edit::ConstantBoolean(value, previous));
        Ok(condition)
    }

    pub fn assume_boolean_evolving(
        &self,
        state: &mut EvolvingScopeState,
        source: &Place,
        expected: bool,
    ) -> Result<GuardId, ValidationError> {
        state.transaction(|state| {
            let when = state.reachable();
            let operands = self.operand_evolving(state, source)?;
            let mut selected = state.guards.falsehood();
            for (under, operand) in operands
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                state.set_reachable(under).map_err(invalid)?;
                let value = match operand.as_ref().unwrap() {
                    Operand::Owned(region) => self.boolean_evolving(state, region)?,
                    Operand::Constant(value) => self.constant_boolean_evolving(state, *value)?,
                };
                let wanted = if expected {
                    value
                } else {
                    state.guards.not(value).map_err(guard_error)?
                };
                let under = state.guards.and(under, wanted).map_err(guard_error)?;
                selected = state.guards.or(selected, under).map_err(guard_error)?;
            }
            state.set_reachable(selected).map_err(invalid)?;
            Ok(selected)
        })
    }

    pub(super) fn opaque_boolean_effect_evolving(
        &self,
        state: &mut EvolvingScopeState,
    ) -> Result<(), ValidationError> {
        state.transaction(|state| {
            let when = state.reachable();
            let addresses: Vec<_> = state.boolean_values.keys().copied().collect();
            for address in addresses {
                let present = state
                    .boolean_value(address)
                    .predicate(&mut state.guards, Option::is_some)
                    .map_err(guard_error)?;
                let under = state.guards.and(when, present).map_err(guard_error)?;
                if state.guards.is_false(under).map_err(guard_error)? {
                    continue;
                }
                state.set_reachable(under).map_err(invalid)?;
                state.fresh_boolean_value(address).map_err(invalid)?;
            }
            state.set_reachable(when).map_err(invalid)
        })
    }

    pub(super) fn birth_evolving_boolean(
        &self,
        state: &mut EvolvingScopeState,
        address: AddressId,
    ) -> Result<(), ValidationError> {
        if self.ids.address(address).is_some_and(|a| {
            matches!(
                self.types.get(a.ty),
                Some(crate::types::Type::Builtin(
                    crate::ast::BuiltinTypeKind::Bool
                ))
            )
        }) {
            state.fresh_boolean_value(address).map_err(invalid)?;
        }
        Ok(())
    }
    pub(super) fn copy_evolving_boolean(
        &self,
        state: &mut EvolvingScopeState,
        sources: &ConditionalFact<Option<AddressId>>,
        targets: &ConditionalFact<Option<AddressId>>,
    ) -> Result<(), ValidationError> {
        let contents = self.evolving_boolean_contents(state, sources)?;
        self.install_evolving_boolean_contents(state, targets, &contents)
    }
    pub(super) fn evolving_boolean_contents(
        &self,
        state: &mut EvolvingScopeState,
        sources: &ConditionalFact<Option<AddressId>>,
    ) -> Result<ConditionalFact<Option<GuardId>>, ValidationError> {
        let when = state.reachable();
        let mut contents = ConditionalFact::known(None);
        for (under, address) in sources
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            let address = address.ok_or_else(|| {
                ValidationError::ImplementationGap("missing boolean source storage".into())
            })?;
            contents = ConditionalFact::select(
                &state.guards,
                under,
                &state.boolean_value(address),
                &contents,
            )
            .map_err(guard_error)?;
        }
        Ok(contents)
    }
    pub(super) fn install_evolving_boolean_contents(
        &self,
        state: &mut EvolvingScopeState,
        targets: &ConditionalFact<Option<AddressId>>,
        contents: &ConditionalFact<Option<GuardId>>,
    ) -> Result<(), ValidationError> {
        let when = state.reachable();
        for (under, address) in targets
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            let address = address.ok_or_else(|| {
                ValidationError::ImplementationGap("missing boolean target storage".into())
            })?;
            state.set_reachable(under).map_err(invalid)?;
            state
                .set_boolean_value(address, contents.clone())
                .map_err(invalid)?;
        }
        state.set_reachable(when).map_err(invalid)
    }
    pub(super) fn invalidate_evolving_projected_values(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
    ) -> Result<(), ValidationError> {
        let when = state.reachable();
        // Distinct saved selections may denote the same runtime element. An
        // address-ID difference alone is not proof of disjoint contents.
        for depth in 0..position.path.len() {
            let mut parent = position.clone();
            parent.path.truncate(depth);
            let requested = position.path[depth];
            let storage =
                self.evolving_storage(state, &ConditionalFact::known(Some(parent.clone())), when)?;
            let ty = self.evolving_storage_type(state, &storage, when)?;
            if !matches!(self.types.get(ty), Some(crate::types::Type::Sequence(_))) {
                continue;
            }
            for other in state.child_fields(&parent) {
                if other == requested || self.check_region_pair_type(ty, requested, other).is_ok() {
                    continue;
                }
                let present = state.relevant_child_when(&parent, other).map_err(invalid)?;
                let under = state.guards.and(when, present).map_err(guard_error)?;
                if state.guards.is_false(under).map_err(guard_error)? {
                    continue;
                }
                state.set_reachable(under).map_err(invalid)?;
                let mut sibling = parent.clone();
                sibling.path.push(other);
                self.invalidate_evolving_values(state, &sibling)?;
            }
        }
        state.set_reachable(when).map_err(invalid)
    }
    /// A possibly mutating access invalidates contained current values using
    /// saved structural identities, without clearing unrelated resources.
    pub(super) fn invalidate_evolving_values(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
    ) -> Result<(), ValidationError> {
        let when = state.reachable();
        let storage =
            self.evolving_storage(state, &ConditionalFact::known(Some(position.clone())), when)?;
        for (under, address) in storage
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            state.set_reachable(under).map_err(invalid)?;
            self.birth_evolving_boolean(state, address.unwrap())?;
        }
        for component in state.child_fields(position) {
            let present = state
                .relevant_child_when(position, component)
                .map_err(invalid)?;
            let under = state.guards.and(when, present).map_err(guard_error)?;
            if state.guards.is_false(under).map_err(guard_error)? {
                continue;
            }
            state.set_reachable(under).map_err(invalid)?;
            let mut child = position.clone();
            child.path.push(component);
            self.invalidate_evolving_values(state, &child)?;
        }
        state.set_reachable(when).map_err(invalid)
    }
    pub(super) fn end_evolving_boolean(
        &self,
        state: &mut EvolvingScopeState,
        address: AddressId,
    ) -> Result<(), ValidationError> {
        state
            .set_boolean_value(address, ConditionalFact::known(None))
            .map_err(invalid)?;
        state.forget_enum_value(address).map_err(invalid)
    }
    /// Resolve sum-value choices from the saved value identity. Ordered tag
    /// tests partition this resource alone; no ownership environments are forked.
    /// The saved primitive graph also permits an abstract condition with no
    /// source-language storage (Truth::Unknown/Choice). This is its value
    /// identity, not a bit encoding of complete execution cases.
    pub fn control_predicate_evolving(
        &self,
        state: &mut EvolvingScopeState,
        arm: usize,
    ) -> GuardId {
        state.new_predicate_from(
            ValuePredicateSource::Control(state.cursor().clone()),
            ValueTest::ControlAlternative(arm),
        )
    }
    pub fn equal_predicate_evolving(
        &self,
        state: &mut EvolvingScopeState,
        source: &Place,
        operand: crate::ast::NodeId,
    ) -> Result<GuardId, ValidationError> {
        state.transaction(|state| {
            let entry = state.reachable();
            let operands = self.operand_evolving(state, source)?;
            let mut result = state.guards.falsehood();
            for (under, operand_value) in operands
                .guarded_values(&mut state.guards, entry)
                .map_err(guard_error)?
            {
                state.set_reachable(under).map_err(invalid)?;
                match operand_value.as_ref().unwrap() {
                    Operand::Constant(value) => {
                        self.check_constant(*value)?;
                        let condition = state.new_predicate_from(
                            ValuePredicateSource::Constant(*value),
                            ValueTest::Equal(operand),
                        );
                        let condition = state.guards.and(under, condition).map_err(guard_error)?;
                        result = state.guards.or(result, condition).map_err(guard_error)?;
                    }
                    Operand::Owned(region) => {
                        let positions = self.resolve_evolving(state, region, false)?;
                        let storage = self.evolving_storage(state, &positions, under)?;
                        for (under, address) in storage
                            .guarded_values(&mut state.guards, under)
                            .map_err(guard_error)?
                        {
                            state.set_reachable(under).map_err(invalid)?;
                            let condition = state
                                .new_value_predicate(address.unwrap(), ValueTest::Equal(operand));
                            let condition =
                                state.guards.and(under, condition).map_err(guard_error)?;
                            result = state.guards.or(result, condition).map_err(guard_error)?;
                        }
                    }
                }
            }
            state.set_reachable(entry).map_err(invalid)?;
            Ok(result)
        })
    }

    pub fn partition_evolving_alternatives(
        &self,
        state: &mut EvolvingScopeState,
        position: &OwnershipPosition,
    ) -> Result<std::collections::BTreeMap<crate::symbol::SymbolId, GuardId>, ValidationError> {
        state.transaction(|state| {
            let when = state.reachable();
            if state.guards.is_false(when).map_err(guard_error)? {
                return Ok(std::collections::BTreeMap::new());
            }
            let present = state.position_present_when(position).map_err(invalid)?;
            let available = state
                .position_available_when(position, self.ids)
                .map_err(invalid)?;
            let readable = state.guards.and(present, available).map_err(guard_error)?;
            if !state.guards.implies(when, readable).map_err(guard_error)? {
                return Err(ValidationError::InvalidLink(position.clone()));
            }
            let storage = self.evolving_storage(
                state,
                &ConditionalFact::known(Some(position.clone())),
                when,
            )?;
            let ty = self.evolving_storage_type(state, &storage, when)?;
            if !matches!(self.types.get(ty), Some(crate::types::Type::Enum { .. })) {
                return Err(ValidationError::ImplementationGap(
                    "alternative predicate requires enum storage".into(),
                ));
            }
            let tags: Vec<_> = self.declared_variant_tags(ty)?.into_iter().collect();
            let mut possible = std::collections::BTreeMap::new();
            for &tag in &tags {
                possible.insert(
                    tag,
                    state
                        .structural_flag(position, StructuralField::Alternative(tag))
                        .map_err(invalid)?,
                );
            }
            let mut selected = std::collections::BTreeMap::new();
            for (under, address) in storage
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                let address = address.unwrap();
                let covered = state
                    .enum_covered
                    .get(&address)
                    .copied()
                    .unwrap_or(state.guards.falsehood());
                let uncovered = state.guards.not(covered).map_err(guard_error)?;
                let missing = state.guards.and(under, uncovered).map_err(guard_error)?;
                let mut remaining = missing;
                for (index, &tag) in tags.iter().enumerate() {
                    let eligible = state
                        .guards
                        .and(remaining, possible[&tag])
                        .map_err(guard_error)?;
                    let mut others = state.guards.falsehood();
                    for other in &tags[index + 1..] {
                        others = state
                            .guards
                            .or(others, possible[other])
                            .map_err(guard_error)?;
                    }
                    let no_others = state.guards.not(others).map_err(guard_error)?;
                    let forced = state.guards.and(eligible, no_others).map_err(guard_error)?;
                    let ambiguous = state.guards.and(eligible, others).map_err(guard_error)?;
                    let chosen = if state.guards.is_false(ambiguous).map_err(guard_error)? {
                        forced
                    } else {
                        state.set_reachable(ambiguous).map_err(invalid)?;
                        let test = state.new_value_predicate(address, ValueTest::Alternative(tag));
                        let tested = state.guards.and(ambiguous, test).map_err(guard_error)?;
                        state.guards.or(forced, tested).map_err(guard_error)?
                    };
                    state
                        .update_enum_tag(address, tag, missing, chosen)
                        .map_err(invalid)?;
                    let not_chosen = state.guards.not(chosen).map_err(guard_error)?;
                    remaining = state
                        .guards
                        .and(remaining, not_chosen)
                        .map_err(guard_error)?;
                }
                if !state.guards.is_false(remaining).map_err(guard_error)? {
                    return Err(ValidationError::ImpossibleAlternative);
                }
                state.cover_enum_value(address, missing).map_err(invalid)?;
                let mut valid = state.guards.falsehood();
                for &tag in &tags {
                    let condition = state
                        .enum_tags
                        .get(&(address, tag))
                        .copied()
                        .unwrap_or(state.guards.falsehood());
                    let condition = state.guards.and(under, condition).map_err(guard_error)?;
                    let condition = state
                        .guards
                        .and(condition, possible[&tag])
                        .map_err(guard_error)?;
                    valid = state.guards.or(valid, condition).map_err(guard_error)?;
                    let previous = selected.entry(tag).or_insert(state.guards.falsehood());
                    *previous = state.guards.or(*previous, condition).map_err(guard_error)?;
                }
                if !state.guards.implies(under, valid).map_err(guard_error)? {
                    return Err(ValidationError::ImpossibleAlternative);
                }
            }
            state.set_reachable(when).map_err(invalid)?;
            // Fresh schemas contain every possible payload. Partition the
            // placeholder stacks together with their tags, before a transfer
            // can leave an inactive schema behind at an older owner.
            for component in state.child_fields(position) {
                let Component::Alternative(tag, _) = component else {
                    continue;
                };
                let old = state
                    .relevant_child_when(position, component)
                    .map_err(invalid)?;
                let inactive = state.guards.not(selected[&tag]).map_err(guard_error)?;
                let retire = state.guards.and(old, inactive).map_err(guard_error)?;
                let retire = state.guards.and(when, retire).map_err(guard_error)?;
                if state.guards.is_false(retire).map_err(guard_error)? {
                    continue;
                }
                let mut child = position.clone();
                child.path.push(component);
                self.retire_schema_position(state, None, &child, retire, &mut vec![])?;
            }
            state.set_reachable(when).map_err(invalid)?;
            for (&tag, &condition) in &selected {
                let flag = ConditionalFact::select(
                    &state.guards,
                    condition,
                    &ConditionalFact::known(StructuralValue::Flag(true)),
                    &ConditionalFact::known(StructuralValue::Flag(false)),
                )
                .map_err(guard_error)?;
                state
                    .update_structural(position.clone(), StructuralField::Alternative(tag), flag)
                    .map_err(invalid)?;
            }
            Ok(selected)
        })
    }

    pub fn boolean_evolving(
        &self,
        state: &mut EvolvingScopeState,
        source: &Region,
    ) -> Result<GuardId, ValidationError> {
        let when = state.reachable();
        if state.guards.is_false(when).map_err(guard_error)? {
            return Ok(when);
        }
        let positions = self.resolve_evolving(state, source, false)?;
        let storage = self.evolving_storage(state, &positions, when)?;
        let ty = self.evolving_storage_type(state, &storage, when)?;
        if !matches!(
            self.types.get(ty),
            Some(crate::types::Type::Builtin(
                crate::ast::BuiltinTypeKind::Bool
            ))
        ) {
            return Err(ValidationError::ImplementationGap(
                "boolean predicate requires bool storage".into(),
            ));
        }
        let mut result = state.guards.falsehood();
        for (under, address) in storage
            .guarded_values(&mut state.guards, when)
            .map_err(guard_error)?
        {
            let address = address.unwrap();
            // Every initialized bool is registered by its common birth/copy
            // operation. A missing fact is not silently treated as a literal.
            for (under, value) in state
                .boolean_value(address)
                .guarded_values(&mut state.guards, under)
                .map_err(guard_error)?
            {
                let value = value.ok_or_else(|| {
                    ValidationError::ImplementationGap(
                        "initialized boolean lacks its saved value identity".into(),
                    )
                })?;
                let selected = state.guards.and(under, value).map_err(guard_error)?;
                result = state.guards.or(result, selected).map_err(guard_error)?;
            }
        }
        Ok(result)
    }
    pub fn set_boolean_evolving(
        &self,
        state: &mut EvolvingScopeState,
        source: &Region,
        value: bool,
    ) -> Result<(), ValidationError> {
        let when = state.reachable();
        if state.guards.is_false(when).map_err(guard_error)? {
            return Ok(());
        }
        let positions = self.resolve_evolving(state, source, false)?;
        let storage = self.evolving_storage(state, &positions, when)?;
        let ty = self.evolving_storage_type(state, &storage, when)?;
        if !matches!(
            self.types.get(ty),
            Some(crate::types::Type::Builtin(
                crate::ast::BuiltinTypeKind::Bool
            ))
        ) {
            return Err(ValidationError::ImplementationGap(
                "boolean literal requires bool storage".into(),
            ));
        }
        let condition = if value {
            state.guards.truth()
        } else {
            state.guards.falsehood()
        };
        state.transaction(|state| {
            for (under, address) in storage
                .guarded_values(&mut state.guards, when)
                .map_err(guard_error)?
            {
                state.set_reachable(under).map_err(invalid)?;
                state
                    .set_boolean_value(address.unwrap(), ConditionalFact::known(Some(condition)))
                    .map_err(invalid)?;
            }
            state.set_reachable(when).map_err(invalid)
        })
    }
}
