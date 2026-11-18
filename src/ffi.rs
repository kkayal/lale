//! Import-return contracts at the C FFI boundary (LDP-0003 §3.3.2, §4.2.11).
//!
//! A foreign function that returns an array, `text`, or `binary` hands back a
//! bare pointer. The declaration states the *mode* — `ref` / `readonly ref` for
//! a non-owning view, `copy` for a Lale-owned deep copy — and the *extent*
//! clause binds the result's count to one of the declared parameters, so the
//! compiler can build the descriptor without a marshalling layer (§4.2.5):
//!
//! ```lale
//! import fn signature lib_ints(n as u64) returns copy array of i32 of n elements
//! ```
//!
//! This module owns the one resolution of that declaration. Semantic analysis
//! reports its diagnostics; IR generation re-resolves the same AST after
//! analysis has accepted it, so the two can never disagree about what was
//! declared.

use crate::ast::{BaseType, Expr, FnSignatureStmt, ReturnTypeKind, SourceLocation, TypeOwnership};
use crate::semantic_analysis::type_compatibility::TypeInference;

// The contract types live in the IR module because that is where they are
// serialised and consulted during code generation. Re-exported here so the
// analyzer and IR generation share one definition (no drift between them).
pub use crate::ir::ffi::{FfiReturnMode, FfiReturnShape, FfiReturnSpec};

/// A diagnostic produced while resolving an FFI return.
pub type FfiDiagnostic = (String, SourceLocation);

