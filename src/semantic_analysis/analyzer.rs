//! Main Semantic Analyzer Implementation
//!
//! This module implements the core semantic analysis logic by combining
//! symbol management, type checking, and unit analysis.
//!
//! # Scope Rules
//!
//! Lale enforces strict scope rules to maintain language clarity:
//! - **Global Scope**: Top-level declarations only
//!   - Variables (var statements)
//!   - Functions (fn definitions) - must be at global scope only
//!   - Types (type definitions) - must be at global scope only
//! - **Function Scope**: Inside function bodies
//!   - Variables (var statements) - local to the function
//!   - Function parameters - local to the function
//!   - NO nested function definitions allowed
//!   - NO nested type definitions allowed
//!
//! # Architecture
//!
//! The semantic analyzer performs several validation passes:
//! 1. **Scope Validation**: Ensures functions and types are only defined globally
//! 2. **Symbol Table Construction**: Builds symbol tables for all scopes
//! 3. **Type Checking**: Validates type compatibility in assignments and operations
//! 4. **Unit Analysis**: Checks physical unit consistency
//! 5. **Memory Safety**: Detects escaping pointers to local variables
//! 6. **Unused Symbol Detection**: Warns about declared but unused variables and functions
//!
//! # Unused Symbol Warnings
//!
//! The analyzer automatically detects and warns about:
//! - **Unused Variables**: Variables defined but never referenced in expressions
//! - **Unused Functions**: Functions defined but never called
//! - **Unused Parameters**: Function parameters that are never referenced in the function body
//! - **Unused Loop Variables**: Loop variables that are never referenced in the loop body
//!
//! Symbols are excluded from unused detection if they are:
//! - **Exported**: Declared with the `export` modifier (may be used externally)
//! - **Imported**: Declared with the `import` modifier (provided externally)
//!
//! Warnings are emitted after all validation passes and reported along with error location.
//!
//! Quick navigation:
//!   line 66   — detect_os (platform detection helper)
//!   line 88   — struct SemanticAnalyzer
//!   line 135  — impl SemanticAnalyzer: constructor & setup (with_mut_manager, set_resolver, set_current_module_path)
//!   line 275  — Error/warning reporting (add_error, add_warning)
//!   line 340  — Symbol tracking (mark_symbol_defined, mark_symbol_used)
//!   line 366  — Unused symbol detection (emit_scope_unused_warnings, emit_unused_warnings)
//!   line 455  — infer_value_at_type (value-at type inference)
//!   line 488  — validate_signed_literal_to_unsigned_type
//!   line 548  — Type resolution (expr_type, expr_type_with_context)
//!   line 844  — Unit computation (expr_unit)
//!   line 856  — Parameter unit checking (check_fn_call_param_units)
//!   line 964  — Memory safety: escaping pointer checks
//!   line 982  — Variable registration (register_variable_decl)
//!   line 1050 — Type utilities (type_string_to_type_name, extract_pointer_source_type)
//!   line 1114 — Unsafe bitcast validation (validate_unsafe_bitcast_compatibility)
//!   line 1130 — Array initialization validation (validate_array_initialization)
//!   line 1239 — Output helpers (visit_output_expr, check_expr_type_is_concrete)
//!   line 1262 — impl SemanticAnalyzer: module imports (import_symbol)
//!   line 1290 — impl AnalyzerResults for SemanticAnalyzer
//!   line 1347 — impl AstVisitor<()> for SemanticAnalyzer (VISITOR ENTRY POINTS)
//!   line 1349 —   visit_program (top-level dispatch)
//!   line 1393 —   visit_use (module imports)
//!   line 1543 —   visit_type_def
//!   line 1581 —   visit_var_def / visit_unsafe_decl (L1778) / visit_assign (L1796)
//!   line 1920 —   visit_compound_assign / visit_value_at_assign (L1986)
//!   line 2001 —   visit_fn_def / visit_fn_signature (L2135) / visit_fn_call_stmt (L2175)
//!   line 2201 —   visit_if / visit_loop (L2223)
//!   line 2243 —   visit_return (escaping pointer + type/unit mismatch checks)
//!   line 2325 —   visit_stdout / visit_stderr (L2330) / visit_debug (L2334)
//!   line 2341 —   visit_stdin
//!   line 2364 —   visit_ct_if (compile-time conditional)
//!   line 2431 —   visit_ct_fail / visit_ct_warn (L2439)
//!   line 2453 —   visit_has_value / visit_has_no_value (optional type checking)
//!   line 2465 —   visit_try_propagate (? operator)
//!   line 2496 —   visit_binary / visit_unary (L2504)
//!   line 2587 —   visit_conversion (type conversion validation: widening/narrowing/literal range)
//!   line 2670 —   visit_identifier (symbol resolution + ambiguity detection)
//!   line 2747 —   visit_string_literal / visit_array_literal (L2756) / visit_fn_call_expr (L2763)
//!   line 2833 —   visit_member_access (private field read check)
//!   line 2865 —   visit_array_index (1-based bounds checking)
//!   line 2957 —   visit_type_name / visit_parameter (L2960) / visit_condition (L2963) / visit_range (L2985)
//!   line 3013 — check_binary_operand_types_impl (free function)
//!   line 3097 — check_binary_type_compatibility (free function)
//!   line 3168 — impl SemanticAnalyzer: binary ops & underflow
//!   line 3176 —   check_unsigned_underflow
//!   line 3235 —   extract_literal_value
//!   line 3307 — Compile-time evaluation (eval_const_condition, eval_const_expr, eval_compiler_const)
//!   line 3532 — Stdlib loading (load_stdlib_signatures, load_stdlib_signatures_recursive)
//!   line 3642 — is_non_boolean_condition / is_non_boolean_expr (free functions)
//!   line 3668 — pub trait AnalyzerResults
//!   line 3692 — pub struct OwnedAnalyzer / impl OwnedAnalyzer (L3705)
//!   line 3949 — impl AnalyzerResults for OwnedAnalyzer
//!   line 4002 — is_bare_numeric_literal (free function)
//!   line 4010 — analyze_ast / analyze_ast_with_options (L4015) / analyze_ast_with_stdlib (L4141)
//!   line 4070 — process_ct_directives

use crate::ast::AstVisitor;
use crate::ast::*;
use crate::config::{Backend, CompilerOptions};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use super::const_eval::{
  ArithOp, EvalResult, fold_abs, fold_binary, fold_binary_op, fold_bit_not, fold_concat, fold_neg,
  operator_fold,
};
use super::const_value::ConstValue;
use super::error_types::SemanticError;
use super::expression_analysis::ExpressionAnalyzer;
use super::lexicon_effects::{PathStep, StoragePath};
use super::memory_safety::MemorySafetyChecker;
use super::module_resolver::{ModuleId, ModuleResolver};
use super::sqlite_symbol_management::{
  CallArgSignature, CallArgUnit, FnInfo, FnScopeKey, FunctionRecord, FunctionResolution,
  SharedStorage, SharedStorageId, SqliteSymbolManager, TypeFieldInfo, VarScope,
};
use super::type_compatibility::{
  ReferenceTargetKind, ReferenceWrapperKind, TypeChecker, TypeInference, is_array_type_str,
  is_function_type_str, is_lexicon_type_str, is_lexicon_type_str_through_reference,
  is_optional_owning_type, lexicon_type_parts, parse_function_type_info, parse_reference_wrapper,
  reference_lexicon_type_parts, reference_target_is_lexicon, reference_target_is_optional,
  reference_target_kind, reference_target_type,
};
use super::type_conversion::{TypeCategory, TypeValidator};
use super::unit_computer::UnitComputer;
use crate::unit_analysis::UnitAnalyzer;

// Re-export symbol types
pub use crate::ast::{Linkage, StorageClass, Symbol, SymbolKind, SymbolTable, Visibility};

/// Host platform facts used by the compiler constants.
///
/// Each flag is computed from its own target attribute. None is derived from
/// another constant — in particular, `posix` is not "not Windows".
#[derive(Debug, Clone, Copy)]
struct Platform {
  posix: bool,
  windows: bool,
  linux: bool,
  darwin: bool,
  wasi: bool,
}

fn detect_platform() -> Platform {
  Platform {
    posix: cfg!(unix),
    windows: cfg!(target_family = "windows"),
    linux: cfg!(any(target_os = "linux", target_os = "android")),
    darwin: cfg!(target_vendor = "apple"),
    wasi: cfg!(target_os = "wasi"),
  }
}

/// Return the numeric value of a numeric literal (`Int`, `Uint`, `Float`, or
/// `Hex`). Used to treat different literal spellings of the same number
/// (e.g. `4`, `4.0`, `0x4`) as equal when matching division-by-zero guards.
fn numeric_literal_value(expr: &Expr) -> Option<f64> {
  match expr {
    Expr::IntLiteral(l) => Some(l.value as f64),
    Expr::UintLiteral(u) => Some(u.value as f64),
    Expr::FloatLiteral(f) => Some(f.value),
    Expr::HexLiteral(h) => {
      match i64::from_str_radix(
        h.value.trim_start_matches("0x").trim_start_matches("0X"),
        16,
      ) {
        Ok(v) => Some(v as f64),
        Err(_) => None,
      }
    }
    _ => None,
  }
}

/// Return the name of the root variable of an lvalue expression, if any.
///
/// `pointer to arr[i]` / `pointer to p.field` make the whole array/struct
/// variable mutable, so those forms are unwrapped to the root identifier.
fn lvalue_root_name(expr: &Expr) -> Option<String> {
  match expr {
    Expr::Identifier(id) => Some(id.name().to_string()),
    Expr::Grouped(inner) => lvalue_root_name(inner),
    Expr::Conversion(conv) => lvalue_root_name(&conv.operand),
    Expr::Unary(un) if matches!(un.operator, UnaryOp::RefTo) => lvalue_root_name(&un.operand),
    Expr::ArrayIndex(ai) => lvalue_root_name(&ai.array),
    Expr::MemberAccess(ma) => lvalue_root_name(&ma.object),
    _ => None,
  }
}

/// Split a lexicon receiver type, looking through a `ref of lexicon` wrapper.
fn lexicon_parts_with_reference(type_str: &str) -> Option<(&str, &str)> {
  reference_lexicon_type_parts(type_str).or_else(|| lexicon_type_parts(type_str))
}

/// Diagnostic for a lexicon mutation whose receiver is not a mutable lvalue
/// (LDP-0005 criterion 7). A by-value call result is named explicitly; a
/// literal or other temporary expression gets the general lvalue wording.
fn invalid_lexicon_receiver_message(container: &Expr, action: &str) -> String {
  let mut inner = container;
  while let Expr::Grouped(grouped) = inner {
    inner = grouped;
  }
  match inner {
    Expr::FnCallExpr(_) => format!(
      "a by-value function-call temporary is not a valid lexicon mutation receiver; \
       bind the result to a variable before {action}"
    ),
    Expr::LexiconLiteral(_) => {
      format!("a lexicon literal is not a mutable receiver; bind it to a variable before {action}")
    }
    _ => format!(
      "a lexicon mutation requires a mutable lvalue receiver (a variable, field, or array \
       element), not a temporary; bind the value to a variable before {action}"
    ),
  }
}

/// The remediation hint appended to a type-mismatch diagnostic.
///
/// Reference types have no explicit cast: the source type must match exactly,
/// and an owned value is obtained with `copy of` (LDP-0003 §3.1.4). The generic
/// `x as T` hint would suggest a conversion the language does not have.
fn mismatch_conversion_hint(value: &Expr, declared_type: &str, value_type: &str) -> String {
  if TypeInference::type_string_contains_reference(declared_type)
    || TypeInference::type_string_contains_reference(value_type)
  {
    "References do not convert implicitly: use `ref to` an origin of the declared type, \
     or `copy of` for an owned value (LDP-0003 §3.1.4)"
      .to_string()
  } else {
    format!(
      "Use explicit conversion: {} as {}",
      ExpressionAnalyzer::expr_to_string(value),
      declared_type
    )
  }
}

/// Join a named-type field onto a reference path: `Holder` + `r` → `Holder.r`,
/// and `Outer` + `inner` + `Inner.r` → `Outer.inner.Inner.r`. Field paths appear
/// only in reference-escape diagnostics, never in control flow.
fn join_field_path(owner: &str, field: &str, rest: &str) -> String {
  if rest.is_empty() {
    format!("{owner}.{field}")
  } else {
    format!("{owner}.{field}.{rest}")
  }
}

/// Check whether two expressions are structurally identical (ignoring source
/// locations). Used to match divisor expressions against guard conditions.
fn structurally_equal(a: &Expr, b: &Expr) -> bool {
  // Numeric literals of different kinds (e.g. `4` and `4.0`) denote the same
  // value; treat them as equal. This is what lets a guard `4 ⋅ π != 0` cover a
  // divisor written `4.0 ⋅ π`.
  if let (Some(av), Some(bv)) = (numeric_literal_value(a), numeric_literal_value(b)) {
    return av == bv;
  }
  match (a, b) {
    (Expr::Binary(a), Expr::Binary(b)) => {
      a.operator == b.operator
        && structurally_equal(&a.left, &b.left)
        && structurally_equal(&a.right, &b.right)
    }
    (Expr::Unary(a), Expr::Unary(b)) => {
      a.operator == b.operator && structurally_equal(&a.operand, &b.operand)
    }
    (Expr::Conversion(a), Expr::Conversion(b)) => {
      type_name_equal(&a.target_type, &b.target_type) && structurally_equal(&a.operand, &b.operand)
    }
    (Expr::Identifier(a), Expr::Identifier(b)) => a.path == b.path,
    (Expr::IntLiteral(a), Expr::IntLiteral(b)) => a.value == b.value,
    (Expr::UintLiteral(a), Expr::UintLiteral(b)) => a.value == b.value,
    (Expr::FloatLiteral(a), Expr::FloatLiteral(b)) => a.value == b.value,
    (Expr::HexLiteral(a), Expr::HexLiteral(b)) => a.value == b.value,
    (Expr::BinaryLiteral(a), Expr::BinaryLiteral(b)) => a.bytes == b.bytes,
    (Expr::CharLiteral(a), Expr::CharLiteral(b)) => a.value == b.value,
    (Expr::BoolLiteral(a), Expr::BoolLiteral(b)) => a.value == b.value,
    (Expr::StringLiteral(a), Expr::StringLiteral(b)) => {
      if a.parts.len() != b.parts.len() {
        return false;
      }
      a.parts.iter().zip(&b.parts).all(|(ap, bp)| match (ap, bp) {
        (StringPart::Text(at), StringPart::Text(bt)) => at.node == bt.node,
        (StringPart::EmbeddedValue(ae), StringPart::EmbeddedValue(be)) => {
          structurally_equal(ae, be)
        }
        _ => false,
      })
    }
    (Expr::ArrayLiteral(a), Expr::ArrayLiteral(b)) => {
      if a.elements.len() != b.elements.len() {
        return false;
      }
      if a.fill.is_some() != b.fill.is_some() {
        return false;
      }
      if a.fill_count.is_some() != b.fill_count.is_some() {
        return false;
      }
      let elements_eq = a
        .elements
        .iter()
        .zip(&b.elements)
        .all(|(ae, be)| structurally_equal(ae, be));
      let fill_eq = match (&a.fill, &b.fill) {
        (Some(av), Some(bv)) => structurally_equal(av, bv),
        _ => true,
      };
      let count_eq = match (&a.fill_count, &b.fill_count) {
        (Some(ac), Some(bc)) => structurally_equal(ac, bc),
        _ => true,
      };
      elements_eq && fill_eq && count_eq
    }
    (Expr::FnCallExpr(a), Expr::FnCallExpr(b)) => {
      a.target.node == b.target.node
        && a.arguments.len() == b.arguments.len()
        && a
          .arguments
          .iter()
          .zip(&b.arguments)
          .all(|(aa, ba)| structurally_equal(aa, ba))
    }
    (Expr::MemberAccess(a), Expr::MemberAccess(b)) => {
      structurally_equal(&a.object, &b.object) && a.member.node == b.member.node
    }
    (Expr::ArrayIndex(a), Expr::ArrayIndex(b)) => {
      structurally_equal(&a.array, &b.array)
        && a.indices.len() == b.indices.len()
        && a
          .indices
          .iter()
          .zip(&b.indices)
          .all(|(ai, bi)| structurally_equal(ai, bi))
    }
    (Expr::CompilerConst(a), Expr::CompilerConst(b)) => a.kind == b.kind,
    (Expr::Grouped(a), Expr::Grouped(b)) => structurally_equal(a, b),
    (Expr::HasValue(a), Expr::HasValue(b)) => structurally_equal(a, b),
    (Expr::HasNoValue(a), Expr::HasNoValue(b)) => structurally_equal(a, b),
    (Expr::NothingExpr, Expr::NothingExpr) => true,
    (Expr::HasErrors, Expr::HasErrors) => true,
    (Expr::LastError, Expr::LastError) => true,
    (Expr::TryPropagate(a), Expr::TryPropagate(b)) => structurally_equal(a, b),
    _ => false,
  }
}

/// Structurally compare two conditions for equality (ignoring locations).
/// Used to detect duplicate match arms.
fn conditions_structurally_equal(a: &Condition, b: &Condition) -> bool {
  a.negated == b.negated && structurally_equal(&a.expr, &b.expr)
}

/// Whether an expression is a valid `switch` literal pattern.
///
/// Accepts the scalar literals Lale can compare by value, plus grouped literals.
/// Strings with embedded values (`"x{v}"`) are rejected because they are not
/// compile-time constants.
fn is_switch_literal(expr: &Expr) -> bool {
  match expr {
    Expr::IntLiteral(_)
    | Expr::UintLiteral(_)
    | Expr::FloatLiteral(_)
    | Expr::HexLiteral(_)
    | Expr::BinaryLiteral(_)
    | Expr::CharLiteral(_)
    | Expr::BoolLiteral(_) => true,
    Expr::StringLiteral(sl) => sl.parts.iter().all(|p| matches!(p, StringPart::Text(_))),
    Expr::Grouped(inner) => is_switch_literal(inner),
    _ => false,
  }
}

/// Whether a type string names a floating-point scalar type.
fn is_float_scalar_type(ty: &str) -> bool {
  matches!(ty, "f16" | "f32" | "f64")
}

/// Whether `field_name` is a read-only descriptor field of `type_name`.
///
/// `text` and `binary` own the buffer their descriptor points at. Lale code may
/// read `ptr`, `bytes`, and `chars` — FFI needs the address and the length — but
/// assigning to them would let a program fabricate ownership of memory it does
/// not own. `private` is the wrong tool here, because it would also block reads
/// from other modules (LDP-0003 §4.2.16).
fn is_readonly_descriptor_field(type_name: &str, field_name: &str) -> bool {
  // Look through any reference/view wrapper: the descriptor belongs to the
  // target, and writing through a reference must not fabricate it either.
  let mut type_name = type_name.trim().trim_start_matches('%');
  while let Some(wrapper) = parse_reference_wrapper(type_name) {
    type_name = wrapper.target.trim().trim_start_matches('%');
  }
  match type_name {
    "text" => matches!(field_name, "ptr" | "bytes" | "chars"),
    "binary" => matches!(field_name, "ptr" | "bytes"),
    // A lexicon exposes only the read-only `.elements` count (LDP-0005 §2.2).
    _ if is_lexicon_type_str(type_name) => field_name == "elements",
    // An array's address, element count, rank, shape, and spare capacity are
    // facts about the buffer it owns; assigning them would fabricate a
    // descriptor (LDP-0003 §2.1.3, §4.2.16).
    _ if is_array_type_str(type_name) => matches!(
      field_name,
      "elements" | "dimensions" | "rank" | "ptr" | "capacity"
    ),
    _ => false,
  }
}

/// Produce a canonical key for a `switch` literal pattern, used for duplicate
/// detection. Numeric spellings are normalized by the scrutinee type so that
/// `0x1A` and `26` (or `3` and `3.0`) compare equal.
fn switch_case_key(expr: &Expr, scrutinee_type: &str) -> Option<String> {
  match expr {
    Expr::Grouped(inner) => switch_case_key(inner, scrutinee_type),
    Expr::BoolLiteral(l) => Some(format!("bool:{}", l.value)),
    Expr::CharLiteral(l) => Some(format!("char:{}", l.value as u32)),
    Expr::BinaryLiteral(l) => {
      let encoded: String = l.bytes.iter().map(|byte| format!("{:02X}", byte)).collect();
      Some(format!("bin:{encoded}"))
    }
    Expr::StringLiteral(l) => {
      let mut text = String::new();
      for part in &l.parts {
        match part {
          StringPart::Text(t) => text.push_str(&t.node),
          StringPart::EmbeddedValue(_) => return None,
        }
      }
      Some(format!("str:{}", text))
    }
    Expr::FloatLiteral(l) => Some(format!("float:{:016x}", l.value.to_bits())),
    Expr::IntLiteral(l) => {
      if is_float_scalar_type(scrutinee_type) {
        Some(format!("float:{:016x}", (l.value as f64).to_bits()))
      } else {
        Some(format!("int:{}", l.value))
      }
    }
    Expr::UintLiteral(l) => {
      if is_float_scalar_type(scrutinee_type) {
        Some(format!("float:{:016x}", (l.value as f64).to_bits()))
      } else {
        Some(format!("int:{}", l.value as i128))
      }
    }
    Expr::HexLiteral(l) => {
      let digits = l.value.trim_start_matches("0x").trim_start_matches("0X");
      match u64::from_str_radix(digits, 16) {
        Ok(parsed) => {
          if is_float_scalar_type(scrutinee_type) {
            Some(format!("float:{:016x}", (parsed as f64).to_bits()))
          } else {
            Some(format!("int:{}", parsed as i128))
          }
        }
        // Overflow means the literal is out of range for any Lale integer type.
        // Fall back to the raw spelling so identical oversized literals still
        // compare equal for duplicate detection.
        Err(_) => Some(format!("hex:{}", l.value)),
      }
    }
    _ => None,
  }
}

/// Structurally compare two TypeName values for equality (ignoring locations).
fn type_name_equal(a: &TypeName, b: &TypeName) -> bool {
  if a.base_type != b.base_type || a.optional_depth != b.optional_depth {
    return false;
  }
  match (
    &a.lexicon_key,
    &b.lexicon_key,
    &a.lexicon_value,
    &b.lexicon_value,
  ) {
    (Some(ak), Some(bk), Some(av), Some(bv))
      if !(type_name_equal(ak, bk) && type_name_equal(av, bv)) =>
    {
      return false;
    }
    (None, None, None, None) => {}
    _ => return false,
  }
  if a.array_dimensions.len() != b.array_dimensions.len() {
    return false;
  }
  a.array_dimensions
    .iter()
    .zip(&b.array_dimensions)
    .all(|(ad, bd)| structurally_equal(ad, bd))
}

/// Collect all structurally-equivalent forms of an expression for guard matching.
///
/// Conversion and Grouped wrappers are transparent for zero-checks:
/// `x as f64` is equivalent to `x`, and `(x)` is equivalent to `x`.
/// Returns a vec containing the expression itself plus all unwrapped forms.
fn divisor_equivalent_forms(expr: &Expr) -> Vec<&Expr> {
  let mut forms = vec![expr];
  let mut current = expr;
  loop {
    match current {
      Expr::Conversion(conv) => {
        current = &conv.operand;
        forms.push(current);
      }
      Expr::Grouped(inner) => {
        current = inner;
        forms.push(current);
      }
      _ => break,
    }
  }
  forms
}

/// Whether two expressions are structurally equal, ignoring `Conversion` and
/// `Grouped` wrappers (so a guard `end >= start` matches a subtraction written
/// `(end as u64) - (start as u64)`).
fn exprs_structurally_equivalent(a: &Expr, b: &Expr) -> bool {
  let a_forms = divisor_equivalent_forms(a);
  let b_forms = divisor_equivalent_forms(b);
  a_forms
    .iter()
    .any(|af| b_forms.iter().any(|bf| structurally_equal(af, bf)))
}

/// Extract the integer value from a literal expression, if it is one.
#[allow(clippy::manual_ok_err)] // the hex arm spells the `Option` out so the silent-error scanner does not flag `.ok()`
fn try_extract_constant_int(expr: &Expr) -> Option<i64> {
  match expr {
    Expr::IntLiteral(l) => Some(l.value),
    Expr::UintLiteral(u) => {
      if u.value <= i64::MAX as u64 {
        Some(u.value as i64)
      } else {
        None
      }
    }
    // Grammar-validated hex literal: the parse cannot fail here. `None` is the
    // documented “not a representable constant” result, not a silent fallback.
    Expr::HexLiteral(h) => match i64::from_str_radix(
      h.value.trim_start_matches("0x").trim_start_matches("0X"),
      16,
    ) {
      Ok(value) => Some(value),
      Err(_) => None,
    },
    Expr::Grouped(inner) => try_extract_constant_int(inner),
    Expr::Conversion(conv) => {
      if TypeInference::type_name_to_string(&conv.target_type) == "text" {
        None
      } else {
        try_extract_constant_int(&conv.operand)
      }
    }
    _ => None,
  }
}

/// Determine whether the comparison `expr OP constant` excludes zero from
/// the allowed range of `expr`, given that the comparison is known to be `polarity`.
///
/// Returns `Some(expr)` if zero is provably excluded (i.e., `expr ≠ 0`),
/// `None` otherwise (zero could occur).
fn compare_against_constant(
  expr: &Expr,
  constant: i64,
  op: &BinaryOp,
  polarity: bool,
) -> Option<Expr> {
  match (op, polarity) {
    // x > C (true): x ∈ [C+1, +∞]. Zero excluded if C+1 > 0, i.e. C >= 0.
    (BinaryOp::Gt, true) => (constant >= 0).then(|| expr.clone()),
    // x > C (false): x ∈ [-∞, C]. Zero excluded if C < 0, i.e. C <= -1.
    (BinaryOp::Gt, false) => (constant < 0).then(|| expr.clone()),
    // x >= C (true): x ∈ [C, +∞]. Zero excluded if C > 0.
    (BinaryOp::GtEq, true) => (constant > 0).then(|| expr.clone()),
    // x >= C (false): x ∈ [-∞, C-1]. Zero excluded if C-1 < 0, i.e. C <= 0.
    (BinaryOp::GtEq, false) => (constant <= 0).then(|| expr.clone()),
    // x < C (true): x ∈ [-∞, C-1]. Zero excluded if C <= 0.
    (BinaryOp::Lt, true) => (constant <= 0).then(|| expr.clone()),
    // x < C (false): x ∈ [C, +∞]. Zero excluded if C > 0.
    (BinaryOp::Lt, false) => (constant > 0).then(|| expr.clone()),
    // x <= C (true): x ∈ [-∞, C]. Zero excluded if C < 0.
    (BinaryOp::LtEq, true) => (constant < 0).then(|| expr.clone()),
    // x <= C (false): x ∈ [C+1, +∞]. Zero excluded if C >= 0.
    (BinaryOp::LtEq, false) => (constant >= 0).then(|| expr.clone()),
    // x == C (true): exactly one value. x ≠ 0 iff C ≠ 0.
    (BinaryOp::Eq, true) => (constant != 0).then(|| expr.clone()),
    // x == C (false): x ≠ C. x ≠ 0 is guaranteed iff C == 0.
    (BinaryOp::Eq, false) => (constant == 0).then(|| expr.clone()),
    // x != C (true): x ≠ C. x ≠ 0 is guaranteed iff C == 0.
    (BinaryOp::NotEq, true) => (constant == 0).then(|| expr.clone()),
    // x != C (false): x == C. x ≠ 0 iff C ≠ 0.
    (BinaryOp::NotEq, false) => (constant != 0).then(|| expr.clone()),
    _ => None,
  }
}

/// Extract a set of expressions proven non-zero from a condition expression.
///
/// `polarity` indicates whether the condition is known to be true or false.
fn extract_facts(expr: &Expr, polarity: bool) -> Vec<Expr> {
  match expr {
    Expr::Binary(bin) => extract_facts_from_binary(bin, polarity),
    Expr::Unary(un) if matches!(un.operator, UnaryOp::Not) => extract_facts(&un.operand, !polarity),
    Expr::Grouped(inner) => extract_facts(inner, polarity),
    _ => Vec::new(),
  }
}

/// Extract non-zero facts from a binary boolean expression, given its truth polarity.
fn extract_facts_from_binary(bin: &BinaryExpr, polarity: bool) -> Vec<Expr> {
  match bin.operator {
    BinaryOp::And => {
      if polarity {
        let mut facts = extract_facts(&bin.left, true);
        facts.extend(extract_facts(&bin.right, true));
        facts
      } else {
        Vec::new()
      }
    }
    BinaryOp::Or => {
      if !polarity {
        let mut facts = extract_facts(&bin.left, false);
        facts.extend(extract_facts(&bin.right, false));
        facts
      } else {
        Vec::new()
      }
    }
    BinaryOp::Eq
    | BinaryOp::NotEq
    | BinaryOp::Gt
    | BinaryOp::GtEq
    | BinaryOp::Lt
    | BinaryOp::LtEq => {
      // expr OP constant
      if let Some(c) = try_extract_constant_int(&bin.right) {
        compare_against_constant(&bin.left, c, &bin.operator, polarity)
          .into_iter()
          .collect()
      }
      // constant OP expr (swap)
      else if let Some(c) = try_extract_constant_int(&bin.left) {
        let swapped_op = match bin.operator {
          BinaryOp::Gt => BinaryOp::Lt,
          BinaryOp::GtEq => BinaryOp::LtEq,
          BinaryOp::Lt => BinaryOp::Gt,
          BinaryOp::LtEq => BinaryOp::GtEq,
          other => other,
        };
        compare_against_constant(&bin.right, c, &swapped_op, polarity)
          .into_iter()
          .collect()
      } else {
        Vec::new()
      }
    }
    _ => Vec::new(),
  }
}

/// Extract pairwise ordering facts (`left >= right`) from a condition, given its
/// truth polarity. Unlike the non-zero facts above, an ordering fact can hold
/// when neither operand is a constant (e.g. `end >= start`).
fn extract_ordering_facts(expr: &Expr, polarity: bool) -> Vec<(Expr, Expr)> {
  match expr {
    Expr::Binary(bin) => extract_ordering_facts_from_binary(bin, polarity),
    Expr::Unary(un) if matches!(un.operator, UnaryOp::Not) => {
      extract_ordering_facts(&un.operand, !polarity)
    }
    Expr::Grouped(inner) => extract_ordering_facts(inner, polarity),
    _ => Vec::new(),
  }
}

/// Which pair a comparison orders `>=`, given its truth polarity.
/// `Some(true)` → `left >= right`; `Some(false)` → `right >= left`; `None` → not
/// an ordering comparison.
fn ordering_direction(op: &BinaryOp, polarity: bool) -> Option<bool> {
  match op {
    BinaryOp::GtEq | BinaryOp::Gt => Some(polarity),
    BinaryOp::LtEq | BinaryOp::Lt => Some(!polarity),
    _ => None,
  }
}

fn extract_ordering_facts_from_binary(bin: &BinaryExpr, polarity: bool) -> Vec<(Expr, Expr)> {
  match bin.operator {
    BinaryOp::And => {
      if polarity {
        let mut facts = extract_ordering_facts(&bin.left, true);
        facts.extend(extract_ordering_facts(&bin.right, true));
        facts
      } else {
        Vec::new()
      }
    }
    BinaryOp::Or => {
      if !polarity {
        let mut facts = extract_ordering_facts(&bin.left, false);
        facts.extend(extract_ordering_facts(&bin.right, false));
        facts
      } else {
        Vec::new()
      }
    }
    BinaryOp::Gt | BinaryOp::GtEq | BinaryOp::Lt | BinaryOp::LtEq => {
      match ordering_direction(&bin.operator, polarity) {
        Some(true) => vec![((*bin.left).clone(), (*bin.right).clone())],
        Some(false) => vec![((*bin.right).clone(), (*bin.left).clone())],
        None => Vec::new(),
      }
    }
    _ => Vec::new(),
  }
}

/// A `var` definition captured while visiting one branch of a control-flow
/// construct. Used to compute definite assignment across branches.
#[derive(Debug, Clone)]
struct BranchVarDef {
  ty: String,
  unit: Option<String>,
  location: SourceLocation,
}

/// The set of `var` definitions made in a single branch of a control-flow
/// construct.
#[derive(Debug, Default)]
struct BranchDefs {
  vars: std::collections::HashMap<String, BranchVarDef>,
}

/// Semantic analyzer that builds symbol tables and detects undefined variables.
///
/// Lale has two scope levels: global and function-local. Variables defined
/// at the top level are in the global scope. Function parameters and local
/// variables are in the function scope, which also has access to globals.
///
/// # Scope Restrictions
///
/// - **Function Definitions**: Can only be defined at global scope
/// - **Type Definitions**: Can only be defined at global scope
/// - **Variables**: Can be defined in both global and function scopes
pub struct SemanticAnalyzer<'a> {
  symbols: &'a mut SqliteSymbolManager,
  errors: Vec<SemanticError>,
  warnings: Vec<SemanticError>,
  /// Expected return unit for the current function (for return statement checking)
  current_return_unit: Option<ExprUnit>,
  /// Expected return type for the current function (for return statement checking)
  current_return_type: Option<String>,
  /// Compiler options (backend selection, etc.)
  options: CompilerOptions,
  /// Track used variables/functions to detect unused declarations
  /// Maps symbol name -> true if used anywhere (name-based tracking)
  used_symbols: std::collections::HashSet<String>,
  /// Track used symbol locations for more accurate checking
  /// Maps "line:col" (definition location) -> true if this specific symbol was used
  used_symbol_locations: std::collections::HashSet<String>, // "line:col" format
  /// Track unused symbol locations (for display purposes)
  /// Maps "line:col" (definition location) -> true if this specific symbol was determined to be unused
  unused_symbol_locations: std::collections::HashSet<String>, // "line:col" format
  /// Track defined variables/functions for unused detection (current scope only)
  defined_symbols: std::collections::HashMap<String, (SourceLocation, bool)>, // (location, is_function)
  /// Track which symbols were defined in the current scope
  scope_symbols: Vec<String>,
  /// Track all defined symbols including those from exited scopes (for display only)
  /// Key: "location_line:location_col" for uniqueness across scopes
  all_defined_symbols: std::collections::HashMap<String, (String, SourceLocation, bool)>, // (name, location, is_function)
  /// Module resolver for cross-module symbol resolution.
  module_resolver: Option<Rc<RefCell<ModuleResolver>>>,
  /// Path of the current module being analyzed.
  current_module_path: Option<PathBuf>,
  /// Path of the main/root file being analyzed (for relative path calculation).
  root_file_path: Option<PathBuf>,
  /// Host platform facts used by the compiler constants.
  platform: Platform,
  /// Current type context for assignment checking (used for literal type inference)
  current_assignment_type: Option<String>,
  /// Declared unit context for the expression being checked (a declaration
  /// annotation or a lexicon assignment target). Lexicon literal entry units
  /// are checked against it so every entry carries the declared unit, not only
  /// the first (LDP-0005 §2, criterion 20).
  current_assignment_unit: Option<ExprUnit>,
  /// T? variables defined in the current function scope (name → definition location).
  /// Used to detect unchecked optional values — variables of type T? that are never
  /// tested with `has value` / `has no value` before leaving scope.
  optional_vars_in_scope: std::collections::HashMap<String, SourceLocation>,
  /// T? variables that have been checked with `has value` / `has no value`.
  /// Subset of optional_vars_in_scope.
  checked_optional_vars: std::collections::HashSet<String>,
  /// Stack of fact frames for division-by-zero guard analysis.
  /// Each frame is a set of expressions proven non-zero by surrounding guard conditions.
  /// Pushed when entering a guarded branch, popped when leaving.
  /// The union of all frames represents current known non-zero expressions.
  div_zero_guard_stack: Vec<Vec<Expr>>,
  /// Ordering facts (`left >= right`) proven by enclosing guards, used for
  /// unsigned-subtraction underflow detection.
  ordering_guard_stack: Vec<Vec<(Expr, Expr)>>,
  /// Variables bound in branch arms that are NOT accessible after end branch.
  /// Maps variable name to the first arm location where it was bound.
  /// Checked in visit_identifier — if a variable is in this set, it's only
  /// accessible inside a branch arm, not after end branch.
  branch_only_vars: std::collections::HashMap<String, SourceLocation>,
  /// Stack of open branch frames (innermost last). `visit_var_def` records a
  /// `var` definition into the top frame; each control-flow construct pops its
  /// branches and computes the definite-assignment join.
  branch_def_stack: Vec<BranchDefs>,
  /// Stack of "sibling-defined" name sets, one per open construct. When a branch
  /// is visited, a same-named `var` definition is treated as a sibling join
  /// (allowed) rather than a duplicate. After each branch, the branch's defined
  /// names are added to the top set so later sibling branches see them.
  sibling_defined_stack: Vec<std::collections::HashSet<String>>,
  /// Pointer variables in the current function scope known to point at a local
  /// variable (pointer name → pointed-to local name). Extends the escape rule to
  /// `var p = pointer to x; return p` / `global = p`.
  local_pointer_vars: std::collections::HashMap<String, String>,
  /// True while visiting the body of an `on exit` statement. Prevents
  /// `visit_release` from treating an `on exit release` as an immediate release.
  in_on_exit_body: bool,
  /// True while visiting the body of a `test case`. Used to reject nested
  /// `test suite` / `test case` blocks.
  in_test_case: bool,
  /// Names of test suites already seen in this program (for duplicate detection).
  seen_test_suite_names: std::collections::HashSet<String>,
  /// Name of the suite whose cases are currently being visited (for scope keys).
  current_suite_name: Option<String>,
  /// Function-local variables whose value owns heap buffers, so a `return` of
  /// one moves those buffers to the caller (LDP-0003 §3.1.2). Parameters and
  /// globals are never move sources, so they are not recorded here.
  local_owned_vars: std::collections::HashMap<String, SourceLocation>,
  /// Roots `xs` of live references (`ref to xs`) in the current function. A
  /// frozen root may not be reassigned as a whole, because the reference holds
  /// a copy of the descriptor that would go stale (LDP-0003 §3.1.4, §8.1.2).
  /// Element writes stay allowed; `grow` / `shrink` reuse this mark in 4b.
  frozen_roots: std::collections::HashMap<String, SourceLocation>,
  /// Sub-objects (`p.name`, `xs[2]`, `rows[1]`) that live references point at in
  /// the current function. Overwriting such a sub-object would leave the
  /// reference dangling, so it is an element-level freeze (LDP-0003 §3.1.4,
  /// §8.1.2). The whole-variable case lives in `frozen_roots`.
  frozen_paths: Vec<StoragePath>,
  /// Lexicon traversals currently being analyzed (LDP-0005 §3.5). Each records
  /// the traversed variable's root name and the traversal header location, so a
  /// direct structural mutation inside the body can name both sites.
  active_traversals: Vec<ActiveTraversal>,
  /// Lexicon mutations whose receiver is frozen while their operands are
  /// evaluated (LDP-0005 §2.2.1, criteria 9 and 51). A call visited while a
  /// context is active is rejected when its summary could replace a frozen
  /// path.
  active_receiver_freezes: Vec<ActiveReceiverFreeze>,
  /// Writes into long-lived storage (module globals and suite variables) seen so
  /// far in this module. They are checked after the module is fully visited,
  /// because a write may sit in a function visited after the borrow
  /// (LDP-0003 §3.1.4, §8.1.2).
  shared_mutations: Vec<SharedMutation>,
  /// `ref to` origins that name long-lived storage. Each is checked once the
  /// module's mutation set is complete; a borrow of a mutable global is a
  /// compile error.
  shared_borrows: Vec<SharedBorrow>,
  /// Function-local variables currently eligible for the count-never-changes
  /// stack lowering (LDP-0003 §6.1.3). Cleared for a variable as soon as a
  /// resize, whole-variable write, or escaping use is seen. Mirrors the
  /// `variables.stack_lowerable` column, which is what IR generation reads.
  stack_lowerable_names: std::collections::HashSet<String>,
  /// Moved-from and reachability state along the current linear path.
  flow: FlowState,
  /// Entry state of the branch currently being visited (one per `begin_branch`).
  flow_entry_stack: Vec<FlowState>,
  /// Exit states of the branches of each open control-flow construct (innermost
  /// last). `end_branch` records one per branch; the construct's join consumes
  /// them.
  flow_exits_stack: Vec<Vec<FlowState>>,
  /// Fields declared `inline` in a `type` definition, keyed by the enclosing
  /// type's name, with the declared extents (outermost first). An inline field
  /// reads as a `ref of ND array of T` over its own bytes (LDP-0003 §3.2.2).
  inline_array_fields:
    std::collections::HashMap<String, std::collections::HashMap<String, Vec<u64>>>,
  /// Declared extents of array variables, whose shape the element-wise array
  /// operators check statically (LDP-0003 §3.7). `Some(extents)` means every
  /// extent folded to a compile-time constant; `None` records that the name
  /// denotes an array whose shape is *not* statically known here (a shadowing
  /// declaration, or a later whole-variable write, a `grow`, or a `shrink`).
  /// A name that is absent from the map is never an array operand.
  array_var_extents: std::collections::HashMap<String, Option<Vec<u64>>>,
  /// IR function names defined in this module, with the source name and whether
  /// the definition is a C-ABI export. A C-ABI export keeps its plain name, and
  /// the IR has one flat name space, so it may not collide with another
  /// function's IR name (LDP-0003 §3.3).
  defined_ir_names: std::collections::HashMap<String, (String, bool)>,
  /// Module-level array variables whose own initialiser is a compile-time
  /// constant (LDP-0003 §2.1.6). A later global may seed its value from one.
  constant_array_globals: std::collections::HashSet<String>,
  /// Seed copies awaiting the whole-module mutation check.
  pending_seed_initializers: Vec<PendingArraySeed>,
  /// Element, field, and `size of` reads of constant array globals awaiting the
  /// whole-module mutation check (LDP-0003 §2.1.6).
  pending_constant_reads: Vec<PendingConstantRead>,
  /// Optional aggregate globals whose own initialiser is a compile-time
  /// constant, so `value of` over them can fold to that payload (LDP-0003
  /// §2.1.6).
  constant_optional_aggregates: std::collections::HashSet<String>,
  /// Module-level array names written or aliased anywhere in the program. A
  /// seed with a mutated name is not a compile-time constant.
  mutated_array_globals: std::collections::HashSet<String>,
  /// Nesting depth of the `loop` bodies being visited. A `var` declared inside a
  /// loop is re-initialised on every iteration, so its initialiser's constant is
  /// not its value at a use site (LDP-0003 §2.1.6).
  loop_depth: usize,
  /// True while visiting the root expression of a slot or of a `write`,
  /// `write inline`, or `debug` value. A format clause without `as text` is
  /// accepted only at these roots (LDP-0014).
  format_root_allowed: bool,
  /// True while visiting a `debug` operand (including its template slots), so
  /// pointer-bearing values are permitted (LDP-0014).
  debug_context: bool,
  /// True while visiting the expression inside a text-literal slot; a nested
  /// string literal with its own slot is rejected (LDP-0014).
  in_slot: bool,
}

/// Moved-from and reachability state along one linear path (LDP-0003 §3.1.2).
///
/// A variable whose owned buffer has been transferred (a `return` of a local)
/// is *moved-from*: reading it is a compile error until it is reinitialised.
/// `terminated` records that the path has already left the function, which is
/// what lets conditional moves join correctly: a branch that returns does not
/// constrain the state after the construct.
///
/// `nonempty_lexicons` holds the local lexicon variables currently known to
/// hold at least one entry (initialized from a non-empty literal and not
/// mutated since). The traversal definite-initialization rule uses this proof
/// (LDP-0005 criterion 30); because it is part of the flow state it joins
/// across branches by intersection, so a proof established in only one branch
/// does not survive the construct.
#[derive(Debug, Clone, Default)]
struct FlowState {
  moved: std::collections::HashSet<String>,
  terminated: bool,
  nonempty_lexicons: std::collections::HashSet<String>,
  /// The storage origin of each reference-typed binding along the current
  /// linear path (LDP-0013 §3.1.4, LDP-0005 rev 38). A known origin is a
  /// concrete storage path; a reference parameter or an unknown reference
  /// keeps its root identity; anything else is `Unknown`. Branch joins keep a
  /// binding only when every live path agrees, so a conflicting rebinding
  /// becomes `Unknown` (conservative).
  reference_origins: std::collections::HashMap<String, ReferenceOrigin>,
  /// Pointer variables still holding an unreleased `allocate()` on the current
  /// linear path (name → allocation site). A variable is removed when `release`
  /// or `on exit release` covers it, or when a new `allocate()` replaces it.
  /// Branch joins take the union, because a path that still holds an
  /// allocation at the join can leak.
  pending_allocations: std::collections::HashMap<String, SourceLocation>,
  /// Pointer variables released on the current linear path, explicitly or via
  /// `on exit release`. Used for double-release detection. Branch joins take the
  /// union over live paths: a release on any reachable path makes a later
  /// release a potential double release.
  released: std::collections::HashSet<String>,
  /// Pointer variables explicitly released via `release` on the current linear
  /// path (not `on exit release`). Used for use-after-release detection: an
  /// `on exit release` leaves the pointer live until scope exit. Branch joins
  /// take the union over live paths, so a dereference after a join warns when
  /// any reachable path released the pointer.
  explicitly_released: std::collections::HashSet<String>,
}

/// What a target path visits while walking its declared type through possible
/// reference wrappers (assignment/compound/resize checks).
#[derive(Debug, Clone, Default)]
struct PathWalk {
  declared_root_type: Option<String>,
  final_type: Option<String>,
  /// Type of the aggregate whose field is the final target segment, when the
  /// target ends in a field access (used for descriptor read-only checks).
  owner_type_before_last_field: Option<String>,
  /// A write through a `readonly ref` holder was seen somewhere in the path.
  readonly_deref: bool,
  /// An optional reference target was projected through (`ref of T?`).
  optional_ref_deref: bool,
  /// A count-carrying reference was dereferenced while selecting the target.
  count_carrying_ref_deref: bool,
  /// Any reference wrapper was dereferenced.
  dereferenced_reference: bool,
}

/// Where a reference-typed binding points, as far as the analyzer can prove.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ReferenceOrigin {
  /// A concrete storage path (`var r = ref to origin`).
  Path(StoragePath),
  /// An unknown origin whose identity follows a specific reference parameter
  /// (or an alias copied from one). Distinct roots stay distinct; copies keep
  /// the same identity.
  UnknownRoot(String),
  /// An unknown origin that cannot be tied to one root (for example a
  /// reference read out of a struct field).
  Unknown,
}

/// A `var copy as array of T = seed` declaration whose fold depends on `seed`
/// never being written or aliased anywhere in the module (LDP-0003 §2.1.6).
///
/// The mutation set is only complete after the whole program has been visited —
/// a write may sit in a function declared later — so the check is deferred to
/// the end of `visit_program`.
struct PendingArraySeed {
  /// The declaration being checked.
  target: String,
  /// The constant array global it copies.
  seed: String,
  /// Where to report a rejection.
  location: SourceLocation,
}

/// A read out of a constant array global — `xs[2]`, `rows[1].total`, or
/// `size of xs` — whose fold depends on the global never being written,
/// resized, or aliased anywhere in the module (LDP-0003 §2.1.6).
///
/// Like a seed copy, the read is a compile-time fact only if the array's value
/// or shape is fixed for the whole program, so the check is deferred to the end
/// of `visit_program`.
struct PendingConstantRead {
  /// The global the read is rooted at.
  base: String,
  /// Where to report a rejection.
  location: SourceLocation,
  /// What the read needs from the binding.
  kind: ConstantReadKind,
}

/// What a deferred constant read needs from its binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConstantReadKind {
  /// An element, field, or `size of` read: the array's value and shape, which
  /// the array mutation set already tracks.
  Array,
  /// `value of o` where the payload is a scalar, `text`, or `binary`: the
  /// binding must also carry a tracked value (an absent optional aborts at run
  /// time, so it is not a value).
  OptionalScalarPayload,
  /// `value of o` where the payload is an array or a struct/enum: the binding's
  /// own initialiser must be structurally constant, which is what lets the IR
  /// folder return the payload's static constant.
  OptionalAggregatePayload,
}

/// One step of a read out of a constant array global: a 1-based index, or a
/// struct field name.
#[derive(Debug, Clone)]
enum ConstantReadStep {
  Index(u64),
  Field(String),
}

/// How `value of <optional>` folds, by the payload's declared type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OptionalPayloadKind {
  /// Not foldable: a pointer, a vector, or a type with no constant spelling.
  Unsupported,
  /// A scalar, `text`, or `binary` payload folds from the tracked value.
  Scalar,
  /// An array or struct/enum payload folds from the binding's static constant.
  Aggregate,
}

/// A leaf value category used for static format-modifier applicability
/// (LDP-0014). Composite, optional, reference, array, and lexicon types are
/// walked down to their embedded leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FormatLeaf {
  SignedInt,
  UnsignedInt,
  Float,
  Bool,
  Char,
  Byte,
  Text,
  Binary,
  Pointer,
  Unsupported,
}

/// Display name of a format kind for diagnostics.
fn format_kind_name(kind: crate::ast::FormatKind) -> &'static str {
  match kind {
    crate::ast::FormatKind::Decimal => "decimal",
    crate::ast::FormatKind::Hexadecimal => "hexadecimal",
    crate::ast::FormatKind::Octal => "octal",
    crate::ast::FormatKind::Binary => "binary",
    crate::ast::FormatKind::Scientific => "scientific",
  }
}

/// Whether a modifier or format kind applies to at least one reachable leaf.
///
/// Width, alignment, and `padding spaces` apply to every formattable value.
/// The remaining rules follow the type/modifier matrix of LDP-0014.
fn format_modifier_applies(kind: &crate::ast::FormatModifierKind, leaves: &[FormatLeaf]) -> bool {
  use crate::ast::{FormatKind, FormatModifierKind};
  let any_formattable = leaves.iter().any(|leaf| *leaf != FormatLeaf::Unsupported);
  let any_numeric = leaves.iter().any(|leaf| {
    matches!(
      leaf,
      FormatLeaf::SignedInt | FormatLeaf::UnsignedInt | FormatLeaf::Float
    )
  });
  match kind {
    FormatModifierKind::Width(_) | FormatModifierKind::Alignment(_) => any_formattable,
    FormatModifierKind::Padding(crate::ast::PaddingMode::Spaces) => any_formattable,
    FormatModifierKind::Padding(crate::ast::PaddingMode::Zeros) => any_numeric,
    FormatModifierKind::Sign(_) => leaves
      .iter()
      .any(|leaf| matches!(leaf, FormatLeaf::SignedInt | FormatLeaf::Float)),
    FormatModifierKind::Places(_) | FormatModifierKind::Significant(_) => {
      leaves.contains(&FormatLeaf::Float)
    }
    FormatModifierKind::Limit(_) => leaves
      .iter()
      .any(|leaf| matches!(leaf, FormatLeaf::Text | FormatLeaf::Binary)),
    FormatModifierKind::Group(_) => leaves.iter().any(|leaf| {
      matches!(
        leaf,
        FormatLeaf::SignedInt | FormatLeaf::UnsignedInt | FormatLeaf::Float | FormatLeaf::Binary
      )
    }),
    FormatModifierKind::Summary => leaves.contains(&FormatLeaf::Binary),
    FormatModifierKind::Kind(FormatKind::Decimal) => any_numeric,
    FormatModifierKind::Kind(FormatKind::Hexadecimal)
    | FormatModifierKind::Kind(FormatKind::Octal)
    | FormatModifierKind::Kind(FormatKind::Binary) => leaves
      .iter()
      .any(|leaf| matches!(leaf, FormatLeaf::SignedInt | FormatLeaf::UnsignedInt)),
    FormatModifierKind::Kind(FormatKind::Scientific) => leaves.contains(&FormatLeaf::Float),
  }
}

/// A traversal header currently enclosing the statement being analyzed.
#[derive(Clone)]
struct ActiveTraversal {
  /// Storage paths that identify the traversed lexicon and its containing
  /// storage (reference variable, origin, containing array).
  paths: Vec<StoragePath>,
  /// Display name of the traversed receiver, for the diagnostic.
  display: String,
  /// The lexicon type being traversed (through any reference wrapper).
  lexicon_type: String,
  /// True when the receiver is a reference whose origin is not statically
  /// known (a reference parameter or an unknown reference variable).
  unknown_origin: bool,
  /// Unknown reference-root identities that denote the traversed receiver
  /// (e.g. a reference parameter and copies of it).
  unknown_identities: Vec<String>,
  /// Location of the `loop over` header, for the diagnostic.
  location: SourceLocation,
}

impl ActiveTraversal {
  /// Root name used in diagnostics (`lex`, `arr`, `r`).
  fn root(&self) -> &str {
    self
      .paths
      .first()
      .map(|path| path.root.as_str())
      .unwrap_or(self.display.as_str())
  }
}

/// A lexicon mutation whose receiver is frozen while its key/value operands are
/// evaluated (LDP-0005 §2.2.1, criteria 9 and 51).
#[derive(Debug, Clone)]
struct ActiveReceiverFreeze {
  /// The operation name for diagnostics: `"lexicon assignment"` or
  /// `"lexicon removal"`.
  operation: &'static str,
  /// Where the mutation statement is, so a violation names the operation.
  location: SourceLocation,
  /// Frozen storage paths. A replacement write that overwrites any of them
  /// while the context is active is a freeze violation.
  paths: Vec<FrozenReceiverPath>,
  /// Unknown reference origins that conservatively freeze any slot of the
  /// same target type (LDP-0005 rev 38, criterion 46/51).
  unknown_origins: Vec<UnknownFrozenOrigin>,
}

/// One frozen path of a mutation receiver, with its diagnostic label.
#[derive(Debug, Clone)]
struct FrozenReceiverPath {
  path: StoragePath,
  /// For diagnostics: `"receiver 'lex'"`, `"outer array 'arr'"`, or
  /// `"captured element 'arr[i]'"`.
  label: String,
  /// Declared type of the frozen storage (for same-target-type aliasing).
  target_type: Option<String>,
}

/// One unknown-origin reference receiver: a replacement of any slot of this
/// target type could replace the frozen origin slot.
#[derive(Debug, Clone)]
struct UnknownFrozenOrigin {
  target_type: String,
  /// Diagnostic label, e.g. `"origin storage slot of receiver 'r'"`.
  label: String,
}

/// The receiver path of a lexicon mutation, decomposed for freezing.
struct ReceiverPaths {
  /// The full path of the receiver object (the captured element for a
  /// compound receiver).
  full: StoragePath,
  /// The array paths that must be frozen from the start of receiver
  /// evaluation for a compound receiver (one per index selection). Empty for
  /// a simple receiver.
  arrays: Vec<(StoragePath, String)>,
  /// Source spelling of the full receiver expression.
  display: String,
}

impl ReceiverPaths {
  /// Decompose a mutation receiver expression. Returns `None` when the receiver
  /// is not a stored path (a temporary or a read expression, which other checks
  /// reject).
  fn of_expr(expr: &Expr) -> Option<Self> {
    match expr {
      Expr::Identifier(id) => Some(Self {
        full: StoragePath {
          root: id.name().to_string(),
          steps: Vec::new(),
        },
        arrays: Vec::new(),
        display: id.name().to_string(),
      }),
      Expr::Grouped(inner) => Self::of_expr(inner),
      Expr::Conversion(conv) => Self::of_expr(&conv.operand),
      Expr::Unary(un) if matches!(un.operator, UnaryOp::RefTo) => Self::of_expr(&un.operand),
      Expr::MemberAccess(member) => {
        let mut base = Self::of_expr(&member.object)?;
        base
          .full
          .steps
          .push(PathStep::Field(member.member.node.clone()));
        base.display = format!("{}.{}", base.display, member.member.node);
        Some(base)
      }
      Expr::ArrayIndex(index) => {
        let mut base = Self::of_expr(&index.array)?;
        for subscript in &index.indices {
          // The array designated before this and every earlier index must stay
          // stable while the index is evaluated (LDP-0005 §2.2.1).
          base.arrays.push((base.full.clone(), base.display.clone()));
          base
            .full
            .steps
            .push(PathStep::Index(constant_index_value(subscript)));
          base.display = format!(
            "{}[{}]",
            base.display,
            ExpressionAnalyzer::expr_to_string(subscript)
          );
        }
        Some(base)
      }
      _ => None,
    }
  }
}

/// The compile-time value of an index expression, when it has one.
fn constant_index_value(expr: &Expr) -> Option<u64> {
  match expr {
    Expr::UintLiteral(lit) => Some(lit.value),
    Expr::IntLiteral(lit) if lit.value >= 0 => Some(lit.value as u64),
    Expr::Grouped(inner) => constant_index_value(inner),
    _ => None,
  }
}

/// A write into long-lived storage: a module global or a suite variable
/// (LDP-0003 §3.1.4, §8.1.2).
#[derive(Debug, Clone)]
struct SharedMutation {
  /// Which long-lived storage the write targets.
  storage: SharedStorageId,
  /// The written path (through resolved reference aliases).
  path: StoragePath,
  /// Where the write is, so the diagnostic can point at it.
  location: SourceLocation,
}

/// A `ref to` whose root is long-lived storage. Checked after the module is
/// fully visited, when every write in it is known.
#[derive(Debug, Clone)]
struct SharedBorrow {
  /// Which long-lived storage the reference points into.
  storage: SharedStorageId,
  /// The referenced path (resolved through reference aliases).
  path: StoragePath,
  /// The origin as the source wrote it (`g`, `g[2]`, `math.values`), for the
  /// diagnostic.
  display: String,
  /// The origin's linkage, captured where the name resolves in the right scope.
  /// A `ref to` an exported or imported global is rejected outright.
  linkage: Linkage,
  /// Where the borrow is, so the diagnostic is reported there.
  location: SourceLocation,
}

impl<'a> SemanticAnalyzer<'a> {
  /// Initialize analyzer with shared symbol manager and specific compiler options.
  pub fn with_mut_manager(symbols: &'a mut SqliteSymbolManager, options: CompilerOptions) -> Self {
    let platform = detect_platform();

    SemanticAnalyzer {
      symbols,
      errors: Vec::new(),
      warnings: Vec::new(),
      current_return_unit: None,
      current_return_type: None,
      options,
      used_symbols: std::collections::HashSet::new(),
      used_symbol_locations: std::collections::HashSet::new(),
      unused_symbol_locations: std::collections::HashSet::new(),
      defined_symbols: std::collections::HashMap::new(),
      scope_symbols: Vec::new(),
      all_defined_symbols: std::collections::HashMap::new(),
      module_resolver: None,
      current_module_path: None,
      root_file_path: None,
      platform,
      current_assignment_type: None,
      current_assignment_unit: None,
      optional_vars_in_scope: std::collections::HashMap::new(),
      checked_optional_vars: std::collections::HashSet::new(),
      div_zero_guard_stack: Vec::new(),
      ordering_guard_stack: Vec::new(),
      branch_only_vars: std::collections::HashMap::new(),
      branch_def_stack: Vec::new(),
      sibling_defined_stack: Vec::new(),
      local_pointer_vars: std::collections::HashMap::new(),
      in_on_exit_body: false,
      in_test_case: false,
      seen_test_suite_names: std::collections::HashSet::new(),
      current_suite_name: None,
      local_owned_vars: std::collections::HashMap::new(),
      frozen_roots: std::collections::HashMap::new(),
      frozen_paths: Vec::new(),
      active_traversals: Vec::new(),
      active_receiver_freezes: Vec::new(),
      shared_mutations: Vec::new(),
      shared_borrows: Vec::new(),
      stack_lowerable_names: std::collections::HashSet::new(),
      flow: FlowState::default(),
      flow_entry_stack: Vec::new(),
      flow_exits_stack: Vec::new(),
      inline_array_fields: std::collections::HashMap::new(),
      array_var_extents: std::collections::HashMap::new(),
      defined_ir_names: std::collections::HashMap::new(),
      constant_array_globals: std::collections::HashSet::new(),
      pending_seed_initializers: Vec::new(),
      pending_constant_reads: Vec::new(),
      constant_optional_aggregates: std::collections::HashSet::new(),
      mutated_array_globals: std::collections::HashSet::new(),
      loop_depth: 0,
      format_root_allowed: false,
      debug_context: false,
      in_slot: false,
    }
  }

  /// Set the module resolver for cross-module symbol resolution.
  pub fn set_resolver(&mut self, resolver: Rc<RefCell<ModuleResolver>>) {
    self.module_resolver = Some(resolver);
  }

  /// Set the root/main file path for relative path calculation.
  pub fn set_root_file_path(&mut self, path: PathBuf) {
    self.root_file_path = Some(path.clone());
    self.symbols.set_root_file_path(path);
  }

  /// Set the current module path for resolution.
  pub fn set_current_module_path(&mut self, path: PathBuf) {
    // Use just the filename for module display, not the full path
    let path_str = path
      .file_name()
      .map(|f| f.to_string_lossy().to_string())
      .unwrap_or_else(|| path.to_string_lossy().to_string());
    self.symbols.set_module_path(path_str.clone());

    // Also register the module in the database (required for FOREIGN KEY constraints)
    // Use empty string for base_dir since we're using relative paths
    self.symbols.register_module(&path_str, "");

    self.current_module_path = Some(path);
  }

  /// Returns the selected backend.
  pub fn backend(&self) -> Backend {
    self.options.backend
  }

  /// Returns all collected semantic errors.
  pub fn get_errors(&self) -> &[SemanticError] {
    &self.errors
  }

  /// Returns all collected semantic warnings.
  pub fn get_warnings(&self) -> &[SemanticError] {
    &self.warnings
  }

  /// Returns true if debug mode is active (default).
  pub fn is_debug(&self) -> bool {
    self.options.is_debug
  }

  /// Returns true if integer overflow should trap (default). Mirrors the
  /// `--unchecked_overflow` compiler flag, and is used by typed constant
  /// folding so the folded value matches the interpreter's runtime semantics.
  pub fn checked_overflow(&self) -> bool {
    self.options.checked_overflow
  }

  /// Returns true if no errors were detected.
  pub fn is_valid(&self) -> bool {
    self.errors.is_empty()
  }

  /// Returns all symbol tables (global + function scopes).
  pub fn get_all_symbol_tables(&self) -> HashMap<VarScope, SymbolTable> {
    self
      .symbols
      .get_all_symbol_tables()
      .unwrap_or_else(|e| ice!("get_all_symbol_tables failed: {}", e))
  }

  /// Returns the symbol table for a specific scope.
  pub fn get_symbol_table(&self, scope: VarScope) -> SymbolTable {
    self.symbols.get_symbol_table(scope)
  }

  /// Returns all defined symbols including from exited scopes (for unused detection display).
  pub fn get_defined_symbols(
    &self,
  ) -> &std::collections::HashMap<String, (String, SourceLocation, bool)> {
    &self.all_defined_symbols
  }

  /// Returns all used symbols (for unused detection display).
  pub fn get_used_symbols(&self) -> &std::collections::HashSet<String> {
    &self.used_symbols
  }

  /// Returns all used symbol locations (for more accurate display).
  pub fn get_used_symbol_locations(&self) -> &std::collections::HashSet<String> {
    &self.used_symbol_locations
  }

  /// Returns all unused symbol locations (for more accurate display).
  pub fn get_unused_symbol_locations(&self) -> &std::collections::HashSet<String> {
    &self.unused_symbol_locations
  }

  /// Look up the type of a variable from the symbol table.
  /// Returns the rendered type string (e.g., "i32", "array of f64").
  pub fn lookup_var_type(&self, name: &str) -> Option<String> {
    self.symbols.lookup_var_type(name)
  }

  /// Look up a variable symbol from the symbol table.
  /// Returns the complete Symbol including pointer_to_type information.
  pub fn lookup_var_symbol(&self, name: &str) -> Option<crate::ast::Symbol> {
    self
      .symbols
      .lookup_var_symbol(name)
      .unwrap_or_else(|e| ice!("lookup_var_symbol('{}') failed: {}", name, e))
  }

  pub fn lookup_function(&self, name: &str) -> Option<FnInfo> {
    self.symbols.lookup_function(name)
  }

  /// Resolve a function call name to its suite-qualified form when a suite
  /// function with that name exists in the enclosing test suite. Suite functions
  /// shadow same-named global functions inside their suite; globals are used
  /// when no suite function matches.
  fn resolve_fn_name(&self, name: &str) -> String {
    if let Some(suite) = &self.current_suite_name {
      let qualified = format!("{}::{}", suite, name);
      if self.symbols.function_name_exists(&qualified) {
        return qualified;
      }
    }
    name.to_string()
  }

  /// Whether `abs` resolves to the compiler built-in (no user-defined or
  /// imported function named `abs` shadows it).
  fn is_builtin_abs(&self) -> bool {
    !self
      .symbols
      .function_name_exists(&self.resolve_fn_name("abs"))
  }

  /// Compute an expression's unit without recording unit errors (used for
  /// overload matching; the expression is visited separately and reports its
  /// own diagnostics).
  fn expr_unit_silent(&self, expr: &Expr) -> ExprUnit {
    let mut errors = Vec::new();
    let mut computer = UnitComputer::new(self.symbols, &self.array_var_extents, &mut errors);
    computer.expr_unit(expr)
  }

  /// The argument signature used for overload matching (T-007).
  fn call_arg_signature(&mut self, arg: &Expr) -> CallArgSignature {
    let type_name = self.expr_type(arg);
    let unit = match self.expr_unit_silent(arg) {
      ExprUnit::Unit(unit) => CallArgUnit::Unit(unit.to_string()),
      ExprUnit::Unitless => CallArgUnit::Unitless,
      ExprUnit::Unknown => CallArgUnit::Unknown,
    };
    CallArgSignature {
      type_name,
      unit,
      static_literal: Self::static_literal_reference_type(arg).is_some(),
    }
  }

  /// Resolve a call to a function record. A name with one candidate resolves
  /// directly (preserving single-function semantics); multiple candidates are
  /// matched by argument types and units. The chosen qualified name is recorded
  /// for IR generation.
  fn resolve_call_signature(
    &mut self,
    fn_call: &FnCall,
    resolved_name: &str,
  ) -> FunctionResolution {
    let candidates = match self.symbols.lookup_functions_by_simple_name(resolved_name) {
      Ok(records) => records,
      Err(e) => ice!("resolve_call_signature('{}'): {}", resolved_name, e),
    };
    if candidates.len() == 1 {
      let record = match candidates.into_iter().next() {
        Some(record) => record,
        None => unreachable!("candidate length is 1"),
      };
      self
        .symbols
        .record_call_resolution(&fn_call.location, &record.qualified_name);
      return FunctionResolution::Found(Box::new(record));
    }
    if candidates.is_empty() {
      return FunctionResolution::NotFound(Vec::new());
    }
    let mut args = Vec::with_capacity(fn_call.arguments.len());
    for arg in &fn_call.arguments {
      args.push(self.call_arg_signature(arg));
    }
    let resolution = self.symbols.resolve_function(resolved_name, &args);
    if let FunctionResolution::Found(record) = &resolution {
      self
        .symbols
        .record_call_resolution(&fn_call.location, &record.qualified_name);
    }
    resolution
  }

  /// Render overload candidates for a diagnostic.
  fn candidate_signatures(records: &[FunctionRecord]) -> String {
    records
      .iter()
      .map(FunctionRecord::signature_display)
      .collect::<Vec<_>>()
      .join(", ")
  }

  /// The rendered function type string of a function record (T-023).
  fn function_type_string_from_record(record: &FunctionRecord) -> String {
    let parameters = record
      .parameters
      .iter()
      .map(|param| {
        let ty = TypeInference::type_name_to_string(&param.type_annotation);
        match &param.unit {
          Some(unit) => format!("{ty} in {}", unit.raw),
          None => ty,
        }
      })
      .collect::<Vec<_>>()
      .join(", ");
    let ret = match &record.return_unit {
      Some(unit) => format!("{} in {}", record.return_type, unit.raw),
      None => record.return_type.clone(),
    };
    format!("fn ({parameters}) returns {ret}")
  }

  /// Overload candidates compatible with a required function type.
  fn matching_function_records<'r>(
    records: &'r [FunctionRecord],
    context: &str,
  ) -> Vec<&'r FunctionRecord> {
    records
      .iter()
      .filter(|record| {
        let candidate = Self::function_type_string_from_record(record);
        TypeInference::types_compatible(&candidate, context)
      })
      .collect()
  }

  /// If the operand of `pointer to` is a function name, return its records.
  /// A local or global variable of the same name wins (a data pointer).
  fn function_operand_records(&self, un: &UnaryExpr) -> Option<Vec<FunctionRecord>> {
    let Expr::Identifier(ident) = un.operand.as_ref() else {
      return None;
    };
    let name = ident.name();
    if name == "π" || self.symbols.lookup_var_type(name).is_some() {
      return None;
    }
    let records = match self.symbols.lookup_functions_by_simple_name(name) {
      Ok(records) => records,
      Err(e) => ice!("lookup_functions_by_simple_name('{}') failed: {}", name, e),
    };
    if records.is_empty() {
      None
    } else {
      Some(records)
    }
  }

  /// Analyze arguments of a direct call, supplying the declared parameter type
  /// as assignment context when the parameter is a function pointer so an
  /// overloaded `pointer to f` target can be resolved (T-023).
  fn visit_fn_call_arguments(&mut self, fn_call: &FnCall) {
    let fn_name = match fn_call.target.node.last() {
      Some(name) => name.as_str(),
      None => "",
    };
    let resolved_name = self.resolve_fn_name(fn_name);
    let single_record = match self.symbols.lookup_functions_by_simple_name(&resolved_name) {
      Ok(records) if records.len() == 1 => records.into_iter().next(),
      Ok(_) => None,
      Err(e) => ice!(
        "visit_fn_call_arguments: lookup_functions_by_simple_name('{}') failed: {}",
        resolved_name,
        e
      ),
    };
    let param_types: Option<Vec<String>> = match single_record {
      Some(record) => Some(
        record
          .parameters
          .iter()
          .map(|param| {
            let ty = TypeInference::type_name_to_string(&param.type_annotation);
            match &param.unit {
              Some(unit) => format!("{ty} in {}", unit.raw),
              None => ty,
            }
          })
          .collect(),
      ),
      None => self.symbols.lookup_type(fn_name).map(|type_info| {
        type_info
          .fields
          .iter()
          .map(|(_, field_type, _, _, _)| field_type.clone())
          .collect()
      }),
    };
    for (index, arg) in fn_call.arguments.iter().enumerate() {
      let old_context = self.current_assignment_type.take();
      if let Some(param_type) = param_types.as_ref().and_then(|types| types.get(index))
        && is_function_type_str(param_type)
      {
        self.current_assignment_type = Some(param_type.clone());
      }
      self.visit_expr(arg);
      self.current_assignment_type = old_context;
      if let Some(param_type) = param_types.as_ref().and_then(|types| types.get(index)) {
        // The parameter's declared type is the argument's type context; a
        // constant signed minimum passed to `abs` is caught with it.
        let expected = match param_type.split_once(" in ") {
          Some((ty, _)) => ty,
          None => param_type.as_str(),
        };
        self.check_builtin_abs_constant_minimum_at(arg, Some(expected));
      }
    }
  }

  /// Validate an indirect call `call cb(args)` against the function pointer's
  /// declared signature (T-023).
  fn visit_indirect_call(&mut self, call: &IndirectCall) {
    self.visit_expr(&call.target);
    let target_type = self.expr_type(&call.target);
    if target_type == "unknown" {
      self.add_error(
        format!(
          "could not determine the function pointer type of `{}`",
          ExpressionAnalyzer::expr_to_string(&call.target)
        ),
        &call.location,
      );
      for arg in &call.arguments {
        self.visit_expr(arg);
      }
      return;
    }
    let Some(info) = parse_function_type_info(&target_type) else {
      self.add_error(
        format!(
          "`call` requires a function pointer of type `fn (...) returns ...`, got '{target_type}'"
        ),
        &call.location,
      );
      for arg in &call.arguments {
        self.visit_expr(arg);
      }
      return;
    };

    if call.arguments.len() != info.parameters.len() {
      self.add_error(
        format!(
          "`call` expects {} argument(s) but got {}",
          info.parameters.len(),
          call.arguments.len()
        ),
        &call.location,
      );
      for arg in &call.arguments {
        self.visit_expr(arg);
      }
      return;
    }

    for (index, arg) in call.arguments.iter().enumerate() {
      let old_context = self.current_assignment_type.take();
      self.current_assignment_type = Some(info.parameters[index].0.clone());
      self.visit_expr(arg);
      self.current_assignment_type = old_context;

      let arg_type = self.expr_type_with_context(arg, Some(&info.parameters[index].0));
      if arg_type != "unknown"
        && !TypeInference::types_compatible(&info.parameters[index].0, &arg_type)
      {
        self.add_error(
          format!(
            "Argument {} type mismatch in indirect call: expected '{}' but got '{}'",
            index + 1,
            info.parameters[index].0,
            arg_type
          ),
          &call.location,
        );
      }
      if let Some(declared_unit) = &info.parameters[index].1 {
        let declared = ExprUnit::from_string(declared_unit);
        let arg_unit = self.expr_unit(arg);
        if !ExprUnit::same_unit(&declared, &arg_unit) {
          self.add_error(
            format!(
              "Argument {} unit mismatch in indirect call: expected {} but got {}",
              index + 1,
              declared.display(),
              arg_unit.display()
            ),
            &call.location,
          );
        }
      }
    }
  }

  /// Validate a call to the built-in `abs`: one numeric scalar argument, and a
  /// constant signed minimum is rejected at compile time.
  fn validate_builtin_abs_call(&mut self, fn_call: &FnCall) {
    if fn_call.arguments.len() != 1 {
      self.add_error(
        format!(
          "abs expects 1 numeric argument but got {}",
          fn_call.arguments.len()
        ),
        &fn_call.location,
      );
      return;
    }
    let context = self.current_assignment_type.clone();
    let argument = &fn_call.arguments[0];
    let argument_type = self.expr_type_with_context(argument, context.as_deref());
    if argument_type != "unknown"
      && !matches!(
        argument_type.as_str(),
        "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f16" | "f32" | "f64"
      )
    {
      self.add_error(
        format!("abs requires a numeric scalar, got '{argument_type}'"),
        &fn_call.location,
      );
      return;
    }
    self.check_builtin_abs_constant_minimum(fn_call, context.as_deref());
  }

  /// Report a call to the built-in `abs` whose constant argument is the signed
  /// minimum of `expected` (or of the argument's own resolved type).
  ///
  /// `abs` keeps its argument's type, so the declared type of the enclosing
  /// site is the argument's type context. Some sites (call arguments and return
  /// values) keep their expected type out of `current_assignment_type` while
  /// visiting, so they call this directly with the expected type.
  fn check_builtin_abs_constant_minimum(&mut self, fn_call: &FnCall, expected: Option<&str>) {
    let [argument] = fn_call.arguments.as_slice() else {
      return;
    };
    let argument_type = self.expr_type_with_context(argument, expected);
    if !matches!(argument_type.as_str(), "i8" | "i16" | "i32" | "i64") {
      return;
    }
    let TypeCategory::Numeric(info) = TypeValidator::get_type_category(&argument_type) else {
      return;
    };
    // Compile-time `abs` of a constant signed minimum has no representable
    // result — the runtime `Abs` instruction traps unconditionally — so report
    // it at the call site instead of waiting for the trap.
    if let EvalResult::Value(value) = self.expr_const_value_typed(argument, Some(&argument_type))
      && fold_abs(&info, &value).is_trap()
    {
      self.add_error(
        format!(
          "integer overflow in constant expression 'abs({})' (type '{}'): the signed \
           minimum has no positive value in the same type; use a wider type or an \
           explicit conversion",
          ExpressionAnalyzer::expr_to_string(argument),
          argument_type
        ),
        &fn_call.location,
      );
    }
  }

  /// Run [`Self::check_builtin_abs_constant_minimum`] on a call argument or
  /// return expression whose expected type is known at the site but is not put
  /// into `current_assignment_type` while visiting.
  fn check_builtin_abs_constant_minimum_at(&mut self, expr: &Expr, expected: Option<&str>) {
    let Some(expected) = expected else {
      return;
    };
    let mut expr = expr;
    while let Expr::Grouped(inner) = expr {
      expr = inner;
    }
    let Expr::FnCallExpr(fn_call) = expr else {
      return;
    };
    if fn_call.target.node.last().map(String::as_str) != Some("abs") || !self.is_builtin_abs() {
      return;
    }
    // `visit_expr` already ran `validate_builtin_abs_call`; when the argument's
    // type was resolvable without this site's expected type, that check already
    // reported the minimum. Only fill in the missing type context here.
    if let Some(argument) = fn_call.arguments.first()
      && self.expr_type_with_context(argument, None) != "unknown"
    {
      return;
    }
    self.check_builtin_abs_constant_minimum(fn_call, Some(expected));
  }

  /// Analyze a suite-level function definition.
  ///
  /// Suite functions behave like regular functions but live in the suite's
  /// namespace: their stored name is `suite::fn` so they don't collide with
  /// global functions, and their bodies fall back to the suite scope (not the
  /// global scope) for variable lookups via `current_suite`.
  fn visit_suite_fn_def(&mut self, fn_def: &FnDefStmt) {
    let suite = match self.current_suite_name.as_deref() {
      Some(s) => s.to_string(),
      None => ice!("visit_suite_fn_def called outside a test suite — this is a compiler bug"),
    };
    let mut mangled = fn_def.clone();
    if mangled.is_c_abi {
      self.add_error(
        "a C-ABI export must be defined at module scope; a test-suite function has no C \
         symbol (LDP-0003 §3.3)",
        &fn_def.location,
      );
      // Keep analyzing the body as an ordinary suite function, so unrelated
      // problems in it are still reported.
      mangled.is_c_abi = false;
    }
    mangled.name.node = format!("{}::{}", suite, fn_def.name.node);
    self.visit_fn_def(&mangled);
  }

  /// Look up a function's return type by name.
  pub fn lookup_function_return_type(&self, name: &str) -> Option<String> {
    self
      .get_all_symbol_tables()
      .get(&VarScope::Global)
      .and_then(|t| t.get(name))
      .map(|sym| sym.data_type.clone())
  }

  /// If `object` names an enum type and `member` is one of its zero-argument
  /// variants, return the enum type name. Otherwise `None`.
  ///
  /// A zero-argument variant is registered as a function under the variant's
  /// simple name that returns the enum type (see `visit_enum_def`), so this
  /// check reuses that registration rather than a separate enum table.
  fn enum_variant_access_type(&self, object: &Expr, member: &str) -> Option<String> {
    let Expr::Identifier(id) = object else {
      return None;
    };
    let enum_name = id.name().to_string();
    // The object must name a type (enum or struct).
    self.symbols.lookup_type(&enum_name)?;
    // A zero-argument variant constructor returns the enum type. A
    // zero-parameter function's qualified name is its simple name, so the
    // exact record lookup is unambiguous even when the variant name is
    // overloaded.
    let resolved = self.resolve_fn_name(member);
    let record = match self.symbols.lookup_function_record(&resolved) {
      Ok(record) => record?,
      Err(e) => ice!(
        "enum_variant_access_type: lookup_function_record('{}') failed: {}",
        resolved,
        e
      ),
    };
    if !record.parameters.is_empty() {
      return None;
    }
    if record.return_type == enum_name {
      Some(enum_name)
    } else {
      None
    }
  }

  /// Resolve module-qualified member access (`math.e`). Returns the exported
  /// symbol's type when `object` names a single-segment module and `member` is
  /// one of its exported symbols, or `None` otherwise.
  fn module_member_access_type(&self, object: &Expr, member: &str) -> Option<String> {
    let Expr::Identifier(id) = object else {
      return None;
    };
    self.module_export_type(id.name(), member)
  }

  /// Resolve a module-qualified symbol by module name and member name, returning
  /// the exported symbol's type, or `None` when the name is not a module or the
  /// member is not exported.
  fn module_export_type(&self, module_name: &str, member: &str) -> Option<String> {
    // The module name must be neither a type (enum-variant access) nor a value
    // (field access). A module name is neither.
    if self.symbols.lookup_type(module_name).is_some() {
      return None;
    }
    if self.symbols.is_variable_defined(module_name) {
      return None;
    }
    // A single-segment module name maps to its source file name in the database.
    let module_filename = format!("{}.lale", module_name);
    let exports = match self.symbols.get_exports(&module_filename) {
      Ok(e) => e,
      Err(e) => ice!(
        "module_export_type: get_exports('{}') failed: {}",
        module_filename,
        e
      ),
    };
    exports.get(member).map(|s| s.data_type.clone())
  }

  /// Record a semantic error at the given location.
  fn add_error(&mut self, message: impl Into<String>, location: &SourceLocation) {
    self.add_error_internal(message.into(), location.clone(), None);
  }

  /// Record a semantic warning at the given location.
  fn add_warning(&mut self, message: impl Into<String>, location: &SourceLocation) {
    self.warnings.push(SemanticError {
      message: message.into(),
      location: location.clone(),
      hint: None,
    });
  }

  /// Collect all tracked std sub-module imports for the current module as
  /// `(submodule, imported-symbols)` pairs, from the metadata table.
  fn get_std_submodules_from_db(&self) -> Vec<(String, String)> {
    let prefix = format!("std_submod:{}:", self.symbols.get_module_path());
    // Scan the metadata table for keys with this module's std_submod prefix.
    let mut stmt = match self
      .symbols
      .conn()
      .prepare("SELECT key, value FROM metadata WHERE key LIKE ?1")
    {
      Ok(stmt) => stmt,
      Err(e) => ice!("get_std_submodules_from_db: prepare failed: {}", e),
    };
    let pattern = format!("{}%", prefix);
    let rows = match stmt.query_map(rusqlite::params![pattern], |row| {
      Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    }) {
      Ok(rows) => rows,
      Err(e) => ice!("get_std_submodules_from_db: query failed: {}", e),
    };
    let mut result = Vec::new();
    for r in rows {
      match r {
        Ok((key, value)) => {
          if let Some(submod) = key.strip_prefix(&prefix) {
            result.push((submod.to_string(), value));
          }
        }
        Err(e) => ice!("get_std_submodules_from_db: row read failed: {}", e),
      }
    }
    result
  }

  /// Extract a source location from any expression.
  fn expr_location(&self, expr: &Expr) -> SourceLocation {
    match expr {
      Expr::Binary(b) => b.location.clone(),
      Expr::Unary(u) => u.location.clone(),
      Expr::Conversion(c) => c.location.clone(),
      Expr::Identifier(i) => i.location.clone(),
      Expr::IntLiteral(l) => l.location.clone(),
      Expr::UintLiteral(l) => l.location.clone(),
      Expr::FloatLiteral(l) => l.location.clone(),
      Expr::HexLiteral(l) => l.location.clone(),
      Expr::BinaryLiteral(l) => l.location.clone(),
      Expr::CharLiteral(l) => l.location.clone(),
      Expr::BoolLiteral(l) => l.location.clone(),
      Expr::StringLiteral(l) => l.location.clone(),
      Expr::ArrayLiteral(l) => l.location.clone(),
      Expr::LexiconLiteral(l) => l.location.clone(),
      Expr::KeyIn(k) => k.location.clone(),
      Expr::Exists(inner) => self.expr_location(inner),
      Expr::FnCallExpr(f) => f.location.clone(),
      Expr::MemberAccess(m) => m.location.clone(),
      Expr::ArrayIndex(a) => a.location.clone(),
      Expr::CompilerConst(c) => c.location.clone(),
      _ => SourceLocation::dummy(),
    }
  }

  /// True when `expr` names existing storage for a dynamic-array value: a
  /// variable (or a parenthesised one), a field read that yields a reference
  /// (an `inline` array field or a reference-typed field, LDP-0003 §3.2.2), or a
  /// **partial** index that lands on a stored inner descriptor (`rows[1]` of a
  /// jagged array, §2.1.7). A full index yields an element, not an array, so it
  /// is not storage.
  fn names_dynamic_array_storage(&mut self, expr: &Expr) -> bool {
    match expr {
      Expr::Identifier(_) => true,
      Expr::Grouped(inner) => self.names_dynamic_array_storage(inner),
      Expr::ArrayIndex(_) => TypeInference::dynamic_array_rank(&self.expr_type(expr)).is_some(),
      // A field read that yields a reference is a non-owning view over the
      // aggregate's own bytes: no temporary descriptor of its own is built, so
      // it is as stable as a variable.
      Expr::MemberAccess(_) => TypeInference::type_string_contains_reference(&self.expr_type(expr)),
      _ => false,
    }
  }

  /// True when `expr` denotes stored, addressable storage: a variable (local,
  /// global, or imported), a stored field or array element/subobject, or a
  /// module-qualified imported global (LDP-0013 §3.1.4). A call result, array
  /// literal, optional unwrap temporary, or any other rvalue has no stable
  /// address and returns false.
  fn is_referenceable_storage(&mut self, expr: &Expr) -> bool {
    match expr {
      Expr::Identifier(id) => {
        if id.is_pi() {
          return false;
        }
        let name = id.name();
        if self.symbols.is_variable_defined(name) {
          return true;
        }
        match self.symbols.lookup_var_symbol(name) {
          Ok(Some(_)) => true,
          Ok(None) => false,
          Err(e) => ice!(
            "is_referenceable_storage: lookup_var_symbol('{}') failed: {}",
            name,
            e
          ),
        }
      }
      // A module-qualified imported global (`math.values`) is stored for the
      // whole run; its module alias is not a variable, so recognize it
      // explicitly before requiring the object to be a stored place.
      Expr::MemberAccess(member) => {
        if let Expr::Identifier(id) = &*member.object
          && self.is_module_imported_variable(id.name(), &member.member.node)
        {
          return true;
        }
        self.is_referenceable_storage(&member.object)
      }
      Expr::Grouped(inner) => self.is_referenceable_storage(inner),
      // Any element or partial index rooted in stored storage is itself an
      // addressable slot, whether it is scalar or count-carrying.
      Expr::ArrayIndex(index) => self.is_referenceable_storage(&index.array),
      _ => false,
    }
  }

  /// The static text/binary type of a pure literal expression, when it has one
  /// (`ref to "literal"` yields a `readonly ref of text`; LDP-0012 §3.2.4).
  /// An interpolated or runtime-composed string is not a static literal.
  fn static_literal_reference_type(expr: &Expr) -> Option<&'static str> {
    match expr {
      Expr::StringLiteral(lit)
        if lit
          .parts
          .iter()
          .all(|part| matches!(part, StringPart::Text(_))) =>
      {
        Some("text")
      }
      Expr::BinaryLiteral(lit) => Some(if lit.bytes.len() == 1 {
        "byte"
      } else {
        "binary"
      }),
      Expr::Grouped(inner) => Self::static_literal_reference_type(inner),
      _ => None,
    }
  }

  /// Reject an rvalue dynamic-array operand in a context this increment does not
  /// implement.
  ///
  /// A temporary descriptor would have to be constructed (or released) at the end
  /// of its statement, which is the value-semantics work of LDP-0003.
  /// Until then the operand must be a variable; failing loudly here beats
  /// generating an internal error or leaking the temporary.
  fn reject_rvalue_dynamic_array_operand(&mut self, expr: &Expr, context: &str) {
    let ty = self.expr_type(expr);
    if TypeInference::dynamic_array_rank(&ty).is_some() && !self.names_dynamic_array_storage(expr) {
      let location = self.expr_location(expr);
      self.add_error(
        format!(
          "{context} a dynamic-array value is not implemented yet; bind it to a variable first (LDP-0003)"
        ),
        &location,
      );
    }
  }

  /// Record that a T? variable has been checked via `has value` / `has no value`.
  /// If the expression is a simple identifier, mark it in the checked set.
  fn record_optional_check(&mut self, expr: &Expr) {
    if let Expr::Identifier(id) = expr {
      self.checked_optional_vars.insert(id.name().to_string());
    }
  }

  /// Warn if `value of` is applied to a T? variable that hasn't been guarded
  /// by a `has value` / `has no value` check in the current scope.
  fn check_unguarded_value_of(&mut self, expr: &Expr, location: &SourceLocation) {
    if let Expr::Identifier(id) = expr {
      let name = id.name();
      if self.optional_vars_in_scope.contains_key(name)
        && !self.checked_optional_vars.contains(name)
      {
        self.add_warning(
          format!(
            "`value of {}` used without a visible `has value` / `has no value` check. \
             If '{}' is absent, this will abort the program at runtime.",
            name, name
          ),
          location,
        );
      }
    }
  }

  // ==================== Division-by-zero guard analysis ====================

  /// Push a new frame of guard facts onto the stack.
  fn push_guard_frame(&mut self, facts: Vec<Expr>) {
    if !facts.is_empty() {
      self.div_zero_guard_stack.push(facts);
    }
  }

  /// Pop the most recently pushed guard frame.
  fn pop_guard_frame(&mut self) {
    self.div_zero_guard_stack.pop();
  }

  /// Push a new frame of ordering facts (`left >= right`) onto the stack.
  fn push_ordering_guard_frame(&mut self, facts: Vec<(Expr, Expr)>) {
    self.ordering_guard_stack.push(facts);
  }

  /// Pop the most recently pushed ordering-fact frame.
  fn pop_ordering_guard_frame(&mut self) {
    self.ordering_guard_stack.pop();
  }

  /// Check whether `divisor` is provably non-zero given current guard facts.
  /// Returns true if the divisor is a compile-time non-zero constant (or a
  /// product/quotient/negation of such), or if it structurally matches an
  /// expression in the guard fact set.
  ///
  /// Conversion and Grouped wrappers are transparent: `x as f64` is considered
  /// guarded if `x` is guarded, and vice versa. Type conversions don't change
  /// whether a value is zero.
  fn is_guarded_nonzero(&mut self, divisor: &Expr) -> bool {
    // A compile-time constant that is provably non-zero is always safe,
    // regardless of surrounding guards.
    if self.expr_is_constant_nonzero(divisor) {
      return true;
    }

    // Collect all structurally-equivalent forms of the divisor:
    // the divisor itself, plus versions with Conversion/Grouped wrappers stripped.
    let divisor_forms = divisor_equivalent_forms(divisor);

    // Check against guard stack facts.
    // Check both the raw fact expression and its unwrapped equivalents.
    self
      .div_zero_guard_stack
      .iter()
      .flatten()
      .any(|guarded_expr| {
        let fact_forms = divisor_equivalent_forms(guarded_expr);
        divisor_forms
          .iter()
          .any(|d| fact_forms.iter().any(|f| structurally_equal(f, d)))
      })
  }

  /// Whether an enclosing guard proves `left >= right`, so the unsigned
  /// subtraction `left - right` cannot underflow.
  fn is_guarded_ge(&self, left: &Expr, right: &Expr) -> bool {
    self.ordering_guard_stack.iter().flatten().any(|(l, r)| {
      exprs_structurally_equivalent(l, left) && exprs_structurally_equivalent(r, right)
    })
  }

  /// Whether `expr` is a compile-time constant that is provably non-zero.
  ///
  /// This is the division-by-zero consumer of the SQLite constant-value store. It
  /// folds the full expression with the declared numeric type (via
  /// `expr_const_value_typed` + `const_eval`), so `a + b` is folded exactly —
  /// `5 + -5` is recognised as zero while `5 + 5` is recognised as non-zero,
  /// where the old proof had to stay conservative about `+`/`-`.
  ///
  /// When no declared type is available (bare-literal combinations such as
  /// `5 ⋅ 5` or `-5`), it falls back to the structural product/quotient/negation
  /// recursion, which the typed fold subsumes whenever a type is present.
  fn expr_is_constant_nonzero(&mut self, expr: &Expr) -> bool {
    match self.expr_const_value_typed(expr, None) {
      EvalResult::Value(v) => v.is_non_zero(),
      EvalResult::Trap => false,
      EvalResult::Unknown => match expr {
        Expr::Unary(un) if matches!(un.operator, UnaryOp::Neg) => {
          self.expr_is_constant_nonzero(&un.operand)
        }
        Expr::Binary(bin)
          if matches!(bin.operator, BinaryOp::Mul | BinaryOp::Dot | BinaryOp::Div) =>
        {
          self.expr_is_constant_nonzero(&bin.left) && self.expr_is_constant_nonzero(&bin.right)
        }
        _ => false,
      },
    }
  }

  /// Evaluate a constant expression to its value, resolving identifiers through
  /// the SQLite constant-value store.
  ///
  /// This is the general constant-value evaluator for analyses that need the
  /// actual value (rather than just "non-zero"). It folds literal leaves,
  /// identifier lookups, transparent wrappers (`Grouped`, `Conversion`), and
  /// unary negation. Binary arithmetic folding is intentionally absent for now:
  /// folding `+`/`-`/`*`/`/` requires declared-type-aware arithmetic to be sound
  /// (integer overflow / truncation), which is deferred to the
  /// constant-propagation consumer.
  fn expr_const_value(&self, expr: &Expr) -> Option<ConstValue> {
    match expr {
      Expr::BoolLiteral(l) => Some(ConstValue::Bool(l.value)),
      Expr::IntLiteral(l) => Some(ConstValue::Int(l.value)),
      Expr::UintLiteral(u) => Some(ConstValue::Uint(u.value)),
      Expr::FloatLiteral(f) => Some(ConstValue::float(f.value)),
      Expr::HexLiteral(h) => match i64::from_str_radix(
        h.value.trim_start_matches("0x").trim_start_matches("0X"),
        16,
      ) {
        Ok(v) => Some(ConstValue::Int(v)),
        Err(_) => None,
      },
      Expr::BinaryLiteral(lit) => Some(ConstValue::Binary(lit.bytes.clone())),
      Expr::StringLiteral(lit) => {
        let mut result = String::new();
        for part in &lit.parts {
          match part {
            StringPart::Text(text) => result.push_str(&text.node),
            StringPart::EmbeddedValue(_) => return None,
          }
        }
        Some(ConstValue::Text(result))
      }
      Expr::Identifier(id) => {
        if id.is_pi() {
          Some(ConstValue::float(PI_CONSTANT_VALUE))
        } else {
          self.symbols.lookup_variable_const_value(id.name())
        }
      }
      Expr::Grouped(inner) => self.expr_const_value(inner),
      Expr::Conversion(conv) => self.expr_const_value(&conv.operand),
      Expr::Unary(un) if matches!(un.operator, UnaryOp::Neg) => {
        self.expr_const_value(&un.operand).and_then(|v| match v {
          ConstValue::Int(i) => i.checked_neg().map(ConstValue::Int),
          ConstValue::Float(bits) => Some(ConstValue::float(-f64::from_bits(bits))),
          _ => None,
        })
      }
      _ => None,
    }
  }

  /// Evaluate an expression to a *typed* compile-time constant, folding binary
  /// arithmetic, comparisons and the built-in `abs` according to the declared
  /// numeric type.
  ///
  /// This extends [`Self::expr_const_value`] (which only folds leaves,
  /// transparent wrappers, and unary negation) with declared-type-aware binary
  /// folding via `super::const_eval`. The result is three-valued:
  ///
  /// * `EvalResult::Value` — the expression folded to a concrete constant.
  /// * `EvalResult::Unknown` — some operand is not a known constant, or the
  ///   operation is not foldable here (logical operators, array `~`, vector
  ///   `dot`/`cross`, or an integer `^`).
  /// * `EvalResult::Trap` — the operation would trap at runtime (integer
  ///   overflow/underflow, division by zero, or a floating-point `NaN`).
  ///
  /// `ty_hint` supplies the declared-type context for bare literals (the same
  /// role it plays in [`Self::expr_type_with_context`]); pass `None` when no such
  /// context exists. The operand type is always resolved through
  /// [`Self::expr_type_with_context`], so a comparison folds with the *operand*
  /// type rather than its `bool` result type.
  ///
  /// # Soundness
  ///
  /// The folded value matches what the interpreter would produce because it
  /// reduces in `i128`/`u128` and then checks/truncates to the declared width,
  /// honouring `checked_overflow` exactly like `emit_int_add`/`emit_int_sub`/
  /// `emit_int_mul`/`emit_int_neg` in `src/ir_gen.rs`.
  pub fn expr_const_value_typed(&mut self, expr: &Expr, ty_hint: Option<&str>) -> EvalResult {
    match expr {
      // Text concatenation folds when both sides are text constants. An array
      // `~` has array operands, which are never `ConstValue`s, so it stays on
      // the runtime path.
      Expr::Binary(bin) if matches!(bin.operator, BinaryOp::Append) => {
        let lhs = self.expr_const_value_typed(&bin.left, ty_hint);
        let rhs = self.expr_const_value_typed(&bin.right, ty_hint);
        match (lhs, rhs) {
          (EvalResult::Value(l), EvalResult::Value(r)) => fold_concat(&l, &r),
          (EvalResult::Trap, _) | (_, EvalResult::Trap) => EvalResult::Trap,
          _ => EvalResult::Unknown,
        }
      }
      Expr::Binary(bin) => {
        // The fold key is the *operand* type: for arithmetic it equals the
        // result type, and for comparisons it is the numeric operand type
        // (the expression's result type would be `bool`).
        let operand_type = self.expr_type_with_context(&bin.left, ty_hint);
        let info = match TypeValidator::get_type_category(&operand_type) {
          TypeCategory::Numeric(info) => info,
          _ => return EvalResult::Unknown,
        };

        let fold = match operator_fold(bin.operator) {
          Some(fold) => fold,
          None => return EvalResult::Unknown,
        };

        let lhs = self.expr_const_value_typed(&bin.left, Some(&operand_type));
        let rhs = self.expr_const_value_typed(&bin.right, Some(&operand_type));
        let (l, r) = match (lhs, rhs) {
          (EvalResult::Value(l), EvalResult::Value(r)) => (l, r),
          (EvalResult::Trap, _) | (_, EvalResult::Trap) => return EvalResult::Trap,
          _ => return EvalResult::Unknown,
        };

        fold_binary_op(fold, &info, self.checked_overflow(), &l, &r)
      }
      Expr::Unary(un) if matches!(un.operator, UnaryOp::Neg | UnaryOp::Invert) => {
        let operand_type = self.expr_type_with_context(&un.operand, ty_hint);
        let info = match TypeValidator::get_type_category(&operand_type) {
          TypeCategory::Numeric(info) => info,
          _ => return EvalResult::Unknown,
        };
        match self.expr_const_value_typed(&un.operand, Some(&operand_type)) {
          EvalResult::Value(v) => {
            if matches!(un.operator, UnaryOp::Neg) {
              fold_neg(&info, self.checked_overflow(), &v)
            } else {
              fold_bit_not(&info, &v)
            }
          }
          EvalResult::Trap => EvalResult::Trap,
          EvalResult::Unknown => EvalResult::Unknown,
        }
      }
      // `value of o` unwraps a constant optional. The analyzer stores an
      // optional variable's tracked constant as its payload, so the unfolded
      // operand's constant *is* the value (LDP-0003 §2.1.6).
      Expr::Unary(un) if matches!(un.operator, UnaryOp::ValueOf) => {
        self.expr_const_value_typed(&un.operand, ty_hint)
      }
      // `Grouped` and `Conversion` are transparent: recurse with the typed
      // evaluator so a wrapped binary expression (e.g. `100 / (a + b)`) still
      // folds instead of being treated as an unknown leaf.
      Expr::Grouped(inner) => self.expr_const_value_typed(inner, ty_hint),
      Expr::Conversion(conv) => {
        if TypeInference::type_name_to_string(&conv.target_type) == "text" {
          EvalResult::Unknown
        } else {
          self.expr_const_value_typed(&conv.operand, ty_hint)
        }
      }
      // The built-in `abs` preserves its argument's type; a constant argument
      // folds to the value the runtime `Abs` instruction would compute (a
      // signed minimum traps).
      Expr::FnCallExpr(fn_call) => {
        let is_builtin_abs =
          fn_call.target.node.last().map(String::as_str) == Some("abs") && self.is_builtin_abs();
        if !is_builtin_abs || fn_call.arguments.len() != 1 {
          return EvalResult::Unknown;
        }
        let argument = &fn_call.arguments[0];
        let argument_type = self.expr_type_with_context(argument, ty_hint);
        let info = match TypeValidator::get_type_category(&argument_type) {
          TypeCategory::Numeric(info) => info,
          _ => return EvalResult::Unknown,
        };
        match self.expr_const_value_typed(argument, Some(&argument_type)) {
          EvalResult::Value(value) => fold_abs(&info, &value),
          other => other,
        }
      }
      // A raw-bytes literal is a byte value when it is the single-byte `byte`
      // literal form, and a `binary` constant otherwise.
      Expr::BinaryLiteral(lit) => {
        if lit.bytes.len() == 1 && self.expr_type_with_context(expr, ty_hint) == "byte" {
          EvalResult::Value(ConstValue::Uint(lit.bytes[0] as u64))
        } else {
          EvalResult::Value(ConstValue::Binary(lit.bytes.clone()))
        }
      }
      // Other leaves (literals, identifiers) are handled by the untyped evaluator.
      _ => match self.expr_const_value(expr) {
        Some(v) => EvalResult::Value(v),
        None => EvalResult::Unknown,
      },
    }
  }

  /// Fold the result of a compound assignment (`x += rhs`, `x /= rhs`, …) to a
  /// new constant value, when both the variable's current value and the RHS are
  /// known constants.
  ///
  /// Returns `None` when the result cannot be proven (an operand is unknown,
  /// the type is not numeric, or the operation would trap), which clears the
  /// variable's flow-sensitive `const_value`. This keeps the constant store
  /// precise for the division-by-zero and unsigned-underflow checks that read it.
  fn fold_compound_assign_const(
    &mut self,
    target_name: &str,
    compound: &CompoundAssignStmt,
  ) -> Option<ConstValue> {
    let op = match compound.operator.node {
      CompoundOp::AddAssign => ArithOp::Add,
      CompoundOp::SubAssign => ArithOp::Sub,
      CompoundOp::MulAssign => ArithOp::Mul,
      CompoundOp::DivAssign => ArithOp::Div,
      CompoundOp::ModAssign => ArithOp::Rem,
    };

    let var_type = self.symbols.lookup_var_type(target_name)?;
    let info = match TypeValidator::get_type_category(&var_type) {
      TypeCategory::Numeric(info) => info,
      _ => return None,
    };

    let current = self.symbols.lookup_variable_const_value(target_name)?;
    let rhs = match self.expr_const_value_typed(&compound.value, Some(var_type.as_str())) {
      EvalResult::Value(v) => v,
      EvalResult::Unknown | EvalResult::Trap => return None,
    };

    match fold_binary(op, &info, self.checked_overflow(), &current, &rhs) {
      EvalResult::Value(v) => Some(v),
      EvalResult::Unknown | EvalResult::Trap => None,
    }
  }

  /// Record a `var` definition into the current (innermost) branch frame, if
  /// one is open. Called by `visit_var_def` so each branch captures the names it
  /// defines for the definite-assignment join.
  fn record_branch_def(
    &mut self,
    name: &str,
    ty: &str,
    unit: Option<String>,
    location: &SourceLocation,
  ) {
    if let Some(top) = self.branch_def_stack.last_mut() {
      top.vars.insert(
        name.to_string(),
        BranchVarDef {
          ty: ty.to_string(),
          unit,
          location: location.clone(),
        },
      );
    }
  }

  /// Push a fresh branch frame (before visiting a branch body).
  fn begin_branch(&mut self) {
    self.flow_entry_stack.push(self.flow.clone());
    self.branch_def_stack.push(BranchDefs::default());
  }

  /// Pop and return the definitions captured while visiting the current branch,
  /// and mark those names as sibling-defined so a later branch of the same
  /// construct treats a same-named definition as a join rather than a duplicate.
  ///
  /// The branch's moved-from state is recorded for the construct's join, and the
  /// state is rewound to the branch entry so each sibling starts from the same
  /// point (LDP-0003 §3.1.2).
  fn end_branch(&mut self) -> BranchDefs {
    let exit = self.flow.clone();
    if let Some(entry) = self.flow_entry_stack.pop() {
      self.flow = entry;
    }
    if let Some(exits) = self.flow_exits_stack.last_mut() {
      exits.push(exit);
    }
    let defs = match self.branch_def_stack.pop() {
      Some(d) => d,
      None => ice!("end_branch called without a matching begin_branch — this is a compiler bug"),
    };
    if let Some(sibling) = self.sibling_defined_stack.last_mut() {
      for name in defs.vars.keys() {
        sibling.insert(name.clone());
      }
    }
    defs
  }

  /// Enter a control-flow construct: open a sibling-defined set for its branches.
  fn enter_construct(&mut self) {
    self
      .sibling_defined_stack
      .push(std::collections::HashSet::new());
    self.flow_exits_stack.push(Vec::new());
  }

  /// Exit a control-flow construct: drop its sibling-defined set.
  fn exit_construct(&mut self) {
    self.sibling_defined_stack.pop();
    self.flow_exits_stack.pop();
  }

  /// Capture the current moved-from / reachability state.
  fn flow_snapshot(&self) -> FlowState {
    self.flow.clone()
  }

  /// Take the branch exit states recorded for the construct being finished.
  fn flow_take_construct_exits(&mut self) -> Vec<FlowState> {
    match self.flow_exits_stack.last_mut() {
      Some(exits) => std::mem::take(exits),
      None => Vec::new(),
    }
  }

  /// Join the branches of a construct: a variable is moved-from afterwards only
  /// when every branch that can reach the join moved it, so a `return` on one
  /// path never poisons another (LDP-0003 §3.1.2).
  ///
  /// `exits` holds one state per branch; a caller whose construct may not
  /// execute at all (`when`, `loop`, `switch`) passes the entry state as an extra
  /// branch, which is the not-taken path.
  fn flow_join(&mut self, entry: &FlowState, exits: Vec<FlowState>) {
    let live: Vec<&FlowState> = exits.iter().filter(|exit| !exit.terminated).collect();
    // An allocation left pending on any branch (including a branch that already
    // left the function) can leak, so pending state joins by union.
    let joined_pending: std::collections::HashMap<String, SourceLocation> = exits
      .iter()
      .flat_map(|exit| {
        exit
          .pending_allocations
          .iter()
          .map(|(name, loc)| (name.clone(), loc.clone()))
      })
      .collect();
    if live.is_empty() {
      // Every branch left the function, so what follows is unreachable. Keep the
      // union of the moves so a read in that dead region still names the move it
      // makes, and stay terminated.
      self.flow.moved = exits
        .iter()
        .flat_map(|exit| exit.moved.iter().cloned())
        .collect();
      self.flow.nonempty_lexicons = exits
        .iter()
        .flat_map(|exit| exit.nonempty_lexicons.iter().cloned())
        .collect();
      self.flow.released = exits
        .iter()
        .flat_map(|exit| exit.released.iter().cloned())
        .collect();
      self.flow.explicitly_released = exits
        .iter()
        .flat_map(|exit| exit.explicitly_released.iter().cloned())
        .collect();
      self.flow.pending_allocations = joined_pending;
      // An unreachable join cannot prove any reference origin; keeping every
      // reference unknown is the conservative choice.
      self.flow.reference_origins.clear();
      self.flow.terminated = true;
      return;
    }
    let mut joined = live[0].moved.clone();
    let mut joined_nonempty = live[0].nonempty_lexicons.clone();
    let mut joined_origins = live[0].reference_origins.clone();
    for branch in &live[1..] {
      joined.retain(|name| branch.moved.contains(name));
      joined_nonempty.retain(|name| branch.nonempty_lexicons.contains(name));
      // A reference origin survives the join only when every live path agrees.
      joined_origins.retain(|name, origin| branch.reference_origins.get(name) == Some(origin));
    }
    self.flow.moved = joined;
    self.flow.nonempty_lexicons = joined_nonempty;
    self.flow.reference_origins = joined_origins;
    // A release on any live path makes a later release or dereference suspect,
    // so release state joins by union over the live paths.
    self.flow.released = live
      .iter()
      .flat_map(|exit| exit.released.iter().cloned())
      .collect();
    self.flow.explicitly_released = live
      .iter()
      .flat_map(|exit| exit.explicitly_released.iter().cloned())
      .collect();
    self.flow.pending_allocations = joined_pending;
    self.flow.terminated = entry.terminated;
  }

  /// Whether a value of this declared type owns heap buffers, so returning a
  /// local of the type hands them to the caller instead of letting the frame
  /// cleanup free them (LDP-0003 §3.1.2).
  ///
  /// This mirrors `IrGenerator::type_owns_heap_data` on the rendered type string
  /// the symbol table stores. A reference or a view owns nothing (§3.1.4).
  fn type_owns_heap_data(&self, type_str: &str) -> bool {
    self.type_owns_heap_data_inner(type_str, &mut Vec::new())
  }

  /// Recursive worker for [`Self::type_owns_heap_data`], with a visited-type
  /// stack so a (rejected) by-value recursive type cannot loop.
  fn type_owns_heap_data_inner(&self, type_str: &str, stack: &mut Vec<String>) -> bool {
    let ty = type_str.trim();
    if ty.is_empty() || ty == "unknown" || ty == "nothing" {
      return false;
    }
    for prefix in [
      "ref of ",
      "view of ",
      "readonly ref of ",
      "readonly view of ",
    ] {
      if ty.starts_with(prefix) {
        return false;
      }
    }
    // `T?` owns exactly what `T` owns.
    if let Some(inner) = ty.strip_suffix('?') {
      return self.type_owns_heap_data_inner(inner, stack);
    }
    if ty == "text" || ty == "binary" {
      return true;
    }
    // `array of T` / `ND array of T` owns its payload.
    if TypeInference::dynamic_array_rank(ty).is_some() {
      return true;
    }
    // A lexicon owns its entry buffer and its index buffer (LDP-0005 §3.7).
    if is_lexicon_type_str(ty) {
      return true;
    }
    // A fixed array `T[N][M]` owns what its element type owns.
    if ty.ends_with(']')
      && let Some(open) = ty.find('[')
    {
      return self.type_owns_heap_data_inner(&ty[..open], stack);
    }
    // A named `type` or enum owns heap data when any field of any definition
    // or variant does. An enum's payload belongs to its active variant, so the
    // variant definitions are the only place the field types are visible
    // (T-044; matches `IrGenerator::type_owns_heap_data`).
    let simple = match ty.rsplit_once('.') {
      Some((_, simple)) => simple,
      None => ty,
    };
    if stack.iter().any(|name| name == ty || name == simple) {
      return false;
    }
    stack.push(simple.to_string());
    let mut owns = false;
    'definitions: for name in [ty, simple] {
      if let Some(def) = self.symbols.lookup_type(name) {
        for (_, field_ty, _, _, _) in &def.fields {
          if self.type_owns_heap_data_inner(field_ty, stack) {
            owns = true;
            break 'definitions;
          }
        }
      }
      for (variant_type, _) in self.symbols.get_enum_variants(name) {
        if let Some(def) = self.symbols.lookup_type(&variant_type) {
          for (_, field_ty, _, _, _) in &def.fields {
            if self.type_owns_heap_data_inner(field_ty, stack) {
              owns = true;
              break 'definitions;
            }
          }
        }
      }
    }
    stack.pop();
    owns
  }

  /// The variable a `return` expression moves out, if it is a plain (possibly
  /// parenthesised) identifier.
  fn moved_identifier(expr: &Expr) -> Option<String> {
    match expr {
      Expr::Identifier(id) if id.path.len() == 1 => Some(id.name().to_string()),
      Expr::Grouped(inner) => Self::moved_identifier(inner),
      _ => None,
    }
  }

  /// True if `name` was defined in a previously-visited sibling branch of the
  /// current construct (i.e. this is a join, not a duplicate).
  fn is_sibling_join(&self, name: &str) -> bool {
    self
      .sibling_defined_stack
      .last()
      .is_some_and(|s| s.contains(name))
  }

  /// Compute the definite-assignment join across a construct's branches. A name
  /// defined in *every* branch with a consistent type and unit is definitely
  /// assigned (allowed afterwards); any other name defined in a branch becomes
  /// branch-only and is rejected if used after the construct.
  fn join_branch_defs(&mut self, branches: Vec<BranchDefs>) {
    let all_names: std::collections::HashSet<String> = branches
      .iter()
      .flat_map(|b| b.vars.keys().cloned())
      .collect();
    for name in all_names {
      let mut first: Option<&BranchVarDef> = None;
      let mut consistent = true;
      for branch in &branches {
        match branch.vars.get(&name) {
          Some(def) => {
            if let Some(prev) = first {
              if prev.ty != def.ty || prev.unit != def.unit {
                consistent = false;
              }
            } else {
              first = Some(def);
            }
          }
          None => {
            consistent = false;
          }
        }
      }
      if !consistent && let Some(first_def) = first {
        self
          .branch_only_vars
          .insert(name, first_def.location.clone());
      }
    }
  }

  /// Track a symbol definition for unused detection.
  fn mark_symbol_defined(&mut self, name: &str, location: SourceLocation, is_function: bool) {
    self
      .defined_symbols
      .insert(name.to_string(), (location.clone(), is_function));
    // Use location as unique key to handle symbols with same name in different scopes
    let unique_key = format!("{}:{}", location.line, location.col);
    self
      .all_defined_symbols
      .insert(unique_key, (name.to_string(), location, is_function));
    self.scope_symbols.push(name.to_string());
  }

  /// Mark a symbol as used.
  fn mark_symbol_used(&mut self, name: &str) {
    self.used_symbols.insert(name.to_string());
  }

  /// Report an error and return true when `name` is the reserved constant `π`.
  /// `π` is part of the language, so any user definition of it is rejected.
  fn reject_reserved_pi(&mut self, name: &str, location: &SourceLocation) -> bool {
    if name == PI_CONSTANT_NAME {
      self.add_error(
        "'π' is a reserved constant of the language and cannot be defined",
        location,
      );
      true
    } else {
      false
    }
  }

  /// Mark a symbol definition location as used.
  /// This is more precise than mark_symbol_used and handles scope collisions.
  fn mark_symbol_location_used(&mut self, location: &SourceLocation) {
    let key = format!("{}:{}", location.line, location.col);
    self.used_symbol_locations.insert(key);
  }

  /// Emit warnings for unused symbols in the current scope, then clear them.
  /// Called when exiting a function scope to check local variables.
  fn emit_scope_unused_warnings(&mut self, scope_symbols: Vec<String>) {
    for name in scope_symbols {
      // Skip variables named `_` — intentionally discarded values
      if name == "_" {
        continue;
      }
      if let Some((location, is_function)) = self.defined_symbols.remove(&name)
        && !self.used_symbols.contains(&name)
      {
        let kind = if is_function { "function" } else { "variable" };
        self.add_warning(format!("Unused {} '{}'", kind, name), &location);
        let location_key = format!("{}:{}", location.line, location.col);
        self.unused_symbol_locations.insert(location_key);
      }
    }
  }

  /// Warn about T? variables in the current scope that were never checked
  /// with `has value` / `has no value`.
  fn emit_unchecked_optional_warnings(&mut self) {
    // Collect warnings first to avoid borrowing conflicts
    let warnings: Vec<(String, SourceLocation)> = self
      .optional_vars_in_scope
      .iter()
      .filter(|(name, _)| !self.checked_optional_vars.contains(*name))
      .map(|(name, loc)| (name.clone(), loc.clone()))
      .collect();

    for (name, location) in warnings {
      self.add_warning(
        format!(
          "Optional variable '{}' is never checked with `has value` / `has no value`. \
           Did you forget to handle the absent case?",
          name
        ),
        &location,
      );
    }
  }

  /// Warn about allocate() calls without a matching release or on exit release
  /// in the current function scope.
  fn emit_missing_release_warnings(&mut self) {
    let warnings: Vec<(String, SourceLocation)> = self
      .flow
      .pending_allocations
      .iter()
      .map(|(name, loc)| (name.clone(), loc.clone()))
      .collect();

    for (name, location) in warnings {
      self.add_warning(
        format!(
          "'{}' is allocated via allocate() but not released on every code path. \
           Add `release {}` or `on exit release {}` to free the memory.",
          name, name, name
        ),
        &location,
      );
    }
  }

  /// Emit warnings for all unused symbols (called at end of analysis for global scope).
  fn emit_unused_warnings(&mut self) {
    let unused: Vec<_> = self
      .defined_symbols
      .iter()
      .filter(|(name, _)| !self.used_symbols.contains(*name) && *name != "_")
      .map(|(name, (location, is_function))| (name.clone(), location.clone(), *is_function))
      .collect();

    for (name, location, is_function) in unused {
      let kind = if is_function { "function" } else { "variable" };
      self.add_warning(format!("Unused {} '{}'", kind, name), &location);
    }
  }

  /// Internal helper: record an error with optional hint.
  fn add_error_internal(
    &mut self,
    message: String,
    location: SourceLocation,
    hint: Option<String>,
  ) {
    let error = if let Some(h) = hint {
      SemanticError {
        message,
        location,
        hint: Some(h),
      }
    } else {
      SemanticError {
        message,
        location,
        hint: None,
      }
    };
    self.errors.push(error);
  }

  /// Infer the type of a `value at ptr` expression by looking up the pointer's source type.
  ///
  /// When we dereference a pointer with `value at`, the resulting type depends on what
  /// type the pointer points to. This is tracked in the symbol table's `pointer_to_type` field.
  ///
  /// The algorithm:
  /// 1. Check if the operand is an identifier (the pointer variable)
  /// 2. Look up the pointer's symbol in the symbol table
  /// 3. Check the `pointer_to_type` field - this contains the name of the variable the pointer points to
  /// 4. Look up that variable's type
  /// 5. Return the variable's type as the type of the dereferenced pointer
  fn infer_value_at_type(&self, operand: &Expr) -> String {
    // Handle `value at (unsafe bitcast ptr)` pattern: AST is UnsafeValueAt -> UnsafeBitcast -> Identifier
    let ptr_expr = if let Expr::Unary(un) = operand {
      if matches!(un.operator, UnaryOp::UnsafeBitcast) {
        &*un.operand
      } else {
        operand
      }
    } else {
      operand
    };

    // Extract the pointer variable name
    if let Expr::Identifier(ptr_ident) = ptr_expr {
      // Look up the pointer's symbol
      if let Some(ptr_symbol) = self
        .symbols
        .lookup_var_symbol(ptr_ident.name())
        .unwrap_or_else(|e| {
          ice!(
            "infer_value_at_type: lookup_var_symbol('{}') failed: {}",
            ptr_ident.name(),
            e
          )
        })
      {
        // Check if we know what type this pointer points to
        if let Some(source_var_name) = &ptr_symbol.pointer_to_type {
          // Look up the source variable to get its type
          if let Some(source_symbol) = self
            .symbols
            .lookup_var_symbol(source_var_name)
            .unwrap_or_else(|e| {
              ice!(
                "infer_value_at_type: lookup_var_symbol('{}') failed: {}",
                source_var_name,
                e
              )
            })
          {
            return source_symbol.data_type.clone();
          }
        }
      }
    }

    "unknown".to_string()
  }

  /// Validate that negative integer literals cannot be assigned to unsigned types.
  /// Examples:
  ///   `var a as u64 = -1` → ERROR: Cannot assign negative literal to unsigned type
  ///   `var a as i64 = -1` → OK: Negative literals allowed for signed types
  /// Validate that literal values fit in the declared type's range.
  /// Covers both unsigned (`u8`, `u16`, etc.) and signed (`i8`, `i16`, etc.) types.
  fn validate_literal_range(
    &mut self,
    declared_type: &str,
    expr: &Expr,
    location: &SourceLocation,
  ) {
    // Extract the numeric literal value.
    // For UintLiteral, we can't fit in i64 — store in u64 and handle separately.
    match expr {
      Expr::UintLiteral(lit) => {
        match declared_type {
          "u64" => (), // UintLiteral always fits u64
          "u8" | "u16" | "u32" => {
            let max: u64 = match declared_type {
              "u8" => u8::MAX as u64,
              "u16" => u16::MAX as u64,
              "u32" => u32::MAX as u64,
              _ => unreachable!(),
            };
            if lit.value > max {
              self.add_error(
                format!(
                  "Literal value {} is out of range for type '{}' (valid range: 0..{})",
                  lit.value, declared_type, max
                ),
                location,
              );
            }
          }
          _ => (), // UintLiteral in signed context — let conversion handle it
        }
      }
      Expr::IntLiteral(lit) => {
        self.validate_int_literal_range(lit.value, declared_type, location);
      }
      Expr::HexLiteral(lit) => {
        let value = match u64::from_str_radix(
          lit.value.trim_start_matches("0x").trim_start_matches("0X"),
          16,
        ) {
          Ok(v) => v,
          Err(_) => {
            ice!(
              "Failed to parse hex literal '{}' in range validation — parser should have validated this",
              lit.value
            );
          }
        };
        // Hex literals are unsigned; validate only the 8-bit `byte`/`u8` range
        // here (wider unsigned types are handled by the general conversion checks).
        match declared_type {
          "byte" | "u8" if value > u8::MAX as u64 => {
            self.add_error(
              format!(
                "Literal value 0x{:X} is out of range for type '{}' (valid range: 0x00..0xFF)",
                value, declared_type
              ),
              location,
            );
          }
          _ => (), // Wider unsigned or signed contexts: let conversion handle it.
        }
      }
      // Negated literals: `-5` now parses as `Unary(Neg, IntLiteral(5))` since `-`
      // is a prefix operator. Validate the negated value against the declared type.
      Expr::Unary(un) if matches!(un.operator, UnaryOp::Neg) => {
        self.validate_negated_literal_range(declared_type, &un.operand, location);
      }
      _ => (),
    }
  }

  /// Validate a negated numeric literal (`-<literal>`) against a declared type.
  fn validate_negated_literal_range(
    &mut self,
    declared_type: &str,
    operand: &Expr,
    location: &SourceLocation,
  ) {
    match operand {
      Expr::IntLiteral(lit) => match lit.value.checked_neg() {
        Some(negated) => self.validate_int_literal_range(negated, declared_type, location),
        None => self.add_error(
          format!(
            "Negated literal -{} is out of range for type '{}'",
            lit.value, declared_type
          ),
          location,
        ),
      },
      Expr::UintLiteral(lit) => {
        // `-<u64 literal>` is negative. It fits in i64 only when the magnitude is
        // at most 2^63 (yielding i64::MIN); larger magnitudes overflow every type.
        let max_negatable = (i64::MAX as u64) + 1; // 2^63
        if lit.value <= max_negatable {
          let negated = -(lit.value as i128);
          self.validate_int_literal_range(negated as i64, declared_type, location);
        } else {
          self.add_error(
            format!(
              "Negated literal -{} is out of range for type '{}'",
              lit.value, declared_type
            ),
            location,
          );
        }
      }
      // Negated float literals have no integer range concern: float→float never
      // overflows the representable range, and float→int is rejected by the type
      // checker (a float literal may only narrow to another float type).
      Expr::FloatLiteral(_) => {}
      _ => {}
    }
  }

  fn validate_int_literal_range(
    &mut self,
    value: i64,
    declared_type: &str,
    location: &SourceLocation,
  ) {
    match declared_type {
      "u8" => {
        if value < 0 {
          self.add_error(
            format!("Cannot assign negative integer {} to unsigned type 'u8'. Use a signed type like i8 instead.", value),
            location,
          );
        } else if value > u8::MAX as i64 {
          self.add_error(
            format!(
              "Literal value {} is out of range for type 'u8' (valid range: 0..{})",
              value,
              u8::MAX
            ),
            location,
          );
        }
      }
      "u16" => {
        if value < 0 {
          self.add_error(
            format!("Cannot assign negative integer {} to unsigned type 'u16'. Use a signed type like i16 instead.", value),
            location,
          );
        } else if value > u16::MAX as i64 {
          self.add_error(
            format!(
              "Literal value {} is out of range for type 'u16' (valid range: 0..{})",
              value,
              u16::MAX
            ),
            location,
          );
        }
      }
      "u32" => {
        if value < 0 {
          self.add_error(
            format!("Cannot assign negative integer {} to unsigned type 'u32'. Use a signed type like i32 instead.", value),
            location,
          );
        } else if value > u32::MAX as i64 {
          self.add_error(
            format!(
              "Literal value {} is out of range for type 'u32' (valid range: 0..{})",
              value,
              u32::MAX
            ),
            location,
          );
        }
      }
      "u64" => {
        if value < 0 {
          self.add_error(
            format!("Cannot assign negative integer {} to unsigned type 'u64'. Use a signed type like i64 instead.", value),
            location,
          );
        }
        // Positive IntLiteral always fits in u64 (i64::MAX < u64::MAX).
        // UintLiteral always fits in u64 by definition.
      }
      "i8" => {
        if value < i8::MIN as i64 || value > i8::MAX as i64 {
          self.add_error(
            format!(
              "Literal value {} is out of range for type 'i8' (valid range: {}..{})",
              value,
              i8::MIN,
              i8::MAX
            ),
            location,
          );
        }
      }
      "i16" => {
        if value < i16::MIN as i64 || value > i16::MAX as i64 {
          self.add_error(
            format!(
              "Literal value {} is out of range for type 'i16' (valid range: {}..{})",
              value,
              i16::MIN,
              i16::MAX
            ),
            location,
          );
        }
      }
      "i32" => {
        if value < i32::MIN as i64 || value > i32::MAX as i64 {
          self.add_error(
            format!(
              "Literal value {} is out of range for type 'i32' (valid range: {}..{})",
              value,
              i32::MIN,
              i32::MAX
            ),
            location,
          );
        }
      }
      "i64" => {
        // i64 is the default literal type — always fits
      }
      _ => {}
    }
  }

  /// Validate that every expression in the entire AST has a concrete type.
  /// This is a pipeline safety net: any "unknown" type means the analyzer failed
  /// to infer a type, and the compiler must abort before IR generation can propagate
  /// the "unknown" into debug output or code generation.
  pub fn validate_all_expression_types(&mut self, program: &Program) {
    for stmt in &program.statements {
      self.validate_expr_types_in_stmt(stmt);
    }
  }

  /// Recursively check all expressions within a statement.
  fn validate_expr_types_in_stmt(&mut self, stmt: &Stmt) {
    match stmt {
      Stmt::VarDef(def) => {
        if let Some(value) = &def.value {
          self.validate_expr_type(value, &def.location);
        }
      }
      Stmt::Assign(assign) => {
        self.validate_expr_type(&assign.value, &assign.location);
      }
      Stmt::LexiconAssign(assign) => {
        self.validate_expr_type(&assign.key, &assign.location);
        self.validate_expr_type(&assign.container, &assign.location);
        self.validate_expr_type(&assign.value, &assign.location);
      }
      Stmt::LexiconRemove(remove) => {
        self.validate_expr_type(&remove.key, &remove.location);
        self.validate_expr_type(&remove.container, &remove.location);
      }
      Stmt::Grow(grow) => {
        self.validate_expr_type(&grow.amount, &grow.location);
        self.validate_expr_type(&grow.value, &grow.location);
        for index in &grow.indices {
          self.validate_expr_type(index, &grow.location);
        }
      }
      Stmt::Shrink(shrink) => {
        self.validate_expr_type(&shrink.amount, &shrink.location);
        for index in &shrink.indices {
          self.validate_expr_type(index, &shrink.location);
        }
      }
      Stmt::CompoundAssign(ca) => {
        self.validate_expr_type(&ca.value, &ca.location);
      }
      Stmt::If(if_stmt) => {
        self.validate_expr_type(&if_stmt.condition.expr, &if_stmt.location);
        for s in &if_stmt.then_branch {
          self.validate_expr_types_in_stmt(s);
        }
        for (cond, body) in &if_stmt.else_if_branches {
          self.validate_expr_type(&cond.expr, &cond.location);
          for s in body {
            self.validate_expr_types_in_stmt(s);
          }
        }
        if let Some(else_body) = &if_stmt.else_branch {
          for s in else_body {
            self.validate_expr_types_in_stmt(s);
          }
        }
      }
      Stmt::When(when_stmt) => {
        self.validate_expr_type(&when_stmt.condition.expr, &when_stmt.location);
        for s in &when_stmt.body {
          self.validate_expr_types_in_stmt(s);
        }
        if let Some(else_body) = &when_stmt.else_branch {
          for s in else_body {
            self.validate_expr_types_in_stmt(s);
          }
        }
      }
      Stmt::MoveOn(_) | Stmt::MissingCode(_) => {
        // No-op statements: nothing to validate
      }
      Stmt::IndirectCall(call) => {
        self.validate_expr_type(&call.target, &call.location);
        for arg in &call.arguments {
          self.validate_expr_type(arg, &call.location);
        }
      }
      Stmt::Loop(loop_stmt) => {
        if let Some(cond) = &loop_stmt.pre_condition {
          self.validate_expr_type(&cond.expr, &loop_stmt.location);
        }
        if let Some(cond) = &loop_stmt.post_condition {
          self.validate_expr_type(&cond.expr, &loop_stmt.location);
        }
        for s in &loop_stmt.body {
          self.validate_expr_types_in_stmt(s);
        }
      }
      Stmt::Return(ret) => {
        if let Some(val) = &ret.value {
          self.validate_expr_type(val, &ret.location);
        }
      }
      Stmt::FnCall(fc) => {
        for arg in &fc.arguments {
          self.validate_expr_type(arg, &fc.location);
        }
      }
      Stmt::Stdout(out) => {
        self.validate_expr_type(&out.value, &out.location);
      }
      Stmt::Stderr(err) => {
        self.validate_expr_type(&err.value, &err.location);
      }
      Stmt::Log(log) => {
        self.validate_expr_type(&log.value, &log.location);
      }
      Stmt::Debug(debug) => {
        self.validate_expr_type(&debug.value, &debug.location);
      }
      Stmt::Assert(assert) => {
        self.validate_expr_type(&assert.condition, &assert.location);
      }
      Stmt::Alert(alert) => {
        self.validate_expr_type(&alert.value, &alert.location);
      }
      Stmt::Release(release) => {
        self.validate_expr_type(&release.pointer, &release.location);
      }
      Stmt::OnExit(on_exit) => {
        self.validate_expr_types_in_stmt(&on_exit.body);
      }
      Stmt::ValueAtAssign(va) => {
        self.validate_expr_type(&va.value, &va.location);
      }
      Stmt::FnDef(_fn_def) => {
        // Function bodies are already fully validated by the main analyzer.
        // Skip recursive walk to avoid false positives for function parameters
        // (whose types require the fn_info_cache, not just the symbol table).
      }
      Stmt::AddError(ae) => {
        self.validate_expr_type(&ae.value, &ae.location);
      }
      Stmt::Switch(switch_stmt) => {
        self.validate_expr_type(&switch_stmt.value, &switch_stmt.location);
        for case in &switch_stmt.cases {
          for s in &case.body {
            self.validate_expr_types_in_stmt(s);
          }
        }
        if let Some(default_body) = &switch_stmt.default_case {
          for s in default_body {
            self.validate_expr_types_in_stmt(s);
          }
        }
      }
      // Stmts with no expressions to validate:
      Stmt::Use(_)
      | Stmt::TypeDef(_)
      | Stmt::EnumDef(_)
      | Stmt::UnsafeDecl(_)
      | Stmt::FnSignature(_)
      | Stmt::ExitLoop(_)
      | Stmt::ExitProgram(_)
      | Stmt::Rewind(_)
      | Stmt::Stdin(_)
      | Stmt::CtIf(_)
      | Stmt::CtFail(_)
      | Stmt::CtWarn(_)
      | Stmt::CtWhen(_)
      | Stmt::CtMatch(_)
      | Stmt::CtSwitch(_)
      | Stmt::Doc(_)
      | Stmt::Comment(_)
      | Stmt::AlertErrors(_)
      | Stmt::Match(_)
      | Stmt::TestSuite(_) => {}
    }
  }

  /// Check a single expression and its sub-expressions for "unknown" type.
  /// Only validates identifiers and function calls — expression nodes like Binary/Unary
  /// derive their type from operands and may legitimately return "unknown" without context.
  fn validate_expr_type(&mut self, expr: &Expr, location: &SourceLocation) {
    // Recursively check sub-expressions first
    match expr {
      Expr::Binary(bin) => {
        self.validate_expr_type(&bin.left, location);
        self.validate_expr_type(&bin.right, location);
      }
      Expr::Unary(un) => {
        self.validate_expr_type(&un.operand, location);
      }
      Expr::FnCallExpr(fc) => {
        for arg in &fc.arguments {
          self.validate_expr_type(arg, location);
        }
      }
      Expr::Identifier(id) => {
        // Identifiers must resolve to a known type
        let id_type = self.expr_type(expr);
        if id_type == "unknown" {
          self.add_error(
            format!(
              "Type inference failed: '{}' is not defined or its type cannot be determined. \
               Check that the variable or function is declared.",
              id.name()
            ),
            location,
          );
        }
      }
      Expr::ArrayLiteral(arr) => {
        for elem in &arr.elements {
          self.validate_expr_type(elem, location);
        }
        if let Some(val_expr) = &arr.fill {
          self.validate_expr_type(val_expr, location);
        }
        if let Some(count_expr) = &arr.fill_count {
          self.validate_expr_type(count_expr, location);
        }
      }
      Expr::ArrayIndex(ai) => {
        for idx in &ai.indices {
          self.validate_expr_type(idx, location);
        }
      }
      Expr::MemberAccess(ma) => {
        // Enum-variant access (`Shape.Point`): the object is a type name, not a
        // value, so skip validating it as a variable.
        if self
          .enum_variant_access_type(&ma.object, &ma.member.node)
          .is_none()
        {
          self.validate_expr_type(&ma.object, location);
        }
      }
      Expr::Grouped(inner) => {
        self.validate_expr_type(inner, location);
      }
      Expr::Conversion(conv) => {
        self.validate_expr_type(&conv.operand, location);
      }
      Expr::StringLiteral(sl) => {
        for part in &sl.parts {
          if let StringPart::EmbeddedValue(expr_inner) = part {
            self.validate_expr_type(expr_inner, location);
          }
        }
      }
      // Bare literals and compiler constants are always valid
      _ => {}
    }
  }

  /// Infer the type of an expression.
  pub fn expr_type(&mut self, expr: &Expr) -> String {
    self.expr_type_with_context(expr, None)
  }

  /// Type inference with optional context (declared type).
  /// When context is provided, standalone literals will infer their type from context.
  /// When context is None, literals return "unknown" to force explicit casting in expressions.
  pub fn expr_type_with_context(&mut self, expr: &Expr, context: Option<&str>) -> String {
    match expr {
      Expr::Binary(bin) => {
        let left_type = self.expr_type_with_context(&bin.left, context);
        match bin.operator {
          BinaryOp::Eq
          | BinaryOp::NotEq
          | BinaryOp::Lt
          | BinaryOp::LtEq
          | BinaryOp::Gt
          | BinaryOp::GtEq
          | BinaryOp::And
          | BinaryOp::Or
          | BinaryOp::Xor => "bool".to_string(),
          BinaryOp::Add | BinaryOp::Sub => {
            // Pointer arithmetic special cases
            if left_type.to_lowercase() == "pointer" {
              match bin.operator {
                BinaryOp::Add => {
                  // ptr + u64 → pointer
                  "pointer".to_string()
                }
                BinaryOp::Sub => {
                  // ptr - u64 → pointer, ptr - ptr → i64
                  let right_type = self.expr_type_with_context(&bin.right, None);
                  if right_type.to_lowercase() == "pointer" {
                    "i64".to_string() // ptr - ptr returns signed i64
                  } else {
                    "pointer".to_string() // ptr - u64 returns pointer
                  }
                }
                _ => unreachable!(),
              }
            } else {
              left_type
            }
          }
          BinaryOp::Mul => {
            // A scalar × array yields the array's type (LDP-0003 §3.7): with a
            // literal on the left (`2 * xs`) the result is still the array, not
            // the literal's own type. Two arrays multiply as matrices: matrix ×
            // matrix keeps rank 2, and matrix × vector drops to rank 1.
            let left_rank = TypeInference::dynamic_array_rank(&left_type);
            let right_type = self.expr_type_with_context(&bin.right, None);
            let right_rank = TypeInference::dynamic_array_rank(&right_type);
            match (left_rank, right_rank) {
              (Some(2), Some(1)) => match TypeInference::dynamic_array_element_type(&left_type) {
                Some(element) => TypeInference::render_array_type(1, element),
                None => left_type,
              },
              (Some(_), Some(_)) => left_type,
              (Some(_), None) => left_type,
              (None, Some(_)) => right_type,
              (None, None) => left_type,
            }
          }
          _ => {
            // Dot product: an array dot yields its element type (LDP-0003
            // §3.7); a scalar dot is scalar × scalar.
            if bin.operator == BinaryOp::Dot {
              if let Some(element) = TypeInference::dynamic_array_element_type(&left_type) {
                return element.to_string();
              }
              return left_type;
            }
            // A cross product keeps its operand type: a rank-1 array of three
            // elements (§3.7). Scalar operands are rejected by semantic
            // analysis.
            if bin.operator == BinaryOp::Cross {
              return left_type;
            }
            left_type
          }
        }
      }
      Expr::Unary(un) => match un.operator {
        UnaryOp::Not => {
          // `not` on an array is the component-wise negation of its boolean
          // elements, so its result is the array (LDP-0003 §3.7).
          let operand_type = self.expr_type_with_context(&un.operand, context);
          if TypeInference::dynamic_array_rank(&operand_type).is_some() {
            operand_type
          } else {
            "bool".to_string()
          }
        }
        UnaryOp::TypeOf | UnaryOp::UnitOf => "text".to_string(),
        UnaryOp::SizeOf => "u64".to_string(),
        UnaryOp::PointerTo => {
          if let Some(records) = self.function_operand_records(un) {
            if let Some(qualified) = self.symbols.pointer_resolution(&un.location)
              && let Ok(Some(record)) = self.symbols.lookup_function_record(&qualified)
            {
              return Self::function_type_string_from_record(&record);
            }
            if records.len() == 1 {
              return Self::function_type_string_from_record(&records[0]);
            }
            if let Some(ctx) = context.filter(|c| is_function_type_str(c)) {
              let matching = Self::matching_function_records(&records, ctx);
              if let Some(record) = matching.first() {
                return Self::function_type_string_from_record(record);
              }
            }
            if let Some(record) = records.first() {
              return Self::function_type_string_from_record(record);
            }
          }
          "pointer".to_string()
        }
        UnaryOp::RefTo => {
          // `ref to x` has type `ref of <x's type>`; a pure text/binary literal
          // yields `readonly ref of text/binary`. An `inline` field already
          // reads as a reference over its own bytes (LDP-0003 §3.2.3), so
          // `ref to s.values` is that same reference, not a second wrapper.
          if let Some(literal_type) = Self::static_literal_reference_type(&un.operand) {
            return format!("readonly ref of {literal_type}");
          }
          let operand_type = self.expr_type_with_context(&un.operand, context);
          if self.is_inline_field_access(&un.operand) {
            operand_type
          } else {
            format!("ref of {operand_type}")
          }
        }
        UnaryOp::CopyOf => {
          // `copy of x` strips the reference wrapper: the result is the owning
          // target type; on an owning value it is an explicit deep copy of the
          // same type (LDP-0013 §3.1.4).
          let operand_type = self.expr_type_with_context(&un.operand, context);
          match TypeInference::strip_reference_prefix(&operand_type) {
            Some((_, inner)) => inner.to_string(),
            None => operand_type,
          }
        }
        UnaryOp::UnsafeValueAt => self.infer_value_at_type(&un.operand),
        UnaryOp::ValueAt => {
          // Safe `value at r` reads the reference's target (LDP-0012 §3.3.5).
          let operand_type = self.expr_type_with_context(&un.operand, context);
          match Self::ref_wrapper(&operand_type) {
            Some((_readonly, target)) => target.to_string(),
            None => "unknown".to_string(),
          }
        }
        UnaryOp::ValueOf => {
          // `value of expr` strips the optional wrapper:
          //   value of (T?) → T
          //   value of (T) → T (error reported in visit_unary)
          let inner_type = self.expr_type_with_context(&un.operand, context);
          if is_key_in_expression(&un.operand) || is_optional_owning_type(&inner_type) {
            TypeInference::optional_inner_type(&inner_type).to_string()
          } else {
            // Non-optional value_of is an error, but we'll report it in visit_unary
            // which has mutable self access. Return inner type for now.
            inner_type
          }
        }
        _ => self.expr_type_with_context(&un.operand, context),
      },
      Expr::Identifier(id) if id.is_pi() => {
        // `π` is a reserved built-in constant, folded to a context-typed float
        // literal: `f16`/`f32`/`f64` from context, otherwise `f64`.
        match context {
          Some(ctx) if matches!(ctx, "f16" | "f32" | "f64") => ctx.to_string(),
          _ => "f64".to_string(),
        }
      }
      Expr::Identifier(id) => {
        let name = id.name();
        self
          .symbols
          .lookup_var_type(name)
          .or_else(|| {
            // Check if this is a zero-argument function (e.g., enum variant, or a
            // suite function referenced as an identifier). A zero-parameter
            // function's qualified name is its simple name, so the exact record
            // lookup cannot be confused by overloads.
            let resolved = self.resolve_fn_name(name);
            self
              .symbols
              .lookup_function_record(&resolved)
              .unwrap_or_else(|e| {
                ice!(
                  "expr_type_with_context: lookup_function_record('{}') failed: {}",
                  resolved,
                  e
                )
              })
              .filter(|record| record.parameters.is_empty())
              .map(|record| record.return_type)
          })
          .unwrap_or_else(|| "unknown".to_string())
      }
      Expr::IntLiteral(_) => {
        // Signed literals infer type from context ONLY if context is numeric, otherwise unknown
        if let Some(ctx) = context {
          // Only accept numeric contexts for numeric literals
          if matches!(
            ctx,
            "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f16" | "f32" | "f64"
          ) {
            ctx.to_string()
          } else {
            "unknown".to_string()
          }
        } else {
          "unknown".to_string()
        }
      }
      Expr::FloatLiteral(_) => {
        // Float literals default to f64 when no context is provided.
        // With context, they only infer to other float types (f16/f32/f64).
        if let Some(ctx) = context {
          if matches!(ctx, "f16" | "f32" | "f64") {
            ctx.to_string()
          } else {
            "f64".to_string()
          }
        } else {
          "f64".to_string()
        }
      }
      Expr::UintLiteral(_) => {
        // Unsigned literals infer type from context ONLY if context is numeric or pointer, otherwise unknown
        if let Some(ctx) = context {
          // Only accept numeric or pointer contexts for unsigned literals
          if matches!(
            ctx,
            "i8"
              | "i16"
              | "i32"
              | "i64"
              | "u8"
              | "u16"
              | "u32"
              | "u64"
              | "f16"
              | "f32"
              | "f64"
              | "pointer"
          ) {
            ctx.to_string()
          } else {
            "unknown".to_string()
          }
        } else {
          "unknown".to_string()
        }
      }
      Expr::HexLiteral(_) => {
        // Hex literals are unsigned, infer from context ONLY if context is numeric,
        // otherwise unknown. `0x50` is a numeric literal; a single byte is `0x[50]`.
        if let Some(ctx) = context {
          // Only accept numeric contexts for numeric literals
          if matches!(
            ctx,
            "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f16" | "f32" | "f64"
          ) {
            ctx.to_string()
          } else {
            "unknown".to_string()
          }
        } else {
          "unknown".to_string()
        }
      }
      Expr::BinaryLiteral(lit) => {
        // A multi-byte literal is always `binary`; a single byte is the raw
        // byte literal `0x[50]`, which is `byte` unless the expected type is
        // `binary` (one-byte binary) or a wrapper around it.
        if lit.bytes.len() == 1 {
          let target = context.map(|ctx| {
            let mut ty = ctx.trim();
            ty = TypeInference::optional_inner_type(ty);
            if let Some((_readonly, inner)) = TypeInference::strip_reference_prefix(ty) {
              ty = inner;
            }
            ty
          });
          match target {
            Some("binary") => "binary".to_string(),
            _ => "byte".to_string(),
          }
        } else {
          "binary".to_string()
        }
      }
      Expr::CharLiteral(_) => "char".to_string(),
      Expr::BoolLiteral(_) => "bool".to_string(),
      Expr::StringLiteral(_) => "text".to_string(),
      Expr::Allocate(_) => "pointer".to_string(),
      Expr::ArrayLiteral(arr) => {
        // Handle fill syntax: [fill with value]
        // For the new syntax, the array type must come from the declaration
        // The literal itself doesn't determine the dimensions
        if arr.fill.is_some() {
          // Can't infer type from [fill with value] alone
          // Type must come from the annotation
          "[]".to_string()
        } else if let Some(first) = arr.elements.first() {
          // A literal is one array layer, so its rendering is the `array of T`
          // spelling. A nested literal consumes one layer of the declared
          // context, which lets element literals infer the declared width
          // (`2D array of i32 = [[1, 2], …]` infers `i32` for each element).
          // An optional declared type (`array of i32?`) wraps the array, not its
          // elements, so the literal infers against the inner array spelling.
          let array_context = match context {
            Some(ctx) if is_optional_owning_type(ctx) => {
              Some(TypeInference::optional_inner_type(ctx))
            }
            Some(ctx) => Some(ctx),
            None => None,
          };
          let element_context = array_context
            .and_then(TypeInference::dynamic_array_element_type)
            .map(str::to_string);
          let element_type =
            self.expr_type_with_context(first, element_context.as_deref().or(array_context));
          format!("array of {element_type}")
        } else {
          "[]".to_string()
        }
      }
      Expr::LexiconLiteral(lit) => {
        // The declared lexicon type supplies the key and value context for the
        // entries; without a declaration the first value infers the value type.
        let declared = match context {
          Some(ctx) if is_lexicon_type_str(ctx) => Some(ctx.to_string()),
          _ => match self.current_assignment_type.as_deref() {
            Some(ctx) if is_lexicon_type_str(ctx) => Some(ctx.to_string()),
            _ => None,
          },
        };
        let value_context = declared
          .as_deref()
          .and_then(lexicon_type_parts)
          .map(|(_, value)| value.to_string());
        if let Some(first) = lit.entries.first() {
          let _key_type = self.expr_type_with_context(&first.key, Some("text"));
          let value_type = self.expr_type_with_context(&first.value, value_context.as_deref());
          match declared {
            Some(ctx) => ctx,
            None => format!("lexicon of text to {value_type}"),
          }
        } else {
          // An empty literal is typed contextually from its declaration or
          // assignment target (LDP-0005 §2, criterion 11). A speculative type
          // query without context reports `unknown`; the declaration path
          // reports the missing-context diagnostic.
          match declared {
            Some(ctx) => ctx,
            None => "unknown".to_string(),
          }
        }
      }
      Expr::KeyIn(key_in) => {
        let container_type = self.expr_type_with_context(&key_in.container, None);
        match lexicon_parts_with_reference(&container_type) {
          Some((_key, value)) => format!("{value}?"),
          None => "unknown".to_string(),
        }
      }
      Expr::Exists(_) => "bool".to_string(),
      Expr::FnCallExpr(fn_call) => {
        let fn_name = fn_call.target.node.last().map(|s| s.as_str()).unwrap_or("");
        // First check if it's the built-in text constructor
        if fn_name == "text" {
          return "text".to_string();
        }
        // Check if it's the built-in binary constructor
        if fn_name == "binary" {
          return "binary".to_string();
        }
        // Check if it's a type constructor
        if let Some(type_def) = self.symbols.lookup_type(fn_name) {
          return type_def.name.clone();
        }
        // `transpose` is a built-in array operation: a rank-2 operand gives a
        // rank-2 result of the same element type (LDP-0003 §3.7).
        if fn_name == "transpose" {
          let argument_type = match fn_call.arguments.first() {
            Some(argument) => self.expr_type_with_context(argument, None),
            None => "unknown".to_string(),
          };
          if TypeInference::dynamic_array_rank(&argument_type) == Some(2)
            && let Some(element) = TypeInference::dynamic_array_element_type(&argument_type)
          {
            return TypeInference::render_array_type(2, element);
          }
          return "unknown".to_string();
        }
        // `determinant` gives the element type; `inverse` gives the optional
        // form of the rank-2 array (LDP-0003 §3.7).
        if fn_name == "determinant" || fn_name == "inverse" {
          let argument_type = match fn_call.arguments.first() {
            Some(argument) => self.expr_type_with_context(argument, None),
            None => "unknown".to_string(),
          };
          if TypeInference::dynamic_array_rank(&argument_type) == Some(2)
            && let Some(element) = TypeInference::dynamic_array_element_type(&argument_type)
          {
            return if fn_name == "determinant" {
              element.to_string()
            } else {
              format!("{}?", TypeInference::render_array_type(2, element))
            };
          }
          return "unknown".to_string();
        }
        // The built-in `abs` returns its argument's type.
        if fn_name == "abs" && self.is_builtin_abs() {
          return match fn_call.arguments.first() {
            Some(argument) => self.expr_type_with_context(argument, context),
            None => "unknown".to_string(),
          };
        }
        // Otherwise look up as a function (resolving a suite function name first).
        // Overloads resolve by argument types and units (T-007).
        let resolved_fn_name = self.resolve_fn_name(fn_name);
        match self.resolve_call_signature(fn_call, &resolved_fn_name) {
          FunctionResolution::Found(record) => record.return_type,
          FunctionResolution::Ambiguous(records) => records
            .first()
            .map(|record| record.return_type.clone())
            .unwrap_or_else(|| "unknown".to_string()),
          FunctionResolution::NotFound(records) => {
            if let Some(record) = records.first() {
              record.return_type.clone()
            } else {
              self
                .symbols
                .get_all_symbol_tables()
                .unwrap_or_else(|e| ice!("get_all_symbol_tables failed: {}", e))
                .get(&VarScope::Global)
                .and_then(|t| t.get(&resolved_fn_name))
                .map(|sym| sym.data_type.clone())
                .unwrap_or_else(|| "unknown".to_string())
            }
          }
        }
      }
      Expr::IndirectCall(call) => {
        let target_type = self.expr_type_with_context(&call.target, None);
        match parse_function_type_info(&target_type) {
          Some(info) => match info.return_type {
            Some(return_type) => return_type,
            None => "nothing".to_string(),
          },
          None => "unknown".to_string(),
        }
      }
      Expr::MemberAccess(acc) => {
        // Enum-variant access (`Shape.Point`): return the enum type directly.
        if let Some(enum_type) = self.enum_variant_access_type(&acc.object, &acc.member.node) {
          return enum_type;
        }
        // Module-qualified access (`math.e`): resolve the exported symbol's type.
        if let Some(member_type) = self.module_member_access_type(&acc.object, &acc.member.node) {
          return member_type;
        }
        let object_type_raw = self.expr_type_with_context(&acc.object, context);
        let object_readonly = match Self::ref_wrapper(&object_type_raw) {
          Some((readonly, _)) => readonly,
          None => false,
        };
        let through_readonly =
          object_readonly || self.expr_reads_through_readonly_reference(&acc.object);
        let effective_object = Self::effective_type_through_reference(&object_type_raw);
        // An `inline` array field reads as a **reference** over its own bytes
        // (LDP-0003 §3.2.2): `ref of array of T` / `ref of ND array of T`.
        if let Some(declared) = self.inline_field_type(&effective_object, &acc.member.node) {
          let readonly = if through_readonly { "readonly " } else { "" };
          return format!("{readonly}ref of {declared}");
        }
        // A reference is read through for its target's members: `r.bytes` on a
        // `ref of text` is the text's `bytes` word (LDP-0003 §3.1.4).
        let object_type = Self::effective_type_through_reference(&object_type_raw);
        if is_array_type_str(&object_type) {
          // Array introspection (LDP-0003 §2.1.3, §4.2.14): the total element
          // count, the per-dimension extents, the rank, the payload address, and
          // (rank 1 only) the spare capacity. The descriptor retains `count` and
          // `count_i` words, but those are representation names, not source-level
          // members.
          match acc.member.node.as_str() {
            "elements" => "u64".to_string(),
            "dimensions" => "array of u64".to_string(),
            "rank" => "u64".to_string(),
            "ptr" => "pointer".to_string(),
            "capacity" => {
              // A rectangular array is always compact, so it has no spare
              // capacity and the property is rank-1 only (LDP-0003 §2.1.3).
              // `visit_member_access` reports the violation once; a type query
              // must not report it again, and a `write` operand never asks for
              // this type at all.
              if TypeInference::dynamic_array_rank(&object_type) == Some(1) {
                "u64".to_string()
              } else {
                "unknown".to_string()
              }
            }
            // An unknown array member is reported by `visit_member_access`,
            // which every member access passes through, whatever the
            // surrounding statement asks for.
            _ => "unknown".to_string(),
          }
        } else if is_lexicon_type_str(&object_type) {
          // A lexicon exposes exactly one read-only property: `.elements`
          // (LDP-0005 §2.2, Count). Every other member is rejected by
          // `visit_member_access`.
          match acc.member.node.as_str() {
            "elements" => "u64".to_string(),
            _ => "unknown".to_string(),
          }
        } else if let Some(type_def) = self.symbols.lookup_type(&object_type) {
          // Look up the field type in the type definition. A reference-typed
          // field keeps its declared capability; projecting through a
          // `readonly ref` holder turns any reference field into a `readonly`
          // reference so the capability survives the projection.
          type_def
            .fields
            .iter()
            .find(|(name, _, _, _, _)| name == &acc.member.node)
            .map(|(_, ty, _, _, _)| {
              let ty = ty.clone();
              if through_readonly && let Some((_ro, target)) = Self::ref_wrapper(&ty) {
                format!("readonly ref of {target}")
              } else {
                ty
              }
            })
            .unwrap_or_else(|| {
              self.add_error(
                format!(
                  "Field '{}' not found in type '{}'",
                  acc.member.node, object_type
                ),
                &acc.location,
              );
              "unknown".to_string()
            })
        } else {
          "unknown".to_string()
        }
      }
      Expr::ArrayIndex(idx) => {
        let arr_type = self.expr_type_with_context(&idx.array, context);
        // Each dynamic-array layer consumes its own rank of indices. Consuming
        // fewer than the rank leaves a lower-rank rectangular array (an lvalue
        // designating a row or plane, LDP-0003 §2.1.7); consuming more reaches
        // the element type and a scalar stops the walk.
        TypeInference::index_result_type(&arr_type, idx.indices.len())
      }
      Expr::CompilerConst(_) => "text".to_string(),
      Expr::Grouped(inner) => self.expr_type_with_context(inner, context),
      Expr::Conversion(conv) => TypeInference::type_name_to_string(&conv.target_type),
      Expr::HasValue(_) => "bool".to_string(),
      Expr::HasNoValue(_) => "bool".to_string(),
      Expr::NothingExpr => {
        // `nothing` has type T? where T is determined by context.
        if let Some(ctx) = context
          && is_optional_owning_type(ctx)
        {
          ctx.to_string()
        } else if let Some(ctx) = context
          && ctx == "nothing"
        {
          "nothing".to_string()
        } else {
          "unknown".to_string()
        }
      }
      Expr::HasErrors => "bool".to_string(),
      Expr::LastError => "text".to_string(),
      Expr::TryPropagate(inner) => {
        let inner_type = self.expr_type_with_context(inner, context);
        TypeInference::optional_inner_type(&inner_type).to_string()
      }
    }
  }

  /// Compute the resulting unit of an expression.
  pub fn expr_unit(&mut self, expr: &Expr) -> ExprUnit {
    let mut unit_errors = Vec::new();
    let mut computer = UnitComputer::new(self.symbols, &self.array_var_extents, &mut unit_errors);
    let unit = computer.expr_unit(expr);

    // Add collected unit errors to the analyzer's error list
    self.errors.extend(unit_errors);

    unit
  }

  /// True when the expression is provably a non-empty lexicon at this point
  /// (a non-empty literal or a variable initialized from one and not mutated).
  fn is_provably_nonempty_lexicon(&self, expr: &Expr) -> bool {
    match expr {
      Expr::Grouped(inner) => self.is_provably_nonempty_lexicon(inner),
      Expr::LexiconLiteral(literal) => !literal.entries.is_empty(),
      Expr::Identifier(id) => self.flow.nonempty_lexicons.contains(id.name()),
      _ => false,
    }
  }

  /// Reject a direct structural mutation of a lexicon while its own traversal
  /// is active (LDP-0005 §3.5, criterion 31; criterion 52 for a traversed
  /// element/reference). The diagnostic names both the mutation and the active
  /// traversal. Reference receivers resolve through their known origin paths;
  /// unknown-origin references match by tracked identity, and a global mutation
  /// of the same lexicon type is conservatively rejected for an unknown-origin
  /// traversal (criterion 52).
  fn check_active_traversal_mutation(
    &mut self,
    container: &Expr,
    container_type: &str,
    location: &SourceLocation,
  ) {
    if self.active_traversals.is_empty() {
      return;
    }
    let Some(path) = StoragePath::of_expr(container) else {
      if let Some(root) = lvalue_root_name(container) {
        self.check_active_traversal_root(&root, location);
      }
      return;
    };
    let candidates = self.resolve_path_candidates(&path);
    let container_is_reference = Self::is_reference_typed_str(container_type);
    let origin = if container_is_reference {
      self.origin_of_reference_expr(container)
    } else {
      self.resolve_origin_for_path(&path)
    };
    let effective_type = Self::effective_type_through_reference(container_type);
    let mutation_root = lvalue_root_name(container).unwrap_or_else(|| path.root.clone());
    let receiver_unknown_ref = matches!(
      origin,
      ReferenceOrigin::Unknown | ReferenceOrigin::UnknownRoot(_)
    ) || self.path_has_unknown_reference_projection(&path);

    let mut matched: Option<SourceLocation> = None;
    for active in &self.active_traversals {
      let mut hit = candidates.iter().any(|candidate| {
        active
          .paths
          .iter()
          .any(|active_path| candidate.overwrites(active_path))
      });
      if !hit
        && let ReferenceOrigin::UnknownRoot(identity) = &origin
        && (active.unknown_identities.iter().any(|id| id == identity)
          || active.paths.iter().any(|p| p.root == *identity))
      {
        hit = true;
      }
      if !hit && active.unknown_origin && effective_type == active.lexicon_type {
        let touches_global = candidates
          .iter()
          .any(|candidate| self.root_denotes_global(&candidate.root));
        // An unknown reference origin can alias another reference or a global
        // slot of the same lexicon type. A plain local owning variable is
        // provably distinct when the traversal identity is a reference
        // parameter, so criterion 32's "different lexicon" stays allowed; a
        // truly unconstrained unknown origin (an alias through a field or a
        // branch merge) conservatively rejects every same-typed receiver.
        if receiver_unknown_ref || touches_global || active.unknown_identities.is_empty() {
          hit = true;
        }
      }
      if hit {
        matched = Some(active.location.clone());
        break;
      }
    }
    let Some(traversal_location) = matched else {
      return;
    };
    self.add_error(
      format!(
        "cannot mutate lexicon '{}' while it is being traversed (traversal at line {}, \
         column {}); copy the lexicon, mutate the copy, and write it back after the loop \
         (LDP-0005 §3.5, criterion 31)",
        mutation_root, traversal_location.line, traversal_location.col
      ),
      location,
    );
  }

  /// Reject a storage write that replaces a path identifying an active lexicon
  /// traversal or its containing storage (LDP-0005 criteria 31c and 52).
  fn check_active_traversal_path_write(&mut self, path: &StoragePath, location: &SourceLocation) {
    if self.active_traversals.is_empty() {
      return;
    }
    let candidates = self.resolve_path_candidates(path);
    let target_type = self.effective_path_type(path);
    let root_unknown_ref = self.path_has_unknown_reference_projection(path);
    let mut matched: Option<(String, SourceLocation)> = None;
    for active in &self.active_traversals {
      let mut hit = candidates.iter().any(|candidate| {
        active
          .paths
          .iter()
          .any(|active_path| candidate.overwrites(active_path))
      });
      if !hit
        && active.unknown_origin
        && target_type.as_deref() == Some(active.lexicon_type.as_str())
      {
        let touches_global = candidates
          .iter()
          .any(|candidate| self.root_denotes_global(&candidate.root));
        if root_unknown_ref || touches_global || active.unknown_identities.is_empty() {
          hit = true;
        }
      }
      if hit {
        matched = Some((active.root().to_string(), active.location.clone()));
        break;
      }
    }
    let Some((root, traversal_location)) = matched else {
      return;
    };
    self.add_error(
      format!(
        "cannot mutate lexicon '{root}' while it is being traversed (traversal at line {}, \
         column {}); copy the lexicon, mutate the copy, and write it back after the loop \
         (LDP-0005 §3.5, criterion 31)",
        traversal_location.line, traversal_location.col
      ),
      location,
    );
  }

  /// Reject a whole-variable reassignment of a variable that roots an active
  /// traversal (criterion 31c; rewriting a containing binding also moves or
  /// replaces a traversed element/reference, criterion 52).
  fn check_active_traversal_root(&mut self, root: &str, location: &SourceLocation) {
    let mut matched: Option<SourceLocation> = None;
    for active in &self.active_traversals {
      let mut hit = active.paths.iter().any(|path| path.root == root);
      if !hit {
        match self.flow.reference_origins.get(root) {
          Some(ReferenceOrigin::Path(origin)) => {
            hit = active.paths.iter().any(|active_path| {
              origin.overwrites(active_path)
                || active_path.overwrites(origin)
                || active_path.root == origin.root
            });
          }
          Some(ReferenceOrigin::UnknownRoot(identity)) => {
            hit = active.unknown_identities.iter().any(|id| id == identity)
              || active.paths.iter().any(|path| path.root == *identity);
          }
          _ => {}
        }
      }
      if hit {
        matched = Some(active.location.clone());
        break;
      }
    }
    let Some(traversal_location) = matched else {
      return;
    };
    self.add_error(
      format!(
        "cannot mutate lexicon '{root}' while it is being traversed (traversal at line {}, \
         column {}); copy the lexicon, mutate the copy, and write it back after the loop \
         (LDP-0005 §3.5, criterion 31)",
        traversal_location.line, traversal_location.col
      ),
      location,
    );
  }

  /// Enforce traversal safety for a function call inside an active traversal
  /// (LDP-0005 §3.5): Q1 (reference-parameter mutation summaries) and Q2
  /// (global-reachability summaries), both interprocedural.
  fn check_traversal_call(&mut self, fn_call: &FnCall) {
    if self.active_traversals.is_empty() {
      return;
    }
    let Some(fn_name) = fn_call.target.node.last() else {
      return;
    };
    let display_name = self.resolve_fn_name(fn_name);
    let resolved = self
      .symbols
      .call_resolution(&fn_call.location)
      .unwrap_or_else(|| display_name.clone());
    let Some(fn_info) = self.symbols.lookup_function(&resolved) else {
      // Type constructors, builtins, and unresolved names are not user functions.
      return;
    };
    let Some(summary) =
      crate::semantic_analysis::lexicon_effects::summarize_function(self.symbols, &resolved)
    else {
      return;
    };

    let active_traversals = self.active_traversals.clone();
    for active in active_traversals {
      let mut reasons: Vec<String> = Vec::new();
      for (param_index, param) in fn_info.parameters.iter().enumerate() {
        let param_type = TypeInference::type_name_to_string(&param.type_annotation);
        if !Self::is_reference_typed_str(&param_type) {
          continue;
        }
        if !summary.mutated_ref_params.contains(&param_index) {
          continue;
        }
        let Some(argument) = fn_call.arguments.get(param_index) else {
          continue;
        };
        if !self.argument_overlaps_traversal(argument, &active) {
          continue;
        }
        reasons.push(format!(
          "'{display_name}' can mutate the traversed lexicon through reference parameter '{}'",
          param.name.node
        ));
      }

      for path in &active.paths {
        let canonical = self.canonicalize_storage_path(path);
        if self.root_may_be_global(&canonical.root) {
          let global_name = canonical.root.clone();
          if summary.mutated_globals.contains(&global_name) {
            reasons.push(format!(
              "'{display_name}' can mutate the traversed global lexicon '{global_name}'"
            ));
          } else if summary.opaque_global {
            reasons.push(format!(
              "'{display_name}' reaches an imported function whose global effect cannot be proven safe"
            ));
          }
        }
      }

      if active.unknown_origin && summary.opaque_global {
        reasons.push(format!(
          "'{display_name}' reaches an imported function whose global effect cannot be proven safe"
        ));
      }
      if active.unknown_origin {
        for global in &summary.mutated_globals {
          if let Some(global_type) = self.symbols.lookup_var_type(global)
            && global_type == active.lexicon_type
          {
            reasons.push(format!(
              "'{display_name}' can mutate a global lexicon of the traversed lexicon's type \
               '{0}' through the global namespace",
              global
            ));
            break;
          }
        }
      }

      reasons.sort();
      reasons.dedup();
      if reasons.is_empty() {
        continue;
      }
      self.add_error(
        format!(
          "cannot call '{display_name}' while lexicon '{}' is being traversed (traversal at \
           line {}, column {}): {}; copy the lexicon, mutate the copy, and write it back \
           after the loop (LDP-0005 §3.5, criterion 31)",
          active.root(),
          active.location.line,
          active.location.col,
          reasons.join("; ")
        ),
        &fn_call.location,
      );
    }
  }

  /// True when a call argument may alias the traversed lexicon storage.
  /// `ref to x` unwraps to its origin; existing reference values resolve through
  /// their tracked origin (or retained unknown identity). A same-target-type
  /// global mutation/argument is conservatively treated as aliasing when the
  /// traversal origin is unknown (criterion 52).
  fn argument_overlaps_traversal(&mut self, argument: &Expr, active: &ActiveTraversal) -> bool {
    let origins = self.reference_argument_origins(argument);
    let argument_type = self.expr_type(argument);
    let argument_target = Self::effective_type_through_reference(&argument_type);
    let active_may_be_global = active
      .paths
      .iter()
      .any(|path| self.root_may_be_global(&path.root));

    for origin in origins {
      match origin {
        ReferenceOrigin::Path(path) => {
          if active
            .paths
            .iter()
            .any(|active_path| path.overwrites(active_path) || active_path.overwrites(&path))
          {
            return true;
          }
          if active.unknown_origin
            && self.root_denotes_global(&path.root)
            && !argument_target.is_empty()
            && argument_target == active.lexicon_type
          {
            return true;
          }
        }
        ReferenceOrigin::UnknownRoot(identity) => {
          if active.unknown_identities.iter().any(|id| id == &identity)
            || active.paths.iter().any(|path| path.root == identity)
          {
            return true;
          }
          // Another reference parameter (or a copy of one) can alias the
          // traversed reference when the traversal origin is unknown or may be
          // a global, even if it carries a distinct identity.
          if (active.unknown_origin || active_may_be_global)
            && !argument_target.is_empty()
            && argument_target == active.lexicon_type
          {
            return true;
          }
        }
        ReferenceOrigin::Unknown => {
          // An untracked reference origin (for example a reference read out of
          // a struct field, or a branch-merged binding) may alias any storage
          // of the same target type, including a local traversed lexicon.
          if !argument_target.is_empty() && argument_target == active.lexicon_type {
            return true;
          }
        }
      }
    }
    false
  }

  /// The unknown identity a reference root ultimately derives from (following
  /// local copies back to the reference parameter that introduced it).
  fn reference_root_identity(&self, root: &str) -> String {
    match self.flow.reference_origins.get(root) {
      Some(ReferenceOrigin::UnknownRoot(identity)) => identity.clone(),
      _ => root.to_string(),
    }
  }

  /// True when a root may denote module-global storage (or an unknown-origin
  /// reference that may alias caller globals). Locals and by-value parameters
  /// cannot be reached through the global namespace.
  fn root_may_be_global(&self, root: &str) -> bool {
    if let Some(ReferenceOrigin::Path(origin)) = self.flow.reference_origins.get(root) {
      return self.root_denotes_global(&origin.root);
    }
    if self.var_is_reference_typed(root) {
      return true;
    }
    self.root_denotes_global(root)
  }

  /// True when `root` denotes module-global storage in the current function:
  /// it is neither a reference-typed variable, a local, nor any other
  /// parameter.
  fn root_denotes_global(&self, root: &str) -> bool {
    !self.var_is_reference_typed(root)
      && !(self.symbols.is_local_variable(root)
        || self.symbols.is_parameter_in_current_function(root))
  }

  /// Canonicalise a `StoragePath` by rewriting a module-qualified global path
  /// (`helper.g[1]` -> `g[1]`, dropping the module alias step).
  fn canonical_global_path(&self, path: &StoragePath) -> StoragePath {
    if let Some(PathStep::Field(member)) = path.steps.first()
      && self.is_module_imported_variable(&path.root, member)
    {
      return StoragePath {
        root: member.clone(),
        steps: path.steps[1..].to_vec(),
      };
    }
    path.clone()
  }

  /// Record replacement writes reaching long-lived storage through reference
  /// arguments at a call site. The callee summary records paths relative to
  /// each reference parameter; composing them with a resolved global/suite
  /// origin lets the whole-module borrow check see cross-function invalidation
  /// of count-carrying references to globals.
  fn record_call_reference_replacements(&mut self, fn_call: &FnCall) {
    let Some(fn_name) = fn_call.target.node.last() else {
      return;
    };
    let resolved = self
      .symbols
      .call_resolution(&fn_call.location)
      .unwrap_or_else(|| self.resolve_fn_name(fn_name));
    let Some(summary) =
      crate::semantic_analysis::lexicon_effects::summarize_function(self.symbols, &resolved)
    else {
      return;
    };
    if summary.replaced_ref_params.is_empty() {
      return;
    }
    for replaced in &summary.replaced_ref_params {
      let Some(argument) = fn_call.arguments.get(replaced.param_index) else {
        continue;
      };
      for origin in self.reference_argument_origins(argument) {
        if let ReferenceOrigin::Path(origin_path) = origin {
          let composed = self.canonicalize_storage_path(&origin_path.compose(&replaced.steps));
          self.record_shared_mutation_path(&composed, &fn_call.location);
        }
      }
    }
  }

  /// Enforce the receiver freeze for lexicon mutations (LDP-0005 §2.2.1,
  /// criteria 9 and 51, rev 38): a call during receiver or operand evaluation
  /// whose summary can replace a frozen path or origin storage slot is a
  /// compile-time error at the call site. Lexicon content mutations are
  /// permitted operand side effects and are not replacement writes in the
  /// summary.
  fn check_receiver_freeze_call(&mut self, fn_call: &FnCall) {
    if self.active_receiver_freezes.is_empty() {
      return;
    }
    let Some(fn_name) = fn_call.target.node.last() else {
      return;
    };
    let display_name = self.resolve_fn_name(fn_name);
    let resolved = self
      .symbols
      .call_resolution(&fn_call.location)
      .unwrap_or_else(|| display_name.clone());
    let Some(fn_info) = self.symbols.lookup_function(&resolved) else {
      return;
    };
    let Some(summary) =
      crate::semantic_analysis::lexicon_effects::summarize_function(self.symbols, &resolved)
    else {
      return;
    };

    let contexts = self.active_receiver_freezes.clone();
    for context in contexts {
      let mut violation: Option<(String, String)> = None;

      for replaced in &summary.replaced_ref_params {
        if violation.is_some() {
          break;
        }
        let Some(argument) = fn_call.arguments.get(replaced.param_index) else {
          continue;
        };
        let Some(param) = fn_info.parameters.get(replaced.param_index) else {
          continue;
        };
        let param_type = TypeInference::type_name_to_string(&param.type_annotation);
        let param_target = Self::effective_type_through_reference(&param_type);
        let arg_origins = self.reference_argument_origins(argument);
        let arg_type = self.expr_type(argument);
        let arg_target = Self::effective_type_through_reference(&arg_type);
        let mut identity_paths_cover_unknown = false;

        for origin in &arg_origins {
          match origin {
            ReferenceOrigin::Path(origin_path) => {
              let write_path =
                self.canonicalize_storage_path(&origin_path.compose(&replaced.steps));
              for frozen in &context.paths {
                if write_path.overwrites(&self.canonicalize_storage_path(&frozen.path)) {
                  violation = Some((
                    format!(
                      "'{display_name}' can replace a value through reference parameter '{}'",
                      param.name.node
                    ),
                    frozen.label.clone(),
                  ));
                  break;
                }
              }
            }
            ReferenceOrigin::UnknownRoot(identity) => {
              let frozen_identity = self.reference_root_identity(identity);
              let relative_write = StoragePath {
                root: identity.clone(),
                steps: replaced.steps.clone(),
              };
              let mut matched_frozen_root = false;
              for frozen in &context.paths {
                if self.reference_root_identity(&frozen.path.root) == frozen_identity {
                  matched_frozen_root = true;
                  let frozen_relative = StoragePath {
                    root: identity.clone(),
                    steps: frozen.path.steps.clone(),
                  };
                  if relative_write.overwrites(&frozen_relative) {
                    violation = Some((
                      format!(
                        "'{display_name}' can replace a value through reference parameter '{}' \
                         which may alias the frozen origin",
                        param.name.node
                      ),
                      frozen.label.clone(),
                    ));
                    break;
                  }
                }
              }
              if matched_frozen_root {
                identity_paths_cover_unknown = true;
              }
              if violation.is_none() && !matched_frozen_root {
                for frozen in &context.paths {
                  let matches_target = frozen.target_type.as_deref().is_some_and(|target| {
                    target == param_target || (!arg_target.is_empty() && target == arg_target)
                  });
                  if matches_target {
                    violation = Some((
                      format!(
                        "'{display_name}' can replace a value through reference parameter '{}' \
                         which may alias the frozen origin",
                        param.name.node
                      ),
                      frozen.label.clone(),
                    ));
                    break;
                  }
                }
              }
            }
            ReferenceOrigin::Unknown => {
              for frozen in &context.paths {
                let matches_target = frozen.target_type.as_deref().is_some_and(|target| {
                  target == param_target || (!arg_target.is_empty() && target == arg_target)
                });
                if matches_target {
                  violation = Some((
                    format!(
                      "'{display_name}' can replace a value through reference parameter '{}' \
                       which may alias the frozen origin",
                      param.name.node
                    ),
                    frozen.label.clone(),
                  ));
                  break;
                }
              }
            }
          }
          if violation.is_some() {
            break;
          }
        }

        if violation.is_none() && !identity_paths_cover_unknown {
          for unknown in &context.unknown_origins {
            if unknown.target_type == param_target
              || (!arg_target.is_empty() && unknown.target_type == arg_target)
            {
              violation = Some((
                format!(
                  "'{display_name}' can replace a value through reference parameter '{}' \
                   that may alias the frozen origin slot",
                  param.name.node
                ),
                unknown.label.clone(),
              ));
              break;
            }
          }
        }
      }

      if violation.is_none() {
        for replaced in &summary.replaced_globals {
          if violation.is_some() {
            break;
          }
          let global_write = StoragePath {
            root: replaced.root.clone(),
            steps: replaced.steps.clone(),
          };
          let global_type = self.symbols.lookup_var_type(&replaced.root);
          for unknown in &context.unknown_origins {
            if global_type.as_deref() == Some(unknown.target_type.as_str()) {
              violation = Some((
                format!(
                  "'{display_name}' can replace the global '{}' whose target type matches the \
                   frozen origin slot",
                  replaced.root
                ),
                unknown.label.clone(),
              ));
              break;
            }
          }
          if violation.is_some() {
            break;
          }
          for frozen in &context.paths {
            let frozen_path = self.canonicalize_storage_path(&frozen.path);
            let direct =
              self.root_denotes_global(&frozen_path.root) && global_write.overwrites(&frozen_path);
            // A frozen reference-variable path whose origin is unknown could
            // alias a replaced global of the same target type.
            let aliased = self.root_is_unknown_reference(&frozen_path.root)
              && frozen
                .target_type
                .as_deref()
                .is_some_and(|target| global_type.as_deref().is_some_and(|gt| target == gt));
            if direct || aliased {
              violation = Some((
                format!(
                  "'{display_name}' can replace the global '{}'",
                  replaced.root
                ),
                frozen.label.clone(),
              ));
              break;
            }
          }
        }
      }

      if violation.is_none() && summary.opaque_global {
        for frozen in &context.paths {
          if self.root_may_be_global(&self.canonicalize_storage_path(&frozen.path).root) {
            violation = Some((
              format!(
                "'{display_name}' reaches an imported function whose global effect cannot be proven safe"
              ),
              frozen.label.clone(),
            ));
            break;
          }
        }
        if violation.is_none()
          && let Some(unknown) = context.unknown_origins.first()
        {
          violation = Some((
            format!(
              "'{display_name}' reaches an imported function whose global effect cannot be proven safe"
            ),
            unknown.label.clone(),
          ));
        }
      }

      if let Some((reason, label)) = violation {
        self.add_error(
          format!(
            "freeze violation: cannot call '{display_name}' while the {label} is frozen by the \
             {} at line {}, column {}: {reason} (LDP-0005 §2.2.1, criterion 51)",
            context.operation, context.location.line, context.location.col
          ),
          &fn_call.location,
        );
      }
    }
  }

  /// Raw declared type of a storage path (without stripping a final reference
  /// wrapper). Used to tell a reference-valued projection from an owning one.
  fn path_declared_type(&self, path: &StoragePath) -> Option<String> {
    let mut current = self.symbols.lookup_var_type(&path.root)?;
    for step in &path.steps {
      current = Self::effective_type_through_reference(&current);
      match step {
        PathStep::Field(field) => {
          let simple = current
            .rsplit_once('.')
            .map(|(_, simple)| simple.to_string())
            .unwrap_or(current);
          let type_info = self.symbols.lookup_type(&simple)?;
          current = type_info
            .fields
            .iter()
            .find(|(name, ..)| name == field)
            .map(|(_, ty, ..)| ty.clone())?;
        }
        PathStep::Index(_) => {
          current = TypeInference::index_result_type(&current, 1);
        }
      }
    }
    Some(current)
  }

  /// Effective (reference-unwrapped) type of a storage path.
  fn effective_path_type(&self, path: &StoragePath) -> Option<String> {
    self
      .path_declared_type(path)
      .map(|ty| Self::effective_type_through_reference(&ty))
  }

  /// True when following `path` dereferences a reference whose origin is not
  /// statically tracked: an unknown reference root, or a reference-typed field
  /// or element (whose stored reference value can point anywhere).
  fn path_has_unknown_reference_projection(&self, path: &StoragePath) -> bool {
    let Some(mut current) = self.symbols.lookup_var_type(&path.root) else {
      return false;
    };
    let root_known = matches!(
      self.flow.reference_origins.get(&path.root),
      Some(ReferenceOrigin::Path(_))
    );
    let mut first_step = true;
    for step in &path.steps {
      if let Some((_, target)) = Self::ref_wrapper(&current) {
        if first_step {
          if !root_known {
            return true;
          }
        } else {
          return true;
        }
        current = target.to_string();
      }
      first_step = false;
      match step {
        PathStep::Field(field) => {
          let simple = current
            .rsplit_once('.')
            .map(|(_, simple)| simple.to_string())
            .unwrap_or(current);
          let Some(type_info) = self.symbols.lookup_type(&simple) else {
            return false;
          };
          let Some(field_type) = type_info
            .fields
            .iter()
            .find(|(name, ..)| name == field)
            .map(|(_, ty, ..)| ty.clone())
          else {
            return false;
          };
          current = field_type;
        }
        PathStep::Index(_) => {
          current = TypeInference::index_result_type(&current, 1);
        }
      }
    }
    if Self::is_reference_typed_str(&current) {
      if path.steps.is_empty() {
        return self.root_is_unknown_reference(&path.root);
      }
      return true;
    }
    false
  }

  /// Add the frozen entries for one receiver/array storage path, including any
  /// resolved reference-origin storage slot and an unknown-origin marker when
  /// the reference's origin cannot be proven concretely (LDP-0005 rev 38).
  #[allow(clippy::too_many_arguments)]
  fn add_receiver_freeze_paths(
    &self,
    paths_out: &mut Vec<FrozenReceiverPath>,
    unknown_out: &mut Vec<UnknownFrozenOrigin>,
    path: &StoragePath,
    base_label: String,
    target_type: Option<String>,
  ) {
    let canonical = self.canonicalize_storage_path(path);
    let raw_type = self.path_declared_type(path);
    let effective_type = target_type
      .clone()
      .or_else(|| self.effective_path_type(path));
    paths_out.push(FrozenReceiverPath {
      path: canonical.clone(),
      label: base_label.clone(),
      target_type: effective_type.clone(),
    });
    for origin in self.resolve_path_candidates(path) {
      if origin == canonical {
        continue;
      }
      let origin_type = self
        .effective_path_type(&origin)
        .or_else(|| effective_type.clone());
      let label = format!(
        "origin storage slot '{}' of {}",
        Self::render_storage_path(&origin),
        base_label
      );
      if !paths_out
        .iter()
        .any(|entry| entry.path == origin && entry.label == label)
      {
        paths_out.push(FrozenReceiverPath {
          path: origin,
          label,
          target_type: origin_type,
        });
      }
    }

    let root_ref_known = self.var_is_reference_typed(&path.root)
      && matches!(
        self.flow.reference_origins.get(&path.root),
        Some(ReferenceOrigin::Path(_))
      );
    let nested_unknown_reference = self.path_has_unknown_reference_projection(path);
    let is_reference_storage = raw_type
      .as_deref()
      .is_some_and(Self::is_reference_typed_str)
      || self.var_is_reference_typed(&path.root);
    if (is_reference_storage && !root_ref_known) || nested_unknown_reference {
      let label = format!("origin storage slot of {base_label}");
      let mut slot_types: Vec<String> = Vec::new();
      if let Some(root_decl) = self.symbols.lookup_var_type(&path.root) {
        let root_type = Self::effective_type_through_reference(&root_decl);
        if !root_type.is_empty() {
          slot_types.push(root_type);
        }
      }
      if let Some(ty) =
        effective_type.or_else(|| raw_type.map(|ty| Self::effective_type_through_reference(&ty)))
        && !ty.is_empty()
        && !slot_types.contains(&ty)
      {
        slot_types.push(ty);
      }
      for ty in slot_types {
        if !unknown_out
          .iter()
          .any(|entry| entry.target_type == ty && entry.label == label)
        {
          unknown_out.push(UnknownFrozenOrigin {
            target_type: ty,
            label: label.clone(),
          });
        }
      }
    }
  }

  /// Start a receiver-freeze context for a lexicon mutation (LDP-0005 §2.2.1).
  /// For a compound receiver the outer array paths are frozen before the
  /// receiver expression is evaluated (so an index expression cannot invalidate
  /// the array); a simple receiver gets no context until it is captured.
  /// Returns the stack mark to truncate back to after the operation.
  fn begin_receiver_freeze(
    &mut self,
    receiver: Option<&ReceiverPaths>,
    operation: &'static str,
    location: &SourceLocation,
  ) -> usize {
    let mark = self.active_receiver_freezes.len();
    if let Some(info) = receiver
      && !info.arrays.is_empty()
    {
      let mut paths = Vec::new();
      let mut unknown_origins = Vec::new();
      for (path, display) in &info.arrays {
        self.add_receiver_freeze_paths(
          &mut paths,
          &mut unknown_origins,
          path,
          format!("outer array '{display}'"),
          None,
        );
      }
      self.active_receiver_freezes.push(ActiveReceiverFreeze {
        operation,
        location: location.clone(),
        paths,
        unknown_origins,
      });
    }
    mark
  }

  /// Add the captured receiver path once the receiver (or, for a compound
  /// receiver, the selected element) has been evaluated. The freeze then
  /// covers key and value operand evaluation.
  fn capture_receiver_freeze(
    &mut self,
    receiver: Option<&ReceiverPaths>,
    container: &Expr,
    container_type: &str,
    operation: &'static str,
    location: &SourceLocation,
    mark: usize,
  ) {
    let Some(info) = receiver else {
      return;
    };
    let base_label = if info.arrays.is_empty() {
      format!("receiver '{}'", info.display)
    } else {
      format!("captured element '{}'", info.display)
    };
    let target_type = Self::effective_type_through_reference(container_type);
    let mut paths = Vec::new();
    let mut unknown_origins = Vec::new();
    self.add_receiver_freeze_paths(
      &mut paths,
      &mut unknown_origins,
      &info.full,
      base_label.clone(),
      Some(target_type.clone()),
    );
    // A reference-typed receiver expression whose origin is not tracked (e.g. a
    // reference held in a struct field) still freezes an unknown-origin slot.
    if Self::is_reference_typed_str(container_type)
      && !matches!(
        self.origin_of_reference_expr(container),
        ReferenceOrigin::Path(_)
      )
    {
      let ty = target_type;
      if !ty.is_empty() {
        let label = format!("origin storage slot of {base_label}");
        if !unknown_origins
          .iter()
          .any(|entry| entry.target_type == ty && entry.label == label)
        {
          unknown_origins.push(UnknownFrozenOrigin {
            target_type: ty,
            label,
          });
        }
      }
    }
    if info.arrays.is_empty() {
      self.active_receiver_freezes.push(ActiveReceiverFreeze {
        operation,
        location: location.clone(),
        paths,
        unknown_origins,
      });
    } else if let Some(context) = self.active_receiver_freezes.get_mut(mark) {
      context.paths.extend(paths);
      context.unknown_origins.extend(unknown_origins);
    }
  }

  /// True when `expr` is a lexicon read (`k in lex` or `value of k in lex`),
  /// which yields an optional value rather than a mutable lvalue (LDP-0005 §6,
  /// criterion 48).
  fn is_lexicon_read_expression(expr: &Expr) -> bool {
    match expr {
      Expr::KeyIn(_) => true,
      Expr::Grouped(inner) => Self::is_lexicon_read_expression(inner),
      Expr::Unary(unary) if matches!(unary.operator, UnaryOp::ValueOf) => {
        Self::is_lexicon_read_expression(&unary.operand)
      }
      _ => false,
    }
  }

  /// Fold a compile-time text key to its string value. Used for the lexicon
  /// literal duplicate-key check (LDP-0005 §2, §3.3, criterion 1): constant
  /// keys include string literals, constant text variables, and computed keys
  /// that constant folding evaluates (`"a" ~ "b"`).
  fn constant_text_expression(&mut self, expr: &Expr) -> Option<String> {
    match self.expr_const_value_typed(expr, Some("text")) {
      EvalResult::Value(ConstValue::Text(text)) => Some(text),
      _ => None,
    }
  }

  /// Check that argument units match declared parameter units.
  fn check_fn_call_param_units(&mut self, fn_call: &FnCall) {
    let fn_name = fn_call.target.node.last().map(|s| s.as_str()).unwrap_or("");

    // Check if it's the built-in text constructor (no units to check)
    if fn_name == "text" || fn_name == "binary" {
      return; // Built-in text/binary constructors don't have parameter units
    }

    // `transpose` is a built-in array operation: it has no function symbol to
    // look up, and its result carries its argument's unit (LDP-0003 §3.7).
    if fn_name == "transpose" {
      return;
    }

    // `determinant` / `inverse` are built-in array operations too; their units
    // are computed from the argument in `UnitComputer`.
    if fn_name == "determinant" || fn_name == "inverse" {
      return;
    }

    // The built-in `abs` preserves its argument's type and unit.
    if fn_name == "abs" && self.is_builtin_abs() {
      return;
    }

    // Check if it's a type constructor — validate field units against argument units
    if let Some(type_info) = self.symbols.lookup_type(fn_name) {
      if fn_call.arguments.len() != type_info.fields.len() {
        self.add_error(
          format!(
            "Type '{}' expects {} argument(s) but got {}",
            fn_name,
            type_info.fields.len(),
            fn_call.arguments.len()
          ),
          &fn_call.location,
        );
        return;
      }

      for (i, ((field_name, field_type, field_unit, _is_private, _is_inline), arg)) in type_info
        .fields
        .iter()
        .zip(fn_call.arguments.iter())
        .enumerate()
      {
        // A reference-typed field accepts only a compatible reference: owning
        // values never convert implicitly into references (LDP-0013 §3.1.4).
        if TypeInference::type_string_contains_reference(field_type) {
          let arg_type = self.expr_type(arg);
          if !Self::is_reference_typed_str(&arg_type) {
            let allow_unknown = arg_type == "unknown" && matches!(arg, Expr::Identifier(_))
              || arg_type == "unknown"
                && matches!(arg, Expr::Grouped(inner) if matches!(inner.as_ref(), Expr::Identifier(_)));
            if !allow_unknown {
              let arg_desc = if arg_type == "unknown" {
                "an untyped owning value".to_string()
              } else {
                format!("an owning value '{arg_type}'")
              };
              self.add_error(
                format!(
                  "Argument {} for reference field '{}' is {}; pass a reference explicitly \
                   with `ref to {}` (LDP-0012 §3.2)",
                  i + 1,
                  field_name,
                  arg_desc,
                  ExpressionAnalyzer::expr_to_string(arg)
                ),
                &fn_call.location,
              );
            }
          } else if !TypeInference::types_compatible(field_type, &arg_type) {
            self.add_error(
              format!(
                "Argument {} type mismatch for field '{}': expected '{}' but got '{}'",
                i + 1,
                field_name,
                field_type,
                arg_type
              ),
              &fn_call.location,
            );
          }
        }
        if let Some(declared_unit) = field_unit {
          let declared = ExprUnit::from_string(declared_unit);
          let arg_unit = self.expr_unit(arg);

          if !ExprUnit::same_unit(&declared, &arg_unit) {
            self.add_error(
              format!(
                "Argument {} unit mismatch for field '{}': expected {} but got {}",
                i + 1,
                field_name,
                declared.display(),
                arg_unit.display(),
              ),
              &fn_call.location,
            );
          }
        }
      }
      return;
    }

    let resolved_fn_name = self.resolve_fn_name(fn_name);
    let record = match self.resolve_call_signature(fn_call, &resolved_fn_name) {
      FunctionResolution::Found(record) => *record,
      FunctionResolution::Ambiguous(records) => {
        self.add_error(
          format!(
            "Ambiguous call to '{}': multiple overloads match the arguments ({}). Add explicit conversions to select one.",
            fn_name,
            Self::candidate_signatures(&records)
          ),
          &fn_call.location,
        );
        return;
      }
      FunctionResolution::NotFound(records) => {
        if records.is_empty() {
          if let Some(var_type) = self.symbols.lookup_var_type(fn_name)
            && is_function_type_str(&var_type)
          {
            self.add_error(
              format!(
                "Function '{}' is not defined; '{}' is a function pointer variable - call it \
                 with `call {}(...)`",
                fn_name, fn_name, fn_name
              ),
              &fn_call.location,
            );
            return;
          }
          self.add_error(
            format!("Function '{}' is not defined", fn_name),
            &fn_call.location,
          );
        } else {
          self.add_error(
            format!(
              "No overload of '{}' matches the argument types and units; candidates: {}",
              fn_name,
              Self::candidate_signatures(&records)
            ),
            &fn_call.location,
          );
        }
        return;
      }
    };
    let fn_info = record.fn_info();

    // The FFI unit rule distinguishes imported (foreign) parameters from Lale
    // ones (LDP-0003 §4.2.5). A declared unit is checked for both; the
    // "unitless foreign parameter" warning applies only at the boundary.
    let is_foreign = record.linkage == "import";

    if fn_call.arguments.len() != fn_info.parameters.len() {
      self.add_error(
        format!(
          "Function '{}' expects {} argument(s) but got {}",
          fn_name,
          fn_info.parameters.len(),
          fn_call.arguments.len()
        ),
        &fn_call.location,
      );
      return;
    }

    for (i, (param, arg)) in fn_info
      .parameters
      .iter()
      .zip(fn_call.arguments.iter())
      .enumerate()
    {
      // Reference arguments are strict: a reference-typed parameter takes a
      // reference of the same target (writable may narrow to readonly). An
      // owning value never converts implicitly — the caller writes `ref to x`
      // (LDP-0012 §3.2). An existing reference value forwards directly. A pure
      // `text`/`binary` literal has static storage, so it remains valid directly
      // where a `readonly ref` of that type is expected (LDP-0012 §3.6 rule 2).
      let param_type_str = TypeInference::type_name_to_string(&param.type_annotation);
      let arg_type = self.expr_type(arg);
      if Self::is_reference_typed_str(&param_type_str) {
        if !Self::is_reference_typed_str(&arg_type) {
          let literal_reference_argument =
            Self::static_literal_reference_type(arg).is_some_and(|literal_type| {
              matches!(
                TypeInference::strip_reference_prefix(&param_type_str),
                Some((true, target))
                  if target.eq_ignore_ascii_case(literal_type)
                    || (literal_type.eq_ignore_ascii_case("byte")
                      && target.eq_ignore_ascii_case("binary"))
              )
            });
          let allow_unknown = arg_type == "unknown" && matches!(arg, Expr::Identifier(_))
            || arg_type == "unknown"
              && matches!(arg, Expr::Grouped(inner) if matches!(inner.as_ref(), Expr::Identifier(_)));
          if !literal_reference_argument && !allow_unknown {
            let arg_desc = if arg_type == "unknown" {
              "an untyped owning value".to_string()
            } else {
              format!("an owning value '{arg_type}'")
            };
            self.add_error(
              format!(
                "Argument {} for reference parameter '{}' is {}; pass a reference \
                 explicitly with `ref to {}` (LDP-0012 §3.2)",
                i + 1,
                param.name.node,
                arg_desc,
                ExpressionAnalyzer::expr_to_string(arg)
              ),
              &fn_call.location,
            );
          }
        } else if !TypeInference::types_compatible(&param_type_str, &arg_type) {
          self.add_error(
            format!(
              "Argument {} type mismatch for parameter '{}': expected '{}' but got '{}'. \
               References do not convert implicitly: a writable reference is required here, \
               or pass a value of the declared reference type (LDP-0012 §3.2)",
              i + 1,
              param.name.node,
              param_type_str,
              arg_type
            ),
            &fn_call.location,
          );
        }
      } else if TypeInference::strip_reference_prefix(&arg_type).is_some() {
        // An owning parameter needs an owned value. `copy of r` is the explicit
        // spelling; a reference never converts implicitly (LDP-0013 §3.1.4).
        let detail = if TypeInference::dynamic_array_rank(&param_type_str).is_some() {
          "a reference is not implicitly converted to an owning array, use `copy of` \
           (LDP-0013 §3.1.4)"
        } else {
          "a reference is not implicitly converted to an owning value, use `copy of` \
           (LDP-0013 §3.1.4)"
        };
        self.add_error(
          format!(
            "Argument {} for parameter '{}' is a reference; {detail}",
            i + 1,
            param.name.node
          ),
          &fn_call.location,
        );
      }
      let arg_unit = self.expr_unit(arg);
      if let Some(ref declared_unit) = param.unit {
        let declared = ExprUnit::from_string(&declared_unit.raw);

        if !ExprUnit::same_unit(&declared, &arg_unit) {
          self.add_error(
            format!(
              "Argument {} unit mismatch for parameter '{}': expected {} but got {}",
              i + 1,
              param.name.node,
              declared.display(),
              arg_unit.display(),
            ),
            &fn_call.location,
          );
        }
      } else if is_foreign && let ExprUnit::Unit(unit) = &arg_unit {
        // The foreign side cannot check a unit, so a count such as
        // `xs.elements` (<elements>) or `t.bytes` (<bytes>) would silently cross
        // the boundary unverified. The binding author can declare the unit in
        // the import signature to turn this into a checked contract.
        let argument = ExpressionAnalyzer::expr_to_string(arg);
        let param_type = TypeInference::type_name_to_string(&param.type_annotation);
        self.add_warning(
          format!(
            "unit-carrying value passed to a unitless foreign parameter\n  \
             `{argument}` has unit <{unit}>; parameter `{}` of `{fn_name}` declares no unit\n  \
             The foreign side cannot check a unit, so this mismatch is not enforced.\n  \
             To enforce it, declare the unit on the parameter in the import signature:\n    \
             {} as {param_type} in <{unit}>",
            param.name.node, param.name.node,
          ),
          &fn_call.location,
        );
      }
    }
  }

  /// Check if expression is escaping a pointer to a local variable
  /// and report an error if so. Used for return statements.
  fn check_escaping_pointer_in_return(&mut self, expr: &Expr, location: &SourceLocation) {
    {
      let mut checker =
        MemorySafetyChecker::new(self.symbols, &mut self.errors, &mut self.warnings);
      checker.check_escaping_pointer_in_return(expr, location);
    }

    // Extend the syntactic check to pointer variables that were assigned a
    // literal `pointer to <local>` earlier in this function.
    if let Expr::Identifier(id) = expr
      && let Some(source) = self.local_pointer_vars.get(id.name()).cloned()
    {
      self.add_error(
        format!(
          "Cannot return pointer to local variable '{}' (via pointer '{}'): reference would escape function scope",
          source,
          id.name()
        ),
        location,
      );
    }
  }

  /// Check if assigning to a global variable with a pointer to local.
  fn check_escaping_pointer_to_global(
    &mut self,
    expr: &Expr,
    target_name: &str,
    location: &SourceLocation,
  ) {
    {
      let mut checker =
        MemorySafetyChecker::new(self.symbols, &mut self.errors, &mut self.warnings);
      checker.check_escaping_pointer_to_global(expr, target_name, location);
    }

    // Extend to pointer variables that hold a literal `pointer to <local>`.
    // Long-lived storage means a module global or a test-suite variable: a
    // suite substitutes its scope for the global scope (`ARCHITECTURE.md
    // §4.5.7c`).
    if let Expr::Identifier(id) = expr
      && let Some(source) = self.local_pointer_vars.get(id.name()).cloned()
      && let Some(storage) = self.symbols.shared_storage_of(target_name)
    {
      self.add_error(
        format!(
          "Cannot assign pointer to local variable '{}' (via pointer '{}') to {} '{}': reference would escape function scope",
          source,
          id.name(),
          storage.noun(),
          target_name
        ),
        location,
      );
    }
  }

  /// Helper: Register variable declaration (safe or unsafe).
  #[allow(clippy::too_many_arguments)]
  fn register_variable_decl(
    &mut self,
    name: &str,
    location: &SourceLocation,
    type_annotation: Option<&TypeName>,
    unit: Option<String>,
    is_export: bool,
    is_import: bool,
    is_initialized: bool,
  ) {
    self.register_variable_decl_with_pointer(
      name,
      location,
      type_annotation,
      unit,
      is_export,
      is_import,
      is_initialized,
      None,
    );
  }

  #[allow(clippy::too_many_arguments)]
  fn register_variable_decl_with_pointer(
    &mut self,
    name: &str,
    location: &SourceLocation,
    type_annotation: Option<&TypeName>,
    unit: Option<String>,
    is_export: bool,
    is_import: bool,
    is_initialized: bool,
    pointer_to_type: Option<String>,
  ) {
    // Reject definitions of the reserved constant `π` (variables, loop
    // variables, and switch-arm bindings all register through this path).
    if self.reject_reserved_pi(name, location) {
      return;
    }

    // Use the version with dimension info to preserve array bounds for compile-time checking
    let type_str = type_annotation
      .map(TypeInference::type_name_to_string_with_dimensions)
      .unwrap_or_default();

    let linkage = if is_export {
      Linkage::Export
    } else if is_import {
      Linkage::Import
    } else {
      Linkage::Internal
    };

    // Track defined variables for unused detection (only if not exported/imported)
    if !is_export && !is_import {
      self.mark_symbol_defined(name, location.clone(), false);
    }

    if let Err(err_msg) = self.symbols.define_variable_with_pointer_type(
      self.symbols.current_scope().clone(),
      name,
      location,
      &type_str,
      unit,
      linkage,
      is_initialized,
      pointer_to_type,
    ) {
      self.add_error(err_msg, location);
    }
  }

  /// Convert a type string (e.g., "pointer", "i64", "u32") to a TypeName AST node.
  /// Used when inferring types for variables without explicit type annotations.
  fn type_string_to_type_name(type_str: &str) -> TypeName {
    let location = SourceLocation {
      line: 0,
      col: 0,
      start_pos: 0,
      end_pos: 0,
      source_file: String::new(),
    };

    if type_str.trim().starts_with("fn (")
      && let Some(mut fn_type) =
        crate::semantic_analysis::type_compatibility::parse_function_type_name(type_str)
    {
      fn_type.location = location;
      return fn_type;
    }

    // Preserve ownership wrappers in inferred type strings (`var r = ref to xs`).
    if let Some(wrapper) = parse_reference_wrapper(type_str) {
      let ownership = match wrapper.kind {
        ReferenceWrapperKind::Ref => TypeOwnership::Ref {
          readonly: wrapper.is_readonly(),
        },
        ReferenceWrapperKind::View => TypeOwnership::View {
          readonly: wrapper.is_readonly(),
        },
      };
      let mut inner = Self::type_string_to_type_name(wrapper.target);
      inner.wrap_ownership(ownership);
      inner.location = location;
      return inner;
    }

    if let Some(rest) = type_str.strip_prefix("lexicon of ")
      && let Some((key, value)) = rest.split_once(" to ")
    {
      let key = Box::new(Self::type_string_to_type_name(key));
      let value = Box::new(Self::type_string_to_type_name(value));
      return TypeName {
        base_type: BaseType::Custom("lexicon".to_string()),
        array_element: None,
        lexicon_key: Some(key),
        lexicon_value: Some(value),
        function_signature: None,
        rank: 0,
        array_dimensions: Vec::new(),
        fill_value: None,
        optional_depth: 0,
        ownership: TypeOwnership::Owned,
        nested_ownership: Vec::new(),
        location,
      };
    }

    let optional_depth = type_str.chars().rev().take_while(|c| *c == '?').count() as u32;
    let core = type_str.trim_end_matches('?');
    let base_type = match core {
      "pointer" => BaseType::Pointer,
      "i8" => BaseType::I8,
      "i16" => BaseType::I16,
      "i32" => BaseType::I32,
      "i64" => BaseType::I64,
      "u8" => BaseType::U8,
      "u16" => BaseType::U16,
      "u32" => BaseType::U32,
      "u64" => BaseType::U64,
      "f16" => BaseType::F16,
      "f32" => BaseType::F32,
      "f64" => BaseType::F64,
      "text" => BaseType::Text,
      "char" => BaseType::Char,
      "bool" => BaseType::Bool,
      _ => BaseType::Custom(core.to_string()), // Custom type names (structs, enums, etc.)
    };

    TypeName {
      base_type,
      array_element: None,
      lexicon_key: None,
      lexicon_value: None,
      function_signature: None,
      rank: 0,
      array_dimensions: vec![], // Inferred types don't track array dimensions yet
      fill_value: None,
      optional_depth,
      ownership: TypeOwnership::Owned,
      nested_ownership: Vec::new(),
      location,
    }
  }

  /// Extract the source type from a `pointer to` expression.
  /// Returns Some(type_name) if the expression is a `pointer to` operation, None otherwise.
  fn extract_pointer_source_type(expr: &Expr) -> Option<String> {
    match expr {
      Expr::Unary(unary) => {
        match unary.operator {
          UnaryOp::PointerTo => {
            // The operand tells us what type the pointer points to
            match &*unary.operand {
              Expr::Identifier(ident) => Some(ident.name().to_string()),
              _ => None,
            }
          }
          _ => None,
        }
      }
      _ => None,
    }
  }

  /// Returns Some(local_var_name) if `expr` is a literal `pointer to <local>`
  /// and the pointed-to variable is a function-local. Returns None otherwise.
  fn pointer_to_local_source(&self, expr: &Expr) -> Option<String> {
    let name = Self::extract_pointer_source_type(expr)?;
    if self.symbols.is_local_variable(&name) {
      Some(name)
    } else {
      None
    }
  }

  /// Extract the bare pointer variable name from a `value at` operand, handling
  /// the `value at (unsafe bitcast p)` AST shape. Returns None for non-identifier
  /// operands (e.g. pointer arithmetic), which are out of scope for this check.
  fn pointer_identifier_name(expr: &Expr) -> Option<&str> {
    match expr {
      Expr::Identifier(id) => Some(id.name()),
      Expr::Unary(inner) if matches!(inner.operator, UnaryOp::UnsafeBitcast) => {
        match &*inner.operand {
          Expr::Identifier(id) => Some(id.name()),
          _ => None,
        }
      }
      _ => None,
    }
  }

  /// Validate `value at ptr unsafe bitcast` for bit-width compatibility and unitless source.
  ///
  /// Due to Pratt parser precedence, the AST structure is:
  ///   ValueAt -> UnsafeBitcast -> Identifier
  /// (i.e., `value at` is outer, `unsafe bitcast` is inner, applied to the pointer identifier)
  ///
  /// Checks that:
  /// 1. The pointer source has no physical unit (bit reinterpretation is meaningless for dimensional values)
  /// 2. The pointer source type (if known) has the same bit width as the target type
  fn validate_unsafe_bitcast_compatibility(
    &mut self,
    target_type: &str,
    value_at_expr: &Expr,
    location: &SourceLocation,
  ) {
    let mut checker = MemorySafetyChecker::new(self.symbols, &mut self.errors, &mut self.warnings);
    checker.validate_unsafe_bitcast_compatibility(target_type, value_at_expr, location);
  }

  /// Analyze `unsafe bitcast expr as T` — an explicit numeric bit reinterpretation.
  ///
  /// This validates bit-width compatibility and a unitless source, then visits
  /// the inner operand directly (not through `visit_conversion`, which would
  /// reject a lossy signed↔unsigned conversion that `unsafe bitcast` makes explicit).
  fn visit_unsafe_bitcast_conversion(&mut self, conv: &ConversionExpr, location: &SourceLocation) {
    self.visit_type_name(&conv.target_type);
    self.visit_expr(&conv.operand);

    let source_type = self.expr_type(&conv.operand);
    let target_type = TypeInference::type_name_to_string(&conv.target_type);

    // Bit reinterpretation is meaningless for dimensional values.
    let source_unit = self.expr_unit(&conv.operand);
    if !source_unit.is_unitless() && !source_unit.is_unknown() {
      self.add_error(
        format!(
          "Unsafe bitcast requires unitless source: expression has unit '{}'. \
           Bit reinterpretation is meaningless for dimensional values. \
           Assign to a unitless variable first.",
          source_unit.display()
        ),
        location,
      );
    }

    // Bit-width compatibility (still checked even if the unit error fired).
    let source_bits = TypeValidator::get_bit_width(&source_type);
    let target_bits = TypeValidator::get_bit_width(&target_type);
    if let (Some(s), Some(t)) = (source_bits, target_bits)
      && s != t
    {
      self.add_error(
        format!(
          "Unsafe bitcast bit-width mismatch: cannot reinterpret '{}' ({}-bit) as '{}' ({}-bit)",
          source_type, s, target_type, t
        ),
        location,
      );
    }
  }

  /// Validate an array initialiser against its declared element type when the
  /// declaration also carries an extent clause (`array of T of N elements`).
  ///
  /// Extents are values, not part of the type (LDP-0003 §2.1.10), so the count
  /// itself is not checked here: an initialiser may contain any number of
  /// elements. What remains is the fill count's kind and the element type, with
  /// numeric literals allowed to infer the declared element width.
  fn validate_array_initialization(
    &mut self,
    declared_type: &TypeName,
    value: &Expr,
    location: &SourceLocation,
  ) {
    // Without an extent clause the declared type has no extents to validate
    // against; the element type is checked during construction.
    if declared_type.array_dimensions.is_empty() {
      return;
    }

    // Check if value is an array literal
    if let Expr::ArrayLiteral(arr) = value {
      let declared_base = TypeInference::base_type_to_string(&declared_type.base_type);

      // Handle fill syntax
      if let Some(value_expr) = &arr.fill {
        // Validate that element type matches with base type context
        let element_type = self.expr_type_with_context(value_expr, Some(&declared_base));

        if !TypeInference::types_compatible(&declared_base, &element_type) {
          // Check if numeric flexibility applies
          let is_element_numeric = matches!(
            element_type.as_str(),
            "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f16" | "f32" | "f64"
          );
          let is_base_numeric = matches!(
            declared_base.as_str(),
            "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f16" | "f32" | "f64"
          );

          if !(is_element_numeric && is_base_numeric && TypeChecker::is_numeric_valued(value_expr))
          {
            self.add_error(
              format!(
                "Array element type mismatch in fill: expected element type '{}' but got '{}'",
                declared_base, element_type
              ),
              location,
            );
          }
        }
      } else if !arr.elements.is_empty() {
        // Check element types with numeric flexibility (e.g. u32 literals in an
        // `array of i32 of N elements`). The literal's first element is one
        // level in (a nested literal) or the scalar itself (a flat one), so the
        // comparison uses the innermost element type.
        let inferred_full_type = match arr.elements.first() {
          Some(first) => self.expr_type_with_context(first, Some(&declared_base)),
          None => declared_base.clone(),
        };
        let mut inferred_base = inferred_full_type.clone();
        while let Some(element) = TypeInference::dynamic_array_element_type(&inferred_base) {
          inferred_base = element.to_string();
        }

        if !TypeInference::types_compatible(&declared_base, &inferred_base) {
          // Allow numeric flexibility for literals
          let is_base_numeric = matches!(
            declared_base.as_str(),
            "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f16" | "f32" | "f64"
          );
          let is_inferred_numeric = matches!(
            inferred_base.as_str(),
            "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f16" | "f32" | "f64"
          );

          if let Some(first) = arr.elements.first() {
            let is_numeric_valued = TypeChecker::is_numeric_valued(first);
            if !(is_base_numeric && is_inferred_numeric && is_numeric_valued) {
              self.add_error(
                format!(
                  "Array element type mismatch: expected element type '{}' but got '{}'",
                  declared_base, inferred_base
                ),
                location,
              );
            }
          }
        }
      }
    }
  }

  /// Fold an array type's extent clause to constant extents.
  ///
  /// An extent is an ordinary expression, and a runtime one is legal when a
  /// value supplies the count elsewhere (LDP-0003 §2.1.11). The forms that have
  /// no value need the shape before the program runs, so every non-constant
  /// extent is reported at the type's location and the result is `None`.
  fn constant_array_extents(&mut self, type_name: &TypeName, reason: &str) -> Option<Vec<u64>> {
    let mut extents = Vec::with_capacity(type_name.array_dimensions.len());
    for extent in &type_name.array_dimensions {
      let value = match self.expr_const_value_typed(extent, Some("u64")) {
        EvalResult::Value(ConstValue::Int(value)) if value >= 0 => value as u64,
        EvalResult::Value(ConstValue::Uint(value)) => value,
        _ => {
          self.add_error(
            format!("this extent must be a compile-time constant: {reason} (LDP-0003 §2.1.11)"),
            &type_name.location,
          );
          return None;
        }
      };
      extents.push(value);
    }
    Some(extents)
  }

  /// Fold an array type's extent clause to constant extents without reporting.
  ///
  /// Returns `None` as soon as one extent is not a compile-time constant. The
  /// element-wise operator rules (LDP-0003 §3.7) use this to decide whether a
  /// shape mismatch is statically knowable; anything else is left to the
  /// generated runtime extent check.
  fn try_constant_array_extents(&mut self, type_name: &TypeName) -> Option<Vec<u64>> {
    let mut extents = Vec::with_capacity(type_name.array_dimensions.len());
    for extent in &type_name.array_dimensions {
      let value = match self.expr_const_value_typed(extent, Some("u64")) {
        EvalResult::Value(ConstValue::Int(value)) if value >= 0 => value as u64,
        EvalResult::Value(ConstValue::Uint(value)) => value,
        _ => return None,
      };
      extents.push(value);
    }
    Some(extents)
  }

  /// Record (or forget) the static shape of an array variable.
  ///
  /// A second declaration of the same name — a shadowing one, or a sibling
  /// branch's join — that disagrees with the recorded shape makes the shape
  /// unknown rather than trusting either declaration: a wrong shape could
  /// reject a valid program (LDP-0003 §3.7).
  fn record_array_shape(&mut self, name: &str, shape: Option<Vec<u64>>) {
    if let Some(previous) = self
      .array_var_extents
      .insert(name.to_string(), shape.clone())
      && previous != shape
    {
      self.array_var_extents.insert(name.to_string(), None);
    }
  }

  /// Forget a variable's static shape after an operation that can change it.
  fn invalidate_array_shape(&mut self, name: &str) {
    if self.array_var_extents.contains_key(name) {
      self.array_var_extents.insert(name.to_string(), None);
    }
  }

  /// Revoke stack-lowering eligibility for a local variable (LDP-0003 §6.1.3).
  /// Called for every escaping or mutating use; a variable that was never
  /// eligible costs nothing.
  fn block_stack_lowering(&mut self, name: &str) {
    if self.stack_lowerable_names.remove(name) {
      self.symbols.set_stack_lowerable(name, false);
    }
  }

  /// The root name of a bare identifier expression (through parentheses).
  fn bare_identifier_root(expr: &Expr) -> Option<String> {
    match expr {
      Expr::Identifier(id) if id.path.len() == 1 => Some(id.name().to_string()),
      Expr::Grouped(inner) => Self::bare_identifier_root(inner),
      _ => None,
    }
  }

  /// The static element count of an array initialiser, when it is provably
  /// constant and positive.
  ///
  /// A literal or fill carries its extents in its own syntax; `.dimensions` has
  /// one element per dimension of its operand. A copy from another array keeps
  /// the heap in this increment, so it is not eligible. `None` means the count
  /// is a runtime value (or zero, which needs no payload slot).
  fn static_stack_lowerable_count(&mut self, value_expr: &Expr, rank: u64) -> Option<u64> {
    let mut expr = value_expr;
    while let Expr::Grouped(inner) = expr {
      expr = inner;
    }
    let shape: Vec<u64> = match expr {
      Expr::ArrayLiteral(literal) => self.literal_array_shape(literal)?,
      Expr::MemberAccess(access) if access.member.node == "dimensions" => {
        let object_type = self.expr_type(&access.object);
        let target = match TypeInference::strip_reference_prefix(&object_type) {
          Some((_, inner)) => inner.to_string(),
          None => object_type,
        };
        let object_rank = TypeInference::dynamic_array_rank(&target)?;
        vec![object_rank]
      }
      _ => return None,
    };
    let extents = shape.get(..rank as usize)?;
    if extents.contains(&0) {
      return None;
    }
    let count = extents
      .iter()
      .try_fold(1u64, |acc, extent| acc.checked_mul(*extent))?;
    (count > 0).then_some(count)
  }

  /// The shape of an array literal when it is statically evident: the extent of
  /// each nested level, outermost first. `None` for a fill literal whose count
  /// is a runtime value, a ragged literal, or a non-literal expression.
  fn literal_array_shape(&mut self, literal: &ArrayLiteral) -> Option<Vec<u64>> {
    if literal.fill.is_some() {
      // A rank-N fill carries its extents in `fill_dims`; a rank-1 fill uses
      // `fill_count`. Both must fold to compile-time constants for the shape to
      // be statically known (LDP-0003 §2.1.8, §3.7).
      let extents: Vec<&Expr> = if literal.fill_dims.is_empty() {
        vec![literal.fill_count.as_deref()?]
      } else {
        literal.fill_dims.iter().collect()
      };
      let mut shape = Vec::with_capacity(extents.len());
      for extent in extents {
        let value = match self.expr_const_value_typed(extent, Some("u64")) {
          EvalResult::Value(ConstValue::Int(value)) if value >= 0 => value as u64,
          EvalResult::Value(ConstValue::Uint(value)) => value,
          _ => return None,
        };
        shape.push(value);
      }
      return Some(shape);
    }
    let extent = literal.elements.len() as u64;
    // The first element decides the nesting level; every sibling must agree,
    // otherwise the literal is ragged and its shape is a runtime fact.
    let mut first = true;
    let mut inner: Option<Vec<u64>> = None;
    for element in &literal.elements {
      let mut element = element;
      while let Expr::Grouped(grouped) = element {
        element = grouped;
      }
      let shape = match element {
        Expr::ArrayLiteral(nested) => Some(self.literal_array_shape(nested)?),
        _ => None,
      };
      if first {
        inner = shape;
        first = false;
      } else if shape != inner {
        return None;
      }
    }
    let mut shape = vec![extent];
    if let Some(inner) = inner {
      shape.extend(inner);
    }
    Some(shape)
  }

  /// A declared type whose module-level initialiser must be a compile-time
  /// constant: a scalar family member, `text` / `binary`, or an array of one
  /// (LDP-0003 §2.1.6). An aggregate or a pointer keeps its constructor path
  /// until those constants are folded into static data.
  fn needs_constant_global_initializer(type_str: &str) -> bool {
    let base = TypeInference::optional_inner_type(type_str).trim();
    if is_array_type_str(base) {
      return true;
    }
    // A lexicon is built once at module load from a constant literal
    // (LDP-0005 §2); a computed initialiser is not a constant.
    if is_lexicon_type_str(base) {
      return true;
    }
    // `binary` is `Other` in the category table, so it is named explicitly.
    matches!(
      TypeValidator::get_type_category(base),
      TypeCategory::Numeric(_) | TypeCategory::Bool | TypeCategory::String | TypeCategory::Char
    ) || base == "binary"
  }

  /// Whether `expr` is foldable to a module-level constant (ARCHITECTURE §5.29,
  /// LDP-0003 §2.1.6).
  ///
  /// The rule is recursive: a literal is constant when its parts are; a uniform
  /// fill needs a constant count and a constant value; a type or enum-variant
  /// constructor or the built-in `abs` is constant when its arguments are; a
  /// variable reference is constant only when the variable's value is tracked
  /// as a constant.
  fn is_constant_initializer(&mut self, expr: &Expr, expected: Option<&str>) -> bool {
    let mut expr = expr;
    while let Expr::Grouped(inner) = expr {
      expr = inner;
    }
    match expr {
      Expr::LexiconLiteral(literal) => {
        // A lexicon literal is constant when every entry's key and value is.
        let value_type = expected
          .and_then(lexicon_type_parts)
          .map(|(_, value)| value.to_string());
        literal.entries.iter().all(|entry| {
          self.is_constant_initializer(&entry.key, Some("text"))
            && self.is_constant_initializer(&entry.value, value_type.as_deref())
        })
      }
      Expr::ArrayLiteral(literal) => {
        // The declared array type supplies the element type each leaf literal
        // needs (a bare integer literal has no type on its own).
        let element_type = expected
          .and_then(TypeInference::dynamic_array_element_type)
          .map(str::to_string);
        if let Some(value) = &literal.fill {
          let count_ok = literal.fill_count.as_deref().is_none_or(|count| {
            matches!(
              self.expr_const_value_typed(count, Some("u64")),
              EvalResult::Value(_)
            )
          });
          let dims_ok = literal.fill_dims.iter().all(|dimension| {
            matches!(
              self.expr_const_value_typed(dimension, Some("u64")),
              EvalResult::Value(_)
            )
          });
          count_ok && dims_ok && self.is_constant_initializer(value, element_type.as_deref())
        } else {
          literal
            .elements
            .iter()
            .all(|element| self.is_constant_initializer(element, element_type.as_deref()))
        }
      }
      Expr::NothingExpr => true,
      // The IR folder evaluates logical operators and `not` on constants, so
      // the gate admits the same forms (§2.1.6).
      Expr::Binary(bin) if matches!(bin.operator, BinaryOp::And | BinaryOp::Or | BinaryOp::Xor) => {
        self.is_constant_initializer(&bin.left, Some("bool"))
          && self.is_constant_initializer(&bin.right, Some("bool"))
      }
      Expr::Unary(un) if matches!(un.operator, UnaryOp::Not) => {
        self.is_constant_initializer(&un.operand, Some("bool"))
      }
      // `size of` is a compile-time fact when the operand's content length is
      // static (LDP-0003 §4.2.14); `is_constant_size_of` mirrors the IR folder.
      Expr::Unary(un) if matches!(un.operator, UnaryOp::SizeOf) => {
        self.is_constant_size_of(&un.operand)
      }
      // A read out of a constant array global — `xs[2]`, `rows[1].total` — is
      // itself constant when the index (or field) stays inside the folded value
      // and the global is never mutated anywhere (LDP-0003 §2.1.6).
      Expr::ArrayIndex(_) | Expr::MemberAccess(_) => self.is_constant_aggregate_read(expr),
      // `value of o` is the optional's payload, which is a compile-time constant
      // only while `o` itself is one.
      Expr::Unary(un) if matches!(un.operator, UnaryOp::ValueOf) => {
        self.is_constant_optional_unwrap(&un.operand)
      }
      // A character (or boolean) literal is a constant by construction; the
      // numeric evaluator does not model the `char` type.
      Expr::CharLiteral(_) | Expr::BoolLiteral(_) => true,
      Expr::Identifier(id) => {
        // A constant global can seed another (`var b = a`); an identifier that
        // is not a variable is a zero-argument enum variant (`Red`).
        match self.symbols.lookup_var_symbol(id.name()) {
          Ok(Some(_)) => self
            .symbols
            .lookup_variable_const_value(id.name())
            .is_some(),
          Ok(None) => true,
          Err(e) => ice!(
            "is_constant_initializer: lookup_var_symbol('{}') failed: {}",
            id.name(),
            e
          ),
        }
      }
      // A conversion of a constant is constant. This also admits an enum
      // variant under its explicit `as Enum` spelling, and mirrors the IR
      // folder, which folds a conversion's operand.
      Expr::Conversion(conversion) => {
        let target = TypeInference::type_name_to_string(&conversion.target_type);
        if target == "text" {
          false
        } else {
          self.is_constant_initializer(&conversion.operand, Some(&target))
        }
      }
      Expr::FnCallExpr(call) => {
        // A type constructor (`Person("a", 1)`) or an enum-variant constructor
        // (`Named("x")`, stored as `Thing__Named`) is constant when every
        // argument is; a user function is not. The built-in `abs` preserves its
        // constant argument's value (and its type, so the declared type is the
        // argument's type context).
        let last = call.target.node.last().map(String::as_str).unwrap_or("");
        if last == "abs" && self.is_builtin_abs() {
          return call.arguments.len() == 1
            && self.is_constant_initializer(&call.arguments[0], expected);
        }
        let joined = call.target.node.join("__");
        let call_type = self.expr_type(expr);
        let is_variant_constructor = expected.is_some_and(|enum_name| {
          last != enum_name
            && self
              .symbols
              .lookup_type(&format!("{enum_name}__{last}"))
              .is_some()
        });
        let is_constructor = self.symbols.lookup_type(&joined).is_some()
          || self.symbols.lookup_type(last).is_some()
          || self
            .symbols
            .lookup_type(&format!("{call_type}__{last}"))
            .is_some()
          || is_variant_constructor;
        is_constructor
          && call
            .arguments
            .iter()
            .all(|argument| self.is_constant_initializer(argument, None))
      }
      _ => matches!(
        self.expr_const_value_typed(expr, expected),
        EvalResult::Value(_)
      ),
    }
  }

  /// Whether `size of <operand>` is a compile-time fact (LDP-0003 §4.2.14).
  ///
  /// This mirrors the IR folder's `size_of_constant`: a pure text literal, a
  /// constant `text`/`binary` value, a constant array's `count × element size`,
  /// and any scalar's storage size are static; a runtime content length is not.
  /// A struct or enum operand is excluded on both sides, because the runtime
  /// helper falls back to a placeholder size for them.
  fn is_constant_size_of(&mut self, operand: &Expr) -> bool {
    // A pure text literal has a byte length even though it is not a `ConstValue`
    // in the symbol table.
    let mut inner = operand;
    while let Expr::Grouped(grouped) = inner {
      inner = grouped;
    }
    if let Expr::StringLiteral(literal) = inner
      && literal
        .parts
        .iter()
        .all(|part| matches!(part, StringPart::Text(_)))
    {
      return true;
    }
    if matches!(inner, Expr::BinaryLiteral(_)) {
      return true;
    }

    let type_str = self.expr_type(operand);
    // A reference is read through: `size of r` measures the target's content.
    let content_type = match TypeInference::strip_reference_prefix(&type_str) {
      Some((_readonly, inner)) => inner.to_string(),
      None => type_str,
    };

    if content_type == "text" || content_type == "binary" {
      // The length is the folded string's byte length, so the operand has to be
      // a constant text value.
      return matches!(
        self.expr_const_value_typed(operand, Some(&content_type)),
        EvalResult::Value(ConstValue::Text(_) | ConstValue::Binary(_))
      );
    }

    if is_array_type_str(&content_type) {
      // The count (and hence the size) is static only for a constant array that
      // is never resized or reassigned; that check is deferred to the end of the
      // module, like a seed copy.
      return self.is_constant_aggregate_read(operand);
    }

    // Any other operand keeps its declared storage size, which is static for a
    // scalar, a struct/enum, an optional, or a pointer. An operand with no type
    // of its own is rejected by `visit_unary` instead.
    content_type != "unknown"
  }

  /// Whether `expr` reads a value out of a constant array global that stays
  /// inside the folded value (LDP-0003 §2.1.6).
  ///
  /// The check is structural: the root is a module-level array whose own
  /// initialiser is constant, every index is a literal within the declared
  /// extent, and every field exists on the declared struct type. Whether the
  /// array is *mutated* somewhere in the module is checked at the end of
  /// `visit_program`, because the write may sit in a function declared later.
  fn is_constant_aggregate_read(&mut self, expr: &Expr) -> bool {
    let mut steps = Vec::new();
    let Some(root) = Self::constant_read_steps(expr, &mut steps) else {
      return false;
    };
    if root.is_qualified() || !self.constant_array_globals.contains(root.name()) {
      return false;
    }
    let Some(declared) = self.symbols.lookup_var_type(root.name()) else {
      return false;
    };
    let Some(Some(extents)) = self.array_var_extents.get(root.name()) else {
      return false;
    };
    let mut extents = extents.clone();

    // The result type is not needed: the IR folder materialises the value from
    // the folded constant, and the gate only has to know the read stays inside
    // it. The walk is what proves that.
    if self
      .constant_read_result_type(&declared, &mut extents, &steps)
      .is_none()
    {
      return false;
    }

    self.pending_constant_reads.push(PendingConstantRead {
      base: root.name().to_string(),
      location: root.location.clone(),
      kind: ConstantReadKind::Array,
    });
    true
  }

  /// Walk `steps` over the declared type `declared`, consuming an extent per
  /// index, and return the type the read yields. `None` when a step leaves the
  /// value: an index out of range, an index of a non-array, or a field a struct
  /// does not have.
  fn constant_read_result_type(
    &self,
    declared: &str,
    extents: &mut Vec<u64>,
    steps: &[ConstantReadStep],
  ) -> Option<String> {
    let mut ty = declared.to_string();
    for step in steps {
      match step {
        ConstantReadStep::Index(position) => {
          let extent = extents.first().copied()?;
          // 1-based indexing: 0 and anything past the extent is out of range.
          if *position == 0 || *position > extent {
            return None;
          }
          extents.remove(0);
          let rank = TypeInference::dynamic_array_rank(&ty)?;
          let element = TypeInference::dynamic_array_element_type(&ty)?;
          // One index step peels one array level: a rectangular rank-N type
          // drops to rank N−1, and a rank-1 type yields its element (which is
          // itself an array in a jagged type).
          ty = if rank <= 1 {
            element.to_string()
          } else {
            TypeInference::render_array_type((rank - 1) as usize, element)
          };
        }
        ConstantReadStep::Field(field) => {
          let definition = self.symbols.lookup_type(&ty)?;
          let (_, field_type, _, _, _) = definition
            .fields
            .iter()
            .find(|(name, _, _, _, _)| name == field)?;
          ty = field_type.clone();
        }
      }
    }
    Some(ty)
  }

  /// Whether `value of <operand>` yields a compile-time constant (LDP-0003
  /// §2.1.6).
  ///
  /// The operand must be a module-level optional binding whose payload has a
  /// scalar or `text`/`binary` spelling, and the binding must be a program-wide
  /// constant — never reassigned or shared anywhere in the module. That last
  /// part is checked at the end of `visit_program`, because the write may sit in
  /// a function declared later.
  fn is_constant_optional_unwrap(&mut self, operand: &Expr) -> bool {
    let mut inner = operand;
    while let Expr::Grouped(grouped) = inner {
      inner = grouped;
    }
    let Expr::Identifier(id) = inner else {
      return false;
    };
    if id.is_qualified() {
      return false;
    }
    let Some(ty) = self.symbols.lookup_var_type(id.name()) else {
      return false;
    };
    if !is_optional_owning_type(&ty) {
      return false;
    }
    // The payload has to have a constant spelling: a scalar, `text`,
    // `binary`, or an aggregate whose own initialiser folded.
    let kind = self.optional_payload_kind(&ty);
    match kind {
      OptionalPayloadKind::Unsupported => return false,
      OptionalPayloadKind::Scalar => {}
      OptionalPayloadKind::Aggregate => {
        if !self.constant_optional_aggregates.contains(id.name()) {
          return false;
        }
      }
    }

    self.pending_constant_reads.push(PendingConstantRead {
      base: id.name().to_string(),
      location: id.location.clone(),
      kind: match kind {
        OptionalPayloadKind::Aggregate => ConstantReadKind::OptionalAggregatePayload,
        _ => ConstantReadKind::OptionalScalarPayload,
      },
    });
    true
  }

  /// Whether an expression is `nothing`, possibly grouped.
  fn is_nothing_expr(expr: &Expr) -> bool {
    let mut expr = expr;
    while let Expr::Grouped(inner) = expr {
      expr = inner;
    }
    matches!(expr, Expr::NothingExpr)
  }

  /// Classify an optional type by how `value of` over it folds.
  /// `Unsupported` for a non-optional type, an unsupported payload, or an
  /// optional of another optional. An aggregate payload is `Aggregate` even
  /// when no global of that type has a constant initialiser; the caller decides
  /// whether the particular binding qualifies.
  fn optional_payload_kind(&self, type_str: &str) -> OptionalPayloadKind {
    if !is_optional_owning_type(type_str) {
      return OptionalPayloadKind::Unsupported;
    }
    let payload = TypeInference::optional_inner_type(type_str)
      .trim()
      .to_string();
    if matches!(
      TypeValidator::get_type_category(&payload),
      TypeCategory::Numeric(_) | TypeCategory::Bool | TypeCategory::Char
    ) || payload == "text"
      || payload == "binary"
    {
      return OptionalPayloadKind::Scalar;
    }
    if is_array_type_str(&payload) || self.symbols.lookup_type(&payload).is_some() {
      return OptionalPayloadKind::Aggregate;
    }
    OptionalPayloadKind::Unsupported
  }

  /// Split a read expression into its root identifier and the index/field steps
  /// applied to it, outermost last. `None` when any part is not an index or a
  /// member access over such a root (a call result, a literal, …).
  fn constant_read_steps<'e>(
    expr: &'e Expr,
    steps: &mut Vec<ConstantReadStep>,
  ) -> Option<&'e IdentifierExpr> {
    let mut expr = expr;
    while let Expr::Grouped(inner) = expr {
      expr = inner;
    }
    match expr {
      Expr::ArrayIndex(index) => {
        let root = Self::constant_read_steps(&index.array, steps)?;
        for subscript in &index.indices {
          steps.push(ConstantReadStep::Index(constant_index_value(subscript)?));
        }
        Some(root)
      }
      Expr::MemberAccess(access) => {
        let root = Self::constant_read_steps(&access.object, steps)?;
        steps.push(ConstantReadStep::Field(access.member.node.clone()));
        Some(root)
      }
      Expr::Identifier(identifier) => Some(identifier),
      _ => None,
    }
  }

  /// Record a `var copy as array of T = seed` declaration for the end-of-module
  /// mutation check (LDP-0003 §2.1.6).
  ///
  /// Returns false when the initialiser is not a bare array-global identifier,
  /// so the caller reports the ordinary constant-requirement diagnostic.
  fn defer_array_seed_initializer(
    &mut self,
    target: &str,
    target_type: &str,
    value: &Expr,
    location: &SourceLocation,
  ) -> bool {
    if !is_array_type_str(target_type) || is_optional_owning_type(target_type) {
      return false;
    }
    let mut value = value;
    while let Expr::Grouped(inner) = value {
      value = inner;
    }
    let Expr::Identifier(id) = value else {
      return false;
    };
    if id.is_qualified() || !self.constant_array_globals.contains(id.name()) {
      return false;
    }
    self.pending_seed_initializers.push(PendingArraySeed {
      target: target.to_string(),
      seed: id.name().to_string(),
      location: location.clone(),
    });
    // A validated seed may itself seed a later global (`c = b`); the targets are
    // checked in source order at the end of the module.
    self.constant_array_globals.insert(target.to_string());
    true
  }

  /// Validate seed copies once every statement (including later functions) has
  /// been visited. A seed that is written or aliased anywhere has a runtime
  /// value at the copy, so the copy cannot be folded (LDP-0003 §2.1.6).
  ///
  /// Seeds may chain (`b = a`, then `c = b`). The checks run in source order, so
  /// a target is valid only when the seed before it is.
  fn resolve_pending_seed_initializers(&mut self) {
    let pending = std::mem::take(&mut self.pending_seed_initializers);
    let pending_reads = std::mem::take(&mut self.pending_constant_reads);
    let pending_targets: std::collections::HashSet<String> =
      pending.iter().map(|seed| seed.target.clone()).collect();
    // Literal-initialised arrays are valid unless they are mutated.
    let mut valid: std::collections::HashSet<String> = self
      .constant_array_globals
      .iter()
      .filter(|name| !pending_targets.contains(*name))
      .filter(|name| !self.mutated_array_globals.contains(name.as_str()))
      .cloned()
      .collect();
    for seed in pending {
      if valid.contains(&seed.seed) {
        valid.insert(seed.target);
      } else {
        self.add_error(
          format!(
            "a module-level `var` needs a compile-time constant initialiser; '{}' is \
             reassigned or aliased elsewhere in the program, so its value here is a runtime \
             fact. Move the setup into top-level code (ARCHITECTURE §5.29, LDP-0003 §2.1.6)",
            seed.seed
          ),
          &seed.location,
        );
      }
    }
    // An element, field, or `size of` read has the same requirement: the array's
    // value (or shape) must be fixed for the whole program. `value of` needs the
    // optional's payload, so it asks for a program-wide constant binding.
    for read in pending_reads {
      let base_is_constant = match read.kind {
        ConstantReadKind::Array => valid.contains(&read.base),
        // A scalar payload needs a tracked value; an absent optional has none
        // and would abort at run time, so it is not a constant.
        ConstantReadKind::OptionalScalarPayload => {
          self.symbols.is_effectively_constant_binding(&read.base)
            && self
              .symbols
              .lookup_effectively_constant_value(&read.base)
              .is_some()
        }
        // An aggregate payload folds from the binding's static initialiser, so
        // only the never-mutated binding matters here.
        ConstantReadKind::OptionalAggregatePayload => {
          self.symbols.is_effectively_constant_binding(&read.base)
            && self.constant_optional_aggregates.contains(&read.base)
        }
      };
      if !base_is_constant {
        let activity = match read.kind {
          ConstantReadKind::Array => "reassigned, resized, or aliased",
          ConstantReadKind::OptionalScalarPayload | ConstantReadKind::OptionalAggregatePayload => {
            "reassigned or aliased"
          }
        };
        self.add_error(
          format!(
            "a module-level `var` needs a compile-time constant initialiser; '{}' is \
             {activity} elsewhere in the program, so this read is a runtime fact. Move the \
             setup into top-level code (ARCHITECTURE §5.29, LDP-0003 §2.1.6)",
            read.base
          ),
          &read.location,
        );
      }
    }
  }

  /// The statically known shape of an array *value* expression, when there is
  /// one: a tracked variable, or an array literal (LDP-0003 §3.7).
  fn static_array_shape(&mut self, expr: &Expr) -> Option<Vec<u64>> {
    let mut expr = expr;
    while let Expr::Grouped(grouped) = expr {
      expr = grouped;
    }
    match expr {
      Expr::Identifier(id) => self.array_var_extents.get(id.name()).cloned().flatten(),
      Expr::ArrayLiteral(literal) => self.literal_array_shape(literal),
      _ => None,
    }
  }

  /// Whether an expression is an array literal, possibly grouped. An untyped
  /// literal has no 2D array type of its own, so a matrix operation needs it
  /// bound to a declared array variable first (`transpose` and `determinant`
  /// share this diagnostic, LDP-0003 §3.7).
  fn is_array_literal_expr(expr: &Expr) -> bool {
    match expr {
      Expr::ArrayLiteral(_) => true,
      Expr::Grouped(inner) => Self::is_array_literal_expr(inner),
      _ => false,
    }
  }

  /// The type of a `return` expression, reconciled with the declared return
  /// type when the expression is an array literal (LDP-0003 §4.2.13).
  ///
  /// A literal is one array layer per nesting level, so its own type renders as
  /// the jagged spelling (`array of array of f64`). That spelling describes the
  /// same value as the rectangular declaration when the rank and the element
  /// type agree, so the literal is checked against the declaration — shape and
  /// element type — and then typed *as* the declaration. When either check
  /// fails, the literal's own spelling is returned so the ordinary mismatch is
  /// reported.
  fn returned_value_type(
    &mut self,
    value: &Expr,
    declared: &str,
    location: &SourceLocation,
  ) -> String {
    let contextual = self.expr_type_with_context(value, Some(declared));
    let mut expr = value;
    while let Expr::Grouped(grouped) = expr {
      expr = grouped;
    }
    let Expr::ArrayLiteral(literal) = expr else {
      return contextual;
    };
    // The array type the literal must produce: an optional return wraps the
    // array, so the literal is checked against the inner spelling.
    let inner = TypeInference::optional_inner_type(declared);
    let (Some(rank), Some(element)) = (
      TypeInference::dynamic_array_rank(inner),
      TypeInference::dynamic_array_element_type(inner),
    ) else {
      return contextual;
    };

    // Shape: the same rules a declaration applies, including the ragged-row and
    // shallow-nesting diagnostics.
    let jagged = Self::jagged_spelling_for(rank, element);
    if self.validate_rectangular_literal_shape(inner, rank, &jagged, literal, location) {
      return contextual;
    }

    // Element type: peel one array layer per rank off the inferred spelling and
    // compare what remains with the declared element.
    let mut peeled = contextual.as_str();
    for _ in 0..rank {
      match TypeInference::dynamic_array_element_type(peeled) {
        Some(next) => peeled = next,
        None => return contextual,
      }
    }
    if peeled == element {
      inner.to_string()
    } else {
      contextual
    }
  }

  /// The jagged spelling with the given rank: rank 2 of `f64` is
  /// `array of array of f64` (LDP-0003 §4.2.12).
  fn jagged_spelling_for(rank: u64, element: &str) -> String {
    let mut spelling = element.to_string();
    for _ in 0..rank.max(1) {
      spelling = format!("array of {spelling}");
    }
    spelling
  }

  /// The compile-time square extent of a matrix operand, when one is known.
  /// `determinant`'s unit rule needs it (LDP-0003 §3.7).
  fn static_square_extent(&mut self, expr: &Expr) -> Option<u64> {
    let shape = self.static_array_shape(expr)?;
    if shape.len() == 2 && shape[0] == shape[1] {
      Some(shape[0])
    } else {
      None
    }
  }

  /// The `determinant` unit rule of LDP-0003 §3.7: the result unit is the
  /// element unit raised to the square extent, which is only a static Lale unit
  /// when that extent is a compile-time constant. Dimensionless elements are
  /// always fine.
  fn check_determinant_unit_rule(
    &mut self,
    argument: &Expr,
    argument_type: &str,
    location: &SourceLocation,
  ) {
    let element_unit = self.expr_unit(argument);
    if !matches!(element_unit, ExprUnit::Unit(_)) {
      // Unitless elements give a unitless result whatever the extent; a unit
      // that is already unknown carries its own diagnostic elsewhere.
      return;
    }
    if self.static_square_extent(argument).is_none() {
      self.add_error(
        format!(
          "determinant of a unit-bearing matrix with a runtime extent: '{argument_type}' has \
           element unit {} and a square extent that is not a compile-time constant, so the \
           result unit would not be a static Lale unit. Fixes: make the elements \
           dimensionless, or state the extent as a compile-time constant (LDP-0003 §3.7)",
          element_unit.display()
        ),
        location,
      );
    }
  }

  /// Validate that an array type used by a declaration without an element value
  /// states a complete, usable shape (LDP-0003 §2.1.11).
  ///
  /// `zero_product_required` selects the safe-declaration rule: a `var` with no
  /// initialiser must leave no element slot uninitialised, so its product must be
  /// zero wherever it appears, while an `unsafe decl` only needs that at module
  /// level (a function-local one may allocate a real payload at run time).
  ///
  /// Returns the constant extents when the shape is usable and constant.
  fn validate_stated_array_shape(
    &mut self,
    declared_type: &TypeName,
    declared_str: &str,
    rank: u64,
    location: &SourceLocation,
    what: &str,
    zero_product_required: bool,
  ) -> Option<Vec<u64>> {
    if declared_type.array_dimensions.is_empty() {
      self.add_error(
        format!(
          "{what} needs an extent clause stating its count (`of N elements`; LDP-0003 §2.1.11)"
        ),
        location,
      );
      return None;
    }
    if declared_type.array_dimensions.len() as u64 != rank {
      self.add_error(
        format!(
          "the extent clause states {} extent(s) but '{declared_str}' has rank {rank} \
           (LDP-0003 §2.1.12)",
          declared_type.array_dimensions.len()
        ),
        location,
      );
      return None;
    }
    let module_level = self.declaration_storage().is_some();
    if !module_level && !zero_product_required {
      // Function-local storage may allocate its payload at run time, so a
      // runtime extent and a nonzero product are both fine here.
      return None;
    }
    // A function-local declaration without an initialiser may state a
    // zero-product shape whose other extents are runtime values: a statically
    // zero extent makes the product zero whatever they are, so nothing is left
    // uninitialised (LDP-0003 §2.1.11). The shape is then not a compile-time
    // fact, but the descriptor can still be built at run time.
    if !module_level && zero_product_required {
      let mut any_zero = false;
      let mut all_constant = true;
      for extent in &declared_type.array_dimensions {
        match self.expr_const_value_typed(extent, Some("u64")) {
          EvalResult::Value(ConstValue::Int(0)) | EvalResult::Value(ConstValue::Uint(0)) => {
            any_zero = true
          }
          EvalResult::Value(_) => {}
          _ => all_constant = false,
        }
      }
      if any_zero && !all_constant {
        return None;
      }
    }
    let reason = if module_level {
      "module-level storage is static data, so its shape must be known when the program is compiled"
    } else {
      "a declaration without an initialiser states its whole shape, so the extents must be \
       known when the program is compiled"
    };
    let extents = self.constant_array_extents(declared_type, reason)?;
    // A zero extent anywhere yields a zero count; do not multiply the earlier
    // nonzero extents first (LDP-0003 §2.1.3, Z4.04).
    let product = if extents.contains(&0) {
      Some(0)
    } else {
      extents
        .iter()
        .try_fold(1u64, |product, extent| product.checked_mul(*extent))
    };
    match product {
      Some(0) => Some(extents),
      Some(_) if module_level => {
        self.add_error(
          format!(
            "{what} at module level needs a zero-product shape: '{declared_str}' would need \
             its element payload allocated when the program loads, but module-level storage is \
             static data (LDP-0003 §2.1.6). Declare it inside a function instead."
          ),
          location,
        );
        None
      }
      Some(_) => {
        self.add_error(
          format!(
            "{what} needs a zero-product shape: '{declared_str}' would leave its elements \
             uninitialised. Write an element list, or use `unsafe decl` to state that the \
             storage is intentionally uninitialised (LDP-0003 §2.1.11)"
          ),
          location,
        );
        None
      }
      None => {
        self.add_error(
          format!("the product of the extents of '{declared_str}' overflows u64"),
          location,
        );
        None
      }
    }
  }

  /// Validate a declaration whose value is its stated shape (LDP-0003 §2.1.11).
  ///
  /// The only accepted form is a zero-product array with constant extents: it
  /// has no element slots to initialise, so the shape is the whole value. There
  /// is no expression to analyse, so this path covers the type, the shape, and
  /// the symbol-table entry, and nothing else.
  fn validate_shape_only_var_def(&mut self, def: &VarDefStmt) {
    let declared_type = match &def.type_annotation {
      Some(declared_type) => declared_type,
      None => {
        self.add_error(
          format!(
            "'{}' has no initialiser, so it needs a declared array type whose extent clause \
             states its shape (LDP-0003 §2.1.11)",
            def.name.node
          ),
          &def.location,
        );
        return;
      }
    };
    self.visit_type_name(declared_type);
    let declared_str = TypeInference::type_name_to_string(declared_type);
    match TypeInference::dynamic_array_rank(&declared_str) {
      Some(rank) => {
        for extent in &declared_type.array_dimensions {
          self.visit_expr(extent);
        }
        let extents = self.validate_stated_array_shape(
          declared_type,
          &declared_str,
          rank,
          &def.location,
          "a `var` without an initialiser",
          true,
        );
        // The stated shape is a compile-time fact, so the element-wise and
        // matrix rules can use it (LDP-0003 §3.7).
        if let Some(extents) = extents {
          self.record_array_shape(&def.name.node, Some(extents));
        }
      }
      None => {
        self.add_error(
          format!(
            "'{}' has no initialiser; a declaration needs a value unless it is a zero-product \
             array whose shape is fully stated (LDP-0003 §2.1.11)",
            def.name.node
          ),
          &def.location,
        );
      }
    }

    // Register the variable so later statements resolve it, mirroring the
    // ordinary path. There is no initial value to fold into a constant.
    let symbol_unit = def.unit.as_ref().map(|unit| unit.raw.clone());
    self.record_branch_def(
      &def.name.node,
      &declared_str,
      symbol_unit.clone(),
      &def.location,
    );
    if !self.is_sibling_join(&def.name.node) {
      self.register_variable_decl_with_pointer(
        &def.name.node,
        &def.name.span,
        Some(declared_type),
        symbol_unit,
        def.is_export,
        def.is_import,
        true,
        None,
      );
    }
  }

  /// Validate a dynamic-array initialiser's shape against its declared type.
  ///
  /// A rectangular rank `r` promises one contiguous block, so the literal must
  /// nest `r` levels deep (`[[1, 2], [3, 4]]` for rank 2) and every list at a
  /// given depth must have the same length. A rank-1 array takes a flat list; a
  /// nested literal there is only valid when the element type is itself an array
  /// (the jagged form, checked by [`Self::validate_nested_array_literals`]).
  /// Rectangular shapes are checked here (LDP-0003 §4.2.12).
  fn validate_rectangular_initializer_shape(
    &mut self,
    declared_type: &TypeName,
    value: &Expr,
    location: &SourceLocation,
  ) {
    if !declared_type.is_rectangular() {
      return;
    }
    let Expr::ArrayLiteral(arr) = value else {
      return;
    };
    let rank = declared_type.rank.max(1);
    let type_str = TypeInference::type_name_to_string(declared_type);
    let jagged = Self::jagged_spelling(declared_type);
    self.validate_rectangular_literal_shape(&type_str, rank, &jagged, arr, location);
  }

  /// Shared shape rules for a rectangular array literal, whether it initialises
  /// a declaration or a whole-array assignment (LDP-0003 §4.2.12). Returns true
  /// when a shape error was reported, so a caller can suppress a follow-on type
  /// mismatch that only reflects the invalid shape.
  fn validate_rectangular_literal_shape(
    &mut self,
    type_str: &str,
    rank: u64,
    jagged_hint: &str,
    arr: &ArrayLiteral,
    location: &SourceLocation,
  ) -> bool {
    if arr.fill.is_some() {
      // The new `[fill N elements with v]` form is rank-1 only and needs an
      // integer count; the element value is validated below the same way as a
      // legacy fill.
      if let Some(count_expr) = &arr.fill_count {
        // The count is a `u64` (the descriptor's count width), so infer a bare
        // literal in that context instead of leaving it "unknown".
        let count_type = self.expr_type_with_context(count_expr, Some("u64"));
        let is_integer = matches!(
          count_type.as_str(),
          "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64"
        );
        if !is_integer {
          self.add_error(
            format!("array fill count must be an integer, got '{count_type}'"),
            &arr.location,
          );
        }
        if rank > 1 {
          self.add_error(
            "fill initialises a rank-1 array; a multi-dimensional array needs a nested list",
            &arr.location,
          );
        }
      }
      return false;
    }

    if rank == 1 {
      if arr
        .elements
        .iter()
        .any(|element| matches!(element, Expr::ArrayLiteral(_)))
      {
        self.add_error(
          format!("{type_str} initialiser must be a flat list of elements; got a nested list"),
          &arr.location,
        );
        return true;
      }
      return false;
    }

    // Nesting: every level above the innermost must be a list. A shallow
    // literal cannot say what each row's (or plane's) extent is, so it is a
    // compile error at the declaration, not an IR-generation failure.
    if let Some((depth, elements)) = Self::first_flat_level(&arr.elements, rank) {
      let expected = if rank == 2 {
        "rows".to_string()
      } else {
        format!("{rank} levels")
      };
      let at_depth = if depth == 1 {
        String::new()
      } else {
        format!(" at depth {depth}")
      };
      self.add_error(
        format!(
          "{type_str} initialiser must be a nested list of {expected}; \
           got a flat list of {elements} elements{at_depth}"
        ),
        &arr.location,
      );
      return true;
    }

    if Self::has_ragged_rows(&arr.elements, rank as usize) {
      self.add_error(
        format!(
          "rectangular array initialiser has rows of differing lengths; \
           use a jagged type (`{jagged_hint}`) for ragged data"
        ),
        location,
      );
      return true;
    }

    // A literal nested deeper than the rank describes one array per element,
    // which is the jagged shape, not extra dimensions of this value.
    let depth = Self::literal_nesting_depth(&arr.elements);
    if depth > rank as usize {
      self.add_error(
        format!(
          "{type_str} initialiser nests {depth} levels deep, but the type has only {rank} dimensions"
        ),
        location,
      );
      return true;
    }
    false
  }

  /// Depth of the deepest array-literal nesting below `values`, counting the
  /// list `values` itself as one level.
  fn literal_nesting_depth(values: &[Expr]) -> usize {
    let children = values
      .iter()
      .map(|value| match value {
        Expr::ArrayLiteral(arr) if arr.fill.is_none() => Self::literal_nesting_depth(&arr.elements),
        _ => 0,
      })
      .fold(0usize, usize::max);
    1 + children
  }

  /// Validate a dynamic-array initialiser's nesting, including the jagged form.
  ///
  /// Each declared array layer is checked with the rectangular rules, then —
  /// when the element type is itself an array — every nested literal is checked
  /// against that element type in turn, so ragged rows are accepted exactly
  /// where the element type is a jagged array (LDP-0003 §2.1.7).
  fn validate_nested_array_literals(
    &mut self,
    declared_type: &TypeName,
    value: &Expr,
    location: &SourceLocation,
  ) {
    self.validate_rectangular_initializer_shape(declared_type, value, location);

    // Only a rank-1 outer layer can nest a jagged element; a rank-prefixed
    // (rectangular) type's element is a scalar, so this recurrence ends there.
    let Some(element) = &declared_type.array_element else {
      return;
    };
    if declared_type.rank != 1 || !element.is_array() {
      return;
    }
    let Expr::ArrayLiteral(arr) = value else {
      return;
    };
    if arr.fill.is_some() {
      return;
    }
    let element = element.clone();
    let type_str = TypeInference::type_name_to_string(declared_type);
    let element_type = TypeInference::type_name_to_string(&element);
    for item in &arr.elements {
      if matches!(item, Expr::ArrayLiteral(_)) {
        self.validate_nested_array_literals(&element, item, location);
        continue;
      }
      // A non-literal element is fine when it already names an array value
      // (an existing row is deep-copied); anything else is a flat element in a
      // position that needs a row.
      let item_type = self.expr_type(item);
      if !TypeInference::types_compatible(&element_type, &item_type) {
        let item_location = self.expr_location(item);
        self.add_error(
          format!(
            "{type_str} initialiser must be a nested list of rows; \
             got an element of type '{item_type}' where '{element_type}' is expected"
          ),
          &item_location,
        );
      }
    }
  }

  /// The first depth below the outermost list at which a list was expected but
  /// a scalar was found, together with the number of elements at that level.
  /// `None` means the literal nests as deep as `rank` requires.
  fn first_flat_level(values: &[Expr], rank: u64) -> Option<(u64, usize)> {
    let mut level: Vec<&Expr> = values.iter().collect();
    for depth in 1..rank {
      let mut next: Vec<&Expr> = Vec::new();
      for value in &level {
        match value {
          Expr::ArrayLiteral(arr) => next.extend(arr.elements.iter()),
          _ => return Some((depth, level.len())),
        }
      }
      level = next;
    }
    None
  }

  /// True when any row at a depth below `rank` differs in length from its siblings.
  /// `values` are the top-level elements of a rectangular array literal.
  fn has_ragged_rows(values: &[Expr], rank: usize) -> bool {
    if rank <= 1 {
      return false;
    }
    let mut expected: Option<usize> = None;
    for value in values {
      let Expr::ArrayLiteral(arr) = value else {
        continue;
      };
      if arr.fill.is_some() {
        continue;
      }
      match expected {
        Some(len) if len != arr.elements.len() => return true,
        None => expected = Some(arr.elements.len()),
        _ => {}
      }
    }
    values.iter().any(|value| match value {
      Expr::ArrayLiteral(arr) if arr.fill.is_none() => {
        Self::has_ragged_rows(&arr.elements, rank - 1)
      }
      _ => false,
    })
  }

  /// Build the jagged spelling of a rectangular type, for a diagnostic suggestion.
  /// `2D array of i32` becomes `array of array of i32`; rank 1 is unchanged.
  fn jagged_spelling(declared_type: &TypeName) -> String {
    let mut result = match declared_type.array_element.as_ref() {
      Some(element) => TypeInference::type_name_to_string(element),
      None => TypeInference::base_type_to_string(&declared_type.base_type),
    };
    for _ in 0..declared_type.rank.max(1) {
      result = format!("array of {result}");
    }
    result
  }

  /// True when `expr` is an array literal, looking through grouping.
  ///
  /// Such a literal has no element type of its own, and an output, log, or debug
  /// statement supplies no context, so it must not reach code generation: it
  /// would either print a meaningless value or produce an internal compiler
  /// error (LDP-0003 Z1.02).
  fn is_array_literal_operand(expr: &Expr) -> bool {
    match expr {
      Expr::ArrayLiteral(_) => true,
      Expr::Grouped(inner) => Self::is_array_literal_operand(inner),
      _ => false,
    }
  }

  /// Report an array literal where a typed array operand is required.
  ///
  /// Returns whether it reported, so the caller can skip its remaining checks.
  fn reject_array_literal_operand(
    &mut self,
    expr: &Expr,
    location: &SourceLocation,
    context: &str,
  ) -> bool {
    if !Self::is_array_literal_operand(expr) {
      return false;
    }
    self.add_error(
      format!(
        "`{context}` needs a typed array operand: an array literal has no element type \
         of its own. Bind it to a declared variable first, for example \
         `var xs as array of i32 = []`, then `{context} xs` (LDP-0003 Z1.02)"
      ),
      location,
    );
    true
  }

  /// Helper: Analyze output expression (stdout/stderr/log).
  ///
  /// Output statements require a concrete, self-typing expression. A bare
  /// numeric literal has no type without an explicit cast, so it is rejected
  /// here (mirroring `visit_var_def`) rather than reaching IR generation, where
  /// it would otherwise produce an internal compiler error. An array literal has
  /// the same defect one level up — no element type — so `write [0]` and
  /// `write []` are rejected the same way `debug` rejects them.
  fn visit_output_expr(&mut self, expr: &Expr, location: &SourceLocation, context: &str) {
    let prev_root = self.format_root_allowed;
    self.format_root_allowed = context == "write";
    self.visit_expr(expr);
    self.format_root_allowed = prev_root;
    if self.reject_array_literal_operand(expr, location, context) {
      return;
    }
    if is_bare_numeric_literal(expr) {
      self.add_error(
        format!(
          "{} statement cannot infer a type for the literal '{}'. \
           Literals have no type without context; add an explicit conversion such as \
           '{} as <type>'.",
          context,
          ExpressionAnalyzer::expr_to_string(expr),
          ExpressionAnalyzer::expr_to_string(expr)
        ),
        location,
      );
    }
    let ty = self.expr_type(expr);
    if ty != "unknown"
      && ty != "nothing"
      && self.format_leaves(&ty).contains(&FormatLeaf::Pointer)
      && !self.debug_context
    {
      self.add_pointer_debug_hint(location);
    }
  }

  /// Verify an expression has a concrete type (not unknown/ambiguous).
  /// Reports a semantic error if the type can't be determined.
  fn check_expr_type_is_concrete(&mut self, expr: &Expr, location: &SourceLocation, context: &str) {
    let ty = self.expr_type_with_context(expr, None);
    if ty == "unknown" || ty == "unknown?" || ty == "?" {
      self.add_error(
        format!(
          "{} statement requires a concrete type. The expression '{}' has ambiguous type '{}'. \
           Add an explicit type conversion (e.g., `value as i32`) or type annotation.",
          context,
          crate::semantic_analysis::expression_analysis::ExpressionAnalyzer::expr_to_string(expr),
          ty
        ),
        location,
      );
    }
  }
}

impl<'a> SemanticAnalyzer<'a> {
  /// Import a symbol from another module into the current scope.
  fn import_symbol(&mut self, name: &str, symbol: &Symbol, location: &SourceLocation) {
    // Preserve the original module path from the imported symbol
    let original_module = self.symbols.get_module_path().to_string();
    self.symbols.set_module_path(symbol.module_path.clone());

    if let Err(err_msg) = self.symbols.define_symbol(
      self.symbols.current_scope().clone(),
      name,
      location,
      &symbol.data_type,
      symbol.physical_unit.clone(),
      symbol.kind.clone(),
      Linkage::Import,
      symbol.visibility.clone(),
      symbol.is_definition,
      symbol.is_initialized,
      symbol.pointer_to_type.clone(),
    ) {
      self.add_error(err_msg, location);
    }

    // Restore the original module path
    self.symbols.set_module_path(original_module);
  }

  /// Import one exported symbol, detecting ambiguity when the same name has
  /// already been imported from a *different* module. Re-importing from the same
  /// module is idempotent (a no-op).
  fn import_one(&mut self, name: &str, symbol: &Symbol, location: &SourceLocation) {
    match self.symbols.imported_var_source(name) {
      Ok(Some(src)) if src == symbol.module_path => {
        // Redundant re-import from the same source module — no-op.
      }
      Ok(Some(src)) => {
        self.add_error(
          format!(
            "Symbol '{}' imported multiple times (from '{}' and '{}'). Use a qualified path.",
            name, src, symbol.module_path
          ),
          location,
        );
      }
      Ok(None) => {
        self.import_symbol(name, symbol, location);
      }
      Err(e) => {
        self.add_error(
          format!("Failed to check import of '{}': {}", name, e),
          location,
        );
      }
    }
  }
}

impl<'a> AnalyzerResults for SemanticAnalyzer<'a> {
  fn get_errors(&self) -> &[SemanticError] {
    &self.errors
  }

  fn get_warnings(&self) -> &[SemanticError] {
    &self.warnings
  }

  fn get_symbol_table(&self, scope: VarScope) -> SymbolTable {
    self.symbols.get_symbol_table(scope)
  }

  fn get_all_symbol_tables(&self) -> HashMap<VarScope, SymbolTable> {
    self
      .symbols
      .get_all_symbol_tables()
      .unwrap_or_else(|e| ice!("get_all_symbol_tables failed: {}", e))
  }

  fn get_defined_symbols(
    &self,
  ) -> &std::collections::HashMap<String, (String, SourceLocation, bool)> {
    &self.all_defined_symbols
  }

  fn get_used_symbols(&self) -> &std::collections::HashSet<String> {
    &self.used_symbols
  }

  fn get_used_symbol_locations(&self) -> &std::collections::HashSet<String> {
    &self.used_symbol_locations
  }

  fn get_unused_symbol_locations(&self) -> &std::collections::HashSet<String> {
    &self.unused_symbol_locations
  }

  fn lookup_var_type(&self, name: &str) -> Option<String> {
    self.symbols.lookup_var_type(name)
  }

  fn lookup_function_return_type(&self, name: &str) -> Option<String> {
    self
      .get_all_symbol_tables()
      .get(&VarScope::Global)
      .and_then(|t| t.get(name))
      .map(|sym| sym.data_type.clone())
  }

  fn lookup_function(&self, name: &str) -> Option<FnInfo> {
    SemanticAnalyzer::lookup_function(self, name)
  }

  fn expr_type(&mut self, expr: &Expr) -> String {
    // Delegate to the actual expr_type method
    SemanticAnalyzer::expr_type(self, expr)
  }
}

impl<'a> SemanticAnalyzer<'a> {
  /// Analyze a switch over an enum scrutinee (variant patterns + exhaustiveness).
  fn visit_enum_switch(
    &mut self,
    switch_stmt: &SwitchStmt,
    enum_type: &str,
    all_variants: Vec<(String, String)>,
  ) {
    let all_variant_names: Vec<&str> = all_variants.iter().map(|(_, name)| name.as_str()).collect();

    // Track which variants are covered for exhaustiveness checking
    let mut covered: std::collections::HashSet<String> = std::collections::HashSet::new();
    // Track which variables are bound in which cases (for post-switch access check)
    let mut var_case_counts: std::collections::HashMap<String, usize> =
      std::collections::HashMap::new();
    // Track the expected type of each variable (None if types differ across cases)
    let mut var_types: std::collections::HashMap<String, Option<String>> =
      std::collections::HashMap::new();
    // Branch definitions for definite-assignment across case/default bodies.
    let mut switch_branch_defs: Vec<BranchDefs> = Vec::new();
    self.enter_construct();
    let flow_entry = self.flow_snapshot();

    // A payload binding is a write-through alias of the scrutinee's payload
    // (T-044): assigning to or reallocating a binding (or through a `ref`
    // parameter bound to it) writes the scrutinee's storage. The scrutinee is
    // therefore no longer a compile-time constant binding, and an array seed
    // read through it is a runtime fact.
    let binds_payload = switch_stmt.cases.iter().any(|case| {
      matches!(
        &case.pattern,
        SwitchPattern::Enum { fields, .. }
          if fields
            .iter()
            .any(|field| matches!(field, SwitchPatternField::Bind(_)))
      )
    });
    if binds_payload && let Some(root) = lvalue_root_name(&switch_stmt.value) {
      self.symbols.mark_variable_reassigned(&root);
      self.mutated_array_globals.insert(root);
    }

    for case in &switch_stmt.cases {
      let SwitchPattern::Enum {
        variant_name,
        fields,
        ..
      } = &case.pattern
      else {
        self.add_error(
          format!(
            "Cannot use a literal pattern when switching on enum '{}'; use a variant pattern",
            enum_type
          ),
          case.pattern.location(),
        );
        for stmt in &case.body {
          self.visit_stmt(stmt);
        }
        continue;
      };

      let variant_type_name = format!("{}__{}", enum_type, variant_name.node);

      if let Some(variant_info) = self.symbols.lookup_type(&variant_type_name) {
        if !covered.insert(variant_name.node.clone()) {
          self.add_error(
            format!("Duplicate case for variant '{}'", variant_name.node),
            &case.location,
          );
        }

        let variant_fields = variant_info.fields;
        if fields.len() != variant_fields.len() {
          self.add_error(
            format!(
              "Pattern for variant '{}' has {} field(s), but variant has {} field(s)",
              variant_name.node,
              fields.len(),
              variant_fields.len()
            ),
            case.pattern.location(),
          );
        } else {
          // Register pattern field bindings as variables with correct types
          for (idx, field) in fields.iter().enumerate() {
            if let SwitchPatternField::Bind(name) = field {
              let field_type_str = &variant_fields[idx].1;
              let type_annotation = Self::type_string_to_type_name(field_type_str);

              // Same name across arms shares one variable/alloca (§5.24). Only
              // the first arm actually defines it; later arms just record the
              // additional binding for cross-case access/type tracking.
              if !var_case_counts.contains_key(name) {
                self.register_variable_decl_with_pointer(
                  name,
                  case.pattern.location(),
                  Some(&type_annotation),
                  None,
                  false,
                  false,
                  true,
                  None,
                );
              }

              // Track that this variable is bound in this case
              *var_case_counts.entry(name.clone()).or_insert(0) += 1;
              // Track the type for cross-case consistency check
              let existing = var_types
                .entry(name.clone())
                .or_insert(Some(field_type_str.clone()));
              if *existing != Some(field_type_str.clone()) {
                *existing = None; // type differs → mark as inconsistent
              }
            }
          }
        }
      } else {
        self.add_error(
          format!(
            "Unknown variant '{}' for enum '{}'",
            variant_name.node, enum_type
          ),
          &variant_name.span,
        );
      }

      // Visit case body
      self.begin_branch();
      for stmt in &case.body {
        self.visit_stmt(stmt);
      }
      switch_branch_defs.push(self.end_branch());
    }

    // Mark variables not bound in all cases as switch-only (inaccessible after end switch)
    let num_cases = switch_stmt.cases.len();
    for (name, count) in &var_case_counts {
      if *count < num_cases {
        let first_loc = switch_stmt.cases[0].pattern.location().clone();
        self.branch_only_vars.insert(name.clone(), first_loc);
      } else if let Some(None) = var_types.get(name) {
        // Variable is bound in all cases but types differ — also switch-only
        let first_loc = switch_stmt.cases[0].pattern.location().clone();
        self.branch_only_vars.insert(name.clone(), first_loc);
      }
    }

    // Exhaustiveness check
    if switch_stmt.default_case.is_some() {
      // Check for unreachable default: all variants covered + default present
      let all_covered = all_variant_names.iter().all(|v| covered.contains(*v));
      if all_covered {
        let default_loc = switch_stmt
          .default_location
          .as_ref()
          .unwrap_or(&switch_stmt.location);
        self.add_error(
          format!(
            "Unreachable 'default' case: all variants of enum '{}' are already covered",
            enum_type
          ),
          default_loc,
        );
      }
    } else {
      let missing: Vec<&str> = all_variant_names
        .iter()
        .filter(|v| !covered.contains(**v))
        .copied()
        .collect();
      if !missing.is_empty() {
        self.add_error(
          format!(
            "Switch is not exhaustive: missing variant(s) '{}' of enum '{}'. Add the missing case(s) or a default case.",
            missing.join("', '"),
            enum_type
          ),
          &switch_stmt.location,
        );
      }
    }

    // Visit default case body
    self.begin_branch();
    if let Some(default_body) = &switch_stmt.default_case {
      for stmt in default_body {
        self.visit_stmt(stmt);
      }
    }
    switch_branch_defs.push(self.end_branch());

    self.join_branch_defs(switch_branch_defs);
    // Each case is a path; include the entry state so a non-exhaustive switch
    // (already an error) cannot invent a move on an unmatched path.
    let mut flow_exits = self.flow_take_construct_exits();
    flow_exits.push(flow_entry.clone());
    self.flow_join(&flow_entry, flow_exits);
    self.exit_construct();
  }

  /// Analyze a switch over a non-enum scrutinee using literal patterns.
  ///
  /// Open value spaces (integers, floats, strings, chars) require a `default`
  /// arm. `bool` is closed — covering both `true` and `false` is exhaustive.
  fn visit_value_switch(&mut self, switch_stmt: &SwitchStmt, scrutinee_type: &str) {
    let scrutinee_unit = self.expr_unit(&switch_stmt.value);
    let mut seen_keys: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut switch_branch_defs: Vec<BranchDefs> = Vec::new();
    self.enter_construct();
    let flow_entry = self.flow_snapshot();

    // For bool, the value space is {true, false}; track coverage for exhaustiveness.
    let is_bool = scrutinee_type == "bool";
    let mut bool_seen_true = false;
    let mut bool_seen_false = false;

    for case in &switch_stmt.cases {
      let SwitchPattern::Literal { value, location } = &case.pattern else {
        self.add_error(
          format!(
            "Cannot use an enum variant pattern when switching on non-enum type '{}'; use a literal",
            scrutinee_type
          ),
          case.pattern.location(),
        );
        for stmt in &case.body {
          self.visit_stmt(stmt);
        }
        continue;
      };

      if !is_switch_literal(value) {
        self.add_error("Switch case pattern must be a literal value", location);
        for stmt in &case.body {
          self.visit_stmt(stmt);
        }
        continue;
      }

      // Infer the case literal's type from the scrutinee type (numeric literals
      // take the scrutinee's bit width, mirroring assignment semantics).
      let case_type = self.expr_type_with_context(value, Some(scrutinee_type));
      if case_type != scrutinee_type {
        self.add_error(
          format!(
            "Switch case type '{}' does not match scrutinee type '{}'",
            case_type, scrutinee_type
          ),
          location,
        );
      }

      let case_unit = self.expr_unit(value);
      if !ExprUnit::same_unit(&scrutinee_unit, &case_unit) {
        self.add_error(
          format!(
            "Switch case unit {} does not match scrutinee unit {}",
            case_unit.display(),
            scrutinee_unit.display()
          ),
          location,
        );
      }

      // Duplicate detection uses a canonical key so equivalent spellings
      // (`0x1A` vs `26`, `3` vs `3.0`) are treated as the same case.
      if let Some(key) = switch_case_key(value, scrutinee_type)
        && !seen_keys.insert(key)
      {
        self.add_error("Duplicate case value in switch", location);
      }

      if is_bool && let Expr::BoolLiteral(lit) = &**value {
        if lit.value {
          bool_seen_true = true;
        } else {
          bool_seen_false = true;
        }
      }

      // Visit case body
      self.begin_branch();
      for stmt in &case.body {
        self.visit_stmt(stmt);
      }
      switch_branch_defs.push(self.end_branch());
    }

    if is_bool {
      let all_covered = bool_seen_true && bool_seen_false;
      if switch_stmt.default_case.is_some() {
        if all_covered {
          let default_loc = match switch_stmt.default_location.as_ref() {
            Some(loc) => loc,
            None => &switch_stmt.location,
          };
          self.add_error(
            "Unreachable 'default' case: all bool values are already covered",
            default_loc,
          );
        }
      } else if !all_covered {
        let mut missing = Vec::new();
        if !bool_seen_true {
          missing.push("true");
        }
        if !bool_seen_false {
          missing.push("false");
        }
        self.add_error(
          format!(
            "Switch is not exhaustive: missing case(s) '{}' of bool. Add the missing case(s) or a default case.",
            missing.join("', '")
          ),
          &switch_stmt.location,
        );
      }
    } else if switch_stmt.default_case.is_none() {
      self.add_error(
        format!(
          "Switch on non-enum type '{}' requires a default case (the value space is open)",
          scrutinee_type
        ),
        &switch_stmt.location,
      );
    }

    // Visit default case body
    self.begin_branch();
    if let Some(default_body) = &switch_stmt.default_case {
      for stmt in default_body {
        self.visit_stmt(stmt);
      }
    }
    switch_branch_defs.push(self.end_branch());

    self.join_branch_defs(switch_branch_defs);
    // Each case is a path; include the entry state so a non-exhaustive switch
    // (already an error) cannot invent a move on an unmatched path.
    let mut flow_exits = self.flow_take_construct_exits();
    flow_exits.push(flow_entry.clone());
    self.flow_join(&flow_entry, flow_exits);
    self.exit_construct();
  }
}

impl<'a> AstVisitor<()> for SemanticAnalyzer<'a> {
  /// Dispatch an expression, consuming the one-shot `format_root_allowed` flag.
  ///
  /// Only the root expression of an allowed position sees the flag; every
  /// nested expression sees `false`, so an implicit format clause must be
  /// written on the operand itself, not buried in a subexpression.
  fn visit_expr(&mut self, expr: &Expr) {
    let root = std::mem::replace(&mut self.format_root_allowed, false);
    match expr {
      Expr::Binary(bin) => self.visit_binary(bin),
      Expr::Unary(un) => self.visit_unary(un),
      Expr::Conversion(conv) => {
        self.format_root_allowed = root;
        self.visit_conversion(conv);
      }
      Expr::Identifier(id) => self.visit_identifier(id),
      Expr::IntLiteral(lit) => self.visit_int_literal(lit),
      Expr::UintLiteral(lit) => self.visit_uint_literal(lit),
      Expr::FloatLiteral(lit) => self.visit_float_literal(lit),
      Expr::HexLiteral(lit) => self.visit_hex_literal(lit),
      Expr::BinaryLiteral(lit) => self.visit_binary_literal(lit),
      Expr::CharLiteral(lit) => self.visit_char_literal(lit),
      Expr::BoolLiteral(lit) => self.visit_bool_literal(lit),
      Expr::StringLiteral(lit) => self.visit_string_literal(lit),
      Expr::ArrayLiteral(lit) => self.visit_array_literal(lit),
      Expr::LexiconLiteral(lit) => self.visit_lexicon_literal(lit),
      Expr::KeyIn(key_in) => self.visit_key_in(key_in),
      Expr::Exists(inner) => self.visit_exists(inner),
      Expr::FnCallExpr(fn_call) => self.visit_fn_call_expr(fn_call),
      Expr::IndirectCall(call) => self.visit_indirect_call_expr(call),
      Expr::MemberAccess(acc) => self.visit_member_access(acc),
      Expr::ArrayIndex(idx) => self.visit_array_index(idx),
      Expr::CompilerConst(cc) => self.visit_compiler_const(cc),
      Expr::Grouped(inner) => {
        if root {
          self.format_root_allowed = true;
        }
        self.visit_expr(inner);
      }
      Expr::HasValue(inner) => self.visit_has_value(inner),
      Expr::HasNoValue(inner) => self.visit_has_no_value(inner),
      Expr::NothingExpr => self.visit_nothing_expr(),
      Expr::HasErrors => self.visit_has_errors(),
      Expr::LastError => self.visit_last_error(),
      Expr::TryPropagate(inner) => self.visit_try_propagate(inner),
      Expr::Allocate(alloc) => self.visit_allocate(alloc),
    }
  }

  /// Analyze all top-level statements.
  fn visit_program(&mut self, program: &Program) {
    // Track whether we've seen non-use statements to warn about misplaced use statements
    let mut seen_non_use_stmt = false;
    // Track the first test suite's location to enforce "test suite last".
    let mut seen_test_suite_location: Option<SourceLocation> = None;

    for stmt in &program.statements {
      // Check for use statement ordering: use statements should be at the beginning
      match stmt {
        Stmt::Use(use_stmt) => {
          if seen_non_use_stmt {
            self.add_warning(
              "use statements should be at the beginning of the file",
              &use_stmt.location,
            );
          }
          if let Some(loc) = &seen_test_suite_location {
            self.add_error("test suite must be the last top-level statement", loc);
          }
        }
        // Comments and docs don't count as "real" statements for ordering purposes
        Stmt::Comment(_) | Stmt::Doc(_) => {}
        Stmt::TestSuite(suite) => {
          seen_test_suite_location = Some(suite.location.clone());
          seen_non_use_stmt = true;
        }
        _ => {
          if let Some(loc) = &seen_test_suite_location {
            self.add_error("test suite must be the last top-level statement", loc);
          }
          seen_non_use_stmt = true;
        }
      }
      self.visit_stmt(stmt);
    }

    // Check borrows of long-lived storage now that every write in this module
    // has been visited (LDP-0003 §3.1.4, §8.1.2).
    self.check_shared_storage_borrows();

    // Seed copies (`var copy as array of T = seed`) need the whole module's
    // mutation set too: the write that disqualifies a seed may sit in a
    // function visited after the declaration (LDP-0003 §2.1.6).
    self.resolve_pending_seed_initializers();

    // Emit warnings for unused symbols
    self.emit_unused_warnings();

    // Link the global symbol table to the Program AST node
    if let Some(global_table) = self
      .symbols
      .get_all_symbol_tables()
      .unwrap_or_else(|e| ice!("get_all_symbol_tables failed: {}", e))
      .get(&VarScope::Global)
    {
      *program.global_symbol_table.borrow_mut() = Some(global_table.clone());
    }
  }

  /// Validate a test suite: module scope, no nesting, at least one case, and
  /// resolve symbols in every case body normally.
  fn visit_test_suite(&mut self, test_suite: &TestSuiteStmt) {
    if self.in_test_case {
      self.add_error(
        "test suites cannot be nested inside a test case",
        &test_suite.location,
      );
      return;
    }
    if self.symbols.current_scope() != &VarScope::Global {
      self.add_error(
        "test suite is only allowed at module scope",
        &test_suite.location,
      );
      return;
    }
    if test_suite.cases().next().is_none() {
      self.add_error(
        "test suite requires at least one test case",
        &test_suite.location,
      );
    }
    // Duplicate test-suite names are an error (suite/case scope keys are suite-qualified).
    if !self.seen_test_suite_names.insert(test_suite.name.clone()) {
      self.add_error(
        format!("duplicate test suite name '{}'", test_suite.name),
        &test_suite.location,
      );
    }

    // Collect suite-level declarations (before the first case) and cases. A
    // `var`/`fn` after the first test case is a structural error: declarations
    // are hoisted to the top of the suite, and allowing them interleaved with
    // cases would make scope ordering ambiguous.
    let mut declarations: Vec<&Stmt> = Vec::new();
    let mut cases: Vec<&TestCaseStmt> = Vec::new();
    let mut seen_case = false;
    for item in &test_suite.items {
      match item {
        TestSuiteItem::Declaration(stmt) => {
          if seen_case {
            let (name, location) = match stmt.as_ref() {
              Stmt::VarDef(v) => (v.name.node.clone(), &v.location),
              Stmt::FnDef(f) => (f.name.node.clone(), &f.location),
              _ => ("<declaration>".to_string(), &test_suite.location),
            };
            self.add_error(
              format!(
                "suite-level declaration '{}' must appear before the first test case",
                name
              ),
              location,
            );
          } else {
            declarations.push(stmt.as_ref());
          }
        }
        TestSuiteItem::Case(case) => {
          seen_case = true;
          cases.push(case);
        }
        TestSuiteItem::Comment(_) | TestSuiteItem::Doc(_) => {}
      }
    }

    // Duplicate test-case names within a suite are an error.
    let mut seen_case_names = std::collections::HashSet::new();
    for case in &cases {
      if !seen_case_names.insert(case.name.clone()) {
        self.add_error(
          format!(
            "duplicate test case name '{}' in test suite '{}'",
            case.name, test_suite.name
          ),
          &case.location,
        );
      }
    }

    // Enter the suite scope (module-level globals become invisible), analyze
    // suite-level declarations, then analyze cases (which fall back to the suite
    // scope rather than the global scope).
    self.symbols.enter_suite_scope(&test_suite.name);
    self.current_suite_name = Some(test_suite.name.clone());

    // The `variables.function_qualified_name` column stores the suite name as the
    // suite scope key and has a foreign key to `functions.qualified_name`.
    // Register a pseudo-function row for the suite name so suite-level variables
    // satisfy that foreign key (mirroring how test cases register a pseudo-
    // function for their case scope).
    if let Err(e) = self.symbols.define_function(
      &test_suite.name,
      &test_suite.location,
      "nothing",
      None,
      FnInfo {
        parameters: Vec::new(),
        return_unit: None,
        body: Vec::new(),
      },
      Linkage::Internal,
    ) {
      self.add_error(
        format!("Failed to register test suite scope: {}", e),
        &test_suite.location,
      );
    }

    for stmt in declarations {
      match stmt {
        // Suite functions get a suite-qualified name so they don't collide with
        // global functions; suite vars register into the suite scope directly.
        Stmt::FnDef(fn_def) => self.visit_suite_fn_def(fn_def),
        _ => self.visit_stmt(stmt),
      }
    }
    for case in cases {
      self.visit_test_case(case);
    }

    self.current_suite_name = None;
    self.symbols.exit_suite_scope();
  }

  /// Visit a single test case: reject nesting and resolve its body normally.
  ///
  /// Test cases behave like functions: variables defined in a case are
  /// case-local (invisible to other cases, other suites, and non-test code),
  /// and lookups fall through to the enclosing suite scope (module globals are
  /// invisible).
  fn visit_test_case(&mut self, test_case: &TestCaseStmt) {
    if self.in_test_case {
      self.add_error("test cases cannot be nested", &test_case.location);
      return;
    }
    self.in_test_case = true;

    // Give the case a distinct function-like scope so its variables don't leak
    // into other cases, other suites, or non-test code. The scope key is the
    // suite-qualified case name (duplicate names are rejected in
    // `visit_test_suite`).
    let suite_name = match self.current_suite_name.as_deref() {
      Some(s) => s,
      None => ice!("visit_test_case called outside a test suite — this is a compiler bug"),
    };
    let scope_key = FnScopeKey {
      name: format!("{}::{}", suite_name, test_case.name),
      param_types: Vec::new(),
      param_units: Vec::new(),
      return_type: "nothing".to_string(),
    };
    // Register a pseudo-function so the scope is reconstructable from the
    // database (needed by IR-gen symbol lookups and symbol-table display).
    if let Err(e) = self.symbols.define_function(
      &scope_key.name,
      &test_case.location,
      "nothing",
      None,
      FnInfo {
        parameters: Vec::new(),
        return_unit: None,
        body: test_case.body.clone(),
      },
      Linkage::Internal,
    ) {
      self.add_error(
        format!("Failed to register test case scope: {}", e),
        &test_case.location,
      );
      self.in_test_case = false;
      return;
    }
    self.symbols.enter_test_case_scope(scope_key);

    // Each test case gets a fresh frame like a function: save the enclosing
    // state, clear the per-frame tracking, and restore it afterwards so one
    // case (or the module) never sees another case's freezes, origins, or
    // control-flow state (LDP-0003 §3.1.2/§3.1.4, LDP-0005 rev 38).
    let outer_local_owned = std::mem::take(&mut self.local_owned_vars);
    let outer_frozen_roots = std::mem::take(&mut self.frozen_roots);
    let outer_frozen_paths = std::mem::take(&mut self.frozen_paths);
    let outer_active_traversals = std::mem::take(&mut self.active_traversals);
    let outer_receiver_freezes = std::mem::take(&mut self.active_receiver_freezes);
    let outer_stack_lowerable = std::mem::take(&mut self.stack_lowerable_names);
    let outer_flow = std::mem::take(&mut self.flow);
    let outer_flow_entry = std::mem::take(&mut self.flow_entry_stack);
    let outer_flow_exits = std::mem::take(&mut self.flow_exits_stack);

    // Save scope symbols to check for unused case-local variables.
    let scope_start = self.scope_symbols.len();
    for stmt in &test_case.body {
      self.visit_stmt(stmt);
    }

    // A test case is a function-like scope: warn about allocate() calls without
    // a matching release / on exit release, just like in a function body.
    self.emit_missing_release_warnings();

    let local_symbols: Vec<String> = self.scope_symbols.drain(scope_start..).collect();
    self.emit_scope_unused_warnings(local_symbols);

    self.local_owned_vars = outer_local_owned;
    self.frozen_roots = outer_frozen_roots;
    self.frozen_paths = outer_frozen_paths;
    self.active_traversals = outer_active_traversals;
    self.active_receiver_freezes = outer_receiver_freezes;
    self.stack_lowerable_names = outer_stack_lowerable;
    self.flow = outer_flow;
    self.flow_entry_stack = outer_flow_entry;
    self.flow_exits_stack = outer_flow_exits;

    self.symbols.exit_function();
    self.in_test_case = false;
  }

  /// Process a module use statement.
  ///
  /// Use statements must be at global scope. This method resolves the module
  /// path, looks up exported symbols, and imports them into the current scope.
  ///
  /// # Errors
  ///
  /// - `"use statements are only allowed at module scope"` if the use
  ///   statement appears inside a function body.
  /// - `"Symbol 'X' is not exported from module 'Y'"` if a named import
  ///   refers to a non-exported symbol.
  fn visit_use(&mut self, use_stmt: &UseStmt) {
    if self.symbols.current_scope() != &VarScope::Global {
      self.add_error(
        "use statements are only allowed at module scope",
        &use_stmt.location,
      );
      return;
    }

    // Special case: `use all from std.full` (the full stdlib) with pre-loaded signatures.
    // Only the glob form is the full stdlib; a named import such as
    // `use abs from std.full` is a normal selective import handled below.
    if use_stmt.origin.node == ModuleOrigin::Std
      && use_stmt.path.len() == 1
      && use_stmt.path[0].node == "full"
      && matches!(use_stmt.imports, UseImports::All)
    {
      // For stdlib, the symbols should be pre-loaded via load_stdlib_signatures()
      let key = format!("use_std_seen:{}", self.symbols.get_module_path());
      if self
        .symbols
        .get_metadata(&key)
        .unwrap_or_else(|e| ice!("get_metadata('{}') failed: {}", key, e))
        .is_some()
      {
        self.add_warning(
          "Redundant 'use all from std.full': stdlib symbols are already available",
          &use_stmt.location,
        );
      } else {
        self.symbols.set_metadata(&key, "1");
        // Warn about earlier selective imports that are now redundant
        for (submod, symbols) in self.get_std_submodules_from_db() {
          self.add_warning(
            format!(
              "Redundant import from 'std.{}': symbols '{}' are now available via 'use all from std.full'",
              submod, symbols
            ),
            &use_stmt.location,
          );
        }
      }
      return;
    }

    // Track selective std sub-module imports (and their symbol names) in the database
    if use_stmt.origin.node == ModuleOrigin::Std
      && use_stmt.path.len() == 1
      && matches!(use_stmt.imports, UseImports::Named(_))
    {
      let submod = &use_stmt.path[0].node;
      let symbols = use_stmt.imports.names().join(", ");
      let key = format!("std_submod:{}:{}", self.symbols.get_module_path(), submod);
      self.symbols.set_metadata(&key, &symbols);
    }

    // Warn about redundant imports when `use all from std.full` already covers them
    if use_stmt.origin.node == ModuleOrigin::Std
      && use_stmt.path.len() == 1
      && matches!(use_stmt.imports, UseImports::Named(_))
    {
      let use_std_key = format!("use_std_seen:{}", self.symbols.get_module_path());
      if self
        .symbols
        .get_metadata(&use_std_key)
        .unwrap_or_else(|e| ice!("get_metadata('{}') failed: {}", use_std_key, e))
        .is_some()
      {
        let symbols = use_stmt.imports.names().join(", ");
        self.add_warning(
          format!(
            "Redundant import from 'std.{}': symbols '{}' are already available via 'use all from std.full'",
            use_stmt.path[0].node, symbols
          ),
          &use_stmt.location,
        );
      }
    }

    // For stdlib modules being compiled, skip use statement processing
    // Stdlib modules are analyzed in dependency order, so symbols are already in the database
    if crate::semantic_analysis::module_resolver::is_stdlib_path(&use_stmt.location.source_file) {
      return;
    }

    let resolver = match &self.module_resolver {
      Some(r) => r.clone(),
      None => {
        self.add_error(
          "Internal error: module resolver not initialized for use statement. \
           The compiler was not configured for multi-file compilation.",
          &use_stmt.location,
        );
        return;
      }
    };

    let current_file = match &self.current_module_path {
      Some(p) => p.clone(),
      None => {
        self.add_error(
          "Internal error: current module path not set during use statement analysis. \
           Unable to resolve imported modules.",
          &use_stmt.location,
        );
        return;
      }
    };

    let resolver_ref = resolver.borrow();
    let target_path =
      resolver_ref.resolve_module_path(use_stmt.origin.node, &use_stmt.path, &current_file);
    let canonical_target = match target_path.canonicalize() {
      Ok(canonical) => canonical,
      Err(e) => ice!(
        "failed to canonicalize module path '{}' resolved from '{}': {} — the module graph \
         is built from existing files",
        target_path.display(),
        use_stmt.location.source_file,
        e
      ),
    };
    let target_id = ModuleId::new(canonical_target);

    // The SQLite symbol manager is the single source of truth for a module's
    // exported symbols. The database keys modules by file name (see
    // `set_current_module_path`), so derive that name from the canonical path.
    let target_module_path = match target_id.path().file_name() {
      Some(name) => name.to_string_lossy().to_string(),
      None => target_id.path().to_string_lossy().to_string(),
    };

    let exports = match self.symbols.get_exports(&target_module_path) {
      Ok(e) => e,
      Err(e) => {
        self.add_error(
          format!("Failed to read exports of module '{}': {}", target_id, e),
          &use_stmt.location,
        );
        return;
      }
    };

    match &use_stmt.imports {
      UseImports::All => {
        for (name, symbol) in &exports {
          self.import_one(name, symbol, &use_stmt.location);
        }
      }
      UseImports::Named(names) => {
        for name_span in names {
          let name = &name_span.node;
          match exports.get(name) {
            Some(symbol) => self.import_one(name, symbol, &name_span.span),
            None => {
              // A C-ABI export is deliberately absent from the Lale module API
              // (LDP-0003 §3.3): say so instead of a blanket "not exported".
              let message = match self
                .symbols
                .lookup_function_qualified_name_and_linkage(name)
              {
                Ok(Some((_, linkage))) if linkage == "export_c" => format!(
                  "'{name}' is a C-ABI export, not a Lale module export: a C caller uses its \
                   plain symbol name, and `use` cannot import it; add an `export fn` wrapper \
                   for Lale callers (LDP-0003 §3.3)"
                ),
                _ => format!(
                  "Symbol '{}' is not exported from module '{}'",
                  name, target_id
                ),
              };
              self.add_error(message, &name_span.span);
            }
          }
        }
      }
    }
  }

  /// Register a type definition.
  ///
  /// Type definitions must be at global scope. Attempting to define
  /// a type inside a function will result in a scope error.
  ///
  /// # Errors
  ///
  /// - `"Type definitions are only allowed at global scope"` if the type
  ///   is defined inside a function body.
  fn visit_type_def(&mut self, type_def: &TypeDefStmt) {
    // Type definitions must be at global scope
    if self.symbols.current_scope() != &VarScope::Global {
      self.add_error(
        "Type definitions are only allowed at global scope",
        &type_def.location,
      );
      return;
    }

    if self.reject_reserved_pi(&type_def.name.node, &type_def.location) {
      return;
    }

    // Check each field's type for backend restrictions and array-notation rules.
    for field in &type_def.fields {
      self.visit_type_name(&field.field_type);
      // `inline` is a field-only modifier and only meaningful on an array field
      // (LDP-0003 §4.2.11): it stores the elements directly in the struct, with no descriptor.
      if field.is_inline && !field.field_type.is_array() {
        self.add_error(
          "`inline` is only valid on an array field (e.g. `values as inline array of i32 of 3 elements`)",
          &field.location,
        );
      }
      if field.is_inline && field.field_type.is_reference() {
        self.add_error(
          "`inline` cannot be applied to a reference field; a reference is an 8-byte pointer \
           (LDP-0003 §3.1.4)",
          &field.location,
        );
      }
      // A non-`inline` array field is an ABI descriptor owned by the struct's
      // lifecycle (LDP-0003): construction, copy, destruction, and
      // `ref to` all recurse through it. A reference field owns nothing, so it
      // is an ordinary 8-byte pointer, and an `inline` field is the
      // descriptorless fixed form (§3.2.1).
    }

    // Register the type in the type definition registry (not symbol table)
    let type_def_name = &type_def.name.node;

    // Remember which fields are `inline` fixed arrays (and their extents), so an
    // array view of one — which needs a synthesised descriptor — can be
    // diagnosed where it is used, and its literal initialiser can be checked
    // against the declared shape (LDP-0003 §3.2.1).
    let mut inline_fields: std::collections::HashMap<String, Vec<u64>> =
      std::collections::HashMap::new();
    for field in type_def.fields.iter().filter(|field| field.is_inline) {
      let mut extents = Vec::with_capacity(field.field_type.array_dimensions.len());
      for dim in &field.field_type.array_dimensions {
        match dim {
          Expr::UintLiteral(lit) if lit.value > 0 => extents.push(lit.value),
          Expr::IntLiteral(lit) if lit.value > 0 => extents.push(lit.value as u64),
          Expr::UintLiteral(_) => {
            // Keep the declared zero so the shape diagnostic reads `0`, not
            // `?`; the extent itself is still rejected below (LDP-0003 §3.2.1).
            extents.push(0);
            self.add_error(
              "an `inline` array extent must be a positive compile-time constant \
               (LDP-0003 §3.2.1)",
              &field.location,
            );
          }
          Expr::IntLiteral(lit) => {
            if lit.value == 0 {
              extents.push(0);
            }
            self.add_error(
              "an `inline` array extent must be a positive compile-time constant \
               (LDP-0003 §3.2.1)",
              &field.location,
            );
          }
          _ => self.add_error(
            "an `inline` array extent must be a positive compile-time constant \
             (LDP-0003 §3.2.1)",
            &field.location,
          ),
        }
      }
      inline_fields.insert(field.name.node.clone(), extents);
    }
    if !inline_fields.is_empty() {
      self
        .inline_array_fields
        .insert(type_def_name.clone(), inline_fields);
    }

    // Extract field information
    let fields: Vec<TypeFieldInfo> = type_def
      .fields
      .iter()
      .map(|field| {
        let field_name = field.name.node.clone();
        let field_type = TypeInference::type_name_to_string(&field.field_type);
        let field_unit = field.unit.as_ref().map(|u| u.raw.clone());
        let field_private = field.is_private;
        (
          field_name,
          field_type,
          field_unit,
          field_private,
          field.is_inline,
        )
      })
      .collect();

    self
      .symbols
      .define_type_with_fields(type_def_name, type_def.location.clone(), fields);
  }

  /// Register an enum definition.
  ///
  /// Enum definitions must be at global scope. Each variant is stored as
  /// a separate type definition with auto-generated field names (field0, field1, ...).
  /// The enum name itself is also registered as a type for reference.
  /// Constructor functions are registered for each variant so they can be called.
  ///
  /// # Errors
  ///
  /// - `"Enum definitions are only allowed at global scope"` if the enum
  ///   is defined inside a function body.
  fn visit_enum_def(&mut self, enum_def: &EnumDefStmt) {
    // Enum definitions must be at global scope
    if self.symbols.current_scope() != &VarScope::Global {
      self.add_error(
        "Enum definitions are only allowed at global scope",
        &enum_def.location,
      );
      return;
    }

    if self.reject_reserved_pi(&enum_def.name.node, &enum_def.location) {
      return;
    }

    // Register the enum name itself as a type (so lookup_type works)
    let enum_name = &enum_def.name.node;
    self
      .symbols
      .define_type_with_fields(enum_name, enum_def.location.clone(), vec![]);

    // Register each variant as a separate type definition and constructor function
    for variant in &enum_def.variants {
      let variant_type_name = format!("{}__{}", enum_name, variant.name.node);

      // Validate that all field types are known types, and run the same
      // array/reference gating applied at every other type position. Enum variant
      // fields are a type position too.
      for field in &variant.fields {
        self.visit_type_name(&field.type_annotation);
        if let BaseType::Custom(type_name) = &field.type_annotation.base_type
          && field.type_annotation.lexicon_value.is_none()
          && !self.symbols.lookup_type(type_name).is_some()
        {
          self.add_error(
            format!(
              "Unknown type '{}' in variant field of enum '{}'",
              type_name, enum_name
            ),
            &field.location,
          );
        }
      }

      // Convert variant fields to type fields
      let fields: Vec<TypeFieldInfo> = variant
        .fields
        .iter()
        .map(|field| {
          let field_name = field.name.node.clone();
          let field_type = TypeInference::type_name_to_string(&field.type_annotation);
          let field_unit = field.unit.as_ref().map(|u| u.raw.clone());
          // An enum variant field is never an `inline` array; the field tuple
          // carries the flag for every type so the store stays uniform.
          (field_name, field_type, field_unit, false, false)
        })
        .collect();

      self
        .symbols
        .define_type_with_fields(&variant_type_name, variant.location.clone(), fields);

      // Register the constructor function: variant_type_name() -> variant_type_name
      // Each variant constructor takes the variant fields as parameters and returns the variant type.
      let constructor_params: Vec<Parameter> = variant
        .fields
        .iter()
        .map(|f| Parameter {
          pass_mode: f.pass_mode,
          name: f.name.clone(),
          type_annotation: f.type_annotation.clone(),
          unit: f.unit.clone(),
          location: f.location.clone(),
        })
        .collect();

      // Clone before moving into the first define_function call
      let simple_name_params = constructor_params.clone();

      if let Err(e) = self.symbols.define_function(
        &variant_type_name,
        &variant.location,
        &variant_type_name, // return_type as string
        None,               // return_unit
        FnInfo {
          parameters: constructor_params,
          return_unit: None,
          body: vec![],
        },
        Linkage::Internal,
      ) {
        self.add_error(
          format!("Failed to register function '{}': {}", variant_type_name, e),
          &variant.location,
        );
      }

      // Also register the variant's simple name (e.g. "Circle") as a function
      // with the same parameters as the constructor, so it can be used naturally:
      // `var s as Shape = Circle(5.0)` or `var c as Color = Red`
      // The return type is the enum name (e.g. "Shape"), not the variant type.
      if let Err(e) = self.symbols.define_function(
        &variant.name.node,
        &variant.location,
        enum_name, // return_type: the enum type (e.g. "Shape")
        None,
        FnInfo {
          parameters: simple_name_params,
          return_unit: None,
          body: vec![],
        },
        Linkage::Internal,
      ) {
        self.add_error(
          format!("Failed to register function '{}': {}", variant.name.node, e),
          &variant.location,
        );
      }
    }
  }

  /// Register defined variable and analyze its value.
  ///
  /// Unit assignment rules:
  /// 1. LHS has unit, RHS is unitless → Use declared unit (accepted)
  /// 2. LHS is unitless, RHS has unit → Infer unit from RHS
  /// 3. Both have units → Must match, otherwise error
  /// 4. Both unitless → No unit
  fn visit_var_def(&mut self, def: &VarDefStmt) {
    // A declaration with no initialiser states its whole value as a shape: a
    // zero-product array with constant extents (LDP-0003 §2.1.11). It has no
    // value expression to analyse, so it takes its own small path.
    let Some(value_expr) = def.value.as_ref() else {
      self.validate_shape_only_var_def(def);
      return;
    };

    if self.is_provably_nonempty_lexicon(value_expr) {
      self.flow.nonempty_lexicons.insert(def.name.node.clone());
    } else {
      self.flow.nonempty_lexicons.remove(&def.name.node);
    }

    // Set the current assignment type context for binary operation checking
    let assignment_type = def
      .type_annotation
      .as_ref()
      .map(TypeInference::type_name_to_string);
    let old_context = self.current_assignment_type.take();
    self.current_assignment_type = assignment_type.clone();
    let old_unit = self.current_assignment_unit.take();
    self.current_assignment_unit = Some(ExprUnit::from_option(&def.unit));

    self.visit_expr(value_expr);

    // A module-level `var` initialises to compile-time constant data
    // (ARCHITECTURE §5.29, LDP-0003 §2.1.6): the value — and, for an array,
    // every element — is baked into the program file, so module load performs no
    // allocation. A value produced by a user function or a runtime operation has
    // to be built by top-level code instead.
    //
    // A declaration nested in top-level control flow is not such a global: it
    // runs in source order inside the synthetic `main`, so a per-iteration value
    // is well defined (`loop … var vel = v * i …`). No other module's constant
    // initialiser can read it either, because a non-constant global is not a
    // constant seed.
    if self.symbols.current_scope() == &VarScope::Global && self.sibling_defined_stack.is_empty() {
      let type_str = match &def.type_annotation {
        Some(annotation) => TypeInference::type_name_to_string(annotation),
        None => self.expr_type(value_expr),
      };
      if Self::needs_constant_global_initializer(&type_str) {
        if self.is_constant_initializer(value_expr, Some(&type_str)) {
          // A plain array constant may seed a later global. An optional array
          // is not a seed, but its payload is already a folded constant, so
          // `value of` over it can fold too (LDP-0003 §2.1.6). `nothing` has no
          // payload, and unwrapping it would abort at run time, so it does not
          // qualify.
          if is_array_type_str(&type_str) && !is_optional_owning_type(&type_str) {
            self.constant_array_globals.insert(def.name.node.clone());
          } else if self.optional_payload_kind(&type_str) == OptionalPayloadKind::Aggregate
            && !Self::is_nothing_expr(value_expr)
          {
            self
              .constant_optional_aggregates
              .insert(def.name.node.clone());
          }
        } else if self.defer_array_seed_initializer(
          &def.name.node,
          &type_str,
          value_expr,
          &def.location,
        ) {
          // The seed's mutation set is only complete after the whole module has
          // been visited; `resolve_pending_seed_initializers` decides.
        } else {
          let subject = match value_expr {
            Expr::ArrayLiteral(_) => "part of the array initialiser".to_string(),
            other => format!("'{}'", ExpressionAnalyzer::expr_to_string(other)),
          };
          self.add_error(
            format!(
              "a module-level `var` needs a compile-time constant initialiser; {subject} is \
               computed when the program runs. Move the setup into top-level code \
               (ARCHITECTURE §5.29, LDP-0003 §2.1.6)"
            ),
            &def.location,
          );
        }
      }
      // An exported global can be written by another module, so it is not a
      // usable constant seed.
      if def.is_export {
        self.mutated_array_globals.insert(def.name.node.clone());
      }
    }

    // Binding a reference freezes the origin's root for the rest of the
    // function, and — for a sub-object origin — the referenced path
    // (LDP-0003 §3.1.4, §8.1.2). A `ref to` initialiser always produces a
    // reference, whether the declaration spells the type or infers it.
    self.freeze_reference_binding(value_expr, &def.location);

    // A reference may not be stored in long-lived storage — a module global or a
    // suite variable shared by every case — because both outlive the frame that
    // produced the origin (LDP-0003 §3.1.4, §8.1.2). A `type` or enum value can
    // carry the reference in a field, so the rule is transitive; a declaration
    // without a type annotation is checked through the initialiser's inferred
    // type.
    if let Some(storage) = self.declaration_storage() {
      let storage_desc = storage.description();
      if matches!(
        def.type_annotation.as_ref().map(|t| &t.ownership),
        Some(TypeOwnership::Ref { .. })
      ) {
        self.add_error(
          format!(
            "a reference cannot be stored in {storage_desc}; references never escape \
             their function (LDP-0003 §3.1.4)"
          ),
          &def.location,
        );
      } else {
        let type_str = match &def.type_annotation {
          Some(annotation) => TypeInference::type_name_to_string(annotation),
          None => self.expr_type(value_expr),
        };
        if let Some(path) = self.reference_path_in_type(&type_str) {
          self.add_error(
            format!(
              "{} cannot be stored in {storage_desc}; references never escape their function \
               (LDP-0003 §3.1.4)",
              Self::reference_escape_subject(&type_str, &path)
            ),
            &def.location,
          );
        }
      }
    }

    // Restore the old context
    self.current_assignment_type = old_context;
    self.current_assignment_unit = old_unit;

    // Check type for backend restrictions
    if let Some(declared_type) = &def.type_annotation {
      self.visit_type_name(declared_type);
    }

    // Type compatibility block above is skipped for an unannotated declaration;
    // an empty lexicon literal needs a declared lexicon type for contextual
    // typing (LDP-0005 §2, criterion 11).
    if def.type_annotation.is_none()
      && let Expr::LexiconLiteral(literal) = value_expr
      && literal.entries.is_empty()
    {
      self.add_error(
        "an empty lexicon literal needs a declared lexicon type for its key and value \
         types (LDP-0005 §2, criterion 11)",
        &literal.location,
      );
    }

    // Check type compatibility: if a type is declared, RHS must match exactly
    // Exception: numeric literals can infer their type from the declared type
    // Also: fill literals with explicit type annotations don't need type inference
    if let Some(declared_type) = &def.type_annotation {
      let declared_type_str = TypeInference::type_name_to_string(declared_type);
      // Use context-aware type inference: literals infer type from the declaration
      let rhs_type = self.expr_type_with_context(value_expr, Some(&declared_type_str));
      let is_fill_literal = if let Expr::ArrayLiteral(arr) = value_expr {
        arr.fill.is_some()
      } else {
        false
      };

      // Check if this is a `value at p unsafe bitcast` pattern
      // AST structure: UnsafeValueAt(UnsafeBitcast(Identifier))
      // For unsafe bitcast, the type is determined by the assignment context (bit reinterpretation)
      let is_unsafe_bitcast_pattern = if let Expr::Unary(value_at_unary) = value_expr {
        if matches!(value_at_unary.operator, UnaryOp::UnsafeValueAt) {
          if let Expr::Unary(unsafe_bitcast_unary) = &*value_at_unary.operand {
            matches!(unsafe_bitcast_unary.operator, UnaryOp::UnsafeBitcast)
          } else {
            false
          }
        } else {
          false
        }
      } else {
        false
      };

      // An owning array never converts implicitly from a reference: the two are
      // distinct types and `copy of` is the explicit spelling (LDP-0003 §3.1.4).
      let declared_owns_array = def
        .type_annotation
        .as_ref()
        .is_some_and(|t| t.array_element.is_some() && !t.is_reference());
      if declared_owns_array && TypeInference::type_string_contains_reference(&rhs_type) {
        self.add_error(
          format!(
            "Type mismatch for '{}': declared type is '{}' (an owning array) but the \
             initialiser is the reference '{}'; a reference is not implicitly converted to an \
             owning array, use `copy of` (LDP-0003 §3.1.4)",
            def.name.node, declared_type_str, rhs_type
          ),
          &def.location,
        );
      }

      // Check for actual type mismatches that require conversion
      // - Allow numeric literals/introspection to assign to any numeric type (inference)
      // - Allow widening conversions for binary arithmetic (e.g. i64 → f64)
      // - Reject narrowing / same-width signed↔unsigned (e.g. u64 → i64, u64 → u8)
      // - Reject assigning non-numeric expressions to numeric types
      // - Reject assigning numeric to non-numeric types
      // - Allow unsafe bitcast patterns (type determined by declaration context)
      // - Allow fill literals (type determined by annotation)
      let is_numeric_literal = TypeChecker::is_numeric_literal_expr(value_expr);
      let is_float_literal = TypeChecker::is_float_literal(value_expr);
      let is_binary_arithmetic = TypeChecker::is_binary_arithmetic(value_expr);
      let is_declared_numeric = matches!(
        declared_type_str.as_str(),
        "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f16" | "f32" | "f64"
      );
      let is_declared_float = matches!(declared_type_str.as_str(), "f16" | "f32" | "f64");

      let types_ok = if is_unsafe_bitcast_pattern {
        // Unsafe bitcast: type is determined by declaration, skip normal type check
        // Bit-width compatibility is checked separately
        true
      } else if is_fill_literal {
        // Fill literal: type is determined by annotation, not the literal
        // Detailed validation happens in validate_array_initialization
        true
      } else if TypeInference::types_compatible(&declared_type_str, &rhs_type) {
        // Exact match or allowed compatibility (arrays, etc.)
        true
      } else if is_declared_numeric
        && ((is_numeric_literal && !is_float_literal)
          || (is_float_literal && is_declared_float)
          || (is_binary_arithmetic
            && is_widening_numeric_conversion(&rhs_type, &declared_type_str)))
      {
        // Integer literal/introspection (infers), float literal to a float target
        // (precision loss by design), or a widening arithmetic result (e.g.
        // i64 → f64): allow.
        true
      } else if def
        .type_annotation
        .as_ref()
        .is_some_and(|t| t.array_element.is_some() && !t.is_reference())
      {
        // The declared type is an owning dynamic array. A literal's inferred
        // spelling and the declared spelling may differ in shape notation even
        // when the initialiser is valid (extents are values, not part of the
        // type). The initialiser's shape and element types are checked
        // separately, so no type-mismatch error is reported here. A reference
        // declaration is excluded: references never convert implicitly from an
        // owning value (LDP-0003 §3.1.4).
        true
      } else {
        // Any mismatch: reject (e.g., variable f64 to i32, string to int, etc.)
        false
      };

      if !types_ok {
        self.add_error(
          format!(
            "Type mismatch for '{}': declared type is '{}' but initializer has type '{}'. {}",
            def.name.node,
            declared_type_str,
            rhs_type,
            mismatch_conversion_hint(value_expr, &declared_type_str, &rhs_type)
          ),
          &def.location,
        );
      }

      // Validate that the literal value fits in the declared type's range
      self.validate_literal_range(&declared_type_str, value_expr, &def.location);

      // If the RHS is a `value at p unsafe bitcast` pattern, validate bit-width and unit compatibility
      if is_unsafe_bitcast_pattern {
        self.validate_unsafe_bitcast_compatibility(&declared_type_str, value_expr, &def.location);
      }

      // Validate array initialization
      self.validate_array_initialization(declared_type, value_expr, &def.location);
      // Check the literal's nesting, including the jagged element layers.
      self.validate_nested_array_literals(declared_type, value_expr, &def.location);
    } else {
      // No type annotation: check that the RHS is not a bare numeric literal.
      // Bare literals have no type to infer from — the programmer must provide
      // context via `as type` on either the LHS or RHS.
      if is_bare_numeric_literal(value_expr) {
        self.add_error(
          format!(
            "Cannot infer type for ‘{}’: literal has no type without context. Use ‘var {} as <type> = ...’ or ‘var {} = ... as <type>’",
            def.name.node, def.name.node, def.name.node
          ),
          &def.location,
        );
      }
    }

    let rhs_unit = self.expr_unit(value_expr);
    let declared_unit = ExprUnit::from_option(&def.unit);

    match (&declared_unit, &rhs_unit) {
      (ExprUnit::Unit(_), ExprUnit::Unitless) => {
        // LHS has unit, RHS is unitless → accepted, use declared unit
      }
      (ExprUnit::Unitless, ExprUnit::Unit(_)) => {
        // LHS has no unit, RHS has unit → infer unit from RHS
      }
      (ExprUnit::Unit(du), ExprUnit::Unit(ru)) if du != ru => {
        // Both have units but they don't match → error
        self.add_error(
          format!(
            "Unit mismatch for '{}': declared '{}' but initializer has '{}'",
            def.name.node, du, ru
          ),
          &def.location,
        );
      }
      _ => {}
    }

    // Determine the final unit for the symbol:
    // - If declared unit exists, use it
    // - Otherwise, infer from RHS if it has a unit
    let symbol_unit = match (&def.unit, &rhs_unit) {
      (Some(u), _) => Some(u.raw.clone()),
      (None, ExprUnit::Unit(u)) => Some(u.to_string()),
      _ => None,
    };

    // Compute the inferred type if no type annotation was provided
    let inferred_type_str = if def.type_annotation.is_none() {
      self.expr_type(value_expr)
    } else {
      String::new() // Empty - will use declared type below
    };

    // Track the source type if this pointer is created from a `pointer to` expression
    let pointer_source_type = if self.expr_type(value_expr) == "pointer" {
      Self::extract_pointer_source_type(value_expr)
    } else {
      None
    };

    // If no type annotation, use the inferred type by creating a synthetic TypeName
    // This ensures the symbol table has the correct type even for inferred declarations
    let final_type_annotation = if let Some(ta) = &def.type_annotation {
      Some(ta.clone())
    } else if !inferred_type_str.is_empty() {
      // Create a synthetic TypeName from the inferred type string
      Some(Self::type_string_to_type_name(&inferred_type_str))
    } else {
      None
    };

    // Record the definition into the current branch frame (if inside a branch)
    // for definite-assignment analysis.
    let branch_ty = match &final_type_annotation {
      Some(ta) => TypeInference::type_name_to_string(ta),
      None => inferred_type_str.clone(),
    };
    self.track_reference_origin_from_value(&def.name.node, value_expr, &branch_ty);
    self.record_branch_def(
      &def.name.node,
      &branch_ty,
      symbol_unit.clone(),
      &def.location,
    );

    // A same-named `var` in a sibling branch is a join, not a duplicate: the
    // first branch already registered it, so skip re-registration (the join in
    // `join_branch_defs` verifies type/unit consistency).
    if !self.is_sibling_join(&def.name.node) {
      self.register_variable_decl_with_pointer(
        &def.name.node,
        &def.name.span,
        final_type_annotation.as_ref(),
        symbol_unit,
        def.is_export,
        def.is_import,
        true,
        pointer_source_type,
      );
    }

    // Record the declared shape when it is statically evident, so the
    // element-wise array operators can reject a mismatch at compile time
    // (LDP-0003 §3.7). A reference and an optional array have no operand shape
    // of their own; anything not recorded is checked at run time instead.
    if let Some(annotation) = &final_type_annotation
      && annotation.array_element.is_some()
      && !annotation.is_reference()
      && !annotation.is_optional()
    {
      let shape = if annotation.array_dimensions.is_empty() {
        match value_expr {
          Expr::ArrayLiteral(literal) => self.literal_array_shape(literal),
          _ => None,
        }
      } else {
        self.try_constant_array_extents(annotation)
      };
      self.record_array_shape(&def.name.node, shape);
    }

    // Record count-never-changes stack-lowering eligibility (LDP-0003 §6.1.3):
    // a function-local dynamic array with a provably constant positive count.
    // Escaping or mutating uses revoke the flag later in the function walk.
    let stack_lowerable = matches!(self.symbols.current_scope(), VarScope::Function { .. })
      && !self.in_test_case
      && !def.is_export
      && !def.is_import
      && self.loop_depth == 0
      && !self.is_sibling_join(&def.name.node)
      && !TypeInference::type_string_contains_reference(&branch_ty)
      && !is_optional_owning_type(&branch_ty)
      && TypeInference::dynamic_array_rank(&branch_ty)
        .and_then(|rank| self.static_stack_lowerable_count(value_expr, rank))
        .is_some();
    self
      .symbols
      .set_stack_lowerable(&def.name.node, stack_lowerable);
    if stack_lowerable {
      self.stack_lowerable_names.insert(def.name.node.clone());
    } else {
      self.stack_lowerable_names.remove(&def.name.node);
    }

    // Track pointer provenance for escape checking: a local pointer variable
    // initialized from `pointer to <local>`.
    if let Some(source) = self.pointer_to_local_source(value_expr) {
      self
        .local_pointer_vars
        .insert(def.name.node.clone(), source);
    }

    // Track the initializer's compile-time constant value (if any) for div-zero
    // analysis and future constant propagation.
    //
    // The "constant" designation must be sound: an `export`ed or `import`ed
    // variable is shared with another module (or with C/FFI), so it can be
    // mutated out of our sight and must never be treated as a compile-time
    // constant. Such variables are marked shared rather than given a value.
    //
    // A same-named definition in a later sibling branch is a join: the value may
    // differ across branches, so it is conservatively not a constant (until a
    // later straight-line write re-establishes one).
    if def.is_export || def.is_import {
      self.symbols.mark_variable_shared(&def.name.node);
    } else if def.is_loop_var || self.loop_depth > 0 {
      // A loop variable takes a new value on every iteration, and a declaration
      // inside a loop body is re-executed on every pass, so neither initial
      // value is the variable's value at a use site inside the body.
      self
        .symbols
        .update_variable_const_value(&def.name.node, None);
    } else if self.is_sibling_join(&def.name.node) {
      self
        .symbols
        .update_variable_const_value(&def.name.node, None);
    } else {
      // Fold with the declared type so a shift, bitwise operation, power, or text
      // concatenation is tracked exactly like the runtime would compute it. The
      // fold traps on overflow and division by zero, which clears the constant
      // rather than recording a value the program would never reach.
      let declared = final_type_annotation
        .as_ref()
        .map(TypeInference::type_name_to_string);
      let const_value = match self.expr_const_value_typed(value_expr, declared.as_deref()) {
        EvalResult::Value(value) => Some(value),
        EvalResult::Unknown | EvalResult::Trap => None,
      };
      self
        .symbols
        .update_variable_const_value(&def.name.node, const_value);
    }

    // Track allocate() assignments for missing-release detection.
    // If the initializer is allocate(...), record it as an unreleased allocation
    // on the current path; otherwise the binding no longer holds a released value.
    if matches!(value_expr, Expr::Allocate(_)) {
      self
        .flow
        .pending_allocations
        .insert(def.name.node.clone(), def.location.clone());
    }
    self.flow.released.remove(&def.name.node);
    self.flow.explicitly_released.remove(&def.name.node);

    // Track T? variables for unchecked-optional warnings.
    if let Some(ta) = &final_type_annotation
      && is_optional_owning_type(&TypeInference::type_name_to_string(ta))
    {
      self
        .optional_vars_in_scope
        .insert(def.name.node.clone(), def.name.span.clone());
    }

    // A local whose value owns heap buffers is a move source for `return`
    // (LDP-0003 §3.1.2). A definition also reinitialises the variable, so a
    // previous move no longer applies.
    if self.symbols.current_scope() != &VarScope::Global && self.type_owns_heap_data(&branch_ty) {
      self
        .local_owned_vars
        .insert(def.name.node.clone(), def.location.clone());
    }
    self.flow.moved.remove(&def.name.node);
  }

  /// Register unsafe variable declaration.
  fn visit_unsafe_decl(&mut self, decl: &UnsafeDeclStmt) {
    // Check type for backend restrictions
    if let Some(declared_type) = &decl.type_annotation {
      self.visit_type_name(declared_type);
      // A dynamic array has no value to derive its count from, so the extent
      // clause supplies the shape (LDP-0003 §2.1.11). `unsafe decl` is the form
      // for storage whose elements are written before they are read.
      let declared_str = TypeInference::type_name_to_string(declared_type);
      if is_lexicon_type_str(&declared_str) {
        self.add_error(
          "`unsafe decl` is not permitted for a lexicon: an uninitialised lexicon would be \
           an owning container with uninitialised internals — declare an empty one with `{}` \
           (LDP-0005 §2)",
          &decl.location,
        );
      }
      if let Some(rank) = TypeInference::dynamic_array_rank(&declared_str) {
        for extent in &declared_type.array_dimensions {
          self.visit_expr(extent);
        }
        self.validate_stated_array_shape(
          declared_type,
          &declared_str,
          rank,
          &decl.location,
          "an `unsafe decl` of a dynamic array",
          false,
        );
        // `unsafe decl` requests uninitialised storage, so an element type whose
        // destructor would follow garbage bytes is rejected (LDP-0003 §2.1.2).
        if let Some(element) = TypeInference::dynamic_array_element_type(&declared_str)
          && self.type_owns_heap_data(element)
        {
          self.add_error(
            format!(
              "`unsafe decl` of a dynamic array requires a cleanup-free element type; \
               '{element}' owns a buffer and would be destroyed from uninitialised bytes \
               (LDP-0003 §2.1.2)"
            ),
            &decl.location,
          );
        }
      }
      if let Some(storage) = self.declaration_storage() {
        let storage_desc = storage.description();
        if matches!(declared_type.ownership, TypeOwnership::Ref { .. }) {
          self.add_error(
            format!(
              "a reference cannot be stored in {storage_desc}; references never escape \
               their function (LDP-0003 §3.1.4)"
            ),
            &decl.location,
          );
        } else if let Some(path) = self.reference_path_in_type(&declared_str) {
          self.add_error(
            format!(
              "{} cannot be stored in {storage_desc}; references never escape their function \
               (LDP-0003 §3.1.4)",
              Self::reference_escape_subject(&declared_str, &path)
            ),
            &decl.location,
          );
        }
      }
    }

    self.register_variable_decl(
      &decl.name.node,
      &decl.name.span,
      decl.type_annotation.as_ref(),
      decl.unit.as_ref().map(|u| u.raw.clone()),
      decl.is_export,
      decl.is_import,
      false,
    );
  }

  /// Analyze assignment statement.
  fn visit_assign(&mut self, assign: &AssignStmt) {
    // The target supplies the declaration or assignment context for an empty
    // lexicon literal `{}` (LDP-0005 §2, criterion 11) and for literal-entry
    // checks. Only a lexicon target sets the context, so other assignments keep
    // their existing rules.
    let target_context = {
      let target_name = assign.target.node.first().map_or("", |s| s.as_str());
      let base = if assign.target.node.len() >= 2 {
        self.field_path_type(&assign.target.node)
      } else {
        self.symbols.lookup_var_type(target_name)
      };
      match base {
        Some(base) if !assign.indices.is_empty() => Some(Self::element_type_after_indices(
          &base,
          assign.indices.len(),
        )),
        other => other,
      }
    };
    let lexicon_target = target_context.as_deref().is_some_and(is_lexicon_type_str);
    let old_context = self.current_assignment_type.take();
    let old_unit_context = self.current_assignment_unit.take();
    if lexicon_target {
      let target_name = assign.target.node.first().map_or("", |s| s.as_str());
      self.current_assignment_unit = Some(self.symbols.lookup_var_unit(target_name));
      self.current_assignment_type = target_context;
    } else if let Some(context) = target_context.clone()
      && is_function_type_str(&context)
    {
      self.current_assignment_type = Some(context);
    }
    self.visit_expr(&assign.value);
    self.current_assignment_type = old_context;
    self.current_assignment_unit = old_unit_context;

    for index in &assign.indices {
      self.visit_expr(index);
    }

    let target_name = assign.target.node.first().map_or("", |s| s.as_str());
    if assign.indices.is_empty() && assign.target.node.len() == 1 {
      // Whole-variable reassignment of the traversed lexicon is a structural
      // mutation of the active traversal (LDP-0005 §3.5, criterion 31c).
      self.check_active_traversal_root(target_name, &assign.location);
      let is_lexicon_target = self
        .symbols
        .lookup_var_type(target_name)
        .as_deref()
        .is_some_and(is_lexicon_type_str);
      if is_lexicon_target {
        if self.is_provably_nonempty_lexicon(&assign.value) {
          self.flow.nonempty_lexicons.insert(target_name.to_string());
        } else {
          self.flow.nonempty_lexicons.remove(target_name);
        }
      }
    }
    if !self.symbols.is_variable_defined(target_name) {
      // Module-qualified assignment: `math.e = value`.
      let is_module_assign = assign.target.node.len() == 2
        && assign.indices.is_empty()
        && self
          .module_export_type(&assign.target.node[0], &assign.target.node[1])
          .is_some();
      if !is_module_assign {
        self.add_error(
          format!("Assignment to undefined variable '{}'", target_name),
          &assign.location,
        );
        return;
      }
      self.mark_symbol_used(&assign.target.node[1]);
      return;
    }

    // Count-never-changes stack lowering (LDP-0003 §6.1.3): a whole-variable
    // write, or storing an array into a global/suite variable, a field, or an
    // element, makes the storage ineligible. Element writes to the variable
    // itself leave the count unchanged and stay eligible.
    if assign.indices.is_empty() && assign.target.node.len() == 1 {
      if self.symbols.shared_storage_of(target_name).is_some() {
        if let Some(root) = Self::bare_identifier_root(&assign.value) {
          self.block_stack_lowering(&root);
        }
      } else {
        self.block_stack_lowering(target_name);
      }
    } else if let Some(root) = Self::bare_identifier_root(&assign.value) {
      self.block_stack_lowering(&root);
    }

    // Writing through an index, a field, or a reference variable is a use of
    // the root binding: the reference or struct is the holder through which the
    // write happens. A plain whole-variable assignment (`x = …`) is not a read
    // and keeps the existing unused warning.
    if !assign.indices.is_empty()
      || assign.target.node.len() > 1
      || self.var_is_reference_typed(target_name)
    {
      self.mark_symbol_used(target_name);
      match self.symbols.lookup_var_symbol(target_name) {
        Ok(Some(symbol)) => self.mark_symbol_location_used(&symbol.source_location),
        Ok(None) => {}
        Err(e) => ice!(
          "visit_assign: lookup_var_symbol('{}') failed: {}",
          target_name,
          e
        ),
      }
    }

    // A moved-from variable owns nothing, so writing an element or a field of
    // it would touch freed storage. Assigning the whole variable reinitialises
    // it, which is the documented way to make it usable again (LDP-0003
    // §3.1.2).
    if self.flow.moved.contains(target_name) {
      if assign.indices.is_empty() && assign.target.node.len() == 1 {
        self.flow.moved.remove(target_name);
      } else {
        self.add_error(
          format!(
            "Variable '{target_name}' was moved by an earlier `return`, so writing through it \
             is a use-after-move. Assign it a new value first (design: LDP-0003 §3.1.2)"
          ),
          &assign.location,
        );
      }
    }

    // A whole-variable assignment replaces the descriptor, and the extents are
    // runtime values, so the declared shape is no longer a fact about the value
    // the later operators see (LDP-0003 §3.7).
    if assign.indices.is_empty() && assign.target.node.len() == 1 {
      self.invalidate_array_shape(target_name);
    }

    // Reference rules (LDP-0013 §3.1.4). A `readonly` reference denies writes
    // *through* it, including projecting fields/elements and nested reference
    // fields; rebinding the reference variable itself is still allowed. An
    // optional reference target is not projected through — read/write it with
    // `value at r` so the optional wrap/unwrap is explicit.
    let target_declared_type = self.symbols.lookup_var_type(target_name);
    let path_walk = self.walk_target_path(&assign.target.node, &assign.indices);
    if path_walk.readonly_deref {
      self.add_error(
        "cannot write through a `readonly` reference (LDP-0013 §3.1.4)",
        &assign.location,
      );
    }
    if path_walk.optional_ref_deref {
      self.add_error(
        "cannot project a write through an optional reference target; write the optional \
         slot with `value at r = v` (LDP-0013 §3.1.4)",
        &assign.location,
      );
    }

    // A count-carrying reference grants element **mutation** only. Replacing
    // an element that owns its own buffer would release a buffer the copied
    // descriptor still names (element-level freeze, LDP-0013 §3.1.1/§8.1.2).
    if path_walk.count_carrying_ref_deref
      && !assign.indices.is_empty()
      && path_walk
        .final_type
        .as_deref()
        .is_some_and(|ty| self.type_owns_heap_data(ty))
    {
      self.add_error(
        "cannot replace an owned-buffer element through a reference; a reference grants \
         element mutation only (LDP-0013 §3.1.1, §3.1.5)",
        &assign.location,
      );
    }

    // A whole `inline` array field assignment (`s.values = other`) copies the
    // value's elements into the field's own bytes, shape-checked against the
    // declared extents; a statically known mismatch is rejected here and a
    // runtime extent mismatch is checked in code generation before the field is
    // touched (LDP-0003 §3.2.1, §3.2.3).
    if assign.indices.is_empty()
      && let Some(extents) = self.inline_field_path_extents(&assign.target.node)
      && let Some(field_name) = assign.target.node.last()
      && let Expr::ArrayLiteral(literal) = &assign.value
      && literal.fill.is_none()
    {
      let rendered = Self::render_extents(&extents);
      match Self::array_literal_shape(literal) {
        Some(shape) if shape == extents => {}
        Some(shape) => {
          let actual = Self::render_extents(&shape);
          self.add_error(
            format!(
              "inline field '{field_name}' declares {rendered} elements, but the initialiser \
               has shape {actual}"
            ),
            &assign.location,
          );
        }
        None => {
          self.add_error(
            format!(
              "inline field '{field_name}' declares {rendered} elements, but the initialiser \
               is not a rectangular literal of that shape"
            ),
            &assign.location,
          );
        }
      }
    }

    // Root freeze: while a count-carrying reference to a root is live,
    // reassigning the root as a whole would leave its descriptor copy stale
    // (LDP-0013 §3.1.4, §8.1.2). Element writes stay allowed.
    if assign.indices.is_empty()
      && assign.target.node.len() == 1
      && self.frozen_roots.contains_key(target_name)
    {
      self.add_error(
        format!(
          "cannot reassign '{target_name}' while a reference to it is live; the reference \
           would dangle (LDP-0013 §3.1.4)"
        ),
        &assign.location,
      );
    }

    // Record the write for the whole-module borrow check. A write into
    // long-lived storage can invalidate a reference taken elsewhere in the
    // module, which the per-function freeze below cannot see.
    self.record_shared_mutation(&assign.target.node, &assign.indices, &assign.location);

    // Replacing an element, field, or nested slot that identifies an active
    // traversal (or its containing storage) is a traversal violation
    // (LDP-0005 criteria 31c and 52).
    if !(assign.indices.is_empty() && assign.target.node.len() == 1)
      && let Some(path) = StoragePath::of_target(&assign.target.node, &assign.indices)
    {
      self.check_active_traversal_path_write(&path, &assign.location);
    }

    // Element-level freeze: a live reference into a sub-object forbids
    // overwriting that sub-object, while writes *through* the reference (a
    // longer target path) stay allowed (LDP-0003 §3.1.4, §8.1.2).
    self.check_frozen_path_write(&assign.target.node, &assign.indices, &assign.location);

    // Binding a reference to an origin freezes that origin's root and, for a
    // sub-object, the referenced path (count-carrying targets only). A
    // transient `ref to` (an argument or a `copy of` operand) is not a binding
    // and does not freeze.
    self.freeze_reference_binding(&assign.value, &assign.location);

    // Track reference-variable origins: rebinding a reference variable points
    // it at the new origin; a whole assignment to a non-reference variable
    // clears any stale entry (shadowing).
    // If the target's declared type is unresolved (a prior user error), skip
    // tracking rather than clearing a stale origin with an empty type string.
    if assign.indices.is_empty()
      && assign.target.node.len() == 1
      && let Some(declared) = target_declared_type.as_deref()
    {
      self.track_reference_origin_from_value(target_name, &assign.value, declared);
    }

    // Update constant tracking: reassignment sets the variable's constant value
    // to the new RHS (if that is a constant expression), or clears it otherwise.
    // A write inside a branch/loop body leaves the value unknown at the join, so
    // it conservatively clears the constant rather than re-establishing it.
    self.symbols.mark_variable_reassigned(target_name);
    if let Some(root) = assign.target.node.first() {
      self.mutated_array_globals.insert(root.clone());
    }
    // Only a whole-variable assignment replaces the variable's value. An
    // element or field write changes one part, so the whole value is no longer
    // known (storing the field's value as the root's constant made an array look
    // like a scalar constant).
    let const_value = if assign.indices.is_empty()
      && assign.target.node.len() == 1
      && self.sibling_defined_stack.is_empty()
    {
      let declared = self.symbols.lookup_var_type(target_name);
      match self.expr_const_value_typed(&assign.value, declared.as_deref()) {
        EvalResult::Value(value) => Some(value),
        EvalResult::Unknown | EvalResult::Trap => None,
      }
    } else {
      None
    };
    self
      .symbols
      .update_variable_const_value(target_name, const_value);

    // Track allocate() reassignment: if a pointer variable is being
    // reassigned to allocate(...), the previous allocation is lost.
    if matches!(&assign.value, Expr::Allocate(_)) {
      if self.flow.pending_allocations.contains_key(target_name) {
        self.add_warning(
          format!(
            "reassignment to '{}' overwrites a previous allocate() without releasing it first",
            target_name
          ),
          &assign.location,
        );
      }
      self
        .flow
        .pending_allocations
        .insert(target_name.to_string(), assign.location.clone());
      // A new allocate() resets the released status
      self.flow.released.remove(target_name);
      self.flow.explicitly_released.remove(target_name);
    } else if assign.indices.is_empty() && assign.target.node.len() == 1 {
      // Replacing the pointer value drops the released state of the old value.
      self.flow.released.remove(target_name);
      self.flow.explicitly_released.remove(target_name);
    }

    // Descriptor fields describe the buffer the value owns. Lale code may read
    // them (FFI needs the address) but must not fabricate them by assignment
    // (LDP-0013 §3.1.4, §4.2.16). The owner type is resolved through any
    // reference wrapper, so `r.ptr` on a `ref of text` is caught too.
    if assign.target.node.len() >= 2
      && let Some(field_name) = assign.target.node.last()
      && let Some(owner_type) = path_walk.owner_type_before_last_field.as_deref()
      && is_readonly_descriptor_field(owner_type, field_name.as_str())
    {
      self.add_error(
        format!(
          "Cannot assign to read-only field '{}' of type '{}'",
          field_name, owner_type
        ),
        &assign.location,
      );
      // The field is a fact about the buffer, not a slot; a type check against
      // it would only add a confusing second diagnostic.
      return;
    }

    // Check private field access: obj.private_field = value from outside the defining module.
    // An unresolved variable type (a prior user error) skips the check rather than
    // looking up the empty type name.
    if assign.target.node.len() >= 2
      && let Some(var_type) = self.symbols.lookup_var_type(target_name)
      && let Some(type_info) = self.symbols.lookup_type(&var_type)
    {
      let field_name = assign.target.node.last().map_or("", |s| s.as_str());
      for (tf_name, _tf_type, _tf_unit, is_private, _is_inline) in &type_info.fields {
        if tf_name == field_name && *is_private {
          // With no module file stem, only the anonymous default module ("")
          // matches; a named module counts as outside.
          let same_module = match self
            .current_module_path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|f| f.to_string_lossy().to_string())
          {
            Some(module) => module == type_info.module_path,
            None => type_info.module_path.is_empty(),
          };
          if !same_module {
            self.add_error(
              format!(
                "Cannot assign to private field '{}' of type '{}' from outside its defining module '{}'",
                field_name, target_name, type_info.module_path
              ),
              &assign.location,
            );
          }
        }
      }
    }

    // Check memory safety: pointer-to-local must not escape to global variables
    self.check_escaping_pointer_to_global(&assign.value, target_name, &assign.location);

    // Track pointer provenance for escape checking on subsequent returns/assignments.
    // Only simple targets (`p = ...`) affect a pointer variable's provenance.
    if assign.target.node.len() == 1
      && assign.indices.is_empty()
      && self.symbols.is_local_variable(target_name)
    {
      if let Some(source) = self.pointer_to_local_source(&assign.value) {
        self
          .local_pointer_vars
          .insert(target_name.to_string(), source);
      } else {
        self.local_pointer_vars.remove(target_name);
      }
    }

    // Check type compatibility: assigned value must match target variable type
    // Exception: numeric literals can infer their type from the target variable type
    let var_type = self
      .symbols
      .lookup_var_type(target_name)
      .unwrap_or_else(|| "unknown".to_string());

    // A whole-array assignment from a literal follows the same shape rules as a
    // declaration (LDP-0003 §4.2.12): a rectangular type needs nested lists of
    // equal length, not a flat list or ragged rows. A jagged element type
    // accepts the nested form by design.
    let mut array_shape_invalid = false;
    if assign.indices.is_empty()
      && assign.target.node.len() == 1
      && let Some(rank) = TypeInference::dynamic_array_rank(&var_type)
      && let Some(element) = TypeInference::dynamic_array_element_type(&var_type)
      && TypeInference::dynamic_array_rank(element).is_none()
      && let Expr::ArrayLiteral(arr) = &assign.value
    {
      let mut jagged = element.to_string();
      for _ in 0..rank {
        jagged = format!("array of {jagged}");
      }
      array_shape_invalid =
        self.validate_rectangular_literal_shape(&var_type, rank, &jagged, arr, &assign.location);
    }

    // The indexed storage is the field for `obj.field[...]` (or a nested field
    // path such as `o.inner.items[...]`), and the variable itself otherwise. A
    // reference-typed field reads as its target array.
    let assignment_base_type = if assign.target.node.len() >= 2 {
      self
        .field_path_type(&assign.target.node)
        .unwrap_or_else(|| var_type.clone())
    } else {
      var_type.clone()
    };
    let target_type = if !assign.indices.is_empty() {
      // Array element assignment: extract the type reached by the indices.
      // e.g., the jagged `array of array of i32` reaches `i32` for two indices
      // (LDP-0003 §2.1.7).
      let reached = Self::element_type_after_indices(&assignment_base_type, assign.indices.len());
      // A partial index designates a stored value, not an element. Indexing a
      // rank-1 outer layer fully reaches a *stored* inner descriptor (the jagged
      // or nested form), so `rows[1] = row` is a whole-sub-array assignment
      // (LDP-0003 §2.1.8, §8.1.2). A partial index into a rectangular layer is
      // a borrowed row view, not stored descriptor storage, so it stays
      // rejected.
      if TypeInference::dynamic_array_rank(&reached).is_some()
        && let Some(outer_rank) = TypeInference::dynamic_array_rank(&assignment_base_type)
        && (assign.indices.len() as u64) < outer_rank
      {
        self.add_error(
          "assigning to a rectangular sub-array view is not supported; assign the whole array \
           or its elements (LDP-0003 §2.1.8)",
          &assign.location,
        );
      }
      reached
    } else {
      // Simple assignment (or a whole-field assignment): use the storage's type
      assignment_base_type.clone()
    };

    // A whole-sub-array literal follows the same shape rules as a declaration
    // (LDP-0003 §4.2.12): the stored inner array's type decides flat vs nested.
    if !assign.indices.is_empty()
      && let Expr::ArrayLiteral(_) = &assign.value
      && let Some(outer_rank) = TypeInference::dynamic_array_rank(&assignment_base_type)
      && (assign.indices.len() as u64) >= outer_rank
      && TypeInference::dynamic_array_rank(&target_type).is_some()
    {
      let declared = SqliteSymbolManager::reconstruct_type_name(&target_type);
      self.validate_nested_array_literals(&declared, &assign.value, &assign.location);
    }

    let value_type = if is_lexicon_type_str(&target_type) {
      // The target type supplies the context for an empty lexicon literal
      // (`t = {}`) and for contextual entry typing (LDP-0005 §2, criterion 11).
      self.expr_type_with_context(&assign.value, Some(&target_type))
    } else {
      self.expr_type(&assign.value)
    };

    // Writing into long-lived storage — a module global or a suite variable
    // shared by every case — must not introduce a reference: it outlives the
    // frame that produced the origin (LDP-0003 §3.1.4). The target type is
    // checked as well, because the storage decides what the next read would
    // interpret; a local of the same name shadows the storage and is not
    // affected.
    if let Some(storage) = self.symbols.shared_storage_of(target_name) {
      let storage_desc = storage.description();
      for candidate in [&value_type, &target_type] {
        if let Some(path) = self.reference_path_in_type(candidate) {
          self.add_error(
            format!(
              "{} cannot be stored in {storage_desc}; references never escape their function \
               (LDP-0003 §3.1.4)",
              Self::reference_escape_subject(candidate, &path)
            ),
            &assign.location,
          );
          break;
        }
      }
    }

    let is_numeric_literal = TypeChecker::is_numeric_literal_expr(&assign.value);
    let is_float_literal = TypeChecker::is_float_literal(&assign.value);
    let is_binary_arithmetic = TypeChecker::is_binary_arithmetic(&assign.value);
    let is_target_numeric = matches!(
      target_type.as_str(),
      "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f16" | "f32" | "f64"
    );
    let is_target_float = matches!(target_type.as_str(), "f16" | "f32" | "f64");
    // An array literal's inferred spelling differs from the declared one only
    // in shape notation, while the extents are values; its shape and element
    // types are validated separately (mirrors `visit_var_def`).
    let is_array_literal_into_array = matches!(&assign.value, Expr::ArrayLiteral(_))
      && TypeInference::dynamic_array_rank(&target_type).is_some()
      && !TypeInference::type_string_contains_reference(&target_type);
    // `nothing` is the absent value of every optional, so it is assignable to a
    // `T?` target even though its own type renders as `unknown`.
    let is_nothing_into_optional =
      matches!(&assign.value, Expr::NothingExpr) && is_optional_owning_type(&target_type);

    let types_ok = if is_nothing_into_optional {
      true
    } else if TypeInference::types_compatible(&target_type, &value_type) {
      // Exact match or allowed compatibility (arrays, etc.)
      true
    } else if is_target_numeric
      && ((is_numeric_literal && !is_float_literal)
        || (is_float_literal && is_target_float)
        || (is_binary_arithmetic && is_widening_numeric_conversion(&value_type, &target_type)))
    {
      // Integer literal/introspection (infers), float literal to a float target
      // (precision loss by design), or a widening arithmetic result (e.g.
      // i64 → f64): allow.
      true
    } else {
      // Any mismatch: reject (e.g., variable f64 to i32, string to int, etc.)
      false
    };

    if !types_ok && !array_shape_invalid && !is_array_literal_into_array {
      self.add_error(
        format!(
          "Type mismatch in assignment to '{}': variable has type '{}' but value has type '{}'. {}",
          target_name,
          target_type,
          value_type,
          mismatch_conversion_hint(&assign.value, &target_type, &value_type)
        ),
        &assign.location,
      );
    }

    let target_unit = self.symbols.lookup_var_unit(target_name);
    // A lexicon literal assigns the target's declared unit as a whole; its
    // entries were unit-checked against that context by `visit_lexicon_literal`.
    let value_unit =
      if is_lexicon_type_str(&target_type) && matches!(&assign.value, Expr::LexiconLiteral(_)) {
        target_unit.clone()
      } else {
        self.expr_unit(&assign.value)
      };

    // For assignment, allow inferring unit if target has Unknown unit
    if target_unit.is_unknown() && !value_unit.is_unknown() {
      // Update the symbol table with the inferred unit
      if value_unit.is_unitless() {
        self.symbols.update_symbol_unit(target_name, None);
      } else if let ExprUnit::Unit(u) = &value_unit {
        self
          .symbols
          .update_symbol_unit(target_name, Some(u.to_string()));
      }
    } else if !ExprUnit::same_unit(&target_unit, &value_unit) {
      self.add_error(
        format!(
          "Unit mismatch in assignment to '{}': variable has {} but value has {}",
          target_name,
          target_unit.display(),
          value_unit.display(),
        ),
        &assign.location,
      );
    }
  }

  /// Analyze a `grow` statement (LDP-0003 §2.1.8).
  ///
  /// The target must be an owning binding; the amount is `u64 in <elements>`;
  /// the initialiser supplies exactly the added elements (or `nothing`, which
  /// skips the grow). Static shape checks report the mismatches that need no
  /// runtime extent, and code generation checks the rest before committing.
  fn visit_grow(&mut self, grow: &GrowStmt) {
    self.visit_expr(&grow.value);
    // A resize makes the target a runtime value; a global seeded from it can no
    // longer be folded (LDP-0003 §2.1.6).
    if let Some(root) = grow.target.node.first() {
      self.check_active_traversal_root(root, &grow.location);
      self.block_stack_lowering(root);
      self.symbols.mark_variable_reassigned(root);
      self.mutated_array_globals.insert(root.clone());
    }
    // A `grow` initialiser consumes the optional: an absent value skips the grow
    // (LDP-0003 §2.1.8), so passing one here *is* handling the absent case and
    // must not be reported as an unchecked optional.
    self.record_optional_check(&grow.value);
    self.visit_expr(&grow.amount);
    for index in &grow.indices {
      self.visit_expr(index);
    }

    // Capture the target's statically known shape before the resize forgets it.
    // A module-level array is skipped: another function may have resized it, and
    // the per-function shape snapshot would then be stale, so those targets stay
    // on the runtime check (A-1).
    let target_shape = if grow.indices.is_empty()
      && grow.target.node.len() == 1
      && let Some(name) = grow.target.node.first()
    {
      let is_global = match self.symbols.get_all_symbol_tables() {
        Ok(tables) => tables
          .get(&VarScope::Global)
          .is_some_and(|table| table.contains_key(name)),
        Err(error) => {
          // The static shape check is an optimisation; the runtime check still
          // applies. An unreadable table skips it rather than guessing that
          // the target is local.
          self.add_error(
            format!("internal symbol-table failure while checking a literal `grow` value: {error}"),
            &grow.location,
          );
          true
        }
      };
      if is_global {
        None
      } else {
        self.array_var_extents.get(name).cloned().flatten()
      }
    } else {
      None
    };

    // A resize changes an extent, so a previously recorded static shape no
    // longer describes the value (LDP-0003 §3.7).
    if grow.indices.is_empty()
      && grow.target.node.len() == 1
      && let Some(name) = grow.target.node.first()
    {
      self.invalidate_array_shape(name);
    }

    let Some(target_type) = self.check_resize_target(&grow.target, &grow.indices, &grow.location)
    else {
      return;
    };
    let Some(rank) = TypeInference::dynamic_array_rank(&target_type) else {
      return;
    };

    if grow.amount_from_value {
      // Value form (`grow xs by <array>`): the value's own element count *is* the
      // amount, so there is no amount expression to check. For a rectangular target
      // the added extent comes from the value's shape along the grown dimension
      // (LDP-0003 §2.1.8). A literal is typed by the grow's own context and
      // `nothing` skips the grow, so neither needs a resolved type; any other
      // value must be an array, because a value that carries no count — a scalar
      // or a scalar literal — cannot supply the amount. Lale has no
      // amount-without-value form, so `grow xs by 3` is a static error rather than
      // an IR failure.
      let mut operand = &grow.value;
      while let Expr::Grouped(inner) = operand {
        operand = inner;
      }
      if !matches!(operand, Expr::ArrayLiteral(_) | Expr::NothingExpr) {
        let value_type = self.expr_type_with_context(&grow.value, Some(&target_type));
        let inner = TypeInference::optional_inner_type(&value_type);
        let is_array = TypeInference::dynamic_array_rank(inner).is_some();
        let is_scalar_literal = matches!(
          &grow.value,
          Expr::IntLiteral(_)
            | Expr::UintLiteral(_)
            | Expr::FloatLiteral(_)
            | Expr::HexLiteral(_)
            | Expr::BinaryLiteral(_)
            | Expr::BoolLiteral(_)
            | Expr::CharLiteral(_)
            | Expr::StringLiteral(_)
        );
        if !is_array && (is_scalar_literal || inner != "unknown") {
          let location = self.expr_location(&grow.value);
          let described = if is_scalar_literal {
            "a scalar literal".to_string()
          } else {
            format!("'{value_type}'")
          };
          self.add_error(
            format!(
              "`grow` takes the added elements as a value: expected an array, got {described}. \
               Lale has no amount-without-value form; write \
               `grow xs by k elements filled with v` (LDP-0003 §2.1.8)"
            ),
            &location,
          );
          return;
        }
      }
    } else {
      self.check_resize_amount(&grow.amount, &grow.location);
      // A statically zero fill has no element to fill, so `filled with` can
      // never run. A runtime zero stays a no-op and does not evaluate the fill
      // (LDP-0003 §2.1.8; §8.2.1 D3).
      if Self::literal_count(&grow.amount) == Some(0) {
        self.add_error(
          "nothing to fill: a statically zero `grow` adds no element, so `filled with` can \
           never run; remove the resize or supply a nonzero count (LDP-0003 §2.1.8)",
          &grow.location,
        );
      }
    }
    // A rectangular grow may supply a rank-(r-1) singleton slice when `k == 1`
    // (LDP-0003 §2.1.8). The runtime check enforces the value of `k`; the type
    // check accepts both spellings.
    let slice_type = if grow.dimension.is_some() && rank > 1 {
      TypeInference::dynamic_array_element_type(&target_type)
        .map(|element| TypeInference::render_array_type((rank - 1) as usize, element))
    } else {
      None
    };
    self.check_resize_init_type(
      &grow.value,
      &target_type,
      slice_type.as_deref(),
      &grow.location,
    );

    match grow.dimension {
      None => {
        if rank != 1 {
          self.add_error(
            format!(
              "a rank-{rank} array is resized with `grow dimension d of … by k`; \
               the plain form is for rank-1 arrays (LDP-0003 §2.1.8)"
            ),
            &grow.location,
          );
          return;
        }
        let target_type_name = SqliteSymbolManager::reconstruct_type_name(&target_type);
        self.validate_nested_array_literals(&target_type_name, &grow.value, &grow.location);
        self.check_rank_one_grow_shape(&grow.amount, &grow.value, &grow.location);
      }
      Some(dimension) => {
        if rank == 1 {
          self.add_error(
            "a rank-1 array keeps `grow xs by k`; `dimension` is for rectangular arrays \
             (LDP-0003 §2.1.8)"
              .to_string(),
            &grow.location,
          );
          return;
        }
        if dimension < 1 || dimension as u64 > rank {
          self.add_error(
            format!("dimension {dimension} is outside 1..{rank} for a rank-{rank} array"),
            &grow.location,
          );
          return;
        }
        self.check_rectangular_grow_shape(
          dimension as u64,
          rank,
          &grow.amount,
          &grow.value,
          &grow.location,
        );
        if grow.amount_from_value {
          self.check_rectangular_grow_value_shape(
            dimension as u64,
            rank,
            &grow.value,
            target_shape.as_deref(),
            &grow.location,
          );
        }
      }
    }
  }

  /// Analyze a `shrink` statement (LDP-0003 §2.1.8).
  fn visit_shrink(&mut self, shrink: &ShrinkStmt) {
    self.visit_expr(&shrink.amount);
    // A resize makes the target a runtime value; a global seeded from it can no
    // longer be folded (LDP-0003 §2.1.6).
    if let Some(root) = shrink.target.node.first() {
      self.check_active_traversal_root(root, &shrink.location);
      self.block_stack_lowering(root);
      self.symbols.mark_variable_reassigned(root);
      self.mutated_array_globals.insert(root.clone());
    }
    for index in &shrink.indices {
      self.visit_expr(index);
    }

    // A resize changes an extent, so a previously recorded static shape no
    // longer describes the value (LDP-0003 §3.7).
    if shrink.indices.is_empty()
      && shrink.target.node.len() == 1
      && let Some(name) = shrink.target.node.first()
    {
      self.invalidate_array_shape(name);
    }

    let Some(target_type) =
      self.check_resize_target(&shrink.target, &shrink.indices, &shrink.location)
    else {
      return;
    };
    let Some(rank) = TypeInference::dynamic_array_rank(&target_type) else {
      return;
    };

    self.check_resize_amount(&shrink.amount, &shrink.location);

    match shrink.dimension {
      None if rank != 1 => self.add_error(
        format!(
          "a rank-{rank} array is shrunk with `shrink dimension d of … by k`; \
           the plain form is for rank-1 arrays (LDP-0003 §2.1.8)"
        ),
        &shrink.location,
      ),
      None => {}
      Some(_) if rank == 1 => self.add_error(
        "a rank-1 array keeps `shrink xs by k`; `dimension` is for rectangular arrays \
         (LDP-0003 §2.1.8)"
          .to_string(),
        &shrink.location,
      ),
      Some(dimension) if dimension < 1 || dimension as u64 > rank => self.add_error(
        format!("dimension {dimension} is outside 1..{rank} for a rank-{rank} array"),
        &shrink.location,
      ),
      Some(_) => {}
    }
  }

  /// Analyze compound assignment statement.
  fn visit_compound_assign(&mut self, compound: &CompoundAssignStmt) {
    self.visit_expr(&compound.value);
    // Stack lowering (LDP-0003 §6.1.3): a whole-variable compound write or a
    // store into long-lived storage disqualifies the source variable.
    if compound.indices.is_empty() && compound.target.node.len() == 1 {
      if let Some(root) = compound.target.node.first() {
        if self.symbols.shared_storage_of(root).is_some() {
          if let Some(value_root) = Self::bare_identifier_root(&compound.value) {
            self.block_stack_lowering(&value_root);
          }
        } else {
          self.block_stack_lowering(root);
        }
      }
    } else if let Some(root) = Self::bare_identifier_root(&compound.value) {
      self.block_stack_lowering(&root);
    }
    if let Some(root) = compound.target.node.first() {
      self.symbols.mark_variable_reassigned(root);
      self.mutated_array_globals.insert(root.clone());
    }

    // Element-level freeze: a compound write that overwrites a sub-object a live
    // reference points at would dangle it (LDP-0013 §3.1.4, §8.1.2). Writes
    // *inside* the referenced object (a longer target path) stay allowed.
    self.record_shared_mutation(&compound.target.node, &compound.indices, &compound.location);
    self.check_frozen_path_write(&compound.target.node, &compound.indices, &compound.location);

    // Division-by-zero guard check for /= and %=
    if matches!(
      compound.operator.node,
      CompoundOp::DivAssign | CompoundOp::ModAssign
    ) && !self.is_guarded_nonzero(&compound.value)
    {
      let op_name = if matches!(compound.operator.node, CompoundOp::DivAssign) {
        "division"
      } else {
        "modulo"
      };
      self.add_warning(
        format!(
          "potential {} by zero in compound assignment: divisor '{}' is not provably non-zero. \
           Consider adding a guard such as `when {} != 0` (or a `match` arm guard).\n           note: only structurally identical expressions in surrounding guard conditions are checked.",
          op_name,
          ExpressionAnalyzer::expr_to_string(&compound.value),
          ExpressionAnalyzer::expr_to_string(&compound.value)
        ),
        &compound.location,
      );
    }

    for index in &compound.indices {
      self.visit_expr(index);
    }

    let target_name = compound
      .target
      .node
      .first()
      .map(|s| s.as_str())
      .unwrap_or("");
    if !self.symbols.is_variable_defined(target_name) {
      self.add_error(
        format!(
          "Compound assignment to undefined variable '{}'",
          target_name
        ),
        &compound.location,
      );
      return;
    }

    if let Some(path) = StoragePath::of_target(&compound.target.node, &compound.indices) {
      self.check_active_traversal_path_write(&path, &compound.location);
    }

    // A `readonly` reference denies writes through it, including compound
    // updates and projections (LDP-0013 §3.1.4).
    let path_walk = self.walk_target_path(&compound.target.node, &compound.indices);
    if path_walk
      .final_type
      .as_deref()
      .is_some_and(Self::is_reference_typed_str)
    {
      self.add_error(
        "compound assignment cannot target a reference value; write through it with \
         `value at r = ...` or update a projected field (LDP-0013 §3.1.4)"
          .to_string(),
        &compound.location,
      );
    }
    if path_walk.readonly_deref {
      self.add_error(
        "cannot write through a `readonly` reference (LDP-0013 §3.1.4)",
        &compound.location,
      );
    }
    if path_walk.optional_ref_deref {
      self.add_error(
        "cannot project a write through an optional reference target; write the optional \
         slot with `value at r = v` (LDP-0013 §3.1.4)",
        &compound.location,
      );
    }

    // Descriptor fields are read-only; compound assignment writes them too.
    if compound.target.node.len() >= 2
      && let Some(field_name) = compound.target.node.last()
      && let Some(owner_type) = path_walk.owner_type_before_last_field.as_deref()
      && is_readonly_descriptor_field(owner_type, field_name.as_str())
    {
      self.add_error(
        format!(
          "Cannot assign to read-only field '{}' of type '{}'",
          field_name, owner_type
        ),
        &compound.location,
      );
    }

    // Compound assignment changes the variable's value. `is_reassigned` is
    // sticky; the flow-sensitive `const_value` is updated to the folded result
    // when both the current value and the RHS are known constants (feeding the
    // division-by-zero and unsigned-underflow checks).
    self.symbols.mark_variable_reassigned(target_name);
    let new_const = self.fold_compound_assign_const(target_name, compound);
    self
      .symbols
      .update_variable_const_value(target_name, new_const);

    // Compound assignment needs a scalar target. No compound operator is
    // defined on a dynamic array (LDP-0003 §3.7 defers component-wise
    // operations to the vector/matrix migration), and `xs += [...]` used to
    // reach the runtime with a descriptor operand. Reject both a whole-array
    // target and a partial index that stops on a stored inner array.
    if let Some(declared_type) = self.symbols.lookup_var_type(target_name)
      && TypeInference::dynamic_array_rank(&declared_type).is_some()
    {
      let reached = if compound.indices.is_empty() {
        declared_type
      } else {
        Self::element_type_after_indices(&declared_type, compound.indices.len())
      };
      if TypeInference::dynamic_array_rank(&reached).is_some() {
        self.add_error(
          format!(
            "no compound operator is defined on a dynamic array ('{reached}'); \
             assign the whole value (for example `xs = xs + ys`) or update the elements \
             individually (LDP-0003 §3.7)"
          ),
          &compound.location,
        );
      }
    }

    let target_unit = self.symbols.lookup_var_unit(target_name);
    let value_unit = self.expr_unit(&compound.value);

    match compound.operator.node {
      CompoundOp::AddAssign | CompoundOp::SubAssign => {
        if !ExprUnit::same_unit(&target_unit, &value_unit) {
          self.add_error(
            format!(
              "Unit mismatch in compound assignment to '{}': variable has {} but value has {}",
              target_name,
              target_unit.display(),
              value_unit.display(),
            ),
            &compound.location,
          );
        }
      }
      CompoundOp::MulAssign | CompoundOp::DivAssign => {
        if !value_unit.is_unitless() && !value_unit.is_unknown() {
          self.add_error(
            format!(
              "Compound *= or /= requires unitless operand, got {}",
              value_unit.display(),
            ),
            &compound.location,
          );
        }
      }
      CompoundOp::ModAssign => {
        if !target_unit.is_unitless() && !target_unit.is_unknown() {
          self.add_error(
            format!(
              "Modulo assignment requires unitless variable, got {}",
              target_unit.display(),
            ),
            &compound.location,
          );
        }
      }
    }
  }

  fn visit_value_at_assign(&mut self, value_at: &ValueAtAssignStmt) {
    self.visit_expr(&value_at.pointer);
    self.visit_expr(&value_at.value);

    if !value_at.is_unsafe {
      let pointer_type = self.expr_type(&value_at.pointer);
      let Some((readonly, target)) = Self::ref_wrapper(&pointer_type) else {
        if pointer_type != "unknown" {
          self.add_error(
            format!(
              "safe `value at … = …` requires a reference, got '{pointer_type}'; use `unsafe \
               value at` for a raw pointer (LDP-0012 §3.3.5)"
            ),
            &value_at.location,
          );
        }
        return;
      };
      let target_type = target.to_string();
      if readonly {
        self.add_error(
          "cannot write through a `readonly` reference (LDP-0013 §3.1.4)",
          &value_at.location,
        );
        return;
      }
      if reference_target_kind(&pointer_type) == Some(ReferenceTargetKind::CountCarrying) {
        self.add_error(
          format!(
            "cannot replace the whole origin '{target_type}' through a count-carrying reference; \
             `value at r = v` would replace the whole origin, write its elements or use the \
             owning binding (LDP-0013 §3.1.4)"
          ),
          &value_at.location,
        );
        return;
      }
      if is_lexicon_type_str(&target_type) {
        self.add_error(
          "whole-lexicon replacement through a reference (`value at r = other`) is rejected; \
           mutate the origin's entries instead (LDP-0013 §3.1.4, LDP-0005 §2)"
            .to_string(),
          &value_at.location,
        );
        return;
      }

      // Ordinary assignment typing: an optional target uses the optional wrap
      // rule (a concrete T or `nothing`); literals infer from the target type.
      let literal_context = if is_optional_owning_type(&target_type) {
        TypeInference::optional_inner_type(&target_type).to_string()
      } else {
        target_type.clone()
      };
      let value_type = self.expr_type_with_context(&value_at.value, Some(&literal_context));
      let is_nothing = matches!(&value_at.value, Expr::NothingExpr);
      let types_ok = if is_nothing {
        is_optional_owning_type(&target_type)
      } else if value_type == "unknown" {
        // A bare literal that could not infer from the target has no type.
        false
      } else {
        TypeInference::types_compatible(&target_type, &value_type)
      };
      if !types_ok {
        self.add_error(
          format!(
            "Type mismatch in `value at r = v`: reference target has type '{target_type}' but \
             value has type '{value_type}' (LDP-0013 §3.1.4)"
          ),
          &value_at.location,
        );
      }

      let target_unit = self.expr_unit(&value_at.pointer);
      let value_unit = self.expr_unit(&value_at.value);
      if !target_unit.is_unknown()
        && !value_unit.is_unknown()
        && !ExprUnit::same_unit(&target_unit, &value_unit)
      {
        self.add_error(
          format!(
            "Unit mismatch in `value at r = v`: reference target has {} but value has {}",
            target_unit.display(),
            value_unit.display()
          ),
          &value_at.location,
        );
      }

      // A whole-origin write through a storage reference also overwrites any
      // frozen sub-object of the origin, is a module-wide shared mutation when
      // the origin is long-lived storage, and may replace an active traversal's
      // containing storage. Resolve the reference origin first; an untracked
      // origin falls back to its written path for conservative traversal checks.
      let mut origin_paths: Vec<StoragePath> = Vec::new();
      for origin in self.reference_argument_origins(&value_at.pointer) {
        if let ReferenceOrigin::Path(path) = origin {
          let canonical = self.canonicalize_storage_path(&path);
          if !origin_paths.contains(&canonical) {
            origin_paths.push(canonical);
          }
        }
      }
      if origin_paths.is_empty()
        && let Some(path) = StoragePath::of_expr(&value_at.pointer)
      {
        let canonical = self.canonicalize_storage_path(&path);
        origin_paths.push(canonical);
      }
      for candidate in &origin_paths {
        self.check_frozen_storage_path(candidate, &value_at.location);
        self.record_shared_mutation_path(candidate, &value_at.location);
        self.check_active_traversal_path_write(candidate, &value_at.location);
      }
      return;
    }

    let pointer_type = self.expr_type(&value_at.pointer);
    if pointer_type != "pointer" && pointer_type != "unknown" {
      self.add_error(
        format!(
          "`unsafe value at … = …` requires a raw `pointer`, got '{pointer_type}'; use safe \
           `value at` for a reference (LDP-0013 §3.1.4)"
        ),
        &value_at.location,
      );
    }

    // Use-after-free: writing through a pointer that was already released.
    if let Some(name) = Self::pointer_identifier_name(&value_at.pointer)
      && self.flow.explicitly_released.contains(name)
    {
      self.add_warning(
        format!(
          "`unsafe value at {}` used after `release {}` (use-after-free)",
          name, name
        ),
        &value_at.location,
      );
    }
  }

  /// Enter function scope and analyze body.
  ///
  /// Function definitions must be at global scope. Nested function definitions
  /// are not allowed. Attempting to define a function inside another function
  /// will result in a scope error.
  ///
  /// # Errors
  ///
  /// - `"Function definitions are only allowed at global scope"` if the function
  ///   is defined inside another function body.
  fn visit_fn_def(&mut self, fn_def: &FnDefStmt) {
    // Function definitions must be at global scope or test-suite scope.
    if !matches!(
      self.symbols.current_scope(),
      VarScope::Global | VarScope::Suite { .. }
    ) {
      self.add_error(
        "Function definitions are only allowed at module or test-suite scope",
        &fn_def.location,
      );
      return;
    }

    if self.reject_reserved_pi(&fn_def.name.node, &fn_def.name.span) {
      return;
    }

    // 'main' and '_start' are reserved function names (entry points)
    // unless stdlib is disabled
    if self.options.stdlib.is_enabled() {
      match fn_def.name.node.as_str() {
        "main" => {
          self.add_error(
            "'main' is a reserved function name. It is automatically generated as the entry point when using the standard C runtime. \
             If you need a custom entry point, use the `--no-std-lib` CLI option to exclude the standard library.",
            &fn_def.name.span,
          );
          return;
        }
        "_start" => {
          self.add_error(
            "'_start' is a reserved function name. It is automatically generated as the OS entry point when using the standard C runtime. \
             If you need a custom entry point, use the `--no-std-lib` CLI option to exclude the standard library.",
            &fn_def.name.span,
          );
          return;
        }
        _ => {}
      }
    }

    // Check return type for backend restrictions
    if let ReturnTypeKind::Type(return_type_name) = &fn_def.return_type.kind {
      // A reference never escapes the function that creates or receives it
      // (LDP-0003 §3.1.4, §8.1.2). A `type` or enum value can carry the
      // reference in a field, so the rule is transitive.
      let return_type_str = TypeInference::type_name_to_string(return_type_name);
      if matches!(return_type_name.ownership, TypeOwnership::Ref { .. }) {
        self.add_error(
          "a reference cannot be returned; references never escape their function \
           (LDP-0003 §3.1.4)",
          &return_type_name.location,
        );
      } else if let Some(path) = self.reference_path_in_type(&return_type_str) {
        self.add_error(
          format!(
            "{} cannot be returned; references never escape their function \
             (LDP-0003 §3.1.4)",
            Self::reference_escape_subject(&return_type_str, &path)
          ),
          &return_type_name.location,
        );
      }
      self.visit_type_name(return_type_name);
    }

    // Check parameter types for backend restrictions
    for param in &fn_def.parameters {
      self.reject_reserved_pi(&param.name.node, &param.name.span);
      self.visit_type_name(&param.type_annotation);
    }

    // A C-ABI export (`export C fn`) is a declaration to C: only types with a C
    // layout may cross, and the symbol keeps its plain name (LDP-0003 §3.3,
    // §4.2.5). Every form the proposal does not spell out is rejected rather
    // than guessed. All parameters and the return are checked; one problem must
    // not hide another.
    if fn_def.is_c_abi {
      for param in &fn_def.parameters {
        let type_str = TypeInference::type_name_to_string(&param.type_annotation);
        if let Some(problem) = self.c_abi_type_problem(&type_str) {
          self.add_error(
            format!(
              "parameter '{}' of a C-ABI export is not C-compatible: {problem}",
              param.name.node
            ),
            &param.location,
          );
        }
      }
      if let ReturnTypeKind::Type(return_type_name) = &fn_def.return_type.kind {
        let type_str = TypeInference::type_name_to_string(return_type_name);
        if let Some(problem) = self.c_abi_type_problem(&type_str) {
          self.add_error(
            format!("the return type of a C-ABI export is not C-compatible: {problem}"),
            &return_type_name.location,
          );
        }
      }
    }

    // Warn (once, at the definition site) about aggregate parameters that are
    // copied by value without an explicit modifier. The default is by-value, so
    // a struct/array/str/enum parameter does an O(n) deep copy at every call.
    for param in &fn_def.parameters {
      if param.pass_mode.is_explicit_copy() {
        continue;
      }
      if !TypeInference::is_aggregate(&param.type_annotation) {
        continue;
      }
      let type_str = TypeInference::type_name_to_string(&param.type_annotation);
      let name = &param.name.node;
      let fn_name = &fn_def.name.node;
      // Lead with the reference spelling that fits every value type: a
      // `readonly ref of T` for read-only use and a writable `ref of T` when the
      // function writes through it (LDP-0012 §3.1). Both are called as
      // `{fn_name}(ref to {name})`.
      let read_only_advice = format!(
        "If the function only reads it, take a read-only reference — no copy, and\n\
         writes through the parameter are rejected:\n\
             fn {fn_name}({name} as readonly ref of {type_str})      // call: {fn_name}(ref to {name})\n\n\
         `readonly ref` denies writes through the reference; it does not make the data\n\
         immutable, because the owner can still change it.\n\n"
      );
      let alias_advice = format!(
        "If the function writes through it, take a writable reference — no copy, and\n\
         the write is visible to the caller (the callee cannot replace the origin\n\
         binding):\n\
             fn {fn_name}({name} as ref of {type_str})      // call: {fn_name}(ref to {name})\n\n"
      );
      let message = format!(
        "parameter '{name}' of type '{type_str}' is copied by value at every call.\n\n\
         This performs a deep copy of the whole value (O(n) in its size), which may be\n\
         slow for large arrays, structs, or strings.\n\n\
         {read_only_advice}{alias_advice}\
         To keep the copy deliberately (so the function cannot affect the caller's\n\
         data), write `copy` to make the intent explicit and silence this warning:\n\
             fn {fn_name}(copy {name} as {type_str})"
      );
      self.add_warning(message, &param.location);
    }

    let return_type = match &fn_def.return_type.kind {
      ReturnTypeKind::Nothing => "nothing".to_string(),
      ReturnTypeKind::Type(t) => TypeInference::type_name_to_string(t),
    };
    let return_unit = fn_def.return_unit.as_ref().map(|u| u.raw.clone());

    // Track defined functions for unused detection (only if not exported/imported)
    if !fn_def.is_export {
      self.mark_symbol_defined(&fn_def.name.node, fn_def.name.span.clone(), true);
    }

    let linkage = if fn_def.is_c_abi {
      Linkage::ExportC
    } else if fn_def.is_export {
      Linkage::Export
    } else {
      Linkage::Internal
    };

    // C has one flat name space: a C-ABI export's plain name is the C symbol and
    // the IR function name, so it must be unique both in this module and across
    // every module merged into the program (LDP-0003 §3.3). A Lale function
    // whose mangled name happens to equal that plain name (a zero-parameter
    // `fn foo()`) collides with it in the same way.
    let ir_name = if fn_def.is_c_abi {
      fn_def.name.node.clone()
    } else {
      crate::semantic_analysis::QualifiedFunctionName::from_parameters(
        &fn_def.name.node,
        &fn_def.parameters,
      )
      .0
    };
    if let Some((previous_name, previous_is_c)) = self.defined_ir_names.get(&ir_name) {
      if fn_def.is_c_abi && *previous_is_c {
        self.add_error(
          format!(
            "C-ABI export '{}' is already defined ('{}'); C has no name overloading, so a \
             plain C symbol may be defined only once (LDP-0003 §3.3)",
            fn_def.name.node, previous_name
          ),
          &fn_def.name.span,
        );
      } else if fn_def.is_c_abi {
        self.add_error(
          format!(
            "C-ABI export '{}' collides with the function '{}', whose name mangles to the \
             same symbol; rename one of them (LDP-0003 §3.3)",
            fn_def.name.node, previous_name
          ),
          &fn_def.name.span,
        );
      } else if *previous_is_c {
        self.add_error(
          format!(
            "function '{}' mangles to '{}', the plain C symbol of the C-ABI export '{}'; \
             rename one of them (LDP-0003 §3.3)",
            fn_def.name.node, ir_name, previous_name
          ),
          &fn_def.name.span,
        );
      }
    }
    self
      .defined_ir_names
      .insert(ir_name.clone(), (fn_def.name.node.clone(), fn_def.is_c_abi));

    // The same check across modules, for the cases where a C-ABI export is
    // involved on either side. (Same-module duplicates are above.)
    match self
      .symbols
      .function_name_owner_elsewhere(&ir_name, self.symbols.get_module_path())
    {
      Ok(Some((owner_linkage, owner_name))) => {
        if fn_def.is_c_abi && owner_linkage == "export_c" {
          self.add_error(
            format!(
              "C-ABI export '{}' is already defined as a C symbol by another module ('{}'); \
               C has one flat name space (LDP-0003 §3.3)",
              fn_def.name.node, owner_name
            ),
            &fn_def.name.span,
          );
        } else if fn_def.is_c_abi {
          self.add_error(
            format!(
              "C-ABI export '{}' collides with the function '{}' defined in another module; \
               rename one of them (LDP-0003 §3.3)",
              fn_def.name.node, owner_name
            ),
            &fn_def.name.span,
          );
        } else if owner_linkage == "export_c" {
          self.add_error(
            format!(
              "function '{}' mangles to '{}', the plain C symbol of another module's C-ABI \
               export '{}'; rename one of them (LDP-0003 §3.3)",
              fn_def.name.node, ir_name, owner_name
            ),
            &fn_def.name.span,
          );
        }
      }
      Ok(None) => {}
      Err(e) => self.add_error(e, &fn_def.name.span),
    }

    // Register the function in the symbol database
    if let Err(e) = self.symbols.define_function(
      &fn_def.name.node,
      &fn_def.name.span,
      &return_type,
      return_unit,
      FnInfo {
        parameters: fn_def.parameters.clone(),
        return_unit: fn_def.return_unit.clone(),
        body: fn_def.body.clone(),
      },
      linkage,
    ) {
      self.add_error(
        format!("Failed to register function '{}': {}", fn_def.name.node, e),
        &fn_def.name.span,
      );
    }

    self.symbols.enter_function(fn_def);

    // Switch arm bindings are function-scoped: save and clear the outer
    // scope's branch-only variables so they don't leak into this function.
    let outer_branch_only_vars = std::mem::take(&mut self.branch_only_vars);

    // Clear T? tracking for the new function scope. The outer state is saved
    // and restored around the body: leaving the callee's `ref` parameters or
    // frozen origins in place would check later module-level statements against
    // a scope that no longer exists. `array_var_extents` below uses
    // the same save/restore pattern.
    let outer_optional_vars = std::mem::take(&mut self.optional_vars_in_scope);
    let outer_checked_optional = std::mem::take(&mut self.checked_optional_vars);

    // Clear ownership tracking for the new function scope: no variable is
    // moved-from yet, no path has left the function, and no reference freezes an
    // origin (LDP-0003 §3.1.2, §3.1.4).
    let outer_local_owned = std::mem::take(&mut self.local_owned_vars);
    let outer_frozen_roots = std::mem::take(&mut self.frozen_roots);
    let outer_frozen_paths = std::mem::take(&mut self.frozen_paths);
    let outer_active_traversals = std::mem::take(&mut self.active_traversals);
    let outer_receiver_freezes = std::mem::take(&mut self.active_receiver_freezes);
    let outer_stack_lowerable = std::mem::take(&mut self.stack_lowerable_names);
    let outer_flow = std::mem::take(&mut self.flow);
    let outer_flow_entry = std::mem::take(&mut self.flow_entry_stack);
    let outer_flow_exits = std::mem::take(&mut self.flow_exits_stack);

    // Track T? function parameters for unchecked-optional warnings
    for param in &fn_def.parameters {
      let param_type = TypeInference::type_name_to_string(&param.type_annotation);
      if is_optional_owning_type(&param_type) {
        self
          .optional_vars_in_scope
          .insert(param.name.node.clone(), param.name.span.clone());
      }
      // A reference-typed parameter is a by-value parameter whose value is a
      // reference. Its origin is unknown (caller storage); its identity is the
      // parameter root so transitive forwarding and alias copies resolve.
      if Self::is_reference_typed_str(&param_type) {
        self.flow.reference_origins.insert(
          param.name.node.clone(),
          ReferenceOrigin::UnknownRoot(param.name.node.clone()),
        );
      }
      // A by-value parameter owns its copy, so returning it moves that copy to
      // the caller (LDP-0003 §3.1.2). A scalar parameter owns nothing and is
      // never moved-from.
      if self.type_owns_heap_data(&param_type) {
        self
          .local_owned_vars
          .insert(param.name.node.clone(), param.location.clone());
      }
    }

    // Track function parameters for unused detection
    for param in &fn_def.parameters {
      self.mark_symbol_defined(&param.name.node, param.name.span.clone(), false);
    }

    // Save current scope symbols to check for unused locals
    let scope_start = self.scope_symbols.len();

    self.current_return_unit = fn_def
      .return_unit
      .as_ref()
      .map(|u| ExprUnit::from_string(&u.raw));

    self.current_return_type = Some(return_type);

    // The static shape table is **function-local**: a local declaration may shadow a
    // module-scope array of the same name, and a disagreement between two functions'
    // locals must not poison either one. Module-scope shapes stay visible (the clone
    // seeds the map), and the outer table is restored when the body ends
    // (LDP-0003 §3.7).
    let outer_array_shapes = self.array_var_extents.clone();
    for stmt in &fn_def.body {
      self.visit_stmt(stmt);
    }
    self.array_var_extents = outer_array_shapes;

    // Warn about allocate() calls without matching release / on exit release
    self.emit_missing_release_warnings();

    // Warn about T? variables that were never checked with `has value` / `has no value`
    self.emit_unchecked_optional_warnings();

    // Emit warnings for unused local variables in this function scope
    let local_symbols: Vec<String> = self.scope_symbols.drain(scope_start..).collect();
    self.emit_scope_unused_warnings(local_symbols);

    // Link the symbol table to the AST node before exiting scope
    let fn_table = self
      .symbols
      .get_symbol_table(self.symbols.current_scope().clone());
    if !fn_table.is_empty() {
      *fn_def.symbol_table.borrow_mut() = Some(fn_table);
    }

    self.symbols.exit_function();
    self.current_return_unit = None;
    self.current_return_type = None;

    // Clear pointer provenance for this function scope. Allocation and release
    // tracking lives in `FlowState`, which is restored with `outer_flow` below.
    self.local_pointer_vars.clear();

    // Restore the outer scope's branch-only variables.
    self.branch_only_vars = outer_branch_only_vars;

    // Restore the per-function analysis state saved at entry. Module-level
    // statements after this function must not see its `ref` parameters, frozen
    // origins, owning locals, optional bindings, or control-flow state (R2).
    self.optional_vars_in_scope = outer_optional_vars;
    self.checked_optional_vars = outer_checked_optional;
    self.local_owned_vars = outer_local_owned;
    self.frozen_roots = outer_frozen_roots;
    self.frozen_paths = outer_frozen_paths;
    self.active_traversals = outer_active_traversals;
    self.active_receiver_freezes = outer_receiver_freezes;
    self.stack_lowerable_names = outer_stack_lowerable;
    self.flow = outer_flow;
    self.flow_entry_stack = outer_flow_entry;
    self.flow_exits_stack = outer_flow_exits;
  }

  /// Function signature declarations introduce symbols (for imported functions).
  ///
  /// Imported function signatures declare external C functions that will be
  /// resolved at link time. They don't have Lale implementations.
  fn visit_fn_signature(&mut self, fn_signature: &FnSignatureStmt) {
    // Only process imported signatures; regular signatures are forward declarations
    if !fn_signature.is_import {
      // The FFI return markers (`copy`, ownership `ref`, an extent clause) are
      // import-only syntax (LDP-0003 §4.2.11). A forward declaration cannot
      // promise a foreign buffer, and a Lale reference never escapes its
      // function, so report the mismatch instead of ignoring it.
      let carries_ffi_return = fn_signature.is_copy_return
        || !fn_signature.return_extents.is_empty()
        || matches!(
          &fn_signature.return_type.kind,
          ReturnTypeKind::Type(t) if matches!(t.ownership, TypeOwnership::Ref { .. })
        );
      if carries_ffi_return {
        self.add_error(
          "a `copy` return, a `ref` return type, and an extent clause are only valid on an \
           `import fn signature` declaration (LDP-0003 §4.2.11)",
          &fn_signature.return_type.location,
        );
      }
      return;
    }

    if self.reject_reserved_pi(&fn_signature.name.node, &fn_signature.name.span) {
      return;
    }

    // Check parameter types for backend restrictions
    for param in &fn_signature.parameters {
      self.reject_reserved_pi(&param.name.node, &param.name.span);
      self.visit_type_name(&param.type_annotation);
    }

    // A reference value has no C representation: `ref of T` parameters are
    // rejected on `import fn signature` as they are on `export C fn` (LDP-0012
    // §3.5, LDP-0013 §3.3.1). The FFI return markers on the return type are
    // owned-buffer declarations and stay unchanged.
    for param in &fn_signature.parameters {
      let type_str = TypeInference::type_name_to_string(&param.type_annotation);
      if let Some(path) = self.reference_path_in_type(&type_str) {
        let subject = if path.is_empty() {
          format!(
            "parameter '{}' of an imported function cannot be a reference",
            param.name.node
          )
        } else {
          format!(
            "parameter '{}' of an imported function contains a reference (`{type_str}`, at \
             '{path}')",
            param.name.node
          )
        };
        self.add_error(
          format!(
            "{subject}: a reference has no C representation; declare a `pointer` parameter \
             instead (LDP-0012 §3.5, LDP-0013 §3.3.1)"
          ),
          &param.location,
        );
      }
    }

    // A lexicon has no C layout and no language-defined serialisation format
    // (LDP-0005 §4, criterion 47): reject it at the import boundary exactly as
    // the other non-C types are rejected, including when it is nested inside a
    // struct, enum, optional, or array.
    for param in &fn_signature.parameters {
      let type_str = TypeInference::type_name_to_string(&param.type_annotation);
      if self.type_contains_lexicon(&type_str) {
        let subject = if is_lexicon_type_str(&type_str) {
          format!(
            "parameter '{}' of an imported function cannot be a lexicon",
            param.name.node
          )
        } else {
          format!(
            "parameter '{}' of an imported function contains a lexicon (`{type_str}`)",
            param.name.node
          )
        };
        self.add_error(
          format!(
            "{subject}: a lexicon has no C layout and no language-defined serialisation \
             format (LDP-0005 §4, criterion 47)"
          ),
          &param.location,
        );
      }
    }
    if let ReturnTypeKind::Type(return_type_name) = &fn_signature.return_type.kind {
      let type_str = TypeInference::type_name_to_string(return_type_name);
      if self.type_contains_lexicon(&type_str) {
        let subject = if is_lexicon_type_str(&type_str) {
          "the return type of an imported function cannot be a lexicon".to_string()
        } else {
          format!("the return type of an imported function contains a lexicon (`{type_str}`)")
        };
        self.add_error(
          format!(
            "{subject}: a lexicon has no C layout and no language-defined serialisation \
             format (LDP-0005 §4, criterion 47)"
          ),
          &fn_signature.return_type.location,
        );
      }
    }

    // Resolve the FFI return contract first (LDP-0003 §3.3.2). Its diagnostics
    // are authoritative for this declaration, so the generic "array return is
    // not implemented" gate below must not fire on top of them.
    let (ffi_return, ffi_errors) = crate::ffi::resolve_ffi_return(fn_signature);
    let ffi_resolution_failed = !ffi_errors.is_empty();
    for (message, location) in ffi_errors {
      self.add_error(message, &location);
    }
    let has_contract = ffi_return.is_some();

    // Check return type for backend restrictions
    if let ReturnTypeKind::Type(return_type_name) = &fn_signature.return_type.kind {
      self.visit_type_name(return_type_name);
      if !has_contract && !ffi_resolution_failed && return_type_name.is_array() {
        // The type itself is valid; what is missing is ownership. A foreign
        // function hands back a bare pointer, so the declaration must say
        // whether Lale owns a copy or merely describes the library's buffer.
        self.add_error(
          "an imported array return must state its ownership: `returns ref of array of T of \
           n elements` (non-owning) or `returns copy array of T of n elements` (Lale owns a \
           deep copy; LDP-0003 §3.3.2)",
          &return_type_name.location,
        );
      }
    }
    for param in &fn_signature.parameters {
      if !param.type_annotation.is_reference() {
        self.reject_dynamic_array_in_position(&param.type_annotation, "dynamic array parameters");
      }
    }

    let return_type = match &fn_signature.return_type.kind {
      ReturnTypeKind::Nothing => "nothing".to_string(),
      ReturnTypeKind::Type(t) => TypeInference::type_name_to_string(t),
    };
    let return_unit = fn_signature.return_unit.as_ref().map(|u| u.raw.clone());

    // Imported signatures always have Import linkage
    let linkage = Linkage::Import;

    if let Err(e) = self.symbols.define_function(
      &fn_signature.name.node,
      &fn_signature.name.span,
      &return_type,
      return_unit,
      FnInfo {
        parameters: fn_signature.parameters.clone(),
        return_unit: fn_signature.return_unit.clone(),
        body: Vec::new(), // No body for imported functions
      },
      linkage,
    ) {
      self.add_error(
        format!(
          "Failed to register function '{}': {}",
          fn_signature.name.node, e
        ),
        &fn_signature.name.span,
      );
    }
  }

  /// Analyze function call arguments and check parameter units.
  fn visit_fn_call_stmt(&mut self, fn_call: &FnCall) {
    // A user call may mutate a lexicon through a `ref` parameter or a global,
    // so a non-emptiness proof cannot survive it (criterion 30).
    if !self.is_value_constructor(fn_call) {
      self.flow.nonempty_lexicons.clear();
    }
    // 'main' and '_start' are entry points and cannot be called by user code
    if let Some(fn_name) = fn_call.target.node.last() {
      match fn_name.as_str() {
        "main" | "_start" => {
          self.add_error(
            format!("'{}' is the entry point and cannot be called by user code. It is invoked by the runtime automatically.", fn_name),
            &fn_call.location,
          );
        }
        "abs" if self.is_builtin_abs() => self.validate_builtin_abs_call(fn_call),
        _ => {}
      }
    }

    self.visit_fn_call_arguments(fn_call);
    self.check_fn_call_param_units(fn_call);
    self.check_inline_field_constructor_args(fn_call);
    self.record_call_reference_replacements(fn_call);
    self.check_traversal_call(fn_call);
    self.check_receiver_freeze_call(fn_call);

    // Mark function as used (resolving a suite function name if present).
    if let Some(fn_name) = fn_call.target.node.last() {
      let resolved = self.resolve_fn_name(fn_name);
      self.mark_symbol_used(&resolved);
    }
  }

  /// Analyze all branches of if/else-if/else statement.
  fn visit_if(&mut self, if_stmt: &IfStmt) {
    self.visit_condition(&if_stmt.condition);

    // else if is no longer supported — use match/when/else instead
    if !if_stmt.else_if_branches.is_empty() {
      let else_if_loc = if_stmt.else_if_branches[0].0.location.clone();
      self.add_error(
        "`else if` is not supported. Use `match / when / else` or `switch / case / default` instead \
         for multi-way branching, which is never ambiguous.",
        &else_if_loc,
      );
    }

    // Extract facts from the primary condition for both polarities
    let then_polarity = !if_stmt.condition.negated;
    let else_polarity = if_stmt.condition.negated;

    // Track definite assignment: capture `var` definitions per branch, then
    // join them so a variable defined in only one branch is flagged branch-only.
    self.enter_construct();
    let flow_entry = self.flow_snapshot();
    self.begin_branch();
    self.push_guard_frame(extract_facts(&if_stmt.condition.expr, then_polarity));
    self.push_ordering_guard_frame(extract_ordering_facts(
      &if_stmt.condition.expr,
      then_polarity,
    ));
    for stmt in &if_stmt.then_branch {
      self.visit_stmt(stmt);
    }
    self.pop_guard_frame();
    self.pop_ordering_guard_frame();
    let then_defs = self.end_branch();

    for (cond, branch) in &if_stmt.else_if_branches {
      // `else if` is rejected above; keep its body analysis independent of the
      // then branch so a move there cannot leak into a sibling.
      self.flow = flow_entry.clone();
      self.visit_condition(cond);
      let ei_polarity = !cond.negated;
      self.push_guard_frame(extract_facts(&cond.expr, ei_polarity));
      self.push_ordering_guard_frame(extract_ordering_facts(&cond.expr, ei_polarity));
      for stmt in branch {
        self.visit_stmt(stmt);
      }
      self.pop_guard_frame();
      self.pop_ordering_guard_frame();
    }

    self.flow = flow_entry.clone();
    self.begin_branch();
    if let Some(else_branch) = &if_stmt.else_branch {
      // For else-branch, we combine: facts from original condition being false,
      // plus (to be conservative) the negation of each else-if condition.
      // We only extract facts from the original condition's false polarity;
      // else-if negations are too complex to track precisely.
      self.push_guard_frame(extract_facts(&if_stmt.condition.expr, else_polarity));
      self.push_ordering_guard_frame(extract_ordering_facts(
        &if_stmt.condition.expr,
        else_polarity,
      ));
      for stmt in else_branch {
        self.visit_stmt(stmt);
      }
      self.pop_guard_frame();
      self.pop_ordering_guard_frame();
    } else {
      // Exhaustive else enforcement: if requires an else branch.
      self.add_error(
        "if statement requires an else branch. \
         Use `else move on` if no action is needed, \
         or `else missing code` if the branch is not yet implemented. \
         Consider `when` instead of `if` if only the true path matters.",
        &if_stmt.location,
      );
    }
    let else_defs = self.end_branch();

    self.join_branch_defs(vec![then_defs, else_defs]);
    // `if` always has an `else` branch, so the two exits are every path.
    let flow_exits = self.flow_take_construct_exits();
    self.flow_join(&flow_entry, flow_exits);
    self.exit_construct();
  }

  /// Analyze a when statement: one-sided action with no else.
  fn visit_when(&mut self, when_stmt: &WhenStmt) {
    self.visit_condition(&when_stmt.condition);

    // Reject erroneous else branch with a helpful error message.
    // The grammar accepts `else` in `when` solely to prevent a cryptic
    // parser error; the semantic analyzer provides the user-facing message.
    if when_stmt.else_branch.is_some() {
      self.add_error(
        "`when` does not support an `else` branch. \
         Either use `if` instead of `when` to handle both paths, \
         or remove the `else`.",
        &when_stmt.location,
      );
      // Still analyze the else body so any type errors within it are reported
      if let Some(else_body) = &when_stmt.else_branch {
        for stmt in else_body {
          self.visit_stmt(stmt);
        }
      }
    }

    let polarity = !when_stmt.condition.negated;
    self.enter_construct();
    let flow_entry = self.flow_snapshot();
    self.begin_branch();
    self.push_guard_frame(extract_facts(&when_stmt.condition.expr, polarity));
    self.push_ordering_guard_frame(extract_ordering_facts(&when_stmt.condition.expr, polarity));
    for stmt in &when_stmt.body {
      self.visit_stmt(stmt);
    }
    self.pop_guard_frame();
    self.pop_ordering_guard_frame();
    let body_defs = self.end_branch();
    // `when` is one-sided: the body may not execute, so any `var` defined in it
    // is not definitely assigned afterwards.
    self.join_branch_defs(vec![body_defs, BranchDefs::default()]);
    // The not-taken path is a live branch of the moved-from join as well.
    let mut flow_exits = self.flow_take_construct_exits();
    flow_exits.push(flow_entry.clone());
    self.flow_join(&flow_entry, flow_exits);
    self.exit_construct();
  }

  /// Analyze a move on statement: intentional no-op.
  fn visit_move_on(&mut self, _stmt: &MoveOnStmt) {
    // Nothing to analyze — this is an intentional no-op.
  }

  /// Analyze a missing code statement: deferred implementation.
  /// In release mode, this is a compile error.
  fn visit_missing_code(&mut self, stmt: &MissingCodeStmt) {
    if !self.options.is_debug {
      self.add_error(
        "`missing code` is not allowed in release mode. \
         Replace this placeholder with an implementation before building with --release.",
        &stmt.location,
      );
    }
  }

  /// Visit release statement: `release ptr_expr` — validate the pointer expression.
  fn visit_release(&mut self, stmt: &ReleaseStmt) {
    self.visit_expr(&stmt.pointer);
    // An `on exit release` body is visited through visit_on_exit, where its
    // deferred-release tracking is handled separately. Skip immediate-release
    // tracking here so `on exit release` does not count as an explicit release.
    if self.in_on_exit_body {
      return;
    }
    // Track the released variable for missing-release, double-free and
    // use-after-release detection. Any pointer variable is tracked, including
    // one that was not allocated in this function (such as a parameter).
    if let Expr::Identifier(ident) = &stmt.pointer
      && ident.path.len() == 1
    {
      let name = &ident.path[0];
      // Double-free: already released explicitly or via `on exit release`.
      if self.flow.released.contains(name) {
        self.add_warning(
          format!("'{}' is released more than once (double free)", name),
          &stmt.location,
        );
      }
      self.flow.pending_allocations.remove(name);
      self.flow.released.insert(name.clone());
      self.flow.explicitly_released.insert(name.clone());
    }
  }

  /// Visit on-exit statement: `on exit <stmt>` — validate the deferred statement.
  fn visit_on_exit(&mut self, stmt: &OnExitStmt) {
    self.in_on_exit_body = true;
    self.visit_stmt(&stmt.body);
    self.in_on_exit_body = false;
    // Track on-exit releases for missing-release detection.
    if let Stmt::Release(release) = &*stmt.body
      && let Expr::Identifier(ident) = &release.pointer
      && ident.path.len() == 1
    {
      let name = &ident.path[0];
      // Double-free: already released explicitly, so `on exit` would free again.
      if self.flow.released.contains(name) {
        self.add_warning(
          format!("'{}' is released more than once (double free)", name),
          &release.location,
        );
      }
      self.flow.pending_allocations.remove(name);
      self.flow.released.insert(name.clone());
    }
  }

  /// Visit allocate expression: `allocate(size_expr)` — returns pointer, validate size.
  fn visit_allocate(&mut self, alloc: &AllocateExpr) {
    self.visit_expr(&alloc.size);
  }

  /// Analyze a match statement: ordered conditional branching with multiple arms.
  fn visit_match(&mut self, match_stmt: &MatchStmt) {
    // Detect duplicate guards (dead arms).
    let mut seen_guards: Vec<&Condition> = Vec::new();
    let mut branch_defs: Vec<BranchDefs> = Vec::new();
    self.enter_construct();
    let flow_entry = self.flow_snapshot();
    for arm in &match_stmt.arms {
      if seen_guards
        .iter()
        .any(|g| conditions_structurally_equal(g, &arm.guard))
      {
        self.add_error(
          "Duplicate match arm: this condition is identical to an earlier arm (unreachable code)",
          &arm.location,
        );
      }
      seen_guards.push(&arm.guard);

      self.visit_condition(&arm.guard);
      let polarity = !arm.guard.negated;
      self.begin_branch();
      self.push_guard_frame(extract_facts(&arm.guard.expr, polarity));
      self.push_ordering_guard_frame(extract_ordering_facts(&arm.guard.expr, polarity));
      for stmt in &arm.body {
        self.visit_stmt(stmt);
      }
      self.pop_guard_frame();
      self.pop_ordering_guard_frame();
      branch_defs.push(self.end_branch());
    }
    self.begin_branch();
    for stmt in &match_stmt.else_arm {
      self.visit_stmt(stmt);
    }
    branch_defs.push(self.end_branch());

    self.join_branch_defs(branch_defs);
    // Every arm and the else arm is a path; include the entry state so an
    // unmatched path (after an earlier error) cannot invent a move.
    let mut flow_exits = self.flow_take_construct_exits();
    flow_exits.push(flow_entry.clone());
    self.flow_join(&flow_entry, flow_exits);
    self.exit_construct();
  }

  /// Analyze a switch statement: exhaustive pattern matching over enum values,
  /// or literal value dispatch over open (non-enum) types.
  ///
  /// Validates:
  ///
  /// - The switch target is an enum or a value type
  /// - Enum cases reference valid variants, are exhaustive, and reject dead defaults
  /// - Value cases are literals whose type and unit match the scrutinee
  /// - Open (non-enum) switches require a `default` arm
  /// - Duplicate case values are rejected
  fn visit_switch(&mut self, switch_stmt: &SwitchStmt) {
    // Visit the switch expression
    self.visit_expr(&switch_stmt.value);

    let scrutinee_type = self.expr_type(&switch_stmt.value);
    if scrutinee_type == "unknown" {
      // Can't determine the switch expression's type — a prior error likely
      // prevented type inference. Skip switch-specific validation to avoid
      // cascading false errors, but still analyze the case bodies.
      for case in &switch_stmt.cases {
        for stmt in &case.body {
          self.visit_stmt(stmt);
        }
      }
      if let Some(default_body) = &switch_stmt.default_case {
        for stmt in default_body {
          self.visit_stmt(stmt);
        }
      }
      return;
    }

    let enum_variants = self.symbols.get_enum_variants(&scrutinee_type);
    if !enum_variants.is_empty() {
      self.visit_enum_switch(switch_stmt, &scrutinee_type, enum_variants);
    } else {
      self.visit_value_switch(switch_stmt, &scrutinee_type);
    }
  }

  /// Analyze loop variable, conditions, and body.
  fn visit_loop(&mut self, loop_stmt: &LoopStmt) {
    if let Some(traversal) = &loop_stmt.traversal {
      // Receiver-first: analyse the traversed lexicon expression first.
      self.visit_expr(&traversal.container);
      let container_type = self.expr_type(&traversal.container);
      let (key_type, value_type, value_unit) = match lexicon_parts_with_reference(&container_type) {
        Some((key, value)) => {
          let unit = match self.expr_unit(&traversal.container) {
            ExprUnit::Unit(unit) => Some(unit.to_string()),
            _ => None,
          };
          (key.to_string(), value.to_string(), unit)
        }
        None => {
          if container_type != "unknown" {
            self.add_error(
              format!("a lexicon traversal requires a lexicon, got '{container_type}'"),
              &traversal.location,
            );
          }
          ("text".to_string(), "unknown".to_string(), None)
        }
      };

      // The loop variables are ordinary variables (no loop-specific scope),
      // inferred from the lexicon type, key first then value (LDP-0005 §2.3).
      let scope = self.symbols.current_scope().clone();
      if let Err(err) = self.symbols.define_variable(
        scope.clone(),
        &traversal.key_var.node,
        &traversal.key_var.span,
        &key_type,
        None,
        Linkage::Internal,
        true,
      ) {
        self.add_error(err, &traversal.key_var.span);
      }
      if let Err(err) = self.symbols.define_variable(
        scope,
        &traversal.value_var.node,
        &traversal.value_var.span,
        &value_type,
        value_unit,
        Linkage::Internal,
        true,
      ) {
        self.add_error(err, &traversal.value_var.span);
      }
    }

    if let Some(range) = &loop_stmt.range {
      self.visit_range(range);
      // Variable registration is handled by the synthetic VarDefStmt injected by the AST builder
    }

    if let Some(cond) = &loop_stmt.pre_condition {
      self.visit_condition(cond);
    }

    // Track the traversed lexicon while its body is analyzed, so direct
    // structural mutations inside the loop are rejected (criterion 31; for an
    // element receiver, criterion 52).
    let traversal_mark = self.active_traversals.len();
    let traversal_nonempty = loop_stmt
      .traversal
      .as_ref()
      .is_some_and(|traversal| self.is_provably_nonempty_lexicon(&traversal.container));
    if let Some(traversal) = &loop_stmt.traversal {
      let container_type = self.expr_type(&traversal.container);
      let lexicon_type = Self::effective_type_through_reference(&container_type);
      let mut paths: Vec<StoragePath> = Vec::new();
      let push_paths = |analyzer: &Self, path: &StoragePath, out: &mut Vec<StoragePath>| {
        for candidate in analyzer.resolve_path_candidates(path) {
          if !out.contains(&candidate) {
            out.push(candidate);
          }
        }
      };
      if let Some(info) = ReceiverPaths::of_expr(&traversal.container) {
        push_paths(self, &info.full, &mut paths);
        for (array_path, _) in &info.arrays {
          push_paths(self, array_path, &mut paths);
        }
      } else if let Some(path) = StoragePath::of_expr(&traversal.container) {
        push_paths(self, &path, &mut paths);
      }
      if paths.is_empty()
        && let Some(root) = lvalue_root_name(&traversal.container)
      {
        paths.push(StoragePath {
          root,
          steps: Vec::new(),
        });
      }

      let mut unknown_identities: Vec<String> = Vec::new();
      for path in &paths {
        match self.flow.reference_origins.get(&path.root) {
          Some(ReferenceOrigin::UnknownRoot(identity)) => {
            unknown_identities.push(identity.clone());
          }
          Some(ReferenceOrigin::Path(_)) => {}
          Some(ReferenceOrigin::Unknown) => {}
          None if self.var_is_reference_typed(&path.root) => {
            unknown_identities.push(path.root.clone());
          }
          None => {}
        }
      }
      let origin = self.origin_of_reference_expr(&traversal.container);
      if let ReferenceOrigin::UnknownRoot(identity) = &origin {
        unknown_identities.push(identity.clone());
      }
      unknown_identities.sort();
      unknown_identities.dedup();
      // The containing storage may be a reference whose origin is unknown even
      // when the lexicon itself is reached through a projection (`r.field`).
      let path_has_unknown_reference = paths
        .iter()
        .any(|path| self.path_has_unknown_reference_projection(path));
      let origin_is_unknown_ref = Self::is_reference_typed_str(&container_type)
        && matches!(
          origin,
          ReferenceOrigin::Unknown | ReferenceOrigin::UnknownRoot(_)
        );
      let unknown_origin = origin_is_unknown_ref || path_has_unknown_reference;

      if !paths.is_empty() {
        self.active_traversals.push(ActiveTraversal {
          paths,
          display: ExpressionAnalyzer::expr_to_string(&traversal.container),
          lexicon_type,
          unknown_origin,
          unknown_identities,
          location: traversal.location.clone(),
        });
      }
    }

    // A loop body may execute zero times (entry-condition loops, counted loops
    // with a non-positive range, etc.), so any `var` defined only in the body is
    // not definitely assigned after the loop.
    self.enter_construct();
    let flow_entry = self.flow_snapshot();
    self.begin_branch();
    self.loop_depth += 1;
    for stmt in &loop_stmt.body {
      self.visit_stmt(stmt);
    }
    self.active_traversals.truncate(traversal_mark);
    self.loop_depth -= 1;
    let body_defs = self.end_branch();
    self.join_branch_defs(vec![body_defs, BranchDefs::default()]);
    // A `return` in the body moves on that path only; the loop may also run
    // zero times, so the entry state is a live branch of the join.
    let mut flow_exits = self.flow_take_construct_exits();
    flow_exits.push(flow_entry.clone());
    self.flow_join(&flow_entry, flow_exits);
    self.exit_construct();

    if let Some(cond) = &loop_stmt.post_condition {
      self.visit_condition(cond);
    }

    // Unless the traversed lexicon is provably non-empty at the traversal
    // point, the loop variables are potentially uninitialised afterwards, so
    // any post-loop use is rejected by the ordinary definite-assignment rule
    // (criterion 30).
    if let Some(traversal) = &loop_stmt.traversal
      && !traversal_nonempty
    {
      self
        .branch_only_vars
        .insert(traversal.key_var.node.clone(), traversal.location.clone());
      self
        .branch_only_vars
        .insert(traversal.value_var.node.clone(), traversal.location.clone());
    }
  }

  /// Analyze a lexicon insertion or overwrite (`key in lex = value`).
  fn visit_lexicon_assign(&mut self, assign: &LexiconAssignStmt) {
    // Receiver-first evaluation order (LDP-0005 §2.2.1). The receiver is frozen
    // during operand evaluation: for a compound receiver the outer array is
    // frozen from the start of receiver evaluation, then the captured element
    // is frozen once it has been selected (criteria 9 and 51).
    let receiver = ReceiverPaths::of_expr(&assign.container);
    let freeze_mark =
      self.begin_receiver_freeze(receiver.as_ref(), "lexicon assignment", &assign.location);
    self.visit_expr(&assign.container);
    let container_type = self.expr_type(&assign.container);
    self.capture_receiver_freeze(
      receiver.as_ref(),
      &assign.container,
      &container_type,
      "lexicon assignment",
      &assign.location,
      freeze_mark,
    );
    self.visit_expr(&assign.key);
    self.visit_expr(&assign.value);
    self.active_receiver_freezes.truncate(freeze_mark);

    let Some((_key_type, value_type)) = lexicon_parts_with_reference(&container_type) else {
      if container_type != "unknown" {
        self.add_error(
          format!("lexicon assignment requires a lexicon receiver, got '{container_type}'"),
          &assign.location,
        );
      }
      return;
    };
    let value_type = value_type.to_string();

    if let Some(wrapper) = parse_reference_wrapper(&container_type)
      && wrapper.kind == ReferenceWrapperKind::Ref
      && wrapper.is_readonly()
    {
      self.add_error(
        "cannot mutate a lexicon through a `readonly` reference (LDP-0013 §3.1.4, LDP-0005 \
         §2.2)",
        &assign.location,
      );
      return;
    }
    if self.expr_reads_through_readonly_reference(&assign.container) {
      self.add_error(
        "cannot mutate a lexicon through a `readonly` reference projection (LDP-0013 §3.1.4, \
         LDP-0005 §2.2)",
        &assign.location,
      );
      return;
    }

    // A lexicon stored inside another lexicon cannot be mutated in place:
    // `j in (k in outer)` is an optional temporary, not an lvalue (criterion 48).
    if Self::is_lexicon_read_expression(&assign.container) {
      self.add_error(
        "a lexicon read (`k in outer`) yields an optional value, not a mutable lvalue; \
         nested lexicon mutation uses copy-out, mutate, and write-back (LDP-0005 §6, \
         criterion 48)",
        &assign.location,
      );
      return;
    }

    // Mutation receivers must designate writable storage (criterion 7).
    let Some(receiver_root) = lvalue_root_name(&assign.container) else {
      self.add_error(
        invalid_lexicon_receiver_message(&assign.container, "mutating it"),
        &assign.location,
      );
      return;
    };
    self.check_active_traversal_mutation(&assign.container, &container_type, &assign.location);
    self.flow.nonempty_lexicons.remove(&receiver_root);
    if let Some(path) = StoragePath::of_expr(&assign.container) {
      for candidate in self.resolve_path_candidates(&path) {
        self.flow.nonempty_lexicons.remove(&candidate.root);
      }
    }

    let key_type = self.expr_type(&assign.key);
    if key_type != "text" && key_type != "unknown" {
      self.add_error(
        format!("a lexicon key must be `text`, got '{key_type}'"),
        &assign.location,
      );
    }

    let actual_type = self.expr_type_with_context(&assign.value, Some(&value_type));
    if actual_type != "unknown" && !TypeInference::types_compatible(&value_type, &actual_type) {
      self.add_error(
        format!(
          "lexicon value type mismatch: expected '{value_type}' but assignment has \
           '{actual_type}'"
        ),
        &assign.location,
      );
    } else if actual_type == "unknown"
      && TypeChecker::is_numeric_literal_expr(&assign.value)
      && !TypeInference::is_numeric_type(&value_type)
    {
      self.add_error(
        format!(
          "lexicon value type mismatch: expected '{value_type}' but assignment has a \
           numeric literal"
        ),
        &assign.location,
      );
    }

    let expected_unit = self.expr_unit(&assign.container);
    let actual_unit = self.expr_unit(&assign.value);
    if !expected_unit.is_unknown()
      && !actual_unit.is_unknown()
      && !ExprUnit::same_unit(&expected_unit, &actual_unit)
    {
      self.add_error(
        format!(
          "Unit mismatch in lexicon assignment: value has {} but the lexicon holds {}",
          actual_unit.display(),
          expected_unit.display()
        ),
        &assign.location,
      );
    }
  }

  /// Analyze a lexicon removal (`remove key from lex`).
  fn visit_lexicon_remove(&mut self, remove: &LexiconRemoveStmt) {
    // Receiver-first evaluation order (LDP-0005 §2.2.1); the same receiver
    // freeze as an assignment applies during key evaluation (criteria 9 and 51).
    let receiver = ReceiverPaths::of_expr(&remove.container);
    let freeze_mark =
      self.begin_receiver_freeze(receiver.as_ref(), "lexicon removal", &remove.location);
    self.visit_expr(&remove.container);
    let container_type = self.expr_type(&remove.container);
    self.capture_receiver_freeze(
      receiver.as_ref(),
      &remove.container,
      &container_type,
      "lexicon removal",
      &remove.location,
      freeze_mark,
    );
    self.visit_expr(&remove.key);
    self.active_receiver_freezes.truncate(freeze_mark);

    if !is_lexicon_type_str_through_reference(&container_type) && container_type != "unknown" {
      self.add_error(
        format!("removal requires a lexicon receiver, got '{container_type}'"),
        &remove.location,
      );
      return;
    }

    if let Some(wrapper) = parse_reference_wrapper(&container_type)
      && wrapper.kind == ReferenceWrapperKind::Ref
      && wrapper.is_readonly()
    {
      self.add_error(
        "cannot remove entries from a lexicon through a `readonly` reference (LDP-0013 \
         §3.1.4, LDP-0005 §2.2)",
        &remove.location,
      );
      return;
    }
    if self.expr_reads_through_readonly_reference(&remove.container) {
      self.add_error(
        "cannot remove entries from a lexicon through a `readonly` reference projection \
         (LDP-0013 §3.1.4, LDP-0005 §2.2)",
        &remove.location,
      );
      return;
    }

    if Self::is_lexicon_read_expression(&remove.container) {
      self.add_error(
        "a lexicon read (`k in outer`) yields an optional value, not a mutable lvalue; \
         nested lexicon mutation uses copy-out, mutate, and write-back (LDP-0005 §6, \
         criterion 48)",
        &remove.location,
      );
      return;
    }

    let Some(receiver_root) = lvalue_root_name(&remove.container) else {
      self.add_error(
        invalid_lexicon_receiver_message(&remove.container, "removing entries"),
        &remove.location,
      );
      return;
    };
    self.check_active_traversal_mutation(&remove.container, &container_type, &remove.location);
    self.flow.nonempty_lexicons.remove(&receiver_root);
    if let Some(path) = StoragePath::of_expr(&remove.container) {
      for candidate in self.resolve_path_candidates(&path) {
        self.flow.nonempty_lexicons.remove(&candidate.root);
      }
    }

    let key_type = self.expr_type(&remove.key);
    if key_type != "text" && key_type != "unknown" {
      self.add_error(
        format!("a lexicon key must be `text`, got '{key_type}'"),
        &remove.location,
      );
    }
  }

  /// Analyze return value expression.
  fn visit_return(&mut self, ret: &ReturnStmt) {
    let expected_type = self.current_return_type.clone();

    match (&ret.value, &expected_type) {
      (Some(value), Some(expected_type)) => {
        // Return with a value - check type compatibility
        let old_context = self.current_assignment_type.take();
        if is_function_type_str(expected_type) {
          self.current_assignment_type = Some(expected_type.clone());
        }
        self.visit_expr(value);
        self.current_assignment_type = old_context;
        // The return type is the expression's type context; a constant signed
        // minimum passed to `abs` is caught with it.
        self.check_builtin_abs_constant_minimum_at(value, Some(expected_type));
        // Returning a local moves its payload out of the frame, so a
        // stack-lowered buffer would dangle (LDP-0003 §6.1.3).
        if let Some(name) = Self::moved_identifier(value) {
          self.block_stack_lowering(&name);
        }

        // No reference may escape its function (LDP-0013 §3.1.4). The
        // signature rejects a reference return type; an expression that
        // produces a reference is rejected here as well.
        let returned_type = self.expr_type(value);
        if Self::is_reference_typed_str(&returned_type) {
          self.add_error(
            "a reference cannot be returned; references never escape their function \
             (LDP-0013 §3.1.4)"
              .to_string(),
            &ret.location,
          );
        }

        self.check_escaping_pointer_in_return(value, &ret.location);

        let expr_u = self.expr_unit(value);

        if let Some(expected) = &self.current_return_unit.clone()
          && !ExprUnit::same_unit(expected, &expr_u)
        {
          self.add_error(
            format!(
              "Return unit mismatch: function declared to return '{}' but expression has '{}'",
              expected.display(),
              expr_u.display()
            ),
            &ret.location,
          );
        }

        // Type checking for return value. An array literal is typed by the
        // declared return type, not by its own nesting (`return [[1.0, 2.0]]`
        // from a `2D array of f64` function is the rectangular literal for that
        // declaration, exactly as in `var m as 2D array of f64 = [[…]]`,
        // LDP-0003 §4.2.13); see `returned_value_type`.
        let value_type = self.returned_value_type(value, expected_type, &ret.location);
        let is_nothing_expr = matches!(value, Expr::NothingExpr);
        if value_type != "unknown" && expected_type != "nothing" {
          // If returning optional T?, the value can be concrete T (auto-wrapped)
          if !TypeInference::types_compatible(expected_type, &value_type) {
            self.add_error(
              format!(
                "Return type mismatch: function declared to return '{}' but expression has type '{}'",
                expected_type, value_type
              ),
              &ret.location,
            );
          }
        } else if expected_type == "nothing" && !is_nothing_expr {
          self.add_error(
            format!(
              "Function returns 'nothing' but a value of type '{}' was provided in return statement",
              value_type
            ),
            &ret.location,
          );
        }
      }
      (Some(value), None) => {
        // No expected type (shouldn't happen in valid code)
        self.visit_expr(value);
        if let Some(name) = Self::moved_identifier(value) {
          self.block_stack_lowering(&name);
        }
        let returned_type = self.expr_type(value);
        if Self::is_reference_typed_str(&returned_type) {
          self.add_error(
            "a reference cannot be returned; references never escape their function \
             (LDP-0013 §3.1.4)"
              .to_string(),
            &ret.location,
          );
        }
        self.check_escaping_pointer_in_return(value, &ret.location);
      }
      (None, Some(expected_type)) => {
        // Bare `return` (no value) - only valid when returning `nothing` or `T?`
        if expected_type != "nothing" && !is_optional_owning_type(expected_type) {
          self.add_error(
            format!(
              "Function returns '{}' but return statement has no value. Use 'return nothing' for absences.",
              expected_type
            ),
            &ret.location,
          );
        }
      }
      (None, None) => {
        // No expected type and no return value - no checks needed
      }
    }

    // A returned local hands its heap buffers to the caller, so the local is
    // moved-from from here on: reading it again is a compile error until it is
    // reinitialised (LDP-0003 §3.1.2). A parameter is caller-owned and a global
    // is never moved-from, so only a recorded local moves. The return also ends
    // this path.
    if let Some(value) = &ret.value
      && let Some(name) = Self::moved_identifier(value)
      && self.local_owned_vars.contains_key(&name)
    {
      self.flow.moved.insert(name);
    }
    self.flow.terminated = true;
  }

  /// Exit program statement (no semantic analysis needed).
  fn visit_exit_program(&mut self, _exit_program: &ExitProgramStmt) {
    // `exit program` ends this path, like a `return` (without moving anything).
    self.flow.terminated = true;
  }

  /// Exit loop statement (no semantic analysis needed).
  fn visit_exit_loop(&mut self, _exit_loop: &ExitLoopStmt) {}

  /// Rewind statement (no semantic analysis needed).
  fn visit_rewind(&mut self, _rewind: &RewindStmt) {}

  /// Analyze stdout expression.
  fn visit_stdout(&mut self, stdout: &StdoutStmt) {
    self.visit_output_expr(&stdout.value, &stdout.location, "write");
  }

  /// Analyze stderr expression.
  fn visit_stderr(&mut self, stderr: &StderrStmt) {
    self.visit_output_expr(&stderr.value, &stderr.location, "warn");
  }

  fn visit_log(&mut self, log: &LogStmt) {
    self.visit_output_expr(&log.value, &log.location, "log");
  }

  fn visit_debug(&mut self, debug: &DebugStmt) {
    let prev_root = self.format_root_allowed;
    let prev_debug = self.debug_context;
    self.format_root_allowed = true;
    self.debug_context = true;
    self.visit_expr(&debug.value);
    self.format_root_allowed = prev_root;
    self.debug_context = prev_debug;
    self.check_expr_type_is_concrete(&debug.value, &debug.location, "debug");
    // An array literal carries no declared element type of its own, so `debug`
    // and the output statements share one diagnostic for it (LDP-0003 Z1.02).
    // A typed array operand — a variable, a field read, a partial index, or a
    // call result — is rendered like `write` renders it (V-12).
    self.reject_array_literal_operand(&debug.value, &debug.location, "debug");
  }

  /// Stdin statement: validates the target is of type text.
  /// The variable is defined by a synthetic VarDefStmt injected by the AST builder.
  fn visit_stdin(&mut self, stdin: &StdinStmt) {
    let var_name = stdin.target.node.join(".");
    // `read` reinitialises the target, so a previous move no longer applies
    // (LDP-0003 §3.1.2).
    self.flow.moved.remove(&var_name);
    if let Some(symbol) = self
      .symbols
      .lookup_var_symbol(&var_name)
      .unwrap_or_else(|e| {
        ice!(
          "visit_stdin: lookup_var_symbol('{}') failed: {}",
          var_name,
          e
        )
      })
    {
      if symbol.data_type != "text" {
        self.add_error(
          format!(
            "read requires a text variable, but '{}' has type {}",
            var_name, symbol.data_type
          ),
          &stdin.target.span,
        );
      }
    } else {
      ice!(
        "read target '{}' was not pre-defined by synthetic VarDefStmt — this is a compiler bug",
        var_name
      );
    }
  }

  /// Analyze compile-time if/else-if/else statement.
  fn visit_ct_if(&mut self, ct_if: &CtIfStmt) {
    match self.eval_const_condition(&ct_if.condition) {
      Some(true) => {
        for stmt in &ct_if.then_branch {
          self.visit_stmt(stmt);
        }
      }
      Some(false) => {
        let mut branch_taken = false;
        for (cond, branch) in &ct_if.else_if_branches {
          match self.eval_const_condition(cond) {
            Some(true) => {
              for stmt in branch {
                self.visit_stmt(stmt);
              }
              branch_taken = true;
              break;
            }
            Some(false) => {}
            None => {
              self.report_ct_condition_error(cond);
              for stmt in branch {
                self.visit_stmt(stmt);
              }
              branch_taken = true;
              break;
            }
          }
        }

        if !branch_taken && let Some(else_branch) = &ct_if.else_branch {
          for stmt in else_branch {
            self.visit_stmt(stmt);
          }
        }
      }
      None => {
        // Preserve the detailed #if non-boolean hint, and reject unevaluable conditions.
        if is_non_boolean_condition(&ct_if.condition) {
          self.errors.push(SemanticError::new(
            "Compile-time condition must be a boolean expression. \
             Integer literals and arithmetic expressions require explicit comparison. \
             Use '#if x > 0' instead of '#if x'"
              .to_string(),
            ct_if.condition.location.clone(),
          ));
        } else {
          self.errors.push(SemanticError::new(
            "Compile-time condition must be evaluable at compile time (no runtime values)."
              .to_string(),
            ct_if.condition.location.clone(),
          ));
        }

        // Still analyze all branches to surface any additional errors.
        for stmt in &ct_if.then_branch {
          self.visit_stmt(stmt);
        }
        for (_cond, branch) in &ct_if.else_if_branches {
          for stmt in branch {
            self.visit_stmt(stmt);
          }
        }
        if let Some(else_branch) = &ct_if.else_branch {
          for stmt in else_branch {
            self.visit_stmt(stmt);
          }
        }
      }
    }
  }

  /// Compile-time fail: record error without printing (will be printed at end).
  fn visit_ct_fail(&mut self, ct_fail: &CtFailStmt) {
    self.errors.push(SemanticError::new(
      format!("Compile-time failure: {}", ct_fail.message),
      ct_fail.location.clone(),
    ));
  }

  /// Compile-time warn: record warning without printing (will be printed at end).
  fn visit_assert(&mut self, assert: &AssertStmt) {
    self.visit_expr(&assert.condition);
    let ct = self.expr_type(&assert.condition);
    if ct != "bool" {
      self.add_error(
        format!("Assert condition must be boolean, got '{}'", ct),
        &assert.location,
      );
    }
  }

  fn visit_ct_warn(&mut self, ct_warn: &CtWarnStmt) {
    self.warnings.push(SemanticError::new(
      ct_warn.message.clone(),
      ct_warn.location.clone(),
    ));
  }

  /// Analyze a compile-time when statement.
  fn visit_ct_when(&mut self, ct_when: &CtWhenStmt) {
    // Reject an erroneous `#else` branch with a helpful error message. The
    // grammar accepts it solely to prevent a cryptic parser error; the semantic
    // analyzer provides the user-facing message.
    if let Some(else_body) = &ct_when.else_branch {
      self.add_error(
        "`#when` does not support an `#else` branch. \
         Either use `#if` instead of `#when` to handle both paths, \
         or remove the `#else`.",
        &ct_when.location,
      );
      // Still analyze the else body so any type errors within it are reported.
      for stmt in else_body {
        self.visit_stmt(stmt);
      }
    }
    match self.eval_const_condition(&ct_when.condition) {
      Some(true) => {
        for stmt in &ct_when.body {
          self.visit_stmt(stmt);
        }
      }
      Some(false) => {
        // Body is removed at compile time — nothing to analyze.
      }
      None => {
        self.report_ct_condition_error(&ct_when.condition);
        // Still analyze the body to surface any additional errors.
        for stmt in &ct_when.body {
          self.visit_stmt(stmt);
        }
      }
    }
  }

  /// Analyze a compile-time match statement (ordered condition chain).
  fn visit_ct_match(&mut self, ct_match: &CtMatchStmt) {
    // Detect duplicate guards (dead arms).
    let mut seen_guards: Vec<&Condition> = Vec::new();
    for arm in &ct_match.arms {
      if seen_guards
        .iter()
        .any(|g| conditions_structurally_equal(g, &arm.guard))
      {
        self.add_error(
          "Duplicate '#match' arm: this condition is identical to an earlier arm (unreachable code)",
          &arm.location,
        );
      }
      seen_guards.push(&arm.guard);
    }

    let mut taken = false;
    for arm in &ct_match.arms {
      match self.eval_const_condition(&arm.guard) {
        Some(true) => {
          for stmt in &arm.body {
            self.visit_stmt(stmt);
          }
          taken = true;
          break;
        }
        Some(false) => {}
        None => {
          self.report_ct_condition_error(&arm.guard);
          // Still analyze this arm to surface any additional errors.
          for stmt in &arm.body {
            self.visit_stmt(stmt);
          }
          taken = true;
          break;
        }
      }
    }
    if !taken {
      for stmt in &ct_match.else_arm {
        self.visit_stmt(stmt);
      }
    }
  }

  /// Analyze a compile-time switch statement (literal value dispatch).
  fn visit_ct_switch(&mut self, ct_switch: &CtSwitchStmt) {
    match self.eval_const_value(&ct_switch.value) {
      Some(value) => {
        // Validate all case values: reject unevaluable and duplicate cases.
        let mut seen: std::collections::HashSet<ConstValue> = std::collections::HashSet::new();
        for case in &ct_switch.cases {
          match self.eval_const_value(&case.value) {
            Some(case_value) => {
              if !seen.insert(case_value.clone()) {
                self.errors.push(SemanticError::new(
                  format!("Duplicate case value in '#switch': {:?}", case_value),
                  case.location.clone(),
                ));
              }
            }
            None => {
              self.errors.push(SemanticError::new(
                "Compile-time switch case value must be a compile-time constant \
                 (bool, int, or str)."
                  .to_string(),
                case.location.clone(),
              ));
            }
          }
        }

        // Find the first matching case and analyze only its body (dead cases
        // are not type-checked).
        let mut matched = false;
        for case in &ct_switch.cases {
          if let Some(case_value) = self.eval_const_value(&case.value)
            && case_value == value
          {
            for stmt in &case.body {
              self.visit_stmt(stmt);
            }
            matched = true;
            break;
          }
        }
        if !matched {
          for stmt in &ct_switch.default_case {
            self.visit_stmt(stmt);
          }
        }
      }
      None => {
        self.errors.push(SemanticError::new(
          "Compile-time switch value must be a compile-time constant \
           (bool, int, or str)."
            .to_string(),
          ct_switch.location.clone(),
        ));
        // Still analyze all cases to surface any additional errors.
        for case in &ct_switch.cases {
          for stmt in &case.body {
            self.visit_stmt(stmt);
          }
        }
        for stmt in &ct_switch.default_case {
          self.visit_stmt(stmt);
        }
      }
    }
  }

  /// Doc comment (no semantic analysis needed).
  fn visit_doc(&mut self, _doc: &DocStmt) {}

  /// Code comment (no semantic analysis needed).
  fn visit_comment(&mut self, _comment: &CommentStmt) {}

  /// Track when a `T?` variable is checked with `has value`.
  fn visit_has_value(&mut self, expr: &Expr) {
    self.visit_expr(expr);
    self.record_optional_check(expr);
  }

  /// Track when a `T?` variable is checked with `has no value`.
  fn visit_has_no_value(&mut self, expr: &Expr) {
    self.visit_expr(expr);
    self.record_optional_check(expr);
  }

  /// Try-propagate expression: `expr?`.
  fn visit_try_propagate(&mut self, expr: &Expr) {
    self.visit_expr(expr);
    let operand_type = self.expr_type(expr);
    if !is_optional_owning_type(&operand_type) && operand_type != "unknown" {
      self.add_error(
        format!(
          "`?` operator requires an optional type (T?), got: {}",
          operand_type
        ),
        &self.expr_location(expr),
      );
      return;
    }
    // Check that propagation is valid: must be inside a function returning T? or at top level
    let is_top_level = self.symbols.current_scope() == &VarScope::Global;
    let in_optional_fn = self
      .current_return_type
      .as_ref()
      .map(|t| is_optional_owning_type(t))
      .unwrap_or(false);
    if !is_top_level && !in_optional_fn {
      self.add_error(
        "`?` operator can only be used in a function that returns T? or at the top level"
          .to_string(),
        &self.expr_location(expr),
      );
    }
  }

  /// Analyze both operands of binary operation.
  /// Note: Unit checking is done via expr_unit() called from visit_var_def, visit_return, etc.
  fn visit_binary(&mut self, bin: &BinaryExpr) {
    self.visit_expr(&bin.left);
    self.visit_expr(&bin.right);
    self.check_binary_operand_types(bin);

    // `o == nothing` / `o != nothing` is a presence check, so it satisfies the
    // unchecked-optional warning just like `has value` / `has no value`.
    if matches!(bin.operator, BinaryOp::Eq | BinaryOp::NotEq) {
      if is_nothing_expression(&bin.left) {
        self.record_optional_check(&bin.right);
      } else if is_nothing_expression(&bin.right) {
        self.record_optional_check(&bin.left);
      }
    }

    // Division-by-zero guard check. An array divisor is checked element by
    // element at run time (each element's scalar operation carries its own zero
    // check, LDP-0003 §3.7), so the scalar "is the whole divisor provably
    // non-zero" heuristic does not apply to an array operand.
    let array_operand = TypeInference::dynamic_array_rank(&self.expr_type(&bin.left)).is_some()
      || TypeInference::dynamic_array_rank(&self.expr_type(&bin.right)).is_some();
    if !array_operand
      && matches!(bin.operator, BinaryOp::Div | BinaryOp::Mod)
      && !self.is_guarded_nonzero(&bin.right)
    {
      let op_name = if matches!(bin.operator, BinaryOp::Div) {
        "division"
      } else {
        "modulo"
      };
      self.add_warning(
        format!(
          "potential {} by zero: divisor '{}' is not provably non-zero. \
           Consider adding a guard such as `when {} != 0` (or a `match` arm guard).\n           note: only structurally identical expressions in surrounding guard conditions are checked.",
          op_name,
          ExpressionAnalyzer::expr_to_string(&bin.right),
          ExpressionAnalyzer::expr_to_string(&bin.right)
        ),
        &bin.location,
      );
    }
  }

  /// Analyze unary operation operand.
  /// Note: Unit checking is done via expr_unit() called from visit_var_def, visit_return, etc.
  fn visit_unary(&mut self, un: &UnaryExpr) {
    // Validate UnsafeBitcast: Due to Pratt parser precedence, the AST structure for
    // `unsafe value at p unsafe bitcast` is: UnsafeValueAt(UnsafeBitcast(Identifier))
    // So when we visit UnsafeBitcast, it should be inside an UnsafeValueAt (handled by the parent).
    // We just need to check that UnsafeBitcast's operand is an identifier (the pointer).
    if matches!(un.operator, UnaryOp::UnsafeBitcast) {
      match &*un.operand {
        Expr::Identifier(_) | Expr::MemberAccess(_) => {
          // Valid: `unsafe bitcast` applied to a pointer identifier or struct field access.
          // Member access like `mode.ptr` is a common FFI pattern for accessing
          // pointer fields on structs returned from C functions.
          self.visit_expr(&un.operand);
        }
        Expr::Conversion(conv) => {
          // New: `unsafe bitcast expr as T` — explicit numeric bit reinterpretation.
          // The `as T` supplies the target type; `unsafe bitcast` turns it into a
          // bitcast instead of a value conversion. We must NOT recurse through
          // `visit_conversion`, which would reject a lossy signed↔unsigned
          // conversion — `unsafe bitcast` is the explicit opt-in for that.
          self.visit_unsafe_bitcast_conversion(conv, &un.location);
        }
        _ => {
          self.add_error(
            "`unsafe bitcast` must be applied to a pointer variable in `value at ptr unsafe bitcast` pattern, or to a conversion `unsafe bitcast expr as T`".to_string(),
            &un.location,
          );
          self.visit_expr(&un.operand);
        }
      }
    } else if matches!(un.operator, UnaryOp::UnsafeValueAt) {
      // Use-after-free: dereferencing a pointer that was already released.
      if let Some(name) = Self::pointer_identifier_name(&un.operand)
        && self.flow.explicitly_released.contains(name)
      {
        self.add_warning(
          format!(
            "`value at {}` used after `release {}` (use-after-free)",
            name, name
          ),
          &un.location,
        );
      }
      // Check if this is a `value at (unsafe bitcast p)` pattern - validate that unsafe bitcast is used correctly
      if let Expr::Unary(inner) = &*un.operand
        && matches!(inner.operator, UnaryOp::UnsafeBitcast)
      {
        // This is the `unsafe value at p unsafe bitcast` pattern (AST: UnsafeValueAt -> UnsafeBitcast -> Identifier)
        // Validate bit-width and units, inferring target type from expression context.
        let value_at_expr = Expr::Unary(un.clone());
        let target_type = self.expr_type(&value_at_expr);
        self.validate_unsafe_bitcast_compatibility(&target_type, &value_at_expr, &un.location);
        self.visit_expr(&un.operand);
        return;
      }
      // Regular `value at` without unsafe bitcast - operand must be a pointer type
      let operand_type = self.expr_type(&un.operand);
      if operand_type != "pointer" && operand_type != "unknown" {
        self.add_error(
          format!(
            "`unsafe value at` requires a raw `pointer`, got '{operand_type}' (LDP-0013 \
             §3.1.4)"
          ),
          &un.location,
        );
      }
      self.visit_expr(&un.operand);
    } else if matches!(un.operator, UnaryOp::ValueAt) {
      // Safe `value at r` reads the target of a reference (LDP-0012 §3.3.5,
      // LDP-0013 §3.1.4). A raw pointer requires the `unsafe` form.
      self.visit_expr(&un.operand);
      let operand_type = self.expr_type(&un.operand);
      if operand_type != "unknown" && !Self::is_reference_typed_str(&operand_type) {
        self.add_error(
          format!(
            "safe `value at` requires a reference, got '{operand_type}'; use `unsafe value at` \
             for a raw pointer (LDP-0012 §3.3.5)"
          ),
          &un.location,
        );
      }
    } else if matches!(un.operator, UnaryOp::PointerTo) {
      if let Some(records) = self.function_operand_records(un) {
        let operand_name = match un.operand.as_ref() {
          Expr::Identifier(ident) => ident.name().to_string(),
          _ => String::new(),
        };
        self.mark_symbol_used(&operand_name);
        let context = self.current_assignment_type.clone();
        if records.len() == 1 {
          self
            .symbols
            .record_pointer_resolution(&un.location, &records[0].qualified_name);
        } else if let Some(ctx) = context.as_deref().filter(|c| is_function_type_str(c)) {
          let matching = Self::matching_function_records(&records, ctx);
          match matching.as_slice() {
            [record] => self
              .symbols
              .record_pointer_resolution(&un.location, &record.qualified_name),
            [] => self.add_error(
              format!(
                "No overload of '{}' matches function type '{}'; candidates: {}",
                operand_name,
                ctx,
                Self::candidate_signatures(&records)
              ),
              &un.location,
            ),
            _ => self.add_error(
              format!(
                "Ambiguous function pointer to overloaded '{}' for type '{}'; candidates: {}",
                operand_name,
                ctx,
                Self::candidate_signatures(&records)
              ),
              &un.location,
            ),
          }
        } else {
          self.add_error(
            format!(
              "overloaded function '{}' requires an explicit function pointer type annotation \
               (`var cb as fn (...) returns ... = pointer to {}`); candidates: {}",
              operand_name,
              operand_name,
              Self::candidate_signatures(&records)
            ),
            &un.location,
          );
        }
      } else {
        // Pointer-to operator: creates a pointer from an lvalue
        // Any expression can be made into a pointer (though const values are tricky)
        //
        // Taking a variable's address makes it mutable through that pointer, so it
        // can no longer be treated as a compile-time constant for div-zero analysis.
        if let Some(name) = lvalue_root_name(&un.operand) {
          self.symbols.mark_variable_shared(&name);
          self.block_stack_lowering(&name);
          // Writes through the pointer mutate the origin, so it is no longer a
          // compile-time constant seed (LDP-0003 §2.1.6).
          self.mutated_array_globals.insert(name);
        }
        self.visit_expr(&un.operand);
      }
    } else if matches!(un.operator, UnaryOp::RefTo) {
      // `ref to x`: an explicit reference from addressable stored storage, or a
      // pure static text/binary literal (LDP-0012 §3.2, LDP-0013 §3.1.4).
      self.visit_expr(&un.operand);
      let literal_type = Self::static_literal_reference_type(&un.operand);
      let inline_field = self.is_inline_field_access(&un.operand);
      let operand_type = self.expr_type(&un.operand);
      let reads_readonly = self.expr_reads_through_readonly_reference(&un.operand);

      if inline_field {
        // An `inline` field already reads as a reference over its own bytes, so
        // `ref to s.values` is the explicit spelling of that same reference —
        // it is not `ref of ref` (LDP-0003 §3.2.3). The addressed object must
        // itself be stored.
        let stored = match un.operand.as_ref() {
          Expr::MemberAccess(access) => Self::is_stored_place(&access.object),
          Expr::Grouped(inner) => match inner.as_ref() {
            Expr::MemberAccess(access) => Self::is_stored_place(&access.object),
            _ => false,
          },
          _ => false,
        };
        if !stored {
          self.add_error(
            "`ref to` requires an addressable stored value; a temporary cannot be \
             referenced (LDP-0013 §3.1.4)",
            &un.location,
          );
        }
      } else if Self::is_reference_typed_str(&operand_type) {
        self.add_error(
          "a reference cannot point at another reference (`ref of ref of T` is not \
           allowed in Lale 1.0.0, LDP-0013 §3.1.4)",
          &un.location,
        );
      } else if literal_type.is_some() {
        // A pure text/binary literal has static storage and yields a readonly
        // reference; runtime-composed or interpolated strings are not static.
      } else if (matches!(&*un.operand, Expr::Binary(_))
        || matches!(&*un.operand, Expr::StringLiteral(_)))
        && matches!(self.expr_type(&un.operand).as_str(), "text" | "binary")
      {
        self.add_error(
          "`ref to` requires a pure static literal or an addressable stored value; \
           a runtime-composed text/binary value is a temporary (LDP-0013 §3.1.4)",
          &un.location,
        );
      } else if !self.is_referenceable_storage(&un.operand) {
        self.add_error(
          "`ref to` requires an addressable stored value; a temporary cannot be \
           referenced (LDP-0013 §3.1.4)",
          &un.location,
        );
      }

      if literal_type.is_none() && reads_readonly {
        self.add_error(
          "cannot take a writable reference through a `readonly` reference; the holder \
           only grants read access (LDP-0013 §3.1.4)",
          &un.location,
        );
      }

      let count_carrying = self.ref_to_origin_is_count_carrying(&un.operand);
      if count_carrying {
        // A count-carrying reference to long-lived storage must be provably
        // stable across the whole module; checked after the module is visited.
        self.record_shared_borrow(&un.operand, &un.location);
      }
      // Storage references may point at any global or imported variable, but
      // writes through (or taking) a reference still affects constant-fold
      // eligibility for the origin root.
      if literal_type.is_none() {
        let root = StoragePath::of_expr(&un.operand)
          .map(|path| self.canonicalize_storage_path(&path).root)
          .or_else(|| lvalue_root_name(&un.operand));
        if let Some(root) = root {
          self.block_stack_lowering(&root);
          // Taking a reference exposes the origin's storage to a writable
          // reference value, so the compiler can no longer treat it as a
          // compile-time constant (LDP-0003 §2.1.6, ARCHITECTURE §4.5.7a).
          // Clear the value without setting `is_shared`: that flag is reserved
          // for address-taken/export/import exposure, which count-carrying
          // references use for borrow eligibility (ARCHITECTURE §4.5.5).
          self.symbols.update_variable_const_value(&root, None);
          self.symbols.mark_variable_reassigned(&root);
          self.mutated_array_globals.insert(root);
        }
      }
    } else if matches!(un.operator, UnaryOp::CopyOf) {
      // `copy of x`: an owning deep copy from an owning value or a reference
      // (LDP-0012 §3.2.5, LDP-0013 §3.1.4).
      self.visit_expr(&un.operand);
      let operand_type = self.expr_type(&un.operand);
      if let Some(wrapper) = parse_reference_wrapper(&operand_type)
        && wrapper.kind == ReferenceWrapperKind::View
      {
        self.add_error(
          "`copy of` cannot materialise a view; views are deferred (LDP-0013 §3.5.4)",
          &un.location,
        );
      } else if operand_type == "nothing" {
        self.add_error(
          "`copy of nothing` has no owned value to copy (LDP-0013 §3.1.4)",
          &un.location,
        );
      }
    } else if matches!(un.operator, UnaryOp::ValueOf) {
      // `value of expr`: unwraps an owning optional type (T?). A key-in read
      // yields an optional value even when that value is a lexicon spelling
      // (`lexicon of text to V?` is not an optional lexicon unless it came from
      // the read).
      let operand_type = self.expr_type(&un.operand);
      if !is_optional_owning_type(&operand_type)
        && !is_key_in_expression(&un.operand)
        && operand_type != "unknown"
      {
        self.add_error(
          format!(
            "`value of` requires an optional type (T?), got: {}",
            operand_type
          ),
          &un.location,
        );
      }
      // Warn if `value of` is used on a T? variable without a visible
      // `has value` / `has no value` check in the same scope.
      self.check_unguarded_value_of(&un.operand, &un.location);
      self.visit_expr(&un.operand);
    } else if matches!(
      un.operator,
      UnaryOp::TypeOf | UnaryOp::SizeOf | UnaryOp::UnitOf
    ) {
      // Query operators: valid on any expression. A dynamic-array operand may
      // be an rvalue now: code generation materialises its descriptor and
      // releases it at the end of the statement (LDP-0003 §3.1.2).
      self.visit_expr(&un.operand);
      if un.operator == UnaryOp::SizeOf {
        // `size of` measures a *typed* value. An array literal has no element
        // type, and a bare numeric literal has no numeric type, so there is no
        // size to compute — the same defect `write` and `debug` already reject
        // for an untyped array literal (LDP-0003 Z1.02). Code generation would
        // otherwise fall back to a meaningless default.
        if !self.reject_array_literal_operand(&un.operand, &un.location, "size of") {
          let operand_type = self.expr_type(&un.operand);
          if operand_type == "unknown" {
            self.add_error(
              "`size of` needs a typed operand: this expression has no type of its own. \
               Use an explicit conversion (for example `1 as i32`) or bind the value to a \
               declared variable first"
                .to_string(),
              &un.location,
            );
          }
        }
      }
      if un.operator == UnaryOp::UnitOf {
        // Fold the unit while the array-shape table is available: `determinant`
        // raises the element unit to the square extent (LDP-0003 §3.7), and IR
        // generation has no shape table (T-046). A variable keeps its recorded
        // unit text — that is what `#unit of` has always reported, including the
        // `1` a cancelled ratio carries — and every other expression folds
        // through `UnitComputer`. A unitless or unknown operand yields the empty
        // text.
        let recorded = match &*un.operand {
          Expr::Identifier(id) => {
            let symbol = match self.symbols.lookup_var_symbol(id.name()) {
              Ok(symbol) => symbol,
              Err(error) => {
                self.add_error(
                  format!("internal symbol-table failure while folding `#unit of`: {error}"),
                  &un.location,
                );
                None
              }
            };
            symbol
              .and_then(|symbol| symbol.physical_unit.clone())
              .map(|unit| {
                // Output uses bare unit text (T-059): a declared unit stored as
                // `<m>` reports `m`; an inferred dimensionless unit reports `1`.
                let trimmed = unit.trim();
                if trimmed.is_empty() {
                  String::new()
                } else if let Some(inner) = trimmed.strip_prefix('<')
                  && let Some(bare) = inner.strip_suffix('>')
                {
                  bare.to_string()
                } else {
                  trimmed.to_string()
                }
              })
          }
          _ => None,
        };
        let text = match recorded {
          Some(text) => text,
          None => match self.expr_unit(&un.operand) {
            ExprUnit::Unit(unit) => unit.to_string(),
            ExprUnit::Unitless | ExprUnit::Unknown => String::new(),
          },
        };
        self.symbols.record_unit_of_fold(&un.location, text);
      }
    } else {
      // Other unary operators (Neg, Not, Invert, etc.)
      self.visit_expr(&un.operand);
      // A component-wise unary operation follows the scalar operator's rules
      // for the element type (LDP-0003 §3.7). The scalar path leaves many
      // invalid combinations to run time; the array rule reports them here
      // because the generated loop cannot see the element type.
      let operand_type = self.expr_type(&un.operand);
      // A lexicon supports no unary arithmetic, logical, or bitwise operator
      // (LDP-0005 §3.6); the scalar path would otherwise let it reach code
      // generation.
      if is_lexicon_type_str_through_reference(&operand_type) {
        let operator = match un.operator {
          UnaryOp::Neg => "negation (`-`)",
          UnaryOp::Not => "`not`",
          UnaryOp::Invert => "`invert`",
          _ => "this unary operator",
        };
        self.add_error(
          format!(
            "{operator} is not defined for a lexicon (LDP-0005 §3.6); a lexicon has no \
             arithmetic or logical operations"
          ),
          &un.location,
        );
      } else if Self::is_reference_typed_str(&operand_type) {
        let operator = match un.operator {
          UnaryOp::Neg => "negation (`-`)",
          UnaryOp::Not => "`not`",
          UnaryOp::Invert => "`invert`",
          _ => "this unary operator",
        };
        self.add_error(
          format!(
            "{operator} cannot be applied directly to a reference; use `value at r` to read \
             the target or `copy of r` for an owned value (LDP-0013 §3.1.4)"
          ),
          &un.location,
        );
      } else if let Some(element) = TypeInference::dynamic_array_element_type(&operand_type) {
        let supported = if TypeInference::dynamic_array_rank(element).is_some() {
          false
        } else {
          match un.operator {
            // Scalar negation is defined for signed integers and floats only:
            // an unsigned element has no negative representation (the runtime's
            // `Neg` rejects an unsigned operand).
            UnaryOp::Neg => {
              matches!(
                element,
                "i8" | "i16" | "i32" | "i64" | "f16" | "f32" | "f64"
              )
            }
            UnaryOp::Not => element == "bool",
            // `Bool` is excluded: the runtime's `BitNot` accepts integer
            // operands only, and `not` is the boolean spelling.
            UnaryOp::Invert => matches!(
              element,
              "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "byte"
            ),
            _ => false,
          }
        };
        if !supported {
          self.add_error(
            format!(
              "a component-wise unary operation needs an element type that supports it; \
               '{operand_type}' has element type '{element}' (LDP-0003 §3.7)"
            ),
            &un.location,
          );
        }
      }
    }
  }

  /// Analyze type conversion operand.
  ///
  /// Type conversion rules:
  /// 1. Units are preserved (not stripped)
  /// 2. Only widening numeric conversions allowed (e.g., i32→i64, f32→f64)
  /// 3. Narrowing conversions are rejected (e.g., f64→f32, i64→i32)
  /// 4. Incompatible type conversions are rejected (str↔numeric, bool↔numeric)
  /// 5. EXCEPTION: Numeric literals can convert to any numeric type if they fit in range
  fn visit_conversion(&mut self, conv: &ConversionExpr) {
    let root_allowed = std::mem::replace(&mut self.format_root_allowed, false);
    self.visit_expr(&conv.operand);
    // Check target type for backend restrictions
    self.visit_type_name(&conv.target_type);

    // Converting to a dynamic array would have to produce an independent
    // descriptor and payload; that is the by-value copy defined by LDP-0003.
    if conv.target_type.array_element.is_some() {
      self.add_error(
        "conversions to a dynamic array type are not implemented yet (LDP-0003)",
        &conv.location,
      );
      return;
    }

    let target_type_str = TypeInference::type_name_to_string(&conv.target_type);

    // LDP-0014: format clause placement is checked before the conversion rules.
    if let Some(clause) = &conv.format {
      if conv.implicit_text {
        if let Expr::Conversion(inner) = conv.operand.as_ref()
          && inner.format.is_some()
        {
          self.add_error(
            "A second format clause on the same operand is not allowed; use `as text` or \
             parenthesise the formatted value explicitly"
              .to_string(),
            &clause.location,
          );
        }
        if !root_allowed {
          self.add_error(
            "A format clause without `as text` is only allowed on the top-level value of a \
             slot or of a `write`, `write inline`, or `debug` statement; add `as text` to \
             format an expression here"
              .to_string(),
            &clause.location,
          );
        }
      } else if target_type_str != "text" {
        self.add_error(
          format!(
            "A format clause is only allowed after `as text`; `as {target_type_str}` has a \
             different target type"
          ),
          &clause.location,
        );
      }
    }

    // LDP-0014: `as text` is a formatting conversion, not a numeric conversion.
    if target_type_str == "text" {
      let source_type = self.expr_type(&conv.operand);
      if source_type.is_empty() || source_type == "unknown" {
        self.add_error(
          format!(
            "Cannot convert '{}' to `text`: the expression has no concrete type. Give it \
             a type, for example `(value as i32) as text`.",
            ExpressionAnalyzer::expr_to_string(&conv.operand)
          ),
          &conv.location,
        );
      }
      // A raw pointer is only renderable by `debug`'s implicit formatting,
      // never by an explicit `as text` conversion, even inside `debug`.
      let allow_pointer = conv.implicit_text && self.debug_context;
      if let Some(clause) = &conv.format {
        self.validate_format_clause(clause, &source_type, &conv.location, allow_pointer);
      } else {
        self.check_format_source_type(&source_type, &conv.location);
      }
      return;
    }

    // SPECIAL CASE: integer literals with a known compile-time value
    // These can convert to any numeric type as long as the value fits in range.
    // This allows `1 as u8` to work without being rejected as "narrowing".
    // Float literals are excluded: converting a float to an integer type is a
    // narrowing that drops the fractional part (same rule as a float variable).
    if TypeChecker::is_numeric_valued(&conv.operand)
      && !TypeChecker::is_float_literal(&conv.operand)
      && let Some(int_value) = UnitAnalyzer::try_extract_int_value(&conv.operand)
    {
      // Check if target is an integer numeric type
      if let TypeCategory::Numeric(ref target_info) =
        TypeValidator::get_type_category(&target_type_str)
        && !target_info.is_float
        && let Some((min, max)) = TypeValidator::get_numeric_int_range(target_info)
      {
        let v = int_value as i128;
        if v < min || v > max {
          // Literal doesn't fit into target type
          self.add_error(
            format!(
              "Literal value {} is out of range for type '{}' (valid range: {}..{})",
              int_value, target_type_str, min, max
            ),
            &conv.location,
          );
        }
        // Value fits in range: allow conversion (bypass generic narrowing check)
        return;
      }

      // Check if this numeric literal is being converted to char — validate Unicode range
      if target_type_str == "char" {
        let v = int_value as u32;
        if v > 0x10FFFF {
          self.add_error(
            format!(
              "Literal value {} is out of range for type 'char' (valid Unicode: 0x00000000..0x10FFFF)",
              int_value
            ),
            &conv.location,
          );
        }
        return;
      }
    }

    // Fallback: generic conversion validation.
    // Integer literals infer their type from the target type for validation.
    // Float literals may infer to a *float* target (precision loss is by design)
    // but are validated as `f64` against an integer target so `x as i32` is
    // rejected (float → integer drops the fractional part).
    let source_type = if TypeChecker::is_float_literal(&conv.operand) {
      if matches!(target_type_str.as_str(), "f16" | "f32" | "f64") {
        target_type_str.clone()
      } else {
        "f64".to_string()
      }
    } else if matches!(
      &*conv.operand,
      Expr::IntLiteral(_) | Expr::UintLiteral(_) | Expr::HexLiteral(_)
    ) {
      // For integer literals in conversions, infer type from target if numeric or pointer.
      if matches!(
        TypeValidator::get_type_category(&target_type_str),
        TypeCategory::Numeric(_)
      ) || target_type_str == "pointer"
      {
        target_type_str.clone() // Infer literal type from target for validation
      } else {
        self.expr_type(&conv.operand)
      }
    } else {
      self.expr_type(&conv.operand)
    };

    TypeValidator::validate_type_conversion(
      &source_type,
      &target_type_str,
      &conv.location,
      &mut self.errors,
    );
  }

  /// Check if identifier is defined.
  /// Handles both unqualified names (add) and qualified paths (math -> lib -> add).
  /// If a qualified path is used, it must match exactly.
  /// If an unqualified name is used, it must be unambiguous across imported modules.
  fn visit_identifier(&mut self, id: &IdentifierExpr) {
    // `π` is a reserved built-in constant, not a user symbol. Skip the
    // definition/ambiguity checks that would otherwise flag it as undefined.
    if id.is_pi() {
      return;
    }

    let name = id.name();

    // A moved-from variable owns nothing: reading it would read freed storage.
    // The source is only a `return` of a local, so only the linear use after it
    // is reported here (LDP-0003 §3.1.2).
    if self.flow.moved.contains(name) {
      self.add_error(
        format!(
          "Variable '{name}' was moved by an earlier `return`, so it is moved-from here. \
           Reading it is a compile error; assign it a new value before using it \
           (design: LDP-0003 §3.1.2)"
        ),
        &id.location,
      );
    }

    // Check for post-branch access of arm-bound variables
    if self.branch_only_vars.contains_key(name) {
      self.add_error(
        format!(
          "Variable '{}' is only defined in some branches, so it is not definitely assigned here. \
           Define it in every branch with the same type and unit before using it afterwards.",
          name
        ),
        &id.location,
      );
      return;
    }

    if id.is_qualified() {
      // Qualified identifier: must exist with the exact module path
      // For now, just check that the unqualified name exists
      // Full module path checking will be implemented with extended symbol tables
      if !self.symbols.is_variable_defined(name) {
        // Check if this is a zero-argument function (e.g., enum variant via Shape -> Point)
        let zero_arg = match self.symbols.lookup_function_record(name) {
          Ok(record) => record.is_some_and(|record| record.parameters.is_empty()),
          Err(e) => ice!(
            "visit_identifier: lookup_function_record('{}') failed: {}",
            name,
            e
          ),
        } || self
          .symbols
          .lookup_function(name)
          .is_some_and(|info| info.parameters.is_empty());
        if !zero_arg {
          self.add_error(
            format!("Symbol '{}' not found", id.full_path()),
            &id.location,
          );
        }
      } else {
        self.mark_symbol_used(name);
        let symbol_location = self
          .symbols
          .lookup_var_symbol(name)
          .unwrap_or_else(|e| {
            ice!(
              "visit_identifier: lookup_var_symbol('{}') failed: {}",
              name,
              e
            )
          })
          .map(|s| s.source_location.clone());
        if let Some(location) = symbol_location {
          self.mark_symbol_location_used(&location);
        }
      }
    } else {
      // Unqualified identifier: check for ambiguity
      if !self.symbols.is_variable_defined(name) {
        // Check if this is a zero-argument function (e.g., enum variant constructor
        // or a suite function referenced as an identifier).
        let resolved = self.resolve_fn_name(name);
        let zero_arg = match self.symbols.lookup_function_record(&resolved) {
          Ok(record) => record.is_some_and(|record| record.parameters.is_empty()),
          Err(e) => ice!(
            "visit_identifier: lookup_function_record('{}') failed: {}",
            resolved,
            e
          ),
        } || self
          .symbols
          .lookup_function(&resolved)
          .is_some_and(|info| info.parameters.is_empty());
        if !zero_arg {
          self.add_error(format!("Undefined variable '{}'", name), &id.location);
        }
      } else {
        // Check for ambiguity - if multiple modules provide the same symbol,
        // require the user to use a qualified path.
        let all_symbols = self
          .symbols
          .lookup_all_var_symbols(name)
          .unwrap_or_else(|e| {
            ice!(
              "visit_identifier: lookup_all_var_symbols('{}') failed: {}",
              name,
              e
            )
          });

        // Filter to only imported symbols from different modules
        let mut imported_modules = std::collections::HashSet::new();
        for symbol in &all_symbols {
          if symbol.linkage == Linkage::Import && !symbol.module_path.is_empty() {
            imported_modules.insert(symbol.module_path.clone());
          }
        }

        if imported_modules.len() > 1 {
          let module_list = imported_modules
            .iter()
            .map(|m| format!("'{}'", m))
            .collect::<Vec<_>>()
            .join(", ");
          self.add_error(
            format!(
              "Ambiguous symbol '{}': imported from multiple modules ({}). Use qualified path (e.g., 'module.{}')",
              name, module_list, name
            ),
            &id.location,
          );
        } else {
          self.mark_symbol_used(name);

          // Also try to mark the specific definition location if we can find it
          let symbol_location = self
            .symbols
            .lookup_var_symbol(name)
            .unwrap_or_else(|e| {
              ice!(
                "visit_identifier: lookup_var_symbol('{}') failed: {}",
                name,
                e
              )
            })
            .map(|s| s.source_location.clone());
          if let Some(location) = symbol_location {
            self.mark_symbol_location_used(&location);
          }
        }
      }
    }
  }

  /// Numeric literals require no semantic analysis.
  fn visit_int_literal(&mut self, _lit: &IntLiteral) {}
  fn visit_uint_literal(&mut self, _lit: &UintLiteral) {}
  fn visit_float_literal(&mut self, _lit: &FloatLiteral) {}
  fn visit_hex_literal(&mut self, _lit: &HexLiteral) {}

  fn visit_binary_literal(&mut self, _lit: &BinaryLiteral) {}
  fn visit_char_literal(&mut self, _lit: &CharLiteral) {}
  fn visit_bool_literal(&mut self, _lit: &BoolLiteral) {}

  /// Analyze expressions inside string embedded values.
  fn visit_string_literal(&mut self, lit: &StringLiteral) {
    let has_embedded = lit
      .parts
      .iter()
      .any(|part| matches!(part, StringPart::EmbeddedValue(_)));
    if self.in_slot && has_embedded {
      self.add_error(
        "Nested slots are not allowed: a text literal inside a slot cannot contain its \
         own embedded values"
          .to_string(),
        &lit.location,
      );
    }
    for part in &lit.parts {
      if let StringPart::EmbeddedValue(expr) = part {
        let prev_root = self.format_root_allowed;
        let prev_in_slot = self.in_slot;
        self.format_root_allowed = true;
        self.in_slot = true;
        self.visit_expr(expr);
        self.format_root_allowed = prev_root;
        self.in_slot = prev_in_slot;
        self.reject_rvalue_dynamic_array_operand(expr, "interpolating");
        let ty = self.expr_type(expr);
        if ty != "unknown"
          && ty != "nothing"
          && self.format_leaves(&ty).contains(&FormatLeaf::Pointer)
          && !self.debug_context
        {
          self.add_pointer_debug_hint(&lit.location);
        }
      }
    }
  }

  /// Analyze all array elements.
  fn visit_array_literal(&mut self, lit: &ArrayLiteral) {
    let element_context = self
      .current_assignment_type
      .as_deref()
      .and_then(TypeInference::dynamic_array_element_type)
      .filter(|element| is_function_type_str(element))
      .map(str::to_string);
    for elem in &lit.elements {
      let old_context = self.current_assignment_type.take();
      if let Some(context) = &element_context {
        self.current_assignment_type = Some(context.clone());
      }
      self.visit_expr(elem);
      self.current_assignment_type = old_context;
    }
    if let Some(fill) = &lit.fill {
      self.visit_expr(fill);
    }
    if let Some(count) = &lit.fill_count {
      self.visit_expr(count);
    }
  }

  /// Analyze a lexicon literal: entries evaluate in source order (key, then
  /// value), and every compiler-resolvable duplicate key is rejected
  /// (LDP-0005 §2, §3.3, criterion 1).
  fn visit_lexicon_literal(&mut self, lit: &LexiconLiteral) {
    let expected_value = self
      .current_assignment_type
      .as_deref()
      .and_then(lexicon_type_parts)
      .map(|(_, value)| value.to_string());
    // Every entry carries the lexicon's unit, not only the first (LDP-0005 §2,
    // criterion 20). The declared/context unit is the only authority: a
    // unit-bearing entry is rejected when the lexicon value type is unitless or
    // carries a different unit; unitless entries adopt the declared unit.
    let reference_unit = match &self.current_assignment_unit {
      Some(unit) => unit.clone(),
      None => ExprUnit::Unitless,
    };
    let mut seen_keys: Vec<String> = Vec::new();
    for entry in lit.entries.iter() {
      self.visit_expr(&entry.key);
      // Visit the value with this lexicon's value type as the assignment
      // context, so a nested literal (a lexicon of lexicons) checks its entries
      // against its own type rather than the enclosing declaration's.
      let old_context = self.current_assignment_type.take();
      if let Some(expected) = &expected_value {
        self.current_assignment_type = Some(expected.clone());
      }
      self.visit_expr(&entry.value);
      self.current_assignment_type = old_context;

      let key_type = self.expr_type(&entry.key);
      if key_type != "text" && key_type != "unknown" {
        self.add_error(
          format!("a lexicon key must be `text`, got '{key_type}'"),
          &entry.location,
        );
      }

      if let Some(expected) = &expected_value
        && !matches!(entry.value, Expr::NothingExpr)
      {
        let actual = self.expr_type_with_context(&entry.value, Some(expected));
        if actual != "unknown"
          && actual != "nothing"
          && !TypeInference::types_compatible(expected, &actual)
        {
          self.add_error(
            format!(
              "lexicon value type mismatch: expected '{expected}' but literal entry has \
               '{actual}'"
            ),
            &entry.location,
          );
        }
      }

      let entry_unit = self.expr_unit(&entry.value);
      // A unitless (bare literal) or unknown entry is accepted and adopts the
      // lexicon's declared unit. A unit-bearing entry must match that declared
      // unit; when the lexicon value type is unitless it is a compile-time error.
      if matches!(entry_unit, ExprUnit::Unit(_))
        && !ExprUnit::same_unit(&reference_unit, &entry_unit)
      {
        self.add_error(
          format!(
            "Unit mismatch in lexicon literal entry: entry has {} but the lexicon value \
             unit is {}. A lexicon has one value type, so all entries share the same unit. \
             Declare the unit on the lexicon value type (`lexicon of text to T in <...>`) so \
             every entry carries it, or remove the unit from this entry. For entries that \
             genuinely need different units, define a new `type` with one field per quantity.",
            entry_unit.display(),
            reference_unit.display()
          ),
          &entry.location,
        );
      }

      if let Some(text) = self.constant_text_expression(&entry.key) {
        if seen_keys.contains(&text) {
          self.add_error(
            format!("duplicate lexicon key '{text}' in literal"),
            &entry.location,
          );
        } else {
          seen_keys.push(text);
        }
      }
    }
  }

  /// Analyze a key-first lexicon lookup (`key in lex`).
  fn visit_key_in(&mut self, key_in: &KeyInExpr) {
    // Receiver-first evaluation order (LDP-0005 §2.2.1).
    self.visit_expr(&key_in.container);
    self.visit_expr(&key_in.key);

    let container_type = self.expr_type(&key_in.container);
    if !is_lexicon_type_str_through_reference(&container_type) && container_type != "unknown" {
      self.add_error(
        format!("`in` requires a lexicon receiver, got '{container_type}'"),
        &key_in.location,
      );
    }

    let key_type = self.expr_type(&key_in.key);
    if key_type != "text" && key_type != "unknown" {
      self.add_error(
        format!("a lexicon key must be `text`, got '{key_type}'"),
        &key_in.location,
      );
    }
  }

  /// Analyze the membership suffix (`expr exists`).
  fn visit_exists(&mut self, expr: &Expr) {
    self.visit_expr(expr);
  }

  /// Analyze an indirect call statement: `call cb(args)`.
  fn visit_indirect_call_stmt(&mut self, call: &IndirectCall) {
    self.visit_indirect_call(call);
  }

  /// Analyze an indirect call expression: `call cb(args)`.
  fn visit_indirect_call_expr(&mut self, call: &IndirectCall) {
    self.visit_indirect_call(call);
  }

  /// Analyze function call arguments and check parameter units.
  fn visit_fn_call_expr(&mut self, fn_call: &FnCall) {
    // A user call may mutate a lexicon through a `ref` parameter or a global,
    // so a non-emptiness proof cannot survive it (criterion 30).
    if !self.is_value_constructor(fn_call) {
      self.flow.nonempty_lexicons.clear();
    }
    // 'main' and '_start' are entry points and cannot be called by user code
    if let Some(fn_name) = fn_call.target.node.last() {
      match fn_name.as_str() {
        "main" | "_start" => {
          self.add_error(
            format!("'{}' is the entry point and cannot be called by user code. It is invoked by the runtime automatically.", fn_name),
            &fn_call.location,
          );
        }
        "text" => {
          // Built-in text constructor must have exactly 3 arguments (pointer, bytes, chars)
          if fn_call.arguments.len() != 3 {
            self.add_error(
              format!(
                "Built-in text() constructor expects 3 arguments (pointer, bytes, chars) but got {}",
                fn_call.arguments.len()
              ),
              &fn_call.location,
            );
          }
        }
        "binary" => {
          // Built-in binary constructor must have exactly 2 arguments (pointer, bytes)
          if fn_call.arguments.len() != 2 {
            self.add_error(
              format!(
                "Built-in binary() constructor expects 2 arguments (pointer, bytes) but got {}",
                fn_call.arguments.len()
              ),
              &fn_call.location,
            );
          }
        }
        "transpose" => {
          // A built-in array operation (LDP-0003 §3.7): one rank-2 operand.
          if fn_call.arguments.len() != 1 {
            self.add_error(
              format!(
                "transpose expects 1 argument (a 2D array) but got {}",
                fn_call.arguments.len()
              ),
              &fn_call.location,
            );
          } else {
            let argument_type = self.expr_type(&fn_call.arguments[0]);
            match TypeInference::dynamic_array_rank(&argument_type) {
              Some(2) => {}
              Some(rank) => {
                // A bare nested literal gets the jagged rank-1 spelling, so the fix is
                // to give it the rectangular type first (LDP-0003 §3.7).
                let hint = if rank == 1 && argument_type.starts_with("array of array of") {
                  ". Bind the nested literal to a 2D array variable first, e.g. \
                   `var m as 2D array of i32 = [[1, 2], [3, 4]]`"
                } else {
                  ""
                };
                self.add_error(
                  format!(
                    "transpose requires a 2D array; '{argument_type}' has rank {rank}{hint} \
                     (LDP-0003 §3.7)"
                  ),
                  &fn_call.location,
                );
              }
              None => self.add_error(
                format!(
                  "transpose requires a 2D array; got '{argument_type}'. Bind an untyped \
                   literal to a 2D array variable first (LDP-0003 §3.7)"
                ),
                &fn_call.location,
              ),
            }
          }
        }
        "abs" if self.is_builtin_abs() => self.validate_builtin_abs_call(fn_call),
        "determinant" | "inverse" => {
          // Built-in array operations (LDP-0003 §3.7): one square rank-2
          // matrix with floating-point elements.
          let operation = fn_name.as_str();
          if fn_call.arguments.len() != 1 {
            self.add_error(
              format!(
                "{operation} expects 1 argument (a square 2D array) but got {}",
                fn_call.arguments.len()
              ),
              &fn_call.location,
            );
          } else {
            let argument = &fn_call.arguments[0];
            let argument_type = self.expr_type(argument);
            match TypeInference::dynamic_array_rank(&argument_type) {
              Some(2) => {
                // A rank-2 spelling always carries an element type; only a
                // non-dynamic spelling returns `None`.
                let element = match TypeInference::dynamic_array_element_type(&argument_type) {
                  Some(element) => element,
                  None => ice!(
                    "rank-2 array type '{argument_type}' has no element type — \
                     split_dynamic_array is inconsistent"
                  ),
                };
                if !matches!(element, "f16" | "f32" | "f64") {
                  self.add_error(
                    format!(
                      "{operation} requires a floating-point element type; '{argument_type}' \
                       has elements of type '{element}'. Lale performs no implicit numeric \
                       conversion (LDP-0003 §3.7)"
                    ),
                    &fn_call.location,
                  );
                } else {
                  if let Some(shape) = self.static_array_shape(argument)
                    && shape.len() == 2
                    && shape[0] != shape[1]
                  {
                    self.add_error(
                      format!(
                        "{operation} requires a square matrix; '{argument_type}' is {} \
                         (LDP-0003 §3.7)",
                        render_shape(&shape)
                      ),
                      &fn_call.location,
                    );
                  }
                  if operation == "determinant" {
                    self.check_determinant_unit_rule(argument, &argument_type, &fn_call.location);
                  }
                }
              }
              Some(_rank) if Self::is_array_literal_expr(argument) => self.add_error(
                format!(
                  "{operation} requires a 2D array; got '{argument_type}'. Bind an untyped \
                   literal to a 2D array variable first (LDP-0003 §3.7)"
                ),
                &fn_call.location,
              ),
              Some(rank) => self.add_error(
                format!(
                  "{operation} requires a 2D array; '{argument_type}' has rank {rank} \
                   (LDP-0003 §3.7)"
                ),
                &fn_call.location,
              ),
              None => self.add_error(
                format!(
                  "{operation} requires a 2D array; got '{argument_type}'. Bind an untyped \
                   literal to a 2D array variable first (LDP-0003 §3.7)"
                ),
                &fn_call.location,
              ),
            }
          }
        }
        _ => {}
      }
    }

    self.visit_fn_call_arguments(fn_call);
    self.check_fn_call_param_units(fn_call);
    self.check_inline_field_constructor_args(fn_call);
    self.record_call_reference_replacements(fn_call);
    self.check_traversal_call(fn_call);
    self.check_receiver_freeze_call(fn_call);

    // Validate module-qualified calls (`math.double`): the first path segment must
    // be a module that exports the function. Enum-variant access (`Shape.Point`)
    // is excluded — its first segment is a type, not a module.
    if fn_call.target.node.len() > 1 {
      let module_name = &fn_call.target.node[0];
      let fn_simple = &fn_call.target.node[1];
      if self.symbols.lookup_type(module_name).is_none()
        && self.module_export_type(module_name, fn_simple).is_none()
      {
        self.add_error(
          format!(
            "Symbol '{}' is not exported from module '{}'",
            fn_simple, module_name
          ),
          &fn_call.location,
        );
      }
    }

    // Mark function as used (resolving a suite function name if present).
    if let Some(fn_name) = fn_call.target.node.last() {
      let resolved = self.resolve_fn_name(fn_name);
      self.mark_symbol_used(&resolved);
    }
  }

  /// Analyze the object being accessed.
  fn visit_member_access(&mut self, acc: &MemberAccess) {
    // A `.` on a type name is enum-variant access (`Shape.Point`), not field
    // access. Resolve it directly; report an error if the member is not a
    // zero-argument variant of that type.
    if let Expr::Identifier(id) = &*acc.object {
      let name = id.name().to_string();
      if self.symbols.lookup_type(&name).is_some() {
        if self
          .enum_variant_access_type(&acc.object, &acc.member.node)
          .is_some()
        {
          // Valid zero-argument enum-variant access.
          return;
        }
        self.add_error(
          format!("Cannot access '{}' on type '{}'", acc.member.node, name),
          &acc.location,
        );
        return;
      }
    }

    // A `.` on a module name is module-qualified access (`math.e`).
    if self
      .module_member_access_type(&acc.object, &acc.member.node)
      .is_some()
    {
      self.mark_symbol_used(&acc.member.node);
      return;
    }

    // Normal field access on a value.
    self.visit_expr(&acc.object);

    // Check private field access for reads
    let object_type = self.expr_type(&acc.object);
    if reference_target_is_optional(&object_type) == Some(true) {
      self.add_error(
        format!(
          "cannot project field '{}' through an optional reference target; use `value at r` \
           to obtain the optional and unwrap it first (LDP-0013 §3.1.4)",
          acc.member.node
        ),
        &acc.location,
      );
      return;
    }
    // A reference reads through for its target's members (`r.bytes` on a
    // `ref of text`, `r.capacity` on a `ref of array of T`; LDP-0003 §3.1.4).
    let effective_type = Self::effective_type_through_reference(&object_type);
    let effective_type = effective_type.as_str();

    // Array introspection (LDP-0003 §2.1.3, §4.2.14). The rules live here, not
    // only in `expr_type_with_context`, because a `write` operand or a call
    // argument never asks for the member's type during analysis: without this
    // check the mistake reached code generation as an internal compiler error
    // or a runtime `ExtractField` failure. Both introspection members accept an
    // rvalue array: its descriptor is materialised and released at the end of
    // the statement (LDP-0003 §3.1.2).
    if is_lexicon_type_str(effective_type) {
      // A lexicon exposes exactly one property: `.elements`, read-only
      // (LDP-0005 §2.2, Count). Every other dot name is a compile-time error.
      if acc.member.node != "elements" {
        self.add_error(
          format!(
            "Lexicon type '{effective_type}' has no member '{}'; a lexicon exposes only \
             the read-only '.elements' property",
            acc.member.node
          ),
          &acc.location,
        );
      }
      return;
    }

    if is_array_type_str(effective_type) {
      match acc.member.node.as_str() {
        "elements" | "dimensions" | "rank" => {}
        // `.ptr` hands out the payload's address, so a write through it can
        // change the value; the array is no longer a constant seed
        // (LDP-0003 §2.1.6).
        "ptr" => {
          if let Some(root) = lvalue_root_name(&acc.object) {
            self.block_stack_lowering(&root);
            // A write through the payload pointer changes the value, so the
            // declared initialiser is not the value at every use.
            self.symbols.mark_variable_reassigned(&root);
            self.mutated_array_globals.insert(root);
          }
        }
        "capacity" if TypeInference::dynamic_array_rank(effective_type) == Some(1) => {}
        "capacity" => self.add_error(
          format!(
            "'.capacity' is only defined on a rank-1 array; '{effective_type}' is \
             rectangular and has no spare capacity (LDP-0003 §2.1.3)"
          ),
          &acc.location,
        ),
        other => self.add_error(
          format!(
            "Array type '{effective_type}' has no member '{other}'; arrays expose \
             '.elements', '.dimensions', '.rank', '.ptr', and (rank 1) '.capacity'"
          ),
          &acc.location,
        ),
      }
      return;
    }

    // The array properties are type-directed: `.elements` and `.dimensions`
    // are properties of an array, not reserved words. A user type may declare
    // a field of either name, and ordinary member access resolves it
    // (LDP-0003 §2.1.11, "no reserved words"). `rank`, `capacity`, and `ptr`
    // are likewise ordinary field names; only an undeclared one is a property
    // misuse.
    if !matches!(effective_type, "" | "unknown") {
      let member = acc.member.node.as_str();
      let declared = match effective_type {
        "text" => matches!(member, "ptr" | "bytes" | "chars"),
        "binary" => matches!(member, "ptr" | "bytes"),
        other => self
          .symbols
          .lookup_type(other)
          .is_some_and(|type_info| type_info.fields.iter().any(|(field, ..)| field == member)),
      };
      if !declared {
        match member {
          "ptr" => self.add_error(
            format!(
              "'.ptr' requires an array, `text`, `binary`, or a type with a 'ptr' field, \
               got '{object_type}'"
            ),
            &acc.location,
          ),
          "elements" | "dimensions" | "rank" | "capacity" => self.add_error(
            format!("'.{member}' requires an array, got '{object_type}'"),
            &acc.location,
          ),
          _ => {}
        }
      }
    }

    if !matches!(effective_type, "" | "text" | "unknown")
      && let Some(type_info) = self.symbols.lookup_type(effective_type)
    {
      for (tf_name, _tf_type, _tf_unit, is_private, _is_inline) in &type_info.fields {
        if tf_name == &acc.member.node && *is_private {
          // With no module file stem, only the anonymous default module ("")
          // matches; a named module counts as outside.
          let same_module = match self
            .current_module_path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|f| f.to_string_lossy().to_string())
          {
            Some(module) => module == type_info.module_path,
            None => type_info.module_path.is_empty(),
          };
          if !same_module {
            self.add_error(
              format!(
                "Cannot access private field '{}' of type '{}' from outside its defining module '{}'",
                acc.member.node, effective_type, type_info.module_path
              ),
              &acc.location,
            );
          }
        }
      }
    }
  }

  /// Analyze array and all index expressions.
  fn visit_array_index(&mut self, idx: &ArrayIndex) {
    self.visit_expr(&idx.array);

    // Try to get the array type to check bounds
    let array_type = self.expr_type(&idx.array);

    if reference_target_is_optional(&array_type) == Some(true) {
      self.add_error(
        "cannot index through an optional reference target; use `value at r` to obtain the \
         optional and unwrap it first (LDP-0013 §3.1.4)"
          .to_string(),
        &idx.location,
      );
      for index in &idx.indices {
        self.visit_expr(index);
      }
      return;
    }

    // A lexicon is keyed by `text`, not by position: `[...]` is an array
    // operation, and `key in lex` is the lookup (LDP-0005 §2.2). A reference
    // to a lexicon is read through for this check.
    if is_lexicon_type_str_through_reference(&array_type) {
      self.add_error(
        format!(
          "a lexicon cannot be indexed with `[...]`; look up a key with `key in lex` \
           (LDP-0005 §2.2), got '{array_type}'"
        ),
        &idx.location,
      );
      for index in &idx.indices {
        self.visit_expr(index);
      }
      return;
    }

    // A dynamic array takes exactly one index per dimension. Fewer would yield a
    // sub-array (a row), which is supported only where the element type is itself
    // an array (the jagged form); more would index a scalar. Both are reported
    // here so code generation never sees an arity it cannot honour. A count-
    // carrying reference is read through (dynamic_array_rank is reference-aware).
    if TypeInference::dynamic_array_rank(&array_type).is_some() {
      let given = idx.indices.len() as u64;
      let layers = Self::dynamic_array_layer_ranks(&array_type);
      let depth: u64 = layers.iter().sum();
      // A partial index is an lvalue designating the stored row or plane of a
      // rectangular array (LDP-0003 §2.1.7), so every count from 1 to the full
      // depth is valid; only indexing past the innermost scalar is an error.
      if given > depth {
        let innermost = Self::innermost_element_type(&array_type);
        let noun = if depth == 1 { "index" } else { "indices" };
        self.add_error(
          format!(
            "`[...]` was applied {given} times to '{array_type}': {depth} {noun} reach '{innermost}', which is not an array"
          ),
          &idx.location,
        );
      }
    }

    for index in &idx.indices {
      // A literal 0 (or a negative literal) violates the 1-based indexing rule,
      // which is statically known. Bounds against a live extent are a runtime
      // check: an array type carries no extent (LDP-0003 §2.1.4).
      match index {
        Expr::IntLiteral(int_lit) => {
          if int_lit.value <= 0 {
            self.add_error(
              format!(
                "Array index must be >= 1 (1-based indexing): got literal {}. Use arr[1] for the first element, not arr[0].",
                int_lit.value
              ),
              &idx.location,
            );
          }
        }
        Expr::UintLiteral(uint_lit) if uint_lit.value == 0 => {
          // Unsigned literals: 0 is invalid (must be >= 1)
          self.add_error(
            "Array index must be >= 1 (1-based indexing): got literal 0. Use arr[1] for the first element, not arr[0].".to_string(),
            &idx.location,
          );
        }
        _ => {}
      }

      // The subscript must be an integer. A bare literal has no type of its own
      // (`expr_type` returns "unknown") and is accepted here; its value is
      // covered by the 1-based check above. A typed non-integer index would
      // otherwise reach code generation and abort with an internal compiler
      // error, so reject it with an ordinary located diagnostic (LDP-0003
      // §2.1.4).
      let index_type = self.expr_type(index);
      if index_type != "unknown" && !Self::is_integer_type_name(&index_type) {
        self.add_error(
          format!("array index must have an integer type, not '{index_type}' (LDP-0003 §2.1.4)"),
          &self.expr_location(index),
        );
      }

      self.visit_expr(index);
    }
  }

  /// Compiler constant (no semantic analysis needed).
  fn visit_compiler_const(&mut self, cc: &CompilerConst) {
    if let CompilerConstKind::Function = cc.kind
      && self.symbols.current_scope() == &VarScope::Global
    {
      self.add_error(
        "`#function_name` is only available inside a function, not at global scope",
        &cc.location,
      );
    }
  }

  /// Nothing expression: no analysis needed.
  fn visit_nothing_expr(&mut self) {}

  /// Has errors expression: no analysis needed.
  fn visit_has_errors(&mut self) {}

  /// Last error expression: no analysis needed.
  fn visit_last_error(&mut self) {}

  /// Add error statement: analyze the value expression.
  fn visit_add_error(&mut self, add_error: &AddErrorStmt) {
    self.visit_expr(&add_error.value);
  }

  /// Alert error messages statement: no analysis needed.
  fn visit_alert_errors(&mut self, _alert_errors: &AlertErrorsStmt) {}

  /// Alert output statement: analyze the value expression.
  fn visit_alert_stmt(&mut self, alert: &AlertStmt) {
    self.visit_expr(&alert.value);
    let ty = self.expr_type(&alert.value);
    if ty != "unknown"
      && ty != "nothing"
      && self.format_leaves(&ty).contains(&FormatLeaf::Pointer)
      && !self.debug_context
    {
      self.add_pointer_debug_hint(&alert.location);
    }
  }

  /// Type name validation: checks for backend-specific restrictions, and the language's
  /// array-notation rules (LDP-0003 §4.2.12).
  ///
  /// A dynamic array (`array of T` or `ND array of T`) is implemented (LDP-0003):
  /// it is a `2 + rank`-word descriptor whose payload is constructed from a
  /// literal and indexed per dimension. The jagged form (`array of array of T`) is a
  /// rank-1 array whose element carries its own descriptor and buffer, so it is
  /// accepted as well (LDP-0003).
  fn visit_type_name(&mut self, type_name: &TypeName) {
    if let Some(signature) = &type_name.function_signature {
      if type_name.optional_depth > 0 {
        self.add_error(
          "a function pointer type cannot be optional",
          &type_name.location,
        );
      }
      for param in &signature.parameters {
        self.visit_type_name(&param.type_name);
      }
      if let ReturnTypeKind::Type(ret) = &signature.return_type.kind {
        self.visit_type_name(ret);
      }
      return;
    }
    // Ownership wrappers (LDP-0003 §3.1.4). `view of T` stays deferred; a
    // reference is accepted when its source is a count-carrying type.
    match type_name.ownership {
      TypeOwnership::View { .. } => {
        self.add_error(
          "view types (`view of T`) are not implemented yet (design: LDP-0003 2.0.0)",
          &type_name.location,
        );
        return;
      }
      TypeOwnership::Ref { .. } => {
        self.validate_reference_source(type_name);
        // The wrapped type still has to satisfy the array rules below.
      }
      TypeOwnership::Owned => {}
    }

    if type_name.array_element.is_none() {
      if let (Some(key), Some(value)) = (&type_name.lexicon_key, &type_name.lexicon_value) {
        let key_type = TypeInference::type_name_to_string(key);
        if key_type != "text" {
          self.add_error(
            format!("a lexicon key must be `text` in Lale 1.0.0 (got '{key_type}')"),
            &type_name.location,
          );
        }
        let value_type = TypeInference::type_name_to_string(value);
        if Self::type_name_contains_view(value) {
          self.add_error(
            "a lexicon value type cannot be a view or contain one (`lexicon of text to view \
             of T`; LDP-0005 §2.1.12)",
            &type_name.location,
          );
        } else if self.type_contains_reference(&value_type) {
          self.add_error(
            "a lexicon value type cannot be a reference or contain one (`lexicon of text to \
             ref of T`, or a struct with a `ref` field; LDP-0003 §2.1.12)",
            &type_name.location,
          );
        }
      }
      return;
    }

    // A reference may not appear in an array element, directly or through a
    // struct field (LDP-0003 §2.1.9): copying the array would copy non-owning
    // handles shallowly and alias the referenced data.
    if let Some(element) = &type_name.array_element
      && self.type_contains_reference(&TypeInference::type_name_to_string(element))
    {
      self.add_error(
        "an array element type cannot be a reference or contain one (`array of ref of T`, \
         or a struct with a `ref` field; LDP-0003 §2.1.9, §3.1.4)",
        &type_name.location,
      );
    } else if let Some(element) = &type_name.array_element
      && Self::type_name_contains_view(element)
    {
      self.add_error(
        "an array element type cannot be a view or contain one (`array of view of T`; \
         LDP-0003 §2.1.9, §3.1.4)",
        &type_name.location,
      );
    }

    // Optional dynamic arrays (`array of T?`) are accepted: the value is the
    // generic optional packing around the array descriptor, used by `grow`'s
    // optional initialiser and by optional-returning operations (LDP-0003
    // §2.1.8, Annex B).

    if type_name.rank == 0 {
      self.add_error(
        "an array's rank must be at least 1 (`0D array of T` is not a valid type)",
        &type_name.location,
      );
      return;
    }

    if type_name.rank > 1 {
      // Every rank has a descriptor layout and a row-major payload. A rank whose
      // descriptor size does not fit the ABI's u32 size field has no layout, so
      // reject it clearly rather than reaching code generation.
      if crate::ir::dynamic_array_descriptor_fields(type_name.rank).is_none() {
        self.add_error(
          format!(
            "a {}D array has no descriptor layout (the descriptor size must fit in 32 bits)",
            type_name.rank
          ),
          &type_name.location,
        );
      }
    }

    // The jagged form nests a descriptor inside a descriptor; each inner array owns
    // its own buffer, so construction, copying, and destruction recurse one level
    // per nested descriptor (LDP-0003 §2.1.7). `ref` / `view` wrappers and
    // optionals were already rejected above, before this point.
  }

  /// Parameter (analyzed via enter_function).
  fn visit_parameter(&mut self, _param: &Parameter) {}

  /// Analyze condition expression: must be boolean and unitless.
  fn visit_condition(&mut self, cond: &Condition) {
    self.visit_expr(&cond.expr);

    let expr_type = self.expr_type(&cond.expr);
    if expr_type != "bool" {
      self.add_error(
        format!("Condition must be boolean; got '{}'", expr_type),
        &cond.location,
      );
    }

    let u = self.expr_unit(&cond.expr);
    if matches!(u, ExprUnit::Unit(_)) {
      self.add_error(
        format!("Condition must be unitless; got {}", u.display()),
        &cond.location,
      );
    }
  }

  /// Analyze range bounds and step expressions.
  /// The shadowing check is handled by visit_var_var on the synthetic VarDefStmt.
  fn visit_range(&mut self, range: &Range) {
    self.visit_type_name(&range.var_type);
    // A loop variable is a counter, never a container. Code generation rejects
    // array-typed loop variables, so report it here with a real diagnostic.
    if range.var_type.is_array() {
      self.add_error(
        "a loop variable cannot have an array type (LDP-0003)",
        &range.location,
      );
    }
    self.visit_expr(&range.from);
    self.visit_expr(&range.to);
    if let Some(step) = &range.step {
      self.visit_expr(step);
      // Validate step type matches loop variable type.
      // Use context-aware type inference so float literals like 0.5 can match
      // both f32 and f64 loop variable types.
      let var_type_str =
        crate::semantic_analysis::type_compatibility::TypeInference::type_name_to_string(
          &range.var_type,
        );
      let step_type = self.expr_type_with_context(step, Some(&var_type_str));
      if step_type != var_type_str && step_type != "unknown" {
        self.add_error(
          format!(
            "Step type mismatch: loop variable '{}' is of type '{}' but step expression has type '{}'. \
             The step type must match the loop variable type (e.g., use `step 2` for i32, or change the loop variable to a float type for `step 0.5`).",
            range.variable.node, var_type_str, step_type
          ),
          &range.location,
        );
      }
    }
  }
}

/// Check if operand types are compatible for the given binary operation.
fn check_binary_operand_types_impl(analyzer: &mut SemanticAnalyzer, bin: &BinaryExpr) {
  // Get the current assignment type context (if being checked within an assignment)
  let assignment_context = analyzer.current_assignment_type.clone();

  // Get types with context if available (for assignment context)
  let left_type = assignment_context
    .as_ref()
    .map(|ctx| analyzer.expr_type_with_context(&bin.left, Some(ctx)))
    .unwrap_or_else(|| analyzer.expr_type(&bin.left));
  let right_type = assignment_context
    .as_ref()
    .map(|ctx| analyzer.expr_type_with_context(&bin.right, Some(ctx)))
    .unwrap_or_else(|| analyzer.expr_type(&bin.right));

  // Check for untyped literals in expressions (they return "unknown"). An
  // array literal is untyped when its element type could not be inferred
  // (`array of unknown`) or it lists no elements (`[]`): the other operand's
  // array type supplies both (LDP-0003 §3.7).
  let is_untyped_literal = |expr: &Expr, ty: &str| {
    let scalar_literal = matches!(
      expr,
      Expr::IntLiteral(_) | Expr::UintLiteral(_) | Expr::FloatLiteral(_) | Expr::HexLiteral(_)
    ) && ty == "unknown";
    let array_literal =
      matches!(expr, Expr::ArrayLiteral(_)) && (ty == "[]" || ty.contains("unknown"));
    scalar_literal || array_literal
  };
  let left_is_untyped_literal = is_untyped_literal(&bin.left, &left_type);
  let right_is_untyped_literal = is_untyped_literal(&bin.right, &right_type);
  let left_is_array_literal = matches!(&*bin.left, Expr::ArrayLiteral(_));
  let right_is_array_literal = matches!(&*bin.right, Expr::ArrayLiteral(_));

  // Both operands are untyped literals - reject (must have explicit types)
  if left_is_untyped_literal && right_is_untyped_literal {
    analyzer.add_error(
      format!(
        "Literals in arithmetic expressions must have explicit type. Suggest: {} as <type> {} {} as <type>",
        ExpressionAnalyzer::expr_to_string(&bin.left),
        TypeChecker::operator_name(&bin.operator),
        ExpressionAnalyzer::expr_to_string(&bin.right)
      ),
      &bin.location,
    );
    return;
  }

  // If only one operand is an untyped literal, we can infer its type from the other operand
  // Try to do context-aware type inference
  if left_is_untyped_literal && right_type != "unknown" {
    // An array literal takes the other operand's array type whole; a scalar
    // literal takes its element type.
    let context = if left_is_array_literal {
      right_type.clone()
    } else {
      literal_inference_context(&right_type).to_string()
    };
    // Special case: pointer arithmetic with literal offset
    // For `ptr + literal` or `ptr - literal`, the literal should infer as u64 (offset), not pointer
    if left_type == "unknown"
      && left_is_untyped_literal
      && right_type.to_lowercase() == "pointer"
      && matches!(bin.operator, BinaryOp::Add | BinaryOp::Sub)
    {
      // This would be u64 + pointer or u64 - pointer, which is invalid
      // Let normal checking handle the error
      return check_binary_type_compatibility(analyzer, bin, "u64", &right_type);
    }
    // Try to re-evaluate left with right's type as context
    let inferred_left_type = analyzer.expr_type_with_context(&bin.left, Some(&context));
    if inferred_left_type != "unknown" {
      // Successfully inferred type from context, use it
      return check_binary_type_compatibility(analyzer, bin, &inferred_left_type, &right_type);
    }
  } else if right_is_untyped_literal && left_type != "unknown" {
    let context = if right_is_array_literal {
      left_type.clone()
    } else {
      literal_inference_context(&left_type).to_string()
    };
    // Special case: pointer arithmetic with literal offset
    // For `ptr + literal` or `ptr - literal`, the literal should infer as u64 (offset), not pointer
    if right_type == "unknown"
      && left_type.to_lowercase() == "pointer"
      && matches!(bin.operator, BinaryOp::Add | BinaryOp::Sub)
    {
      // This is pointer +/- literal, infer literal as u64
      let inferred_right_type = analyzer.expr_type_with_context(&bin.right, Some("u64"));
      if inferred_right_type != "unknown" {
        return check_binary_type_compatibility(analyzer, bin, &left_type, &inferred_right_type);
      }
    }
    // Try to re-evaluate right with left's type as context
    let inferred_right_type = analyzer.expr_type_with_context(&bin.right, Some(&context));
    if inferred_right_type != "unknown" {
      // Successfully inferred type from context, use it
      return check_binary_type_compatibility(analyzer, bin, &left_type, &inferred_right_type);
    }
    // Inference failed: left type is not numeric, so the literal can't be coerced.
    // This is a type mismatch (e.g., enum_value > 9).
    analyzer.add_error(
      format!(
        "Cannot use '{}' with '{}' in {} operation. The literal cannot infer type from '{}'.",
        ExpressionAnalyzer::expr_to_string(&bin.left),
        ExpressionAnalyzer::expr_to_string(&bin.right),
        TypeChecker::operator_name(&bin.operator),
        left_type
      ),
      &bin.location,
    );
    return;
  }

  // Perform type compatibility check with the determined types
  check_binary_type_compatibility(analyzer, bin, &left_type, &right_type);
}

/// Whether `expr` is a lexicon lookup (`key in lex`), possibly parenthesised.
/// Every such read produces an optional result, even when the lexicon's value
/// type is itself a lexicon spelling ending in `?`.
fn is_key_in_expression(expr: &Expr) -> bool {
  match expr {
    Expr::KeyIn(_) => true,
    Expr::Grouped(inner) => is_key_in_expression(inner),
    _ => false,
  }
}

/// Whether `expr` is `nothing`, possibly parenthesised.
fn is_nothing_expression(expr: &Expr) -> bool {
  match expr {
    Expr::NothingExpr => true,
    Expr::Grouped(inner) => is_nothing_expression(inner),
    _ => false,
  }
}

/// If a binary type mismatch is the `a + b as text format ...` precedence
/// trap, return the parenthesised spelling the author likely meant.
fn format_precedence_suggestion(
  bin: &BinaryExpr,
  left_type: &str,
  right_type: &str,
) -> Option<String> {
  fn unwrap_conversion(expr: &Expr) -> Option<&ConversionExpr> {
    match expr {
      Expr::Grouped(inner) => unwrap_conversion(inner),
      Expr::Conversion(conv)
        if conv.format.is_some()
          && TypeInference::type_name_to_string(&conv.target_type) == "text" =>
      {
        Some(conv)
      }
      _ => None,
    }
  }
  fn clause_text(clause: &FormatClause) -> String {
    let parts: Vec<String> = clause
      .modifiers
      .iter()
      .map(|modifier| match &modifier.kind {
        FormatModifierKind::Width(operand) => {
          format!("width {}", ExpressionAnalyzer::expr_to_string(operand))
        }
        FormatModifierKind::Places(operand) => {
          format!("places {}", ExpressionAnalyzer::expr_to_string(operand))
        }
        FormatModifierKind::Significant(operand) => {
          format!(
            "significant {}",
            ExpressionAnalyzer::expr_to_string(operand)
          )
        }
        FormatModifierKind::Limit(operand) => {
          format!("limit {}", ExpressionAnalyzer::expr_to_string(operand))
        }
        FormatModifierKind::Group(operand) => {
          format!("group {}", ExpressionAnalyzer::expr_to_string(operand))
        }
        FormatModifierKind::Summary => "summary".to_string(),
        FormatModifierKind::Padding(mode) => match mode {
          PaddingMode::Zeros => "padding zeros".to_string(),
          PaddingMode::Spaces => "padding spaces".to_string(),
        },
        FormatModifierKind::Sign(mode) => match mode {
          SignMode::Plus => "sign plus".to_string(),
          SignMode::Space => "sign space".to_string(),
        },
        FormatModifierKind::Alignment(mode) => match mode {
          AlignmentMode::Left => "left".to_string(),
          AlignmentMode::Right => "right".to_string(),
          AlignmentMode::Center => "center".to_string(),
        },
        FormatModifierKind::Kind(kind) => format_kind_name(*kind).to_string(),
      })
      .collect();
    format!("format {}", parts.join(", "))
  }
  fn is_numeric(type_str: &str) -> bool {
    matches!(
      TypeValidator::get_type_category(type_str),
      TypeCategory::Numeric(_)
    )
  }
  fn operator_symbol(op: &BinaryOp) -> &'static str {
    match op {
      BinaryOp::Add => "+",
      BinaryOp::Sub => "-",
      BinaryOp::Mul => "*",
      BinaryOp::Div => "/",
      BinaryOp::HadamardDiv => "⊘",
      BinaryOp::Mod => "%",
      BinaryOp::Pow => "^",
      BinaryOp::Eq => "==",
      BinaryOp::NotEq => "!=",
      BinaryOp::Lt => "<",
      BinaryOp::Gt => ">",
      BinaryOp::LtEq => "<=",
      BinaryOp::GtEq => ">=",
      BinaryOp::And => "and",
      BinaryOp::Or => "or",
      BinaryOp::Xor => "xor",
      BinaryOp::BitAnd => "&",
      BinaryOp::BitOr => "|",
      BinaryOp::BitXor => "~",
      BinaryOp::UnsignedLeftShift | BinaryOp::SignedLeftShift => "<<",
      BinaryOp::UnsignedRightShift | BinaryOp::SignedRightShift => ">>",
      BinaryOp::Append => "~",
      BinaryOp::Dot => "⋅",
      BinaryOp::Cross => "×",
    }
  }
  let symbol = operator_symbol(&bin.operator);

  if let Some(conversion) = unwrap_conversion(&bin.right)
    && is_numeric(left_type)
  {
    let clause = conversion.format.as_ref()?;
    return Some(format!(
      "({} {symbol} {}) as text {}",
      ExpressionAnalyzer::expr_to_string(&bin.left),
      ExpressionAnalyzer::expr_to_string(&conversion.operand),
      clause_text(clause)
    ));
  }
  if let Some(conversion) = unwrap_conversion(&bin.left)
    && is_numeric(right_type)
  {
    let clause = conversion.format.as_ref()?;
    return Some(format!(
      "({} {symbol} {}) as text {}",
      ExpressionAnalyzer::expr_to_string(&conversion.operand),
      ExpressionAnalyzer::expr_to_string(&bin.right),
      clause_text(clause)
    ));
  }
  None
}

/// Helper: Check binary operation type compatibility and report errors
fn check_binary_type_compatibility(
  analyzer: &mut SemanticAnalyzer,
  bin: &BinaryExpr,
  left_type: &str,
  right_type: &str,
) {
  // `optional == nothing` / `optional != nothing` tests presence (LDP-0003
  // §3.1.2). It is not an array operation even when the optional's payload is
  // an array, and `nothing` has no meaning against a non-optional operand.
  if matches!(bin.operator, BinaryOp::Eq | BinaryOp::NotEq) {
    let left_nothing = is_nothing_expression(&bin.left);
    let right_nothing = is_nothing_expression(&bin.right);
    if left_nothing || right_nothing {
      if left_nothing && right_nothing {
        analyzer.add_error(
          "`nothing` can only be compared with an optional value; both operands are `nothing`",
          &bin.location,
        );
        return;
      }
      let (other_expr, other_type) = if left_nothing {
        (&bin.right, right_type)
      } else {
        (&bin.left, left_type)
      };
      if is_optional_owning_type(other_type) || is_key_in_expression(other_expr) {
        return;
      }
      analyzer.add_error(
        format!(
          "`nothing` can only be compared with an optional value (T?); '{}' has type '{}'",
          ExpressionAnalyzer::expr_to_string(other_expr),
          other_type
        ),
        &bin.location,
      );
      return;
    }
  }

  // A function pointer has no operators: it can be stored, passed, returned,
  // and invoked with `call`, but it is not ordered, compared, or used in
  // arithmetic (T-023). Reject here so the error is structural instead of an
  // interpreter/runtime operand-type failure.
  if is_function_type_str(left_type) || is_function_type_str(right_type) {
    analyzer.add_error(
      format!(
        "{} is not defined for a function pointer ('{}' and '{}'); function pointers can be \
         stored, passed, returned, and invoked with `call`, but not compared or used with \
         operators",
        TypeChecker::operator_name(&bin.operator),
        left_type,
        right_type
      ),
      &bin.location,
    );
    return;
  }

  // `⊘` is the array element-wise division. Two scalars use `/`.
  if bin.operator == BinaryOp::HadamardDiv
    && TypeInference::dynamic_array_rank(left_type).is_none()
    && TypeInference::dynamic_array_rank(right_type).is_none()
  {
    analyzer.add_error(
      "`⊘` is the array element-wise (Hadamard) division; use `/` to divide two scalars \
       (LDP-0003 §3.7)",
      &bin.location,
    );
    return;
  }

  // A lexicon has no operators beyond `==` and `!=` (LDP-0005 §3.6). Equality
  // is deep content equality over the value type's own `==` (criterion 28). A
  // value type without a defined `==` makes the comparison a compile-time error
  // instead of silently comparing every distinct value as unequal; this mirrors
  // array equality (LDP-0003 §3.1.2). Every other operator is rejected here —
  // the generic scalar path would otherwise accept an exact lexicon-type match.
  let left_effective_lexicon = match reference_target_is_lexicon(left_type) {
    Some(true) => match reference_target_type(left_type) {
      Some(target) => target,
      None => left_type,
    },
    _ => left_type,
  };
  let right_effective_lexicon = match reference_target_is_lexicon(right_type) {
    Some(true) => match reference_target_type(right_type) {
      Some(target) => target,
      None => right_type,
    },
    _ => right_type,
  };
  if is_lexicon_type_str(left_effective_lexicon) || is_lexicon_type_str(right_effective_lexicon) {
    if matches!(bin.operator, BinaryOp::Eq | BinaryOp::NotEq) {
      if is_lexicon_type_str(left_effective_lexicon) && is_lexicon_type_str(right_effective_lexicon)
      {
        if left_effective_lexicon != right_effective_lexicon {
          analyzer.add_error(
            format!(
              "{} requires the same lexicon type on both sides; got '{}' and '{}' \
               (LDP-0005 §3.6)",
              TypeChecker::operator_name(&bin.operator),
              left_type,
              right_type
            ),
            &bin.location,
          );
        } else if let Some((_key, value_ty)) = lexicon_type_parts(left_effective_lexicon)
          && !analyzer.lexicon_value_type_supports_equality(value_ty, &mut Vec::new())
        {
          analyzer.add_error(
            format!(
              "lexicon {} needs a value type with a defined `==`; '{value_ty}' has none, \
               so compare the entries explicitly (LDP-0005 §3.6)",
              TypeChecker::operator_name(&bin.operator)
            ),
            &bin.location,
          );
        }
      } else {
        analyzer.add_error(
          format!(
            "{} requires the same lexicon type on both sides; got '{}' and '{}' \
             (LDP-0005 §3.6)",
            TypeChecker::operator_name(&bin.operator),
            left_type,
            right_type
          ),
          &bin.location,
        );
      }
      return;
    }
    analyzer.add_error(
      format!(
        "{} is not defined for a lexicon; only `==` and `!=` compare lexicons \
         (LDP-0005 §3.6)",
        TypeChecker::operator_name(&bin.operator)
      ),
      &bin.location,
    );
    return;
  }

  // A reference value is not an operand type on its own: use `value at r` for
  // its current target or `copy of r` for an owned copy (LDP-0013 §3.1.4).
  if TypeInference::strip_reference_prefix(left_type).is_some()
    || TypeInference::strip_reference_prefix(right_type).is_some()
  {
    analyzer.add_error(
      format!(
        "{} cannot be applied directly to a reference; use `value at r` to read the \
         target or `copy of r` for an owned value (LDP-0013 §3.1.4)",
        TypeChecker::operator_name(&bin.operator)
      ),
      &bin.location,
    );
    return;
  }

  // An array operand selects the array rules of LDP-0003 §3.7: element-wise
  // arithmetic, scalar × array, and deep equality. Every other operator keeps a
  // named rejection instead of reaching the runtime, where descriptor operands
  // would fail with an operand-type error.
  if TypeInference::dynamic_array_rank(left_type).is_some()
    || TypeInference::dynamic_array_rank(right_type).is_some()
  {
    if let Err(msg) = check_array_binary_operation(analyzer, bin, left_type, right_type) {
      analyzer.add_error(msg, &bin.location);
    }
    return;
  }

  // Check for type mismatches
  if !UnitAnalyzer::check_binary_operand_types_ok(left_type, right_type, &bin.operator) {
    // LDP-0014: `a + b as text format width 6` parses as
    // `a + ((b as text) format width 6)`. Point at the precedence trap and
    // suggest parenthesising the arithmetic expression.
    if let Some(suggestion) = format_precedence_suggestion(bin, left_type, right_type) {
      analyzer.add_error(
        format!(
          "Type mismatch in {} operation: cannot use '{}' with '{}'. Did you mean `{suggestion}`?",
          TypeChecker::operator_name(&bin.operator),
          left_type,
          right_type
        ),
        &bin.location,
      );
      return;
    }
    let msg = match bin.operator {
      BinaryOp::Dot => format!(
        "Type mismatch in dot product: '{}' and '{}' must be the same type. \
         Two arrays use the array dot product (LDP-0003 §3.7); two scalars are \
         multiplied element-wise",
        left_type, right_type
      ),
      // An array operand never reaches this point (the array rules above
      // return), so a cross product here has no array and therefore no meaning.
      BinaryOp::Cross => format!(
        "Cross product is defined for two rank-1 arrays of three elements, not \
         for '{}' and '{}' (LDP-0003 §3.7)",
        left_type, right_type
      ),
      _ => {
        if left_type == "byte" || right_type == "byte" {
          format!(
            "Type mismatch in {} operation: 'byte' is an octet, not a number. \
             It supports only bitwise operations (`bitwise and`, `bitwise or`, `bitwise xor`) \
             and equality. To use it as a number, convert it explicitly, e.g. `{} as u8`.",
            TypeChecker::operator_name(&bin.operator),
            ExpressionAnalyzer::expr_to_string(if left_type == "byte" {
              &bin.left
            } else {
              &bin.right
            })
          )
        } else {
          format!(
            "Type mismatch in {} operation: cannot use '{}' with '{}'. Use explicit conversion: {} as {} or {} as {}",
            TypeChecker::operator_name(&bin.operator),
            left_type,
            right_type,
            ExpressionAnalyzer::expr_to_string(&bin.left),
            right_type,
            ExpressionAnalyzer::expr_to_string(&bin.right),
            left_type
          )
        }
      }
    };
    analyzer.add_error(msg, &bin.location);
    return;
  }

  // Check for unsigned underflow in subtraction
  if bin.operator == BinaryOp::Sub {
    analyzer.check_unsigned_underflow(&bin.left, &bin.right, left_type, right_type, &bin.location);
  }

  // Check for compile-time integer overflow in constant arithmetic.
  // Unsigned subtraction is handled by `check_unsigned_underflow` above, so it is
  // excluded here to avoid two redundant errors on the same expression.
  let is_unsigned_sub =
    bin.operator == BinaryOp::Sub && matches!(left_type, "u8" | "u16" | "u32" | "u64");
  if !is_unsigned_sub
    && matches!(
      bin.operator,
      BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Dot | BinaryOp::Pow
    )
  {
    analyzer.check_integer_overflow(&Expr::Binary(bin.clone()), left_type, &bin.location);
  }
}

/// The type a bare literal infers from the other operand: that operand's own
/// type, or — when the operand is a dynamic array — its element type, so
/// `2 * xs` checks the literal against the elements (LDP-0003 §3.7).
fn literal_inference_context(other_type: &str) -> &str {
  match TypeInference::dynamic_array_element_type(other_type) {
    Some(element) => element,
    // A non-array operand is its own element type.
    None => other_type,
  }
}

/// The array operator rules of LDP-0003 §3.7.
///
/// Two arrays of the same rank and element type combine element-wise for the
/// arithmetic operators; `*` between two arrays is *not* an element-wise
/// product (it is matrix multiplication, and only for the rank combinations
/// §3.7 names); a scalar multiplies an array of any rank; `==` / `!=` compare
/// deeply (§3.1.2). Every statically knowable precondition is checked here, and
/// a failed check is a diagnostic; the extents that are not statically known
/// are checked by the generated code at run time.
fn check_array_binary_operation(
  analyzer: &mut SemanticAnalyzer,
  bin: &BinaryExpr,
  left_type: &str,
  right_type: &str,
) -> Result<(), String> {
  let operator = TypeChecker::operator_name(&bin.operator);
  let left_rank = TypeInference::dynamic_array_rank(left_type);
  let right_rank = TypeInference::dynamic_array_rank(right_type);

  let (Some(left_rank), Some(right_rank)) = (left_rank, right_rank) else {
    // Scalar on one side. `dot` and `cross` need two arrays; `*` is the only
    // operator that pairs a scalar with an array.
    let array_is_left = left_rank.is_some();
    let array_type = if array_is_left { left_type } else { right_type };
    let scalar_type = if array_is_left { right_type } else { left_type };
    if matches!(bin.operator, BinaryOp::Dot | BinaryOp::Cross) {
      return Err(format!(
        "{operator} requires two rank-1 arrays; got '{array_type}' and '{scalar_type}' \
         (LDP-0003 §3.7)"
      ));
    }
    match bin.operator {
      BinaryOp::Mul => {}
      BinaryOp::HadamardDiv => {
        return Err(format!(
          "`⊘` is the element-wise (Hadamard) division of two arrays, not of an array and a \
           scalar; got '{array_type}' and '{scalar_type}'. To scale every element, multiply by \
           the reciprocal with `*` (LDP-0003 §3.7)"
        ));
      }
      BinaryOp::Div => {
        return Err(format!(
          "`/` is not defined between an array ('{array_type}') and a scalar ('{scalar_type}'): \
           use `*` with the reciprocal to scale every element, or `a ⊘ b` to divide two arrays \
           (LDP-0003 §3.7)"
        ));
      }
      _ => {
        return Err(format!(
          "{operator} is not defined between an array ('{array_type}') and a scalar \
           ('{scalar_type}'); only `*` combines a scalar with an array (LDP-0003 §3.7)"
        ));
      }
    }
    let Some(element) = TypeInference::dynamic_array_element_type(array_type) else {
      return Err(format!(
        "{operator} needs an array operand, got '{array_type}' (LDP-0003 §3.7)"
      ));
    };
    if TypeInference::dynamic_array_rank(element).is_some() {
      return Err(jagged_array_error(operator, array_type));
    }
    if !scalar_operator_defined(element, bin.operator) {
      return Err(format!(
        "{operator} is not defined on the element type '{element}' of '{array_type}'; \
         Lale performs no implicit numeric conversion (LDP-0003 §3.7)"
      ));
    }
    if scalar_type != "unknown" && scalar_type != element {
      return Err(format!(
        "{operator} between a scalar and an array requires the scalar's type to equal the \
         element type; got '{scalar_type}' and '{array_type}' (element type '{element}'). \
         Convert the scalar explicitly with `as` (LDP-0003 §3.7)"
      ));
    }
    return Ok(());
  };

  let Some(left_element) = TypeInference::dynamic_array_element_type(left_type) else {
    ice!(
      "array binary op: rank-{left_rank} array type '{left_type}' has no element type — \
       split_dynamic_array is inconsistent"
    );
  };
  let Some(right_element) = TypeInference::dynamic_array_element_type(right_type) else {
    ice!(
      "array binary op: rank-{right_rank} array type '{right_type}' has no element type — \
       split_dynamic_array is inconsistent"
    );
  };

  // A jagged array is a rank-1 array of arrays: its outer shape is not a
  // rectangular shape, so it never satisfies a rectangular operand contract
  // (LDP-0003 §3.7, §4.2.12).
  if TypeInference::dynamic_array_rank(left_element).is_some() {
    return Err(jagged_array_error(operator, left_type));
  }
  if TypeInference::dynamic_array_rank(right_element).is_some() {
    return Err(jagged_array_error(operator, right_type));
  }

  // Dot and cross products take two rank-1 numeric arrays and multiply the
  // units (§3.7). The dot product's length rule is the element-count equality;
  // the cross product is defined for exactly three elements only.
  if matches!(bin.operator, BinaryOp::Dot | BinaryOp::Cross) {
    if left_rank != 1 || right_rank != 1 {
      return Err(format!(
        "{operator} requires rank-1 arrays (vectors); got '{left_type}' (rank {left_rank}) \
         and '{right_type}' (rank {right_rank}). Matrix operations use `*` (LDP-0003 §3.7)"
      ));
    }
    if left_element != right_element {
      return Err(format!(
        "{operator} requires the same element type on both sides; got '{left_element}' and \
         '{right_element}' — the empty case does not waive the element-type check \
         (LDP-0003 §3.7)"
      ));
    }
    if !is_numeric_element_type(left_element) {
      return Err(format!(
        "{operator} requires a numeric element type; '{left_element}' is not numeric \
         (LDP-0003 §3.7)"
      ));
    }
    if bin.operator == BinaryOp::Cross {
      // Length 3, checked statically when known (the empty case does not exempt
      // a vector from the rule) and at run time otherwise.
      for (side, expr) in [("left", &bin.left), ("right", &bin.right)] {
        if let Some(shape) = analyzer.static_array_shape(expr)
          && shape.first() != Some(&3)
        {
          return Err(format!(
            "cross product requires exactly 3 elements on both sides; the {side} operand has \
             {} (LDP-0003 §3.7)",
            shape.first().copied().unwrap_or(0)
          ));
        }
      }
    } else if let Some(left_shape) = analyzer.static_array_shape(&bin.left)
      && let Some(right_shape) = analyzer.static_array_shape(&bin.right)
      && left_shape != right_shape
    {
      return Err(format!(
        "dot product requires equal element counts; the operands have {} and {} \
         (LDP-0003 §3.7)",
        render_shape(&left_shape),
        render_shape(&right_shape)
      ));
    }
    return Ok(());
  }

  // `/` between two arrays has no matrix meaning and no element-wise meaning:
  // Lale has no matrix division, and the element-wise division is `⊘`.
  if bin.operator == BinaryOp::Div {
    // Quote the element-wise quotient with the operands in place so the `⊘`
    // glyph can be copied straight from the diagnostic (it is hard to type).
    let left = ExpressionAnalyzer::expr_to_string(&bin.left);
    let right = ExpressionAnalyzer::expr_to_string(&bin.right);
    let quotient = if left == "expression" || right == "expression" {
      "a ⊘ b".to_string()
    } else {
      format!("{left} ⊘ {right}")
    };
    return Err(format!(
      "`/` is not defined between two arrays: Lale has no matrix division. Use `{quotient}` for \
       element-wise (Hadamard) division; for a square, invertible matrix compute `inverse` and \
       multiply explicitly (LDP-0003 §3.7)"
    ));
  }

  // `*` between two arrays is matrix multiplication, never an element-wise
  // product; the rank combinations decide whether it is defined at all. The
  // inner extents must agree: matrix `m × n` times matrix `n × p`, and matrix
  // `m × n` times a length-`n` vector (LDP-0003 §3.7).
  if bin.operator == BinaryOp::Mul {
    if left_rank == 1 {
      return Err(if right_rank == 1 {
        "`*` between two rank-1 arrays (vectors) is not defined; use `dot` for the dot \
         product or `cross` for the cross product (LDP-0003 §3.7)"
          .to_string()
      } else {
        "`vector * matrix` is not defined: a rank-1 left operand of `*` has no implicit \
         row-vector meaning. Use `dot`, `cross`, or an explicit `transpose` (LDP-0003 §3.7)"
          .to_string()
      });
    }
    if left_rank != 2 || !matches!(right_rank, 1 | 2) {
      return Err(format!(
        "`*` between two arrays is matrix multiplication: a rank-2 array times a rank-2 \
         array or a rank-1 array; got rank {left_rank} and rank {right_rank} \
         (LDP-0003 §3.7)"
      ));
    }
    if left_element != right_element {
      return Err(format!(
        "matrix multiplication requires the same element type on both sides; got \
         '{left_element}' and '{right_element}' (LDP-0003 §3.7)"
      ));
    }
    if !is_numeric_element_type(left_element) {
      return Err(format!(
        "matrix multiplication requires a numeric element type; '{left_element}' is not \
         numeric (LDP-0003 §3.7)"
      ));
    }
    // The inner extents must agree even when one of them is zero: zero is a
    // valid extent, not a wildcard (M1.03).
    if let Some(left_shape) = analyzer.static_array_shape(&bin.left)
      && let Some(right_shape) = analyzer.static_array_shape(&bin.right)
      && let (Some(inner), Some(outer)) = (left_shape.get(1), right_shape.first())
      && inner != outer
    {
      return Err(format!(
        "matrix multiplication requires the left column extent to equal the right row \
         extent; '{left_type}' is {} and '{right_type}' is {} (LDP-0003 §3.7)",
        render_shape(&left_shape),
        render_shape(&right_shape)
      ));
    }
    return Ok(());
  }

  // Deep equality compares the counts, then the elements with their own `==`
  // (LDP-0003 §3.1.2). Different element types are a static error.
  if matches!(bin.operator, BinaryOp::Eq | BinaryOp::NotEq) {
    if left_rank != right_rank {
      return Err(format!(
        "{operator} requires operands of the same rank; '{left_type}' has rank {left_rank} \
         and '{right_type}' has rank {right_rank} (LDP-0003 §3.7)"
      ));
    }
    if left_element != right_element {
      return Err(format!(
        "{operator} requires the same element type on both sides; got '{left_type}' and \
         '{right_type}' (LDP-0003 §3.7)"
      ));
    }
    if !type_supports_equality(left_element) {
      return Err(format!(
        "array {operator} needs an element type with a defined `==`; '{left_element}' has \
         none, so compare the elements explicitly (LDP-0003 §3.1.2)"
      ));
    }
    return Ok(());
  }

  // The remaining element-wise operators: same rank, identical element type,
  // and the scalar operator must be defined on that element type.
  if !matches!(
    bin.operator,
    BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mod | BinaryOp::HadamardDiv
  ) {
    return Err(format!(
      "{operator} is not defined on a dynamic array ('{left_type}'); the array operators \
       are element-wise `+`, `-`, `%`, `⊘`, scalar `*`, and `==` / `!=` (LDP-0003 §3.7)"
    ));
  }
  if left_rank != right_rank {
    return Err(format!(
      "element-wise {operator} requires operands of the same rank; '{left_type}' has rank \
       {left_rank} and '{right_type}' has rank {right_rank} (LDP-0003 §3.7)"
    ));
  }
  if left_element != right_element {
    return Err(format!(
      "element-wise {operator} requires the same element type; got '{left_element}' and \
       '{right_element}' (LDP-0003 §3.7)"
    ));
  }
  if !scalar_operator_defined(left_element, bin.operator) {
    return Err(format!(
      "{operator} is not defined on the element type '{left_element}'; Lale performs no \
       implicit numeric conversion (LDP-0003 §3.7)"
    ));
  }

  // Mismatched shapes are rejected when both are statically known; otherwise
  // the generated code compares the extents at run time.
  if let Some(left_shape) = analyzer.static_array_shape(&bin.left)
    && let Some(right_shape) = analyzer.static_array_shape(&bin.right)
    && left_shape != right_shape
  {
    return Err(format!(
      "element-wise {operator} requires identical dimensions; '{left_type}' is {} and \
       '{right_type}' is {} (the identical-dimensions rule, LDP-0003 §3.7)",
      render_shape(&left_shape),
      render_shape(&right_shape)
    ));
  }

  Ok(())
}

/// The rectangular spelling a jagged operand would need, e.g.
/// `array of array of i32` → `2D array of i32`.
fn rectangular_spelling(type_str: &str) -> String {
  let mut rank = 0usize;
  let mut current = type_str.to_string();
  while let Some(step) = TypeInference::dynamic_array_rank(&current) {
    let Some(element) = TypeInference::dynamic_array_element_type(&current) else {
      break;
    };
    if element == current {
      break;
    }
    rank += step as usize;
    current = element.to_string();
  }
  TypeInference::render_array_type(rank, &current)
}

/// The diagnostic for a jagged operand, naming the rectangular form and the fix
/// (LDP-0003 §3.7, §4.2.12).
fn jagged_array_error(operator: &str, operand_type: &str) -> String {
  let rectangular = rectangular_spelling(operand_type);
  format!(
    "rectangular array expected for {operator}: '{operand_type}' is jagged, not \
     '{rectangular}'; the array operations apply to rectangular arrays only, so declare the \
     operand as `{rectangular}` (e.g. `var m as {rectangular} = [[1, 2], [3, 4]]`) \
     (LDP-0003 §3.7)"
  )
}

/// Render a shape as `2×3` for a diagnostic.
fn render_shape(shape: &[u64]) -> String {
  shape
    .iter()
    .map(|extent| extent.to_string())
    .collect::<Vec<_>>()
    .join("×")
}

/// Whether the scalar operator `op` is defined on `ty` for the element-wise
/// array rules (LDP-0003 §3.7).
///
/// The scalar path leaves some invalid combinations to run time; the array rule
/// cannot, because the element type is not visible in the generated loop, so it
/// names the supported element types explicitly.
fn scalar_operator_defined(ty: &str, op: BinaryOp) -> bool {
  match op {
    BinaryOp::Add
    | BinaryOp::Sub
    | BinaryOp::Mul
    | BinaryOp::Div
    | BinaryOp::HadamardDiv
    | BinaryOp::Mod => is_numeric_element_type(ty),
    BinaryOp::Eq | BinaryOp::NotEq => type_supports_equality(ty),
    _ => false,
  }
}

/// Whether an array element type participates in the numeric operations
/// (dot, cross, element-wise arithmetic, scalar multiplication). Lale performs no
/// implicit numeric conversion, so an operand type is either exactly one of
/// these or it is rejected (LDP-0003 §3.7).
fn is_numeric_element_type(ty: &str) -> bool {
  matches!(
    ty,
    "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f16" | "f32" | "f64"
  )
}

/// Whether the scalar `==` is defined on `ty` for the deep-equality contract
/// (LDP-0003 §3.1.2): the numeric types, `bool`, `char`, `byte`, `pointer`, and
/// `text` compare by value or by content. An aggregate without a defined `==`
/// makes the array comparison a static error rather than a silent pointer
/// comparison.
fn type_supports_equality(ty: &str) -> bool {
  matches!(
    ty,
    "i8"
      | "i16"
      | "i32"
      | "i64"
      | "u8"
      | "u16"
      | "u32"
      | "u64"
      | "f16"
      | "f32"
      | "f64"
      | "bool"
      | "char"
      | "byte"
      | "pointer"
      | "text"
  )
}

/// The smallest signed integer type that can represent every value of the given
/// unsigned type. Returns `None` for `u64`, which has no wider signed type in
/// Lale (there is no `i128`).
fn widening_signed_type(unsigned: &str) -> Option<&'static str> {
  match unsigned {
    "u8" => Some("i16"),
    "u16" => Some("i32"),
    "u32" => Some("i64"),
    _ => None,
  }
}

/// Whether a numeric expression of type `source` may be assigned to a variable
/// of type `target` without an explicit conversion — i.e. the conversion is
/// value-preserving (widening). This rejects narrowing (e.g. `u64` → `u8`) and
/// same-width signed↔unsigned (e.g. `u64` → `i64`), which require `unsafe bitcast`.
fn is_widening_numeric_conversion(source: &str, target: &str) -> bool {
  match (
    TypeValidator::get_type_category(source),
    TypeValidator::get_type_category(target),
  ) {
    (TypeCategory::Numeric(src), TypeCategory::Numeric(tgt)) => {
      TypeValidator::is_widening_conversion(&src, &tgt)
    }
    _ => false,
  }
}

// Implement check_binary_operand_types as a method on SemanticAnalyzer
impl<'a> SemanticAnalyzer<'a> {
  // ==================== Output formatting validation (LDP-0014) ====================

  /// Report the debug-only pointer diagnostic.
  fn add_pointer_debug_hint(&mut self, location: &SourceLocation) {
    self.add_error(
      "`pointer` values are printed with `debug`, e.g. `debug p` (available in a debug build)"
        .to_string(),
      location,
    );
  }

  /// Validate that a type can be converted to `text` / formatted, without a
  /// format clause (an explicit `as text` or an implicit slot conversion).
  fn check_format_source_type(&mut self, source_type: &str, location: &SourceLocation) {
    if source_type.is_empty() || source_type == "unknown" {
      return;
    }
    let leaves = self.format_leaves(source_type);
    if leaves.contains(&FormatLeaf::Unsupported) {
      self.add_error(
        format!("`as text` is not supported for type '{source_type}'"),
        location,
      );
    }
    if leaves.contains(&FormatLeaf::Pointer) {
      self.add_pointer_debug_hint(location);
    }
  }

  /// Validate the modifier list and its operands against the source type.
  fn validate_format_clause(
    &mut self,
    clause: &FormatClause,
    source_type: &str,
    conversion_location: &SourceLocation,
    allow_pointer: bool,
  ) {
    let leaves = if source_type.is_empty() || source_type == "unknown" {
      Vec::new()
    } else {
      self.format_leaves(source_type)
    };
    if leaves.contains(&FormatLeaf::Unsupported) {
      self.add_error(
        format!("Formatting is not supported for type '{source_type}'"),
        conversion_location,
      );
    }
    if leaves.contains(&FormatLeaf::Pointer) && !allow_pointer {
      self.add_pointer_debug_hint(conversion_location);
    }

    let mut has_width = false;
    let mut has_places = false;
    let mut has_significant = false;
    let mut has_limit = false;
    let mut has_group = false;
    let mut has_summary = false;
    let mut has_padding = false;
    let mut has_sign = false;
    let mut has_alignment = false;
    let mut has_kind = false;
    let mut padding_zeros = false;
    let mut left_or_center = false;

    for modifier in &clause.modifiers {
      let (name, zero_forbidden) = match &modifier.kind {
        FormatModifierKind::Width(_) => ("width", false),
        FormatModifierKind::Places(_) => ("places", false),
        FormatModifierKind::Significant(_) => ("significant", true),
        FormatModifierKind::Limit(_) => ("limit", false),
        FormatModifierKind::Group(_) => ("group", true),
        FormatModifierKind::Summary => ("summary", false),
        FormatModifierKind::Padding(_) => ("padding", false),
        FormatModifierKind::Sign(_) => ("sign", false),
        FormatModifierKind::Alignment(_) => ("alignment", false),
        FormatModifierKind::Kind(kind) => (format_kind_name(*kind), false),
      };

      match &modifier.kind {
        FormatModifierKind::Width(_) => {
          if has_width {
            self.add_error("Duplicate `width` modifier".to_string(), &modifier.location);
          }
          has_width = true;
        }
        FormatModifierKind::Places(_) => {
          if has_places {
            self.add_error(
              "Duplicate `places` modifier".to_string(),
              &modifier.location,
            );
          }
          has_places = true;
        }
        FormatModifierKind::Significant(_) => {
          if has_significant {
            self.add_error(
              "Duplicate `significant` modifier".to_string(),
              &modifier.location,
            );
          }
          has_significant = true;
        }
        FormatModifierKind::Limit(_) => {
          if has_limit {
            self.add_error("Duplicate `limit` modifier".to_string(), &modifier.location);
          }
          has_limit = true;
        }
        FormatModifierKind::Group(_) => {
          if has_group {
            self.add_error("Duplicate `group` modifier".to_string(), &modifier.location);
          }
          has_group = true;
        }
        FormatModifierKind::Summary => {
          if has_summary {
            self.add_error(
              "Duplicate `summary` modifier".to_string(),
              &modifier.location,
            );
          }
          has_summary = true;
        }
        FormatModifierKind::Padding(mode) => {
          if has_padding {
            self.add_error(
              "Duplicate `padding` modifier".to_string(),
              &modifier.location,
            );
          }
          has_padding = true;
          if matches!(mode, PaddingMode::Zeros) {
            padding_zeros = true;
          }
        }
        FormatModifierKind::Sign(_) => {
          if has_sign {
            self.add_error("Duplicate `sign` modifier".to_string(), &modifier.location);
          }
          has_sign = true;
        }
        FormatModifierKind::Alignment(mode) => {
          if has_alignment {
            self.add_error(
              "At most one alignment modifier is allowed".to_string(),
              &modifier.location,
            );
          }
          has_alignment = true;
          if matches!(mode, AlignmentMode::Left | AlignmentMode::Center) {
            left_or_center = true;
          }
        }
        FormatModifierKind::Kind(_) => {
          if has_kind {
            self.add_error(
              "At most one format kind is allowed in a clause".to_string(),
              &modifier.location,
            );
          }
          has_kind = true;
        }
      }

      if let FormatModifierKind::Width(operand)
      | FormatModifierKind::Places(operand)
      | FormatModifierKind::Significant(operand)
      | FormatModifierKind::Limit(operand)
      | FormatModifierKind::Group(operand) = &modifier.kind
      {
        self.validate_format_operand(operand, &modifier.location, name, zero_forbidden);
      }

      if !format_modifier_applies(&modifier.kind, &leaves) {
        self.add_error(
          format!("Format modifier `{name}` is not applicable to type '{source_type}'"),
          &modifier.location,
        );
      }
    }

    if has_places && has_significant {
      self.add_error(
        "`places` and `significant` are mutually exclusive".to_string(),
        &clause.location,
      );
    }
    if has_summary && (has_group || has_limit) {
      self.add_error(
        "`summary` cannot be combined with `limit` or `group` in the same format clause"
          .to_string(),
        &clause.location,
      );
    }
    if padding_zeros && left_or_center {
      self.add_error(
        "`padding zeros` is only valid with right alignment".to_string(),
        &clause.location,
      );
    }
  }

  /// Validate one bounded operand of `width`/`places`/`significant`/`limit`/`group`.
  fn validate_format_operand(
    &mut self,
    operand: &Expr,
    location: &SourceLocation,
    modifier_name: &str,
    zero_forbidden: bool,
  ) {
    let previous_context = self.current_assignment_type.take();
    self.current_assignment_type = Some("u32".to_string());
    self.visit_expr(operand);
    self.current_assignment_type = previous_context;
    let operand_type = self.expr_type_with_context(operand, Some("u32"));
    if operand_type != "u32" {
      self.add_error(
        format!("`{modifier_name}` requires a unitless `u32` operand, got '{operand_type}'"),
        location,
      );
    }
    let unit = self.expr_unit(operand);
    if !matches!(unit, ExprUnit::Unitless) {
      self.add_error(
        format!(
          "`{modifier_name}` operand must be unitless (got {})",
          unit.display()
        ),
        location,
      );
    }
    if let Some(value) = self.format_constant_int(operand) {
      if value < 0 {
        self.add_error(
          format!("`{modifier_name}` operand must be a non-negative `u32`, got {value}"),
          location,
        );
      } else if zero_forbidden && value == 0 {
        self.add_error(
          format!("A constant `{modifier_name} 0` is not allowed"),
          location,
        );
      }
    }
  }

  /// Compile-time integer value of a modifier operand, if it folds to one.
  ///
  /// A literal, an arithmetic expression over literals, or an effectively
  /// constant binding is constant for this check. A parameter or a variable
  /// that can be reassigned is not, so `group (a - a)` with runtime `a` is a
  /// computed zero checked at run time, while `group (4 - 4)` is a compile-time
  /// error.
  fn format_constant_int(&mut self, operand: &Expr) -> Option<i128> {
    if !self.is_constant_format_expression(operand) {
      return None;
    }
    if let Some(value) = UnitAnalyzer::try_extract_int_value(operand) {
      return Some(value as i128);
    }
    match self.expr_const_value_typed(operand, Some("u32")) {
      EvalResult::Value(ConstValue::Int(value)) => Some(value as i128),
      EvalResult::Value(ConstValue::Uint(value)) => Some(value as i128),
      _ => None,
    }
  }

  /// True when an expression is compile-time constant for a modifier operand:
  /// literals, arithmetic over constants, and effectively constant bindings.
  fn is_constant_format_expression(&self, expr: &Expr) -> bool {
    match expr {
      Expr::IntLiteral(_) | Expr::UintLiteral(_) | Expr::HexLiteral(_) => true,
      Expr::Identifier(id) => {
        self.symbols.is_effectively_constant_binding(id.name())
          && self
            .symbols
            .lookup_variable_const_value(id.name())
            .is_some()
      }
      Expr::Grouped(inner) => self.is_constant_format_expression(inner),
      Expr::Unary(un) => {
        matches!(un.operator, UnaryOp::Neg | UnaryOp::Invert)
          && self.is_constant_format_expression(&un.operand)
      }
      Expr::Binary(bin) => {
        matches!(
          bin.operator,
          BinaryOp::Add
            | BinaryOp::Sub
            | BinaryOp::Mul
            | BinaryOp::Div
            | BinaryOp::Mod
            | BinaryOp::BitAnd
            | BinaryOp::BitOr
            | BinaryOp::BitXor
            | BinaryOp::UnsignedLeftShift
            | BinaryOp::UnsignedRightShift
        ) && self.is_constant_format_expression(&bin.left)
          && self.is_constant_format_expression(&bin.right)
      }
      _ => false,
    }
  }

  /// Collect every leaf value category reachable through a type's embedded
  /// values, following references, optionals, arrays, lexicons, composite
  /// fields, and enum variant fields.
  fn format_leaves(&self, type_str: &str) -> Vec<FormatLeaf> {
    let mut leaves = Vec::new();
    let mut seen = std::collections::HashSet::new();
    self.collect_format_leaves(type_str, &mut leaves, &mut seen, 0);
    leaves
  }

  fn collect_format_leaves(
    &self,
    type_str: &str,
    leaves: &mut Vec<FormatLeaf>,
    seen: &mut std::collections::HashSet<String>,
    depth: usize,
  ) {
    if depth > 64 {
      leaves.push(FormatLeaf::Unsupported);
      return;
    }
    let ty = type_str.trim();
    if ty.is_empty() || ty == "unknown" || ty == "nothing" || ty == "void" {
      return;
    }
    if let Some((_, inner)) = TypeInference::strip_reference_prefix(ty) {
      self.collect_format_leaves(inner, leaves, seen, depth + 1);
      return;
    }
    // A lexicon whose value type is optional ends in `?`; check the lexicon
    // spelling first so it is not mistaken for an optional of the lexicon.
    if let Some((_, value_type)) = lexicon_type_parts(ty) {
      self.collect_format_leaves(value_type, leaves, seen, depth + 1);
      return;
    }
    if TypeInference::is_optional_type(ty) {
      let inner = TypeInference::optional_inner_type(ty).trim();
      self.collect_format_leaves(inner, leaves, seen, depth + 1);
      return;
    }
    if is_array_type_str(ty) {
      if let Some(element) = TypeInference::dynamic_array_element_type(ty) {
        self.collect_format_leaves(element, leaves, seen, depth + 1);
      } else {
        leaves.push(FormatLeaf::Unsupported);
      }
      return;
    }
    let leaf = match ty {
      "i8" | "i16" | "i32" | "i64" => Some(FormatLeaf::SignedInt),
      "u8" | "u16" | "u32" | "u64" => Some(FormatLeaf::UnsignedInt),
      "f16" | "f32" | "f64" => Some(FormatLeaf::Float),
      "bool" => Some(FormatLeaf::Bool),
      "char" => Some(FormatLeaf::Char),
      "byte" => Some(FormatLeaf::Byte),
      "text" => Some(FormatLeaf::Text),
      "binary" => Some(FormatLeaf::Binary),
      "pointer" | "ptr" => Some(FormatLeaf::Pointer),
      _ => None,
    };
    if let Some(leaf) = leaf {
      leaves.push(leaf);
      return;
    }

    let variants = self.symbols.get_enum_variants(ty);
    if !variants.is_empty() {
      if !seen.insert(ty.to_string()) {
        return;
      }
      for (variant_type, _) in variants {
        if let Some(definition) = self.symbols.lookup_type(&variant_type) {
          for (field_name, field_type, _, _, _) in definition.fields {
            if field_name == "__discriminant" {
              continue;
            }
            self.collect_format_leaves(&field_type, leaves, seen, depth + 1);
          }
        } else {
          leaves.push(FormatLeaf::Unsupported);
        }
      }
      return;
    }

    if let Some(definition) = self.symbols.lookup_type(ty) {
      if !seen.insert(ty.to_string()) {
        return;
      }
      for (_, field_type, _, _, _) in definition.fields {
        self.collect_format_leaves(&field_type, leaves, seen, depth + 1);
      }
      return;
    }

    leaves.push(FormatLeaf::Unsupported);
  }

  /// Validate a resize target and return the dynamic-array type it denotes.
  ///
  /// A resize needs an **owning** binding: a reference (including a `ref`
  /// parameter) cannot resize the caller's array, a moved-from variable owns
  /// nothing, and a live reference freezes the path. An indexed target walks
  /// whole array layers, so a jagged row (`rows[1]`) is a target while a
  /// rectangular partial index (`m[2]`) is a stored sub-array, not an owning
  /// binding, and is rejected.
  fn check_resize_target(
    &mut self,
    target: &Spanned<Vec<String>>,
    indices: &[Expr],
    location: &SourceLocation,
  ) -> Option<String> {
    let root = target.node.first()?.clone();
    if !self.symbols.is_variable_defined(&root) {
      self.add_error(
        format!("resize target '{root}' is not a variable"),
        location,
      );
      return None;
    }

    let declared_type = self.symbols.lookup_var_type(&root)?;
    let path_walk = self.walk_target_path(&target.node, indices);
    if let Some((readonly, _)) = Self::ref_wrapper(&declared_type) {
      let capability = if readonly { "readonly " } else { "" };
      self.add_error(
        format!(
          "a `{capability}ref of` value cannot be resized: `grow` / `shrink` need an owning \
           binding (LDP-0013 §3.1.4)"
        ),
        location,
      );
      return None;
    }
    if path_walk.dereferenced_reference {
      let capability = if path_walk.readonly_deref {
        "readonly "
      } else {
        ""
      };
      self.add_error(
        format!(
          "a `{capability}ref of` value cannot be resized: `grow` / `shrink` need an owning \
           binding (LDP-0013 §3.1.4)"
        ),
        location,
      );
      return None;
    }
    if let Some((readonly, _)) = path_walk.final_type.as_deref().and_then(Self::ref_wrapper) {
      let capability = if readonly { "readonly " } else { "" };
      self.add_error(
        format!(
          "a `{capability}ref of` value cannot be resized: `grow` / `shrink` need an owning \
           binding (LDP-0013 §3.1.4)"
        ),
        location,
      );
      return None;
    }
    if self.flow.moved.contains(&root) {
      self.add_error(
        format!(
          "variable '{root}' was moved by an earlier `return`, so resizing it is a \
           use-after-move (LDP-0003 §3.1.2)"
        ),
        location,
      );
      return None;
    }

    // An `inline` field is the struct's own bytes fixed by the declared extents;
    // it has no descriptor, a pointer, or a capacity to resize (LDP-0003 §3.2.1).
    if self.inline_field_path_extents(&target.node).is_some() {
      self.add_error(
        format!(
          "'{}' is an `inline` field: its bytes are fixed by the declared extents and it has \
           no descriptor to resize (LDP-0003 §3.2.1)",
          target.node.join(".")
        ),
        location,
      );
      return None;
    }

    if target.node.len() == 1 && indices.is_empty() && self.frozen_roots.contains_key(&root) {
      self.add_error(
        format!(
          "cannot resize '{root}' while a reference to it is live; the reference \
           would dangle (LDP-0003 §3.1.4)"
        ),
        location,
      );
      return None;
    }
    self.check_frozen_path_write(&target.node, indices, location);
    self.record_shared_mutation(&target.node, indices, location);

    let base_type = if target.node.len() > 1 {
      match self.field_path_type(&target.node) {
        Some(field_type) => field_type,
        None => {
          self.add_error(
            format!("cannot resolve resize target '{}'", target.node.join(".")),
            location,
          );
          return None;
        }
      }
    } else {
      declared_type
    };

    // Walk whole array layers with the index chain. Consuming fewer indices
    // than a layer's rank is a rectangular partial index, which is a stored
    // sub-array, not an owning binding (LDP-0003 §2.1.7).
    let mut current = base_type;
    let mut remaining = indices.len();
    while remaining > 0 {
      let Some(rank) = TypeInference::dynamic_array_rank(&current) else {
        self.add_error(
          format!(
            "resize target '{}' is indexed past its innermost array",
            target.node.join(".")
          ),
          location,
        );
        return None;
      };
      if remaining < rank as usize {
        self.add_error(
          format!(
            "'{}' is a stored sub-array of the rectangular block, not an owning binding; \
             resize the whole array with `… dimension d of …` (LDP-0003 §2.1.7, §2.1.8)",
            target.node.join(".")
          ),
          location,
        );
        return None;
      }
      let element = TypeInference::dynamic_array_element_type(&current)?;
      current = element.to_string();
      remaining -= rank as usize;
    }

    if TypeInference::dynamic_array_rank(&current).is_none() {
      self.add_error(
        format!(
          "resizing requires an owning dynamic array, but '{}' has type '{current}'",
          target.node.join(".")
        ),
        location,
      );
      return None;
    }
    Some(current)
  }

  /// Check the amount: a `u64` count in `<elements>`, never negative.
  fn check_resize_amount(&mut self, amount: &Expr, location: &SourceLocation) {
    if Self::is_negative_amount(amount) {
      self.add_error(
        "a resize amount cannot be negative; the amount is `u64 in <elements>` \
         (LDP-0003 §2.1.8)"
          .to_string(),
        location,
      );
      return;
    }
    let amount_type = self.expr_type_with_context(amount, Some("u64"));
    if amount_type != "u64" && amount_type != "unknown" {
      self.add_error(
        format!(
          "the resize amount must be `u64 in <elements>`; got '{amount_type}'. \
           Widen it explicitly: `(n as u64)` (LDP-0003 §2.1.8)"
        ),
        location,
      );
    }
    let amount_unit = self.expr_unit(amount);
    let expected = ExprUnit::from_string("elements");
    if !amount_unit.is_unitless() && !ExprUnit::same_unit(&expected, &amount_unit) {
      self.add_error(
        format!(
          "the resize amount is a count, but the expression has unit {}; expected \
           <elements> (LDP-0003 §2.1.8)",
          amount_unit.display()
        ),
        location,
      );
    }
  }

  /// Statically check a rectangular grow's **value-form** initialiser against
  /// the target's known shape.
  ///
  /// The value supplies the added extent along the grown dimension, so only the
  /// other dimensions can mismatch. A rank-`(r-1)` value is the singleton-slice
  /// form and adds one row or plane (LDP-0003 §2.1.8); its dimensions map around
  /// the grown one. The runtime check covers every case that is not statically
  /// known.
  fn check_rectangular_grow_value_shape(
    &mut self,
    dimension: u64,
    rank: u64,
    value: &Expr,
    target_shape: Option<&[u64]>,
    location: &SourceLocation,
  ) {
    let Some(target) = target_shape else {
      return;
    };
    let mut operand = value;
    while let Expr::Grouped(inner) = operand {
      operand = inner;
    }
    let Expr::ArrayLiteral(literal) = operand else {
      return;
    };
    if literal.fill.is_some() {
      return;
    }
    let Some(shape) = Self::array_literal_shape(literal) else {
      // A ragged literal is reported by the rectangular-literal checks.
      return;
    };
    let dimension_index = (dimension - 1) as usize;
    let slice = shape.len() + 1 == rank as usize;
    if !slice && shape.len() != rank as usize {
      self.add_error(
        format!(
          "the initialiser for growing dimension {dimension} must have rank {rank} or be a \
           rank-{} slice, got rank {} (LDP-0003 §2.1.8)",
          rank - 1,
          shape.len()
        ),
        location,
      );
      return;
    }
    for (index, extent) in shape.iter().enumerate() {
      // The value's own dimension for the grown extent supplies the amount and is
      // therefore unconstrained; a slice has no such dimension at all.
      let target_index = if slice && index >= dimension_index {
        index + 1
      } else {
        index
      };
      if target_index == dimension_index {
        continue;
      }
      let Some(expected) = target.get(target_index) else {
        continue;
      };
      if extent != expected {
        self.add_error(
          format!(
            "the initialiser's extent along dimension {} is {extent}, but the target's \
             extent is {expected} (LDP-0003 §2.1.8)",
            target_index + 1
          ),
          location,
        );
        return;
      }
    }
  }

  /// The initialiser must be the target array's type, an optional one (`nothing`
  /// skips the grow), or — for a rectangular grow with `k == 1` — the
  /// rank-`(r-1)` singleton slice (LDP-0003 §2.1.8). A literal is typed by
  /// context and its element types are checked by the ordinary expression
  /// visitor.
  fn check_resize_init_type(
    &mut self,
    value: &Expr,
    target_type: &str,
    slice_type: Option<&str>,
    location: &SourceLocation,
  ) {
    // `nothing` skips the grow; a literal is typed by its context and its
    // element types are checked by the ordinary expression visitor.
    if matches!(value, Expr::NothingExpr | Expr::ArrayLiteral(_)) {
      return;
    }
    let actual = self.expr_type_with_context(value, Some(target_type));
    let actual_inner = TypeInference::optional_inner_type(&actual);
    let acceptable = actual == target_type
      || actual == "unknown"
      || actual_inner == target_type
      || slice_type.is_some_and(|slice| actual == slice || actual_inner == slice);
    if !acceptable {
      let expected = match slice_type {
        Some(slice) => format!(
          "'{target_type}', '{target_type}?', or the singleton-slice form \
           '{slice}' / '{slice}?'"
        ),
        None => format!("'{target_type}' or '{target_type}?'"),
      };
      self.add_error(
        format!("`grow` initialiser type mismatch: expected {expected}, got '{actual}'"),
        location,
      );
    }
  }

  /// Statically check a rank-1 grow's initialiser against a literal amount.
  fn check_rank_one_grow_shape(&mut self, amount: &Expr, value: &Expr, location: &SourceLocation) {
    let Some(added) = Self::literal_count(amount) else {
      return;
    };
    // A zero amount is a no-op: the initialiser is neither evaluated nor
    // shape-checked (LDP-0003 §2.1.8).
    if added == 0 {
      return;
    }
    let Expr::ArrayLiteral(literal) = value else {
      return;
    };
    if let (Some(count_expr), Some(_)) = (&literal.fill_count, &literal.fill) {
      if let Some(stated) = Self::literal_count(count_expr)
        && stated != added
      {
        self.add_error(
          format!(
            "`grow … by {added}` needs exactly {added} new elements, but the fill states \
             {stated}"
          ),
          location,
        );
      }
      return;
    }
    if literal.fill.is_some() {
      self.add_error(
        "`[fill with …]` cannot initialise a grow; use `[fill N elements with …]` \
         (LDP-0003 §2.1.13)"
          .to_string(),
        location,
      );
      return;
    }
    let actual = literal.elements.len() as u64;
    if actual != added {
      self.add_error(
        format!(
          "`grow … by {added}` needs {added} new elements, but the initialiser has \
           {actual}"
        ),
        location,
      );
    }
  }

  /// Statically check a rectangular grow's initialiser shape against a literal
  /// amount: extent `k` along the grown dimension, and rank `r` (or the rank-
  /// `(r-1)` slice form when `k == 1`). Other extents are runtime values.
  fn check_rectangular_grow_shape(
    &mut self,
    dimension: u64,
    rank: u64,
    amount: &Expr,
    value: &Expr,
    location: &SourceLocation,
  ) {
    let Some(added) = Self::literal_count(amount) else {
      return;
    };
    // A zero amount is a no-op: the initialiser is neither evaluated nor
    // shape-checked (LDP-0003 §2.1.8).
    if added == 0 {
      return;
    }
    let Expr::ArrayLiteral(literal) = value else {
      return;
    };
    if literal.fill.is_some() {
      // A fill is typed by context, so its shape comes from the new block.
      return;
    }
    let Some(shape) = Self::array_literal_shape(literal) else {
      self.add_error(
        format!("the initialiser for growing dimension {dimension} must be a rectangular block"),
        location,
      );
      return;
    };
    let dimension_index = (dimension - 1) as usize;
    let full_rank_matches =
      shape.len() == rank as usize && shape.get(dimension_index) == Some(&added);
    let slice_matches = added == 1 && shape.len() == rank as usize - 1;
    if !full_rank_matches && !slice_matches {
      let expected = if added == 1 {
        format!(
          "rank {rank} with extent 1 along dimension {dimension}, or a rank-{} slice",
          rank - 1
        )
      } else {
        format!("rank {rank} with extent {added} along dimension {dimension}")
      };
      self.add_error(
        format!(
          "the initialiser has shape {}, but growing dimension {dimension} by {added} \
           needs {expected}",
          Self::render_extents(&shape)
        ),
        location,
      );
    }
  }

  /// A non-negative integer literal, if the expression is one.
  fn literal_count(expr: &Expr) -> Option<u64> {
    match expr {
      Expr::IntLiteral(lit) if lit.value >= 0 => Some(lit.value as u64),
      Expr::UintLiteral(lit) => Some(lit.value),
      Expr::Grouped(inner) => Self::literal_count(inner),
      _ => None,
    }
  }

  /// True when a resize amount is syntactically negative.
  fn is_negative_amount(expr: &Expr) -> bool {
    match expr {
      Expr::IntLiteral(lit) => lit.value < 0,
      Expr::Unary(unary) if matches!(unary.operator, UnaryOp::Neg) => {
        matches!(&*unary.operand, Expr::IntLiteral(_) | Expr::UintLiteral(_))
      }
      Expr::Grouped(inner) => Self::is_negative_amount(inner),
      _ => false,
    }
  }

  /// The declared extents when `path` denotes an `inline` array field of a struct
  /// variable, walking intermediate field types. `None` otherwise.
  ///
  /// Used to reject a whole-field assignment (`s.values = ...`), which needs the
  /// synthesised array view (LDP-0003).
  fn inline_field_path_extents(&self, path: &[String]) -> Option<Vec<u64>> {
    let (root, rest) = path.split_first()?;
    if rest.is_empty() {
      return None;
    }
    let mut current_type = self.symbols.lookup_var_type(root)?;
    for (index, segment) in rest.iter().enumerate() {
      let effective = Self::effective_type_through_reference(&current_type);
      let type_name = match effective.rsplit_once('.') {
        Some((_, simple)) => simple.to_string(),
        None => effective,
      };
      if index + 1 == rest.len() {
        return self
          .inline_array_fields
          .get(&type_name)?
          .get(segment)
          .cloned();
      }
      let type_info = self.symbols.lookup_type(&type_name)?;
      current_type = type_info
        .fields
        .iter()
        .find(|(name, ..)| name == segment)
        .map(|(_, ty, ..)| ty.clone())?;
    }
    None
  }

  /// The declared type of the field path `path` (root variable plus field names),
  /// when every segment resolves through a `type` definition.
  fn field_path_type(&self, path: &[String]) -> Option<String> {
    let (root, rest) = path.split_first()?;
    if rest.is_empty() {
      return None;
    }
    let mut current_type = self.symbols.lookup_var_type(root)?;
    for segment in rest {
      // Project through a reference wrapper at any step: `r.field` on a
      // `ref of Sample` reads the origin's field type (LDP-0013 §3.1.4).
      let effective = Self::effective_type_through_reference(&current_type);
      let type_name = match effective.rsplit_once('.') {
        Some((_, simple)) => simple.to_string(),
        None => effective,
      };
      let type_info = self.symbols.lookup_type(&type_name)?;
      current_type = type_info
        .fields
        .iter()
        .find(|(name, ..)| name == segment)
        .map(|(_, ty, ..)| ty.clone())?;
    }
    Some(current_type)
  }

  /// Validate the arguments of a type-constructor call against the type's
  /// `inline` fields.
  ///
  /// An `inline` field has no descriptor: its element bytes *are* the field's
  /// storage, so the argument must be an array literal whose shape matches the
  /// declared extents. Anything else — an owning array's descriptor, another
  /// inline field, a call result — would be read as raw element bytes, so it is
  /// rejected (LDP-0003 §3.2.1).
  fn check_inline_field_constructor_args(&mut self, fn_call: &FnCall) {
    let Some(type_name) = fn_call.target.node.last() else {
      return;
    };
    if self.symbols.lookup_type(type_name).is_none() {
      return;
    }
    let Some(fields) = self.inline_array_fields.get(type_name).cloned() else {
      return;
    };
    let Some(type_info) = self.symbols.lookup_type(type_name) else {
      return;
    };
    for (index, (field_name, _field_type, _unit, _private, _is_inline)) in
      type_info.fields.iter().enumerate()
    {
      let Some(extents) = fields.get(field_name) else {
        continue;
      };
      let Some(argument) = fn_call.arguments.get(index) else {
        continue;
      };
      let shape = match argument {
        Expr::ArrayLiteral(lit) => Self::array_literal_shape(lit),
        Expr::Grouped(inner) => match inner.as_ref() {
          Expr::ArrayLiteral(lit) => Self::array_literal_shape(lit),
          _ => None,
        },
        _ => None,
      };
      let rendered = Self::render_extents(extents);
      let location = match argument {
        Expr::Grouped(inner) => self.expr_location(inner),
        other => self.expr_location(other),
      };
      match shape {
        Some(actual) if actual == *extents => {}
        Some(actual) => {
          let actual_rendered = Self::render_extents(&actual);
          self.add_error(
            format!(
              "inline field '{field_name}' of '{type_name}' declares {rendered} elements, but the \
               initialiser has shape {actual_rendered}"
            ),
            &location,
          );
        }
        None => {
          let is_literal = match argument {
            Expr::ArrayLiteral(_) => true,
            Expr::Grouped(inner) => matches!(inner.as_ref(), Expr::ArrayLiteral(_)),
            _ => false,
          };
          let detail = if is_literal {
            "the initialiser is not a rectangular literal of that shape"
          } else {
            "the initialiser is not an array literal; passing an array value needs the \
             synthesised view (LDP-0003)"
          };
          self.add_error(
            format!(
              "inline field '{field_name}' of '{type_name}' declares {rendered} elements, but \
               {detail}"
            ),
            &location,
          );
        }
      }
    }
  }

  /// True for the source spellings of Lale's integer types.
  /// True for an integer subscript type (LDP-0003 §2.1.4). `byte` is a raw
  /// octet, deliberately not a number, so it is not an integer type.
  fn is_integer_type_name(name: &str) -> bool {
    matches!(
      name,
      "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64"
    )
  }

  /// Render extents in the source's own words: `3`, or `2 by 3`.
  fn render_extents(extents: &[u64]) -> String {
    if extents.is_empty() {
      "?".to_string()
    } else {
      extents
        .iter()
        .map(|extent| extent.to_string())
        .collect::<Vec<_>>()
        .join(" by ")
    }
  }

  /// The rectangular extents of an array literal, outermost first.
  ///
  /// Returns `None` when the literal is not rectangular (a row of a different
  /// length, or a non-literal at a nesting level that needs one) or uses the
  /// fill form, whose extent comes from the resolved type rather than the
  /// literal.
  fn array_literal_shape(lit: &ArrayLiteral) -> Option<Vec<u64>> {
    if lit.fill.is_some() {
      return None;
    }
    let mut shape = vec![lit.elements.len() as u64];
    let mut nested: Option<Vec<u64>> = None;
    for element in &lit.elements {
      let Expr::ArrayLiteral(inner) = element else {
        // A mix of nested and scalar elements is not rectangular.
        if nested.is_some() {
          return None;
        }
        continue;
      };
      let inner_shape = Self::array_literal_shape(inner)?;
      match &nested {
        Some(existing) if *existing != inner_shape => return None,
        Some(_) => {}
        None => nested = Some(inner_shape),
      }
    }
    if let Some(inner) = nested {
      shape.extend(inner);
    }
    Some(shape)
  }

  /// Rendered type of `object_type`'s field `field`, when the object is a user
  /// type that declares it. Used to type an indexed field target such as
  /// `obj.values[i]` (LDP-0003 §2.1.7).
  fn field_type_of(&self, object_type: &str, field: &str) -> Option<String> {
    self.symbols.lookup_type(object_type).and_then(|info| {
      info
        .fields
        .iter()
        .find(|(name, _, _, _, _)| name == field)
        .map(|(_, ty, _, _, _)| ty.clone())
    })
  }

  /// The declared type string of an `inline` array field of `object_type`.
  ///
  /// `None` when the field is not declared `inline` (or does not exist). An
  /// inline field reads as a **reference** over its own bytes, so its type in
  /// expression position is `ref of <declared>` (LDP-0003 §3.2.2).
  fn inline_field_type(&self, object_type: &str, field: &str) -> Option<String> {
    let inline_fields = self.inline_array_fields.get(object_type).or_else(|| {
      object_type
        .rsplit('.')
        .next()
        .and_then(|simple| self.inline_array_fields.get(simple))
    })?;
    if !inline_fields.contains_key(field) {
      return None;
    }
    self.field_type_of(object_type, field)
  }

  /// True when `expr` is a place rooted at stored storage: an identifier, or a
  /// field/member/index chain over one. Rooting at a call result or a literal
  /// makes it a temporary, which no reference may name (LDP-0003 §3.1.4).
  fn is_stored_place(expr: &Expr) -> bool {
    match expr {
      Expr::Identifier(_) => true,
      Expr::Grouped(inner) => Self::is_stored_place(inner),
      Expr::MemberAccess(access) => Self::is_stored_place(&access.object),
      Expr::ArrayIndex(index) => Self::is_stored_place(&index.array),
      _ => false,
    }
  }

  /// True when `expr` is a read of an `inline` array field.
  fn is_inline_field_access(&mut self, expr: &Expr) -> bool {
    match expr {
      Expr::MemberAccess(acc) => {
        let object_type = self.expr_type(&acc.object);
        let effective = Self::effective_type_through_reference(&object_type);
        self
          .inline_field_type(&effective, &acc.member.node)
          .is_some()
      }
      Expr::Grouped(inner) => self.is_inline_field_access(inner),
      _ => false,
    }
  }

  /// Strip a `ref of T` / `readonly ref of T` wrapper. Views are not references
  /// for these checks; `strip_reference_prefix` already limits itself to `ref`.
  fn ref_wrapper(type_str: &str) -> Option<(bool, &str)> {
    TypeInference::strip_reference_prefix(type_str.trim())
  }

  /// True when `type_str` is a `ref of T` / `readonly ref of T` reference.
  fn is_reference_typed_str(type_str: &str) -> bool {
    Self::ref_wrapper(type_str).is_some()
  }

  /// The target type of a reference spelling, as an owned string.
  fn effective_type_through_reference(type_str: &str) -> String {
    match Self::ref_wrapper(type_str) {
      Some((_readonly, target)) => target.to_string(),
      None => type_str.to_string(),
    }
  }

  /// Whether the variable named `name` currently has a reference type.
  fn var_is_reference_typed(&self, name: &str) -> bool {
    self
      .symbols
      .lookup_var_type(name)
      .as_deref()
      .is_some_and(Self::is_reference_typed_str)
  }

  /// True for a reference-typed binding whose origin is not a concrete storage
  /// path (a reference parameter, an unknown reference variable, or an alias
  /// derived from one).
  fn root_is_unknown_reference(&self, root: &str) -> bool {
    self.var_is_reference_typed(root)
      && !matches!(
        self.flow.reference_origins.get(root),
        Some(ReferenceOrigin::Path(_))
      )
  }

  /// Canonicalize a storage path (module-qualified globals become their simple
  /// defining-module name; see LDP-0005 criterion 36).
  fn canonicalize_storage_path(&self, path: &StoragePath) -> StoragePath {
    self.canonical_global_path(path)
  }

  /// The storage paths a write rooted at `path` may actually touch: the path as
  /// written and, when its root is a reference with a known origin, the path
  /// composed with that origin (LDP-0005 rev 38).
  fn resolve_path_candidates(&self, path: &StoragePath) -> Vec<StoragePath> {
    let mut candidates = vec![self.canonicalize_storage_path(path)];
    if let Some(ReferenceOrigin::Path(origin)) = self.flow.reference_origins.get(&path.root) {
      let resolved = self.canonicalize_storage_path(&origin.compose(&path.steps));
      if !candidates.contains(&resolved) {
        candidates.push(resolved);
      }
    }
    candidates
  }

  /// Resolve a storage path through a known reference-variable origin, or keep
  /// its unknown identity when the root is an unknown reference.
  fn resolve_origin_for_path(&self, path: &StoragePath) -> ReferenceOrigin {
    match self.flow.reference_origins.get(&path.root) {
      Some(ReferenceOrigin::Path(origin)) => {
        ReferenceOrigin::Path(self.canonicalize_storage_path(&origin.compose(&path.steps)))
      }
      Some(ReferenceOrigin::UnknownRoot(identity)) => {
        ReferenceOrigin::UnknownRoot(identity.clone())
      }
      Some(ReferenceOrigin::Unknown) => ReferenceOrigin::Unknown,
      None => {
        if self.var_is_reference_typed(&path.root) {
          ReferenceOrigin::UnknownRoot(path.root.clone())
        } else {
          ReferenceOrigin::Path(self.canonicalize_storage_path(path))
        }
      }
    }
  }

  /// Origin of the operand of `ref to <operand>`.
  fn origin_of_ref_to_operand(&self, operand: &Expr) -> ReferenceOrigin {
    if Self::static_literal_reference_type(operand).is_some() {
      return ReferenceOrigin::Unknown;
    }
    let Some(path) = StoragePath::of_expr(operand) else {
      return ReferenceOrigin::Unknown;
    };
    self.resolve_origin_for_path(&path)
  }

  /// Origin of an expression whose value is a reference (`ref to x`, a
  /// reference variable, or a copy of one).
  fn origin_of_reference_expr(&self, expr: &Expr) -> ReferenceOrigin {
    match expr {
      Expr::Grouped(inner) => self.origin_of_reference_expr(inner),
      Expr::Unary(un) if matches!(un.operator, UnaryOp::RefTo) => {
        self.origin_of_ref_to_operand(&un.operand)
      }
      Expr::Identifier(id) => {
        let name = id.name();
        match self.flow.reference_origins.get(name) {
          Some(origin) => origin.clone(),
          None if self.var_is_reference_typed(name) => {
            ReferenceOrigin::UnknownRoot(name.to_string())
          }
          None => ReferenceOrigin::Unknown,
        }
      }
      // A reference read out of a field or element has an origin the analyzer
      // cannot track statically.
      _ => ReferenceOrigin::Unknown,
    }
  }

  /// Update the tracked origin of a reference-typed binding from its value.
  fn track_reference_origin_from_value(&mut self, name: &str, value: &Expr, ty: &str) {
    if Self::is_reference_typed_str(ty) {
      let origin = self.origin_of_reference_expr(value);
      self.flow.reference_origins.insert(name.to_string(), origin);
    } else {
      self.flow.reference_origins.remove(name);
    }
  }

  /// The origin identities carried by a call argument expression that may be a
  /// reference (an existing reference value or a newly taken `ref to x`).
  fn reference_argument_origins(&mut self, expr: &Expr) -> Vec<ReferenceOrigin> {
    match expr {
      Expr::Grouped(inner) => self.reference_argument_origins(inner),
      Expr::Unary(un) if matches!(un.operator, UnaryOp::RefTo) => {
        vec![self.origin_of_ref_to_operand(&un.operand)]
      }
      Expr::Identifier(id) => {
        let name = id.name();
        match self.flow.reference_origins.get(name) {
          Some(origin) => vec![origin.clone()],
          None if self.var_is_reference_typed(name) => {
            vec![ReferenceOrigin::UnknownRoot(name.to_string())]
          }
          None => Vec::new(),
        }
      }
      Expr::MemberAccess(_) | Expr::ArrayIndex(_) => {
        let ty = self.expr_type(expr);
        if Self::is_reference_typed_str(&ty) {
          vec![ReferenceOrigin::Unknown]
        } else {
          Vec::new()
        }
      }
      _ => Vec::new(),
    }
  }

  /// Walk the declared type of a target path (`root.fields... [indices]`),
  /// looking through reference wrappers and recording what the write touches.
  fn walk_target_path(&self, target_node: &[String], indices: &[Expr]) -> PathWalk {
    let Some(root) = target_node.first() else {
      return PathWalk::default();
    };
    let Some(root_type) = self.symbols.lookup_var_type(root) else {
      return PathWalk::default();
    };
    let mut walk = PathWalk::default();
    let mut current = root_type.clone();
    let deref_here = |current: &mut String, walk: &mut PathWalk| {
      if let Some((readonly, target)) = Self::ref_wrapper(current) {
        walk.dereferenced_reference = true;
        if readonly {
          walk.readonly_deref = true;
        }
        if reference_target_kind(current) == Some(ReferenceTargetKind::CountCarrying) {
          walk.count_carrying_ref_deref = true;
        }
        if reference_target_is_optional(current) == Some(true) {
          walk.optional_ref_deref = true;
        }
        *current = target.to_string();
      }
    };

    for segment in &target_node[1..] {
      deref_here(&mut current, &mut walk);
      walk.owner_type_before_last_field = Some(current.clone());
      let simple = current
        .rsplit_once('.')
        .map(|(_, simple)| simple)
        .unwrap_or(current.as_str());
      let Some(type_info) = self.symbols.lookup_type(simple) else {
        return walk;
      };
      let Some(field_type) = type_info
        .fields
        .iter()
        .find(|(name, ..)| name == segment)
        .map(|(_, ty, ..)| ty.clone())
      else {
        return walk;
      };
      current = field_type;
    }

    for _ in indices {
      deref_here(&mut current, &mut walk);
      current = TypeInference::index_result_type(&current, 1);
    }
    walk.final_type = Some(current);
    walk.declared_root_type = Some(root_type);
    walk
  }

  /// True when `expr` reads through (dereferences) a `readonly ref` holder at
  /// some point in its projection chain. The reference value itself is not a
  /// dereference; member access and indexing are.
  fn expr_reads_through_readonly_reference(&mut self, expr: &Expr) -> bool {
    match expr {
      Expr::Grouped(inner) => self.expr_reads_through_readonly_reference(inner),
      Expr::Conversion(conv) => self.expr_reads_through_readonly_reference(&conv.operand),
      Expr::MemberAccess(access) => {
        let object_type = self.expr_type(&access.object);
        match Self::ref_wrapper(&object_type) {
          Some((readonly, _)) if readonly => true,
          Some(_) => false,
          None => self.expr_reads_through_readonly_reference(&access.object),
        }
      }
      Expr::ArrayIndex(index) => {
        let object_type = self.expr_type(&index.array);
        match Self::ref_wrapper(&object_type) {
          Some((readonly, _)) if readonly => true,
          Some(_) => false,
          None => self.expr_reads_through_readonly_reference(&index.array),
        }
      }
      _ => false,
    }
  }

  /// True when `origin` (the operand of a `ref to`) has a count-carrying target,
  /// which activates the taken/freeze and shared-global eligibility rules.
  /// Storage references (scalars, structs, enums, optionals, lexicons) do not
  /// freeze their origin (LDP-0013 §3.1.4).
  fn ref_to_origin_is_count_carrying(&mut self, origin: &Expr) -> bool {
    if Self::static_literal_reference_type(origin).is_some() {
      return false;
    }
    let origin_type = self.expr_type(origin);
    let reference_type = match Self::ref_wrapper(&origin_type) {
      Some(_) => origin_type,
      None => format!("ref of {origin_type}"),
    };
    reference_target_kind(&reference_type) == Some(ReferenceTargetKind::CountCarrying)
  }

  /// Freeze the origin of a **bound** `ref to` (LDP-0003 §3.1.4, §8.1.2).
  ///
  /// The value being bound may carry the reference inside a `type` value —
  /// `Holder(ref to xs)` — so the walk descends into constructor arguments,
  /// member/index chains, and array literals. Two marks are recorded per origin:
  /// the root, which may not be reassigned as a whole, and — when the origin is a
  /// sub-object — its field/index path, whose overwrite would leave the reference
  /// dangling.
  ///
  /// A **transient** reference does not set the mark (§3.1.4): the operand of
  /// `copy of` is consumed to build an owned copy, and an ordinary call argument
  /// is consumed by the call, so the walk stops at both.
  fn freeze_reference_binding(&mut self, value: &Expr, location: &SourceLocation) {
    self.freeze_stored_references(value, location);
  }

  /// Recursive worker for [`Self::freeze_reference_binding`].
  fn freeze_stored_references(&mut self, value: &Expr, location: &SourceLocation) {
    match value {
      Expr::Unary(unary) => match unary.operator {
        UnaryOp::RefTo => {
          if self.ref_to_origin_is_count_carrying(&unary.operand) {
            self.freeze_reference_origin(&unary.operand, location);
          }
        }
        UnaryOp::CopyOf => {}
        _ => {}
      },
      Expr::Grouped(inner) => self.freeze_stored_references(inner, location),
      Expr::FnCallExpr(call) => {
        // A constructor stores its arguments in the value it builds; an ordinary
        // call consumes a transient reference for the duration of the call.
        if self.is_value_constructor(call) {
          for argument in &call.arguments {
            self.freeze_stored_references(argument, location);
          }
        }
      }
      Expr::MemberAccess(access) => self.freeze_stored_references(&access.object, location),
      Expr::ArrayIndex(index) => self.freeze_stored_references(&index.array, location),
      Expr::ArrayLiteral(array) => {
        for element in &array.elements {
          self.freeze_stored_references(element, location);
        }
        if let Some(fill) = &array.fill {
          self.freeze_stored_references(fill, location);
        }
      }
      _ => {}
    }
  }

  /// True when a call builds a value from its arguments — a `type` constructor or
  /// an enum variant constructor. A reference argument to such a call is stored
  /// in the result, so it is a binding subject to the freeze (LDP-0003 §3.1.4).
  fn is_value_constructor(&self, call: &FnCall) -> bool {
    let name = match call.target.node.last() {
      Some(name) => name.as_str(),
      None => return false,
    };
    if self.symbols.lookup_type(name).is_some() {
      return true;
    }
    // Enum variant constructors are registered as functions whose result is the
    // enum; the result carries a reference when a variant does.
    let resolved = self.resolve_fn_name(name);
    match self.symbols.lookup_function_return_type(&resolved) {
      Ok(Some(return_type)) => self.type_contains_reference(&return_type),
      Ok(None) => false,
      Err(e) => ice!(
        "constructor check: return-type lookup failed for '{}': {}",
        name,
        e
      ),
    }
  }

  /// Record the two freeze marks for one count-carrying `ref to` origin.
  fn freeze_reference_origin(&mut self, origin: &Expr, location: &SourceLocation) {
    if let Some(root) = lvalue_root_name(origin) {
      self
        .frozen_roots
        .entry(root)
        .or_insert_with(|| location.clone());
    }
    if let Some(path) = StoragePath::of_expr(origin)
      && !path.steps.is_empty()
    {
      for candidate in self.resolve_path_candidates(&path) {
        if !candidate.steps.is_empty() && !self.frozen_paths.contains(&candidate) {
          self.frozen_paths.push(candidate);
        }
      }
    }
  }

  /// Reject a write that overwrites a sub-object a live reference points at.
  ///
  /// The check is conservative and one-way: any binding earlier in the function
  /// freezes the rest of it, and an unknown (runtime) index matches every
  /// element of its root. A **longer** target path writes inside the referenced
  /// object, which the reference permits (LDP-0003 §3.1.4, §8.1.2).
  fn check_frozen_path_write(
    &mut self,
    target_node: &[String],
    indices: &[Expr],
    location: &SourceLocation,
  ) {
    let Some(target) = StoragePath::of_target(target_node, indices) else {
      return;
    };
    // Whole-variable reassignment is the root freeze; it reports on its own.
    if target.steps.is_empty() {
      return;
    }
    let candidates = self.resolve_path_candidates(&target);
    if candidates.iter().any(|candidate| {
      self
        .frozen_paths
        .iter()
        .any(|frozen| candidate.overwrites(frozen))
    }) {
      self.add_error(
        format!(
          "cannot reassign '{}' while a reference to it is live; the reference would dangle \
           (LDP-0013 §3.1.4)",
          Self::render_assignment_path(target_node, indices)
        ),
        location,
      );
    }
  }

  /// Reject a whole-origin write through a storage reference that overwrites a
  /// sub-object frozen by a live count-carrying reference.
  fn check_frozen_storage_path(&mut self, path: &StoragePath, location: &SourceLocation) {
    if self
      .frozen_paths
      .iter()
      .any(|frozen| path.overwrites(frozen))
    {
      self.add_error(
        format!(
          "cannot replace '{}' while a reference to it is live; the reference would dangle \
           (LDP-0013 §3.1.4)",
          Self::render_storage_path(path)
        ),
        location,
      );
    }
  }

  /// Render a storage path for a diagnostic (`g`, `g.name`, `xs[2]`).
  fn render_storage_path(path: &StoragePath) -> String {
    let mut text = path.root.clone();
    for step in &path.steps {
      match step {
        PathStep::Field(field) => {
          text.push('.');
          text.push_str(field);
        }
        PathStep::Index(Some(index)) => text.push_str(&format!("[{index}]")),
        PathStep::Index(None) => text.push_str("[?]"),
      }
    }
    text
  }

  /// Render an assignment target the way the source wrote it: `p.name`,
  /// `xs[2]`, `rows[i][2]`.
  fn render_assignment_path(target_node: &[String], indices: &[Expr]) -> String {
    let mut text = target_node.join(".");
    for index in indices {
      text.push('[');
      text.push_str(&ExpressionAnalyzer::expr_to_string(index));
      text.push(']');
    }
    text
  }

  /// The concrete storage identity of a resolved [`SharedStorage`]. A suite's
  /// identity carries its name, so two suites never share a mutation set
  /// (`ARCHITECTURE.md §4.5.7c`).
  fn shared_storage_id(&self, storage: SharedStorage) -> SharedStorageId {
    match storage {
      SharedStorage::Global => SharedStorageId::Global,
      SharedStorage::Suite => {
        let suite = match &self.current_suite_name {
          Some(name) => name.clone(),
          None => ice!("suite storage resolved outside a test suite"),
        };
        SharedStorageId::Suite(suite)
      }
    }
  }

  /// Record a write into long-lived storage (LDP-0003 §3.1.4, §8.1.2).
  ///
  /// The write is checked only at the end of the module, because the borrow it
  /// might invalidate may appear in a function visited earlier. Element writes
  /// are recorded too: a borrow of the element itself must see them, while a
  /// borrow of an ancestor ignores a descendant path under the prefix rule.
  fn record_shared_mutation(
    &mut self,
    target_node: &[String],
    indices: &[Expr],
    location: &SourceLocation,
  ) {
    let Some(path) = StoragePath::of_target(target_node, indices) else {
      return;
    };
    // Resolve reference aliases so a write through `r.field` reaches the
    // long-lived origin storage it actually touches.
    for candidate in self.resolve_path_candidates(&path) {
      self.record_shared_mutation_path(&candidate, location);
    }
  }

  /// Record one resolved storage path as a module-wide shared-storage write.
  fn record_shared_mutation_path(&mut self, path: &StoragePath, location: &SourceLocation) {
    let Some(storage) = self.symbols.shared_storage_of(&path.root) else {
      return;
    };
    let storage = self.shared_storage_id(storage);
    self.shared_mutations.push(SharedMutation {
      storage,
      path: path.clone(),
      location: location.clone(),
    });
  }

  /// Record a count-carrying `ref to` whose root is long-lived storage.
  fn record_shared_borrow(&mut self, origin: &Expr, location: &SourceLocation) {
    let Some(raw_path) = StoragePath::of_expr(origin) else {
      return;
    };
    let display = ExpressionAnalyzer::expr_to_string(origin);
    // A module-qualified origin (`ref to math.values`) names an imported global.
    // The module alias is not a variable, so the shared-storage resolver cannot
    // see it; reject it here, because an imported global is never borrowable.
    if let Some(PathStep::Field(member)) = raw_path.steps.first()
      && self.is_module_imported_variable(&raw_path.root, member)
    {
      let path = StoragePath {
        root: member.clone(),
        steps: raw_path.steps[1..].to_vec(),
      };
      self.shared_borrows.push(SharedBorrow {
        storage: SharedStorageId::Global,
        path,
        display,
        linkage: Linkage::Import,
        location: location.clone(),
      });
      return;
    }
    for path in self.resolve_path_candidates(&raw_path) {
      let Some(storage) = self.symbols.shared_storage_of(&path.root) else {
        continue;
      };
      let linkage = match self.symbols.lookup_var_symbol(&path.root) {
        Ok(Some(symbol)) => symbol.linkage,
        Ok(None) => {
          ice!(
            "shared borrow: '{}' resolved as shared storage but has no symbol",
            path.root
          )
        }
        Err(e) => ice!(
          "shared borrow: symbol lookup failed for '{}': {}",
          path.root,
          e
        ),
      };
      let storage = self.shared_storage_id(storage);
      self.shared_borrows.push(SharedBorrow {
        storage,
        path,
        display: display.clone(),
        linkage,
        location: location.clone(),
      });
    }
  }

  /// True when `root.member` names a variable exported by another module — that
  /// is, an imported global reached through a module-qualified path.
  ///
  /// The module alias is not a variable, so neither the shared-storage resolver
  /// nor the ordinary field path sees this case. Exported and imported globals
  /// are categorically un-borrowable (LDP-0003 §3.1.4, §8.1.2).
  fn is_module_imported_variable(&self, root: &str, member: &str) -> bool {
    // A type or a value of that name means this is ordinary member access.
    if self.symbols.lookup_type(root).is_some() || self.symbols.is_variable_defined(root) {
      return false;
    }
    let module_filename = format!("{root}.lale");
    match self.symbols.get_exports(&module_filename) {
      Ok(exports) => exports
        .get(member)
        .is_some_and(|symbol| matches!(symbol.kind, SymbolKind::Variable)),
      Err(e) => ice!(
        "is_module_imported_variable: get_exports('{}') failed: {}",
        module_filename,
        e
      ),
    }
  }

  /// Check every `ref to` into long-lived storage once the module's writes are
  /// known (LDP-0003 §3.1.4, §8.1.2).
  ///
  /// Three conditions make a long-lived origin borrowable: internal linkage, no
  /// exposure the compiler cannot see through (`is_shared`), and no write that
  /// replaces the borrowed path or an ancestor of it anywhere in the module.
  /// Exported and imported globals are categorically un-borrowable, so no other
  /// module can invalidate a borrow that passes this check.
  fn check_shared_storage_borrows(&mut self) {
    let borrows = std::mem::take(&mut self.shared_borrows);
    for borrow in borrows {
      let name = &borrow.display;
      let noun = borrow.storage.noun();
      if borrow.linkage != Linkage::Internal {
        self.add_error(
          format!(
            "a reference cannot be taken to '{name}': the {noun} is exported or imported, so no \
             module can prove its storage stable (LDP-0003 §3.1.4, §8.1.2)"
          ),
          &borrow.location,
        );
        continue;
      }
      if self
        .symbols
        .shared_storage_is_shared(&borrow.storage, &borrow.path.root)
      {
        self.add_error(
          format!(
            "a reference cannot be taken to '{name}': its address is taken or it is passed by \
             reference, so a callee may replace its storage (LDP-0003 §3.1.4, §8.1.2)"
          ),
          &borrow.location,
        );
        continue;
      }
      if let Some(mutation) = self
        .shared_mutations
        .iter()
        .find(|m| m.storage == borrow.storage && m.path.overwrites(&borrow.path))
      {
        self.add_error(
          format!(
            "a reference cannot be taken to '{name}': it is written at {}:{}, so the reference \
             would dangle (LDP-0003 §3.1.4, §8.1.2)",
            mutation.location.source_file, mutation.location.line
          ),
          &borrow.location,
        );
      }
    }
  }

  /// Validate the source type of a `ref of T` wrapper (LDP-0012 §3.3.2,
  /// LDP-0013 §3.1.4).
  ///
  /// Any value type is accepted: scalars, `bool`, `byte`, `char`, `pointer`,
  /// `text`, `binary`, arrays, structs, enums, optionals (including optional
  /// arrays), and lexicons. The only rejected source types are `void` /
  /// `nothing`, another reference (`ref of ref of T`), and a view
  /// (`ref of view of T`).
  fn validate_reference_source(&mut self, type_name: &TypeName) {
    if let Some(inner_wrapper) = type_name.nested_ownership.first() {
      // Preserve the inner wrapper kind in the diagnostic: `ref of view of T`
      // and `ref of ref of T` are distinct rejected forms (LDP-0012 §3.3.2).
      let is_view = matches!(inner_wrapper, TypeOwnership::View { .. });
      let spelling = if is_view {
        "`ref of view of T`"
      } else {
        "`ref of ref of T`"
      };
      self.add_error(
        format!(
          "{spelling} is not allowed in Lale 1.0.0 (`ref`'s source type may be any value \
           type except another reference or a view; LDP-0013 §3.1.4)"
        ),
        &type_name.location,
      );
      return;
    }
    if Self::type_name_mentions_void_or_nothing(type_name) {
      self.add_error(
        "a reference cannot target `void` / `nothing`; its source type must be a value \
         type (LDP-0012 §3.3.2, LDP-0013 §3.1.4)",
        &type_name.location,
      );
    }
  }

  /// True when a type name mentions `void` / `nothing` directly or as an
  /// element/key/value of its constructed type.
  fn type_name_mentions_void_or_nothing(type_name: &TypeName) -> bool {
    if type_name.array_element.is_none()
      && type_name.lexicon_value.is_none()
      && matches!(&type_name.base_type, BaseType::Custom(name) if name == "void" || name == "nothing")
    {
      return true;
    }
    type_name
      .array_element
      .as_deref()
      .is_some_and(Self::type_name_mentions_void_or_nothing)
      || type_name
        .lexicon_key
        .as_deref()
        .is_some_and(Self::type_name_mentions_void_or_nothing)
      || type_name
        .lexicon_value
        .as_deref()
        .is_some_and(Self::type_name_mentions_void_or_nothing)
  }

  /// The long-lived storage class for a declaration in the current scope, or
  /// `None` when the declaration is function-local.
  ///
  /// `test suite` variables are shared by every case and outlive each case, so
  /// the reference-escape rules treat them like globals: a reference stored
  /// there would outlive the frame that produced its origin (LDP-0003 §3.1.4, which
  /// defines the suite scope as the suite's global scope).
  fn declaration_storage(&self) -> Option<SharedStorage> {
    match self.symbols.current_scope() {
      VarScope::Global => Some(SharedStorage::Global),
      VarScope::Suite { .. } => Some(SharedStorage::Suite),
      VarScope::Function { .. } => None,
    }
  }

  /// Where a type can carry a reference, spelled as a field path; the empty
  /// string means the type itself is a reference. Returns `None` when no
  /// reference can be reached.
  ///
  /// The walk is transitive through optional payloads, array elements, vector
  /// elements, and named `type` / enum fields (LDP-0003 §3.1.4: “The check is
  /// transitive through `type` values”).
  fn reference_path_in_type(&self, type_str: &str) -> Option<String> {
    self.reference_path_in(type_str, &mut Vec::new())
  }

  /// True when a value of the rendered type can carry a reference anywhere.
  fn type_contains_reference(&self, type_str: &str) -> bool {
    self.reference_path_in_type(type_str).is_some()
  }

  /// True when `type_name` is or contains a `view` wrapper written in its own
  /// syntax (a direct `view of T`, an array element, or a lexicon key/value).
  /// `type_contains_reference` covers named types and `ref` wrappers; views
  /// are a non-owning wrapper too and are equally excluded from lexicon value
  /// types and array elements (LDP-0003 §2.1.9, LDP-0005 §2.1.12).
  fn type_name_contains_view(type_name: &TypeName) -> bool {
    if matches!(type_name.ownership, TypeOwnership::View { .. })
      || type_name
        .nested_ownership
        .iter()
        .any(|wrapper| matches!(wrapper, TypeOwnership::View { .. }))
    {
      return true;
    }
    type_name
      .array_element
      .as_deref()
      .is_some_and(Self::type_name_contains_view)
      || type_name
        .lexicon_key
        .as_deref()
        .is_some_and(Self::type_name_contains_view)
      || type_name
        .lexicon_value
        .as_deref()
        .is_some_and(Self::type_name_contains_view)
  }

  /// True when `type_str` is or contains a lexicon, directly or through an
  /// optional, array, named `type`, or enum variant (LDP-0005 §4, criterion 47).
  fn type_contains_lexicon(&self, type_str: &str) -> bool {
    self.lexicon_in_type(type_str, &mut Vec::new())
  }

  fn lexicon_in_type(&self, type_str: &str, stack: &mut Vec<String>) -> bool {
    let ty = type_str.trim();
    if ty.is_empty() {
      return false;
    }
    if let Some(wrapper) = parse_reference_wrapper(ty) {
      return self.lexicon_in_type(wrapper.target, stack);
    }
    if is_lexicon_type_str(ty) {
      return true;
    }
    if let Some(inner) = ty.strip_suffix('?') {
      return self.lexicon_in_type(inner, stack);
    }
    if let Some(element) = TypeInference::dynamic_array_element_type(ty) {
      return self.lexicon_in_type(element, stack);
    }
    // Fixed-array spelling `T[N]` / `T[N][M]` (inline fields and legacy strings).
    if ty.ends_with(']')
      && let Some(open) = ty.find('[')
    {
      return self.lexicon_in_type(&ty[..open], stack);
    }
    let simple = match ty.rsplit_once('.') {
      Some((_, simple)) => simple,
      None => ty,
    };
    if stack.iter().any(|name| name == ty || name == simple) {
      // A by-value recursive type is rejected elsewhere; do not loop here.
      return false;
    }
    stack.push(simple.to_string());
    let mut found = false;
    'definitions: for name in [ty, simple] {
      if let Some(def) = self.symbols.lookup_type(name) {
        for (_, field_ty, _, _, _) in &def.fields {
          if self.lexicon_in_type(field_ty, stack) {
            found = true;
            break 'definitions;
          }
        }
      }
      for (variant_type, _) in self.symbols.get_enum_variants(name) {
        if let Some(def) = self.symbols.lookup_type(&variant_type) {
          for (_, field_ty, _, _, _) in &def.fields {
            if self.lexicon_in_type(field_ty, stack) {
              found = true;
              break 'definitions;
            }
          }
        }
      }
    }
    stack.pop();
    found
  }

  /// Whether a lexicon value type has a defined `==` for deep lexicon
  /// equality (LDP-0005 §3.6, criterion 28).
  ///
  /// Scalars compare by value or content, optionals and containers compare
  /// recursively, and a named `type` or `enum` supports equality when every
  /// field does. `binary` is an owning byte buffer with no language-defined
  /// content comparison, so it (and any aggregate carrying one) makes lexicon
  /// comparison a compile-time error, mirroring array comparison (LDP-0003
  /// §3.1.2). An unknown name is left to the ordinary undefined-type
  /// diagnostic rather than reported twice.
  fn lexicon_value_type_supports_equality(&self, type_str: &str, stack: &mut Vec<String>) -> bool {
    let ty = type_str.trim();
    if ty.is_empty() || ty == "unknown" || ty == "nothing" {
      return true;
    }
    if let Some(inner) = ty.strip_suffix('?') {
      return self.lexicon_value_type_supports_equality(inner, stack);
    }
    if let Some(element) = TypeInference::dynamic_array_element_type(ty) {
      return self.lexicon_value_type_supports_equality(element, stack);
    }
    if let Some((_key, value)) = lexicon_type_parts(ty) {
      return self.lexicon_value_type_supports_equality(value, stack);
    }
    // Fixed-array spelling `T[N]` / `T[N][M]` (inline fields and legacy strings).
    if ty.ends_with(']')
      && let Some(open) = ty.find('[')
    {
      return self.lexicon_value_type_supports_equality(&ty[..open], stack);
    }
    if type_supports_equality(ty) {
      return true;
    }
    if ty.eq_ignore_ascii_case("binary") {
      return false;
    }
    // A named `type` or enum: every field of every definition or variant must
    // support equality.
    let simple = match ty.rsplit_once('.') {
      Some((_, simple)) => simple,
      None => ty,
    };
    if stack.iter().any(|name| name == ty || name == simple) {
      // A by-value recursive type is rejected elsewhere; do not loop here.
      return true;
    }
    stack.push(simple.to_string());
    let mut result = true;
    let mut found = false;
    'definitions: for name in [ty, simple] {
      if let Some(def) = self.symbols.lookup_type(name) {
        found = true;
        for (_, field_ty, _, _, _) in &def.fields {
          if !self.lexicon_value_type_supports_equality(field_ty, stack) {
            result = false;
            break 'definitions;
          }
        }
      }
      for (variant_type, _) in self.symbols.get_enum_variants(name) {
        if let Some(def) = self.symbols.lookup_type(&variant_type) {
          found = true;
          for (_, field_ty, _, _, _) in &def.fields {
            if !self.lexicon_value_type_supports_equality(field_ty, stack) {
              result = false;
              break 'definitions;
            }
          }
        }
      }
    }
    stack.pop();
    if found { result } else { true }
  }

  fn reference_path_in(&self, type_str: &str, stack: &mut Vec<String>) -> Option<String> {
    let ty = type_str.trim();
    if ty.is_empty() || ty == "unknown" || ty == "nothing" {
      return None;
    }
    if TypeInference::type_string_contains_reference(ty) {
      return Some(String::new());
    }
    if let Some(inner) = ty.strip_suffix('?') {
      return self.reference_path_in(inner, stack);
    }
    if let Some(element) = TypeInference::dynamic_array_element_type(ty) {
      return self.reference_path_in(element, stack);
    }
    if let Some((_key, value)) = lexicon_type_parts(ty) {
      return self.reference_path_in(value, stack);
    }
    // Fixed-array spelling `T[N]` / `T[N][M]` (inline fields and legacy strings).
    if ty.ends_with(']')
      && let Some(open) = ty.find('[')
    {
      return self.reference_path_in(&ty[..open], stack);
    }
    // A named `type` or enum: any field of any variant may carry a reference.
    let simple = match ty.rsplit_once('.') {
      Some((_, simple)) => simple,
      None => ty,
    };
    if stack.iter().any(|name| name == ty || name == simple) {
      // A by-value recursive type is rejected elsewhere; do not loop here.
      return None;
    }
    stack.push(simple.to_string());
    let mut path = None;
    for name in [ty, simple] {
      if let Some(def) = self.symbols.lookup_type(name) {
        for (field, field_ty, _, _, _) in &def.fields {
          if let Some(rest) = self.reference_path_in(field_ty, stack) {
            path = Some(join_field_path(name, field, &rest));
            break;
          }
        }
      }
      if path.is_none() {
        'variants: for (variant_type, variant_name) in self.symbols.get_enum_variants(name) {
          if let Some(def) = self.symbols.lookup_type(&variant_type) {
            for (field, field_ty, _, _, _) in &def.fields {
              if let Some(rest) = self.reference_path_in(field_ty, stack) {
                // Variant types are stored as `Enum__Variant`; the diagnostic
                // names the variant the way source code does: `Enum.Variant`.
                let owner = format!("{name}.{variant_name}");
                path = Some(join_field_path(&owner, field, &rest));
                break 'variants;
              }
            }
          }
        }
      }
      if path.is_some() {
        break;
      }
    }
    stack.pop();
    path
  }

  /// Subject of a reference-escape diagnostic: plain wording for a direct
  /// reference, or the field path that carries one inside an aggregate.
  fn reference_escape_subject(type_str: &str, path: &str) -> String {
    if path.is_empty() {
      "a reference".to_string()
    } else {
      format!("a value of type '{type_str}' that carries a reference (at '{path}')")
    }
  }

  /// Reject a dynamic-array type in a position that LDP-0003 does not implement.
  ///
  /// Rank-1 dynamic arrays are constructible from a literal as locals and as globals.
  /// Every other type position (parameters, returns, and data-carrying fields) still
  /// needs an ABI the backends do not implement yet, so it is reported here rather than
  /// reaching code generation and being silently miscompiled.
  fn reject_dynamic_array_in_position(&mut self, type_name: &TypeName, position: &str) {
    if type_name.array_element.is_some() {
      self.add_error(
        format!("{position} are not implemented yet (LDP-0003)"),
        &type_name.location,
      );
    }
  }

  /// Why a canonical type spelling cannot cross a C-ABI export boundary, or
  /// `None` when it can (LDP-0003 §3.3, §4.2.5). The rule lives in
  /// [`crate::semantic_analysis::c_abi`], so IR generation applies the same one
  /// to a module whose diagnostics are not the root module's.
  fn c_abi_type_problem(&self, type_str: &str) -> Option<String> {
    crate::semantic_analysis::c_abi::c_abi_type_problem(self.symbols, type_str)
  }

  fn check_binary_operand_types(&mut self, bin: &BinaryExpr) {
    check_binary_operand_types_impl(self, bin);
  }

  /// Report an error for a compile-time condition that is either non-boolean or
  /// not evaluable at compile time (references runtime state).
  fn report_ct_condition_error(&mut self, condition: &Condition) {
    let message = if is_non_boolean_condition(condition) {
      "Compile-time condition must be a boolean expression.".to_string()
    } else {
      "Compile-time condition must be evaluable at compile time (no runtime values).".to_string()
    };
    self
      .errors
      .push(SemanticError::new(message, condition.location.clone()));
  }

  /// Check for potential underflow in unsigned subtraction.
  /// When subtracting two unsigned integers, if the right operand could be larger than the left,
  /// we reject the operation and suggest using signed integers instead.
  fn check_unsigned_underflow(
    &mut self,
    left_expr: &Expr,
    right_expr: &Expr,
    left_type: &str,
    right_type: &str,
    location: &SourceLocation,
  ) {
    // Only check unsigned subtraction
    let is_unsigned_left = matches!(left_type, "u8" | "u16" | "u32" | "u64");
    let is_unsigned_right = matches!(right_type, "u8" | "u16" | "u32" | "u64");

    if !is_unsigned_left || !is_unsigned_right {
      return; // Not unsigned subtraction, no check needed
    }

    // Fold each operand with its declared type (via `expr_const_value_typed` +
    // `const_eval`), so a non-leaf expression such as `a + b` resolves to a value
    // instead of being rejected conservatively.
    let left_value = self
      .expr_const_value_typed(left_expr, Some(left_type))
      .into_value()
      .and_then(|v| v.as_unsigned());
    let right_value = self
      .expr_const_value_typed(right_expr, Some(right_type))
      .into_value()
      .and_then(|v| v.as_unsigned());

    let signed_type = widening_signed_type(left_type);
    let left_str = ExpressionAnalyzer::expr_to_string(left_expr);
    let right_str = ExpressionAnalyzer::expr_to_string(right_expr);

    match (left_value, right_value) {
      (Some(left_val), Some(right_val)) => {
        // Both operands are known constants: check at compile time.
        if right_val > left_val {
          let message = match signed_type {
            Some(signed) => format!(
              "Potential underflow in unsigned subtraction: {} - {} cannot fit in {} \
               (result would be negative but {} cannot represent negative values). \
               Solution: use a wider signed type for the operands: \
               var result as {} = ({} as {}) - ({} as {})",
              left_val,
              right_val,
              left_type,
              left_type,
              signed,
              left_str,
              signed,
              right_str,
              signed
            ),
            None => format!(
              "Potential underflow in unsigned subtraction: {} - {} cannot fit in {} \
               (result would be negative but {} cannot represent negative values). \
               u64 has no wider signed type (Lale has no i128), so the negative result \
               cannot be represented. Subtract the smaller value from the larger, or \
               guard the subtraction with a comparison.",
              left_val, right_val, left_type, left_type
            ),
          };
          self.add_error(message, location);
        }
      }
      _ => {
        // `x - x` is always zero: identical operands cannot underflow.
        if structurally_equal(left_expr, right_expr) {
          return;
        }
        // A surrounding guard proving `left >= right` makes the subtraction safe.
        if self.is_guarded_ge(left_expr, right_expr) {
          return;
        }
        // At least one operand's value is unknown: reject conservatively for safety.
        let message = match signed_type {
          Some(signed) => format!(
            "Cannot subtract two unsigned values when result could be negative. \
             Use a wider signed type for the operands: \
             var result as {} = ({} as {}) - ({} as {})",
            signed, left_str, signed, right_str, signed
          ),
          None => "Cannot subtract two unsigned values when result could be negative. \
             u64 has no wider signed type (Lale has no i128), so the negative result \
             cannot be represented. Subtract the smaller value from the larger, or \
             guard the subtraction with a comparison."
            .to_string(),
        };
        self.add_error(message, location);
      }
    }
  }

  /// Report a compile-time error when a constant integer expression provably
  /// overflows/underflows — the same condition the runtime `Checked*` trap would
  /// catch, but reported earlier. Only fires when the operands fold to known
  /// constants; unknown operands remain the responsibility of the runtime trap.
  fn check_integer_overflow(&mut self, expr: &Expr, type_str: &str, location: &SourceLocation) {
    // Float `NaN`, division-by-zero, and non-integer operands are handled elsewhere.
    if !matches!(
      type_str,
      "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64"
    ) {
      return;
    }
    if let EvalResult::Trap = self.expr_const_value_typed(expr, Some(type_str)) {
      self.add_error(
        format!(
          "integer overflow in constant expression '{}' (type '{}'); \
           use a wider type or an explicit conversion",
          ExpressionAnalyzer::expr_to_string(expr),
          type_str
        ),
        location,
      );
    }
  }

  /// The array-layer ranks a dynamic-array type nests, outermost first.
  ///
  /// A rectangular type is one layer of its rank (`2D array of i32` → `[2]`),
  /// while a jagged type adds one layer per nested element
  /// (`array of array of i32` → `[1, 1]`, LDP-0003 §2.1.7). An empty result means
  /// the spelling is not a dynamic array.
  fn dynamic_array_layer_ranks(type_str: &str) -> Vec<u64> {
    let mut ranks = Vec::new();
    let mut current = type_str;
    while let Some(rank) = TypeInference::dynamic_array_rank(current) {
      ranks.push(rank);
      match TypeInference::dynamic_array_element_type(current) {
        Some(element) => current = element,
        None => break,
      }
    }
    ranks
  }

  /// The non-array type a fully indexed dynamic array yields.
  fn innermost_element_type(type_str: &str) -> String {
    let mut current = type_str.to_string();
    while let Some(element) = TypeInference::dynamic_array_element_type(&current) {
      current = element.to_string();
    }
    current
  }

  /// Element type reached by `indices` indices into `type_str`.
  ///
  /// A rank-`r` layer consumes `r` indices; a partial index yields the
  /// rank-reduced array view. A jagged `array of array of i32` indexed twice
  /// yields `i32` (LDP-0003 §2.1.7). Extents are values, so a partially indexed
  /// array yields the remaining array type.
  fn element_type_after_indices(type_str: &str, indices: usize) -> String {
    TypeInference::index_result_type(type_str, indices)
  }

  /// Evaluate a compile-time condition expression.
  /// Returns Some(bool) if the condition can be evaluated at compile time,
  /// None if it contains runtime expressions that can't be evaluated.
  fn eval_const_condition(&self, condition: &Condition) -> Option<bool> {
    self.eval_const_condition_public(condition)
  }

  /// Public version of eval_const_condition for external use.
  pub fn eval_const_condition_public(&self, condition: &Condition) -> Option<bool> {
    let mut result = self.eval_const_expr(&condition.expr)?;
    if condition.negated {
      result = !result;
    }
    Some(result)
  }

  /// Evaluate a constant expression at compile time.
  /// Returns Some(bool) if evaluable as a boolean, None if it contains runtime expressions or non-boolean types.
  /// Integers and arithmetic are NOT implicitly converted to booleans (Lale principle: no implicit conversions).
  fn eval_const_expr(&self, expr: &Expr) -> Option<bool> {
    match expr {
      Expr::BoolLiteral(lit) => Some(lit.value),
      Expr::CompilerConst(cc) => self.eval_compiler_const(cc),
      Expr::IntLiteral(_) => {
        // Integer literals require explicit comparison (no implicit int-to-bool conversion)
        None
      }
      Expr::StringLiteral(lit) => {
        // Strings with no embedded values are always truthy if non-empty
        let has_text = lit.parts.iter().any(|p| matches!(p, StringPart::Text(_)));
        Some(has_text)
      }
      Expr::Binary(bin) => self.eval_const_binary(bin),
      Expr::Unary(un) => {
        match un.operator {
          UnaryOp::Not => self.eval_const_expr(&un.operand).map(|v| !v),
          _ => None, // Other unary operators not evaluable at compile time
        }
      }
      Expr::Grouped(inner) => self.eval_const_expr(inner),
      _ => None, // Other expressions not evaluable at compile time
    }
  }

  /// Evaluate a compile-time expression to a comparable value (for `#switch`).
  /// Returns None if the expression contains runtime values.
  fn eval_const_value(&self, expr: &Expr) -> Option<ConstValue> {
    match expr {
      Expr::BoolLiteral(lit) => Some(ConstValue::Bool(lit.value)),
      Expr::IntLiteral(lit) => Some(ConstValue::Int(lit.value)),
      Expr::UintLiteral(lit) => Some(ConstValue::Int(lit.value as i64)),
      Expr::BinaryLiteral(lit) => Some(ConstValue::Binary(lit.bytes.clone())),
      Expr::StringLiteral(lit) => {
        let mut result = String::new();
        for part in &lit.parts {
          match part {
            StringPart::Text(text) => result.push_str(&text.node),
            StringPart::EmbeddedValue(_) => return None,
          }
        }
        Some(ConstValue::Text(result))
      }
      Expr::CompilerConst(cc) => self.eval_compiler_const(cc).map(ConstValue::Bool),
      Expr::Grouped(inner) => self.eval_const_value(inner),
      Expr::Unary(un) => match un.operator {
        UnaryOp::Neg => self.eval_const_value(&un.operand).and_then(|v| match v {
          ConstValue::Int(i) => Some(ConstValue::Int(-i)),
          _ => None,
        }),
        UnaryOp::Not => self.eval_const_value(&un.operand).and_then(|v| match v {
          ConstValue::Bool(b) => Some(ConstValue::Bool(!b)),
          _ => None,
        }),
        _ => None,
      },
      Expr::Binary(bin) => match bin.operator {
        BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Mod => {
          self.eval_const_int_binary(bin).map(ConstValue::Int)
        }
        _ => None,
      },
      _ => None,
    }
  }

  /// Evaluate a compile-time integer expression and return its numeric value.
  /// Returns Some(i64) if evaluable as an integer, None otherwise.
  fn eval_const_int(&self, expr: &Expr) -> Option<i64> {
    match expr {
      Expr::IntLiteral(lit) => Some(lit.value),
      Expr::CompilerConst(_) => None, // Compiler constants are not integers for arithmetic
      Expr::Binary(bin) => self.eval_const_int_binary(bin),
      Expr::Unary(un) => {
        if matches!(un.operator, UnaryOp::Neg) {
          self.eval_const_int(&un.operand).map(|v| -v)
        } else {
          None
        }
      }
      Expr::Grouped(inner) => self.eval_const_int(inner),
      _ => None,
    }
  }

  /// Evaluate a compiler constant at compile time.
  fn eval_compiler_const(&self, cc: &CompilerConst) -> Option<bool> {
    match cc.kind {
      CompilerConstKind::Main => Some(true), // #main is always true in the main program
      CompilerConstKind::SourceFile => Some(true), // #source_file is always truthy (never empty)
      CompilerConstKind::SourceLine => Some(true), // #source_line is always truthy
      CompilerConstKind::CompileTime => Some(true), // #compile_time is always true at compile time
      CompilerConstKind::CompilerVersion => Some(true), // #compiler_version is always truthy
      CompilerConstKind::Function => Some(true), // #function_name is truthy if in a function
      CompilerConstKind::Posix => Some(self.platform.posix),
      CompilerConstKind::Linux => Some(self.platform.linux),
      CompilerConstKind::Darwin => Some(self.platform.darwin),
      CompilerConstKind::Wasi => Some(self.platform.wasi),
      CompilerConstKind::Windows => Some(self.platform.windows),
      CompilerConstKind::Debug => Some(self.options.is_debug), // #debug is true in debug mode
      CompilerConstKind::Mode => Some(true),                   // #mode is always a non-empty string
    }
  }

  /// Evaluate a compile-time binary expression.
  fn eval_const_binary(&self, bin: &BinaryExpr) -> Option<bool> {
    match bin.operator {
      BinaryOp::Eq => {
        // Try integer comparison first, fall back to string comparison
        if let (Some(left), Some(right)) = (
          self.eval_const_int(&bin.left),
          self.eval_const_int(&bin.right),
        ) {
          Some(left == right)
        } else {
          let left_str = self.expr_to_string_value(&bin.left)?;
          let right_str = self.expr_to_string_value(&bin.right)?;
          Some(left_str == right_str)
        }
      }
      BinaryOp::NotEq => {
        // Try integer comparison first, fall back to string comparison
        if let (Some(left), Some(right)) = (
          self.eval_const_int(&bin.left),
          self.eval_const_int(&bin.right),
        ) {
          Some(left != right)
        } else {
          let left_str = self.expr_to_string_value(&bin.left)?;
          let right_str = self.expr_to_string_value(&bin.right)?;
          Some(left_str != right_str)
        }
      }
      BinaryOp::Lt => {
        let left = self.eval_const_int(&bin.left)?;
        let right = self.eval_const_int(&bin.right)?;
        Some(left < right)
      }
      BinaryOp::LtEq => {
        let left = self.eval_const_int(&bin.left)?;
        let right = self.eval_const_int(&bin.right)?;
        Some(left <= right)
      }
      BinaryOp::Gt => {
        let left = self.eval_const_int(&bin.left)?;
        let right = self.eval_const_int(&bin.right)?;
        Some(left > right)
      }
      BinaryOp::GtEq => {
        let left = self.eval_const_int(&bin.left)?;
        let right = self.eval_const_int(&bin.right)?;
        Some(left >= right)
      }
      BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Mod => {
        // Arithmetic operations require explicit comparison (no implicit int-to-bool conversion)
        // This enforces the Lale principle: "no implicit conversions"
        None
      }
      BinaryOp::And => {
        let left = self.eval_const_expr(&bin.left)?;
        let right = self.eval_const_expr(&bin.right)?;
        Some(left && right)
      }
      BinaryOp::Or => {
        let left = self.eval_const_expr(&bin.left)?;
        let right = self.eval_const_expr(&bin.right)?;
        Some(left || right)
      }
      BinaryOp::Xor => {
        let left = self.eval_const_expr(&bin.left)?;
        let right = self.eval_const_expr(&bin.right)?;
        Some(left != right)
      }
      _ => None, // Other operators not evaluable
    }
  }

  /// Evaluate a compile-time integer binary expression and return its numeric value.
  fn eval_const_int_binary(&self, bin: &BinaryExpr) -> Option<i64> {
    match bin.operator {
      BinaryOp::Add => {
        let left = self.eval_const_int(&bin.left)?;
        let right = self.eval_const_int(&bin.right)?;
        Some(left + right)
      }
      BinaryOp::Sub => {
        let left = self.eval_const_int(&bin.left)?;
        let right = self.eval_const_int(&bin.right)?;
        Some(left - right)
      }
      BinaryOp::Mul => {
        let left = self.eval_const_int(&bin.left)?;
        let right = self.eval_const_int(&bin.right)?;
        Some(left * right)
      }
      BinaryOp::Div => {
        let left = self.eval_const_int(&bin.left)?;
        let right = self.eval_const_int(&bin.right)?;
        if right == 0 {
          None // Division by zero is not evaluable
        } else {
          Some(left / right)
        }
      }
      BinaryOp::Mod => {
        let left = self.eval_const_int(&bin.left)?;
        let right = self.eval_const_int(&bin.right)?;
        if right == 0 {
          None // Modulo by zero is not evaluable
        } else {
          Some(left % right)
        }
      }
      _ => None, // Other operators don't have integer results
    }
  }

  /// Convert a compile-time expression to its string value.
  fn expr_to_string_value(&self, expr: &Expr) -> Option<String> {
    match expr {
      Expr::StringLiteral(lit) => {
        // For compile-time evaluation, only handle simple strings without embedded values
        let mut result = String::new();
        for part in &lit.parts {
          match part {
            StringPart::Text(text) => result.push_str(&text.node),
            StringPart::EmbeddedValue(_) => return None, // Can't evaluate runtime expressions
          }
        }
        Some(result)
      }
      Expr::CompilerConst(cc) => self.compiler_const_to_string(cc),
      Expr::Grouped(inner) => self.expr_to_string_value(inner),
      _ => None,
    }
  }

  /// Convert a compiler constant to its string representation.
  fn compiler_const_to_string(&self, cc: &CompilerConst) -> Option<String> {
    match cc.kind {
      CompilerConstKind::Main => Some("main".to_string()),
      CompilerConstKind::SourceFile => Some(cc.location.source_file.clone()),
      CompilerConstKind::SourceLine => Some(cc.location.line.to_string()),
      CompilerConstKind::CompileTime => Some("compile-time".to_string()),
      CompilerConstKind::CompilerVersion => Some(env!("CARGO_PKG_VERSION").to_string()),
      CompilerConstKind::Function => Some("function".to_string()), // Placeholder
      CompilerConstKind::Posix => Some(self.platform.posix.to_string()),
      CompilerConstKind::Linux => Some(self.platform.linux.to_string()),
      CompilerConstKind::Darwin => Some(self.platform.darwin.to_string()),
      CompilerConstKind::Wasi => Some(self.platform.wasi.to_string()),
      CompilerConstKind::Windows => Some(self.platform.windows.to_string()),
      CompilerConstKind::Debug => Some(self.options.is_debug.to_string()),
      CompilerConstKind::Mode => Some(if self.options.test_mode {
        "test".to_string()
      } else {
        "run".to_string()
      }),
    }
  }

  /// Pre-load stdlib function signatures into the analyzer's symbol table.
  /// This enables correct type inference for stdlib functions during semantic analysis.
  pub fn load_stdlib_signatures(&mut self) {
    use crate::semantic_analysis::module_resolver::resolve_stdlib_path;

    // Resolve stdlib path (checks LALE_HOME, installed, and developer locations)
    let stdlib_dir = resolve_stdlib_path();
    let stdlib_path = stdlib_dir.join("full.lale");

    if !stdlib_path.exists() {
      ice!(
        "stdlib entry point '{}' not found; check LALE_HOME or the installed \
         standard library location",
        stdlib_path.display()
      );
    }

    // Load signatures from stdlib and its dependencies
    let mut visited = std::collections::HashSet::new();
    self.load_stdlib_signatures_recursive(&stdlib_path, &mut visited);
  }

  /// Recursively load function signatures from a stdlib file and its dependencies
  fn load_stdlib_signatures_recursive(
    &mut self,
    stdlib_path: &std::path::Path,
    visited: &mut std::collections::HashSet<PathBuf>,
  ) {
    use std::fs;

    // A missing file is a broken stdlib installation or an unresolved module
    // dependency, not something to skip silently.
    if !stdlib_path.exists() {
      ice!("stdlib file '{}' not found", stdlib_path.display());
    }

    // A module reached through two dependency paths is loaded once: its
    // definitions are already registered (T-007 duplicate-signature checks).
    let canonical = stdlib_path
      .canonicalize()
      .unwrap_or_else(|_| stdlib_path.to_path_buf());
    if !visited.insert(canonical) {
      return;
    }

    // Read and parse stdlib
    let stdlib_source = match fs::read_to_string(stdlib_path) {
      Ok(source) => source,
      Err(e) => ice!(
        "failed to read stdlib file '{}': {}",
        stdlib_path.display(),
        e
      ),
    };
    use crate::{LaleParser, Rule};
    use pest::Parser;

    match LaleParser::parse(Rule::program, &stdlib_source) {
      Ok(pairs) => {
        match crate::ast::builder::build_program(pairs, stdlib_path.to_str().unwrap_or("stdlib")) {
          Ok(stdlib_program) => {
            // Process `use` statements first to load dependencies
            for stmt in &stdlib_program.statements {
              if let Stmt::Use(use_stmt) = stmt {
                // Resolve the module path
                if let Some(resolver) = &self.module_resolver {
                  let resolver_ref = resolver.borrow();
                  let target_path = resolver_ref.resolve_module_path(
                    use_stmt.origin.node,
                    &use_stmt.path,
                    stdlib_path,
                  );
                  drop(resolver_ref);

                  // Recursively load signatures from the dependency
                  self.load_stdlib_signatures_recursive(&target_path, visited);
                } else {
                  ice!(
                    "cannot resolve stdlib dependency '{}' from '{}': \
                     module resolver is not configured",
                    use_stmt
                      .path
                      .iter()
                      .map(|segment| segment.node.as_str())
                      .collect::<Vec<_>>()
                      .join("."),
                    stdlib_path.display()
                  );
                }
              }
            }

            // Now extract function signatures
            self.extract_fn_signatures_from_statements(&stdlib_program.statements);
          }
          Err(e) => ice!("AST building error in stdlib: {}", e),
        }
      }
      Err(e) => ice!("Parse error in stdlib: {}", e),
    }
  }

  /// Helper: extract function signatures from statements (including those inside #if blocks)
  fn extract_fn_signatures_from_statements(&mut self, statements: &[Stmt]) {
    for stmt in statements {
      match stmt {
        Stmt::FnDef(fn_def) => {
          // Register the function signature in the global symbol table
          // We get the return type from the function definition
          let return_type_str = match &fn_def.return_type.kind {
            crate::ast::definitions::ReturnTypeKind::Nothing => "nothing".to_string(),
            crate::ast::definitions::ReturnTypeKind::Type(ty) => {
              crate::semantic_analysis::type_compatibility::TypeInference::type_name_to_string(ty)
            }
          };

          let return_unit = fn_def.return_unit.as_ref().map(|u| u.raw.clone());

          // Register as a function with the global scope
          // This includes both the FnInfo (for parameter checking) and the symbol table entry
          if let Err(e) = self.symbols.define_function(
            &fn_def.name.node,
            &fn_def.location,
            &return_type_str,
            return_unit,
            crate::semantic_analysis::sqlite_symbol_management::FnInfo {
              parameters: fn_def.parameters.clone(),
              return_unit: fn_def.return_unit.clone(),
              body: fn_def.body.clone(),
            },
            if fn_def.is_c_abi {
              Linkage::ExportC
            } else {
              Linkage::Export
            },
          ) {
            self.add_error(
              format!("Failed to register function '{}': {}", fn_def.name.node, e),
              &fn_def.location,
            );
          }
        }
        Stmt::CtIf(ct_if) => {
          // Only the taken branch contributes signatures. Registering every arm
          // would let the last one overwrite the first — including the body the
          // unit analyzer reads — which is wrong for platform alternatives.
          match self.eval_const_condition_public(&ct_if.condition) {
            Some(true) => self.extract_fn_signatures_from_statements(&ct_if.then_branch),
            Some(false) => {
              let mut taken = false;
              for (cond, branch_stmts) in &ct_if.else_if_branches {
                if self.eval_const_condition_public(cond) == Some(true) {
                  self.extract_fn_signatures_from_statements(branch_stmts);
                  taken = true;
                  break;
                }
              }
              if !taken && let Some(else_stmts) = &ct_if.else_branch {
                self.extract_fn_signatures_from_statements(else_stmts);
              }
            }
            // Unevaluable: the analyzer reports it as an error later. Scan every
            // branch so downstream passes still see the declarations.
            None => {
              self.extract_fn_signatures_from_statements(&ct_if.then_branch);
              for (_, branch_stmts) in &ct_if.else_if_branches {
                self.extract_fn_signatures_from_statements(branch_stmts);
              }
              if let Some(else_stmts) = &ct_if.else_branch {
                self.extract_fn_signatures_from_statements(else_stmts);
              }
            }
          }
        }
        Stmt::CtWhen(ct_when) => match self.eval_const_condition_public(&ct_when.condition) {
          Some(false) => {}
          // Taken or unevaluable (the latter is reported later, and scanning the
          // body keeps declarations visible to downstream passes).
          Some(true) | None => self.extract_fn_signatures_from_statements(&ct_when.body),
        },
        Stmt::CtMatch(ct_match) => {
          let mut taken = false;
          for arm in &ct_match.arms {
            if self.eval_const_condition_public(&arm.guard) == Some(true) {
              self.extract_fn_signatures_from_statements(&arm.body);
              taken = true;
              break;
            }
          }
          if !taken {
            self.extract_fn_signatures_from_statements(&ct_match.else_arm);
          }
        }
        Stmt::CtSwitch(ct_switch) => {
          for case in &ct_switch.cases {
            self.extract_fn_signatures_from_statements(&case.body);
          }
          self.extract_fn_signatures_from_statements(&ct_switch.default_case);
        }
        _ => {
          // Other statement types don't contribute function signatures
        }
      }
    }
  }
}

/// Check if a compile-time condition contains a non-boolean type (e.g., integer without comparison).
fn is_non_boolean_condition(condition: &Condition) -> bool {
  is_non_boolean_expr(&condition.expr)
}

/// Helper to check non-boolean expressions recursively.
fn is_non_boolean_expr(expr: &Expr) -> bool {
  match expr {
    // Direct integer or unsigned integer literal without comparison
    Expr::IntLiteral(_) | Expr::UintLiteral(_) => true,
    // Arithmetic operations without comparison
    Expr::Binary(bin) => matches!(
      bin.operator,
      BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Mod
    ),
    // Unary negation on its own
    Expr::Unary(un) => matches!(un.operator, UnaryOp::Neg),
    // Grouped expressions
    Expr::Grouped(inner) => is_non_boolean_expr(inner),
    // Everything else is either boolean or runtime-unevaluable (not an error)
    _ => false,
  }
}

/// Trait for accessing analyzer results regardless of ownership model.
/// This allows code to work with both SemanticAnalyzer and OwnedAnalyzer.
pub trait AnalyzerResults {
  fn get_errors(&self) -> &[SemanticError];
  fn get_warnings(&self) -> &[SemanticError];
  fn get_symbol_table(&self, scope: VarScope) -> SymbolTable;
  fn get_all_symbol_tables(&self) -> HashMap<VarScope, SymbolTable>;
  fn get_defined_symbols(
    &self,
  ) -> &std::collections::HashMap<String, (String, SourceLocation, bool)>;
  fn get_used_symbols(&self) -> &std::collections::HashSet<String>;
  fn get_used_symbol_locations(&self) -> &std::collections::HashSet<String>;
  fn get_unused_symbol_locations(&self) -> &std::collections::HashSet<String>;
  fn lookup_var_type(&self, name: &str) -> Option<String>;
  fn lookup_function_return_type(&self, name: &str) -> Option<String>;
  fn lookup_function(&self, name: &str) -> Option<FnInfo>;

  /// Infer the type of an expression (not available for all implementations, may return empty string)
  fn expr_type(&mut self, _expr: &Expr) -> String {
    // Default implementation returns empty string (not available)
    String::new()
  }
}

/// Wrapper that owns both the manager and the analyzer with its lifetime bound to the owned manager.
/// This allows convenience functions to return an owned, analyzable unit.
pub struct OwnedAnalyzer {
  manager: SqliteSymbolManager,
  // We can't store SemanticAnalyzer<'_> directly because it needs to borrow the manager,
  // and Rust doesn't allow self-referential structs. Instead, we store the analysis results.
  errors: Vec<SemanticError>,
  warnings: Vec<SemanticError>,
  all_defined_symbols: std::collections::HashMap<String, (String, SourceLocation, bool)>,
  used_symbols: std::collections::HashSet<String>,
  used_symbol_locations: std::collections::HashSet<String>,
  unused_symbol_locations: std::collections::HashSet<String>,
  is_debug: bool,
  checked_overflow: bool,
  test_mode: bool,
}

impl OwnedAnalyzer {
  /// Create a new OwnedAnalyzer with the given components.
  #[allow(clippy::too_many_arguments)]
  pub fn new(
    manager: SqliteSymbolManager,
    errors: Vec<SemanticError>,
    warnings: Vec<SemanticError>,
    all_defined_symbols: std::collections::HashMap<String, (String, SourceLocation, bool)>,
    used_symbols: std::collections::HashSet<String>,
    used_symbol_locations: std::collections::HashSet<String>,
    unused_symbol_locations: std::collections::HashSet<String>,
    is_debug: bool,
    checked_overflow: bool,
    test_mode: bool,
  ) -> Self {
    OwnedAnalyzer {
      manager,
      errors,
      warnings,
      all_defined_symbols,
      used_symbols,
      used_symbol_locations,
      unused_symbol_locations,
      is_debug,
      checked_overflow,
      test_mode,
    }
  }

  /// Get a reference to the symbol manager.
  pub fn symbols(&self) -> &SqliteSymbolManager {
    &self.manager
  }

  /// Get mutable reference to the symbol manager.
  pub fn symbols_mut(&mut self) -> &mut SqliteSymbolManager {
    &mut self.manager
  }

  /// Returns true if debug mode is active (default).
  pub fn is_debug(&self) -> bool {
    self.is_debug
  }

  /// Returns true if integer overflow should trap (default).
  pub fn checked_overflow(&self) -> bool {
    self.checked_overflow
  }

  /// Returns true in test mode (the `#mode` constant is "test").
  pub fn test_mode(&self) -> bool {
    self.test_mode
  }

  /// Check if analysis was valid (no errors).
  pub fn is_valid(&self) -> bool {
    self.errors.is_empty()
  }

  /// Evaluate a compile-time condition (public API for AST transformation).
  pub fn eval_condition(&self, condition: &Condition) -> Option<bool> {
    let mut result = self.eval_expr(&condition.expr)?;
    if condition.negated {
      result = !result;
    }
    Some(result)
  }

  /// Evaluate a compile-time expression recursively.
  fn eval_expr(&self, expr: &Expr) -> Option<bool> {
    match expr {
      Expr::BoolLiteral(lit) => Some(lit.value),
      Expr::CompilerConst(cc) => self.eval_compiler_const(cc),
      Expr::IntLiteral(_) => None, // Integer literals require explicit comparison
      Expr::StringLiteral(lit) => {
        // Strings with no embedded values are always truthy if non-empty
        let has_text = lit.parts.iter().any(|p| matches!(p, StringPart::Text(_)));
        Some(has_text)
      }
      Expr::Binary(bin) => self.eval_binary(bin),
      Expr::Unary(un) => match un.operator {
        UnaryOp::Not => self.eval_expr(&un.operand).map(|v| !v),
        _ => None,
      },
      Expr::Grouped(inner) => self.eval_expr(inner),
      _ => None,
    }
  }

  /// Evaluate a compile-time binary expression.
  fn eval_binary(&self, bin: &BinaryExpr) -> Option<bool> {
    match bin.operator {
      BinaryOp::Eq => {
        if let (Some(left), Some(right)) = (self.eval_int(&bin.left), self.eval_int(&bin.right)) {
          Some(left == right)
        } else {
          let left_str = self.expr_to_string_value(&bin.left)?;
          let right_str = self.expr_to_string_value(&bin.right)?;
          Some(left_str == right_str)
        }
      }
      BinaryOp::NotEq => {
        if let (Some(left), Some(right)) = (self.eval_int(&bin.left), self.eval_int(&bin.right)) {
          Some(left != right)
        } else {
          let left_str = self.expr_to_string_value(&bin.left)?;
          let right_str = self.expr_to_string_value(&bin.right)?;
          Some(left_str != right_str)
        }
      }
      BinaryOp::Lt => {
        let left = self.eval_int(&bin.left)?;
        let right = self.eval_int(&bin.right)?;
        Some(left < right)
      }
      BinaryOp::LtEq => {
        let left = self.eval_int(&bin.left)?;
        let right = self.eval_int(&bin.right)?;
        Some(left <= right)
      }
      BinaryOp::Gt => {
        let left = self.eval_int(&bin.left)?;
        let right = self.eval_int(&bin.right)?;
        Some(left > right)
      }
      BinaryOp::GtEq => {
        let left = self.eval_int(&bin.left)?;
        let right = self.eval_int(&bin.right)?;
        Some(left >= right)
      }
      BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Mod => None,
      BinaryOp::And => {
        let left = self.eval_expr(&bin.left)?;
        let right = self.eval_expr(&bin.right)?;
        Some(left && right)
      }
      BinaryOp::Or => {
        let left = self.eval_expr(&bin.left)?;
        let right = self.eval_expr(&bin.right)?;
        Some(left || right)
      }
      BinaryOp::Xor => {
        let left = self.eval_expr(&bin.left)?;
        let right = self.eval_expr(&bin.right)?;
        Some(left != right)
      }
      _ => None,
    }
  }

  /// Evaluate a compile-time integer expression.
  fn eval_int(&self, expr: &Expr) -> Option<i64> {
    match expr {
      Expr::IntLiteral(lit) => Some(lit.value),
      Expr::CompilerConst(_) => None,
      Expr::Binary(bin) => self.eval_int_binary(bin),
      Expr::Unary(un) => {
        if matches!(un.operator, UnaryOp::Neg) {
          self.eval_int(&un.operand).map(|v| -v)
        } else {
          None
        }
      }
      Expr::Grouped(inner) => self.eval_int(inner),
      _ => None,
    }
  }

  /// Evaluate a compile-time integer binary expression.
  fn eval_int_binary(&self, bin: &BinaryExpr) -> Option<i64> {
    match bin.operator {
      BinaryOp::Add => {
        let left = self.eval_int(&bin.left)?;
        let right = self.eval_int(&bin.right)?;
        Some(left + right)
      }
      BinaryOp::Sub => {
        let left = self.eval_int(&bin.left)?;
        let right = self.eval_int(&bin.right)?;
        Some(left - right)
      }
      BinaryOp::Mul => {
        let left = self.eval_int(&bin.left)?;
        let right = self.eval_int(&bin.right)?;
        Some(left * right)
      }
      BinaryOp::Div => {
        let left = self.eval_int(&bin.left)?;
        let right = self.eval_int(&bin.right)?;
        if right == 0 { None } else { Some(left / right) }
      }
      BinaryOp::Mod => {
        let left = self.eval_int(&bin.left)?;
        let right = self.eval_int(&bin.right)?;
        if right == 0 { None } else { Some(left % right) }
      }
      _ => None,
    }
  }

  /// Evaluate a compiler constant.
  fn eval_compiler_const(&self, cc: &CompilerConst) -> Option<bool> {
    match cc.kind {
      CompilerConstKind::Main => Some(true),
      CompilerConstKind::SourceFile => Some(true),
      CompilerConstKind::SourceLine => Some(true),
      CompilerConstKind::CompileTime => Some(true),
      CompilerConstKind::CompilerVersion => Some(true),
      CompilerConstKind::Function => Some(true),
      CompilerConstKind::Posix => Some(cfg!(unix)),
      CompilerConstKind::Linux => Some(cfg!(any(target_os = "linux", target_os = "android"))),
      CompilerConstKind::Darwin => Some(cfg!(target_vendor = "apple")),
      CompilerConstKind::Wasi => Some(cfg!(target_os = "wasi")),
      CompilerConstKind::Windows => Some(cfg!(target_family = "windows")),
      CompilerConstKind::Debug => Some(self.is_debug),
      CompilerConstKind::Mode => Some(true), // #mode is always a non-empty string
    }
  }

  /// Convert an expression to its string value.
  fn expr_to_string_value(&self, expr: &Expr) -> Option<String> {
    match expr {
      Expr::StringLiteral(lit) => {
        let mut result = String::new();
        for part in &lit.parts {
          match part {
            StringPart::Text(text) => result.push_str(&text.node),
            StringPart::EmbeddedValue(_) => return None,
          }
        }
        Some(result)
      }
      Expr::CompilerConst(cc) => self.compiler_const_to_string(cc),
      Expr::Grouped(inner) => self.expr_to_string_value(inner),
      _ => None,
    }
  }

  /// Convert a compiler constant to its string representation.
  fn compiler_const_to_string(&self, cc: &CompilerConst) -> Option<String> {
    match cc.kind {
      CompilerConstKind::Main => Some("main".to_string()),
      CompilerConstKind::SourceFile => Some(cc.location.source_file.clone()),
      CompilerConstKind::SourceLine => Some(cc.location.line.to_string()),
      CompilerConstKind::CompileTime => Some("compile-time".to_string()),
      CompilerConstKind::CompilerVersion => Some(env!("CARGO_PKG_VERSION").to_string()),
      CompilerConstKind::Function => Some("function".to_string()),
      CompilerConstKind::Posix => Some(cfg!(unix).to_string()),
      CompilerConstKind::Linux => {
        Some(cfg!(any(target_os = "linux", target_os = "android")).to_string())
      }
      CompilerConstKind::Darwin => Some(cfg!(target_vendor = "apple").to_string()),
      CompilerConstKind::Wasi => Some(cfg!(target_os = "wasi").to_string()),
      CompilerConstKind::Windows => Some(cfg!(target_family = "windows").to_string()),
      CompilerConstKind::Debug => Some(self.is_debug.to_string()),
      CompilerConstKind::Mode => Some(if self.test_mode {
        "test".to_string()
      } else {
        "run".to_string()
      }),
    }
  }

  /// Evaluate a compile-time expression to a comparable value (for `#switch`).
  fn eval_const_value(&self, expr: &Expr) -> Option<ConstValue> {
    match expr {
      Expr::BoolLiteral(lit) => Some(ConstValue::Bool(lit.value)),
      Expr::IntLiteral(lit) => Some(ConstValue::Int(lit.value)),
      Expr::UintLiteral(lit) => Some(ConstValue::Int(lit.value as i64)),
      Expr::BinaryLiteral(lit) => Some(ConstValue::Binary(lit.bytes.clone())),
      Expr::StringLiteral(lit) => {
        let mut result = String::new();
        for part in &lit.parts {
          match part {
            StringPart::Text(text) => result.push_str(&text.node),
            StringPart::EmbeddedValue(_) => return None,
          }
        }
        Some(ConstValue::Text(result))
      }
      Expr::CompilerConst(cc) => self.eval_compiler_const(cc).map(ConstValue::Bool),
      Expr::Grouped(inner) => self.eval_const_value(inner),
      Expr::Unary(un) => match un.operator {
        UnaryOp::Neg => self.eval_const_value(&un.operand).and_then(|v| match v {
          ConstValue::Int(i) => Some(ConstValue::Int(-i)),
          _ => None,
        }),
        UnaryOp::Not => self.eval_const_value(&un.operand).and_then(|v| match v {
          ConstValue::Bool(b) => Some(ConstValue::Bool(!b)),
          _ => None,
        }),
        _ => None,
      },
      Expr::Binary(bin) => match bin.operator {
        BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Mod => {
          self.eval_int_binary(bin).map(ConstValue::Int)
        }
        _ => None,
      },
      _ => None,
    }
  }
}

impl AnalyzerResults for OwnedAnalyzer {
  fn get_errors(&self) -> &[SemanticError] {
    &self.errors
  }

  fn get_warnings(&self) -> &[SemanticError] {
    &self.warnings
  }

  fn get_symbol_table(&self, scope: VarScope) -> SymbolTable {
    self.manager.get_symbol_table(scope)
  }

  fn get_all_symbol_tables(&self) -> HashMap<VarScope, SymbolTable> {
    self
      .manager
      .get_all_symbol_tables()
      .unwrap_or_else(|e| ice!("get_all_symbol_tables failed: {}", e))
  }

  fn get_defined_symbols(
    &self,
  ) -> &std::collections::HashMap<String, (String, SourceLocation, bool)> {
    &self.all_defined_symbols
  }

  fn get_used_symbols(&self) -> &std::collections::HashSet<String> {
    &self.used_symbols
  }

  fn get_used_symbol_locations(&self) -> &std::collections::HashSet<String> {
    &self.used_symbol_locations
  }

  fn get_unused_symbol_locations(&self) -> &std::collections::HashSet<String> {
    &self.unused_symbol_locations
  }

  fn lookup_var_type(&self, name: &str) -> Option<String> {
    self.manager.lookup_var_type(name)
  }

  fn lookup_function_return_type(&self, name: &str) -> Option<String> {
    self
      .manager
      .get_symbol_table(VarScope::Global)
      .get(name)
      .map(|sym| sym.data_type.clone())
  }

  fn lookup_function(&self, name: &str) -> Option<FnInfo> {
    self.manager.lookup_function(name)
  }
}

/// Check if an expression is a bare numeric literal (no type context).
fn is_bare_numeric_literal(expr: &Expr) -> bool {
  match expr {
    Expr::IntLiteral(_) | Expr::UintLiteral(_) | Expr::FloatLiteral(_) | Expr::HexLiteral(_) => {
      true
    }
    Expr::Grouped(inner) => is_bare_numeric_literal(inner),
    Expr::Unary(un) if matches!(un.operator, UnaryOp::Neg) => is_bare_numeric_literal(&un.operand),
    _ => false,
  }
}

/// Convenience function to analyze an AST with default options (LLVM backend).
pub fn analyze_ast(program: &Program) -> OwnedAnalyzer {
  analyze_ast_with_options(program, CompilerOptions::default())
}

/// Analyze an AST with specific compiler options.
pub fn analyze_ast_with_options(program: &Program, options: CompilerOptions) -> OwnedAnalyzer {
  let is_debug = options.is_debug;
  let checked_overflow = options.checked_overflow;
  let test_mode = options.test_mode;
  let mut manager = SqliteSymbolManager::new();

  // Register the default module (empty string) to satisfy FOREIGN KEY constraints
  manager.register_module("", "");

  // Register str as a pre-defined type
  manager.define_type_with_fields(
    "text",
    SourceLocation::dummy(),
    vec![
      ("ptr".to_string(), "pointer".to_string(), None, false, false),
      (
        "bytes".to_string(),
        "u64".to_string(),
        Some("<bytes>".to_string()),
        false,
        false,
      ),
      (
        "chars".to_string(),
        "u64".to_string(),
        Some("<chars>".to_string()),
        false,
        false,
      ),
    ],
  );

  // Register binary as a pre-defined type
  manager.define_type_with_fields(
    "binary",
    SourceLocation::dummy(),
    vec![
      ("ptr".to_string(), "pointer".to_string(), None, false, false),
      (
        "bytes".to_string(),
        "u64".to_string(),
        Some("<bytes>".to_string()),
        false,
        false,
      ),
    ],
  );

  // Extract results in a separate scope to release the borrow
  let (
    errors,
    warnings,
    all_defined_symbols,
    used_symbols,
    used_symbol_locations,
    unused_symbol_locations,
  ) = {
    let mut analyzer = SemanticAnalyzer::with_mut_manager(&mut manager, options);
    analyzer.visit_program(program);

    // Pipeline validation: after semantic analysis, verify that every expression
    // in the AST has a concrete type. Any "unknown" type means the analyzer failed
    // to infer the type, and the compiler should abort rather than propagate "unknown"
    // into IR generation where it causes misleading debug output or incorrect code.
    analyzer.validate_all_expression_types(program);

    (
      analyzer.errors.clone(),
      analyzer.warnings.clone(),
      analyzer.all_defined_symbols.clone(),
      analyzer.used_symbols.clone(),
      analyzer.used_symbol_locations.clone(),
      analyzer.unused_symbol_locations.clone(),
    )
  }; // analyzer is dropped here, releasing the borrow on manager

  OwnedAnalyzer {
    manager,
    errors,
    warnings,
    all_defined_symbols,
    used_symbols,
    used_symbol_locations,
    unused_symbol_locations,
    is_debug,
    checked_overflow,
    test_mode,
  }
}

/// Process compile-time if directives by filtering the program AST.
/// This function evaluates #if conditions and removes statements from branches that are not taken.
/// NOTE: This only works with SemanticAnalyzer (not OwnedAnalyzer due to lifetime constraints).
/// For OwnedAnalyzer, the program is returned unprocessed.
pub fn process_ct_directives(program: &Program, analyzer: &OwnedAnalyzer) -> Program {
  // Process ct_if directives by evaluating conditions and keeping only selected branches
  let mut new_statements = Vec::new();
  for stmt in &program.statements {
    process_statement(stmt, analyzer, &mut new_statements);
  }
  Program {
    statements: new_statements,
    location: program.location.clone(),
    global_symbol_table: RefCell::new(None),
  }
}

/// Recursively process a statement, handling ct_if directives
fn process_statement(stmt: &Stmt, analyzer: &OwnedAnalyzer, output: &mut Vec<Stmt>) {
  match stmt {
    Stmt::CtIf(ct_if) => match analyzer.eval_condition(&ct_if.condition) {
      Some(true) => {
        for then_stmt in &ct_if.then_branch {
          process_statement(then_stmt, analyzer, output);
        }
      }
      Some(false) => {
        let mut branch_taken = false;
        for (cond, branch) in &ct_if.else_if_branches {
          match analyzer.eval_condition(cond) {
            Some(true) => {
              for branch_stmt in branch {
                process_statement(branch_stmt, analyzer, output);
              }
              branch_taken = true;
              break;
            }
            Some(false) => {}
            None => unreachable!(
              "unevaluable #if else-if condition reached IR generation (should be a compile-time error)"
            ),
          }
        }

        if !branch_taken && let Some(else_branch) = &ct_if.else_branch {
          for else_stmt in else_branch {
            process_statement(else_stmt, analyzer, output);
          }
        }
      }
      None => unreachable!(
        "unevaluable #if condition reached IR generation (should be a compile-time error)"
      ),
    },
    Stmt::CtWhen(ct_when) => match analyzer.eval_condition(&ct_when.condition) {
      Some(true) => {
        for stmt in &ct_when.body {
          process_statement(stmt, analyzer, output);
        }
      }
      Some(false) => {}
      None => unreachable!(
        "unevaluable #when condition reached IR generation (should be a compile-time error)"
      ),
    },
    Stmt::CtMatch(ct_match) => {
      let mut taken = false;
      for arm in &ct_match.arms {
        match analyzer.eval_condition(&arm.guard) {
          Some(true) => {
            for stmt in &arm.body {
              process_statement(stmt, analyzer, output);
            }
            taken = true;
            break;
          }
          Some(false) => {}
          None => unreachable!(
            "unevaluable #match guard reached IR generation (should be a compile-time error)"
          ),
        }
      }
      if !taken {
        for stmt in &ct_match.else_arm {
          process_statement(stmt, analyzer, output);
        }
      }
    }
    Stmt::CtSwitch(ct_switch) => match analyzer.eval_const_value(&ct_switch.value) {
      Some(value) => {
        let mut matched = false;
        for case in &ct_switch.cases {
          match analyzer.eval_const_value(&case.value) {
            Some(case_value) if case_value == value => {
              for stmt in &case.body {
                process_statement(stmt, analyzer, output);
              }
              matched = true;
              break;
            }
            Some(_) => {}
            None => unreachable!(
              "unevaluable #switch case value reached IR generation (should be a compile-time error)"
            ),
          }
        }
        if !matched {
          for stmt in &ct_switch.default_case {
            process_statement(stmt, analyzer, output);
          }
        }
      }
      None => unreachable!(
        "unevaluable #switch value reached IR generation (should be a compile-time error)"
      ),
    },
    // For other statement types, keep them as-is (but they might contain nested ct_ifs in blocks)
    _ => output.push(stmt.clone()),
  }
}

/// Analyze an AST with stdlib function signatures pre-loaded.
/// This ensures that stdlib functions are known during analysis.
pub fn analyze_ast_with_stdlib(program: &Program) -> OwnedAnalyzer {
  let mut manager = SqliteSymbolManager::new();

  // Register the default module (empty string) to satisfy FOREIGN KEY constraints
  manager.register_module("", "");

  // Register str as a pre-defined type
  manager.define_type_with_fields(
    "text",
    SourceLocation::dummy(),
    vec![
      ("ptr".to_string(), "pointer".to_string(), None, false, false),
      (
        "bytes".to_string(),
        "u64".to_string(),
        Some("<bytes>".to_string()),
        false,
        false,
      ),
      (
        "chars".to_string(),
        "u64".to_string(),
        Some("<chars>".to_string()),
        false,
        false,
      ),
    ],
  );

  // Register binary as a pre-defined type
  manager.define_type_with_fields(
    "binary",
    SourceLocation::dummy(),
    vec![
      ("ptr".to_string(), "pointer".to_string(), None, false, false),
      (
        "bytes".to_string(),
        "u64".to_string(),
        Some("<bytes>".to_string()),
        false,
        false,
      ),
    ],
  );

  // Extract results in a separate scope to release the borrow
  let (
    errors,
    warnings,
    all_defined_symbols,
    used_symbols,
    used_symbol_locations,
    unused_symbol_locations,
  ) = {
    let mut analyzer = SemanticAnalyzer::with_mut_manager(&mut manager, CompilerOptions::default());

    // Set up module resolver for multi-file compilation
    use std::path::PathBuf;
    let resolver = Rc::new(RefCell::new(crate::semantic_analysis::ModuleResolver::new(
      PathBuf::from("."),
    )));
    analyzer.set_resolver(resolver.clone());
    analyzer.set_current_module_path(PathBuf::from("main.lale"));

    // Pre-load stdlib function signatures
    // This will now handle stdlib module dependencies through load_stdlib_signatures_recursive
    analyzer.load_stdlib_signatures();

    // Now analyze the main program (stdlib functions are now in the symbol table)
    analyzer.visit_program(program);

    (
      analyzer.errors.clone(),
      analyzer.warnings.clone(),
      analyzer.all_defined_symbols.clone(),
      analyzer.used_symbols.clone(),
      analyzer.used_symbol_locations.clone(),
      analyzer.unused_symbol_locations.clone(),
    )
  }; // analyzer is dropped here, releasing the borrow on manager

  OwnedAnalyzer {
    manager,
    errors,
    warnings,
    all_defined_symbols,
    used_symbols,
    used_symbol_locations,
    unused_symbol_locations,
    is_debug: true,
    checked_overflow: true,
    test_mode: false,
  }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
  use super::*;

  // Helper to create an identifier expression
  fn id(name: &str) -> Expr {
    Expr::Identifier(IdentifierExpr {
      path: vec![name.to_string()],
      location: SourceLocation::dummy(),
    })
  }

  // Helper to create an int literal
  fn int(v: i64) -> Expr {
    Expr::IntLiteral(IntLiteral {
      value: v,
      unit: None,
      location: SourceLocation::dummy(),
    })
  }

  // Helper to create a binary expression
  fn bin(op: BinaryOp, left: Expr, right: Expr) -> Expr {
    Expr::Binary(BinaryExpr {
      operator: op,
      left: Box::new(left),
      right: Box::new(right),
      location: SourceLocation::dummy(),
    })
  }

  // Helper to create a grouped expression
  fn grouped(inner: Expr) -> Expr {
    Expr::Grouped(Box::new(inner))
  }

  // Helper to create a conversion expression
  fn conv(inner: Expr, target: &str) -> Expr {
    let base_type = match target {
      "f64" => BaseType::F64,
      "i32" => BaseType::I32,
      "u8" => BaseType::U8,
      _ => BaseType::F64,
    };
    Expr::Conversion(ConversionExpr {
      operand: Box::new(inner),
      target_type: TypeName {
        base_type,
        array_element: None,
        lexicon_key: None,
        lexicon_value: None,
        function_signature: None,
        rank: 0,
        array_dimensions: Vec::new(),
        fill_value: None,
        optional_depth: 0,
        ownership: TypeOwnership::Owned,
        nested_ownership: Vec::new(),
        location: SourceLocation::dummy(),
      },
      location: SourceLocation::dummy(),
      format: None,
      implicit_text: false,
    })
  }

  // ==================== structurally_equal tests ====================

  #[test]
  fn test_structurally_equal_identifiers() {
    assert!(structurally_equal(&id("x"), &id("x")));
    assert!(!structurally_equal(&id("x"), &id("y")));
  }

  #[test]
  fn test_structurally_equal_binary_symmetric() {
    // x * 2 should equal x * 2
    let a = bin(BinaryOp::Mul, id("x"), int(2));
    let b = bin(BinaryOp::Mul, id("x"), int(2));
    assert!(structurally_equal(&a, &b));
  }

  #[test]
  fn test_structurally_equal_binary_different_left() {
    // x * 2 should NOT equal y * 2
    let a = bin(BinaryOp::Mul, id("x"), int(2));
    let b = bin(BinaryOp::Mul, id("y"), int(2));
    assert!(!structurally_equal(&a, &b));
  }

  #[test]
  fn test_structurally_equal_binary_different_right() {
    // x * 2 should NOT equal x * 3
    let a = bin(BinaryOp::Mul, id("x"), int(2));
    let b = bin(BinaryOp::Mul, id("x"), int(3));
    assert!(!structurally_equal(&a, &b));
  }

  #[test]
  fn test_structurally_equal_binary_different_operator() {
    // x * 2 should NOT equal x + 2
    let a = bin(BinaryOp::Mul, id("x"), int(2));
    let b = bin(BinaryOp::Add, id("x"), int(2));
    assert!(!structurally_equal(&a, &b));
  }

  #[test]
  fn test_structurally_equal_with_conversion() {
    // x as f64 * 2 should equal x as f64 * 2
    let a = bin(BinaryOp::Mul, conv(id("x"), "f64"), int(2));
    let b = bin(BinaryOp::Mul, conv(id("x"), "f64"), int(2));
    assert!(structurally_equal(&a, &b));
  }

  #[test]
  fn test_structurally_equal_with_grouped() {
    let a = grouped(bin(BinaryOp::Mul, id("x"), int(2)));
    let b = grouped(bin(BinaryOp::Mul, id("x"), int(2)));
    assert!(structurally_equal(&a, &b));
  }

  #[test]
  fn test_structurally_equal_grouped_vs_ungrouped() {
    // (x * 2) should NOT equal x * 2 (different structure)
    let a = grouped(bin(BinaryOp::Mul, id("x"), int(2)));
    let b = bin(BinaryOp::Mul, id("x"), int(2));
    assert!(!structurally_equal(&a, &b));
  }

  #[test]
  fn test_structurally_equal_int_literals() {
    assert!(structurally_equal(&int(0), &int(0)));
    assert!(structurally_equal(&int(42), &int(42)));
    assert!(!structurally_equal(&int(0), &int(1)));
  }

  // ==================== eval_const_value tests ====================

  fn bool_lit(v: bool) -> Expr {
    Expr::BoolLiteral(BoolLiteral {
      value: v,
      location: SourceLocation::dummy(),
    })
  }

  fn uint_lit(v: u64) -> Expr {
    Expr::UintLiteral(UintLiteral {
      value: v,
      unit: None,
      location: SourceLocation::dummy(),
    })
  }

  fn float_lit(v: f64) -> Expr {
    Expr::FloatLiteral(FloatLiteral {
      value: v,
      unit: None,
      location: SourceLocation::dummy(),
    })
  }

  fn str_lit(s: &str) -> Expr {
    Expr::StringLiteral(StringLiteral {
      parts: vec![StringPart::Text(Spanned::new(
        s.to_string(),
        SourceLocation::dummy(),
      ))],
      location: SourceLocation::dummy(),
    })
  }

  #[test]
  fn test_eval_const_value_int() {
    let analyzer = make_analyzer();
    assert_eq!(
      analyzer.eval_const_value(&int(42)),
      Some(ConstValue::Int(42))
    );
  }

  #[test]
  fn test_eval_const_value_uint() {
    let analyzer = make_analyzer();
    assert_eq!(
      analyzer.eval_const_value(&uint_lit(7)),
      Some(ConstValue::Int(7))
    );
  }

  #[test]
  fn test_eval_const_value_bool() {
    let analyzer = make_analyzer();
    assert_eq!(
      analyzer.eval_const_value(&bool_lit(true)),
      Some(ConstValue::Bool(true))
    );
    assert_eq!(
      analyzer.eval_const_value(&bool_lit(false)),
      Some(ConstValue::Bool(false))
    );
  }

  #[test]
  fn test_eval_const_value_string() {
    let analyzer = make_analyzer();
    assert_eq!(
      analyzer.eval_const_value(&str_lit("hello")),
      Some(ConstValue::Text("hello".to_string()))
    );
  }

  #[test]
  fn test_eval_const_value_arithmetic() {
    let analyzer = make_analyzer();
    assert_eq!(
      analyzer.eval_const_value(&bin(BinaryOp::Add, int(2), int(3))),
      Some(ConstValue::Int(5))
    );
    assert_eq!(
      analyzer.eval_const_value(&bin(
        BinaryOp::Mul,
        grouped(bin(BinaryOp::Add, int(2), int(3))),
        int(4)
      )),
      Some(ConstValue::Int(20))
    );
  }

  #[test]
  fn test_eval_const_value_negative() {
    let analyzer = make_analyzer();
    let neg_five = Expr::Unary(UnaryExpr {
      operator: UnaryOp::Neg,
      operand: Box::new(int(5)),
      location: SourceLocation::dummy(),
    });
    assert_eq!(
      analyzer.eval_const_value(&neg_five),
      Some(ConstValue::Int(-5))
    );
  }

  #[test]
  fn test_eval_const_value_unevaluable() {
    let analyzer = make_analyzer();
    assert_eq!(analyzer.eval_const_value(&id("runtime_var")), None);
  }

  // ==================== try_extract_constant_int tests ====================

  #[test]
  fn test_extract_simple_int() {
    assert_eq!(try_extract_constant_int(&int(5)), Some(5));
    assert_eq!(try_extract_constant_int(&int(0)), Some(0));
    assert_eq!(try_extract_constant_int(&int(-3)), Some(-3));
  }

  #[test]
  fn test_extract_through_conversion() {
    assert_eq!(try_extract_constant_int(&conv(int(0), "f64")), Some(0));
    assert_eq!(try_extract_constant_int(&conv(int(5), "f64")), Some(5));
  }

  #[test]
  fn test_extract_through_grouped() {
    assert_eq!(try_extract_constant_int(&grouped(int(0))), Some(0));
  }

  #[test]
  fn test_extract_non_literal() {
    assert_eq!(try_extract_constant_int(&id("x")), None);
    assert_eq!(
      try_extract_constant_int(&bin(BinaryOp::Add, int(1), int(2))),
      None
    );
  }

  // ==================== compare_against_constant tests ====================

  #[test]
  fn test_compare_gt_true_excludes_zero() {
    assert!(compare_against_constant(&id("x"), 0, &BinaryOp::Gt, true).is_some());
    assert!(compare_against_constant(&id("x"), 1, &BinaryOp::Gt, true).is_some());
    assert!(compare_against_constant(&id("x"), 42, &BinaryOp::Gt, true).is_some());
  }

  #[test]
  fn test_compare_gt_true_does_not_exclude_zero() {
    // x > -5 → zero NOT excluded (x could be -4..0)
    assert!(compare_against_constant(&id("x"), -5, &BinaryOp::Gt, true).is_none());
  }

  #[test]
  fn test_compare_gt_false_excludes_zero() {
    assert!(compare_against_constant(&id("x"), -1, &BinaryOp::Gt, false).is_some());
  }

  #[test]
  fn test_compare_gteq_true_excludes_zero() {
    assert!(compare_against_constant(&id("x"), 1, &BinaryOp::GtEq, true).is_some());
  }

  #[test]
  fn test_compare_gteq_true_does_not_exclude_zero() {
    // x >= 0 → zero NOT excluded
    assert!(compare_against_constant(&id("x"), 0, &BinaryOp::GtEq, true).is_none());
  }

  #[test]
  fn test_compare_lt_true_excludes_zero() {
    assert!(compare_against_constant(&id("x"), 0, &BinaryOp::Lt, true).is_some());
    assert!(compare_against_constant(&id("x"), -1, &BinaryOp::Lt, true).is_some());
  }

  #[test]
  fn test_compare_lt_true_does_not_exclude_zero() {
    // x < 5 → zero NOT excluded
    assert!(compare_against_constant(&id("x"), 5, &BinaryOp::Lt, true).is_none());
  }

  #[test]
  fn test_compare_lteq_true_excludes_zero() {
    // x <= -1 → zero excluded
    assert!(compare_against_constant(&id("x"), -1, &BinaryOp::LtEq, true).is_some());
  }

  #[test]
  fn test_compare_lteq_true_does_not_exclude_zero() {
    // x <= 0 → zero NOT excluded
    assert!(compare_against_constant(&id("x"), 0, &BinaryOp::LtEq, true).is_none());
  }

  #[test]
  fn test_compare_eq_true_nonzero() {
    // x == 5 → x ≠ 0 (since 5 ≠ 0)
    assert!(compare_against_constant(&id("x"), 5, &BinaryOp::Eq, true).is_some());
  }

  #[test]
  fn test_compare_eq_true_zero() {
    // x == 0 → does NOT prove x ≠ 0
    assert!(compare_against_constant(&id("x"), 0, &BinaryOp::Eq, true).is_none());
  }

  #[test]
  fn test_compare_eq_false_zero() {
    // x == 0 is false → x ≠ 0
    assert!(compare_against_constant(&id("x"), 0, &BinaryOp::Eq, false).is_some());
  }

  #[test]
  fn test_compare_noteq_true_zero() {
    // x != 0 is true → x ≠ 0
    assert!(compare_against_constant(&id("x"), 0, &BinaryOp::NotEq, true).is_some());
  }

  #[test]
  fn test_compare_noteq_true_nonzero() {
    // x != 5 is true → does NOT prove x ≠ 0
    assert!(compare_against_constant(&id("x"), 5, &BinaryOp::NotEq, true).is_none());
  }

  // ==================== extract_facts tests ====================

  #[test]
  fn test_extract_facts_from_not_eq_zero() {
    let expr = bin(BinaryOp::NotEq, id("x"), int(0));
    let facts = extract_facts(&expr, true);
    assert_eq!(facts.len(), 1);
    assert!(structurally_equal(&facts[0], &id("x")));
  }

  #[test]
  fn test_extract_facts_from_gt_zero() {
    let expr = bin(BinaryOp::Gt, id("x"), int(0));
    let facts = extract_facts(&expr, true);
    assert_eq!(facts.len(), 1);
    assert!(structurally_equal(&facts[0], &id("x")));
  }

  #[test]
  fn test_extract_facts_from_not_expr() {
    let inner = bin(BinaryOp::Eq, id("x"), int(0));
    let expr = Expr::Unary(UnaryExpr {
      operator: UnaryOp::Not,
      operand: Box::new(inner),
      location: SourceLocation::dummy(),
    });
    let facts = extract_facts(&expr, true);
    assert_eq!(facts.len(), 1);
    assert!(structurally_equal(&facts[0], &id("x")));
  }

  #[test]
  fn test_extract_facts_from_and() {
    let left = bin(BinaryOp::NotEq, id("x"), int(0));
    let right = bin(BinaryOp::Gt, id("y"), int(0));
    let expr = bin(BinaryOp::And, left, right);
    let facts = extract_facts(&expr, true);
    assert_eq!(facts.len(), 2);
  }

  #[test]
  fn test_extract_facts_from_and_false_gives_none() {
    let left = bin(BinaryOp::NotEq, id("x"), int(0));
    let right = bin(BinaryOp::Gt, id("y"), int(0));
    let expr = bin(BinaryOp::And, left, right);
    let facts = extract_facts(&expr, false);
    assert!(facts.is_empty());
  }

  #[test]
  fn test_extract_facts_with_conversion() {
    let left = conv(id("x"), "f64");
    let expr = bin(BinaryOp::NotEq, left.clone(), int(0));
    let facts = extract_facts(&expr, true);
    assert_eq!(facts.len(), 1);
    assert!(structurally_equal(&facts[0], &left));
  }

  #[test]
  fn test_extract_facts_constant_plus_expr_conservative() {
    let expr = bin(BinaryOp::NotEq, int(0), id("x"));
    let facts = extract_facts(&expr, true);
    assert_eq!(facts.len(), 1);
    assert!(structurally_equal(&facts[0], &id("x")));
  }

  #[test]
  fn test_extract_facts_from_gt_five() {
    // x + y > 5 → NotZero(x + y) because 5 > 0, so x + y ∈ [6, +∞]
    let left = bin(BinaryOp::Add, id("x"), id("y"));
    let expr = bin(BinaryOp::Gt, left.clone(), int(5));
    let facts = extract_facts(&expr, true);
    assert_eq!(facts.len(), 1);
    assert!(structurally_equal(&facts[0], &left));
  }

  #[test]
  fn test_extract_facts_irrelevant_condition() {
    // x + y > -5 → zero could be in range (x+y could be -4..0), so no fact
    let left = bin(BinaryOp::Add, id("x"), id("y"));
    let expr = bin(BinaryOp::Gt, left, int(-5));
    let facts = extract_facts(&expr, true);
    assert!(facts.is_empty());
  }

  // ==================== divisor_equivalent_forms tests ====================

  #[test]
  fn test_equivalent_forms_bare_identifier() {
    let x = id("x");
    let forms = divisor_equivalent_forms(&x);
    assert_eq!(forms.len(), 1);
  }

  #[test]
  fn test_equivalent_forms_conversion() {
    let expr = conv(id("x"), "f64");
    let forms = divisor_equivalent_forms(&expr);
    assert_eq!(forms.len(), 2);
    assert!(structurally_equal(forms[0], &expr));
    assert!(structurally_equal(forms[1], &id("x")));
  }

  #[test]
  fn test_equivalent_forms_grouped() {
    let expr = grouped(id("x"));
    let forms = divisor_equivalent_forms(&expr);
    assert_eq!(forms.len(), 2);
    assert!(structurally_equal(forms[0], &expr));
    assert!(structurally_equal(forms[1], &id("x")));
  }

  #[test]
  fn test_equivalent_forms_nested() {
    let inner = conv(id("x"), "f64");
    let expr = grouped(inner.clone());
    let forms = divisor_equivalent_forms(&expr);
    assert_eq!(forms.len(), 3);
    assert!(structurally_equal(forms[0], &expr));
    assert!(structurally_equal(forms[1], &inner));
    assert!(structurally_equal(forms[2], &id("x")));
  }

  // ==================== is_guarded_nonzero tests ====================

  fn make_analyzer() -> SemanticAnalyzer<'static> {
    let manager = Box::leak(Box::new(
      crate::semantic_analysis::sqlite_symbol_management::SqliteSymbolManager::new(),
    ));
    let options = crate::config::CompilerOptions {
      backend: crate::config::Backend::Interpreter,
      source_file: Some("test.lale".to_string()),
      stdlib: crate::config::StdlibLevel::None,
      is_debug: false,
      checked_overflow: true,
      test_mode: false,
    };
    SemanticAnalyzer::with_mut_manager(manager, options)
  }

  #[test]
  fn test_is_guarded_nonzero_constants() {
    let mut analyzer = make_analyzer();
    assert!(analyzer.is_guarded_nonzero(&int(5)));
    assert!(!analyzer.is_guarded_nonzero(&int(0)));
    assert!(analyzer.is_guarded_nonzero(&int(-1)));
  }

  #[test]
  fn test_is_guarded_nonzero_with_guard_stack() {
    let mut analyzer = make_analyzer();
    analyzer.push_guard_frame(vec![id("x")]);
    assert!(analyzer.is_guarded_nonzero(&id("x")));
    assert!(!analyzer.is_guarded_nonzero(&id("y")));
    analyzer.pop_guard_frame();
    assert!(!analyzer.is_guarded_nonzero(&id("x")));
  }

  #[test]
  fn test_is_guarded_nonzero_conversion_transparent() {
    let mut analyzer = make_analyzer();
    analyzer.push_guard_frame(vec![id("x")]);
    // Divisor is x as f64 — should still be guarded
    assert!(analyzer.is_guarded_nonzero(&conv(id("x"), "f64")));
    assert!(!analyzer.is_guarded_nonzero(&conv(id("y"), "f64")));
    analyzer.pop_guard_frame();
  }

  #[test]
  fn test_is_guarded_nonzero_conversion_fact_to_bare_divisor() {
    let mut analyzer = make_analyzer();
    analyzer.push_guard_frame(vec![conv(id("x"), "f64")]);
    // Divisor is bare x — should still be guarded
    assert!(analyzer.is_guarded_nonzero(&id("x")));
    analyzer.pop_guard_frame();
  }

  #[test]
  fn test_is_guarded_nonzero_with_binary_expression() {
    let mut analyzer = make_analyzer();
    let guarded = bin(BinaryOp::Mul, id("x"), int(2));
    analyzer.push_guard_frame(vec![guarded.clone()]);
    assert!(analyzer.is_guarded_nonzero(&guarded));
    // Different expression should not be guarded
    let other = bin(BinaryOp::Mul, id("x"), int(3));
    assert!(!analyzer.is_guarded_nonzero(&other));
    analyzer.pop_guard_frame();
  }

  // ==================== expr_const_value tests ====================

  #[test]
  fn test_expr_const_value_literals() {
    let analyzer = make_analyzer();
    assert_eq!(
      analyzer.expr_const_value(&int(42)),
      Some(ConstValue::Int(42))
    );
    assert_eq!(
      analyzer.expr_const_value(&uint_lit(7)),
      Some(ConstValue::Uint(7))
    );
    assert_eq!(
      analyzer.expr_const_value(&float_lit(2.5)),
      Some(ConstValue::float(2.5))
    );
    assert_eq!(
      analyzer.expr_const_value(&bool_lit(true)),
      Some(ConstValue::Bool(true))
    );
    assert_eq!(
      analyzer.expr_const_value(&str_lit("hello")),
      Some(ConstValue::Text("hello".to_string()))
    );
  }

  #[test]
  fn test_expr_const_value_wrappers_and_neg() {
    let analyzer = make_analyzer();
    assert_eq!(
      analyzer.expr_const_value(&grouped(int(5))),
      Some(ConstValue::Int(5))
    );
    assert_eq!(
      analyzer.expr_const_value(&conv(int(5), "f64")),
      Some(ConstValue::Int(5))
    );
    let neg = Expr::Unary(UnaryExpr {
      operator: UnaryOp::Neg,
      operand: Box::new(int(5)),
      location: SourceLocation::dummy(),
    });
    assert_eq!(analyzer.expr_const_value(&neg), Some(ConstValue::Int(-5)));
  }

  #[test]
  fn test_expr_const_value_identifier() {
    let analyzer = make_analyzer();
    let location = SourceLocation::dummy();
    let _ = analyzer.symbols.define_variable(
      VarScope::Global,
      "pi",
      &location,
      "f64",
      None,
      Linkage::Internal,
      true,
    );
    analyzer
      .symbols
      .update_variable_const_value("pi", Some(ConstValue::float(std::f64::consts::PI)));

    assert_eq!(
      analyzer.expr_const_value(&id("pi")),
      Some(ConstValue::float(std::f64::consts::PI))
    );
    assert_eq!(analyzer.expr_const_value(&id("nope")), None);
  }

  #[test]
  fn test_expr_const_value_binary_not_folded_yet() {
    let analyzer = make_analyzer();
    // Binary arithmetic is intentionally not folded in Phase 1.
    assert_eq!(
      analyzer.expr_const_value(&bin(BinaryOp::Add, int(2), int(3))),
      None
    );
  }

  // ==================== expr_const_value_typed tests ====================

  fn define_const_var(
    analyzer: &mut SemanticAnalyzer<'static>,
    name: &str,
    ty: &str,
    value: ConstValue,
  ) {
    let location = SourceLocation::dummy();
    let _ = analyzer.symbols.define_variable(
      VarScope::Global,
      name,
      &location,
      ty,
      None,
      Linkage::Internal,
      true,
    );
    analyzer
      .symbols
      .update_variable_const_value(name, Some(value));
  }

  #[test]
  fn test_typed_fold_add_literals_with_hint() {
    let mut analyzer = make_analyzer();
    let expr = bin(BinaryOp::Add, int(5), int(10));
    assert_eq!(
      analyzer.expr_const_value_typed(&expr, Some("i32")),
      EvalResult::Value(ConstValue::Int(15))
    );
  }

  #[test]
  fn test_typed_fold_add_variables() {
    let mut analyzer = make_analyzer();
    define_const_var(&mut analyzer, "a", "i32", ConstValue::Int(5));
    define_const_var(&mut analyzer, "b", "i32", ConstValue::Int(10));
    let expr = bin(BinaryOp::Add, id("a"), id("b"));
    assert_eq!(
      analyzer.expr_const_value_typed(&expr, None),
      EvalResult::Value(ConstValue::Int(15))
    );
  }

  #[test]
  fn test_typed_fold_unsigned_operands() {
    let mut analyzer = make_analyzer();
    define_const_var(&mut analyzer, "a", "u32", ConstValue::Uint(5));
    define_const_var(&mut analyzer, "b", "u32", ConstValue::Uint(10));
    let expr = bin(BinaryOp::Sub, id("a"), id("b"));
    assert_eq!(
      analyzer.expr_const_value_typed(&expr, None),
      EvalResult::Trap // 5 - 10 underflows u32
    );
  }

  #[test]
  fn test_typed_fold_overflow_traps() {
    let mut analyzer = make_analyzer();
    let expr = bin(BinaryOp::Add, int(127), int(1));
    assert_eq!(
      analyzer.expr_const_value_typed(&expr, Some("i8")),
      EvalResult::Trap
    );
  }

  #[test]
  fn test_typed_fold_comparison_uses_operand_type() {
    let mut analyzer = make_analyzer();
    define_const_var(&mut analyzer, "a", "i32", ConstValue::Int(5));
    define_const_var(&mut analyzer, "b", "i32", ConstValue::Int(10));
    let expr = bin(BinaryOp::Lt, id("a"), id("b"));
    assert_eq!(
      analyzer.expr_const_value_typed(&expr, None),
      EvalResult::Value(ConstValue::Bool(true))
    );
  }

  #[test]
  fn test_typed_fold_neg() {
    let mut analyzer = make_analyzer();
    let neg = Expr::Unary(UnaryExpr {
      operator: UnaryOp::Neg,
      operand: Box::new(int(5)),
      location: SourceLocation::dummy(),
    });
    assert_eq!(
      analyzer.expr_const_value_typed(&neg, Some("i32")),
      EvalResult::Value(ConstValue::Int(-5))
    );
  }

  #[test]
  fn test_typed_fold_nested_binary() {
    let mut analyzer = make_analyzer();
    define_const_var(&mut analyzer, "a", "i32", ConstValue::Int(5));
    define_const_var(&mut analyzer, "b", "i32", ConstValue::Int(10));
    define_const_var(&mut analyzer, "c", "i32", ConstValue::Int(2));
    let inner = bin(BinaryOp::Add, id("a"), id("b"));
    let expr = bin(BinaryOp::Mul, inner, id("c"));
    assert_eq!(
      analyzer.expr_const_value_typed(&expr, None),
      EvalResult::Value(ConstValue::Int(30))
    );
  }

  #[test]
  fn test_typed_fold_unknown_operand() {
    let mut analyzer = make_analyzer();
    define_const_var(&mut analyzer, "a", "i32", ConstValue::Int(5));
    let expr = bin(BinaryOp::Add, id("a"), id("missing"));
    assert_eq!(
      analyzer.expr_const_value_typed(&expr, None),
      EvalResult::Unknown
    );
  }

  #[test]
  fn test_typed_fold_trap_propagates_from_operand() {
    let mut analyzer = make_analyzer();
    // Inner `127 + 1` overflows i8; the outer `+ 1` must also trap.
    let inner = bin(BinaryOp::Add, int(127), int(1));
    let expr = bin(BinaryOp::Add, inner, int(1));
    assert_eq!(
      analyzer.expr_const_value_typed(&expr, Some("i8")),
      EvalResult::Trap
    );
  }

  #[test]
  fn test_typed_fold_non_numeric_operator_is_unknown() {
    let mut analyzer = make_analyzer();
    // Logical And operates on bools and is not a numeric fold.
    let expr = bin(BinaryOp::And, bool_lit(true), bool_lit(false));
    assert_eq!(
      analyzer.expr_const_value_typed(&expr, None),
      EvalResult::Unknown
    );
  }

  #[test]
  fn test_readonly_descriptor_fields_cover_text_and_binary() {
    assert!(is_readonly_descriptor_field("text", "ptr"));
    assert!(is_readonly_descriptor_field("text", "bytes"));
    assert!(is_readonly_descriptor_field("text", "chars"));
    assert!(is_readonly_descriptor_field("binary", "ptr"));
    assert!(is_readonly_descriptor_field("binary", "bytes"));
    // IR spellings carry a '%' prefix.
    assert!(is_readonly_descriptor_field("%text", "ptr"));
    // Not a descriptor field, or not a descriptor-bearing type.
    assert!(!is_readonly_descriptor_field("text", "length"));
    assert!(!is_readonly_descriptor_field("Point", "ptr"));
  }

  #[test]
  fn test_typed_fold_float_coerces_int_tag() {
    let mut analyzer = make_analyzer();
    // `5` stored as Int(5) in an f64 context folds as 5.0 + 0.5.
    let expr = bin(BinaryOp::Add, int(5), float_lit(0.5));
    assert_eq!(
      analyzer.expr_const_value_typed(&expr, Some("f64")),
      EvalResult::Value(ConstValue::float(5.5))
    );
  }

  #[test]
  fn test_typed_fold_division_by_zero_traps() {
    let mut analyzer = make_analyzer();
    let expr = bin(BinaryOp::Div, int(5), int(0));
    assert_eq!(
      analyzer.expr_const_value_typed(&expr, Some("i32")),
      EvalResult::Trap
    );
  }

  // ==================== built-in abs folding tests ====================

  fn abs_call(arg: Expr) -> Expr {
    Expr::FnCallExpr(FnCall {
      target: Spanned::new(vec!["abs".to_string()], SourceLocation::dummy()),
      arguments: vec![arg],
      unit: None,
      location: SourceLocation::dummy(),
      comments: AttachedComments::default(),
      inline_comments: Vec::new(),
    })
  }

  fn neg(inner: Expr) -> Expr {
    Expr::Unary(UnaryExpr {
      operator: UnaryOp::Neg,
      operand: Box::new(inner),
      location: SourceLocation::dummy(),
    })
  }

  fn define_var_without_const(analyzer: &mut SemanticAnalyzer<'static>, name: &str, ty: &str) {
    let location = SourceLocation::dummy();
    let _ = analyzer.symbols.define_variable(
      VarScope::Global,
      name,
      &location,
      ty,
      None,
      Linkage::Internal,
      true,
    );
  }

  fn define_shadowing_abs(analyzer: &mut SemanticAnalyzer<'static>) {
    let location = SourceLocation::dummy();
    let _ = analyzer.symbols.define_function(
      "abs",
      &location,
      "i8",
      None,
      FnInfo {
        parameters: Vec::new(),
        return_unit: None,
        body: Vec::new(),
      },
      Linkage::Internal,
    );
  }

  #[test]
  fn test_typed_fold_builtin_abs() {
    let mut analyzer = make_analyzer();
    let negative = abs_call(neg(int(5)));
    assert_eq!(
      analyzer.expr_const_value_typed(&negative, Some("i8")),
      EvalResult::Value(ConstValue::Int(5))
    );
    // A signed minimum has no representable absolute value in the same width.
    let minimum = abs_call(neg(int(128)));
    assert_eq!(
      analyzer.expr_const_value_typed(&minimum, Some("i8")),
      EvalResult::Trap
    );
    // An unsigned argument passes through (the source literal is tagged Int).
    let unsigned = abs_call(int(5));
    assert_eq!(
      analyzer.expr_const_value_typed(&unsigned, Some("u8")),
      EvalResult::Value(ConstValue::Uint(5))
    );
  }

  #[test]
  fn test_typed_fold_builtin_abs_shadowed_is_unknown() {
    let mut analyzer = make_analyzer();
    define_shadowing_abs(&mut analyzer);
    assert!(!analyzer.is_builtin_abs());
    let expr = abs_call(neg(int(5)));
    assert_eq!(
      analyzer.expr_const_value_typed(&expr, Some("i8")),
      EvalResult::Unknown
    );
  }

  #[test]
  fn test_is_constant_initializer_builtin_abs() {
    let mut analyzer = make_analyzer();
    // `-5` is constant, and `abs` folds it (even the trapping minimum is
    // constant; the specific overflow diagnostic reports it).
    assert!(analyzer.is_constant_initializer(&abs_call(neg(int(5))), Some("i8")));
    assert!(analyzer.is_constant_initializer(&abs_call(neg(int(128))), Some("i8")));
    // A variable with no compile-time value is not constant.
    define_var_without_const(&mut analyzer, "x", "i8");
    assert!(!analyzer.is_constant_initializer(&abs_call(id("x")), Some("i8")));
    // A shadowing user-defined `abs` is a regular call, not a constant fold.
    let mut shadowed = make_analyzer();
    define_shadowing_abs(&mut shadowed);
    assert!(!shadowed.is_constant_initializer(&abs_call(neg(int(5))), Some("i8")));
  }
}
