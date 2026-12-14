use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperatingSystem {
    Windows,
    Macos,
    Linux,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Architecture {
    X86_64,
    Aarch64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub os: OperatingSystem,
    pub arch: Architecture,
}

impl Target {
    pub fn matches(self, condition: &ast::SystemCondition) -> bool {
        use ast::{SystemCondition as C, SystemProperty as P, SystemValue as V};
        match condition {
            C::And(condition) => condition
                .operands
                .iter()
                .all(|operand| self.matches(operand)),
            C::Or(condition) => condition
                .operands
                .iter()
                .any(|operand| self.matches(operand)),
            C::Comparison(condition) => {
                let actual = match condition.property {
                    P::Os => match self.os {
                        OperatingSystem::Windows => V::Windows,
                        OperatingSystem::Macos => V::Macos,
                        OperatingSystem::Linux => V::Linux,
                    },
                    P::Family => {
                        if self.os == OperatingSystem::Windows {
                            V::Windows
                        } else {
                            V::Unix
                        }
                    }
                    P::Arch => match self.arch {
                        Architecture::X86_64 => V::X86_64,
                        Architecture::Aarch64 => V::Aarch64,
                    },
                };
                let equal = actual == condition.value;
                match condition.operator {
                    ast::SystemEquality::Equal => equal,
                    ast::SystemEquality::NotEqual => !equal,
                }
            }
        }
    }
}

impl Program {
    pub fn target(&self) -> Option<Target> {
        self.target
    }
    pub fn set_target(&mut self, target: Target) {
        self.target = Some(target);
        self.invalidate_resolution();
    }
    pub fn is_resolved(&self) -> bool {
        self.resolution_complete
    }
    pub fn is_active(&self, node: NodeId) -> Option<bool> {
        if !self.resolution_complete || self.nodes.get(node.index()).is_none() {
            None
        } else {
            Some(!self.inactive_nodes.contains(&node))
        }
    }
}
