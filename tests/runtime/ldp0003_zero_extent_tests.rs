//! LDP-0003 §7 acceptance rows that were unexercised: zero extents, the
//! zero-before-product rule, evaluation order, the declaration/fill boundary,
//! and the jagged extent clause.
//!
//! Each test names the acceptance row it pins. The rows are Tier A (observable
//! from Lale source) unless stated otherwise. The shared fixtures of §7.2 and
//! §7.4 are declared per test, because a global array is a compile-time
//! constant and a `shrink` cannot modify one (§2.1.6).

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

/// Assert the program aborts (or is rejected) and its combined output names
/// `needle`.
fn assert_failure_mentions(code: &str, needle: &str) {
  let (stdout, stderr, success) = run_lale(code);
  assert!(!success, "the program must fail; stdout: {stdout}");
  let combined = format!("{stdout}{stderr}");
  assert!(
    combined.contains(needle),
    "expected {needle:?} in the output, got: {combined}"
  );
  assert!(
    !combined.contains("HEAP LEAK"),
    "a rejected program must not leak: {combined}"
  );
}

/// Count a side effect so "the value was not evaluated" is observable.
const COUNTED_ZERO: &str = r#"
var eval_count as u64 = 0

fn counted_zero() returns i32
    eval_count = eval_count + 1
    return 0
end fn
"#;

// ==================== GROUP Z1 — RANK-1 ZERO SEMANTICS ====================

/// Z1.01: the four properties of the shared empty array — count and capacity
/// zero, rank 1, and a one-element dimension list containing zero.
#[test]
fn z1_01_empty_array_properties() {
  let code = r#"
fn check() returns nothing
    var e as array of i32 = []
    write e.elements
    write e.capacity
    write e.rank
    write e.dimensions
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "0\n0\n1\n[0]", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "stderr: {stderr}");
}

/// Z1.02: the debug form of the shared empty and one-element arrays. A literal
/// carries no element type of its own, so the row is stated over bound
/// variables; the literal spelling is rejected with a message naming the fix.
#[test]
fn z1_02_debug_of_bound_empty_and_one_element_arrays() {
  let code = r#"
fn check() returns nothing
    var e as array of i32 = []
    debug e
    var one as array of i32 = [0]
    debug one
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert!(
    stderr.contains(r#"{"type": "i32", "unit": "", "dimensions": [0], "values": []}"#),
    "empty array debug form: {stderr}"
  );
  assert!(
    stderr.contains(r#"{"type": "i32", "unit": "", "dimensions": [1], "values": [0]}"#),
    "one-element array debug form: {stderr}"
  );
  assert!(stdout.is_empty(), "`debug` writes to stderr: {stdout}");
}

/// Z1.02 (literal spelling): an array literal has no element type, so `debug`
/// asks for a typed operand instead of printing `null as unknown`.
#[test]
fn z1_02_debug_of_an_array_literal_needs_a_type() {
  assert_failure_mentions(
    "debug []\n",
    "`debug` needs a typed array operand: an array literal has no element type",
  );
  assert_failure_mentions(
    "debug [0]\n",
    "`debug` needs a typed array operand: an array literal has no element type",
  );
}

/// Z1.03: a run-time zero count never evaluates the fill value.
#[test]
fn z1_03_runtime_zero_count_skips_the_fill_value() {
  let code = format!(
    r#"{COUNTED_ZERO}
fn check(n as u64) returns nothing
    var z as array of i32 of n elements filled with counted_zero()
    write z.elements
    write eval_count
end fn

check(0)
"#
  );
  let (stdout, stderr, success) = run_lale(&code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "0\n0", "stderr: {stderr}");
}

/// Z1.03b: a statically zero extent leaves nothing to fill, so the fill is a
/// compile error rather than a silently skipped value.
#[test]
fn z1_03b_static_zero_extent_with_a_fill_is_a_compile_error() {
  assert_failure_mentions(
    "var z as array of i32 of 0 elements filled with 0\n",
    "nothing to fill",
  );
}

/// Z1.04: `grow` by a run-time zero count evaluates neither the value nor the
/// fill.
#[test]
fn z1_04_runtime_zero_grow_skips_the_fill_value() {
  let code = format!(
    r#"{COUNTED_ZERO}
fn check(n as u64) returns nothing
    var e as array of i32 = []
    grow e by n elements filled with counted_zero()
    write e.elements
    write eval_count
end fn

check(0)
"#
  );
  let (stdout, stderr, success) = run_lale(&code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "0\n0", "stderr: {stderr}");
}

/// Z1.05: shrinking an empty array by zero is a no-op.
#[test]
fn z1_05_shrink_empty_by_zero_is_a_no_op() {
  let code = r#"
fn check() returns nothing
    var e as array of i32 = []
    shrink e by 0
    write e.elements
    write e.capacity
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "0\n0", "stderr: {stderr}");
}

/// Z1.08: a loop bounded by an empty array's `.elements` runs zero times. The
/// body adds `i` rather than a constant so the loop variable is used (no
/// unused-variable warning) while the sum still stays zero.
#[test]
fn z1_08_loop_over_an_empty_array_runs_zero_times() {
  let code = r#"
fn check() returns nothing
    var e as array of i32 = []
    var n as u64 = 0
    loop var i as u64 from 1 to e.elements
        n = n + i
    end loop
    write n
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "0", "stderr: {stderr}");
}