/// Resolve the FFI return contract declared by an imported signature.
///
/// `(None, [])` means the declaration is not an FFI return at all — an ordinary
/// scalar or `nothing` return. `(None, errors)` means it claimed to be one but
/// is invalid; the caller reports the errors.
pub fn resolve_ffi_return(
  signature: &FnSignatureStmt,
) -> (Option<FfiReturnSpec>, Vec<FfiDiagnostic>) {
  let mut errors: Vec<FfiDiagnostic> = Vec::new();
  let declared = match &signature.return_type.kind {
    ReturnTypeKind::Nothing => {
      if signature.is_copy_return {
        errors.push((
          "`returns copy` needs an array, `text`, or `binary` return type (LDP-0003 §3.3.2)"
            .to_string(),
          signature.return_type.location.clone(),
        ));
      }
      return (None, errors);
    }
    ReturnTypeKind::Type(declared) => declared,
  };

  let readonly = match declared.ownership {
    TypeOwnership::Ref { readonly } => Some(readonly),
    TypeOwnership::View { .. } => {
      // `visit_type_name` already reports the deferred view layer.
      return (None, errors);
    }
    TypeOwnership::Owned => None,
  };

  let mode = match (signature.is_copy_return, readonly) {
    (true, Some(_)) => {
      errors.push((
        "a return has one ownership mode: write `copy` or `ref of` / `readonly ref of`, not \
         both (LDP-0003 §3.3.2)"
          .to_string(),
        signature.return_type.location.clone(),
      ));
      return (None, errors);
    }
    (true, None) => FfiReturnMode::Copy,
    (false, Some(readonly)) => FfiReturnMode::Ref { readonly },
    (false, None) => {
      // A plain (owning) return. An extent clause here would promise a count
      // with no ownership mode to interpret it.
      if !signature.return_extents.is_empty() {
        errors.push((
          "an extent clause on a return binds the result's count, which needs a `ref` or \
           `copy` return (LDP-0003 §3.3.2)"
            .to_string(),
          signature.return_type.location.clone(),
        ));
      }
      return (None, errors);
    }
  };

  let declared_str = TypeInference::type_name_to_string(declared);
  // Rank is structural, not a parse of the rendered string: the string carries
  // the ownership prefix (`ref of array of i32`), which a string parse would
  // not see. `rank` is `None` for a non-array.
  let rank = declared.is_array().then(|| declared.rank.max(1));
  let is_text = matches!(declared.base_type, BaseType::Text);
  let is_binary = matches!(&declared.base_type, BaseType::Custom(name) if name == "binary");

  // Where the extents were written, and which noun the clause must use.
  let (extents, expected_word, shape_kind) = if let Some(rank) = rank {
    if !signature.return_extents.is_empty() {
      errors.push((
        format!(
          "state an array return's extents inside its type (`{declared_str} of n elements`); \
           the clause after the return type is for `text` / `binary` (LDP-0003 §3.3.2)"
        ),
        signature.return_type.location.clone(),
      ));
    }
    (&declared.array_dimensions, "elements", Some(rank))
  } else if is_text || is_binary {
    if !declared.array_dimensions.is_empty() {
      errors.push((
        "a `text` / `binary` return states its count after the type (`of n chars`, \
         `of n bytes`; LDP-0003 §3.3.2)"
          .to_string(),
        signature.return_type.location.clone(),
      ));
    }
    (
      &signature.return_extents,
      if is_text { "chars" } else { "bytes" },
      None,
    )
  } else {
    errors.push((
      format!(
        "a `ref` / `copy` return needs an array, `text`, or `binary`, got '{declared_str}' \
         (LDP-0003 §3.3.2)"
      ),
      signature.return_type.location.clone(),
    ));
    return (None, errors);
  };

  // The displayed rank for an array, or `None` for text/binary.
  let rank = shape_kind;

  if let Some(rank) = rank {
    if extents.len() as u64 != rank {
      errors.push((
        format!(
          "the extent clause states {} extent(s) but '{declared_str}' has rank {rank} \
           (LDP-0003 §2.1.12)",
          extents.len()
        ),
        signature.return_type.location.clone(),
      ));
    }
  } else if extents.len() != 1 {
    errors.push((
      format!(
        "a `{}` return binds exactly one extent (`of n {expected_word}`), got {} \
         (LDP-0003 §3.3.2)",
        if is_text { "text" } else { "binary" },
        extents.len()
      ),
      signature.return_type.location.clone(),
    ));
  }

  if let Some(word) = &signature.return_extent_word
    && rank.is_none()
    && word != expected_word
  {
    errors.push((
      format!(
        "a `{}` return counts {expected_word}, but the clause says '{word}' \
         (LDP-0003 §3.3.2)",
        if is_text { "text" } else { "binary" }
      ),
      signature.return_type.location.clone(),
    ));
  }

  // Each extent must be a bare parameter of this signature, typed `u64`.
  let mut indices = Vec::with_capacity(extents.len());
  for extent in extents {
    let name = match extent {
      Expr::Identifier(id) => id.name().to_string(),
      other => {
        errors.push((
          format!(
            "an FFI return extent must name a parameter of this signature, got '{}' \
             (LDP-0003 §3.3.2)",
            crate::semantic_analysis::expression_analysis::ExpressionAnalyzer::expr_to_string(
              other
            )
          ),
          signature.return_type.location.clone(),
        ));
        continue;
      }
    };
    match signature
      .parameters
      .iter()
      .position(|param| param.name.node == name)
    {
      Some(index) => {
        let param_type =
          TypeInference::type_name_to_string(&signature.parameters[index].type_annotation);
        if param_type != "u64" {
          errors.push((
            format!(
              "the extent '{name}' must be a `u64` count; parameter '{name}' has type \
               '{param_type}' (LDP-0003 §3.3.2)"
            ),
            signature.return_type.location.clone(),
          ));
        }
        indices.push(index as u32);
      }
      None => errors.push((
        format!(
          "the extent '{name}' is not a parameter of this signature, so the result's count \
           cannot be bound (LDP-0003 §3.3.2)"
        ),
        signature.return_type.location.clone(),
      )),
    }
  }

  if !errors.is_empty() {
    return (None, errors);
  }

  let shape = match rank {
    Some(rank) => FfiReturnShape::Array {
      rank,
      extents: indices,
    },
    None => {
      // The extent-count validation above guarantees exactly one index for a
      // `text` / `binary` return; reaching here without one is an invariant
      // violation, not a value to default.
      let Some(index) = indices.first().copied() else {
        ice!(
          "a `text` / `binary` FFI return resolved with no extent index; the extent-count \
           validation must have rejected it first"
        );
      };
      if is_text {
        FfiReturnShape::Text { chars: index }
      } else {
        FfiReturnShape::Binary { bytes: index }
      }
    }
  };
  (Some(FfiReturnSpec { mode, shape }), errors)
}
