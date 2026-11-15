//! Type System and Type Checking
//!
//! This module handles type inference, type compatibility checking,
//! and type conversion for expressions.

use crate::ast::*;

/// True when a rendered type string denotes an array.
///
/// Two spellings reach this predicate: the legacy bracketed form (`f64[5]`,
/// `i32[3][4]`, and the empty literal `[]`) and the `array of T` form
/// (`array of i32`, `2D array of i32`, and the jagged `array of array of i32`).
///
/// Every array-recognition site routes through this one predicate so the two
/// spellings cannot diverge. A bracket-only test silently treats `array of T` as a
/// non-array, which is the failure mode LDP-0003 Phase 1 exists to remove.
pub fn is_array_type_str(type_str: &str) -> bool {
  type_str.contains('[') || type_str.contains("array of")
}

/// Type inference for expressions
pub struct TypeInference;

impl TypeInference {
  /// Rank of a rendered dynamic-array type string.
  ///
  /// `array of i32` is rank 1 and `2D array of f64` is rank 2. Returns `None`
  /// for every other spelling, including the bracketed forms (`i32[3]`,
  /// `i32[3][4]`) whose extents are part of the type.
  pub fn dynamic_array_rank(type_str: &str) -> Option<u64> {
    Self::split_dynamic_array(type_str).map(|(rank, _)| rank)
  }

  /// Element type of a rendered dynamic-array type string.
  ///
  /// `array of i32` yields `i32` and `2D array of f64` yields `f64`. Extents are
  /// values, not part of the type, so `array of i32 of 5 elements` renders
  /// without them. Returns `None` for a non-dynamic spelling.
  pub fn dynamic_array_element_type(type_str: &str) -> Option<&str> {
    Self::split_dynamic_array(type_str).map(|(_, element)| element)
  }

  /// Split a rendered dynamic-array type into its rank and its element spelling.
  ///
  /// Both spellings are handled: `array of T` is rank 1 and `ND array of T` is
  /// rank N. Anything that is not a dynamic-array type — including the bracketed
  /// forms — returns `None`.
  fn split_dynamic_array(type_str: &str) -> Option<(u64, &str)> {
    if let Some(inner) = type_str.strip_prefix("array of ") {
      return Some((1, inner));
    }
    let (digits, element) = type_str.split_once("D array of ")?;
    // The rank token is ASCII digits; anything else means this is not a
    // dynamic-array spelling. Parsing by hand keeps a malformed prefix from
    // being reported as an error: "not a rank" is an answer, not a failure.
    let mut rank: u64 = 0;
    for byte in digits.bytes() {
      if !byte.is_ascii_digit() {
        return None;
      }
      rank = rank.checked_mul(10)?.checked_add(u64::from(byte - b'0'))?;
    }
    if rank == 0 {
      return None;
    }
    Some((rank, element))
  }

  // Convert a BaseType to its string representation.
  pub fn base_type_to_string(base_type: &BaseType) -> String {
    match base_type {
      BaseType::U8 => "u8".to_string(),
      BaseType::I8 => "i8".to_string(),
      BaseType::U16 => "u16".to_string(),
      BaseType::I16 => "i16".to_string(),
      BaseType::U32 => "u32".to_string(),
      BaseType::I32 => "i32".to_string(),
      BaseType::U64 => "u64".to_string(),
      BaseType::I64 => "i64".to_string(),
      BaseType::F16 => "f16".to_string(),
      BaseType::F32 => "f32".to_string(),
      BaseType::F64 => "f64".to_string(),
      BaseType::Text => "text".to_string(),
      BaseType::Bool => "bool".to_string(),
      BaseType::Byte => "byte".to_string(),
      BaseType::Char => "char".to_string(),
      BaseType::Pointer => "pointer".to_string(),
      BaseType::Vec2 => "vec2".to_string(),
      BaseType::Vec3 => "vec3".to_string(),
      BaseType::Vec4 => "vec4".to_string(),
      BaseType::Custom(name) => name.clone(),
    }
  }