/// Z1.10: a literal list is already evaluated, so each listed element counts.
#[test]
fn z1_10_grow_by_a_literal_list_evaluates_each_element() {
  let code = format!(
    r#"{COUNTED_ZERO}
fn check() returns nothing
    var a as array of i32 = [7]
    grow a by [counted_zero(), counted_zero()]
    write eval_count
    write a
end fn

check()
"#
  );
  let (stdout, stderr, success) = run_lale(&code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "2\n[7, 0, 0]", "stderr: {stderr}");
}

/// Z1.02 (size query): `size of` needs a typed operand. An array literal has
/// no element type, and a bare numeric literal has no numeric type, so both are
/// rejected rather than measured with a meaningless default.
#[test]
fn z1_02_size_of_needs_a_typed_operand() {
  for literal in ["[]", "[0]", "[1, 2, 3]"] {
    let code = format!("fn f() returns nothing\n    write size of {literal}\nend fn\nf()\n");
    assert_failure_mentions(
      &code,
      "`size of` needs a typed array operand: an array literal has no element type",
    );
  }
  assert_failure_mentions(
    "fn f() returns nothing\n    write size of 1\nend fn\nf()\n",
    "`size of` needs a typed operand: this expression has no type of its own",
  );
}

/// Z1.02 (output statements): `write` / `warn` / `log` apply the same rule as
/// `debug` to an array literal. Before this guard, `write [0]` and `log [0]`
/// were internal compiler errors and `write []` printed a null descriptor
/// field.
#[test]
fn z1_02_output_statements_reject_array_literals() {
  for statement in ["write", "warn", "log"] {
    for literal in ["[]", "[0]", "[1, 2, 3]"] {
      let code = format!("{statement} {literal}\n");
      assert_failure_mentions(
        &code,
        &format!("`{statement}` needs a typed array operand: an array literal has no element type"),
      );
    }
  }
}

/// Z1.02 (output statements): the guard is literal-only — a typed array operand
/// still renders as the bracketed form of §3.4.
#[test]
fn z1_02_output_statements_still_render_typed_array_operands() {
  let code = r#"
fn make() returns array of i32
    return [4, 5]
end fn

fn check() returns nothing
    var xs as array of i32 = [1, 2]
    write xs
    write make()
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "[1, 2]\n[4, 5]", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the rendered operand must be released: {stderr}"
  );
}

// ==================== GROUP Z2 — RECTANGULAR ZERO EXTENTS ====================

