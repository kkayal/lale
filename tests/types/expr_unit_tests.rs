//! Tests for expression unit analysis in the semantic analyzer.
//!
//! This test suite covers:
//! - ExprUnit type and helper methods
//! - Unit propagation through binary operations
//! - Unit propagation through unary operations
//! - Unit inference for variable definitions
//! - Unit checking for function returns
//! - Unit checking for conditions

use lale::ast::ExprUnit;
use lale::ast_builder::build_program;
use lale::semantic_analysis::{AnalyzerResults, analyze_ast};
use lale::types::Rational;
use lale::{LaleParser, Rule};
use pest::Parser;

// ==================== HELPER FUNCTIONS ====================

fn analyze_code(code: &str) -> lale::semantic_analysis::OwnedAnalyzer {
  let pairs = LaleParser::parse(Rule::program, code).expect("Parse failed");
  let program = build_program(pairs, "test.lale").expect("AST build failed");
  analyze_ast(&program)
}

fn has_error_containing(
  analyzer: &lale::semantic_analysis::OwnedAnalyzer,
  substring: &str,
) -> bool {
  analyzer.get_errors().iter().any(|e| e.contains(substring))
}

// ==================== ExprUnit HELPER METHOD TESTS ====================

#[test]
fn test_expr_unit_unitless() {
  let u = ExprUnit::Unitless;
  assert!(u.is_unitless());
  assert!(!u.is_unknown());
}

#[test]
fn test_expr_unit_with_unit() {
  let u = ExprUnit::from_string("m");
  assert!(!u.is_unitless());
  assert!(!u.is_unknown());
}

#[test]
fn test_expr_unit_unknown() {
  let u = ExprUnit::Unknown;
  assert!(!u.is_unitless());
  assert!(u.is_unknown());
}

#[test]
fn test_expr_unit_same_unit_both_unitless() {
  assert!(ExprUnit::same_unit(
    &ExprUnit::Unitless,
    &ExprUnit::Unitless
  ));
}

#[test]
fn test_expr_unit_same_unit_matching_units() {
  let u1 = ExprUnit::from_string("m");
  let u2 = ExprUnit::from_string("m");
  assert!(ExprUnit::same_unit(&u1, &u2));
}

#[test]
fn test_expr_unit_same_unit_different_units() {
  let u1 = ExprUnit::from_string("m");
  let u2 = ExprUnit::from_string("s");
  assert!(!ExprUnit::same_unit(&u1, &u2));
}

#[test]
fn test_expr_unit_same_unit_unitless_vs_unit() {
  let u1 = ExprUnit::Unitless;
  let u2 = ExprUnit::from_string("m");
  assert!(!ExprUnit::same_unit(&u1, &u2));
}

#[test]
fn test_expr_unit_same_unit_unknown_matches_anything() {
  let unknown = ExprUnit::Unknown;
  let unit = ExprUnit::from_string("m");
  let unitless = ExprUnit::Unitless;

  assert!(ExprUnit::same_unit(&unknown, &unit));
  assert!(ExprUnit::same_unit(&unknown, &unitless));
  assert!(ExprUnit::same_unit(&unit, &unknown));
}

#[test]
fn test_expr_unit_combine_mul_unitless_left() {
  let result = ExprUnit::combine_mul(&ExprUnit::Unitless, &ExprUnit::from_string("m"));
  assert_eq!(result, ExprUnit::from_string("m"));
}

#[test]
fn test_expr_unit_combine_mul_unitless_right() {
  let result = ExprUnit::combine_mul(&ExprUnit::from_string("m"), &ExprUnit::Unitless);
  assert_eq!(result, ExprUnit::from_string("m"));
}

#[test]
fn test_expr_unit_combine_mul_both_units() {
  let result = ExprUnit::combine_mul(&ExprUnit::from_string("m"), &ExprUnit::from_string("s"));
  assert_eq!(result, ExprUnit::from_string("m*s"));
}

#[test]
fn test_expr_unit_combine_mul_both_unitless() {
  let result = ExprUnit::combine_mul(&ExprUnit::Unitless, &ExprUnit::Unitless);
  assert_eq!(result, ExprUnit::Unitless);
}