  /// Convert a TypeName to its string representation.
  /// Produces format: base_type (no dims) or base_type[dim1][dim2]... (with dims)
  pub fn type_name_to_string(type_name: &TypeName) -> String {
    let _base = match &type_name.base_type {
      BaseType::U8 => "u8".to_string(),
      BaseType::I8 => "i8".to_string(),
      BaseType::U16 => "u16".to_string(),
      BaseType::I16 => "i16".to_string(),
      BaseType::U32 => "u32".to_string(),
      BaseType::I32 => "i32".to_string(),
      BaseType::U64 => "u64".to_string(),
      BaseType::I64 => "i64".to_string(),
      BaseType::F16 => "f16".to_string(),
      BaseType::F32 => "f32".to_string(),
      BaseType::F64 => "f64".to_string(),
      BaseType::Text => "text".to_string(),
      BaseType::Bool => "bool".to_string(),
      BaseType::Byte => "byte".to_string(),
      BaseType::Char => "char".to_string(),
      BaseType::Pointer => "pointer".to_string(),
      BaseType::Vec2 => Self::format_vec("vec2", type_name),
      BaseType::Vec3 => Self::format_vec("vec3", type_name),
      BaseType::Vec4 => Self::format_vec("vec4", type_name),
      BaseType::Custom(name) => name.clone(),
    };

    Self::type_name_to_string_with_dimensions(type_name)
  }

  /// Format a vector type string including its inner type.
  fn format_vec(dim: &str, type_name: &TypeName) -> String {
    match &type_name.inner_type {
      Some(inner) => format!("{}<{}>", dim, Self::base_type_to_string(inner)),
      None => dim.to_string(),
    }
  }

  /// Convert a TypeName to its string representation with dimension information.
  /// For example: `i32[5]` or `f64[3][3]` instead of `[i32]`.
  /// This is used for storing array dimension metadata for compile-time bounds checking.
  pub fn type_name_to_string_with_dimensions(type_name: &TypeName) -> String {
    let body = if let Some(element) = &type_name.array_element {
      let elem = Self::type_name_to_string(element);
      let prefix = if type_name.rank > 1 {
        format!("{}D ", type_name.rank)
      } else {
        String::new()
      };
      let mut s = format!("{}array of {}", prefix, elem);
      if type_name.is_optional {
        s.push('?');
      }
      s
    } else {
      let base = match &type_name.base_type {
        BaseType::U8 => "u8".to_string(),
        BaseType::I8 => "i8".to_string(),
        BaseType::U16 => "u16".to_string(),
        BaseType::I16 => "i16".to_string(),
        BaseType::U32 => "u32".to_string(),
        BaseType::I32 => "i32".to_string(),
        BaseType::U64 => "u64".to_string(),
        BaseType::I64 => "i64".to_string(),
        BaseType::F16 => "f16".to_string(),
        BaseType::F32 => "f32".to_string(),
        BaseType::F64 => "f64".to_string(),
        BaseType::Text => "text".to_string(),
        BaseType::Bool => "bool".to_string(),
        BaseType::Byte => "byte".to_string(),
        BaseType::Char => "char".to_string(),
        BaseType::Pointer => "pointer".to_string(),
        BaseType::Vec2 => Self::format_vec("vec2", type_name),
        BaseType::Vec3 => Self::format_vec("vec3", type_name),
        BaseType::Vec4 => Self::format_vec("vec4", type_name),
        BaseType::Custom(name) => name.clone(),
      };

      // Extract dimension sizes if present and append as [N][M]... format
      let mut result = base;
      for dim_expr in &type_name.array_dimensions {
        // Try to extract literal integer from dimension expression
        if let Expr::IntLiteral(int_lit) = dim_expr {
          result.push('[');
          result.push_str(&int_lit.value.to_string());
          result.push(']');
        } else if let Expr::UintLiteral(uint_lit) = dim_expr {
          result.push('[');
          result.push_str(&uint_lit.value.to_string());
          result.push(']');
        } else {
          // Non-literal dimension: just append empty brackets as placeholder
          result.push_str("[]");
        }
      }
      if type_name.is_optional {
        result.push('?');
      }
      result
    };

    // Render the ownership wrapper, if any (LDP-0003 §4.2.11).
    match type_name.ownership {
      TypeOwnership::Owned => body,
      TypeOwnership::Ref { readonly } => {
        format!("{}ref of {}", if readonly { "readonly " } else { "" }, body)
      }
      TypeOwnership::View { readonly } => {
        format!(
          "{}view of {}",
          if readonly { "readonly " } else { "" },
          body
        )
      }
    }
  }

  /// Check if a type string represents an optional type (ends with `?`).
  pub fn is_optional_type(type_str: &str) -> bool {
    type_str.ends_with('?')
  }

  /// Whether a `TypeName` is an aggregate that is deep-copied when passed by
  /// value: `text`, an array, a user-defined struct/enum, or a vector whose
  /// element type is itself aggregate. Primitive vectors and `pointer` are not
  /// aggregate. Optionals classify by their inner type (`text?` is aggregate,
  /// `i32?` is not).
  pub fn is_aggregate(type_name: &TypeName) -> bool {
    // Arrays are aggregates in both spellings: the bracketed extents are
    // dimensions, and `array of T` carries its element instead.
    if type_name.is_array() || !type_name.array_dimensions.is_empty() {
      return true;
    }
    match &type_name.base_type {
      BaseType::Text | BaseType::Custom(_) => true,
      BaseType::Vec2 | BaseType::Vec3 | BaseType::Vec4 => type_name
        .inner_type
        .as_deref()
        .is_some_and(|inner| matches!(inner, BaseType::Text | BaseType::Custom(_))),
      _ => false,
    }
  }