/// Z2.01: the shape of a `3 by 0` matrix survives although the payload is
/// empty — count 0, dimensions `[3, 0]`, rank 2.
#[test]
fn z2_01_zero_column_shape_survives() {
  let code = r#"
fn check() returns nothing
    var no_columns as 2D array of i32 of 3 by 0 elements
    write no_columns.elements
    write no_columns.dimensions
    write no_columns.rank
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "0\n[3, 0]\n2", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "stderr: {stderr}");
}

/// Z2.02: selecting one index of a `3 by 0` matrix is valid and yields a
/// rank-1 value whose single extent is zero.
#[test]
fn z2_02_partial_index_of_a_zero_column_matrix_is_valid() {
  let code = r#"
fn check() returns nothing
    var no_columns as 2D array of i32 of 3 by 0 elements
    var row as array of i32 = no_columns[1]
    write row.elements
    write row.dimensions
    write row.rank
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "0\n[0]\n1", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "stderr: {stderr}");
}

/// A function-local declaration whose zero extent makes the product zero is
/// built at run time, so a runtime extent alongside the static zero is accepted
/// and the shape survives (§2.1.7; a module-level declaration must fold).
#[test]
fn z2_07_runtime_extent_beside_a_static_zero_is_accepted() {
  let code = r#"
fn shape(n as u64) returns nothing
    var m as 2D array of i32 of n by 0 elements
    write m.elements
    write m.dimensions
    write m.rank
end fn

shape(5 as u64)
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "0\n[5, 0]\n2", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "stderr: {stderr}");
}

/// Z2.03: a full index of a rectangular array with a zero-extent row aborts.
/// §2.1.4 lists every index against every extent for a rectangular array; the
/// matrix row's `index=1, elements=0` is the rank-1 form (the plan's annex
/// records the inconsistency).
#[test]
fn z2_03_inner_access_to_a_zero_row_reports_index_and_elements() {
  assert_failure_mentions(
    r#"
fn check() returns nothing
    var no_columns as 2D array of i32 of 3 by 0 elements
    write no_columns[1][1]
end fn

check()
"#,
    "array index out of bounds (index=[1, 1], dimensions=[3, 0])",
  );
}

/// Z2.04: a partial index of a zero-row matrix reports the index list and the
/// matrix dimensions, not the bare extent it compared against.
#[test]
fn z2_04_partial_index_reports_the_rectangular_shape() {
  assert_failure_mentions(
    r#"
fn check() returns nothing
    var no_rows as 2D array of i32 of 0 by 5 elements
    write no_rows[1]
end fn

check()
"#,
    "array index out of bounds (index=[1], dimensions=[0, 5])",
  );
}

/// Z2.05: a `0 by 0` matrix keeps both zero extents.
#[test]
fn z2_05_zero_by_zero_shape() {
  let code = r#"
fn check() returns nothing
    var no_both as 2D array of i32 of 0 by 0 elements
    write no_both.dimensions
    write no_both.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "[0, 0]\n0", "stderr: {stderr}");
}

/// Z2.06: the dimension list distinguishes `3 by 0` from `0 by 5`.
#[test]
fn z2_06_debug_preserves_zero_dimensions() {
  let code = r#"
fn check() returns nothing
    var no_columns as 2D array of i32 of 3 by 0 elements
    debug no_columns
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert!(
    stderr.contains(r#"{"type": "i32", "unit": "", "dimensions": [3, 0], "values": []}"#),
    "zero-column debug form: {stderr}"
  );
  assert!(stdout.is_empty(), "`debug` writes to stderr: {stdout}");
}

/// Z2.11: `[[], [], []]` is accepted — an empty row literal matches a zero
/// column extent, so the value is a `3 × 0` matrix.
#[test]
fn z2_11_empty_rows_are_a_zero_column_matrix() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of i32 = [[], [], []]
    write m.dimensions
    write m.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "[3, 0]\n0", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "stderr: {stderr}");
}

