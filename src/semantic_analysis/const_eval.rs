//! Typed binary folding for compile-time constant evaluation.
//!
//! This module is the shared arithmetic core for constant-propagation consumers
//! (dead-branch elimination, compound-assignment folding, and — later — a more
//! precise division-by-zero / unsigned-underflow proof). Unlike
//! [`super::const_value::ConstValue`], which only stores a value, this module
//! knows the *declared numeric type* of an operation and can therefore fold an
//! expression to the exact value the interpreter would produce — including
//! trapping on integer overflow and rejecting `NaN`.
//!
//! # Semantics (must match the interpreter in `src/interpreter.rs`)
//!
//! * **Integers** are folded in `i128`/`u128` to avoid intermediate overflow,
//!   then reduced to the declared width:
//!   * `+`, `-`, `*`, unary `-` trap on overflow/underflow when
//!     `checked_overflow` is true (the default), and wrap two's-complement
//!     otherwise.
//!   * `/` and `%` **always** wrap (`MIN / -1 == MIN`, `MIN % -1 == 0`) and only
//!     trap on a zero divisor. Integer `/` truncates toward zero; `%` uses the
//!     Euclidean remainder (non-negative result, matching `i64::rem_euclid`).
//! * **Floats** are folded in `f64` (the interpreter represents all float
//!   widths — including `f16` — as `f64`, so no per-width rounding is applied).
//!   Division/remainder by zero traps; a result of `NaN` traps per Lale's
//!   "no silent errors" policy (see §5.25 in `doc/ARCHITECTURE.md`).
//! * **Comparisons** fold to a `Bool` constant. A comparison involving `NaN`
//!   traps (it is not a clean boolean).
//!
//! # Three-valued result
//!
//! [`EvalResult`] distinguishes a folded [`EvalResult::Value`] from
//! [`EvalResult::Unknown`] (an operand was not a known constant) and
//! [`EvalResult::Trap`] (the operation would trap at runtime). Consumers decide
//! how to interpret each: for dead-branch elimination both `Unknown` and `Trap`
//! mean "emit both branches" (conservative); for a compile-time proof, `Trap`
//! can be reported as an error.

use super::const_value::ConstValue;
use super::type_conversion::NumericTypeInfo;
use crate::ast::BinaryOp;

/// The result of folding a typed numeric operation at compile time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvalResult {
  /// The operation produced a concrete constant.
  Value(ConstValue),
  /// Not enough information: an operand is not a known compile-time constant.
  Unknown,
  /// The operation traps at runtime (overflow, underflow, division by zero, or
  /// a floating-point `NaN` result).
  Trap,
}

impl EvalResult {
  /// True if this is a folded constant value.
  pub fn is_value(&self) -> bool {
    matches!(self, EvalResult::Value(_))
  }

  /// True if this could not be folded because an operand was unknown.
  pub fn is_unknown(&self) -> bool {
    matches!(self, EvalResult::Unknown)
  }

  /// True if this operation traps at runtime.
  pub fn is_trap(&self) -> bool {
    matches!(self, EvalResult::Trap)
  }

  /// Extract the folded value, if any.
  pub fn into_value(self) -> Option<ConstValue> {
    match self {
      EvalResult::Value(v) => Some(v),
      EvalResult::Unknown | EvalResult::Trap => None,
    }
  }
}

/// A binary arithmetic operator supported by the fold core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArithOp {
  Add,
  Sub,
  Mul,
  Div,
  Rem,
}

/// A comparison operator supported by the fold core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpOp {
  Eq,
  Ne,
  Lt,
  Le,
  Gt,
  Ge,
}

/// The numeric fold requested by a binary operator, when it is supported by the
/// typed constant evaluator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumericFoldOp {
  Arith(ArithOp),
  Cmp(CmpOp),
}

/// Map a binary operator to a numeric fold, or `None` if the operator is not
/// foldable by the arithmetic/comparison core (logical/bitwise/shift/pow/vector
/// operations, string append, …).
///
/// [`operator_fold`] is the operator-level entry point: it covers the numeric
/// core *and* the bit-oriented and power folds.
///
/// `Dot` maps to multiplication: a scalar dot product is multiplication, while a
/// vector dot product has vector operands (which are never tracked as constants,
/// so it folds to `Unknown`).
pub fn numeric_fold_op(op: BinaryOp) -> Option<NumericFoldOp> {
  match op {
    BinaryOp::Add => Some(NumericFoldOp::Arith(ArithOp::Add)),
    BinaryOp::Sub => Some(NumericFoldOp::Arith(ArithOp::Sub)),
    BinaryOp::Mul => Some(NumericFoldOp::Arith(ArithOp::Mul)),
    BinaryOp::Div | BinaryOp::HadamardDiv => Some(NumericFoldOp::Arith(ArithOp::Div)),
    BinaryOp::Mod => Some(NumericFoldOp::Arith(ArithOp::Rem)),
    BinaryOp::Dot => Some(NumericFoldOp::Arith(ArithOp::Mul)),
    BinaryOp::Eq => Some(NumericFoldOp::Cmp(CmpOp::Eq)),
    BinaryOp::NotEq => Some(NumericFoldOp::Cmp(CmpOp::Ne)),
    BinaryOp::Lt => Some(NumericFoldOp::Cmp(CmpOp::Lt)),
    BinaryOp::LtEq => Some(NumericFoldOp::Cmp(CmpOp::Le)),
    BinaryOp::Gt => Some(NumericFoldOp::Cmp(CmpOp::Gt)),
    BinaryOp::GtEq => Some(NumericFoldOp::Cmp(CmpOp::Ge)),
    _ => None,
  }
}

