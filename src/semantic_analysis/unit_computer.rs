//! Unit computation for expressions in semantic analysis.
//!
//! This module handles the computation of physical units for expressions during semantic analysis.
//! It extends the generic `UnitAnalyzer` utilities in `crate::unit_analysis` with context-aware
//! unit computation that integrates with symbol table lookups and error reporting.
//!
//! # Architecture
//!
//! UnitComputer integrates with symbol table lookups to determine the physical
//! unit of each expression during semantic analysis. It extends the stateless
//! utility functions in `crate::unit_analysis` with context-aware computation.
//!
//! Unit computation follows these rules:
//! - **Addition/Subtraction**: Operands must have identical units
//! - **Multiplication**: Units multiply together `<m> * <s> = <m⋅s>`
//! - **Division**: Units divide `<m> / <s> = <m/s>`
//! - **Power**: Exponent must be unitless; result unit is `unit ^ exponent`
//! - **Comparisons**: Operands must have the same unit
//!
//! # Integration
//!
//! Used by the `SemanticAnalyzer` during expression type checking to validate
//! dimensional consistency and compute result units.

use super::error_types::SemanticError;
use super::sqlite_symbol_management::SqliteSymbolManager;
use super::type_compatibility::TypeInference;
use crate::ast::*;
use crate::types::Rational;
use crate::unit_analysis::UnitAnalyzer as UtilityAnalyzer;
use std::collections::HashMap;

/// Unit computation for semantic analysis.
///
/// Provides methods for computing expression units with access to symbol tables
/// and error reporting capabilities.
pub struct UnitComputer<'a> {
  /// Reference to symbol manager for variable unit lookup
  symbols: &'a SqliteSymbolManager,
  /// Statically known array extents, keyed by variable name. `determinant`
  /// raises the element unit to the square extent (LDP-0003 §3.7), so it needs
  /// the same shape knowledge the analyzer records at each declaration.
  array_extents: &'a HashMap<String, Option<Vec<u64>>>,
  /// Error callback for unit validation failures
  errors: &'a mut Vec<SemanticError>,
}

impl<'a> UnitComputer<'a> {
  /// Create a new unit computer with symbol, shape, and error references.
  pub fn new(
    symbols: &'a SqliteSymbolManager,
    array_extents: &'a HashMap<String, Option<Vec<u64>>>,
    errors: &'a mut Vec<SemanticError>,
  ) -> Self {
    Self {
      symbols,
      array_extents,
      errors,
    }
  }

  /// Add an error for unit violations.
  fn add_error(&mut self, message: impl Into<String>, location: &SourceLocation) {
    self
      .errors
      .push(SemanticError::new(message.into(), location.clone()));
  }