// ==================== GROUP Z3 — ZERO-EXTENT RESIZING ====================

/// Z3.01: growing the rows of a `3 by 0` matrix adds zero slots, so the value
/// is skipped entirely.
#[test]
fn z3_01_zero_column_grow_skips_the_value() {
  let code = format!(
    r#"{COUNTED_ZERO}
fn check() returns nothing
    var m as 2D array of i32 of 3 by 0 elements
    grow dimension 1 of m by 2 elements filled with counted_zero()
    write m.dimensions
    write m.elements
    write eval_count
end fn

check()
"#
  );
  let (stdout, stderr, success) = run_lale(&code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "[5, 0]\n0\n0", "stderr: {stderr}");
}

/// Z3.02: growing the columns of a `0 by 5` matrix adds a 0×2 block, also zero
/// slots.
#[test]
fn z3_02_zero_row_grow_skips_the_value() {
  let code = format!(
    r#"{COUNTED_ZERO}
fn check() returns nothing
    var m as 2D array of i32 of 0 by 5 elements
    grow dimension 2 of m by 2 elements filled with counted_zero()
    write m.dimensions
    write eval_count
end fn

check()
"#
  );
  let (stdout, stderr, success) = run_lale(&code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "[0, 7]\n0", "stderr: {stderr}");
}

/// Z3.03: a run-time zero amount short-circuits before the value is evaluated.
#[test]
fn z3_03_runtime_zero_grow_is_a_no_op() {
  let code = format!(
    r#"{COUNTED_ZERO}
fn check(n as u64) returns nothing
    var m as 2D array of i32 = [[1, 2], [3, 4]]
    grow dimension 1 of m by n elements filled with counted_zero()
    write m.dimensions
    write eval_count
end fn

check(0)
"#
  );
  let (stdout, stderr, success) = run_lale(&code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "[2, 2]\n0", "stderr: {stderr}");
}

/// Z3.04: growing a zero-extent dimension by a **nonzero** block moves the
/// added elements in. The origin's payload is null (zero product), so the
/// survivor copy must not address it.
#[test]
fn z3_04_growth_from_a_zero_payload_copies_the_added_block() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of i32 of 3 by 0 elements
    grow dimension 2 of m by [[1, 2], [3, 4], [5, 6]]
    write m.dimensions
    write m
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[3, 2]\n[[1, 2], [3, 4], [5, 6]]",
    "stderr: {stderr}"
  );
}

/// Z3.05: a value-form mismatch that is statically provable is a compile-time
/// error. The value supplies the grown extent, so the mismatch is in the other
/// dimension (`[[1, 2], [3, 4]]` is 2 rows for a 3-row target).
#[test]
fn z3_05_static_value_form_mismatch_is_a_compile_error() {
  assert_failure_mentions(
    r#"
fn check() returns nothing
    var m as 2D array of i32 of 3 by 0 elements
    grow dimension 2 of m by [[1, 2], [3, 4]]
    write m
end fn

check()
"#,
    "the initialiser's extent along dimension 1 is 2, but the target's extent is 3",
  );
}

/// Z3.08: a rank-2 value adds two rows.
#[test]
fn z3_08_rectangular_grow_adds_rows() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of i32 = [[1, 2], [3, 4]]
    grow dimension 1 of m by [[9, 9], [8, 8]]
    write m
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[[1, 2], [3, 4], [9, 9], [8, 8]]",
    "stderr: {stderr}"
  );
}

/// Z3.10: the shrink amount is checked against the selected dimension's extent
/// (5), not the total element count (0).
#[test]
fn z3_10_shrink_checks_the_selected_dimension_not_the_total() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of i32 of 0 by 5 elements
    shrink dimension 2 of m by 3
    write m.dimensions
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "[0, 2]", "stderr: {stderr}");
}