/// Fold a binary arithmetic operation of declared type `info`.
///
/// `checked_overflow` mirrors the compiler's `--unchecked_overflow` flag: when
/// true (the default) integer `+`/`-`/`*` trap on overflow, otherwise they wrap.
/// It does not affect `/`/`%`, which always wrap.
pub fn fold_binary(
  op: ArithOp,
  info: &NumericTypeInfo,
  checked_overflow: bool,
  lhs: &ConstValue,
  rhs: &ConstValue,
) -> EvalResult {
  if info.is_float {
    fold_float_binary(op, lhs, rhs)
  } else if info.is_signed {
    fold_signed_binary(op, info, checked_overflow, lhs, rhs)
  } else {
    fold_unsigned_binary(op, info, checked_overflow, lhs, rhs)
  }
}

/// Fold a unary negation of declared type `info`.
///
/// Negation of an unsigned integer is not a valid Lale operation (the
/// interpreter rejects it), so it folds to [`EvalResult::Trap`].
pub fn fold_neg(info: &NumericTypeInfo, checked_overflow: bool, src: &ConstValue) -> EvalResult {
  if info.is_float {
    let f = to_f64(src);
    match f {
      None => EvalResult::Unknown,
      Some(f) => {
        let result = -f;
        if result.is_nan() {
          EvalResult::Trap
        } else {
          EvalResult::Value(ConstValue::float(result))
        }
      }
    }
  } else if info.is_signed {
    let i = match to_i128(src) {
      Some(i) => i,
      None => return EvalResult::Unknown,
    };
    let raw = i.wrapping_neg();
    if checked_overflow {
      let (min, max) = signed_range(info);
      if raw < min || raw > max {
        EvalResult::Trap
      } else {
        EvalResult::Value(ConstValue::Int(raw as i64))
      }
    } else {
      EvalResult::Value(ConstValue::Int(wrap_signed(raw, info.bits) as i64))
    }
  } else {
    // Unsigned negation is not a valid Lale operation.
    EvalResult::Trap
  }
}

/// Fold the built-in `abs` of declared type `info`.
///
/// Mirrors the interpreter's `Abs` instruction: unsigned values pass through,
/// a float has its sign cleared (a non-finite float traps), and a signed
/// integer's absolute value is computed. A signed minimum has no positive
/// representation in its own type, so it traps — unconditionally, because a
/// negative result is never acceptable (`--unchecked-overflow` does not wrap
/// it).
pub fn fold_abs(info: &NumericTypeInfo, src: &ConstValue) -> EvalResult {
  if info.is_float {
    let Some(f) = to_f64(src) else {
      return EvalResult::Unknown;
    };
    if !f.is_finite() {
      return EvalResult::Trap;
    }
    EvalResult::Value(ConstValue::float(f.abs()))
  } else if info.is_signed {
    let Some(i) = to_i128(src) else {
      return EvalResult::Unknown;
    };
    if i >= 0 {
      return EvalResult::Value(ConstValue::Int(i as i64));
    }
    let magnitude = -i;
    let (_, max) = signed_range(info);
    if magnitude > max {
      EvalResult::Trap
    } else {
      EvalResult::Value(ConstValue::Int(magnitude as i64))
    }
  } else {
    // Unsigned absolute value is the identity. Every `ConstValue::Uint`/
    // non-negative `Int` fits in `u64`, so the reduction is exact.
    match to_u128(src) {
      Some(u) => EvalResult::Value(ConstValue::Uint(u as u64)),
      None => EvalResult::Unknown,
    }
  }
}

/// Fold a comparison of declared type `info` to a `Bool` constant.
///
/// A comparison involving a `NaN` float operand traps rather than folding to a
/// (possibly misleading) boolean.
pub fn fold_cmp(
  op: CmpOp,
  info: &NumericTypeInfo,
  lhs: &ConstValue,
  rhs: &ConstValue,
) -> EvalResult {
  if info.is_float {
    let l = match to_f64(lhs) {
      Some(l) => l,
      None => return EvalResult::Unknown,
    };
    let r = match to_f64(rhs) {
      Some(r) => r,
      None => return EvalResult::Unknown,
    };
    if l.is_nan() || r.is_nan() {
      return EvalResult::Trap;
    }
    EvalResult::Value(ConstValue::Bool(cmp_f64(op, l, r)))
  } else if info.is_signed {
    let l = match to_i128(lhs) {
      Some(l) => l,
      None => return EvalResult::Unknown,
    };
    let r = match to_i128(rhs) {
      Some(r) => r,
      None => return EvalResult::Unknown,
    };
    EvalResult::Value(ConstValue::Bool(cmp_i128(op, l, r)))
  } else {
    let l = match to_u128(lhs) {
      Some(l) => l,
      None => return EvalResult::Unknown,
    };
    let r = match to_u128(rhs) {
      Some(r) => r,
      None => return EvalResult::Unknown,
    };
    EvalResult::Value(ConstValue::Bool(cmp_u128(op, l, r)))
  }
}

/// A shift operator supported by the fold core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShiftOp {
  Shl,
  Shr,
  UShr,
}

/// A bitwise operator supported by the fold core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitwiseOp {
  And,
  Or,
  Xor,
}

/// Fold a constant floating-point power.
///
/// The interpreter's `Pow` on floating-point operands rejects a non-finite
/// result (including NaN).
pub fn fold_pow(lhs: &ConstValue, rhs: &ConstValue) -> EvalResult {
  let (Some(base), Some(exp)) = (to_f64(lhs), to_f64(rhs)) else {
    return EvalResult::Unknown;
  };
  let result = base.powf(exp);
  if result.is_finite() {
    EvalResult::Value(ConstValue::float(result))
  } else {
    EvalResult::Trap
  }
}

