use super::*;

impl Lowerer<'_> {
    pub(super) fn await_value(
        &mut self,
        value: &ast::AwaitExpression,
    ) -> Result<Value, ValidationError> {
        let node = id(value);
        let info = self
            .context
            .and_then(|c| c.values.awaiting(node))
            .or_else(|| self.program.value_types().awaiting(node))
            .ok_or_else(|| gap("missing saved await typing"))?
            .clone();
        let future_ty = self.substitute(info.future)?;
        let Some(Type::Future(future)) = self.types.get(future_ty).cloned() else {
            return Err(gap("await operand has no generated future state"));
        };
        let operand = self.expr(&value.operand)?;
        let operand = self.acquire(
            node,
            operand,
            ParameterContract {
                retain: true,
                read: false,
                send: false,
            },
        );
        // A pending child keeps the parent's scopes and stored input state live.
        self.emit(node, FlowInstruction::Suspend);
        let outputs: Vec<_> = future.parameters.iter().map(|_| self.slot()).collect();
        self.emit(
            node,
            FlowInstruction::OpenCapture {
                source: operand.place,
                outputs: outputs.clone(),
                origin: LabelOrigin::Temporary(node),
            },
        );
        let key =
            super::super::effects::callable_key(self.program, future.declaration, future.arguments);
        let output = self.slot();
        self.emit(
            node,
            FlowInstruction::Invoke {
                callee: key,
                arguments: outputs.iter().map(|&s| Place::whole(s)).collect(),
                descriptor: None,
                output,
                cleanup: outputs,
            },
        );
        Ok(Value {
            place: Place::whole(output),
            ty: self.substitute(info.result)?,
            owned: true,
        })
    }
}
