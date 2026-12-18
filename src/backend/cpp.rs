use super::*;
use crate::ast::{BinaryOperatorKind as B, UnaryOperatorKind as U};
use std::fmt::Write;
fn kind(k: ValueKind) -> String {
    match k {
        ValueKind::Unit => "K{0,0}".into(),
        ValueKind::Integer { signed, bits } => {
            format!("K{{{bits},{}}}", if signed { 1 } else { 0 })
        }
        ValueKind::F32 => "K{32,2}".into(),
        ValueKind::F64 => "K{64,2}".into(),
        ValueKind::Bool => "K{8,3}".into(),
        ValueKind::Char => "K{32,0}".into(),
        ValueKind::DirectCallable => "K{64,0}".into(),
        ValueKind::Aggregate => "K{0,5}".into(),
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
        "// Generated Corbo synchronous value module. Compiler ABI; native metadata is separate.\n",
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
        writeln!(out," {{\n  (void)stack; (void)result;\n  Ref v[{}]{{}};\n  Ref resource[{}]{{}};\n  (void)v; (void)resource;",f.slots.max(1),f.resource_slots.max(1)).unwrap();
        if !f.ownership_inputs.is_empty() {
            out.push_str("  (void)ownership;\n");
        }
        for id in &f.prologue {
            let r = f.resources.iter().find(|r| r.id == *id).unwrap();
            writeln!(
                out,
                "  reserve(stack,resource[{id}],{}ULL,{}ULL,{}ULL);",
                r.layout.size, r.layout.align, r.tail
            )
            .unwrap();
        }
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
                    Instruction::ByteRange {
                        source,
                        interval,
                        endpoints,
                        output,
                        site,
                    } => {
                        let bounds = if let Some(r) = interval {
                            format!("{}ULL,{}ULL", r.start, r.end)
                        } else {
                            let v = endpoints.as_ref().unwrap();
                            format!(
                                "byte_index(stack,{},{}),byte_index(stack,{},{})",
                                place(&v[0].0),
                                kind(v[0].1),
                                place(&v[1].0),
                                kind(v[1].1)
                            )
                        };
                        writeln!(
                            out,
                            "  v[{}]=byte_range(stack,{}, {}, {});",
                            output.0,
                            allocation(f, *site),
                            place(source),
                            bounds
                        )
                        .unwrap();
                    }
                    Instruction::InitializeBytes { target, backing } => {
                        writeln!(
                            out,
                            "  initialize_bytes(stack,{},{});",
                            place(target),
                            location(backing)
                        )
                        .unwrap();
                    }
                    Instruction::Reserve(site) => {
                        let a = f.resources.iter().find(|r| r.id == *site).unwrap();
                        writeln!(
                            out,
                            "  reserve(stack,resource[{}],{}ULL,{}ULL,{}ULL);",
                            site, a.layout.size, a.layout.align, a.tail
                        )
                        .unwrap();
                    }
                    Instruction::Release(site) => {
                        writeln!(out, "  release(stack,resource[{}]);", site).unwrap();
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
                            "  r{}[{}]=load(stack,{},{});",
                            register.index(),
                            index,
                            place(source),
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
                        bind(&mut out, target, &place(source));
                    }
                    Instruction::BindStorage { target, site } => {
                        writeln!(out, "  v[{}]={};", target.0, allocation(f, *site)).unwrap();
                    }
                    Instruction::Initialize { target, fields } => {
                        for field in fields {
                            writeln!(
                                out,
                                "  clear_cell(stack,{},{}ULL);",
                                place(target),
                                field.link_offset
                            )
                            .unwrap();
                        }
                    }
                    Instruction::Compose {
                        target,
                        site,
                        fields,
                        discriminant,
                    } => {
                        writeln!(out, "  v[{}]={};", target.0, allocation(f, *site)).unwrap();
                        if let Some(tag) = discriminant {
                            writeln!(
                                out,
                                "  store(stack,view(stack,v[{}],{}ULL,4,4),K{{32,0}},{}ULL);",
                                target.0, tag.offset, tag.value
                            )
                            .unwrap();
                        }
                        for (field, source) in fields {
                            writeln!(
                                out,
                                "  bind_cell(stack,v[{}],{},{ });",
                                target.0,
                                cell_layout(field),
                                place(source)
                            )
                            .unwrap();
                        }
                    }
                    Instruction::Cleanup {
                        callee,
                        source,
                        attachments,
                        guards,
                        disposition: mode,
                        ownership,
                    } => {
                        let mut conditions = vec![disposition(mode)];
                        conditions.extend(guards.iter().map(|(p, t)| {
                            format!(
                                "load(stack,view(stack,{},{}ULL,4,4),K{{32,0}})=={}ULL",
                                place(p),
                                t.offset,
                                t.value
                            )
                        }));
                        writeln!(out, "  if({}) {{", conditions.join(" && ")).unwrap();
                        emit_ownership(&mut out, ownership);
                        if !attachments.is_empty() {
                            let count = info.functions[*callee].requirements.len();
                            writeln!(out, "  Ref supplied[{count}]{{}};").unwrap();
                            for (id, value) in attachments {
                                writeln!(out, "  supplied[{id}]={};", location(value)).unwrap();
                            }
                        }
                        writeln!(
                            out,
                            "  (void)f{callee}(stack,Ref{{}},{},{}.data{}{});",
                            place(source),
                            place(source),
                            if attachments.is_empty() {
                                ""
                            } else {
                                ",supplied"
                            },
                            if ownership.is_empty() {
                                ""
                            } else {
                                ",supplied_ownership"
                            }
                        )
                        .unwrap();
                        out.push_str("  }\n");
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
                            "  v[{}]={}; store(stack,v[{}],{},{});",
                            target.0,
                            allocation(f, *site),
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
                            "  v[{}]={}; store(stack,v[{}],{},load(stack,{},{}));",
                            target.0,
                            allocation(f, *site),
                            target.0,
                            kind(*k),
                            place(source),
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
                                "  store(stack,{},{},load(stack,{},{}));",
                                allocation(f, *site),
                                kind(*k),
                                place(source),
                                kind(*k)
                            )
                            .unwrap();
                            allocation(f, *site)
                        } else {
                            place(source)
                        };
                        if let Some(site) = site {
                            writeln!(
                                out,
                                "  store(stack,{},{},load(stack,{},{}));",
                                allocation(f, *site),
                                kind(*k),
                                source,
                                kind(*k)
                            )
                            .unwrap();
                            bind(&mut out, target, &allocation(f, *site));
                        } else {
                            writeln!(
                                out,
                                "  store(stack,{},{},load(stack,{},{}));",
                                place(target),
                                kind(*k),
                                source,
                                kind(*k)
                            )
                            .unwrap();
                        }
                    }
                    Instruction::Call {
                        callee,
                        arguments,
                        output,
                        result_site,
                        attachments,
                        ownership,
                    } => {
                        out.push_str("  {\n");
                        emit_ownership(&mut out, ownership);
                        if !attachments.is_empty() {
                            let count = info.functions[*callee].requirements.len();
                            writeln!(out, "  {{ Ref supplied[{count}]{{}};").unwrap();
                            for (id, value) in attachments {
                                writeln!(out, "  supplied[{id}]={};", location(value)).unwrap();
                            }
                        }
                        write!(
                            out,
                            "  v[{}]=f{}(stack,{}",
                            output.0,
                            callee,
                            result_site
                                .map(|s| allocation(f, s))
                                .unwrap_or("Ref{}".into())
                        )
                        .unwrap();
                        for a in arguments {
                            write!(out, ",{}", place(a)).unwrap();
                        }
                        let function = &info.functions[*callee];
                        for acquisition in &function.access.acquisitions {
                            let index = function
                                .parameters
                                .iter()
                                .position(|p| *p == acquisition.slot)
                                .unwrap();
                            let arg = &arguments[index];
                            let pointer = if arg.fields.is_empty() {
                                format!("argument_payload(v[{}])", arg.slot.0)
                            } else {
                                format!("{}.data", place(arg))
                            };
                            write!(out, ",{pointer}").unwrap();
                        }
                        if !attachments.is_empty() {
                            out.push_str(",supplied");
                        }
                        if !ownership.is_empty() {
                            out.push_str(",supplied_ownership");
                        }
                        out.push_str(");\n");
                        if !attachments.is_empty() {
                            out.push_str("  }\n");
                        }
                        out.push_str("  }\n");
                    }
                }
            }
            match &b.terminator {
                Terminator::Jump(to) => {
                    writeln!(out, "  goto b{};", to.0).unwrap();
                }
                Terminator::Branch { source, yes, no } => {
                    writeln!(
                        out,
                        "  if(load(stack,{},K{{8,3}})) goto b{}; else goto b{};",
                        place(&source),
                        yes.0,
                        no.0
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
                Terminator::Variant {
                    source,
                    discriminant,
                    yes,
                    no,
                } => {
                    writeln!(out, "  if(load(stack,view(stack,{},{}ULL,4,4),K{{32,0}})=={}ULL) goto b{}; else goto b{};",
                        place(source), discriminant.offset, discriminant.value, yes.0, no.0).unwrap();
                }
                Terminator::Equal {
                    source,
                    kind: k,
                    bits,
                    yes,
                    no,
                } => {
                    writeln!(out, "  if(binary(Op::eq,{},{},load(stack,{},{}),{}ULL)) goto b{}; else goto b{};",
                        kind(*k), kind(*k), place(source), kind(*k), bits, yes.0, no.0).unwrap();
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
    if !f.requirements.is_empty() {
        out.push_str(", const Ref* attached");
    }
    if !f.ownership_inputs.is_empty() {
        out.push_str(", const bool* ownership");
    }
    out.push_str(") noexcept");
}

fn allocation(f: &Function, site: SiteId) -> String {
    let a = &f.allocations[site.0];
    let view = |base: String, offset: u64| {
        format!(
            "view(stack,{base},{offset}ULL,{}ULL,{}ULL)",
            a.layout.size, a.layout.align
        )
    };
    match a.storage {
        Storage::Unit => "constant(0)".into(),
        Storage::Resource(id) => format!("resource[{id}]"),
        Storage::EvidenceOnly => panic!("foreign proof site cannot be executed"),
        Storage::Result { offset } => view("result".into(), offset),
        Storage::Inline { container, offset } => view(allocation(f, container), offset),
        Storage::Attached {
            requirement,
            offset,
        } => view(format!("attached[{requirement}]"), offset),
    }
}
fn cell_layout(field: &ComponentLayout) -> String {
    format!(
        "Cell{{{}ULL,{},{}ULL,{}ULL}}",
        field.link_offset,
        field
            .inline_offset
            .map(|v| format!("{v}ULL"))
            .unwrap_or("UINT64_MAX".into()),
        field.layout.size,
        field.layout.align
    )
}
fn place(p: &Place) -> String {
    let mut s = format!("v[{}]", p.slot.0);
    for field in &p.fields {
        s = format!("component(stack,{s},{})", cell_layout(field));
    }
    s
}
fn bind(out: &mut String, target: &Place, source: &str) {
    if target.fields.is_empty() {
        writeln!(out, "  v[{}]={source};", target.slot.0).unwrap();
    } else {
        let mut parent = target.clone();
        let field = parent.fields.pop().unwrap();
        writeln!(
            out,
            "  bind_cell(stack,{},{},{source});",
            place(&parent),
            cell_layout(&field)
        )
        .unwrap();
    }
}

fn location(p: &Location) -> String {
    let base = match &p.base {
        LocationBase::Resource(i) => format!("resource[{i}]"),
        LocationBase::Input(s) => format!("a{}", s.0),
        LocationBase::Result => "result".into(),
        LocationBase::Attached(i) => format!("attached[{i}]"),
        LocationBase::Component(parent, c) => {
            format!("component(stack,{},{})", location(parent), cell_layout(c))
        }
    };
    format!(
        "view(stack,{base},{}ULL,{}ULL,{}ULL)",
        p.offset, p.layout.size, p.layout.align
    )
}

fn disposition(value: &Disposition) -> String {
    match value {
        Disposition::Definitive(v) => v.to_string(),
        Disposition::Input(i) => format!("ownership[{i}]"),
    }
}
fn emit_ownership(out: &mut String, values: &[Disposition]) {
    if !values.is_empty() {
        writeln!(
            out,
            "  const bool supplied_ownership[]={{ {} }};",
            values.iter().map(disposition).collect::<Vec<_>>().join(",")
        )
        .unwrap();
    }
}