/// Fold a constant integer power.
///
/// A negative exponent traps (integer exponentiation has no representable
/// fractional result). Overflow traps when `checked_overflow` is set and wraps
/// modulo the declared width otherwise, matching the interpreter's
/// `CheckedPow` and `Pow` instructions.
pub fn fold_integer_pow(
  info: &NumericTypeInfo,
  checked_overflow: bool,
  lhs: &ConstValue,
  rhs: &ConstValue,
) -> EvalResult {
  if info.is_signed {
    let (Some(l), Some(r)) = (to_i128(lhs), to_i128(rhs)) else {
      return EvalResult::Unknown;
    };
    if r < 0 {
      return EvalResult::Trap;
    }
    if checked_overflow {
      let (min, max) = signed_range(info);
      match checked_pow_i128(l, r as u128, min, max) {
        Some(v) => EvalResult::Value(ConstValue::Int(v as i64)),
        None => EvalResult::Trap,
      }
    } else {
      let bits = wrap_pow_u128(l as u128, r as u128, info.bits);
      EvalResult::Value(ConstValue::Int(wrap_signed(bits as i128, info.bits) as i64))
    }
  } else {
    let (Some(l), Some(r)) = (to_u128(lhs), to_u128(rhs)) else {
      return EvalResult::Unknown;
    };
    if checked_overflow {
      let max = unsigned_max(info);
      match checked_pow_u128(l, r, max) {
        Some(v) => EvalResult::Value(ConstValue::Uint(v as u64)),
        None => EvalResult::Trap,
      }
    } else {
      let bits = wrap_pow_u128(l, r, info.bits);
      EvalResult::Value(ConstValue::Uint(wrap_unsigned(bits, info.bits) as u64))
    }
  }
}

/// Integer exponentiation by squaring within the inclusive `[min, max]` range.
fn checked_pow_i128(mut base: i128, mut exp: u128, min: i128, max: i128) -> Option<i128> {
  let mut acc: i128 = 1;
  while exp > 0 {
    if exp & 1 == 1 {
      acc = acc.checked_mul(base)?;
      if acc < min || acc > max {
        return None;
      }
    }
    exp >>= 1;
    if exp > 0 {
      base = base.checked_mul(base)?;
      if base < min || base > max {
        return None;
      }
    }
  }
  Some(acc)
}

/// Unsigned integer exponentiation by squaring within `[0, max]`.
fn checked_pow_u128(mut base: u128, mut exp: u128, max: u128) -> Option<u128> {
  let mut acc: u128 = 1;
  while exp > 0 {
    if exp & 1 == 1 {
      acc = acc.checked_mul(base)?;
      if acc > max {
        return None;
      }
    }
    exp >>= 1;
    if exp > 0 {
      base = base.checked_mul(base)?;
      if base > max {
        return None;
      }
    }
  }
  Some(acc)
}

/// Wrapping exponentiation modulo `2^bits` (`--unchecked-overflow`).
fn wrap_pow_u128(mut base: u128, mut exp: u128, bits: usize) -> u128 {
  let mask = if bits >= 128 {
    u128::MAX
  } else {
    (1u128 << bits) - 1
  };
  let mut acc: u128 = 1;
  base &= mask;
  while exp > 0 {
    if exp & 1 == 1 {
      acc = acc.wrapping_mul(base) & mask;
    }
    exp >>= 1;
    if exp > 0 {
      base = base.wrapping_mul(base) & mask;
    }
  }
  acc
}

/// Fold a constant shift of declared type `info`.
///
/// Shifts follow the interpreter's 64-bit semantics: the value is shifted as an
/// `i64`/`u64`, a count outside `0..64` yields zero, and the result is then
/// reduced to the declared width (the same truncation a store performs).
pub fn fold_shift(
  op: ShiftOp,
  info: &NumericTypeInfo,
  lhs: &ConstValue,
  rhs: &ConstValue,
) -> EvalResult {
  if info.is_signed {
    let Some(l) = to_i128(lhs) else {
      return EvalResult::Unknown;
    };
    let Some(r) = to_i128(rhs) else {
      return EvalResult::Unknown;
    };
    let count = if (0..64).contains(&r) {
      Some(r as u32)
    } else {
      None
    };
    let raw: i64 = match (op, count) {
      (_, None) => 0,
      (ShiftOp::Shl, Some(count)) => (l as i64).wrapping_shl(count),
      (ShiftOp::Shr, Some(count)) => (l as i64) >> count,
      // Unsigned right shift reinterprets the signed value's bits.
      (ShiftOp::UShr, Some(count)) => ((l as i64) as u64 >> count) as i64,
    };
    EvalResult::Value(ConstValue::Int(wrap_signed(raw as i128, info.bits) as i64))
  } else {
    let Some(l) = to_u128(lhs) else {
      return EvalResult::Unknown;
    };
    let Some(r) = to_u128(rhs) else {
      return EvalResult::Unknown;
    };
    let count = if r < 64 { Some(r as u32) } else { None };
    let raw: u64 = match (op, count) {
      (_, None) => 0,
      (ShiftOp::Shl, Some(count)) => (l as u64).wrapping_shl(count),
      (ShiftOp::Shr | ShiftOp::UShr, Some(count)) => (l as u64) >> count,
    };
    EvalResult::Value(ConstValue::Uint(
      wrap_unsigned(raw as u128, info.bits) as u64
    ))
  }
}

