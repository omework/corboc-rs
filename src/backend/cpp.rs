use super::*;
use crate::ast::{BinaryOperatorKind as B, UnaryOperatorKind as U};
use std::{collections::HashMap, fmt::Write};
mod native;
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
        ValueKind::DirectCallable | ValueKind::NativeAddress => "K{64,0}".into(),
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
/// Tables are built once from finalized IR. Numbering and emission order
/// always come from the original vectors, including deferred continuations.
#[derive(Default)]
struct EmissionIndex {
    resources: HashMap<usize, usize>,
    parameters: HashMap<SlotId, usize>,
    resumes: HashMap<(usize, usize), (usize, bool)>,
    flags: HashMap<(NodeId, usize), usize>,
    kinds: HashMap<(NodeId, usize), ValueKind>,
}
impl EmissionIndex {
    fn new(f: &Function) -> Self {
        let mut map = Self::default();
        for (i, resource) in f.resources.iter().enumerate() {
            map.resources.entry(resource.id).or_insert(i);
        }
        for (i, &parameter) in f.parameters.iter().enumerate() {
            map.parameters.entry(parameter).or_insert(i);
        }
        if let Some(deferred) = &f.deferred {
            map.flags.extend(
                deferred
                    .snapshots
                    .keys()
                    .enumerate()
                    .map(|(i, &key)| (key, i)),
            );
            for (bi, block) in f.blocks.iter().enumerate() {
                for (ii, inst) in block.instructions.iter().enumerate() {
                    let after = match inst.instruction {
                        Instruction::Checkpoint { yielding: true, .. } => true,
                        Instruction::AwaitDeferred { .. } => false,
                        Instruction::Snapshot {
                            register,
                            index,
                            kind,
                            ..
                        } => {
                            map.kinds.entry((register, index)).or_insert(kind);
                            continue;
                        }
                        _ => continue,
                    };
                    map.resumes.insert((bi, ii), (map.resumes.len() + 1, after));
                }
            }
        }
        map
    }
}