  /// Compute the resulting unit of an expression.
  pub fn expr_unit(&mut self, expr: &Expr) -> ExprUnit {
    match expr {
      Expr::Binary(bin) => {
        let lu = self.expr_unit(&bin.left);
        let ru = self.expr_unit(&bin.right);
        if bin.operator == BinaryOp::Pow {
          return self.unit_for_power(&lu, &bin.right, &bin.location);
        }
        self.unit_for_binary(&bin.operator, &lu, &ru, &bin.location)
      }
      Expr::Unary(un) => {
        let ou = self.expr_unit(&un.operand);
        self.unit_for_unary(&un.operator, &ou, &un.location)
      }
      Expr::Identifier(id) if id.is_pi() => ExprUnit::Unitless,
      Expr::Identifier(id) => self.symbols.lookup_var_unit(id.name()),
      Expr::IntLiteral(lit) => ExprUnit::from_option(&lit.unit),
      Expr::UintLiteral(lit) => ExprUnit::from_option(&lit.unit),
      Expr::FloatLiteral(lit) => ExprUnit::from_option(&lit.unit),
      Expr::HexLiteral(_) => ExprUnit::Unitless,
      Expr::BinaryLiteral(_) => ExprUnit::Unitless,
      Expr::CharLiteral(_) => ExprUnit::Unitless,
      Expr::BoolLiteral(_) => ExprUnit::Unitless,
      Expr::StringLiteral(_) => ExprUnit::Unitless,
      Expr::ArrayLiteral(arr) => {
        if let Some(first) = arr.elements.first() {
          self.expr_unit(first)
        } else {
          ExprUnit::Unitless
        }
      }
      Expr::FnCallExpr(fn_call) => {
        // If the call has a direct unit annotation (e.g., `sample(1, 2)<m>`), use it
        if let Some(ref unit) = fn_call.unit {
          ExprUnit::from_string(&unit.raw)
        } else {
          self.compute_fn_call_unit(fn_call)
        }
      }
      Expr::IndirectCall(call) => self.indirect_call_unit(call),
      Expr::MemberAccess(acc) => {
        // Resolve the receiver's effective type, looking through reference
        // wrappers, projections, indices, and `value at r` (LDP-0013 §3.1.4).
        let obj_type = match self.lookup_expr_type(&acc.object) {
          Some(ty) => ty,
          None => return ExprUnit::Unknown,
        };
        // Array introspection carries the element-count unit (LDP-0003
        // §2.1.3, §4.2.14): `.elements` is the total, `.capacity` the spare
        // slots (both a count of elements), and `.dimensions` holds the
        // per-dimension extents, which are themselves counts.
        if super::type_compatibility::is_array_type_str(&obj_type) {
          return match acc.member.node.as_str() {
            "elements" | "dimensions" | "capacity" => ExprUnit::from_string("elements"),
            _ => ExprUnit::Unitless,
          };
        }
        // A lexicon exposes the same read-only count property `.elements`, with
        // the same element-count unit as an array (LDP-0005 §2.2, Count).
        if super::type_compatibility::is_lexicon_type_str(&obj_type) {
          return match acc.member.node.as_str() {
            "elements" => ExprUnit::from_string("elements"),
            _ => ExprUnit::Unitless,
          };
        }
        // Look up the field's unit from the type definition
        if let Some(type_info) = self.symbols.lookup_type(&obj_type) {
          for (field_name, _, field_unit, _, _) in &type_info.fields {
            if field_name == &acc.member.node {
              return ExprUnit::from_string(field_unit.as_deref().unwrap_or(""));
            }
          }
          ExprUnit::Unknown
        } else {
          ExprUnit::Unknown
        }
      }
      Expr::ArrayIndex(idx) => self.expr_unit(&idx.array),
      Expr::LexiconLiteral(lit) => lit
        .entries
        .first()
        .map_or(ExprUnit::Unitless, |entry| self.expr_unit(&entry.value)),
      Expr::KeyIn(key_in) => self.expr_unit(&key_in.container),
      Expr::Exists(_) => ExprUnit::Unitless,
      Expr::CompilerConst(_) => ExprUnit::Unitless,
      Expr::Grouped(inner) => self.expr_unit(inner),
      Expr::Conversion(conv) => {
        if TypeInference::type_name_to_string(&conv.target_type) == "text" {
          ExprUnit::Unitless
        } else {
          self.expr_unit(&conv.operand)
        }
      }
      Expr::HasValue(_) => ExprUnit::Unitless,
      Expr::HasNoValue(_) => ExprUnit::Unitless,
      Expr::NothingExpr => ExprUnit::Unitless,
      Expr::HasErrors => ExprUnit::Unitless,
      Expr::LastError => ExprUnit::Unitless,
      Expr::TryPropagate(_) => ExprUnit::Unitless,
      Expr::Allocate(_) => ExprUnit::Unitless,
    }
  }