/// Z3.12: shrinking by zero is a no-op.
#[test]
fn z3_12_shrink_by_zero_is_a_no_op() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of i32 of 3 by 0 elements
    shrink dimension 1 of m by 0
    write m.dimensions
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "[3, 0]", "stderr: {stderr}");
}

// ==================== GROUP Z4 — ZERO-BEFORE-PRODUCT AND OVERFLOW ====================

/// Z4.01: a leading zero extent is seen before the product, so a huge second
/// extent cannot overflow. No allocation happens and `ptr` stays null.
#[test]
fn z4_01_static_zero_extent_before_a_huge_extent() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of i64 of 0 by 9223372036854775807 elements
    write m.elements
    write m.dimensions
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "0\n[0, 9223372036854775807]",
    "stderr: {stderr}"
  );
  assert!(
    !stderr.contains("integer overflow"),
    "no product may be formed: {stderr}"
  );
}

/// Z4.02: with every extent nonzero the product is formed and overflows `u64`;
/// the check fires before any allocation.
#[test]
fn z4_02_nonzero_extents_overflow_cleanly() {
  assert_failure_mentions(
    r#"
fn check(n as u64) returns nothing
    unsafe decl m as 2D array of i64 of n by n elements
    write m.elements
end fn

check(4294967296)
"#,
    "integer overflow in unsigned multiplication",
  );
}

/// Z4.03: the element product fits `u64` but the byte size does not; both the
/// uninitialised form and the fill form fail before allocating.
#[test]
fn z4_03_byte_size_overflow_fails_before_allocating() {
  assert_failure_mentions(
    r#"
fn check() returns nothing
    unsafe decl m as 2D array of i64 of 2000000000 by 2000000000 elements
    write m.elements
end fn

check()
"#,
    "integer overflow in unsigned multiplication",
  );
  assert_failure_mentions(
    r#"
fn check() returns nothing
    var m as 2D array of i64 of 2000000000 by 2000000000 elements filled with 0
    write m.elements
end fn

check()
"#,
    "integer overflow in unsigned multiplication",
  );
}

/// Z4.04: a later zero extent is seen before the earlier nonzero extents'
/// product is formed. The run-time form exercises the emitted branch; the
/// static form is covered by Z4.01's shape.
#[test]
fn z4_04_runtime_zero_after_huge_extents() {
  let code = r#"
fn check(n as u64) returns nothing
    unsafe decl m as 3D array of i64 of n by n by 0 elements
    write m.elements
    write m.dimensions
end fn

check(4294967296)
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "0\n[4294967296, 4294967296, 0]",
    "stderr: {stderr}"
  );
}

// ==================== DECLARATION AND FILL SEMANTICS ====================

/// D1.02: `unsafe decl` requires a cleanup-free element type.
#[test]
fn d1_02_unsafe_decl_rejects_an_owning_element_type() {
  assert_failure_mentions(
    r#"
fn check() returns nothing
    unsafe decl xs as array of text of 10 elements
    write xs.elements
end fn

check()
"#,
    "requires a cleanup-free element type",
  );
}

/// D1.03: the extent clause binds to the *outer* jagged array, and the fill
/// deep-copies its value per element.
#[test]
fn d1_03_jagged_fill_deep_copies_each_element() {
  let code = r#"
fn check() returns nothing
    var m as array of array of i32 of 3 elements filled with [1, 2]
    m[1][1] = 99
    write m[2][1]
    write m[3][1]
    write m.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1\n1\n3", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the per-element copies must be released: {stderr}"
  );
}

/// M1.12: a `0 by 0` matrix in `<m>` with a **static** extent clause satisfies
/// the determinant unit rule; the result is dimensionless (the empty product).
#[test]
fn m1_12_static_zero_by_zero_matrix_in_a_unit_is_accepted() {
  let code = r#"
fn check() returns nothing
    var z as 2D array of f64 of 0 by 0 elements in <m>
    var d as f64 = determinant(z)
    write d
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1", "the empty product is 1.0: {stderr}");
}