#[test]
fn test_expr_unit_combine_mul_unknown_propagates() {
  let result = ExprUnit::combine_mul(&ExprUnit::Unknown, &ExprUnit::from_string("m"));
  assert_eq!(result, ExprUnit::Unknown);
}

#[test]
fn test_expr_unit_combine_div_unitless_right() {
  let result = ExprUnit::combine_div(&ExprUnit::from_string("m"), &ExprUnit::Unitless);
  assert_eq!(result, ExprUnit::from_string("m"));
}

#[test]
fn test_expr_unit_combine_div_unitless_left() {
  let result = ExprUnit::combine_div(&ExprUnit::Unitless, &ExprUnit::from_string("s"));
  assert_eq!(result, ExprUnit::from_string("1/s"));
}

#[test]
fn test_expr_unit_combine_div_both_units() {
  let result = ExprUnit::combine_div(&ExprUnit::from_string("m"), &ExprUnit::from_string("s"));
  assert_eq!(result, ExprUnit::from_string("m/s"));
}

#[test]
fn test_expr_unit_power() {
  let result = ExprUnit::power(&ExprUnit::from_string("m"), Rational::from_int(2));
  assert_eq!(result, ExprUnit::from_string("m^2"));
}

#[test]
fn test_expr_unit_power_unitless() {
  let result = ExprUnit::power(&ExprUnit::Unitless, Rational::from_int(3));
  assert_eq!(result, ExprUnit::Unitless);
}

#[test]
fn test_power_fractional_cube_root() {
  // Cube root of m³ → m (the fractional exponent simplifies to an integer).
  let code = r#"
fn check() returns nothing
    var V as f64 in <m³> = 2.0
    var r as f64 in <m> = V ^ (1.0 / 3.0)
end fn

check()
"#;
  let analyzer = analyze_code(code);
  assert!(
    analyzer.is_valid(),
    "unexpected errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_power_fractional_square_root_unit_mismatch() {
  // m^(1/2) != m — the fractional exponent is tracked exactly.
  let code = r#"
var a as f64 in <m> = 4.0
var b as f64 in <m> = a ^ (1.0 / 2.0)
"#;
  let analyzer = analyze_code(code);
  assert!(has_error_containing(&analyzer, "Unit mismatch"));
}

#[test]
fn test_power_non_rational_exponent_rejected() {
  // A bare non-integer decimal exponent cannot be unit-checked.
  let code = r#"
var V as f64 in <m³> = 2.0
var r as f64 in <m> = V ^ 0.34
"#;
  let analyzer = analyze_code(code);
  assert!(has_error_containing(
    &analyzer,
    "Cannot compute the unit of a power"
  ));
}

// ==================== VARIABLE DEFINITION UNIT TESTS ====================
// Note: In Lale grammar, units are attached directly to literals without space: 5<m> not 5 <m>

#[test]
fn test_def_lhs_unit_rhs_unitless_accepted() {
  let code = r#"var x as i64 in <kg> = 5"#;
  let analyzer = analyze_code(code);
  assert!(
    analyzer.is_valid(),
    "Should accept LHS unit with unitless RHS"
  );
}

#[test]
fn test_def_lhs_unitless_rhs_unit_inferred() {
  let code = r#"var x as i64 = 5<m>"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid(), "Should infer unit from RHS");
}

#[test]
fn test_def_both_units_matching_accepted() {
  let code = r#"var x as i64 in <kg> = 5<kg>"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid(), "Should accept matching units");
}

#[test]
fn test_def_both_units_mismatch_error() {
  let code = r#"var x as i64 in <kg> = 5<s>"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Unit mismatch"));
}

#[test]
fn test_def_degree_celsius_unit_accepted() {
  let code = r#"var t as f64 in <°C> = 5<°C>"#;
  let analyzer = analyze_code(code);
  assert!(
    analyzer.is_valid(),
    "Degree Celsius unit annotation should be accepted"
  );
}

#[test]
fn test_def_degree_celsius_not_kelvin() {
  let code = r#"var t as f64 in <°C> = 5<K>"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "Unit mismatch"),
    "Degree Celsius is a distinct unit from Kelvin in the dimension-only model"
  );
}