/// Fold a constant bitwise operation of declared type `info`.
pub fn fold_bitwise(
  op: BitwiseOp,
  info: &NumericTypeInfo,
  lhs: &ConstValue,
  rhs: &ConstValue,
) -> EvalResult {
  if info.is_signed {
    let (Some(l), Some(r)) = (to_i128(lhs), to_i128(rhs)) else {
      return EvalResult::Unknown;
    };
    let raw = match op {
      BitwiseOp::And => l & r,
      BitwiseOp::Or => l | r,
      BitwiseOp::Xor => l ^ r,
    };
    EvalResult::Value(ConstValue::Int(wrap_signed(raw, info.bits) as i64))
  } else {
    let (Some(l), Some(r)) = (to_u128(lhs), to_u128(rhs)) else {
      return EvalResult::Unknown;
    };
    let raw = match op {
      BitwiseOp::And => l & r,
      BitwiseOp::Or => l | r,
      BitwiseOp::Xor => l ^ r,
    };
    EvalResult::Value(ConstValue::Uint(wrap_unsigned(raw, info.bits) as u64))
  }
}

/// Fold a constant text concatenation (`a ~ b`).
///
/// The interpreter's `Concat` joins the two byte sequences and records the
/// result's byte and character counts, so the fold is the concatenated string.
/// Array operands are not text constants and therefore stay on the runtime path.
pub fn fold_concat(lhs: &ConstValue, rhs: &ConstValue) -> EvalResult {
  match (lhs, rhs) {
    (ConstValue::Text(left), ConstValue::Text(right)) => {
      let mut joined = String::with_capacity(left.len() + right.len());
      joined.push_str(left);
      joined.push_str(right);
      EvalResult::Value(ConstValue::Text(joined))
    }
    _ => EvalResult::Unknown,
  }
}

/// Fold a constant bitwise inversion (`invert x`).
///
/// The interpreter inverts the full 64-bit value and the store truncates to the
/// declared width, so the fold reduces to `info.bits` as well.
pub fn fold_bit_not(info: &NumericTypeInfo, src: &ConstValue) -> EvalResult {
  if info.is_signed {
    let Some(value) = to_i128(src) else {
      return EvalResult::Unknown;
    };
    let raw = !(value as i64);
    EvalResult::Value(ConstValue::Int(wrap_signed(raw as i128, info.bits) as i64))
  } else {
    let Some(value) = to_u128(src) else {
      return EvalResult::Unknown;
    };
    let raw = !(value as u64);
    EvalResult::Value(ConstValue::Uint(
      wrap_unsigned(raw as u128, info.bits) as u64
    ))
  }
}

/// The constant fold selected by a binary operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpFold {
  /// Arithmetic or comparison, keyed off the declared numeric type.
  Numeric(NumericFoldOp),
  /// A bit shift of the declared width.
  Shift(ShiftOp),
  /// `and` / `or` / `xor` on bit patterns.
  Bitwise(BitwiseOp),
  /// `^` (integer exponentiation for integer operand types, `powf` for floats).
  Pow,
}

/// Map a binary operator to its constant fold, or `None` when the operator has
/// no constant fold (logical operators on booleans, `~`, vector/array `dot` and
/// `cross` reach IR generation only through the array path).
pub fn operator_fold(op: BinaryOp) -> Option<OpFold> {
  Some(match op {
    // Both left shifts are the same bit operation: the declared signedness
    // decides the result type, not the instruction.
    BinaryOp::UnsignedLeftShift | BinaryOp::SignedLeftShift => OpFold::Shift(ShiftOp::Shl),
    BinaryOp::UnsignedRightShift => OpFold::Shift(ShiftOp::UShr),
    BinaryOp::SignedRightShift => OpFold::Shift(ShiftOp::Shr),
    BinaryOp::BitAnd => OpFold::Bitwise(BitwiseOp::And),
    BinaryOp::BitOr => OpFold::Bitwise(BitwiseOp::Or),
    BinaryOp::BitXor => OpFold::Bitwise(BitwiseOp::Xor),
    BinaryOp::Pow => OpFold::Pow,
    other => OpFold::Numeric(numeric_fold_op(other)?),
  })
}

/// Fold one binary operation of declared operand type `info`.
///
/// `checked_overflow` applies to signed/unsigned `+`/`-`/`*` and integer `^`.
pub fn fold_binary_op(
  fold: OpFold,
  info: &NumericTypeInfo,
  checked_overflow: bool,
  lhs: &ConstValue,
  rhs: &ConstValue,
) -> EvalResult {
  match fold {
    OpFold::Numeric(NumericFoldOp::Arith(op)) => fold_binary(op, info, checked_overflow, lhs, rhs),
    OpFold::Numeric(NumericFoldOp::Cmp(op)) => fold_cmp(op, info, lhs, rhs),
    OpFold::Shift(op) => fold_shift(op, info, lhs, rhs),
    OpFold::Bitwise(op) => fold_bitwise(op, info, lhs, rhs),
    OpFold::Pow => {
      if info.is_float {
        fold_pow(lhs, rhs)
      } else {
        fold_integer_pow(info, checked_overflow, lhs, rhs)
      }
    }
  }
}

// ---------------------------------------------------------------------------
// Float folding (f64 — the interpreter stores every float width as f64).
// ---------------------------------------------------------------------------

fn fold_float_binary(op: ArithOp, lhs: &ConstValue, rhs: &ConstValue) -> EvalResult {
  let l = match to_f64(lhs) {
    Some(l) => l,
    None => return EvalResult::Unknown,
  };
  let r = match to_f64(rhs) {
    Some(r) => r,
    None => return EvalResult::Unknown,
  };

  // Matches the interpreter's ZeroCheck, which traps on an exactly-zero
  // (or negative-zero) divisor.
  if matches!(op, ArithOp::Div | ArithOp::Rem) && r == 0.0 {
    return EvalResult::Trap;
  }

  let result = match op {
    ArithOp::Add => l + r,
    ArithOp::Sub => l - r,
    ArithOp::Mul => l * r,
    ArithOp::Div => l / r,
    ArithOp::Rem => l % r,
  };

  if result.is_nan() {
    EvalResult::Trap
  } else {
    EvalResult::Value(ConstValue::float(result))
  }
}

