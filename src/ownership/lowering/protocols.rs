use super::*;

impl Lowerer<'_> {
    pub(super) fn sequence_query(
        &mut self,
        call: &ast::CallExpression,
        kind: crate::types::SequenceQueryKind,
    ) -> Result<Value, ValidationError> {
        let node = id(call);
        let ast::Expression::FieldAccess(field) = &*call.callee else {
            return Err(gap("query requires saved receiver"));
        };
        let mut cleanup = vec![];
        let source = self.method_receiver(field)?;
        if source.owned {
            cleanup.push(source.place.slot);
        }
        let receiver = self.acquire(
            node,
            source,
            ParameterContract {
                retain: false,
                read: true,
                send: false,
            },
        );
        cleanup.push(receiver.place.slot);
        let ty = self.ty(node)?;
        let shape = self.shape(ty)?;
        let output = self.slot();
        self.emit(
            node,
            FlowInstruction::SequenceQuery {
                source: receiver.place,
                kind,
                output,
                origin: LabelOrigin::Temporary(node),
                shape,
            },
        );
        self.emit(
            node,
            FlowInstruction::Finish {
                slots: cleanup,
                survivors: vec![Place::whole(output)],
            },
        );
        Ok(Value {
            place: Place::whole(output),
            ty,
            owned: true,
        })
    }

    pub(super) fn sequence_push(
        &mut self,
        call: &ast::CallExpression,
    ) -> Result<Value, ValidationError> {
        let node = id(call);
        let ast::Expression::FieldAccess(field) = &*call.callee else {
            return Err(gap("push requires saved sequence receiver"));
        };
        let mut cleanup = vec![];
        let source = self.method_receiver(field)?;
        if source.owned {
            cleanup.push(source.place.slot);
        }
        let receiver = self.acquire(
            node,
            source,
            ParameterContract {
                retain: false,
                read: false,
                send: false,
            },
        );
        cleanup.push(receiver.place.slot);
        let item = self.expr(&call.arguments[0].value)?;
        if item.owned {
            cleanup.push(item.place.slot);
        }
        let item = self.acquire(
            node,
            item,
            ParameterContract {
                retain: true,
                read: false,
                send: false,
            },
        );
        cleanup.push(item.place.slot);
        self.emit(
            node,
            FlowInstruction::AppendSequence {
                sequence: receiver.place,
                item: item.place,
                selection: node,
            },
        );
        let ty = self.ty(node)?;
        let result = self.fresh(node, ty)?;
        self.emit(
            node,
            FlowInstruction::Finish {
                slots: cleanup,
                survivors: vec![result.place.clone()],
            },
        );
        Ok(result)
    }

    fn compute(
        &mut self,
        node: NodeId,
        operator: ast::BinaryOperatorKind,
        operands: [ScalarOperand; 2],
        input: TypeId,
        result: TypeId,
    ) -> Result<Value, ValidationError> {
        let output = self.slot();
        let shape = self.shape(result)?;
        self.emit(
            node,
            FlowInstruction::Compute {
                output,
                origin: LabelOrigin::Temporary(node),
                computation: ScalarComputation {
                    operator,
                    operands,
                    operand_types: [input, input],
                    shape,
                },
            },
        );
        Ok(Value {
            place: Place::whole(output),
            ty: result,
            owned: true,
        })
    }

    pub(super) fn byte_range(&mut self, c: &ast::CallExpression) -> Result<Value, ValidationError> {
        let n = id(c);
        let ast::Expression::FieldAccess(field) = &*c.callee else {
            return Err(gap("byte range requires saved receiver"));
        };
        let mut receiver = self.method_receiver(field)?;
        let values: Option<Vec<u64>> = c
            .arguments
            .iter()
            .map(|arg| {
                if !matches!(
                    arg.value,
                    ast::Expression::Literal(ast::Literal::Integer(_))
                ) {
                    return None;
                }
                let value = self
                    .context
                    .and_then(|ctx| ctx.numeric.get(id(&arg.value)))
                    .or_else(|| self.program.numeric_values().get(id(&arg.value)))?;
                if value.negative {
                    return None;
                }
                match value.literal {
                    crate::numeric_validator::NumericLiteralValue::Integer(v) => Some(v),
                    _ => None,
                }
            })
            .collect();
        let interval = values.and_then(|v| ByteRange::new(v[0], v[1]).ok());
        let ty = self.ty(n)?;
        let output = self.slot();
        let mut cleanup = vec![];
        if receiver.owned {
            cleanup.push(receiver.place.slot);
        }
        if let Some(interval) = interval {
            self.emit(
                n,
                FlowInstruction::ByteRange {
                    source: receiver.place.clone(),
                    interval: Some(interval),
                    endpoints: None,
                    output,
                    origin: LabelOrigin::Temporary(n),
                    ty,
                },
            );
        } else {
            receiver = self.acquire(
                n,
                receiver,
                ParameterContract {
                    retain: false,
                    read: false,
                    send: false,
                },
            );
            cleanup.push(receiver.place.slot);
        }
        let mut endpoints = vec![];
        for argument in &c.arguments {
            let value = self.expr(&argument.value)?;
            if value.owned {
                cleanup.push(value.place.slot);
            }
            let value = self.acquire(
                n,
                value,
                ParameterContract {
                    retain: false,
                    read: true,
                    send: false,
                },
            );
            cleanup.push(value.place.slot);
            endpoints.push(value.place);
        }
        if interval.is_none() {
            self.emit(
                n,
                FlowInstruction::ByteRange {
                    source: receiver.place,
                    interval: None,
                    endpoints: Some([endpoints[0].clone(), endpoints[1].clone()]),
                    output,
                    origin: LabelOrigin::Temporary(n),
                    ty,
                },
            );
        }
        self.emit(
            n,
            FlowInstruction::Finish {
                slots: cleanup,
                survivors: vec![Place::whole(output)],
            },
        );
        Ok(Value {
            place: Place::whole(output),
            ty,
            owned: true,
        })
    }
    pub(super) fn method(
        &mut self,
        n: NodeId,
        symbol: SymbolId,
        receiver: Value,
        args: Vec<Value>,
    ) -> Result<Value, ValidationError> {
        let signature = self
            .program
            .signature(symbol)
            .ok_or_else(|| gap("missing saved protocol signature"))?;
        let mut environment = self.substitution.clone();
        let base = match self.types.get(receiver.ty) {
            Some(Type::Partial { base, .. }) => *base,
            _ => receiver.ty,
        };
        if let Some(Type::Struct { symbol, arguments } | Type::Enum { symbol, arguments }) =
            self.types.get(base)
        {
            for (&formal, &actual) in self
                .program
                .symbols()
                .symbol(*symbol)
                .unwrap()
                .generic_parameters
                .iter()
                .zip(arguments)
            {
                environment.insert(formal, actual);
            }
        }
        let mut cleanup = vec![];
        let mut arguments = vec![];
        for (value, parameter) in std::iter::once(receiver)
            .chain(args)
            .zip(signature.receiver.iter().chain(&signature.parameters))
        {
            if value.owned {
                cleanup.push(value.place.slot);
            }
            let expected = environment
                .apply(self.types, parameter.ty.type_id().unwrap())
                .map_err(|e| gap(e.to_string()))?;
            let value = if expected != value.ty
                && matches!(self.types.get(expected), Some(Type::Partial { .. }))
            {
                let shape = self.shape(expected)?;
                self.bind(
                    n,
                    LabelOrigin::Temporary(n),
                    ValueInit::View {
                        source: value.place,
                        shape,
                        read: parameter.contract.read,
                    },
                    expected,
                )
            } else {
                self.acquire(n, value, parameter.contract)
            };
            cleanup.push(value.place.slot);
            arguments.push(value.place);
        }
        let ty = environment
            .apply(
                self.types,
                self.program.function_return_type(symbol).unwrap(),
            )
            .map_err(|e| gap(e.to_string()))?;
        let key = super::super::effects::callable_key(
            self.program,
            signature.declaration,
            environment.iter(),
        );
        let output = self.slot();
        self.emit(
            n,
            FlowInstruction::Invoke {
                callee: key,
                arguments,
                descriptor: None,
                output,
                cleanup,
            },
        );
        Ok(Value {
            place: Place::whole(output),
            ty,
            owned: true,
        })
    }
    pub(super) fn index(&mut self, i: &ast::IndexExpression) -> Result<Value, ValidationError> {
        let n = id(i);
        let info = self
            .context
            .and_then(|c| c.values.index(n))
            .or_else(|| self.program.value_types().index(n))
            .cloned()
            .ok_or_else(|| gap("missing saved indexing typing"))?;
        let receiver = self.expr(&i.receiver)?;
        if info.method.is_none() && matches!(self.types.get(info.receiver), Some(Type::Sequence(_)))
        {
            return self.sequence_index(n, receiver, &i.index, info.result);
        }
        // Acquire the receiver before evaluating the index, like any call's
        // first argument. Indexing uses the already resolved method contract.
        let symbol = info
            .method
            .ok_or_else(|| gap("index operation has no saved implementation"))?;
        let contract = self
            .program
            .signature(symbol)
            .and_then(|s| s.receiver.as_ref())
            .ok_or_else(|| gap("index has no receiver contract"))?
            .contract;
        let receiver = self.acquire(n, receiver, contract);
        let index = self.expr(&i.index)?;
        // method acquires an additional temporary receiver and then collapses
        // both intermediates through the common invocation boundary.
        self.method(n, symbol, receiver, vec![index])
    }

    pub(super) fn sequence_index(
        &mut self,
        node: NodeId,
        receiver: Value,
        index: &ast::Expression,
        ty: TypeId,
    ) -> Result<Value, ValidationError> {
        self.emit(
            node,
            FlowInstruction::CaptureRegion {
                source: receiver.place.clone(),
                selection: node,
            },
        );
        let known_index = if matches!(index, ast::Expression::Literal(ast::Literal::Integer(_))) {
            self.context
                .and_then(|c| c.numeric.get(id(index)))
                .or_else(|| self.program.numeric_values().get(id(index)))
                .and_then(|value| match value.literal {
                    crate::numeric_validator::NumericLiteralValue::Integer(v)
                        if !value.negative =>
                    {
                        Some(v)
                    }
                    _ => None,
                })
        } else {
            None
        };
        let value = self.expr(index)?;
        let shape = self.shape(ty)?;
        self.emit(
            node,
            FlowInstruction::SequenceIndex {
                source: receiver.place.clone(),
                index: value.place.clone(),
                known_index,
                selection: node,
                shape,
            },
        );
        if value.owned {
            self.emit(node, FlowInstruction::Finalize(value.place));
        }
        let mut place = receiver.place;
        place.path.push(Projection::Saved(node));
        Ok(Value {
            place,
            ty,
            owned: false,
        })
    }
    pub(super) fn while_let(
        &mut self,
        w: &ast::WhileInstruction,
        c: &ast::LetCondition,
    ) -> Result<(), ValidationError> {
        let n = id(c);
        let info = self
            .context
            .and_then(|c| c.values.question(n))
            .or_else(|| self.program.value_types().question(n))
            .cloned()
            .ok_or_else(|| gap("missing saved while-let typing"))?;
        let header = self.block(n);
        let yes = self.block(n);
        let no = self.block(n);
        let end = self.block(n);
        self.end(Terminator::Jump(Edge::direct(header)));
        self.current = Some(header);
        let value = self.expr(&c.call)?;
        self.end(Terminator::TestAlternative {
            source: value.place.clone(),
            alternative: info.success,
            yes: Edge::direct(yes),
            no: Edge::direct(no),
        });
        self.current = Some(no);
        self.emit(n, FlowInstruction::Finalize(value.place.clone()));
        self.end(Terminator::Jump(Edge::direct(end)));
        let prior = self.env.clone();
        self.current = Some(yes);
        let scope = self.opened(n)?;
        self.emit(n, FlowInstruction::EnterScope(scope));
        self.depth += 1;
        let ty = self.substitute(info.value)?;
        let payload = self.take_payload(n, &value, info.success, ty)?;
        self.bind_name(&c.binding, payload)?;
        // Closing the binding scope and the enum value is shared by ordinary
        // iteration, continue and break; their edges differ only by successor.
        let again = self.block(n);
        let stopped = self.block(n);
        self.loops.push(LoopTarget {
            next: again,
            end: stopped,
            depth: self.depth,
        });
        self.body(&w.body, false)?;
        self.end(Terminator::Jump(Edge::direct(again)));
        self.loops.pop();
        for (block, target) in [(again, header), (stopped, end)] {
            self.current = Some(block);
            self.emit(n, FlowInstruction::LeaveScope { carry: None });
            self.emit(
                n,
                FlowInstruction::Finish {
                    slots: vec![value.place.slot],
                    survivors: vec![],
                },
            );
            self.end(Terminator::Jump(Edge::direct(target)));
        }
        self.depth -= 1;
        self.env = prior;
        self.current = Some(end);
        Ok(())
    }
    pub(super) fn for_instruction(
        &mut self,
        f: &ast::ForInstruction,
    ) -> Result<(), ValidationError> {
        let n = id(f);
        let info = self
            .context
            .and_then(|c| c.values.iteration(n))
            .or_else(|| self.program.value_types().iteration(n))
            .cloned()
            .ok_or_else(|| gap("missing saved iteration typing"))?;
        let mut iterator = None;
        let mut range = None;
        if let ast::ForIterator::Expression(e) = &f.iterator {
            let source = self.expr(e)?;
            let symbol = info
                .iter
                .ok_or_else(|| gap("missing resolved iter implementation"))?;
            iterator = Some(self.method(n, symbol, source, vec![])?);
        } else if let ast::ForIterator::Range(r) = &f.iterator {
            let start = self.expr(&r.start)?;
            let cursor = self.initialized(id(r), start);
            let last = self.expr(&r.end)?;
            let limit = self.initialized(n, last);
            range = Some((cursor, limit, r.inclusive));
        }
        let header = self.block(n);
        let yes = self.block(n);
        let no = self.block(n);
        let end = self.block(n);
        self.end(Terminator::Jump(Edge::direct(header)));
        self.current = Some(header);
        let mut predicate = None;
        let next = if let Some(iterator) = &iterator {
            let symbol = info
                .next
                .ok_or_else(|| gap("missing resolved next implementation"))?;
            let value = self.method(
                n,
                symbol,
                Value {
                    owned: false,
                    ..iterator.clone()
                },
                vec![],
            )?;
            let (success, _) = self.question_tags(value.ty)?;
            self.end(Terminator::TestAlternative {
                source: value.place.clone(),
                alternative: success,
                yes: Edge::direct(yes),
                no: Edge::direct(no),
            });
            Some((value, success))
        } else {
            let (cursor, limit, inclusive) =
                range.as_ref().ok_or_else(|| gap("missing range state"))?;
            let boolean = self
                .types
                .intern(Type::Builtin(ast::BuiltinTypeKind::Bool))
                .map_err(|e| gap(e.to_string()))?;
            let test = self.compute(
                n,
                if *inclusive {
                    ast::BinaryOperatorKind::LessOrEqual
                } else {
                    ast::BinaryOperatorKind::LessThan
                },
                [
                    ScalarOperand::Place(cursor.place.clone()),
                    ScalarOperand::Place(limit.place.clone()),
                ],
                cursor.ty,
                boolean,
            )?;
            self.end(Terminator::TestBoolean {
                source: test.place.clone(),
                yes: Edge::direct(yes),
                no: Edge::direct(no),
            });
            predicate = Some(test);
            None
        };
        self.current = Some(no);
        if let Some(test) = &predicate {
            self.emit(n, FlowInstruction::Finalize(test.place.clone()));
        }
        if let Some((value, _)) = &next {
            self.emit(n, FlowInstruction::Finalize(value.place.clone()));
        }
        self.end(Terminator::Jump(Edge::direct(end)));
        let prior = self.env.clone();
        self.current = Some(yes);
        if let Some(test) = &predicate {
            self.emit(n, FlowInstruction::Finalize(test.place.clone()));
        }
        let scope = self.opened(n)?;
        self.emit(n, FlowInstruction::EnterScope(scope));
        self.depth += 1;
        let ty = self.substitute(info.element)?;
        let element = if let Some((value, tag)) = &next {
            self.take_payload(n, value, *tag, ty)?
        } else {
            let cursor = &range.as_ref().ok_or_else(|| gap("missing range cursor"))?.0;
            self.bind(
                id(&f.binding),
                LabelOrigin::Temporary(id(&f.binding)),
                ValueInit::Copy(cursor.place.clone()),
                ty,
            )
        };
        self.bind_name(&f.binding, element)?;
        let again = self.block(n);
        let stopped = self.block(n);
        self.loops.push(LoopTarget {
            next: again,
            end: stopped,
            depth: self.depth,
        });
        self.body(&f.body, false)?;
        self.end(Terminator::Jump(Edge::direct(again)));
        self.loops.pop();
        for (block, target) in [(again, header), (stopped, end)] {
            self.current = Some(block);
            self.emit(n, FlowInstruction::LeaveScope { carry: None });
            if let Some((value, _)) = &next {
                self.emit(
                    n,
                    FlowInstruction::Finish {
                        slots: vec![value.place.slot],
                        survivors: vec![],
                    },
                );
            }
            if block == again {
                if let Some((cursor, limit, inclusive)) = &range {
                    if *inclusive {
                        let boolean = self
                            .types
                            .intern(Type::Builtin(ast::BuiltinTypeKind::Bool))
                            .map_err(|e| gap(e.to_string()))?;
                        let test = self.compute(
                            n,
                            ast::BinaryOperatorKind::Equal,
                            [
                                ScalarOperand::Place(cursor.place.clone()),
                                ScalarOperand::Place(limit.place.clone()),
                            ],
                            cursor.ty,
                            boolean,
                        )?;
                        let completed = self.block(n);
                        let increment = self.block(n);
                        self.end(Terminator::TestBoolean {
                            source: test.place.clone(),
                            yes: Edge::direct(completed),
                            no: Edge::direct(increment),
                        });
                        self.current = Some(completed);
                        self.emit(n, FlowInstruction::Finalize(test.place.clone()));
                        self.end(Terminator::Jump(Edge::direct(end)));
                        self.current = Some(increment);
                        self.emit(n, FlowInstruction::Finalize(test.place));
                    }
                    let next = self.compute(
                        n,
                        ast::BinaryOperatorKind::Add,
                        [
                            ScalarOperand::Place(cursor.place.clone()),
                            ScalarOperand::Bits(1),
                        ],
                        cursor.ty,
                        cursor.ty,
                    )?;
                    self.emit(
                        n,
                        FlowInstruction::Write {
                            target: cursor.place.clone(),
                            source: next.place.clone(),
                        },
                    );
                    self.emit(n, FlowInstruction::Finalize(next.place));
                }
            }
            self.end(Terminator::Jump(Edge::direct(target)));
        }
        self.depth -= 1;
        self.env = prior;
        self.current = Some(end);
        if let Some((cursor, limit, _)) = range {
            self.emit(n, FlowInstruction::Finalize(cursor.place));
            self.emit(n, FlowInstruction::Finalize(limit.place));
        }
        if let Some(iterator) = iterator {
            self.emit(n, FlowInstruction::Finalize(iterator.place));
        }
        Ok(())
    }
    fn question_tags(&self, ty: TypeId) -> Result<(SymbolId, SymbolId), ValidationError> {
        let Some(Type::Enum { symbol, .. }) = self.types.get(ty) else {
            return Err(gap("protocol result is not a resolved question enum"));
        };
        let e = self
            .program
            .declaration(*symbol)
            .and_then(|n| n.as_any().downcast_ref::<ast::EnumDefinition>())
            .ok_or_else(|| gap("enum declaration missing"))?;
        let mut success = None;
        let mut failure = None;
        for variant in &e.variants {
            let s = self.declared(id(variant))?;
            if variant.question.is_some() {
                failure = Some(s);
            } else {
                success = Some(s);
            }
        }
        Ok((
            success.ok_or_else(|| gap("success alternative missing"))?,
            failure.ok_or_else(|| gap("failure alternative missing"))?,
        ))
    }
}
