//! Finite primitive witness graphs for parametric callable equations. A model
//! shares the previous equation environment; it contains no caller state,
//! instruction checkpoint, complete case list or expansion-depth assumption.
use super::*;
use crate::body_typer::BodyKey;
use std::{collections::HashMap, sync::Arc};

pub type ContractModels = HashMap<BodyKey, Arc<GuardedContractModel>>;

#[derive(Clone, Debug)]
pub struct GuardedContractModel {
    /// Responsible-stage equation generation, never a maximum call depth.
    pub generation: usize,
    pub proof: Arc<GuardedBodyProof>,
    pub program: Arc<CallableEffects>,
    /// Recursive edges refer strictly to an earlier immutable graph version.
    /// The fixed-point solver must discharge their complete interface relation
    /// before Program publication can mark the corresponding contract proved.
    pub hypotheses: Arc<ContractModels>,
}

/// Bidirectional field simulation. Equation variables are bound jointly across
/// all factors; independent fields never create a product of ownership states.
#[derive(Clone, Debug)]
pub struct ContractSimulation {
    pub factors: Vec<GuardId>,
    pub variables: Vec<PredicateId>,
    pub target: GuardId,
    pub projected: GuardId,
}
/// Saved induction certificate for the complete parametric callable interface.
#[derive(Clone, Debug)]
pub struct ContractFixedPoint {
    pub generation: usize,
    pub guards: GuardProof,
    pub simulations: Vec<ContractSimulation>,
    pub fields: Vec<String>,
    pub requirements: Vec<(String, GuardId)>,
}
impl ContractFixedPoint {
    pub fn is_closed(&self) -> bool {
        self.generation > 1
            && self.simulations.len() == 2
            && self.simulations.iter().all(|side| {
                self.guards
                    .all_imply_any(&[side.target], &[side.projected])
                    .unwrap_or(false)
            })
    }
}