// ---------------------------------------------------------------------------
// Signed integer folding.
// ---------------------------------------------------------------------------

fn fold_signed_binary(
  op: ArithOp,
  info: &NumericTypeInfo,
  checked_overflow: bool,
  lhs: &ConstValue,
  rhs: &ConstValue,
) -> EvalResult {
  let l = match to_i128(lhs) {
    Some(l) => l,
    None => return EvalResult::Unknown,
  };
  let r = match to_i128(rhs) {
    Some(r) => r,
    None => return EvalResult::Unknown,
  };

  // `/` and `%` trap only on a zero divisor; the result then wraps (no overflow
  // trap), matching the interpreter's plain `Div`/`Rem` instructions.
  let raw = match op {
    ArithOp::Add => l.wrapping_add(r),
    ArithOp::Sub => l.wrapping_sub(r),
    ArithOp::Mul => l.wrapping_mul(r),
    ArithOp::Div => {
      if r == 0 {
        return EvalResult::Trap;
      }
      l.wrapping_div(r)
    }
    ArithOp::Rem => {
      if r == 0 {
        return EvalResult::Trap;
      }
      // Euclidean remainder: non-negative for any divisor sign.
      l.rem_euclid(r)
    }
  };

  let always_wraps = matches!(op, ArithOp::Div | ArithOp::Rem);
  if checked_overflow && !always_wraps {
    let (min, max) = signed_range(info);
    if raw < min || raw > max {
      return EvalResult::Trap;
    }
    EvalResult::Value(ConstValue::Int(raw as i64))
  } else {
    EvalResult::Value(ConstValue::Int(wrap_signed(raw, info.bits) as i64))
  }
}

// ---------------------------------------------------------------------------
// Unsigned integer folding.
// ---------------------------------------------------------------------------

fn fold_unsigned_binary(
  op: ArithOp,
  info: &NumericTypeInfo,
  checked_overflow: bool,
  lhs: &ConstValue,
  rhs: &ConstValue,
) -> EvalResult {
  let l = match to_u128(lhs) {
    Some(l) => l,
    None => return EvalResult::Unknown,
  };
  let r = match to_u128(rhs) {
    Some(r) => r,
    None => return EvalResult::Unknown,
  };

  // `/` and `%` trap only on a zero divisor and cannot otherwise overflow.
  if matches!(op, ArithOp::Div | ArithOp::Rem) {
    if r == 0 {
      return EvalResult::Trap;
    }
    let result = match op {
      ArithOp::Div => l / r,
      ArithOp::Rem => l % r,
      _ => unreachable!("only Div/Rem reach this arm"),
    };
    return EvalResult::Value(ConstValue::Uint(result as u64));
  }

  let max = unsigned_max(info);
  if checked_overflow {
    let result = match op {
      ArithOp::Add => l.checked_add(r),
      ArithOp::Sub => l.checked_sub(r),
      ArithOp::Mul => l.checked_mul(r),
      ArithOp::Div | ArithOp::Rem => unreachable!("handled above"),
    };
    match result {
      None => EvalResult::Trap,
      Some(v) if v > max => EvalResult::Trap,
      Some(v) => EvalResult::Value(ConstValue::Uint(v as u64)),
    }
  } else {
    let result = match op {
      ArithOp::Add => l.wrapping_add(r),
      ArithOp::Sub => l.wrapping_sub(r),
      ArithOp::Mul => l.wrapping_mul(r),
      ArithOp::Div | ArithOp::Rem => unreachable!("handled above"),
    };
    EvalResult::Value(ConstValue::Uint(wrap_unsigned(result, info.bits) as u64))
  }
}

// ---------------------------------------------------------------------------
// Operand coercion — interpret a stored constant in the declared signedness.
//
// The `variables` table stores a literal's *source* tag (`Int` for an unsuffixed
// literal even when it was later inferred to an unsigned/float type), so these
// helpers coerce by declared type rather than requiring an exact tag match.
// ---------------------------------------------------------------------------

fn to_i128(v: &ConstValue) -> Option<i128> {
  match v {
    ConstValue::Int(i) => Some(*i as i128),
    ConstValue::Uint(u) if *u <= i64::MAX as u64 => Some(*u as i128),
    _ => None,
  }
}

fn to_u128(v: &ConstValue) -> Option<u128> {
  match v {
    ConstValue::Uint(u) => Some(*u as u128),
    ConstValue::Int(i) if *i >= 0 => Some(*i as u128),
    _ => None,
  }
}

fn to_f64(v: &ConstValue) -> Option<f64> {
  v.to_f64()
}

// ---------------------------------------------------------------------------
// Width reduction and range helpers.
// ---------------------------------------------------------------------------

/// The inclusive `(min, max)` range of a signed integer of `info.bits` width.
fn signed_range(info: &NumericTypeInfo) -> (i128, i128) {
  let min = -(1i128 << (info.bits - 1));
  let max = (1i128 << (info.bits - 1)) - 1;
  (min, max)
}

/// The inclusive maximum of an unsigned integer of `info.bits` width.
fn unsigned_max(info: &NumericTypeInfo) -> u128 {
  (1u128 << info.bits) - 1
}

/// Reduce an arbitrary-precision signed result to `bits`-bit two's complement.
fn wrap_signed(value: i128, bits: usize) -> i128 {
  let modulus = 1i128 << bits;
  let half = modulus >> 1;
  let mut v = value % modulus;
  if v >= half {
    v -= modulus;
  } else if v < -half {
    v += modulus;
  }
  v
}

