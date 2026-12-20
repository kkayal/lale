//! Array indexing bounds: static 1-based violations and runtime extent checks.
//!
//! An array type carries no extent (LDP-0003 §2.1.1, §2.1.4): the live count is
//! a descriptor word, so an index past the end is checked **at run time** and
//! aborts with the standard bounds message. Only what is statically knowable is
//! rejected during semantic analysis — a literal index below 1 violates the
//! 1-based rule regardless of any extent.
//!
//! The suite therefore has two halves:
//!
//! - semantic-analysis tests (`analyze_code`) for literal 0 / negative indices
//!   and for accesses that are statically valid;
//! - interpreter tests (`run_lale`) for an index past the live count, at both
//!   the semantic and the rectangular forms.

use std::io::Write;
use std::process::{Command, Stdio};

use lale::ast_builder::build_program;
use lale::semantic_analysis::{AnalyzerResults, analyze_ast};
use lale::{LaleParser, Rule};
use pest::Parser;

// ==================== HELPERS ====================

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

fn error_count(analyzer: &lale::semantic_analysis::OwnedAnalyzer) -> usize {
  analyzer.get_errors().len()
}

fn error_string(analyzer: &lale::semantic_analysis::OwnedAnalyzer) -> String {
  analyzer
    .get_errors()
    .iter()
    .map(|e| e.to_string())
    .collect::<Vec<_>>()
    .join("; ")
}

/// Run Lale code through the interpreter and capture `(stdout, stderr, success)`.
fn run_lale(code: &str) -> (String, String, bool) {
  let mut child = Command::new(env!("CARGO_BIN_EXE_lale"))
    .current_dir(env!("CARGO_MANIFEST_DIR"))
    .args(["run", "--no-color", "-"])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .expect("failed to spawn lale");

  {
    let mut stdin = child.stdin.take().expect("failed to open stdin");
    stdin
      .write_all(code.as_bytes())
      .expect("failed to write to stdin");
  }

  let output = child.wait_with_output().expect("failed to wait for lale");
  (
    String::from_utf8_lossy(&output.stdout).to_string(),
    String::from_utf8_lossy(&output.stderr).to_string(),
    output.status.success(),
  )
}

/// Assert that a program aborts at run time with a bounds message containing
/// `needle`, and that the abort is not an internal compiler error.
fn assert_bounds_abort_mentioning(code: &str, needle: &str) {
  let (stdout, stderr, success) = run_lale(code);
  assert!(!success, "out-of-range index must abort; stdout: {stdout}");
  assert!(
    stderr.contains("index out of bounds"),
    "expected a bounds message, got: {stderr}"
  );
  assert!(
    stderr.contains(needle),
    "expected {needle:?} in the message, got: {stderr}"
  );
  assert!(
    !stderr.contains("internal compiler error"),
    "the abort must not be an ICE, got: {stderr}"
  );
}

/// Assert that a program aborts at run time with a bounds message naming the
/// live element count, and that the abort is not an internal compiler error.
fn assert_bounds_abort(code: &str, elements: u64) {
  assert_bounds_abort_mentioning(code, &format!("elements={elements}"));
}

// ==================== LOWER BOUNDS TESTS (>= 1) ====================

#[test]
fn test_array_index_zero_error() {
  let code = r#"
var arr as array of u32 = [1, 2, 3, 4, 5]
var y as u32 = 0
y = arr[0]
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Array index must be >= 1"));
}

#[test]
fn test_array_index_negative_error() {
  let code = r#"
var arr as array of i32 = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]
var y as i32 = 0
y = arr[-1]
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Array index must be >= 1"));
}

#[test]
fn test_array_index_negative_large_error() {
  let code = r#"
var arr as array of i32 = [1, 2, 3, 4, 5]
var y as i32 = 0
y = arr[-100]
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Array index must be >= 1"));
}

// ==================== UPPER BOUNDS TESTS (runtime aborts) ====================

#[test]
fn test_array_index_exceeds_count_aborts_at_runtime() {
  let code = r#"
var arr as array of u32 = [1, 2, 3, 4, 5]
var y as u32 = 0
y = arr[6]
"#;
  assert_bounds_abort(code, 5);
}

#[test]
fn test_array_index_way_out_of_bounds_aborts_at_runtime() {
  let code = r#"
var arr as array of f64 = [1.0, 2.0, 3.0]
var y as f64 = 0
y = arr[100]
"#;
  assert_bounds_abort(code, 3);
}

#[test]
fn test_array_index_one_past_boundary_aborts_at_runtime() {
  let code = r#"
var arr as array of i32 = [1, 2, 3, 4, 5, 6, 7]
var y as i32 = 0
y = arr[8]
"#;
  assert_bounds_abort(code, 7);
}

// ==================== VALID ARRAY ACCESS TESTS ====================

#[test]
fn test_array_index_first_element_valid() {
  let code = r#"
var arr as array of u32 = [1, 2, 3, 4, 5]
var y as u32 = 0
y = arr[1]
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid(), "Error: {}", error_string(&analyzer));
}

#[test]
fn test_array_index_last_element_valid() {
  let code = r#"
var arr as array of i32 = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]
var y as i32 = 0
y = arr[10]
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid(), "Error: {}", error_string(&analyzer));
}

#[test]
fn test_array_index_middle_element_valid() {
  let code = r#"
var arr as array of f64 = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]
var y as f64 = 0
y = arr[4]
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid(), "Error: {}", error_string(&analyzer));
}