  /// Resolve the effective (reference-unwrapped) declared type of an
  /// expression for member-unit lookup. Covers identifiers, `value at r`,
  /// `copy of r`, `ref to x`, field projections, and array indices so units of
  /// paths through references resolve the same way as direct bindings.
  fn lookup_expr_type(&self, expr: &Expr) -> Option<String> {
    let strip_ref = |ty: String| match super::type_compatibility::parse_reference_wrapper(&ty) {
      Some(wrapper) => wrapper.target.to_string(),
      None => ty,
    };
    match expr {
      Expr::Identifier(id) => self.symbols.lookup_var_type(id.name()).map(strip_ref),
      Expr::Grouped(inner) => self.lookup_expr_type(inner),
      Expr::Unary(un) if matches!(un.operator, UnaryOp::ValueAt | UnaryOp::CopyOf) => {
        self.lookup_expr_type(&un.operand)
      }
      Expr::Unary(un) if matches!(un.operator, UnaryOp::RefTo) => self
        .lookup_expr_type(&un.operand)
        .map(|ty| format!("ref of {ty}")),
      Expr::MemberAccess(acc) => {
        let object_type = self.lookup_expr_type(&acc.object)?;
        let simple = object_type
          .rsplit_once('.')
          .map(|(_, simple)| simple.to_string())
          .unwrap_or(object_type);
        let type_info = self.symbols.lookup_type(&simple)?;
        type_info
          .fields
          .iter()
          .find(|(name, _, _, _, _)| name == &acc.member.node)
          .map(|(_, ty, _, _, _)| strip_ref(ty.clone()))
      }
      Expr::ArrayIndex(idx) => {
        let array_type = self.lookup_expr_type(&idx.array)?;
        Some(TypeInference::index_result_type(
          &array_type,
          idx.indices.len(),
        ))
      }
      Expr::Conversion(conv) => Some(TypeInference::type_name_to_string(&conv.target_type)),
      Expr::IndirectCall(call) => {
        let target_type = self.lookup_expr_type(&call.target)?;
        let info = super::type_compatibility::parse_function_type_info(&target_type)?;
        info.return_type
      }
      _ => None,
    }
  }

  /// The unit of an indirect call `call cb(args)`: an explicit call-site unit
  /// annotation wins, otherwise the return unit carried by the function type.
  fn indirect_call_unit(&mut self, call: &IndirectCall) -> ExprUnit {
    if let Some(unit) = &call.unit {
      return ExprUnit::from_string(&unit.raw);
    }
    let Some(target_type) = self.lookup_expr_type(&call.target) else {
      return ExprUnit::Unknown;
    };
    match super::type_compatibility::parse_function_type_info(&target_type) {
      Some(info) => match &info.return_unit {
        Some(unit) => ExprUnit::from_string(unit),
        None if info.return_type.is_none() => ExprUnit::Unitless,
        None => ExprUnit::Unitless,
      },
      None => ExprUnit::Unknown,
    }
  }

