//! C-ABI export type rules (LDP-0003 §3.3, §4.2.5).
//!
//! An `export C fn` is a declaration to C. The boundary is the *declared* foreign
//! signature — there is no marshalling layer — so each parameter and the return
//! must have a C layout on its own. This module holds the rule in one place so
//! semantic analysis and IR generation agree:
//!
//! - **Allowed:** the fixed-width scalars with a C mapping (`i8`–`i64`,
//!   `u8`–`u64`, `f32`, `f64`), `byte`, `bool`, `pointer`, and a user `type`
//!   whose every field is allowed — `inline array` fields included, because
//!   their elements are stored contiguously (LDP-0003 §3.2.1).
//! - **Rejected:** `array of T` (a descriptor has no C layout), `text` /
//!   `binary` (fat pointers that are *marshaled* at the boundary, never a C
//!   type), `lexicon` (no C layout and no language-defined serialisation format,
//!   LDP-0005 §4), `T?`, an enum (its tag/union layout is unspecified), any
//!   reference, `f16` (no portable C type), `char` (a Unicode scalar value, not C
//!   `char`), and a `type` carrying one of those — including an owning array
//!   field, whose buffer only Lale's allocator may free.
//!
//! The arguments are **canonical type spellings** as produced by
//! `TypeInference::type_name_to_string` — the same strings the symbol database
//! stores for parameters and fields.

use crate::semantic_analysis::sqlite_symbol_management::SqliteSymbolManager;
use crate::semantic_analysis::type_compatibility::{TypeInference, is_optional_owning_type};

/// Why `type_str` cannot cross a C-ABI export boundary, or `None` when it can.
pub fn c_abi_type_problem(manager: &SqliteSymbolManager, type_str: &str) -> Option<String> {
  type_problem_at(manager, type_str, &mut Vec::new())
}

fn type_problem_at(
  manager: &SqliteSymbolManager,
  type_str: &str,
  path: &mut Vec<String>,
) -> Option<String> {
  if TypeInference::strip_reference_prefix(type_str).is_some()
    || type_str.starts_with("view of ")
    || type_str.starts_with("readonly view of ")
  {
    return Some(
      "a reference has no C representation; declare a `pointer` parameter instead (LDP-0003 \
       §3.3.1)"
        .to_string(),
    );
  }
  if is_optional_owning_type(type_str) {
    return Some(
      "an optional (`T?`) has no C representation; use a sentinel value or a separate flag field"
        .to_string(),
    );
  }
  if crate::semantic_analysis::type_compatibility::is_lexicon_type_str(type_str) {
    return Some(
      "a lexicon has no C layout and no language-defined serialisation format; walk the \
       lexicon in Lale and pass keys/values explicitly (LDP-0005 §4, criterion 47)"
        .to_string(),
    );
  }
  if TypeInference::dynamic_array_rank(type_str).is_some() {
    return Some(
      "an `array of T` has no C layout; pass a `pointer` plus a separate element count instead \
       (LDP-0003 §3.3)"
        .to_string(),
    );
  }
  match type_str {
    "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f32" | "f64" | "byte"
    | "bool" | "pointer" => None,
    "f16" => Some("`f16` has no portable C type; use `f32` or `f64`".to_string()),
    "char" => Some(
      "Lale `char` is a Unicode scalar value (u32), not C `char`; use `u32` instead".to_string(),
    ),
    "text" => Some(
      "`text` is not a C type; pass `text.ptr` and `text.bytes` instead (ABI_SPECIFICATION §3)"
        .to_string(),
    ),
    "binary" => Some(
      "`binary` is not a C type; pass `binary.ptr` and `binary.bytes` instead \
       (ABI_SPECIFICATION §3.1)"
        .to_string(),
    ),
    name => struct_problem(manager, name, path),
  }
}

/// Why a user-defined `type` cannot cross a C-ABI export boundary.
fn struct_problem(
  manager: &SqliteSymbolManager,
  name: &str,
  path: &mut Vec<String>,
) -> Option<String> {
  if path.iter().any(|visited| visited == name) {
    return Some(format!(
      "type '{name}' is recursive, so it has no fixed C layout"
    ));
  }
  let Some(info) = manager.lookup_type(name) else {
    // The unknown type is reported where the type name is visited.
    return None;
  };
  if info.fields.is_empty() {
    if !manager.get_enum_variants(name).is_empty() {
      return Some(format!(
        "enum '{name}' has no defined C layout; pass a scalar tag instead"
      ));
    }
    return Some(format!(
      "type '{name}' has no fields, so it has no C layout"
    ));
  }
  path.push(name.to_string());
  let mut problem = None;
  for (field_name, field_type, _unit, _private, is_inline) in &info.fields {
    // An `inline` field stores its elements contiguously, so the element type
    // is what has to be C-compatible (LDP-0003 §3.2.1).
    let checked = if *is_inline {
      match TypeInference::dynamic_array_element_type(field_type) {
        Some(element) => element.to_string(),
        None => field_type.clone(),
      }
    } else {
      field_type.clone()
    };
    if let Some(reason) = type_problem_at(manager, &checked, path) {
      problem = Some(format!("field '{field_name}' of '{name}': {reason}"));
      break;
    }
  }
  path.pop();
  problem
}
