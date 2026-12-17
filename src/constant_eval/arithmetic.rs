//! Checked scalar operations at Corbo's selected type width, independent of host usize.
use super::{ConstantData as D, ConstantErrorKind as E, ConstantValue};
use crate::{
    ast::{BinaryOperatorKind as O, BuiltinTypeKind as B, UnaryOperatorKind as U},
    types::{Type, TypeId, TypeTable},
};

fn integer(types: &TypeTable, ty: TypeId) -> Option<(bool, u32)> {
    Some(match types.get(ty)? {
        Type::Builtin(B::U8) => (false, 8),
        Type::Builtin(B::U16) => (false, 16),
        Type::Builtin(B::U32) => (false, 32),
        Type::Builtin(B::U64 | B::Usize) => (false, 64),
        Type::Builtin(B::I8) => (true, 8),
        Type::Builtin(B::I16) => (true, 16),
        Type::Builtin(B::I32) => (true, 32),
        Type::Builtin(B::I64 | B::Isize) => (true, 64),
        _ => return None,
    })
}
fn limits(signed: bool, bits: u32) -> (i128, i128) {
    if signed {
        (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1)
    } else {
        (0, (1i128 << bits) - 1)
    }
}
pub(super) fn validate(types: &TypeTable, ty: TypeId, data: &D) -> Result<(), E> {
    match data {
        D::Integer(value) => {
            let (signed, bits) = integer(types, ty).ok_or(E::NonConstant)?;
            let (min, max) = limits(signed, bits);
            if *value < min || *value > max {
                return Err(E::Overflow(ty));
            }
        }
        D::F32(bits) if matches!(types.get(ty), Some(Type::Builtin(B::F32))) => {
            if !f32::from_bits(*bits).is_finite() {
                return Err(E::NonFinite(ty));
            }
        }
        D::F64(bits) if matches!(types.get(ty), Some(Type::Builtin(B::F64))) => {
            if !f64::from_bits(*bits).is_finite() {
                return Err(E::NonFinite(ty));
            }
        }
        D::Boolean(_) if matches!(types.get(ty), Some(Type::Builtin(B::Bool))) => {}
        D::String(_) if matches!(types.get(ty), Some(Type::Builtin(B::Str))) => {}
        D::Character(_) if matches!(types.get(ty), Some(Type::Builtin(B::Char))) => {}
        _ => return Err(E::NonConstant),
    }
    Ok(())
}
pub(super) fn unary(types: &TypeTable, ty: TypeId, op: U, value: D) -> Result<D, E> {
    Ok(match (op, value) {
        (U::Negate, D::Integer(v)) => D::Integer(v.checked_neg().ok_or(E::Overflow(ty))?),
        (U::BitwiseNot, D::Integer(v)) => {
            let (signed, bits) = integer(types, ty).ok_or(E::NonConstant)?;
            D::Integer(if signed {
                !v
            } else {
                (!v) & ((1i128 << bits) - 1)
            })
        }
        (U::Negate, D::F32(v)) => D::F32((-f32::from_bits(v)).to_bits()),
        (U::Negate, D::F64(v)) => D::F64((-f64::from_bits(v)).to_bits()),
        (U::LogicalNot, D::Boolean(v)) => D::Boolean(!v),
        _ => return Err(E::NonConstant),
    })
}
pub(super) fn binary(
    types: &TypeTable,
    ty: TypeId,
    op: O,
    left: ConstantValue,
    right: ConstantValue,
) -> Result<D, E> {
    Ok(match (left.data, right.data) {
        (D::Integer(a), D::Integer(b)) => {
            let (signed, bits) = integer(types, left.ty).ok_or(E::NonConstant)?;
            let v = match op {
                O::Add => a.checked_add(b),
                O::Subtract => a.checked_sub(b),
                O::Multiply => a.checked_mul(b),
                O::Divide | O::Remainder => {
                    if b == 0 {
                        return Err(E::DivisionByZero);
                    }
                    if signed && a == limits(true, bits).0 && b == -1 {
                        return Err(E::Overflow(ty));
                    }
                    if op == O::Divide {
                        a.checked_div(b)
                    } else {
                        a.checked_rem(b)
                    }
                }
                O::ShiftLeft | O::ShiftRight => {
                    if b < 0 || b >= i128::from(bits) {
                        return Err(E::InvalidShift);
                    }
                    if op == O::ShiftLeft {
                        a.checked_shl(b as u32)
                    } else {
                        a.checked_shr(b as u32)
                    }
                }
                O::BitwiseAnd => Some(a & b),
                O::BitwiseOr => Some(a | b),
                O::BitwiseXor => Some(a ^ b),
                O::Equal => return Ok(D::Boolean(a == b)),
                O::NotEqual => return Ok(D::Boolean(a != b)),
                O::LessThan => return Ok(D::Boolean(a < b)),
                O::LessOrEqual => return Ok(D::Boolean(a <= b)),
                O::GreaterThan => return Ok(D::Boolean(a > b)),
                O::GreaterOrEqual => return Ok(D::Boolean(a >= b)),
                _ => return Err(E::NonConstant),
            }
            .ok_or(E::Overflow(ty))?;
            D::Integer(v)
        }
        (D::F32(a), D::F32(b)) => {
            let (a, b) = (f32::from_bits(a), f32::from_bits(b));
            match op {
                O::Equal => return Ok(D::Boolean(a == b)),
                O::NotEqual => return Ok(D::Boolean(a != b)),
                O::LessThan => return Ok(D::Boolean(a < b)),
                O::LessOrEqual => return Ok(D::Boolean(a <= b)),
                O::GreaterThan => return Ok(D::Boolean(a > b)),
                O::GreaterOrEqual => return Ok(D::Boolean(a >= b)),
                _ => {}
            }
            D::F32(
                match op {
                    O::Add => a + b,
                    O::Subtract => a - b,
                    O::Multiply => a * b,
                    O::Divide => {
                        if b == 0.0 {
                            return Err(E::DivisionByZero);
                        }
                        a / b
                    }
                    _ => return Err(E::NonConstant),
                }
                .to_bits(),
            )
        }
        (D::F64(a), D::F64(b)) => {
            let (a, b) = (f64::from_bits(a), f64::from_bits(b));
            match op {
                O::Equal => return Ok(D::Boolean(a == b)),
                O::NotEqual => return Ok(D::Boolean(a != b)),
                O::LessThan => return Ok(D::Boolean(a < b)),
                O::LessOrEqual => return Ok(D::Boolean(a <= b)),
                O::GreaterThan => return Ok(D::Boolean(a > b)),
                O::GreaterOrEqual => return Ok(D::Boolean(a >= b)),
                _ => {}
            }
            D::F64(
                match op {
                    O::Add => a + b,
                    O::Subtract => a - b,
                    O::Multiply => a * b,
                    O::Divide => {
                        if b == 0.0 {
                            return Err(E::DivisionByZero);
                        }
                        a / b
                    }
                    _ => return Err(E::NonConstant),
                }
                .to_bits(),
            )
        }
        (D::Boolean(a), D::Boolean(b)) => D::Boolean(match op {
            O::Equal => a == b,
            O::NotEqual => a != b,
            O::LogicalAnd => a && b,
            O::LogicalOr => a || b,
            _ => return Err(E::NonConstant),
        }),
        (D::String(a), D::String(b)) => D::Boolean(match op {
            O::Equal => a == b,
            O::NotEqual => a != b,
            _ => return Err(E::NonConstant),
        }),
        (D::Character(a), D::Character(b)) => D::Boolean(match op {
            O::Equal => a == b,
            O::NotEqual => a != b,
            O::LessThan => a < b,
            O::LessOrEqual => a <= b,
            O::GreaterThan => a > b,
            O::GreaterOrEqual => a >= b,
            _ => return Err(E::NonConstant),
        }),
        _ => return Err(E::NonConstant),
    })
}