  /// Compute the unit for a binary operation.
  fn unit_for_binary(
    &mut self,
    op: &BinaryOp,
    lu: &ExprUnit,
    ru: &ExprUnit,
    loc: &SourceLocation,
  ) -> ExprUnit {
    match op {
      BinaryOp::Or | BinaryOp::And | BinaryOp::Xor => {
        if !lu.is_unitless() && !lu.is_unknown() {
          self.add_error(
            "Logical operator cannot be applied to quantity with unit",
            loc,
          );
        }
        if !ru.is_unitless() && !ru.is_unknown() {
          self.add_error(
            "Logical operator cannot be applied to quantity with unit",
            loc,
          );
        }
        ExprUnit::Unitless
      }

      BinaryOp::BitAnd | BinaryOp::BitOr | BinaryOp::BitXor => {
        if !lu.is_unitless() && !lu.is_unknown() {
          self.add_error("Bitwise operation requires operand without units", loc);
        }
        if !ru.is_unitless() && !ru.is_unknown() {
          self.add_error("Bitwise operation requires operand without units", loc);
        }
        ExprUnit::Unitless
      }

      BinaryOp::Eq
      | BinaryOp::NotEq
      | BinaryOp::Lt
      | BinaryOp::Gt
      | BinaryOp::LtEq
      | BinaryOp::GtEq => {
        // For comparisons, if one operand is unitless (e.g. a bare literal like 0),
        // infer its unit from the other operand. If both have different units, error.
        if lu.is_unitless() && !ru.is_unitless() {
          // Left is unitless, infer from right — both now have same unit
        } else if !lu.is_unitless() && ru.is_unitless() {
          // Right is unitless, infer from left — both now have same unit
        } else if !ExprUnit::same_unit(lu, ru) {
          self.add_error(
            format!(
              "Cannot compare quantities with different units: {} and {}",
              lu.display(),
              ru.display()
            ),
            loc,
          );
        }
        ExprUnit::Unitless
      }

      BinaryOp::Add | BinaryOp::Sub => {
        if lu.is_unknown() || ru.is_unknown() {
          return ExprUnit::Unknown;
        }
        if !ExprUnit::same_unit(lu, ru) {
          self.add_error(
            format!(
              "Cannot add/subtract quantities with different units: {} and {}",
              lu.display(),
              ru.display()
            ),
            loc,
          );
          return ExprUnit::Unknown;
        }
        lu.clone()
      }

      BinaryOp::Mul => ExprUnit::combine_mul(lu, ru),

      BinaryOp::Div | BinaryOp::HadamardDiv => ExprUnit::combine_div(lu, ru),

      BinaryOp::Mod => {
        if lu.is_unknown() || ru.is_unknown() {
          return ExprUnit::Unknown;
        }
        if !ExprUnit::same_unit(lu, ru) {
          self.add_error(
            format!(
              "Modulo requires matching units; got {} and {}",
              lu.display(),
              ru.display()
            ),
            loc,
          );
          return ExprUnit::Unknown;
        }
        lu.clone()
      }

      BinaryOp::Pow => {
        if !ru.is_unitless() && !ru.is_unknown() {
          self.add_error("Exponent must be unitless", loc);
        }
        if lu.is_unknown() {
          return ExprUnit::Unknown;
        }
        if lu.is_unitless() {
          return ExprUnit::Unitless;
        }
        // For power with non-constant exponent and complex unit: cannot compute result unit
        // This is correct behavior - unit tracking requires constant exponent to know result unit
        self.add_error(
          "Cannot compute unit for power operation with non-constant exponent and quantity with units. \
           Unit computation requires the exponent to be a compile-time constant.",
          loc,
        );
        ExprUnit::Unknown
      }

      BinaryOp::Append => {
        if !lu.is_unitless() && !lu.is_unknown() {
          self.add_error("Cannot append value with physical units", loc);
        }
        if !ru.is_unitless() && !ru.is_unknown() {
          self.add_error("Cannot append value with physical units", loc);
        }
        ExprUnit::Unitless
      }

      BinaryOp::Dot | BinaryOp::Cross => {
        // Vector dot/cross products: units combine via multiplication.
        // dot(u, v) -> unit_u * unit_v, cross(u, v) -> unit_u * unit_v
        ExprUnit::combine_mul(lu, ru)
      }

      BinaryOp::UnsignedLeftShift
      | BinaryOp::UnsignedRightShift
      | BinaryOp::SignedLeftShift
      | BinaryOp::SignedRightShift => {
        if !lu.is_unitless() && !lu.is_unknown() {
          self.add_error("Bitwise shift requires operand without units", loc);
        }
        if !ru.is_unitless() && !ru.is_unknown() {
          self.add_error("Shift amount must not have units", loc);
        }
        lu.clone()
      }
    }
  }

  /// Compute the unit for a power operation, extracting the actual exponent value if possible.
  fn unit_for_power(
    &mut self,
    base_unit: &ExprUnit,
    exponent_expr: &Expr,
    loc: &SourceLocation,
  ) -> ExprUnit {
    let exp_unit = self.expr_unit(exponent_expr);
    if !exp_unit.is_unitless() && !exp_unit.is_unknown() {
      self.add_error("Exponent must be unitless", loc);
    }

    if base_unit.is_unknown() {
      return ExprUnit::Unknown;
    }
    if base_unit.is_unitless() {
      return ExprUnit::Unitless;
    }

    let exp_value = UtilityAnalyzer::try_extract_rational_value(exponent_expr);

    match (base_unit, exp_value) {
      (ExprUnit::Unit(nu), Some(exp)) => ExprUnit::power(&ExprUnit::Unit(nu.clone()), exp),
      (ExprUnit::Unit(_), None) => {
        self.add_error(
          "Cannot compute the unit of a power: the exponent of a quantity with units must be a \
           compile-time rational number (e.g. 2 or 1/3). Use an integer or a fraction such as \
           1/3 instead of a non-integer decimal or variable exponent.",
          loc,
        );
        ExprUnit::Unknown
      }
      _ => base_unit.clone(),
    }
  }

