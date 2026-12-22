//! Per-function analyzer state must not leak into module scope.
//!
//! `visit_fn_def` analyses each body with its own reference parameters, frozen
//! origins, owning locals, optional bindings, and control-flow state. Leaving
//! that state in place made later module-level statements check against the
//! last function's scope: a false "cannot resize while a reference is live",
//! a false "a `ref of` value cannot be resized", and a lost
//! unchecked-optional warning. `array_var_extents` already used the correct
//! save/restore pattern; these tests pin the same behaviour for the other
//! per-function fields.

use lale::ast_builder::build_program;
use lale::semantic_analysis::{AnalyzerResults, analyze_ast};
use lale::{LaleParser, Rule};
use pest::Parser;

fn analyze_code(code: &str) -> lale::semantic_analysis::OwnedAnalyzer {
  let pairs = LaleParser::parse(Rule::program, code).expect("Parse failed");
  let program = build_program(pairs, "test.lale").expect("AST build failed");
  analyze_ast(&program)
}

fn assert_accepted(code: &str, why: &str) {
  let analyzer = analyze_code(code);
  assert!(
    analyzer.get_errors().is_empty(),
    "{why}; errors: {:?}",
    analyzer.get_errors()
  );
}

/// A reference-typed parameter named like a module array must not freeze that
/// array after the function has been analysed (R2.1).
#[test]
fn a_ref_parameter_name_does_not_freeze_a_module_array() {
  assert_accepted(
    r#"
fn read_first(xs as readonly ref of array of i32) returns i32
    return xs[1]
end fn

var xs as array of i32 = [1, 2]
grow xs by [3]
write xs.elements
"#,
    "a reference parameter's freeze must not leak into module scope",
  );
  assert_accepted(
    r#"
fn read_first(xs as readonly ref of array of i32) returns i32
    return xs[1]
end fn

var xs as array of i32 = [1, 2]
shrink xs by 1
write xs.elements
"#,
    "a reference parameter's freeze must not block a module-level shrink",
  );
}

/// A function-local reference must not freeze a module array that happens to
/// share its name (R2.2).
#[test]
fn a_function_local_reference_does_not_freeze_a_module_array() {
  assert_accepted(
    r#"
fn first() returns i32
    var xs as array of i32 = [1, 2]
    var r as ref of array of i32 = ref to xs
    return r[1]
end fn

var xs as array of i32 = [3, 4]
grow xs by [5]
write xs.elements
"#,
    "the local reference died with the function and must not freeze the global",
  );
}

/// A stable module-private global can still be borrowed after a function that
/// borrows it; restoring the outer state must not disturb the global rule.
#[test]
fn a_stable_global_can_be_borrowed_after_a_function() {
  assert_accepted(
    r#"
var g as array of i32 = [1, 2, 3]

fn first() returns i32
    var r as ref of array of i32 = ref to g
    return r[1]
end fn

write first()
"#,
    "a module-private global with no resize may be borrowed",
  );
}

/// The unchecked-optional warning must still fire for module code after a
/// function body (R2.4).
#[test]
fn an_optional_warning_survives_a_preceding_function() {
  let analyzer = analyze_code(
    r#"
var o as i32? = 1 as i32

fn noop() returns nothing
    var x as i32 = 1
    write x
end fn

write value of o
"#,
  );
  assert!(
    analyzer.get_errors().is_empty(),
    "the program is valid; errors: {:?}",
    analyzer.get_errors()
  );
  assert!(
    analyzer
      .get_warnings()
      .iter()
      .any(|warning| warning.contains("value of o") && warning.contains("has value")),
    "the unchecked-optional warning must not be lost behind a function; warnings: {:?}",
    analyzer.get_warnings()
  );
}
