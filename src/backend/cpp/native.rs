//! Emit saved native bindings. Address inputs are always constant pointers;
//! their payload is never copied or relocated by this interface.
use super::*;
fn scalar_type(k: ValueKind) -> &'static str {
    match k {
        ValueKind::Integer {
            signed: true,
            bits: 8,
        } => "int8_t",
        ValueKind::Integer {
            signed: true,
            bits: 16,
        } => "int16_t",
        ValueKind::Integer {
            signed: true,
            bits: 32,
        } => "int32_t",
        ValueKind::Integer {
            signed: true,
            bits: 64,
        } => "int64_t",
        ValueKind::Integer {
            signed: false,
            bits: 8,
        } => "uint8_t",
        ValueKind::Integer {
            signed: false,
            bits: 16,
        } => "uint16_t",
        ValueKind::Integer {
            signed: false,
            bits: 32,
        }
        | ValueKind::Char => "uint32_t",
        ValueKind::Integer {
            signed: false,
            bits: 64,
        } => "uint64_t",
        ValueKind::F32 => "float",
        ValueKind::F64 => "double",
        ValueKind::Bool => "bool",
        _ => unreachable!("native operand validated by lowering"),
    }
}
pub(super) fn emit(out: &mut String, parts: &[NativePart], operands: &[NativeOperand]) {
    out.push_str("  {\n");
    for (index, operand) in operands.iter().enumerate() {
        let source = place(&operand.source);
        let name = format!("__corbo_native_operand_{index}");
        if operand.kind == ValueKind::NativeAddress {
            writeln!(out, "  [[maybe_unused]] void* const {name}=reinterpret_cast<void*>(static_cast<uintptr_t>(load(stack,{source},K{{64,0}})));").unwrap();
        } else {
            let ty = scalar_type(operand.kind);
            let k = kind(operand.kind);
            if operand.read_only {
                writeln!(out,"  [[maybe_unused]] const {ty} {name}=[&]() noexcept {{uint64_t bits=load(stack,{source},{k});{ty} value{{}};static_assert(sizeof(value)<=sizeof(bits));std::memcpy(&value,&bits,sizeof(value));return value;}}();").unwrap();
            } else {
                writeln!(out,"  [[maybe_unused]] {ty}& {name}=*reinterpret_cast<{ty}*>(payload(stack,{source},{k},true));").unwrap();
            }
        }
    }
    for part in parts {
        match part {
            NativePart::Text(text) => out.push_str(text),
            NativePart::Operand(index) => write!(out, "(__corbo_native_operand_{index})").unwrap(),
        }
    }
    out.push_str("\n  }\n");
}