  /// Get the inner type of an optional type by stripping the trailing `?`.
  /// Returns the original string if the type is not optional.
  pub fn optional_inner_type(type_str: &str) -> &str {
    type_str.strip_suffix('?').unwrap_or(type_str)
  }

  /// Check if two types are compatible (for assignment without explicit conversion).
  /// Types must match exactly; implicit conversions are not allowed.
  /// Exception: numeric literals are flexible and infer their type from context.
  /// Exception: optional types accept their inner concrete type (T → T? coercion).
  /// Comparison is case-insensitive to handle type name variations.
  pub fn types_compatible(lhs_type: &str, rhs_type: &str) -> bool {
    // Exact match always compatible (case-insensitive)
    if lhs_type.to_lowercase() == rhs_type.to_lowercase() {
      return true;
    }
    // Optional type coercion: T? and T are compatible
    if Self::is_optional_type(lhs_type) {
      let lhs_inner = Self::optional_inner_type(lhs_type);
      if lhs_inner.to_lowercase() == rhs_type.to_lowercase() {
        return true;
      }
    }
    if Self::is_optional_type(rhs_type) {
      let rhs_inner = Self::optional_inner_type(rhs_type);
      if lhs_type.to_lowercase() == rhs_inner.to_lowercase() {
        return true;
      }
    }
    // Empty array type compatible with any array type (for array literal inference)
    if ((is_array_type_str(lhs_type)) && rhs_type == "[]")
      || (lhs_type == "[]" && (is_array_type_str(rhs_type)))
    {
      return true;
    }

    // Handle array type format: type[dim1][dim2]... vs type[dim1][dim2]...
    if is_array_type_str(lhs_type) && is_array_type_str(rhs_type) {
      // Extract base types and dimensions
      if let (Some(lhs_base), Some(rhs_base)) = (
        Self::extract_array_base(lhs_type),
        Self::extract_array_base(rhs_type),
      ) {
        // Base types must be compatible (either exact match or both numeric)
        let base_compatible = lhs_base == rhs_base
          || (Self::is_numeric_base_type(&lhs_base) && Self::is_numeric_base_type(&rhs_base));

        if !base_compatible {
          return false;
        }

        // For dimensions: must be identical
        // No partial initialization allowed - arrays must be completely initialized
        let lhs_dims = Self::extract_array_dimensions(lhs_type);
        let rhs_dims = Self::extract_array_dimensions(rhs_type);

        // Dimensions must match exactly
        return lhs_dims == rhs_dims;
      }
    }
    false
  }

  /// Extract the base type from an array type string (e.g., "i32" from "i32[5][3]")
  fn extract_array_base(type_str: &str) -> Option<String> {
    type_str
      .find('[')
      .map(|bracket_pos| type_str[..bracket_pos].to_string())
  }

  /// Extract the dimension part from an array type string (e.g., "[5][3]" from "i32[5][3]")
  pub fn extract_array_dimensions(type_str: &str) -> String {
    if let Some(bracket_pos) = type_str.find('[') {
      type_str[bracket_pos..].to_string()
    } else {
      String::new()
    }
  }

  /// Check if a type is a numeric base type (not including arrays)
  fn is_numeric_base_type(base_type: &str) -> bool {
    matches!(
      base_type.to_lowercase().as_str(),
      "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f16" | "f32" | "f64"
    )
  }

  /// Check if a type string is a numeric type (case-insensitive, supports array notation).
  pub fn is_numeric_type(type_str: &str) -> bool {
    let normalized = type_str.to_lowercase();
    // Remove array brackets if present
    let base = normalized.trim_matches(|c: char| c == '[' || c == ']');
    matches!(
      base,
      "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f16" | "f32" | "f64"
    )
  }
}

/// Type checking operations for expressions
pub struct TypeChecker;