#[test]
fn test_array_small_size_all_valid() {
  let code = r#"
var arr as array of u8 = [10, 20, 30]
var a as u8 = 0
a = arr[1]
var b as u8 = 0
b = arr[2]
var c as u8 = 0
c = arr[3]
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid(), "Error: {}", error_string(&analyzer));
}

// ==================== MULTI-DIMENSIONAL ARRAY TESTS ====================

#[test]
fn test_matrix_first_dimension_out_of_bounds_aborts() {
  let code = r#"
var matrix as 2D array of i32 = [[1, 2, 3], [4, 5, 6], [7, 8, 9]]
var x as i32 = 0
x = matrix[4][1]
"#;
  // A rectangular array lists every index against every extent (§2.1.4).
  assert_bounds_abort_mentioning(code, "index=[4, 1], dimensions=[3, 3]");
}

#[test]
fn test_matrix_second_dimension_out_of_bounds_aborts() {
  let code = r#"
var matrix as 2D array of f64 = [[1.0, 2.0, 3.0, 4.0], [5.0, 6.0, 7.0, 8.0]]
var x as f64 = 0
x = matrix[1][5]
"#;
  assert_bounds_abort_mentioning(code, "index=[1, 5], dimensions=[2, 4]");
}

#[test]
fn test_matrix_both_dimensions_out_of_bounds_aborts() {
  let code = r#"
var matrix as 2D array of u32 = [[1, 2], [3, 4]]
var x as u32 = 0
x = matrix[3][3]
"#;
  assert_bounds_abort_mentioning(code, "index=[3, 3], dimensions=[2, 2]");
}

#[test]
fn test_matrix_first_dim_zero_error() {
  let code = r#"
var matrix as 2D array of i32 = [[1, 2, 3], [4, 5, 6], [7, 8, 9]]
var x as i32 = 0
x = matrix[0][1]
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Array index must be >= 1"));
}

#[test]
fn test_matrix_second_dim_zero_error() {
  let code = r#"
var matrix as 2D array of i32 = [[1, 2, 3], [4, 5, 6], [7, 8, 9]]
var x as i32 = 0
x = matrix[1][0]
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Array index must be >= 1"));
}

#[test]
fn test_matrix_valid_access_all_corners() {
  let code = r#"
var matrix as 2D array of f64 = [[1.0, 2.0, 3.0, 4.0], [5.0, 6.0, 7.0, 8.0], [9.0, 10.0, 11.0, 12.0]]
var a as f64 = 0
a = matrix[1][1]
var b as f64 = 0
b = matrix[1][4]
var c as f64 = 0
c = matrix[3][1]
var d as f64 = 0
d = matrix[3][4]
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid(), "Error: {}", error_string(&analyzer));
}

// ==================== VARIABLE INDEX TESTS (not checked at compile-time) ====================

#[test]
fn test_array_variable_index_no_error_at_compile_time() {
  let code = r#"
var arr as array of u32 = [1, 2, 3, 4, 5]
var idx as u32 = 3
var y as u32 = 0
y = arr[idx]
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid(), "Error: {}", error_string(&analyzer));
}

#[test]
fn test_array_expression_index_no_error_at_compile_time() {
  let code = r#"
var arr as array of i32 = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]
var i as i32 = 2
var y as i32 = 0
y = arr[i + 1]
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid(), "Error: {}", error_string(&analyzer));
}

// ==================== EDGE CASES ====================

#[test]
fn test_array_size_one_valid() {
  let code = r#"
var arr as array of u32 = [42]
var y as u32 = 0
y = arr[1]
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid(), "Error: {}", error_string(&analyzer));
}

#[test]
fn test_array_size_one_out_of_bounds_aborts() {
  let code = r#"
var arr as array of u32 = [42]
var y as u32 = 0
y = arr[2]
"#;
  assert_bounds_abort(code, 1);
}

#[test]
fn test_large_array_boundary_valid() {
  let code = r#"
var arr as array of i32 of 1000 elements filled with 0
var y as i32 = 0
y = arr[1000]
"#;
  let analyzer = analyze_code(code);
  assert!(analyzer.is_valid(), "Error: {}", error_string(&analyzer));
}

#[test]
fn test_large_array_one_past_boundary_aborts() {
  let code = r#"
var arr as array of i32 of 1000 elements filled with 0
var y as i32 = 0
y = arr[1001]
"#;
  assert_bounds_abort(code, 1000);
}

// ==================== COMBINED ERROR TESTS ====================

#[test]
fn test_multiple_array_errors_in_same_program() {
  let code = r#"
var arr1 as array of u32 = [1, 2, 3, 4, 5]
var arr2 as array of i32 = [10, 20, 30]
var x as u32 = 0
x = arr1[0]
var y as i32 = 0
y = arr2[-1]
"#;
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid());
  assert!(
    error_count(&analyzer) >= 2,
    "Expected at least 2 errors, got {}",
    error_count(&analyzer)
  );
}

#[test]
fn test_multiple_sequential_array_accesses() {
  let code = r#"
var arr as array of f64 = [1.0, 2.0, 3.0, 4.0, 5.0]
var a as f64 = 0
a = arr[1]
var b as f64 = 0
b = arr[2]
var c as f64 = 0
c = arr[6]
var d as f64 = 0
d = arr[7]
"#;
  // Valid accesses do not hide the first out-of-range one at run time.
  assert_bounds_abort(code, 5);
}