  /// Compute the unit for a unary operation.
  fn unit_for_unary(&mut self, op: &UnaryOp, u: &ExprUnit, loc: &SourceLocation) -> ExprUnit {
    match op {
      UnaryOp::Neg => u.clone(),

      UnaryOp::Not => {
        if !u.is_unitless() && !u.is_unknown() {
          self.add_error("Logical not cannot be applied to quantity with units", loc);
        }
        ExprUnit::Unitless
      }

      UnaryOp::Invert => {
        if !u.is_unitless() && !u.is_unknown() {
          self.add_error(
            "Bitwise invert cannot be applied to quantity with units",
            loc,
          );
        }
        ExprUnit::Unitless
      }

      UnaryOp::TypeOf | UnaryOp::UnitOf => ExprUnit::Unitless,

      // `size of` reports the shallow content size in bytes (LDP-0003
      // §4.2.14): elements × element size for an array, `.bytes` for `text`
      // and `binary`.
      UnaryOp::SizeOf => ExprUnit::from_string("bytes"),

      UnaryOp::PointerTo => ExprUnit::Unitless,

      // Safe `value at r` reads the reference's target and propagates the
      // target unit (the reference variable carries the same unit).
      UnaryOp::ValueAt => u.clone(),
      // Raw-pointer dereference has no tracked target unit.
      UnaryOp::UnsafeValueAt => ExprUnit::Unknown,

      UnaryOp::UnsafeBitcast => {
        // `unsafe bitcast` only operates on unitless values (enforced by semantic analysis)
        // Result is always unitless since bit reinterpretation is meaningless for dimensional values
        ExprUnit::Unitless
      }

      UnaryOp::ValueOf => u.clone(),

      // A reference and a copy both carry the origin array's unit
      // (LDP-0003 §3.1.4).
      UnaryOp::RefTo | UnaryOp::CopyOf => u.clone(),
    }
  }

