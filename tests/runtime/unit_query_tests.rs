//! `#unit of` over arbitrary expressions (T-046, LDP-0003 §4.2.14, P1.10).
//!
//! Semantic analysis folds the operand's unit while its array-shape table is
//! available, so a local variable, an arithmetic expression, a power, an indexed
//! element, a field, a call result, and a shape-dependent `determinant` all
//! resolve. The query is compile-time only: the operand is not evaluated.

use std::io::Write;
use std::process::{Command, Stdio};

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

/// A local variable and an indexed element resolve from their declarations.
#[test]
fn unit_query_of_a_local_and_an_indexed_element() {
  let code = r#"
fn check() returns nothing
    var d as f64 in <m> = 2.0
    write #unit of d
    var xs as array of f64 in <m> = [1.0, 2.0]
    write #unit of xs[2]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "<m>\n<m>", "stderr: {stderr}");
}

/// Arithmetic and powers fold through `UnitComputer`, not through a symbol
/// lookup of the leftmost identifier.
#[test]
fn unit_query_of_arithmetic_and_power() {
  let code = r#"
fn check() returns nothing
    var d as f64 in <m> = 2.0
    var t as f64 in <s> = 3.0
    write #unit of (d / t)
    write #unit of (d * d)
    write #unit of (d^2)
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "<m/s>\n<m²>\n<m²>", "stderr: {stderr}");
}

/// A declared field unit and a function's declared return unit resolve.
#[test]
fn unit_query_of_a_field_and_a_call_result() {
  let code = r#"
type Bag
    d as f64 in <s>
end type

fn speed(v as f64 in <m/s>) returns f64 in <m/s>
    return v
end fn

fn check() returns nothing
    var v as f64 in <s> = 1.0
    var b as Bag = Bag(v)
    write #unit of b.d
    var s as f64 in <m/s> = 2.0
    write #unit of speed(s)
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "<s>\n<m/s>", "stderr: {stderr}");
}

/// A unitless operand yields the empty text, as `#unit of` always has.
#[test]
fn unit_query_of_a_unitless_expression_is_empty() {
  let code = r#"
fn check() returns nothing
    var x as i32 = 1
    write #unit of (x + 1 as i32)
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "", "stderr: {stderr}");
}

/// P1.10: `#unit of determinant(m)` is `<K³>` for a statically sized `3 × 3`
/// matrix in `<K>`. The query is a compile-time check, so the operand is not
/// evaluated — the counter stays zero.
#[test]
fn p1_10_unit_of_determinant_is_a_compile_time_check() {
  let code = r#"
var calls as u64 = 0

fn tick(v as f64 in <K>) returns f64 in <K>
    calls = calls + 1
    return v
end fn

fn check() returns nothing
    var k3 as 2D array of f64 in <K> = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
    write #unit of determinant(k3)
    var k as f64 in <K> = 1.0
    write #unit of tick(k)
    write calls
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "<K³>\n<K>\n0",
    "the determinant and the call must not run: {stderr}"
  );
}