impl TypeChecker {
  /// Check if expression is a numeric value (literal or arithmetic expression) that can infer its type from context.
  /// This includes:
  /// - Direct numeric literals
  /// - Grouped/parenthesized numeric expressions
  /// - Binary arithmetic operations (which produce numeric results)
  /// - Unary operations on numeric values (except logical NOT)
  /// - Introspection operations that return numeric types (`size of`)
  pub fn is_numeric_valued(expr: &Expr) -> bool {
    match expr {
      // Direct numeric literals
      Expr::IntLiteral(_) | Expr::UintLiteral(_) | Expr::FloatLiteral(_) | Expr::HexLiteral(_) => {
        true
      }
      Expr::Grouped(inner) => Self::is_numeric_valued(inner),
      // Arithmetic expressions
      Expr::Binary(bin) => matches!(
        bin.operator,
        BinaryOp::Add
          | BinaryOp::Sub
          | BinaryOp::Mul
          | BinaryOp::Div
          | BinaryOp::Mod
          | BinaryOp::Pow
      ),
      // Unary operations
      Expr::Unary(un) => match un.operator {
        UnaryOp::Not => false,
        UnaryOp::TypeOf | UnaryOp::UnitOf => false, // String results
        UnaryOp::SizeOf => true,                    // Returns numeric u64
        UnaryOp::Neg | UnaryOp::Invert => Self::is_numeric_valued(&un.operand),
        _ => false,
      },
      _ => false,
    }
  }

  /// Check if an expression is a numeric *literal* or numeric *introspection*
  /// (`size of`) that can infer its type from an assignment
  /// context, possibly parenthesized or negated.
  ///
  /// Unlike [`Self::is_numeric_valued`], this deliberately excludes binary
  /// arithmetic: the result type of `x + y` is already determined by its
  /// operands (e.g. `u64` when `x` and `y` are `u64`), so it must not be
  /// silently coerced to a different numeric type on assignment.
  pub fn is_numeric_literal_expr(expr: &Expr) -> bool {
    match expr {
      Expr::IntLiteral(_) | Expr::UintLiteral(_) | Expr::FloatLiteral(_) | Expr::HexLiteral(_) => {
        true
      }
      Expr::Grouped(inner) => Self::is_numeric_literal_expr(inner),
      Expr::Unary(un) => match un.operator {
        UnaryOp::SizeOf => true,
        UnaryOp::Neg | UnaryOp::Invert => Self::is_numeric_literal_expr(&un.operand),
        _ => false,
      },
      _ => false,
    }
  }

  /// Check if an expression is (possibly parenthesized) binary arithmetic.
  /// The result type of such an expression is fixed by its operands, so it is
  /// treated differently from a bare literal when checking assignment.
  pub fn is_binary_arithmetic(expr: &Expr) -> bool {
    match expr {
      Expr::Binary(bin) => matches!(
        bin.operator,
        BinaryOp::Add
          | BinaryOp::Sub
          | BinaryOp::Mul
          | BinaryOp::Div
          | BinaryOp::Mod
          | BinaryOp::Pow
      ),
      Expr::Grouped(inner) => Self::is_binary_arithmetic(inner),
      _ => false,
    }
  }

  /// Check if an expression is a floating-point literal (possibly parenthesized
  /// or negated). A float literal may narrow to a smaller float type (precision
  /// loss is by design) but must not be converted to an integer type (that
  /// silently drops the fractional part — the same rule as a float variable).
  pub fn is_float_literal(expr: &Expr) -> bool {
    match expr {
      Expr::FloatLiteral(_) => true,
      Expr::Grouped(inner) => Self::is_float_literal(inner),
      Expr::Unary(un) => matches!(un.operator, UnaryOp::Neg) && Self::is_float_literal(&un.operand),
      _ => false,
    }
  }

  /// Get human-readable operator name for error messages.
  pub fn operator_name(op: &BinaryOp) -> &'static str {
    match op {
      BinaryOp::Add => "addition",
      BinaryOp::Sub => "subtraction",
      BinaryOp::Mul => "multiplication",
      BinaryOp::Div => "division",
      BinaryOp::Mod => "modulo",
      BinaryOp::Pow => "power",
      BinaryOp::Eq => "equality",
      BinaryOp::NotEq => "inequality",
      BinaryOp::Lt => "less-than",
      BinaryOp::LtEq => "less-than-or-equal",
      BinaryOp::Gt => "greater-than",
      BinaryOp::GtEq => "greater-than-or-equal",
      BinaryOp::And => "logical AND",
      BinaryOp::Or => "logical OR",
      BinaryOp::Xor => "logical XOR",
      BinaryOp::BitAnd => "bitwise AND",
      BinaryOp::BitOr => "bitwise OR",
      BinaryOp::BitXor => "bitwise XOR",
      BinaryOp::UnsignedLeftShift => "unsigned left shift",
      BinaryOp::UnsignedRightShift => "unsigned right shift",
      BinaryOp::SignedLeftShift => "signed left shift",
      BinaryOp::SignedRightShift => "signed right shift",
      BinaryOp::Append => "append",
      BinaryOp::Dot => "dot product",
      BinaryOp::Cross => "cross product",
    }
  }
}
