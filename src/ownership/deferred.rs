//! Stored operand descriptors and suspension checkpoints. Ownership remains in
//! the common trees; immutable constant fields carry no ownership address.
use super::*;
use crate::ast::NodeId;
use std::collections::BTreeMap;

impl FlowRunner<'_> {
    pub(super) fn capture_operands(
        &mut self,
        state: &mut FlowState,
        ty: TypeId,
        operands: &[Place],
        output: SlotId,
        origin: LabelOrigin,
    ) -> Result<Vec<Action>, ValidationError> {
        if state.bindings.contains_key(&output) || state.constants.contains_key(&output) {
            return Err(super::lowering::gap("capture output is already bound"));
        }
        let mut fields = BTreeMap::new();
        let mut constants = BTreeMap::new();
        for (index, operand) in operands.iter().enumerate() {
            match state.operand(operand)? {
                Operand::Owned(region) => {
                    fields.insert(Component::Index(index as u64), region);
                }
                Operand::Constant(value) => {
                    self.engine.check_constant(value)?;
                    constants.insert(index, value);
                }
            }
        }
        let label = self.engine.ids.fresh_label(origin);
        let result = self.engine.apply(
            &mut state.path,
            &Operation::Compose {
                destination: label,
                ty,
                components: fields,
            },
        )?;
        let address = result.value.as_ref().unwrap().address;
        if !constants.is_empty() {
            state.constant_fields.insert(address, constants);
        }
        state.bindings.insert(output, label);
        Ok(result.actions)
    }

    pub(super) fn open_capture(
        &mut self,
        state: &mut FlowState,
        source: &Place,
        outputs: &[SlotId],
        origin: LabelOrigin,
    ) -> Result<Vec<Action>, ValidationError> {
        let region = state.region(source)?;
        let (_, tree) = self.engine.resolve(&state.path, &region, false)?;
        let address = tree.address();
        let constants = state
            .constant_fields
            .get(&address)
            .cloned()
            .unwrap_or_default();
        if constants.keys().any(|&index| index >= outputs.len()) {
            return Err(super::lowering::gap(
                "capture output arity omits a stored constant",
            ));
        }
        let mut destinations = BTreeMap::new();
        let mut bindings = vec![];
        for (index, &slot) in outputs.iter().enumerate() {
            if state.bindings.contains_key(&slot) || state.constants.contains_key(&slot) {
                return Err(super::lowering::gap("capture destination is already bound"));
            }
            if !constants.contains_key(&index) {
                let label = self.engine.ids.fresh_label(origin);
                destinations.insert(Component::Index(index as u64), label);
                bindings.push((slot, label));
            }
        }
        let result = self.engine.apply(
            &mut state.path,
            &Operation::Unpack {
                source: region,
                destinations,
            },
        )?;
        state.bindings.extend(bindings);
        for (index, constant) in constants {
            state.bind_constant(outputs[index], constant);
        }
        state.constant_fields.remove(&address);
        Ok(result.actions)
    }

    pub(super) fn check_suspension(
        &mut self,
        state: &FlowState,
        node: NodeId,
    ) -> Result<SuspensionProof, ValidationError> {
        let base = self
            .suspension_base
            .ok_or_else(|| super::lowering::gap("suspension requires an async execution frame"))?;
        let observations = std::mem::take(&mut self.cleanup_observations);
        let destruction = self.explore(state, |runner, next| {
            let mut actions = vec![];
            while next.path.scopes().len() > base {
                actions.extend(runner.leave_scope(next, None)?);
            }
            Ok(actions)
        });
        self.cleanup_observations = observations;
        let destruction = destruction?;
        Ok(SuspensionProof {
            node,
            state: state.checkpoint(),
            destruction: destruction
                .into_iter()
                .map(|(state, actions)| (state.checkpoint(), actions))
                .collect(),
        })
    }
}
