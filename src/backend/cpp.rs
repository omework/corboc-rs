use super::*;
use crate::ast::{BinaryOperatorKind as B, UnaryOperatorKind as U};
use std::fmt::Write;
fn kind(k: Scalar) -> String {
    match k {
        Scalar::Unit => "K{0,0}".into(),
        Scalar::Integer { signed, bits } => format!("K{{{bits},{}}}", if signed { 1 } else { 0 }),
        Scalar::F32 => "K{32,2}".into(),
        Scalar::F64 => "K{64,2}".into(),
        Scalar::Bool => "K{8,3}".into(),
        Scalar::Char => "K{32,0}".into(),
        Scalar::DirectCallable => "K{64,0}".into(),
    }
}
fn unary(op: U) -> &'static str {
    match op {
        U::Negate => "neg",
        U::BitwiseNot => "inv",
        U::LogicalNot => "not_",
    }
}
fn binary(op: B) -> &'static str {
    match op {
        B::Add => "add",
        B::Subtract => "sub",
        B::Multiply => "mul",
        B::Divide => "div",
        B::Remainder => "rem",
        B::ShiftLeft => "shl",
        B::ShiftRight => "shr",
        B::BitwiseAnd => "and_",
        B::BitwiseOr => "or_",
        B::BitwiseXor => "xor_",
        B::Equal => "eq",
        B::NotEqual => "ne",
        B::LessThan => "lt",
        B::LessOrEqual => "le",
        B::GreaterThan => "gt",
        B::GreaterOrEqual => "ge",
        B::LogicalAnd | B::LogicalOr => "logical",
    }
}
pub(super) fn emit(info: &BackendInfo) -> String {
    let mut out = String::from(
        "// Generated Corbo synchronous scalar module. Compiler ABI; native metadata is separate.\n",
    );
    let os = match info.target.os {
        crate::program::OperatingSystem::Macos => "defined(__APPLE__)",
        crate::program::OperatingSystem::Linux => "defined(__linux__)",
        _ => "0",
    };
    let arch = match info.target.arch {
        crate::program::Architecture::Aarch64 => "defined(__aarch64__)",
        crate::program::Architecture::X86_64 => "defined(__x86_64__)",
    };
    writeln!(out,"#if !({os}) || !({arch})\n#error Generated module target does not match the C++ toolchain\n#endif").unwrap();
    out.push_str(include_str!("support.hpp"));
    out.push_str("\nnamespace corbo_generated {\n");
    for (i, f) in info.functions.iter().enumerate() {
        signature(&mut out, i, f);
        out.push_str(";\n");
    }
    for (fi, f) in info.functions.iter().enumerate() {
        signature(&mut out, fi, f);
        writeln!(out," {{\n  (void)stack; (void)result;\n  Ref v[{}]{{}};\n  Ref allocation[{}]{{}};\n  (void)v; (void)allocation;",f.slots.max(1),f.allocations.len().max(1)).unwrap();
        for a in &f.access.acquisitions {
            writeln!(
                out,
                "  a{}.data=a{}.immediate ? nullptr : p{};",
                a.slot.0, a.slot.0, a.slot.0
            )
            .unwrap();
        }
        let mut registers = std::collections::BTreeSet::new();
        for b in &f.blocks {
            for i in &b.instructions {
                if let Instruction::Snapshot { register, .. } = i.instruction {
                    registers.insert(register);
                }
            }
        }
        for n in registers {
            writeln!(
                out,
                "  uint64_t r{}[2]{{}}; (void)r{};",
                n.index(),
                n.index()
            )
            .unwrap();
        }
        for p in &f.parameters {
            writeln!(out, "  v[{}]=a{};", p.0, p.0).unwrap();
        }
        // Result storage is supplied before entering the callee's body. It is
        // never released by the callee; aliases to input bypass it entirely.
        for a in &f.allocations {
            if let Storage::Result { offset } = a.storage {
                writeln!(
                    out,
                    "  allocation[{}]=view(stack,result,{}ULL,{}ULL,{}ULL);",
                    a.site.0, offset, a.layout.size, a.layout.align
                )
                .unwrap();
            }
        }
        for bi in 0..f.blocks.len() {
            writeln!(out, "  if (false) goto b{bi};").unwrap();
        }
        writeln!(out, "  goto b{};", f.entry.0).unwrap();
        for (bi, b) in f.blocks.iter().enumerate() {
            // Every block label is referenced even if upstream proved it dead;
            // this keeps strict warning builds independent of graph reachability.
            writeln!(out, "b{bi}:\n  ;").unwrap();
            for i in &b.instructions {
                writeln!(
                    out,
                    "  // node {} at {}:{}",
                    i.node.index(),
                    i.span.line,
                    i.span.column
                )
                .unwrap();
                match &i.instruction {
                    Instruction::Reserve(site) => {
                        let a = &f.allocations[site.0];
                        writeln!(
                            out,
                            "  reserve(stack,allocation[{}],{}ULL,{}ULL,{}ULL);",
                            site.0, a.layout.size, a.layout.align, a.forbidden_tail
                        )
                        .unwrap();
                    }
                    Instruction::Release(site) => {
                        writeln!(out, "  release(stack,allocation[{}]);", site.0).unwrap();
                    }
                    Instruction::Snapshot {
                        register,
                        index,
                        source,
                        kind: k,
                        logical,
                    } => {
                        writeln!(
                            out,
                            "  r{}[{}]=load(stack,v[{}],{});",
                            register.index(),
                            index,
                            source.0,
                            kind(*k)
                        )
                        .unwrap();
                        if *logical && *index == 0 {
                            writeln!(out, "  r{}[1]=r{}[0];", register.index(), register.index())
                                .unwrap();
                        }
                    }
                    Instruction::Constant { target, bits } => {
                        writeln!(out, "  v[{}]=constant({}ULL);", target.0, bits).unwrap();
                    }
                    Instruction::Alias { target, source } => {
                        writeln!(out, "  v[{}]=v[{}];", target.0, source.0).unwrap();
                    }
                    Instruction::Vacant(slot) => {
                        writeln!(out, "  v[{}]=Ref{{}};", slot.0).unwrap();
                    }
                    Instruction::Value {
                        target,
                        site,
                        kind: k,
                        value,
                        register,
                    } => {
                        let expression = match value {
                            Rvalue::Bits(bits) => format!("{bits}ULL"),
                            Rvalue::Unary { operator, input } => format!(
                                "unary(Op::{},{},r{}[0])",
                                unary(*operator),
                                kind(*input),
                                register.index()
                            ),
                            Rvalue::Binary {
                                operator: B::LogicalAnd | B::LogicalOr,
                                ..
                            } => format!("r{}[1]", register.index()),
                            Rvalue::Binary {
                                operator,
                                left,
                                right,
                            } => format!(
                                "binary(Op::{},{},{},r{}[0],r{}[1])",
                                binary(*operator),
                                kind(*left),
                                kind(*right),
                                register.index(),
                                register.index()
                            ),
                        };
                        writeln!(
                            out,
                            "  v[{}]=allocation[{}]; store(stack,v[{}],{},{});",
                            target.0,
                            site.0,
                            target.0,
                            kind(*k),
                            expression
                        )
                        .unwrap();
                    }
                    Instruction::Copy {
                        target,
                        source,
                        site,
                        kind: k,
                    } => {
                        writeln!(
                            out,
                            "  v[{}]=allocation[{}]; store(stack,v[{}],{},load(stack,v[{}],{}));",
                            target.0,
                            site.0,
                            target.0,
                            kind(*k),
                            source.0,
                            kind(*k)
                        )
                        .unwrap();
                    }
                    Instruction::Write {
                        target,
                        source,
                        site,
                        materialize,
                        kind: k,
                    } => {
                        let source = if let Some(site) = materialize {
                            writeln!(
                                out,
                                "  store(stack,allocation[{}],{},load(stack,v[{}],{}));",
                                site.0,
                                kind(*k),
                                source.0,
                                kind(*k)
                            )
                            .unwrap();
                            format!("allocation[{}]", site.0)
                        } else {
                            format!("v[{}]", source.0)
                        };
                        if let Some(site) = site {
                            writeln!(
                                out,
                                "  if (!v[{}].valid) v[{}]=allocation[{}];",
                                target.0, target.0, site.0
                            )
                            .unwrap();
                        }
                        writeln!(
                            out,
                            "  store(stack,v[{}],{},load(stack,{},{}));",
                            target.0,
                            kind(*k),
                            source,
                            kind(*k)
                        )
                        .unwrap();
                    }
                    Instruction::Call {
                        callee,
                        arguments,
                        output,
                        result_site,
                    } => {
                        write!(
                            out,
                            "  v[{}]=f{}(stack,{}",
                            output.0,
                            callee,
                            result_site
                                .map(|s| format!("allocation[{}]", s.0))
                                .unwrap_or("Ref{}".into())
                        )
                        .unwrap();
                        for a in arguments {
                            write!(out, ",v[{}]", a.0).unwrap();
                        }
                        let function = &info.functions[*callee];
                        for acquisition in &function.access.acquisitions {
                            let index = function
                                .parameters
                                .iter()
                                .position(|p| *p == acquisition.slot)
                                .unwrap();
                            write!(out, ",argument_payload(v[{}])", arguments[index].0).unwrap();
                        }
                        out.push_str(");\n");
                    }
                }
            }
            match b.terminator {
                Terminator::Jump(to) => {
                    writeln!(out, "  goto b{};", to.0).unwrap();
                }
                Terminator::Branch { source, yes, no } => {
                    writeln!(
                        out,
                        "  if(load(stack,v[{}],K{{8,3}})) goto b{}; else goto b{};",
                        source.0, yes.0, no.0
                    )
                    .unwrap();
                }
                Terminator::Return(slot) => {
                    writeln!(
                        out,
                        "  return {};",
                        slot.map(|s| format!("v[{}]", s.0))
                            .unwrap_or("constant(0)".into())
                    )
                    .unwrap();
                }
                Terminator::Unreachable => out.push_str("  fail(\"unreachable control flow\");\n"),
            }
        }
        // Avoid unused-label warnings for blocks eliminated by constant control flow.
        out.push_str("}\n");
    }
    let f = &info.functions[info.entry];
    writeln!(out,"}} // namespace corbo_generated\nextern \"C\" uint64_t corbo_entry(CorboStack* stack) noexcept {{\n  using namespace corbo_generated;\n  Ref result; reserve(stack,result,{}ULL,{}ULL,0);\n  Ref returned=f{}(stack,result);\n  uint64_t bits=load(stack,returned,{});\n  release(stack,result);\n  return bits;\n}}\n#ifndef CORBO_NO_MAIN\nint main() noexcept {{\n  CorboStack* stack=corbo_stack_open({}ULL);\n  uint64_t result=corbo_entry(stack);\n  if(corbo_stack_info(stack).live_slots) corbo_generated::fail(\"live storage at program exit\");\n  corbo_stack_reclaim(stack); corbo_stack_close(stack);\n  return static_cast<int>(result & 255ULL);\n}}\n#endif",f.return_layout.size,f.return_layout.align,info.entry,kind(f.return_kind),info.runtime.datastack_capacity).unwrap();
    out
}

// Parameter roots are ordinary acquisitions already proved valid and independent.
// Result capabilities can be absent or uninitialized and receive no such promise.
fn signature(out: &mut String, index: usize, f: &Function) {
    if !f.access.acquisitions.is_empty() {
        let indices = (0..f.access.acquisitions.len())
            .map(|i| (3 + f.parameters.len() + i).to_string())
            .collect::<Vec<_>>()
            .join(",");
        writeln!(out, "[[gnu::nonnull({indices})]]").unwrap();
    }
    write!(out, "static Ref f{index}(CorboStack* stack, Ref result").unwrap();
    for p in &f.parameters {
        write!(out, ", Ref a{}", p.0).unwrap();
    }
    for a in &f.access.acquisitions {
        write!(out, ", unsigned char* __restrict__ p{}", a.slot.0).unwrap();
    }
    out.push_str(") noexcept");
}
