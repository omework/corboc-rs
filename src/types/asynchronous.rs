//! Read stored future input layouts from already resolved signature/body data.
//! The generated type's identity uses base input domains; selected partial
//! storage remains the responsibility of saved field/signature resolution.
use super::{CallableType, SignatureType, Substitution, Type, TypeId, TypeTable};
use crate::Program;

pub(crate) fn capture_types(
    program: &Program,
    types: &mut TypeTable,
    future: &CallableType,
) -> Result<Vec<TypeId>, String> {
    let signature = program
        .signature_of(future.declaration)
        .ok_or_else(|| "missing generated future signature".to_string())?;
    let mut environment = Substitution::default();
    for &(symbol, ty) in &future.arguments {
        environment.insert(symbol, ty);
    }
    let context = program.body_types().contexts().find(|c| {
        c.key.declaration == future.declaration
            && c.key
                .arguments
                .iter()
                .all(|(s, t)| environment.get(*s) == Some(*t))
    });
    signature
        .receiver
        .iter()
        .chain(&signature.parameters)
        .map(|p| {
            let source = match p.ty {
                SignatureType::Resolved(ty) => ty,
                SignatureType::Partial(ref partial) => {
                    if let Some(ty) = context.and_then(|c| c.type_of_symbol(p.symbol)) {
                        ty
                    } else {
                        let base = environment
                            .apply(types, partial.base)
                            .map_err(|e| e.to_string())?;
                        if matches!(types.get(base), Some(Type::Parameter { .. })) {
                            return Ok(base);
                        }
                        return Err("missing saved concrete partial future input layout".into());
                    }
                }
            };
            environment.apply(types, source).map_err(|e| e.to_string())
        })
        .collect()
}