  /// Compute the unit for a function call by substituting argument units
  /// for parameter names and evaluating the return expression's unit.
  fn compute_fn_call_unit(&mut self, fn_call: &FnCall) -> ExprUnit {
    let fn_name = fn_call.target.node.last().map(|s| s.as_str()).unwrap_or("");

    // `transpose` keeps its argument's element unit (LDP-0003 §3.7).
    if fn_name == "transpose" {
      return match fn_call.arguments.first() {
        Some(argument) => self.expr_unit(argument),
        None => ExprUnit::Unknown,
      };
    }

    // The built-in `abs` preserves its argument's unit.
    if fn_name == "abs" && !self.symbols.function_name_exists("abs") {
      return match fn_call.arguments.first() {
        Some(argument) => self.expr_unit(argument),
        None => ExprUnit::Unknown,
      };
    }

    // `determinant` raises the element unit to the square extent and `inverse`
    // takes its reciprocal (LDP-0003 §3.7). A unit-bearing determinant whose
    // extent is not a compile-time constant was already rejected by semantic
    // analysis (M2.05); an extent that cannot be resolved here therefore yields
    // `Unknown` instead of an invented unit.
    if fn_name == "determinant" || fn_name == "inverse" {
      let argument = match fn_call.arguments.first() {
        Some(argument) => argument,
        None => return ExprUnit::Unknown,
      };
      let unit = self.expr_unit(argument);
      return match unit {
        ExprUnit::Unit(_) if fn_name == "inverse" => ExprUnit::power(&unit, Rational::from_int(-1)),
        ExprUnit::Unit(_) => match self.static_square_extent(argument) {
          Some(extent) => match i64::try_from(extent) {
            Ok(exponent) => ExprUnit::power(&unit, Rational::from_int(exponent)),
            Err(_) => {
              self.add_error(
                format!(
                  "Matrix extent {extent} is too large to compute the \
                   determinant's unit exponent"
                ),
                &fn_call.location,
              );
              ExprUnit::Unknown
            }
          },
          None => ExprUnit::Unknown,
        },
        // Unitless elements give a unitless result, and an already-unknown
        // unit carries its own diagnostic elsewhere.
        other => other,
      };
    }

    // Prefer the overload chosen by semantic analysis at this call site; it is
    // keyed by full signature (T-007). Fall back to the simple name for unit
    // queries that run before call resolution.
    let fn_info = match self
      .symbols
      .call_resolution(&fn_call.location)
      .and_then(|qualified| self.symbols.lookup_function(&qualified))
      .or_else(|| self.symbols.lookup_function(fn_name))
    {
      Some(info) => info,
      None => return ExprUnit::Unknown,
    };

    if fn_call.arguments.len() != fn_info.parameters.len() {
      return ExprUnit::Unknown;
    }

    let arg_units: Vec<ExprUnit> = fn_call
      .arguments
      .iter()
      .map(|arg| self.expr_unit(arg))
      .collect();

    let mut unit_map: HashMap<String, ExprUnit> = HashMap::new();
    for (param, arg_unit) in fn_info.parameters.iter().zip(arg_units.iter()) {
      if param.unit.is_some() {
        unit_map.insert(param.name.node.clone(), ExprUnit::from_option(&param.unit));
      } else {
        unit_map.insert(param.name.node.clone(), arg_unit.clone());
      }
    }

    let local_units = UtilityAnalyzer::collect_local_var_units(&fn_info.body);
    unit_map.extend(local_units);

    let return_expr = UtilityAnalyzer::find_return_expr(&fn_info.body);
    match return_expr {
      Some(expr) => self.expr_unit_with_substitution(&expr, &unit_map),
      None => ExprUnit::Unitless,
    }
  }

  /// The statically known shape of an array value expression: a tracked
  /// variable, or a nested array literal (LDP-0003 §3.7).
  fn static_shape(&self, expr: &Expr) -> Option<Vec<u64>> {
    let mut expr = expr;
    while let Expr::Grouped(grouped) = expr {
      expr = grouped;
    }
    match expr {
      Expr::Identifier(id) => self.array_extents.get(id.name()).cloned().flatten(),
      Expr::ArrayLiteral(literal) => Self::literal_shape(literal),
      _ => None,
    }
  }

  /// The compile-time square extent of a matrix value expression, when one is
  /// known. `determinant`'s unit rule needs it (LDP-0003 §3.7).
  fn static_square_extent(&self, expr: &Expr) -> Option<u64> {
    let shape = self.static_shape(expr)?;
    if shape.len() == 2 && shape[0] == shape[1] {
      Some(shape[0])
    } else {
      None
    }
  }