pub(super) fn emit(info: &BackendInfo) -> String {
    let indices = info
        .functions
        .iter()
        .map(EmissionIndex::new)
        .collect::<Vec<_>>();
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
    out.push_str(include_str!("../../stdlib/native/compiler-support.hpp"));
    let mut native_headers = std::collections::BTreeSet::new();
    for function in &info.functions {
        for block in &function.blocks {
            for i in &block.instructions {
                if let Instruction::NativeCpp { includes, .. } = &i.instruction {
                    native_headers.extend(includes);
                }
            }
        }
    }
    for header in native_headers {
        writeln!(out, "\n#include \"{header}\"").unwrap();
    }
    out.push_str("\nnamespace corbo_generated {\n");
    emit_deferred_declarations(&mut out, info);
    for (i, f) in info.functions.iter().enumerate() {
        signature(&mut out, i, f, true);
        out.push_str(";\n");
    }
    for finalizer in &info.finalizers {
        writeln!(
            out,
            "[[maybe_unused]] static void finalize_{}(CorboStack*,Ref,uint64_t=0) noexcept;",
            finalizer.ty.index()
        )
        .unwrap();
    }
    for i in 0..info.functions.len() {
        writeln!(out,"[[maybe_unused]] static Ref invoke{i}(CorboStack*,Ref,Ref,Ref*,const Ref*,const bool*,uint64_t) noexcept;").unwrap();
    }
    for (fi, f) in info.functions.iter().enumerate() {
        signature(&mut out, fi, f, false);
        out.push_str(" {\n  (void)stack;(void)result;(void)allocation_context;\n");
        if f.deferred.is_some() {
            writeln!(out,"  auto* state=static_cast<DeferredState{fi}*>(control);Ref frame=control->frame;Ref* v=state->v;Ref* resource=state->resource;(void)frame;(void)v;(void)resource;").unwrap();
        } else {
            writeln!(
                out,
                "  Ref v[{}]{{}};Ref resource[{}]{{}};(void)v;(void)resource;",
                f.slots.max(1),
                f.resource_slots.max(1)
            )
            .unwrap();
        }
        if !f.ownership_inputs.is_empty() {
            out.push_str("  (void)ownership;\n");
        }
        if f.deferred.is_some() {
            out.push_str("  if(control->pc==0){\n");
        }
        for id in &f.prologue {
            let r = &f.resources[indices[fi].resources[id]];
            writeln!(
                out,
                "  reserve(stack,resource[{id}],{}ULL,{}ULL,{}ULL);",
                r.layout.size, r.layout.align, r.tail
            )
            .unwrap();
        }
        if f.deferred.is_some() {
            out.push_str("  }\n");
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
        if f.deferred.is_some() {
            out.push_str("  if(control->pc==0){\n");
        }
        for p in &f.parameters {
            writeln!(out, "  v[{}]=a{};", p.0, p.0).unwrap();
        }
        for instruction in &f.entry_metadata {
            emit_instruction(&mut out, info, &indices, fi, instruction);
        }
        if f.deferred.is_some() {
            out.push_str("  }\n");
            emit_restore_snapshots(&mut out, f, &indices[fi]);
        }

        // Result storage is supplied before entering the callee's body. It is
        // never released by the callee; aliases to input bypass it entirely.
        for bi in 0..f.blocks.len() {
            writeln!(out, "  if (false) goto b{bi};").unwrap();
        }
        let resumes = &indices[fi].resumes;
        if f.deferred.is_some() {
            out.push_str("  switch(control->pc){\n");
            for id in 1..=resumes.len() {
                writeln!(out, "  case {id}:goto resume{id};").unwrap();
            }
            out.push_str("  case 0:break;default:fail(\"invalid deferred continuation\");}\n");
        }
        writeln!(out, "  goto b{};", f.entry.0).unwrap();
        for (bi, b) in f.blocks.iter().enumerate() {
            // Every block label is referenced even if upstream proved it dead;
            // this keeps strict warning builds independent of graph reachability.
            writeln!(out, "b{bi}:\n  ;").unwrap();
            for (ii, i) in b.instructions.iter().enumerate() {
                if let Some((id, false)) = resumes.get(&(bi, ii)) {
                    writeln!(out, "resume{id}:;control->pc={id};").unwrap();
                }
                writeln!(
                    out,
                    "  // node {} at {}:{}",
                    i.node.index(),
                    i.span.line,
                    i.span.column
                )
                .unwrap();
                emit_instruction(&mut out, info, &indices, fi, &i.instruction);
                if let Some((id, true)) = resumes.get(&(bi, ii)) {
                    emit_save_snapshots(&mut out, f, &indices[fi]);
                    writeln!(out,"  control->pc={id};control->status=CORBO_YIELD;return Ref{{}};\nresume{id}:;").unwrap();
                }
            }
            match &b.terminator {
                Terminator::StringEqual {
                    source,
                    bytes,
                    yes,
                    no,
                } => {
                    out.push_str("  {\n");
                    emit_bytes(&mut out, "pattern_bytes", bytes);
                    writeln!(out,"  if(string_equal(stack,{},pattern_bytes,{}ULL))goto b{};else goto b{};\n  }}",place(source),bytes.len(),yes.0,no.0).unwrap();
                }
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
                    if f.deferred.is_some() {
                        out.push_str("  control->status=CORBO_READY;control->pc=UINT64_MAX;\n");
                    }
                    writeln!(
                        out,
                        "  return {};",
                        slot.map(|s| format!("v[{}]", s.0))
                            .unwrap_or("constant(0)".into())
                    )
                    .unwrap();
                }
                Terminator::ReturnScalar { value, kind: scalar, layout } => {
                    // This is the saved owned/constant operand discriminator,
                    // not a copy of an ordinary acquired scalar parameter.
                    writeln!(out, "  if(v[{}].immediate){{Ref owned=view(stack,result,0ULL,{}ULL,{}ULL);store(stack,owned,{},v[{}].bits);v[{}]=owned;}}", value.0, layout.size, layout.align, kind(*scalar), value.0, value.0).unwrap();
                    if f.deferred.is_some() {
                        out.push_str("  control->status=CORBO_READY;control->pc=UINT64_MAX;\n");
                    }
                    writeln!(out, "  return v[{}];", value.0).unwrap();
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
    emit_finalizers(&mut out, info);
    emit_deferred_callbacks(&mut out, info, &indices);
    for (i, function) in info.functions.iter().enumerate() {
        if let Some(deferred) = &function.deferred {
            writeln!(out,"[[maybe_unused]] static Ref invoke{i}(CorboStack* stack,Ref result,Ref descriptor,Ref* args,const Ref* attached,const bool* ownership,uint64_t allocation_context) noexcept {{(void)descriptor;(void)args;").unwrap();
            for (index, field) in deferred.captures.iter().enumerate() {
                let source = if function.descriptor == function.parameters.get(index).copied() {
                    "descriptor".to_owned()
                } else {
                    format!("args[{index}]")
                };
                writeln!(
                    out,
                    "bind_cell(stack,result,{},{});",
                    cell_layout(field),
                    source
                )
                .unwrap();
            }
            writeln!(out,"create_deferred{i}(stack,result,{},attached,ownership,allocation_context,{});return result;}}",if function.return_kind==ValueKind::Unit{"Ref{}".into()}else{format!("component(stack,result,Cell{{8,UINT64_MAX,{}ULL,{}ULL}})",function.return_layout.size,function.return_layout.align)},deferred.is_send).unwrap();
            continue;
        }
        writeln!(out,"[[maybe_unused]] static Ref invoke{i}(CorboStack* stack,Ref result,Ref descriptor,Ref* args,const Ref* attached,const bool* ownership,uint64_t allocation_context) noexcept {{ (void)descriptor;(void)args;(void)attached;(void)ownership;return f{i}(stack,result").unwrap();
        for (index, slot) in function.parameters.iter().enumerate() {
            write!(
                out,
                ",{}",
                if function.descriptor == Some(*slot) {
                    "descriptor".to_owned()
                } else {
                    format!("args[{index}]")
                }
            )
            .unwrap();
        }
        for a in &function.access.acquisitions {
            let index = indices[i].parameters[&a.slot];
            write!(
                out,
                ",argument_payload({})",
                if function.descriptor == Some(a.slot) {
                    "descriptor".to_owned()
                } else {
                    format!("args[{index}]")
                }
            )
            .unwrap();
        }
        if !function.requirements.is_empty() {
            out.push_str(",attached");
        }
        if !function.ownership_inputs.is_empty() {
            out.push_str(",ownership");
        }
        out.push_str(",allocation_context);}\n");
    }
    let f = &info.functions[info.entry];
    let async_start = if info.functions.iter().any(|f| f.deferred.is_some()) {
        format!(
            "deferred_runtime=corbo_runtime_open(CorboRuntimeConfig{{CORBO_RUNTIME_ABI_VERSION,{}U,{}ULL}});",
            info.runtime.worker_count, info.runtime.datastack_capacity
        )
    } else {
        String::new()
    };
    let async_stop = if async_start.is_empty() {
        ""
    } else {
        "corbo_runtime_close(deferred_runtime);deferred_runtime=nullptr;"
    };
    writeln!(out,"}} // namespace corbo_generated\nextern \"C\" uint64_t corbo_entry(CorboStack* stack) noexcept {{\n  using namespace corbo_generated;\n  {async_start}\n  Ref result; reserve(stack,result,{}ULL,{}ULL,0);",f.return_layout.size,f.return_layout.align).unwrap();
    if !f.requirements.is_empty() {
        writeln!(out, "  Ref attached[{}]{{}};", f.requirements.len()).unwrap();
        for r in &f.requirement_resources {
            let size = match r.size {
                CallbackSize::Fixed(n) => format!("{n}ULL"),
                CallbackSize::CallerCapacity { fallback: Some(n) } => format!("{n}ULL"),
                CallbackSize::CallerCapacity { fallback: None } => "callback_capacity(0,0)".into(),
            };
            writeln!(
                out,
                "  reserve(stack,attached[{}],{size},{}ULL,{}ULL);",
                r.id, r.alignment, r.tail
            )
            .unwrap();
        }
    }
    writeln!(
        out,
        "  Ref returned=f{}(stack,result{});\n  uint64_t bits=load(stack,returned,{});",
        info.entry,
        if f.requirements.is_empty() {
            ""
        } else {
            ",attached"
        },
        kind(f.return_kind)
    )
    .unwrap();
    for r in f.requirement_resources.iter().rev() {
        writeln!(out, "  release(stack,attached[{}]);", r.id).unwrap();
    }
    writeln!(out,"  release(stack,result);{async_stop}\n  return bits;\n}}\n#ifndef CORBO_NO_MAIN\nint main() noexcept {{\n  CorboStack* stack=corbo_stack_open({}ULL);\n  uint64_t result=corbo_entry(stack);\n  if(corbo_stack_info(stack).live_slots) corbo_generated::fail(\"live storage at program exit\");\n  corbo_stack_reclaim(stack); corbo_stack_close(stack);\n  return static_cast<int>(result & 255ULL);\n}}\n#endif",info.runtime.datastack_capacity).unwrap();
    out
}

// Parameter roots are ordinary acquisitions already proved valid and independent.
// Result capabilities can be absent or uninitialized and receive no such promise.
fn signature(out: &mut String, index: usize, f: &Function, declaration: bool) {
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
    out.push_str(", uint64_t allocation_context");
    if declaration && f.deferred.is_none() {
        out.push_str("=0");
    }
    if f.deferred.is_some() {
        out.push_str(",DeferredControl* control");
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
        Storage::StateFrame { offset } => view("frame".into(), offset),
        Storage::Unit => "constant(0)".into(),
        Storage::Resource(id) => format!("resource[{id}]"),
        Storage::EvidenceOnly => panic!("foreign proof site cannot be executed"),
        Storage::PreparedComponent => {
            panic!("prepared sequence component is supplied at initialization")
        }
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
fn component_parent(parent: &str, field: &ComponentLayout) -> String {
    if let Some(sequence) = &field.sequence {
        format!(
            "sequence_cell(stack,{parent},{}ULL,{}ULL,{}ULL)",
            sequence.index, sequence.stride, sequence.alignment
        )
    } else {
        parent.to_owned()
    }
}
fn component_value(parent: &str, field: &ComponentLayout) -> String {
    let parent = component_parent(parent, field);
    if field.sequence.as_ref().is_some_and(|s| s.raw) {
        parent
    } else {
        format!("component(stack,{parent},{})", cell_layout(field))
    }
}
fn place(p: &Place) -> String {
    let mut s = format!("v[{}]", p.slot.0);
    for field in &p.fields {
        s = component_value(&s, field);
    }
    s
}
fn binding_location(p: &Place) -> String {
    let mut parent = p.clone();
    if let Some(field) = parent.fields.pop() {
        format!(
            "reinterpret_cast<uintptr_t>(view(stack,{},{},8,8).data)",
            component_parent(&place(&parent), &field),
            field.link_offset
        )
    } else {
        format!("reinterpret_cast<uintptr_t>(&v[{}])", p.slot.0)
    }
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
            component_parent(&place(&parent), &field),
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
        LocationBase::StateFrame => "frame".into(),
        LocationBase::Attached(i) => format!("attached[{i}]"),
        LocationBase::Component(parent, c) => component_value(&location(parent), c),
    };
    match p.extent {
        Extent::Fixed(size) => format!(
            "view(stack,{base},{}ULL,{size}ULL,{}ULL)",
            p.offset, p.alignment
        ),
        Extent::Bound => format!(
            "remaining_view(stack,{base},{}ULL,{}ULL)",
            p.offset, p.alignment
        ),
    }
}

fn allocation_context(context: &AllocationContext) -> String {
    if let Some(size) = context.block {
        format!("{size}ULL")
    } else if let Some(size) = context.global {
        format!("(allocation_context?allocation_context:{size}ULL)")
    } else {
        "allocation_context".into()
    }
}
fn disposition(value: &Disposition) -> String {
    match value {
        Disposition::Definitive(v) => v.to_string(),
        Disposition::Input(i) => format!("ownership[{i}]"),
        Disposition::Value { source, guards } => {
            let mut conditions = guards
                .iter()
                .map(|(p, d)| {
                    format!(
                        "load(stack,view(stack,{},{}ULL,4,4),K{{32,0}})=={}ULL",
                        place(p),
                        d.offset,
                        d.value
                    )
                })
                .collect::<Vec<_>>();
            conditions.push(format!("{}.definitive", place(source)));
            format!("({})", conditions.join(" && "))
        }
        Disposition::Selected { receipt, candidate } => {
            format!("same_binding({},{})", place(receipt), place(candidate))
        }
        Disposition::All(values) => format!(
            "({})",
            values
                .iter()
                .map(disposition)
                .collect::<Vec<_>>()
                .join(" && ")
        ),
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

fn emit_bytes(out: &mut String, name: &str, bytes: &[u8]) {
    let content = if bytes.is_empty() {
        "0".to_owned()
    } else {
        bytes
            .iter()
            .map(|b| b.to_string())
            .collect::<Vec<_>>()
            .join(",")
    };
    writeln!(
        out,
        "  static const unsigned char {name}[]={{ {content} }};"
    )
    .unwrap();
}

fn runtime_path(base: &str, fields: &[ComponentLayout]) -> String {
    fields.iter().fold(base.to_owned(), |parent, field| {
        format!("component(stack,{parent},{})", cell_layout(field))
    })
}
fn emit_finalizers(out: &mut String, info: &BackendInfo) {
    for finalizer in &info.finalizers {
        writeln!(out,"[[maybe_unused]] static void finalize_{}(CorboStack* stack,Ref value,uint64_t region_capacity) noexcept {{ (void)stack;(void)region_capacity;if(!value.definitive)return;",finalizer.ty.index()).unwrap();
        if finalizer.deferred {
            out.push_str("  drop_deferred(stack,value);\n}\n");
            continue;
        }
        if let Some(cleanup) = &finalizer.cleanup {
            if !cleanup.attachments.is_empty() {
                writeln!(out, "  Ref attached[{}]{{}};", cleanup.attachments.len()).unwrap();
                for r in &cleanup.attachments {
                    writeln!(
                        out,
                        "  reserve(stack,attached[{}],{},{}ULL,{}ULL);",
                        r.id,
                        match r.size {
                            CallbackSize::Fixed(n) => format!("{n}ULL"),
                            CallbackSize::CallerCapacity { fallback } => format!(
                                "callback_capacity(region_capacity,{}ULL)",
                                fallback.unwrap_or(0)
                            ),
                        },
                        r.alignment,
                        r.tail
                    )
                    .unwrap();
                }
            }
            if !cleanup.ownership.is_empty() {
                let expressions = cleanup
                    .ownership
                    .iter()
                    .map(|path| {
                        let mut conditions = path
                            .guards
                            .iter()
                            .map(|(fields, d)| {
                                format!(
                                    "load(stack,view(stack,{},{}ULL,4,4),K{{32,0}})=={}ULL",
                                    runtime_path("value", fields),
                                    d.offset,
                                    d.value
                                )
                            })
                            .collect::<Vec<_>>();
                        conditions.push(format!(
                            "{}.definitive",
                            runtime_path("value", &path.fields)
                        ));
                        conditions.join(" && ")
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                writeln!(out, "  const bool ownership[]={{ {expressions} }};").unwrap();
            }
            write!(
                out,
                "  (void)f{}(stack,Ref{{}},value,argument_payload(value)",
                cleanup.function
            )
            .unwrap();
            if !cleanup.attachments.is_empty() {
                out.push_str(",attached");
            }
            if !cleanup.ownership.is_empty() {
                out.push_str(",ownership");
            }
            out.push_str(",region_capacity);\n");
        }
        for (field, guard) in &finalizer.fields {
            if let Some(d) = guard {
                write!(
                    out,
                    "  if(load(stack,view(stack,value,{}ULL,4,4),K{{32,0}})=={}ULL)",
                    d.offset, d.value
                )
                .unwrap();
            }
            writeln!(
                out,
                "  finalize_{}(stack,component(stack,value,{}),region_capacity);",
                field.ty.index(),
                cell_layout(field)
            )
            .unwrap();
        }
        if let Some(sequence) = &finalizer.sequence {
            writeln!(out,"  auto count=load(stack,view(stack,value,8,8,8),K{{64,0}});if(count){{if(count>UINT64_MAX/{}ULL)fail(\"sequence extent overflow\");auto word=load(stack,view(stack,value,0,8,8),K{{64,0}});auto data=backing(stack,value,count*{}ULL,{}ULL);(void)word;for(auto i=count;i>0;--i){{",sequence.stride,sequence.stride,sequence.alignment).unwrap();
            if let Some(cell) = &sequence.cell {
                writeln!(out,"  auto item=component(stack,view(stack,data,(i-1)*{}ULL,{}ULL,{}ULL),{});finalize_{}(stack,item,region_capacity);",sequence.stride,sequence.stride,sequence.alignment,cell_layout(cell),sequence.element.index()).unwrap();
            } else {
                writeln!(
                    out,
                    "  finalize_{}(stack,view(stack,data,(i-1)*{}ULL,{}ULL,{}ULL),region_capacity);",
                    sequence.element.index(),
                    sequence.stride,
                    sequence.stride,
                    sequence.alignment
                )
                .unwrap();
            }
            out.push_str("  }}\n");
        }
        if let Some(cleanup) = &finalizer.cleanup {
            for r in cleanup.attachments.iter().rev() {
                writeln!(out, "  release(stack,attached[{}]);", r.id).unwrap();
            }
        }
        out.push_str("}\n");
    }
}

fn emit_instruction(
    mut out: &mut String,
    info: &BackendInfo,
    indices: &[EmissionIndex],
    fi: usize,
    instruction: &Instruction,
) {
    let f = &info.functions[fi];
    match instruction {
        Instruction::SequenceQuery {
            source,
            kind: query,
            target,
            site,
            stride,
        } => {
            let capacity = matches!(query, crate::types::SequenceQueryKind::Capacity);
            writeln!(out, "  v[{}]={};store(stack,v[{}],K{{64,0}},sequence_query(stack,{},{}ULL,{capacity}));", target.0, allocation(f, *site), target.0, place(source), stride).unwrap();
        }
        Instruction::SequenceElement {
            source,
            index,
            index_kind,
            target,
            stride,
            alignment,
            cell,
            layout: _,
        } => {
            let raw = cell.is_none();
            let selected = format!(
                "sequence_cell(stack,{},byte_index(stack,{},{}),{stride}ULL,{alignment}ULL)",
                place(source),
                place(index),
                kind(*index_kind)
            );
            let value = if raw {
                selected
            } else {
                format!(
                    "component(stack,{selected},{})",
                    cell_layout(cell.as_ref().unwrap())
                )
            };
            writeln!(out, "  v[{}]={value};", target.0).unwrap();
        }
        Instruction::AppendSequence {
            sequence,
            item,
            stored,
            stride,
            alignment,
            cell,
            layout,
            copy,
        } => {
            writeln!(
                out,
                "  {{ Ref descriptor={};Ref input={};",
                place(sequence),
                place(item)
            )
            .unwrap();
            writeln!(out, "  auto* home=descriptor.home?descriptor.home:stack;auto prepared=corbo_position_prepare(home,descriptor.address,0,{stride}ULL,{alignment}ULL);Ref cell_ref=binding_ref(prepared);").unwrap();
            if let Some(k) = copy {
                let destination = cell
                    .as_ref()
                    .map(|c| {
                        format!(
                            "view(stack,cell_ref,{}ULL,{}ULL,{}ULL)",
                            c.inline_offset.unwrap(),
                            layout.size,
                            layout.align
                        )
                    })
                    .unwrap_or("cell_ref".into());
                writeln!(out, "  Ref initialized={destination};store(stack,initialized,{},load(stack,input,{}));initialized.definitive=true;", kind(*k), kind(*k)).unwrap();
            } else {
                out.push_str(
                    "  Ref initialized=input;
",
                );
            }
            if let Some(c) = cell {
                writeln!(
                    out,
                    "  clear_cell(stack,cell_ref,0);bind_cell(stack,cell_ref,{},initialized);",
                    cell_layout(c)
                )
                .unwrap();
            }
            writeln!(out,"  auto count=load(stack,view(stack,descriptor,8,8,8),K{{64,0}});if(count==UINT64_MAX)fail(\"sequence count overflow\");commit_backing(stack,descriptor,prepared,count+1,{stride}ULL);v[{}]=initialized;}}",stored.0).unwrap();
        }
        Instruction::ValueOf {
            binding,
            output,
            layout,
        } => {
            writeln!(
                out,
                "  v[{}]=component(stack,{},Cell{{0,UINT64_MAX,{}ULL,{}ULL}});",
                output.0,
                place(binding),
                layout.size,
                layout.align
            )
            .unwrap();
        }
        Instruction::AddressOf {
            source,
            target,
            site,
        } => {
            writeln!(out, "  {{Ref address_source={};if(!address_source.valid || address_source.immediate)fail(\"address requires existing storage\");auto* home=address_source.home?address_source.home:stack;(void)corbo_address_pointer(home,address_source.address,0,corbo_address_info(home,address_source.address).size,1);v[{}]={};address_source.definitive=false;bind_cell(stack,v[{}],Cell{{0,UINT64_MAX,0,1}},address_source);}}", place(source), target.0, allocation(f, *site), target.0).unwrap();
        }
        Instruction::NativeCpp {
            parts, operands, ..
        } => native::emit(out, parts, operands),
        Instruction::AssignSelected {
            receipt,
            candidates,
            source,
            alias,
            definitive,
            site,
            materialize,
            kind: k,
        } => {
            writeln!(out,"  {{ Ref selected_value={};uint32_t selected=UINT32_MAX;uintptr_t selected_binding=0;",place(receipt)).unwrap();
            for (index, candidate) in candidates.iter().enumerate() {
                let mut guards = vec![format!("v[{}].valid", candidate.place.slot.0)];
                guards.extend(candidate.guards.iter().map(|(p, tag)| {
                    format!(
                        "load(stack,view(stack,{},{}ULL,4,4),K{{32,0}})=={}ULL",
                        place(p),
                        tag.offset,
                        tag.value
                    )
                }));
                writeln!(out,"  if({}){{Ref candidate={};if(same_binding(selected_value,candidate)){{auto binding={};if(selected!=UINT32_MAX && selected_binding!=binding)fail(\"ambiguous assignment binding\");selected={index}U;selected_binding=binding;}}}}",guards.join(" && "),place(&candidate.place),binding_location(&candidate.place)).unwrap();
            }
            out.push_str("  (void)selected_binding;switch(selected){\n");
            for (index, candidate) in candidates.iter().enumerate() {
                writeln!(out, "  case {index}U:{{").unwrap();
                let instruction = if *alias {
                    Instruction::Alias {
                        target: candidate.place.clone(),
                        source: source.clone(),
                        definitive: *definitive,
                    }
                } else {
                    Instruction::Write {
                        target: candidate.place.clone(),
                        source: source.clone(),
                        site: *site,
                        materialize: *materialize,
                        kind: *k,
                    }
                };
                emit_instruction(out, info, indices, fi, &instruction);
                out.push_str("  break;}\n");
            }
            out.push_str("  default:fail(\"missing selected assignment binding\");}}\n");
        }
        Instruction::CaptureDeferred {
            callee,
            target,
            site,
            captures,
            output,
            attachments,
            ownership,
            allocation_context: context,
            is_send,
        } => {
            out.push_str("  {\n");
            writeln!(out, "  Ref created={};", allocation(f, *site)).unwrap();
            for (field, source) in captures {
                writeln!(
                    out,
                    "  bind_cell(stack,created,{},{});",
                    cell_layout(field),
                    place(source)
                )
                .unwrap();
            }
            let count = info.functions[*callee].requirements.len();
            writeln!(out, "  Ref supplied[{}]{{}};", count.max(1)).unwrap();
            for (index, value) in attachments {
                writeln!(out, "  supplied[{index}]={};", location(value)).unwrap();
            }
            emit_ownership(&mut out, ownership);
            writeln!(out,"  create_deferred{callee}(stack,created,{},supplied,{}, {},{is_send});v[{}]=created;\n  }}",output.as_ref().map(location).unwrap_or("Ref{}".into()),if ownership.is_empty(){"nullptr"}else{"supplied_ownership"},allocation_context(context),target.0).unwrap();
        }
        Instruction::Checkpoint { node, yielding } => {
            writeln!(out, "  control->cancellation={}ULL;", node.index() + 1).unwrap();
            if *yielding {
                out.push_str("  // suspension is emitted by the shared CFG resumer\n");
            }
        }
        Instruction::AwaitDeferred { source, output } => {
            writeln!(out,"  {{ auto* child=deferred_control(stack,{});if(!child)fail(\"missing awaited activation\");if(corbo_task_poll_child(child->task,control->current)!=CORBO_READY){{",place(source)).unwrap();
            emit_save_snapshots(out, f, &indices[fi]);
            out.push_str("  control->status=CORBO_PENDING;return Ref{};}\n");
            writeln!(out,"  Ref taken=child->result;CorboTaskResult binding{{}};if(!corbo_task_take(child->task,&binding))fail(\"child launch failed\");v[{}]=taken; }}",output.0).unwrap();
        }
        Instruction::Finalize {
            source,
            ty,
            disposition: mode,
            guards,
            region_capacity,
        } => {
            let condition = guards
                .iter()
                .map(|(p, d)| {
                    format!(
                        "load(stack,view(stack,{},{}ULL,4,4),K{{32,0}})=={}ULL",
                        place(p),
                        d.offset,
                        d.value
                    )
                })
                .chain(std::iter::once(disposition(mode)))
                .collect::<Vec<_>>()
                .join(" && ");
            writeln!(out,"  if({condition}){{ Ref ending={};ending.definitive=true;finalize_{}(stack,ending,{});}}",place(source),ty.index(),allocation_context(region_capacity)).unwrap();
        }
        Instruction::Evidence { values } => {
            out.push_str("  {\n");
            writeln!(
                out,
                "  const bool evidence[]={{ {} }};",
                values
                    .iter()
                    .map(|(_, _, d)| disposition(d))
                    .collect::<Vec<_>>()
                    .join(",")
            )
            .unwrap();
            for (index, (target, guards, _)) in values.iter().enumerate() {
                let condition = guards
                    .iter()
                    .map(|(p, tag)| {
                        format!(
                            "load(stack,view(stack,{},{}ULL,4,4),K{{32,0}})=={}ULL",
                            place(p),
                            tag.offset,
                            tag.value
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" && ");
                if !guards.is_empty() {
                    writeln!(out, "  if({condition}){{").unwrap();
                }
                if target.fields.is_empty() {
                    writeln!(out, "  v[{}].definitive=evidence[{index}];", target.slot.0).unwrap();
                } else {
                    let mut parent = target.clone();
                    let field = parent.fields.pop().unwrap();
                    if field.sequence.as_ref().is_some_and(|s| s.raw) {
                        continue;
                    }
                    writeln!(
                        out,
                        "  set_evidence(stack,{},{}ULL,evidence[{index}]);",
                        component_parent(&place(&parent), &field),
                        field.link_offset
                    )
                    .unwrap();
                }
                if !guards.is_empty() {
                    out.push_str("  }\n");
                }
            }
            out.push_str("  }\n");
        }
        Instruction::String {
            target,
            bytes,
            site,
        } => {
            out.push_str("  {\n");
            emit_bytes(&mut out, "literal_bytes", bytes);
            writeln!(out,"  auto data=corbo_address_static(literal_bytes,{}ULL,1);auto word=corbo_address_export(stack,data);",bytes.len()).unwrap();
            if let Some(site) = site {
                writeln!(out,"  v[{}]={};store(stack,view(stack,v[{}],0,8,8),K{{64,0}},word);store(stack,view(stack,v[{}],8,8,8),K{{64,0}},{}ULL);",target.0,allocation(f,*site),target.0,target.0,bytes.len()).unwrap();
            } else {
                writeln!(out,"  alignas(8) static const uint64_t descriptor[]={{reinterpret_cast<uintptr_t>(literal_bytes),{}ULL}}; (void)word;auto address=corbo_address_static(descriptor,16,8);v[{}]=Ref{{address,0,false,true,static_cast<unsigned char*>(corbo_address_pointer(stack,address,0,16,8)),false}};",bytes.len(),target.0).unwrap();
            }
            out.push_str("  }\n");
        }
        Instruction::View {
            target,
            root,
            parts,
        } => {
            writeln!(out, "  v[{}]={};", target.0, location(root)).unwrap();
            for part in parts {
                for (field, source) in &part.fields {
                    let source = match source {
                        ViewSource::Value(p) => place(p),
                        ViewSource::Descriptor(p) => location(p),
                    };
                    writeln!(
                        out,
                        "  bind_cell(stack,{},{},{});",
                        location(&part.destination),
                        cell_layout(field),
                        source
                    )
                    .unwrap();
                }
            }
        }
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
            let a = &f.resources[indices[fi].resources[site]];
            writeln!(
                out,
                "  reserve(stack,resource[{}],{}ULL,{}ULL,{}ULL);",
                site, a.layout.size, a.layout.align, a.tail
            )
            .unwrap();
        }
        Instruction::ReleaseUnselected { output, resources } => {
            // Validate selection before releasing anything. A view may differ
            // from its root and zero-sized values can have the same pointer.
            writeln!(out, "  {{ const Ref selected=v[{}];", output.0).unwrap();
            out.push_str("    const auto selected_slot = [&](const Ref& candidate) noexcept { return candidate.valid && selected.valid && !selected.immediate && selected.address.stack == candidate.address.stack && selected.address.slot == candidate.address.slot; };\n");
            let choices = resources.iter().map(|id| format!("selected_slot(resource[{id}])"))
                .collect::<Vec<_>>().join(" || ");
            writeln!(out, "    if (!({choices})) fail(\"invalid result storage selection\");").unwrap();
            for id in resources.iter().rev() {
                writeln!(out, "    if (!selected_slot(resource[{id}])) release(stack,resource[{id}]);").unwrap();
            }
            out.push_str("  }\n");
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
            if let Some(flag) = indices[fi].flags.get(&(*register, *index)) {
                writeln!(out, "  state->snapshot_live[{flag}]=true;").unwrap();
            }
            if *logical && *index == 0 {
                writeln!(out, "  r{}[1]=r{}[0];", register.index(), register.index()).unwrap();
            }
        }
        Instruction::Constant {
            target,
            bits,
            definitive,
        } => {
            writeln!(
                out,
                "  v[{}]=constant({}ULL);v[{}].definitive={definitive};",
                target.0, bits, target.0
            )
            .unwrap();
        }
        Instruction::Alias {
            target,
            source,
            definitive,
        } => {
            if let Some(definitive) = definitive {
                writeln!(
                    out,
                    "  {{ Ref acquired={};acquired.definitive={definitive};",
                    place(source)
                )
                .unwrap();
                bind(&mut out, target, "acquired");
                out.push_str("  }\n");
            } else {
                bind(&mut out, target, &place(source));
            }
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
            callable,
        } => {
            writeln!(out, "  v[{}]={};", target.0, allocation(f, *site)).unwrap();
            if let Some(code) = callable {
                writeln!(out,"  store(stack,view(stack,v[{}],0,8,8),K{{64,0}},reinterpret_cast<uintptr_t>(&invoke{code}));",target.0).unwrap();
            }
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
            allocation_context: context,
        } => {
            let mut conditions: Vec<_> = guards
                .iter()
                .map(|(p, t)| {
                    format!(
                        "load(stack,view(stack,{},{}ULL,4,4),K{{32,0}})=={}ULL",
                        place(p),
                        t.offset,
                        t.value
                    )
                })
                .collect();
            conditions.push(disposition(mode));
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
                "  (void)f{callee}(stack,Ref{{}},{},{}.data{}{},{ });",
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
                },
                allocation_context(context)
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
                Rvalue::ComputedBinary {
                    operator,
                    operands,
                    input,
                } => {
                    let expression = |index: usize| match &operands[index] {
                        ScalarInput::Place(p) => {
                            format!("load(stack,{},{})", place(p), kind(input[index]))
                        }
                        ScalarInput::Bits(bits) => format!("{bits}ULL"),
                    };
                    format!(
                        "binary(Op::{},{},{},{},{})",
                        binary(*operator),
                        kind(input[0]),
                        kind(input[1]),
                        expression(0),
                        expression(1)
                    )
                }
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
            descriptor,
            arguments,
            output,
            result_site,
            result,
            attachments,
            ownership,
            allocation_context: context,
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
            if let Some(descriptor) = descriptor {
                writeln!(
                    out,
                    "  Ref invocation_args[{}]{{{}}};",
                    arguments.len().max(1),
                    arguments.iter().map(place).collect::<Vec<_>>().join(",")
                )
                .unwrap();
                write!(
                    out,
                    "  v[{}]=invoke_callable(stack,{}, {},invocation_args,{},{}",
                    output.0,
                    result.as_ref().map(location).unwrap_or_else(|| result_site
                        .map(|s| allocation(f, s))
                        .unwrap_or("Ref{}".into())),
                    place(descriptor),
                    if attachments.is_empty() {
                        "nullptr"
                    } else {
                        "supplied"
                    },
                    if ownership.is_empty() {
                        "nullptr"
                    } else {
                        "supplied_ownership"
                    }
                )
                .unwrap();
            } else {
                write!(
                    out,
                    "  v[{}]=f{}(stack,{}",
                    output.0,
                    callee,
                    result.as_ref().map(location).unwrap_or_else(|| result_site
                        .map(|s| allocation(f, s))
                        .unwrap_or("Ref{}".into()))
                )
                .unwrap();
                for a in arguments {
                    write!(out, ",{}", place(a)).unwrap();
                }
                let function = &info.functions[*callee];
                for acquisition in &function.access.acquisitions {
                    let index = indices[*callee].parameters[&acquisition.slot];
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
            }
            write!(out, ",{}", allocation_context(context)).unwrap();
            out.push_str(");\n");
            if !attachments.is_empty() {
                out.push_str("  }\n");
            }
            out.push_str("  }\n");
        }
    }
}

fn emit_save_snapshots(out: &mut String, f: &Function, lookup: &EmissionIndex) {
    let Some(deferred) = &f.deferred else {
        return;
    };
    for (flag, ((node, index), field)) in deferred.snapshots.iter().enumerate() {
        writeln!(out,"  if(state->snapshot_live[{flag}])store(stack,view(stack,frame,{}ULL,{}ULL,{}ULL),{},r{}[{index}]);",field.inline_offset.unwrap(),field.layout.size,field.layout.align,kind(lookup.kinds[&(*node,*index)]),node.index()).unwrap();
    }
}
fn emit_restore_snapshots(out: &mut String, f: &Function, lookup: &EmissionIndex) {
    let Some(deferred) = &f.deferred else {
        return;
    };
    for (flag, ((node, index), field)) in deferred.snapshots.iter().enumerate() {
        writeln!(out,"  if(state->snapshot_live[{flag}])r{}[{index}]=load(stack,view(stack,frame,{}ULL,{}ULL,{}ULL),{});",node.index(),field.inline_offset.unwrap(),field.layout.size,field.layout.align,kind(lookup.kinds[&(*node,*index)])).unwrap();
    }
}
fn emit_deferred_declarations(out: &mut String, info: &BackendInfo) {
    if info.functions.iter().any(|f| f.deferred.is_some()) {
        out.push_str("[[maybe_unused]] static CorboRuntime* deferred_runtime=nullptr;\n");
    }
    for (i, f) in info.functions.iter().enumerate() {
        let Some(deferred) = &f.deferred else {
            continue;
        };
        writeln!(out,"struct DeferredState{i}:DeferredControl{{Ref v[{}]{{}},resource[{}]{{}},attached[{}]{{}},args[{}]{{}};bool ownership[{}]{{}},snapshot_live[{}]{{}};}};",f.slots.max(1),f.resource_slots.max(1),f.requirements.len().max(1),f.parameters.len().max(1),f.ownership_inputs.len().max(1),deferred.snapshots.len().max(1)).unwrap();
        writeln!(out,"static void create_deferred{i}(CorboStack*,Ref,Ref,const Ref*,const bool*,uint64_t,bool) noexcept;").unwrap();
    }
}
fn emit_deferred_callbacks(out: &mut String, info: &BackendInfo, indices: &[EmissionIndex]) {
    for (i, f) in info.functions.iter().enumerate() {
        let Some(deferred) = &f.deferred else {
            continue;
        };
        writeln!(out,"static CorboPoll poll_deferred{i}(void* raw,CorboContext* ctx) noexcept {{\n  Ref frame{{ctx->frame,0,false,true,static_cast<unsigned char*>(raw)}};frame.home=ctx->frame_stack;auto* state=static_cast<DeferredState{i}*>(deferred_control(ctx->frame_stack,frame));state->current=ctx;state->started=true;state->result=f{i}(ctx->stack,state->output").unwrap();
        for (index, _) in f.parameters.iter().enumerate() {
            write!(out, ",state->args[{index}]").unwrap();
        }
        for acquisition in &f.access.acquisitions {
            let index = indices[i].parameters[&acquisition.slot];
            write!(out, ",argument_payload(state->args[{index}])").unwrap();
        }
        if !f.requirements.is_empty() {
            out.push_str(",state->attached");
        }
        if !f.ownership_inputs.is_empty() {
            out.push_str(",state->ownership");
        }
        out.push_str(
            ",state->allocation_context,state);state->current=nullptr;return state->status;\n}\n",
        );
        writeln!(out,"static void take_deferred{i}(void* raw,CorboContext* ctx,CorboTaskResult* result) noexcept {{Ref frame{{ctx->frame,0,false,true,static_cast<unsigned char*>(raw)}};frame.home=ctx->frame_stack;auto* state=static_cast<DeferredState{i}*>(deferred_control(ctx->frame_stack,frame));state->taken=true;if(!state->result.immediate)*result=CorboTaskResult{{state->result.home?state->result.home:ctx->stack,state->result.address,0,0,uint32_t(state->result.definitive)}};if(state->result.immediate && !{}){{result->constant=state->result.bits;result->is_constant=1;result->definitive=uint32_t(state->result.definitive);}}}}",f.return_kind==ValueKind::Unit).unwrap();
        writeln!(out,"static void drop_deferred{i}(void* raw,CorboContext* ctx,CorboDropReason reason) noexcept {{\n Ref frame{{ctx->frame,0,false,true,static_cast<unsigned char*>(raw)}};frame.home=ctx->frame_stack;auto* state=static_cast<DeferredState{i}*>(deferred_control(ctx->frame_stack,frame));CorboStack* stack=ctx->stack?ctx->stack:ctx->frame_stack;Ref* v=state->v;Ref* resource=state->resource;const Ref* attached=state->attached;const bool* ownership=state->ownership;Ref result=state->output;uint64_t allocation_context=state->allocation_context;(void)v;(void)resource;(void)attached;(void)ownership;(void)result;(void)allocation_context;(void)reason;").unwrap();
        for (index, slot) in f.parameters.iter().enumerate() {
            writeln!(
                out,
                "[[maybe_unused]] Ref a{}=state->args[{index}];",
                slot.0
            )
            .unwrap();
        }
        out.push_str(" if(!state->taken){if(state->status==CORBO_READY){\n");
        writeln!(
            out,
            " finalize_{}(stack,state->result,allocation_context);",
            deferred_return_type(info, f)
        )
        .unwrap();
        out.push_str(" }else if(!state->started){\n");
        for field in deferred.captures.iter().rev() {
            writeln!(
                out,
                " finalize_{}(stack,component(stack,frame,{}),allocation_context);",
                field.ty.index(),
                cell_layout(field)
            )
            .unwrap();
        }
        out.push_str(" }else {switch(state->cancellation){\n");
        for (node, instructions) in &deferred.checkpoints {
            writeln!(out, "case {}ULL:{{", node.index() + 1).unwrap();
            for instruction in instructions {
                emit_instruction(out, info, indices, i, instruction);
            }
            out.push_str("break;}\n");
        }
        out.push_str("default:fail(\"missing deferred cancellation boundary\");}}}\n clear_cell(stack,frame,0);clear_cell(stack,frame,8);delete state;\n}\n");
        writeln!(out,"static void create_deferred{i}(CorboStack* stack,Ref frame,Ref output,const Ref* supplied,const bool* input_ownership,uint64_t allocation_context,bool is_send) noexcept {{\n if(!deferred_runtime)fail(\"deferred runtime not initialized\");auto* state=new(std::nothrow)DeferredState{i};if(!state)fail(\"deferred control allocation failed\");state->frame=frame;state->output=output;state->allocation_context=allocation_context;(void)supplied;(void)input_ownership;\n store(stack,view(stack,frame,0,8,8),K{{64,0}},reinterpret_cast<uintptr_t>(state));").unwrap();
        if f.return_kind != ValueKind::Unit {
            writeln!(
                out,
                " bind_cell(stack,frame,Cell{{8,UINT64_MAX,{}ULL,{}ULL}},output);",
                f.return_layout.size, f.return_layout.align
            )
            .unwrap();
        } else {
            out.push_str("clear_cell(stack,frame,8);\n");
        }
        for (index, field) in deferred.captures.iter().enumerate() {
            writeln!(
                out,
                "state->args[{index}]=component(stack,frame,{});",
                cell_layout(field)
            )
            .unwrap();
        }
        for index in 0..f.requirements.len() {
            writeln!(out, "state->attached[{index}]=supplied[{index}];").unwrap();
        }
        for index in 0..f.ownership_inputs.len() {
            writeln!(out, "state->ownership[{index}]=input_ownership[{index}];").unwrap();
        }
        writeln!(out,"state->task=corbo_task_create(deferred_runtime,frame.home?frame.home:stack,frame.address,CorboTaskCallbacks{{poll_deferred{i},take_deferred{i},drop_deferred{i}}},CorboTaskOptions{{uint32_t(is_send),0}});\n}}" ).unwrap();
    }
}
fn deferred_return_type(_info: &BackendInfo, f: &Function) -> usize {
    f.deferred.as_ref().unwrap().return_type.index()
}