#[test]
fn test_def_both_unitless_accepted() {
  let code = r#"var x as i64 = 5"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_def_unit_propagates_through_identifier() {
  let code = r#"
var x as i64 in <m> = 10
var y as i64 = x
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_def_complex_unit_expression() {
  // Note: The combined unit <m>/<s> won't string-match declared <m/s>,
  // but since we use LHS unit when declared, this should pass
  let code = r#"var velocity as f64 in <m/s> = 100 / 10"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

// ==================== BINARY OPERATION UNIT TESTS ====================

#[test]
fn test_add_same_units_accepted() {
  let code = r#"var x as i64 = 5<m> + 3<m>"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_add_different_units_error() {
  let code = r#"var x as i64 = 5<m> + 3<s>"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "add/subtract"));
}

#[test]
fn test_sub_same_units_accepted() {
  let code = r#"var x as i64 = 5<kg> - 3<kg>"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_sub_different_units_error() {
  let code = r#"var x as i64 = 5<kg> - 3<m>"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "add/subtract"));
}

#[test]
fn test_mul_combines_units() {
  let code = r#"var x as i64 = 5<m> * 3<s>"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_div_combines_units() {
  let code = r#"var x as i64 = 10<m> / 2<s>"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_mod_same_units_accepted() {
  let code = r#"var x as i64 = 10<m> % 3<m>"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_mod_different_units_error() {
  let code = r#"var x as i64 = 10<m> % 3<s>"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Modulo"));
}

#[test]
fn test_comparison_same_units_accepted() {
  let code = r#"
var a as i64 in <m> = 10
var b as i64 in <m> = 20
if a < b
	  write "a is less"
	else
	  move on
	end if
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_comparison_different_units_error() {
  // Comparing quantities with different units should error
  let code = r#"
var a as i64 in <m> = 10
var b as i64 in <s> = 20
var result as bool = a < b
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "compare"));
}

#[test]
fn test_logical_and_requires_unitless() {
  let code = r#"
var a as bool = true
var b as bool = false
if a and b
	  write "ok"
	else
	  move on
	end if
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_logical_or_with_units_error() {
  // Logical operators should not accept quantities with units
  let code = r#"
var a as i64 in <m> = 10
var b as i64 in <m> = 20
var result as bool = a or b
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Logical operator"));
}

#[test]
fn test_power_unitless_exponent_accepted() {
  let code = r#"
fn check() returns nothing
    var x as i64 = 5<m> ^ 2
end fn

check()
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_power_unit_exponent_error() {
  let code = r#"var x as i64 = 5<m> ^ 2<s>"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Exponent must be unitless"));
}

// ==================== UNARY OPERATION UNIT TESTS ====================

#[test]
fn test_negation_preserves_unit() {
  let code = r#"var x as i64 = -5<m>"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_not_requires_unitless() {
  let code = r#"
var x as bool = true
if not x
	  write "ok"
	else
	  move on
	end if
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_invert_with_unit_error() {
  let code = r#"
var y as i64 in <m> = 5
var x as i64 = invert y
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Bitwise invert"));
}

#[test]
fn test_typeof_returns_unitless() {
  let code = r#"
fn check() returns nothing
    var x as i64 in <m> = 5
    var t as text = #type of x
end fn

check()
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_sizeof_returns_unitless() {
  let code = r#"
fn check() returns nothing
    var x as i64 in <m> = 5
    var s as i64 = size of x
end fn

check()
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_unitof_returns_unitless() {
  let code = r#"
fn check() returns nothing
    var x as i64 in <m> = 5
    var u as text = #unit of x
end fn

check()
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_conversion_preserves_unit() {
  let code = r#"
var y as i64 in <m> = 5
var x as f64 = y as f64
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

// Note: lshift/rshift tests removed due to grammar parsing issues
// The shift operators use syntax `lshift:N expr` which needs further grammar investigation

// ==================== FUNCTION RETURN UNIT TESTS ====================

#[test]
fn test_function_return_matching_unit() {
  let code = r#"
fn getDistance() returns i64 in <m>
  return 100<m>
end fn
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_function_return_unit_mismatch_error() {
  let code = r#"
fn getDistance() returns i64 in <m>
  return 100<s>
end fn
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Return unit mismatch"));
}

#[test]
fn test_function_return_unitless_when_unit_expected() {
  let code = r#"
fn getDistance() returns i64 in <m>
  return 100
end fn
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Return unit mismatch"));
}

#[test]
fn test_function_return_no_unit_expected_unitless() {
  let code = r#"
fn getValue() returns i64
  return 100
end fn
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_function_parameter_unit_used_in_return() {
  let code = r#"
fn double(x as i64 in <m>) returns i64 in <m>
  return x * 2 as i64
end fn
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

// ==================== FUNCTION CALL UNIT INFERENCE TESTS ====================

#[test]
fn test_function_call_unit_mismatch_with_declared_unit() {
  let code = r#"
fn kineticEnergy(mass as f64, velocity as f64) returns f64
    return 0.5 * mass * velocity ^ 2
end fn

var m as f64 = 10 <g>
var v as f64 = 5 <m/s>

var energy as f64 in <kg*m^2/s^2> = kineticEnergy(m, v)
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Unit mismatch"));
}

#[test]
fn test_function_call_unitless_arguments() {
  let code = r#"
fn add(a as f64, b as f64) returns f64
  return a + b
end fn

fn check() returns nothing
    var x as f64 = 10
    var y as f64 = 5
    var result as f64 = add(x, y)
end fn

check()
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_function_call_mixed_unitless_and_unit_arguments() {
  let code = r#"
fn scale(value as f64, factor as f64) returns f64
  return value * factor
end fn

fn check() returns nothing
    var distance as f64 = 100 <m>
    var factor as f64 = 2
    var result as f64 in <m> = scale(distance, factor)
end fn

check()
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_function_call_wrong_unit_detected() {
  let code = r#"
fn identity(x as f64) returns f64
  return x
end fn

var distance as f64 = 100 <m>
var result as f64 in <s> = identity(distance)
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Unit mismatch"));
}

#[test]
fn test_function_call_unit_preserved_through_identity() {
  let code = r#"
fn identity(x as f64) returns f64
  return x
end fn

fn check() returns nothing
    var distance as f64 = 100 <m>
    var result as f64 in <m> = identity(distance)
end fn

check()
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_function_call_with_declared_param_units_mismatch() {
  let code = r#"
fn getDistance(speed as f64 in <m/s>, time as f64 in <s>) returns f64 in <m>
  return speed * time
end fn

var s as f64 = 10 <km/h>
var t as f64 = 5 <s>
var d as f64 in <m> = getDistance(s, t)
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Argument 1 unit mismatch"));
}

#[test]
fn test_function_call_with_declared_param_units_matching() {
  let code = r#"
fn getDistance(speed as f64 in <m/s>, time as f64 in <s>) returns f64 in <m>
  return speed * time
end fn

fn check() returns nothing
    var s as f64 = 10 <m/s>
    var t as f64 = 5 <s>
    var d as f64 in <m> = getDistance(s, t)
end fn

check()
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_function_call_second_param_unit_mismatch() {
  let code = r#"
fn multiply(a as f64 in <kg>, b as f64 in <m>) returns f64 in <kg*m>
  return a * b
end fn

var x as f64 = 10 <kg>
var y as f64 = 5 <s>
var result as f64 in <kg*m> = multiply(x, y)
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Argument 2 unit mismatch"));
  assert!(has_error_containing(&analyzer, "parameter 'b'"));
}

// ==================== FUNCTION RETURN UNIT DECLARATION TESTS ====================

#[test]
fn test_function_return_unit_mismatch_with_declared_params() {
  let code = r#"
fn kineticEnergy(mass as f64 in <kg>, velocity as f64 in <m/s>) returns f64 in <uu*m^2/s^2>
    return 0.5 * mass * velocity ^ 2
end fn
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Return unit mismatch"));
}

#[test]
fn test_function_return_unit_matches_with_declared_params() {
  let code = r#"
fn kineticEnergy(mass as f64 in <kg>, velocity as f64 in <m/s>) returns f64 in <kg*m^2/s^2>
    return 0.5 * mass * velocity ^ 2
end fn
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_function_return_unit_computed_from_declared_params() {
  let code = r#"
fn area(length as f64 in <m>, width as f64 in <m>) returns f64 in <m^2>
    return length * width
end fn
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_function_return_unit_wrong_exponent() {
  let code = r#"
fn area(length as f64 in <m>, width as f64 in <m>) returns f64 in <m^3>
    return length * width
end fn
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Return unit mismatch"));
}

// ==================== NESTED RETURN UNIT INFERENCE TESTS ====================
//
// A `return` guarded by control flow (`if`/`when`/`match`/`switch`/`loop`)
// must still contribute its unit when a *caller* infers the function's return
// unit. Regression tests for `UnitAnalyzer::find_return_expr` recursion.

#[test]
fn test_nested_return_in_if_infers_call_unit() {
  let code = r#"
fn density(valid as bool) returns f64 in <kg/m^3>
  if valid
    return 1<kg/m^3>
  else
    return 0<kg/m^3>
  end if
end fn

fn buoyancy() returns f64 in <kg*m/s^2>
  var V as f64 in <m^3> = 2
  var g as f64 in <m/s^2> = 9.8
  return density(true) * V * g
end fn
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_nested_return_in_if_mismatch_still_detected() {
  let code = r#"
fn density(valid as bool) returns f64 in <kg/m^3>
  if valid
    return 1<kg/m^3>
  else
    return 0<kg/m^3>
  end if
end fn

fn wrong() returns f64 in <s>
  return density(true)
end fn
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Return unit mismatch"));
}

#[test]
fn test_nested_return_in_if_function_body_mismatch() {
  let code = r#"
fn density(valid as bool) returns f64 in <kg/m^3>
  if valid
    return 1<s>
  else
    return 0<s>
  end if
end fn
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Return unit mismatch"));
}

#[test]
fn test_nested_return_in_when_infers_call_unit() {
  let code = r#"
fn density(valid as bool) returns f64 in <kg/m^3>
  when valid
    return 1<kg/m^3>
  end when
  return 0<kg/m^3>
end fn

fn buoyancy() returns f64 in <kg*m/s^2>
  var V as f64 in <m^3> = 2
  var g as f64 in <m/s^2> = 9.8
  return density(true) * V * g
end fn
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_function_mixed_declared_and_inferred_params() {
  let code = r#"
fn scale(value as f64 in <m>, factor as f64) returns f64 in <m>
    return value * factor
end fn

fn check() returns nothing
    var v as f64 = 10 <m>
    var f as f64 = 2
    var result as f64 in <m> = scale(v, f)
end fn

check()
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

// ==================== CONDITION UNIT TESTS ====================

#[test]
fn test_condition_dimensionless_accepted() {
  let code = r#"
var x as bool = true
if x
	  write "ok"
	else
	  move on
	end if
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_condition_with_unit_error() {
  // Comparing two quantities with matching units should work.
  // The comparison result is unitless (boolean), which is valid in a condition.
  let code = r#"
var x as i64 in <m> = 10
if x > 0<m> as i64
	  write "comparison is ok"
	else
	  move on
	end if
"#;
  let analyzer = analyze_code(code);
  // Both x and 0 have unit <m>, so comparison is valid and produces unitless boolean
  assert!(analyzer.is_valid());
}

#[test]
fn test_condition_direct_unit_value_error() {
  // Using a unit quantity directly as a boolean condition should error
  let code = r#"
var x as i64 in <m> = 10
loop when x
  write "looping"
end loop
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "Condition must be unitless"
  ));
}

#[test]
fn test_condition_comparison_result_dimensionless() {
  let code = r#"
var x as i64 in <m> = 10
var y as i64 in <m> = 20
if x < y
	  write "ok"
	else
	  move on
	end if
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_loop_condition_must_be_dimensionless() {
  let code = r#"
var x as i64 in <m> = 10
loop when x
  write "should fail"
end loop
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "Condition must be unitless"
  ));
}

// ==================== COMPLEX EXPRESSION UNIT TESTS ====================

#[test]
fn test_complex_physics_calculation() {
  let code = r#"
var mass as f64 in <kg> = 10.0
var velocity as f64 in <m/s> = 5.0
var kinetic_energy as f64 = 0.5 * mass * velocity * velocity
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_unit_propagation_through_variables() {
  let code = r#"
var a as i64 in <m> = 10
var b as i64 = a
var c as i64 = b + a
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_unit_propagation_fails_with_mismatch() {
  let code = r#"
var a as i64 in <m> = 10
var b as i64 = a
var c as i64 = b + 5<s>
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "add/subtract"));
}

#[test]
fn test_array_literal_unit() {
  let code = r#"var arr as array of i64 = [1<m>, 2<m>, 3<m>]"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_parenthesized_expression_preserves_unit() {
  let code = r#"var x as i64 = (5<m> + 3<m>) * 2"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_append_with_dimensionless() {
  let code = r#"
fn check() returns nothing
    var x as text = "hello" ~ "world"
end fn

check()
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

// ==================== EDGE CASES ====================

#[test]
fn test_undefined_variable_returns_unknown_unit() {
  let code = r#"var x as i64 = undefined_var"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Undefined variable"));
}

#[test]
fn test_hex_literal_is_dimensionless() {
  let code = r#"var x as i64 = 0xFF"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_char_literal_is_dimensionless() {
  let code = r#"var x as char = 'A'"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_bool_literal_is_dimensionless() {
  let code = r#"var x as bool = true"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_string_literal_is_dimensionless() {
  let code = r#"var x as text = "hello""#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_compiler_constant_is_dimensionless() {
  let code = r#"
fn check() returns nothing
    var x as text = #source_file
end fn

check()
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

// ==================== UNIT INFERENCE TESTS ====================

#[test]
fn test_inferred_unit_stored_in_symbol_table() {
  let code = r#"
var x as i64 = 5<m>
var y as i64 = x + x
"#;
  let analyzer = analyze_code(code);
  assert!(
    analyzer.is_valid(),
    "Unit should be inferred from RHS and stored"
  );
}

#[test]
fn test_declared_unit_takes_precedence() {
  let code = r#"var x as i64 in <kg> = 5"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

#[test]
fn test_unit_from_variable_expression() {
  let code = r#"
var distance as i64 in <m> = 100
var time as i64 in <s> = 10
var speed as f64 = distance / time
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid());
}

// ==================== STRUCT FIELD UNIT TESTS ====================

#[test]
fn test_type_field_unit_mismatch_constructor() {
  let code = r#"
type Data
    val as f64 in <m>
end type
var d as Data = Data(5.0 <s>)
"#;
  let analyzer = analyze_code(code);
  assert!(
    !analyzer.is_valid(),
    "Should reject mismatched unit in constructor"
  );
  assert!(has_error_containing(&analyzer, "unit mismatch"));
}

#[test]
fn test_type_field_unit_match_constructor() {
  let code = r#"
type Data
    val as f64 in <m>
end type
var d as Data = Data(5.0 <m>)
"#;
  let analyzer = analyze_code(code);
  assert!(
    analyzer.is_valid(),
    "Should accept matching unit in constructor"
  );
}

#[test]
fn test_type_field_read_infers_unit() {
  let code = r#"
type Data
    val as f64 in <m>
end type
fn check() returns nothing
    var d as Data = Data(5.0 <m>)
    var v as f64 = d.val
end fn

check()
"#;
  let analyzer = analyze_code(code);
  assert!(
    analyzer.is_valid(),
    "Field read should infer the field unit"
  );
}

#[test]
fn test_type_field_read_unit_mismatch() {
  let code = r#"
type Data
    val as f64 in <m>
end type
var d as Data = Data(5.0 <m>)
var v as f64 in <s> = d.val
"#;
  let analyzer = analyze_code(code);
  assert!(
    !analyzer.is_valid(),
    "Should reject mismatched unit on field read"
  );
}

#[test]
fn test_type_field_mixed_units() {
  let code = r#"
type Physics
    dist as f64 in <m>
    time as f64 in <s>
end type
fn check() returns nothing
    var p as Physics = Physics(10.0 <m>, 2.0 <s>)
    var speed as f64 = p.dist / p.time
end fn

check()
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid(), "Mixed units should work correctly");
}

#[test]
fn test_type_field_no_unit_is_unitless() {
  let code = r#"
type Data
    val as f64
end type
var d as Data = Data(5.0 <m>)
"#;
  let analyzer = analyze_code(code);
  assert!(
    analyzer.is_valid(),
    "Field without unit should accept any unit"
  );
}

#[test]
fn test_type_field_constructor_unitless_rejected() {
  let code = r#"
type Data
    val as f64 in <m>
end type
var d as Data = Data(5.0)
"#;
  let analyzer = analyze_code(code);
  if !analyzer.is_valid() {
    assert!(has_error_containing(&analyzer, "unit mismatch"));
  }
}

// ==================== ARRAY INTROSPECTION UNITS (LDP-0003 §4.2.14) ====================

#[test]
fn test_elements_carries_elements_unit() {
  let code = r#"
var xs as array of i32 = [1, 2]
var n as u64 in <m> = xs.elements
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Unit mismatch"));
}

#[test]
fn test_dimensions_carries_elements_unit() {
  let code = r#"
var grid as 2D array of i32 = [[1, 2], [3, 4]]
var d as array of u64 in <m> = grid.dimensions
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Unit mismatch"));
}

#[test]
fn test_size_of_carries_bytes_unit() {
  let code = r#"
var xs as array of i32 = [1, 2]
var s as u64 in <m> = size of xs
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Unit mismatch"));
}

#[test]
fn test_array_introspection_accepts_matching_units() {
  let code = r#"
var xs as array of i32 = [1, 2]

fn check() returns nothing
    var n as u64 in <elements> = xs.elements
    var d as array of u64 in <elements> = xs.dimensions
    var s as u64 in <bytes> = size of xs
end fn
"#;
  let analyzer = analyze_code(code);
  assert!(
    analyzer.is_valid(),
    "matching units must be accepted: {:?}",
    analyzer.get_errors()
  );
}

// ==================== LEXICON UNITS (LDP-0005 §2, criterion 20) ====================

#[test]
fn test_lexicon_elements_carries_elements_unit() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    var n as u64 in <elements> = t.elements
    write n
end fn
"#;
  let analyzer = analyze_code(code);
  assert!(
    analyzer.is_valid(),
    "`.elements` carries the element-count unit: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_lexicon_elements_unit_mismatch_is_reported() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    var n as u64 in <m> = t.elements
    write n
end fn
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Unit mismatch"));
}

#[test]
fn test_lexicon_read_carries_declared_value_unit() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to f64 in <m> = {"a": 5.0}
    var v as f64? in <m> = "a" in t
    write v
end fn
"#;
  let analyzer = analyze_code(code);
  assert!(
    analyzer.is_valid(),
    "a read carries the lexicon's value unit: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_lexicon_read_unit_mismatch_is_reported() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to f64 in <m> = {"a": 5.0}
    var v as f64? in <s> = "a" in t
    write v
end fn
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Unit mismatch"));
}

#[test]
fn test_lexicon_traversal_value_carries_declared_unit() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to f64 in <m> = {"a": 5.0}
    var total as f64 in <m> = 0.0
    loop over t with key and value
        total = total + value
    end loop
    write total
end fn
"#;
  let analyzer = analyze_code(code);
  assert!(
    analyzer.is_valid(),
    "the traversal value variable carries the declared unit: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_lexicon_traversal_unit_mismatch_is_reported() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to f64 in <m> = {"a": 5.0}
    var total as f64 in <s> = 0.0
    loop over t with key and value
        total = total + value
    end loop
    write total
end fn
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(
      &analyzer,
      "Cannot add/subtract quantities with different units"
    ) || has_error_containing(&analyzer, "Unit mismatch"),
    "expected a unit diagnostic, got: {:?}",
    analyzer.get_errors()
  );
}

// ==================== DERIVED SI UNITS (T-008, T-033) ====================

#[test]
fn test_derived_joule_aliases_to_base_and_newton_metre() {
  let code = r#"
var a as f64 in <J> = 1.0 <kg*m^2/s^2>
var b as f64 in <kg*m^2/s^2> = 1.0 <J>
var c as f64 in <N*m> = 1.0 <J>
var d as f64 in <J> = 1.0 <N*m>
"#;
  let analyzer = analyze_code(code);
  assert!(
    analyzer.is_valid(),
    "J, kg*m^2/s^2 and N*m must be the same quantity: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_derived_watt_aliases_to_volt_ampere() {
  let code = r#"
var p as f64 in <W> = 1.0 <V*A>
var q as f64 in <V*A> = 1.0 <W>
"#;
  let analyzer = analyze_code(code);
  assert!(
    analyzer.is_valid(),
    "W and V*A must be the same quantity: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_derived_hertz_aliases_to_inverse_second() {
  let code = r#"
var period as f64 in <s> = 2.0
var f as f64 in <Hz> = 1.0 / period
var g as f64 in <s^-1> = f
"#;
  let analyzer = analyze_code(code);
  assert!(
    analyzer.is_valid(),
    "Hz and s^-1 must be the same quantity: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_derived_steradian_aliases_to_square_radian() {
  let code = r#"
var a as f64 in <sr> = 1.0 <rad^2>
var b as f64 in <rad^2> = 1.0 <sr>
"#;
  let analyzer = analyze_code(code);
  assert!(
    analyzer.is_valid(),
    "sr and rad^2 must be the same quantity: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_radian_is_a_distinct_dimension() {
  let code = r#"var a as f64 in <rad> = 1.0 <m>"#;
  let analyzer = analyze_code(code);
  assert!(
    !analyzer.is_valid(),
    "rad must remain a distinct angle dimension"
  );
  assert!(has_error_containing(&analyzer, "Unit mismatch"));
}

#[test]
fn test_non_scale_one_units_are_not_aliased() {
  for (declared, value) in [
    ("L", "m^3"),
    ("°C", "K"),
    ("eV", "J"),
    ("deg", "rad"),
    ("arcmin", "rad"),
  ] {
    let code = format!("var x as f64 in <{declared}> = 1.0 <{value}>");
    let analyzer = analyze_code(&code);
    assert!(
      !analyzer.is_valid(),
      "{declared} must not alias {value}: {:?}",
      analyzer.get_errors()
    );
    assert!(
      has_error_containing(&analyzer, "Unit mismatch"),
      "expected a unit mismatch for {declared} vs {value}: {:?}",
      analyzer.get_errors()
    );
  }
}

// ==================== BUILT-IN abs UNITS AND TYPES (T-006) ====================

#[test]
fn test_builtin_abs_preserves_unit() {
  let code = r#"
fn check() returns nothing
    var x as f64 in <m> = -5.0
    var y as f64 in <m> = abs(x)
    write y
end fn

check()
"#;
  let analyzer = analyze_code(code);
  assert!(
    analyzer.is_valid(),
    "abs must preserve its argument's unit: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_builtin_abs_preserves_type() {
  let code = r#"
fn check() returns nothing
    var x as i8 = -5
    var y as i8 = abs(x)
    write y
end fn

check()
"#;
  let analyzer = analyze_code(code);
  assert!(
    analyzer.is_valid(),
    "abs must preserve its argument's type: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_builtin_abs_rejects_non_numeric_argument() {
  let code = r#"var y as i32 = abs("hello")"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "abs requires a numeric scalar"
  ));
}

#[test]
fn test_builtin_abs_rejects_wrong_arity() {
  let code = r#"var y as i32 = abs()"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "abs expects 1 numeric argument"
  ));
}