  /// The shape of a nested array literal. The `[fill N elements with v]` form
  /// is rank 1 by construction, so it can never describe a matrix operand and
  /// yields `None`.
  fn literal_shape(literal: &ArrayLiteral) -> Option<Vec<u64>> {
    if literal.fill.is_some() {
      return None;
    }
    let extent = literal.elements.len() as u64;
    let mut first = true;
    let mut inner: Option<Vec<u64>> = None;
    for element in &literal.elements {
      let mut element = element;
      while let Expr::Grouped(grouped) = element {
        element = grouped;
      }
      let shape = match element {
        Expr::ArrayLiteral(nested) => Some(Self::literal_shape(nested)?),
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

  /// Compute expression unit with parameter substitution.
  fn expr_unit_with_substitution(
    &mut self,
    expr: &Expr,
    param_map: &HashMap<String, ExprUnit>,
  ) -> ExprUnit {
    match expr {
      Expr::Binary(bin) => {
        let lu = self.expr_unit_with_substitution(&bin.left, param_map);
        if bin.operator == BinaryOp::Pow {
          return self.unit_for_power(&lu, &bin.right, &bin.location);
        }
        let ru = self.expr_unit_with_substitution(&bin.right, param_map);
        self.unit_for_binary(&bin.operator, &lu, &ru, &bin.location)
      }
      Expr::Unary(un) => {
        let ou = self.expr_unit_with_substitution(&un.operand, param_map);
        self.unit_for_unary(&un.operator, &ou, &un.location)
      }
      Expr::Identifier(id) => {
        let name = id.name();
        if let Some(unit) = param_map.get(name) {
          unit.clone()
        } else {
          self.symbols.lookup_var_unit(name)
        }
      }
      Expr::IntLiteral(lit) => ExprUnit::from_option(&lit.unit),
      Expr::UintLiteral(lit) => ExprUnit::from_option(&lit.unit),
      Expr::FloatLiteral(lit) => ExprUnit::from_option(&lit.unit),
      Expr::HexLiteral(_) => ExprUnit::Unitless,
      Expr::BinaryLiteral(_) => ExprUnit::Unitless,
      Expr::CharLiteral(_) => ExprUnit::Unitless,
      Expr::BoolLiteral(_) => ExprUnit::Unitless,
      Expr::StringLiteral(_) => ExprUnit::Unitless,
      Expr::ArrayLiteral(arr) => {
        if let Some(first) = arr.elements.first() {
          self.expr_unit_with_substitution(first, param_map)
        } else {
          ExprUnit::Unitless
        }
      }
      Expr::FnCallExpr(fn_call) => {
        let is_builtin_abs = fn_call.target.node.last().is_some_and(|name| name == "abs")
          && !self.symbols.function_name_exists("abs");
        if is_builtin_abs {
          match fn_call.arguments.first() {
            Some(argument) => self.expr_unit_with_substitution(argument, param_map),
            None => ExprUnit::Unknown,
          }
        } else {
          ExprUnit::Unknown
        }
      }
      Expr::IndirectCall(_) => ExprUnit::Unknown,
      Expr::MemberAccess(acc) => {
        if let Expr::Identifier(obj) = &*acc.object
          && let Ok(Some(symbol)) = self.symbols.lookup_var_symbol(obj.name())
          && let Some(type_info) = self.symbols.lookup_type(&symbol.data_type)
        {
          for (field_name, _, field_unit, _, _) in &type_info.fields {
            if field_name == &acc.member.node {
              if let Some(unit_str) = field_unit {
                return ExprUnit::from_string(unit_str);
              }
              return ExprUnit::Unitless;
            }
          }
        }
        self.expr_unit_with_substitution(&acc.object, param_map)
      }
      Expr::ArrayIndex(idx) => self.expr_unit_with_substitution(&idx.array, param_map),
      Expr::LexiconLiteral(lit) => lit.entries.first().map_or(ExprUnit::Unitless, |entry| {
        self.expr_unit_with_substitution(&entry.value, param_map)
      }),
      Expr::KeyIn(key_in) => self.expr_unit_with_substitution(&key_in.container, param_map),
      Expr::Exists(_) => ExprUnit::Unitless,
      Expr::CompilerConst(_) => ExprUnit::Unitless,
      Expr::Grouped(inner) => self.expr_unit_with_substitution(inner, param_map),
      Expr::Conversion(conv) => {
        if TypeInference::type_name_to_string(&conv.target_type) == "text" {
          ExprUnit::Unitless
        } else {
          self.expr_unit_with_substitution(&conv.operand, param_map)
        }
      }
      Expr::HasValue(_) => ExprUnit::Unitless,
      Expr::HasNoValue(_) => ExprUnit::Unitless,
      Expr::NothingExpr => ExprUnit::Unitless,
      Expr::HasErrors => ExprUnit::Unitless,
      Expr::LastError => ExprUnit::Unitless,
      Expr::TryPropagate(_) => ExprUnit::Unitless,
      Expr::Allocate(_) => ExprUnit::Unitless,
    }
  }
}