/// Reduce an arbitrary-precision unsigned result to `bits` bits.
fn wrap_unsigned(value: u128, bits: usize) -> u128 {
  value & ((1u128 << bits) - 1)
}

// ---------------------------------------------------------------------------
// Comparison helpers.
// ---------------------------------------------------------------------------

fn cmp_i128(op: CmpOp, l: i128, r: i128) -> bool {
  match op {
    CmpOp::Eq => l == r,
    CmpOp::Ne => l != r,
    CmpOp::Lt => l < r,
    CmpOp::Le => l <= r,
    CmpOp::Gt => l > r,
    CmpOp::Ge => l >= r,
  }
}

fn cmp_u128(op: CmpOp, l: u128, r: u128) -> bool {
  match op {
    CmpOp::Eq => l == r,
    CmpOp::Ne => l != r,
    CmpOp::Lt => l < r,
    CmpOp::Le => l <= r,
    CmpOp::Gt => l > r,
    CmpOp::Ge => l >= r,
  }
}

fn cmp_f64(op: CmpOp, l: f64, r: f64) -> bool {
  match op {
    CmpOp::Eq => l == r,
    CmpOp::Ne => l != r,
    CmpOp::Lt => l < r,
    CmpOp::Le => l <= r,
    CmpOp::Gt => l > r,
    CmpOp::Ge => l >= r,
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn i8_info() -> NumericTypeInfo {
    NumericTypeInfo {
      bits: 8,
      is_signed: true,
      is_float: false,
    }
  }
  fn signed_info(bits: usize) -> NumericTypeInfo {
    NumericTypeInfo {
      bits,
      is_signed: true,
      is_float: false,
    }
  }
  fn u8_info() -> NumericTypeInfo {
    NumericTypeInfo {
      bits: 8,
      is_signed: false,
      is_float: false,
    }
  }
  fn u64_info() -> NumericTypeInfo {
    NumericTypeInfo {
      bits: 64,
      is_signed: false,
      is_float: false,
    }
  }
  fn f64_info() -> NumericTypeInfo {
    NumericTypeInfo {
      bits: 64,
      is_signed: true,
      is_float: true,
    }
  }

  fn int(v: i64) -> ConstValue {
    ConstValue::Int(v)
  }
  fn uint(v: u64) -> ConstValue {
    ConstValue::Uint(v)
  }

  #[test]
  fn signed_add_checked_overflow_traps() {
    // 127 + 1 overflows i8 in checked mode.
    assert_eq!(
      fold_binary(ArithOp::Add, &i8_info(), true, &int(127), &int(1)),
      EvalResult::Trap
    );
    // In-range addition folds normally.
    assert_eq!(
      fold_binary(ArithOp::Add, &i8_info(), true, &int(100), &int(27)),
      EvalResult::Value(int(127))
    );
  }

  #[test]
  fn signed_add_unchecked_wraps() {
    assert_eq!(
      fold_binary(ArithOp::Add, &i8_info(), false, &int(127), &int(1)),
      EvalResult::Value(int(-128))
    );
    assert_eq!(
      fold_binary(ArithOp::Add, &i8_info(), false, &int(100), &int(100)),
      EvalResult::Value(int(-56))
    );
  }

  #[test]
  fn signed_sub_checked_underflow_traps() {
    assert_eq!(
      fold_binary(ArithOp::Sub, &i8_info(), true, &int(-128), &int(1)),
      EvalResult::Trap
    );
    assert_eq!(
      fold_binary(ArithOp::Sub, &i8_info(), true, &int(10), &int(5)),
      EvalResult::Value(int(5))
    );
  }

  #[test]
  fn signed_mul_checked_overflow_traps() {
    assert_eq!(
      fold_binary(ArithOp::Mul, &i8_info(), true, &int(64), &int(2)),
      EvalResult::Trap
    );
    assert_eq!(
      fold_binary(ArithOp::Mul, &i8_info(), true, &int(7), &int(9)),
      EvalResult::Value(int(63))
    );
  }

  #[test]
  fn signed_neg_checked_overflow_traps() {
    assert_eq!(fold_neg(&i8_info(), true, &int(-128)), EvalResult::Trap);
    assert_eq!(
      fold_neg(&i8_info(), true, &int(-5)),
      EvalResult::Value(int(5))
    );
  }

  #[test]
  fn signed_neg_unchecked_wraps() {
    assert_eq!(
      fold_neg(&i8_info(), false, &int(-128)),
      EvalResult::Value(int(-128))
    );
  }

  #[test]
  fn signed_abs_folds_and_traps_on_minimum() {
    assert_eq!(fold_abs(&i8_info(), &int(-5)), EvalResult::Value(int(5)));
    assert_eq!(fold_abs(&i8_info(), &int(5)), EvalResult::Value(int(5)));
    // The signed minimum traps — there is no positive value in the same width,
    // and `--unchecked-overflow` does not change that.
    assert_eq!(fold_abs(&i8_info(), &int(-128)), EvalResult::Trap);
  }

  #[test]
  fn unsigned_abs_is_identity() {
    assert_eq!(
      fold_abs(&u8_info(), &uint(200)),
      EvalResult::Value(uint(200))
    );
  }

  #[test]
  fn float_abs_clears_sign_and_traps_on_non_finite() {
    assert_eq!(
      fold_abs(&f64_info(), &ConstValue::float(-2.5)),
      EvalResult::Value(ConstValue::float(2.5))
    );
    assert_eq!(
      fold_abs(&f64_info(), &ConstValue::float(f64::NAN)),
      EvalResult::Trap
    );
  }

  #[test]
  fn signed_abs_traps_on_every_signed_minimum() {
    assert_eq!(
      fold_abs(&signed_info(8), &int(i8::MIN as i64)),
      EvalResult::Trap
    );
    assert_eq!(
      fold_abs(&signed_info(16), &int(i16::MIN as i64)),
      EvalResult::Trap
    );
    assert_eq!(
      fold_abs(&signed_info(32), &int(i32::MIN as i64)),
      EvalResult::Trap
    );
    assert_eq!(fold_abs(&signed_info(64), &int(i64::MIN)), EvalResult::Trap);
  }

  #[test]
  fn signed_abs_of_min_plus_one_is_max() {
    assert_eq!(
      fold_abs(&signed_info(8), &int((i8::MIN as i64) + 1)),
      EvalResult::Value(int(i8::MAX as i64))
    );
    assert_eq!(
      fold_abs(&signed_info(16), &int((i16::MIN as i64) + 1)),
      EvalResult::Value(int(i16::MAX as i64))
    );
    assert_eq!(
      fold_abs(&signed_info(32), &int((i32::MIN as i64) + 1)),
      EvalResult::Value(int(i32::MAX as i64))
    );
    assert_eq!(
      fold_abs(&signed_info(64), &int(i64::MIN + 1)),
      EvalResult::Value(int(i64::MAX))
    );
  }

  #[test]
  fn unsigned_abs_accepts_int_tagged_literal() {
    // An unsuffixed literal is stored with the `Int` source tag; the declared
    // unsigned type coerces it.
    assert_eq!(fold_abs(&u8_info(), &int(5)), EvalResult::Value(uint(5)));
    assert_eq!(fold_abs(&u64_info(), &int(5)), EvalResult::Value(uint(5)));
  }

  #[test]
  fn float_abs_handles_negative_zero_and_infinities() {
    assert_eq!(
      fold_abs(&f64_info(), &ConstValue::float(-0.0)),
      EvalResult::Value(ConstValue::float(0.0))
    );
    assert_eq!(
      fold_abs(&f64_info(), &ConstValue::float(f64::INFINITY)),
      EvalResult::Trap
    );
    assert_eq!(
      fold_abs(&f64_info(), &ConstValue::float(f64::NEG_INFINITY)),
      EvalResult::Trap
    );
  }

  #[test]
  fn signed_div_wraps_min_div_neg_one() {
    // MIN / -1 wraps to MIN (always wrapping, even in checked mode).
    assert_eq!(
      fold_binary(ArithOp::Div, &i8_info(), true, &int(-128), &int(-1)),
      EvalResult::Value(int(-128))
    );
    // Truncation toward zero.
    assert_eq!(
      fold_binary(ArithOp::Div, &i8_info(), true, &int(-7), &int(2)),
      EvalResult::Value(int(-3))
    );
  }

  #[test]
  fn signed_rem_is_euclidean() {
    // Euclidean remainder is always non-negative, regardless of operand signs.
    assert_eq!(
      fold_binary(ArithOp::Rem, &i8_info(), true, &int(-5), &int(3)),
      EvalResult::Value(int(1))
    );
    assert_eq!(
      fold_binary(ArithOp::Rem, &i8_info(), true, &int(5), &int(-3)),
      EvalResult::Value(int(2))
    );
    assert_eq!(
      fold_binary(ArithOp::Rem, &i8_info(), true, &int(5), &int(3)),
      EvalResult::Value(int(2))
    );
    assert_eq!(
      fold_binary(ArithOp::Rem, &i8_info(), true, &int(-5), &int(-3)),
      EvalResult::Value(int(1))
    );
    // MIN % -1 == 0 (no overflow).
    assert_eq!(
      fold_binary(ArithOp::Rem, &i8_info(), true, &int(-128), &int(-1)),
      EvalResult::Value(int(0))
    );
  }

  #[test]
  fn division_by_zero_traps_for_ints() {
    assert_eq!(
      fold_binary(ArithOp::Div, &i8_info(), true, &int(5), &int(0)),
      EvalResult::Trap
    );
    assert_eq!(
      fold_binary(ArithOp::Rem, &u8_info(), true, &uint(5), &uint(0)),
      EvalResult::Trap
    );
  }

  #[test]
  fn unsigned_add_checked_overflow_traps() {
    assert_eq!(
      fold_binary(ArithOp::Add, &u8_info(), true, &uint(255), &uint(1)),
      EvalResult::Trap
    );
    assert_eq!(
      fold_binary(ArithOp::Add, &u8_info(), true, &uint(200), &uint(55)),
      EvalResult::Value(uint(255))
    );
  }

  #[test]
  fn unsigned_add_unchecked_wraps() {
    assert_eq!(
      fold_binary(ArithOp::Add, &u8_info(), false, &uint(255), &uint(1)),
      EvalResult::Value(uint(0))
    );
    assert_eq!(
      fold_binary(ArithOp::Add, &u8_info(), false, &uint(200), &uint(100)),
      EvalResult::Value(uint(44))
    );
  }

  #[test]
  fn unsigned_sub_underflow_traps_when_checked() {
    assert_eq!(
      fold_binary(ArithOp::Sub, &u8_info(), true, &uint(5), &uint(10)),
      EvalResult::Trap
    );
    assert_eq!(
      fold_binary(ArithOp::Sub, &u8_info(), true, &uint(10), &uint(5)),
      EvalResult::Value(uint(5))
    );
  }

  #[test]
  fn unsigned_sub_unchecked_wraps() {
    assert_eq!(
      fold_binary(ArithOp::Sub, &u8_info(), false, &uint(5), &uint(10)),
      EvalResult::Value(uint(251))
    );
  }

  #[test]
  fn unsigned_mul_checked_overflow_traps() {
    assert_eq!(
      fold_binary(ArithOp::Mul, &u8_info(), true, &uint(16), &uint(16)),
      EvalResult::Trap
    );
    // u64 * u64 that overflows u128 is definitely out of range.
    assert_eq!(
      fold_binary(
        ArithOp::Mul,
        &u64_info(),
        true,
        &uint(u64::MAX),
        &uint(u64::MAX)
      ),
      EvalResult::Trap
    );
  }

  #[test]
  fn unsigned_mul_unchecked_wraps_to_width() {
    // (2^64 - 1)^2 has low 64 bits == 1.
    assert_eq!(
      fold_binary(
        ArithOp::Mul,
        &u64_info(),
        false,
        &uint(u64::MAX),
        &uint(u64::MAX)
      ),
      EvalResult::Value(uint(1))
    );
  }

  #[test]
  fn unsigned_div_and_rem() {
    assert_eq!(
      fold_binary(ArithOp::Div, &u8_info(), true, &uint(200), &uint(3)),
      EvalResult::Value(uint(66))
    );
    assert_eq!(
      fold_binary(ArithOp::Rem, &u8_info(), true, &uint(200), &uint(3)),
      EvalResult::Value(uint(2))
    );
  }

  #[test]
  fn unsigned_neg_is_invalid() {
    assert_eq!(fold_neg(&u8_info(), true, &uint(5)), EvalResult::Trap);
  }

  #[test]
  fn float_arithmetic_folds() {
    assert_eq!(
      fold_binary(
        ArithOp::Add,
        &f64_info(),
        true,
        &ConstValue::float(1.5),
        &ConstValue::float(2.25)
      ),
      EvalResult::Value(ConstValue::float(3.75))
    );
    assert_eq!(
      fold_binary(
        ArithOp::Div,
        &f64_info(),
        true,
        &ConstValue::float(10.0),
        &ConstValue::float(4.0)
      ),
      EvalResult::Value(ConstValue::float(2.5))
    );
  }

  #[test]
  fn float_division_by_zero_traps() {
    assert_eq!(
      fold_binary(
        ArithOp::Div,
        &f64_info(),
        true,
        &ConstValue::float(1.0),
        &ConstValue::float(0.0)
      ),
      EvalResult::Trap
    );
    assert_eq!(
      fold_binary(
        ArithOp::Div,
        &f64_info(),
        true,
        &ConstValue::float(1.0),
        &ConstValue::float(-0.0)
      ),
      EvalResult::Trap
    );
  }

  #[test]
  fn float_nan_result_traps() {
    let nan = ConstValue::float(f64::NAN);
    assert_eq!(
      fold_binary(
        ArithOp::Add,
        &f64_info(),
        true,
        &nan,
        &ConstValue::float(1.0)
      ),
      EvalResult::Trap
    );
    assert_eq!(fold_neg(&f64_info(), true, &nan), EvalResult::Trap);
  }

  #[test]
  fn int_comparisons_fold() {
    assert_eq!(
      fold_cmp(CmpOp::Lt, &i8_info(), &int(-2), &int(3)),
      EvalResult::Value(ConstValue::Bool(true))
    );
    assert_eq!(
      fold_cmp(CmpOp::Ge, &u8_info(), &uint(200), &uint(100)),
      EvalResult::Value(ConstValue::Bool(true))
    );
    assert_eq!(
      fold_cmp(CmpOp::Eq, &u8_info(), &uint(1), &uint(2)),
      EvalResult::Value(ConstValue::Bool(false))
    );
  }

  #[test]
  fn float_comparison_folds() {
    assert_eq!(
      fold_cmp(
        CmpOp::Lt,
        &f64_info(),
        &ConstValue::float(1.0),
        &ConstValue::float(2.0)
      ),
      EvalResult::Value(ConstValue::Bool(true))
    );
  }

  #[test]
  fn float_nan_comparison_traps() {
    let nan = ConstValue::float(f64::NAN);
    assert_eq!(
      fold_cmp(CmpOp::Lt, &f64_info(), &nan, &ConstValue::float(1.0)),
      EvalResult::Trap
    );
    assert_eq!(
      fold_cmp(CmpOp::Eq, &f64_info(), &ConstValue::float(1.0), &nan),
      EvalResult::Trap
    );
  }

  #[test]
  fn non_numeric_operand_is_unknown() {
    assert_eq!(
      fold_binary(
        ArithOp::Add,
        &i8_info(),
        true,
        &ConstValue::Text("x".into()),
        &int(1)
      ),
      EvalResult::Unknown
    );
  }

  #[test]
  fn coerces_literal_tags_by_declared_type() {
    // An unsuffixed `5` stored as Int(5) in a float context folds as 5.0 + 0.5.
    assert_eq!(
      fold_binary(
        ArithOp::Add,
        &f64_info(),
        true,
        &int(5),
        &ConstValue::float(0.5)
      ),
      EvalResult::Value(ConstValue::float(5.5))
    );
    // Int(5) in an unsigned context folds as 5.
    assert_eq!(
      fold_binary(ArithOp::Add, &u8_info(), true, &int(5), &uint(1)),
      EvalResult::Value(uint(6))
    );
  }

  #[test]
  fn wrap_signed_matches_twos_complement() {
    assert_eq!(wrap_signed(128, 8), -128);
    assert_eq!(wrap_signed(200, 8), -56);
    assert_eq!(wrap_signed(-200, 8), 56);
    assert_eq!(wrap_signed(1i128 << 63, 64), i64::MIN as i128);
  }

  #[test]
  fn wrap_unsigned_matches_modulo() {
    assert_eq!(wrap_unsigned(256, 8), 0);
    assert_eq!(wrap_unsigned(300, 8), 44);
    assert_eq!(wrap_unsigned(u128::MAX, 64), u64::MAX as u128);
  }
}
