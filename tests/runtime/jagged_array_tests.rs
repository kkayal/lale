//! Jagged dynamic arrays (LDP-0003 Phase 3c).
//!
//! `array of array of T` is a rank-1 array whose element type is itself a
//! dynamic array. The outer descriptor owns one buffer of inner descriptors,
//! and each inner descriptor owns its own row buffer, so rows may have
//! different lengths (LDP-0003 §2.1.7). This is deliberately distinct from the
//! rectangular `2D array of T`, which is one contiguous row-major block.
//!
//! These tests cover construction from a ragged literal, indexing through both
//! levels, element writes, deep copies, outer moves, recursive destruction
//! (no `HEAP LEAK`), and `write` / `debug` rendering.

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

/// A ragged literal is the point of the jagged form: rows may differ in length.
#[test]
fn ragged_literal_reads_back_row_by_row() {
  let code = r#"
fn check() returns nothing
    var m as array of array of i32 = [[1, 2], [3]]
    write m.elements
    write m[1].elements
    write m[2].elements
    write m[1][2]
    write m[2][1]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "2\n2\n1\n2\n3", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "recursive destruction must release every row, got: {stderr}"
  );
}

/// Writes go through the row descriptor into the row's own buffer, and a
/// compound assignment reads and writes the same address.
#[test]
fn indexed_write_updates_the_inner_row() {
  let code = r#"
fn check() returns nothing
    var m as array of array of i32 = [[1, 2], [3]]
    m[1][2] = 9
    write m[1][2]
    m[2][1] += 4
    write m[2][1]
    write m[1][1]
    write m[2].elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "9\n7\n1\n1", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "leak reported: {stderr}");
}

/// Binding an existing jagged array deep-copies the outer descriptor, every
/// row descriptor, and every row buffer: mutating the copy leaves the source
/// untouched.
#[test]
fn bind_from_a_variable_deep_copies_every_row() {
  let code = r#"
fn check() returns nothing
    var source as array of array of i32 = [[1, 2], [3]]
    var copy as array of array of i32 = source
    copy[1][1] = 100
    copy[2][1] = 200
    write source[1][1]
    write source[2][1]
    write copy[1][1]
    write copy[2][1]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1\n3\n100\n200", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "leak reported: {stderr}");
}

/// A by-value parameter receives an independent deep copy, so the callee's
/// writes never reach the caller's rows.
#[test]
fn by_value_parameter_is_an_independent_copy() {
  let code = r#"
fn mutate(rows as array of array of i32) returns nothing
    rows[1][1] = 50
end fn

fn check() returns nothing
    var source as array of array of i32 = [[1, 2], [3]]
    mutate(source)
    write source[1][1]
    write source[2][1]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1\n3", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "leak reported: {stderr}");
}

/// Returning a local jagged array moves the outer descriptor; the inner row
/// descriptors and buffers travel with it, so the rows stay readable after the
/// callee's frame is gone and nothing is freed twice.
#[test]
fn returned_local_keeps_its_inner_rows() {
  let code = r#"
fn make() returns array of array of i32
    var rows as array of array of i32 = [[10, 20], [30]]
    return rows
end fn

fn check() returns nothing
    var got as array of array of i32 = make()
    write got.elements
    write got[1][2]
    write got[2][1]
    write "{got}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "2\n20\n30\n[[10, 20], [30]]",
    "stderr: {stderr}"
  );
  assert!(!stderr.contains("HEAP LEAK"), "leak reported: {stderr}");
}

/// §3.4 is silent on jagged shapes, so the nesting mirrors the source literal
/// that constructed the value: rows render as nested brackets.
#[test]
fn write_renders_nested_brackets() {
  let code = r#"
fn check() returns nothing
    var m as array of array of i32 = [[1, 2], [3]]
    write m
    write "{m}"
    write "rows: {m}."
    write "{m} and {m}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[[1, 2], [3]]\n[[1, 2], [3]]\nrows: [[1, 2], [3]].\n[[1, 2], [3]] and [[1, 2], [3]]",
    "stderr: {stderr}"
  );
  assert!(!stderr.contains("HEAP LEAK"), "leak reported: {stderr}");
}

/// The debug form states the row element type once, reports the outer extent,
/// and nests one JSON array per row.
#[test]
fn debug_renders_nested_json_values() {
  let code = r#"
fn check() returns nothing
    var m as array of array of i32 = [[1, 2], [3]]
    debug m
end fn

check()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert!(
    stderr.contains("\"values\": [[1, 2], [3]]"),
    "expected one JSON array per row, got: {stderr}"
  );
  assert!(
    stderr.contains("\"dimensions\": [2]"),
    "the outer array's only extent is its row count, got: {stderr}"
  );
  assert!(
    stderr.contains("\"type\": \"array of i32\""),
    "the element type is the row type, got: {stderr}"
  );
  assert!(!stderr.contains("HEAP LEAK"), "leak reported: {stderr}");
}

/// Empty shapes are ordinary: no rows, or rows that are themselves empty.
#[test]
fn empty_shapes_are_leak_free() {
  let code = r#"
fn check() returns nothing
    var none as array of array of i32 = []
    write none.elements
    write "{none}"
    var mixed as array of array of i32 = [[], [7]]
    write mixed.elements
    write mixed[1].elements
    write "{mixed}"
    write mixed[2][1]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "0\n[]\n2\n0\n[[], [7]]\n7",
    "stderr: {stderr}"
  );
  assert!(!stderr.contains("HEAP LEAK"), "leak reported: {stderr}");
}

/// Nesting recurses: a jagged array of jagged arrays indexes one level at a time
/// and renders with one bracket pair per level.
#[test]
fn three_nested_levels_read_and_render() {
  let code = r#"
fn check() returns nothing
    var deep as array of array of array of i32 = [[[1], [2, 3]], [[4]]]
    write deep.elements
    write deep[1][2][1]
    write deep[1][2][2]
    write deep[2][1][1]
    write "{deep}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "2\n2\n3\n4\n[[[1], [2, 3]], [[4]]]",
    "stderr: {stderr}"
  );
  assert!(!stderr.contains("HEAP LEAK"), "leak reported: {stderr}");
}

/// A jagged outer array may hold contiguous rectangular blocks of differing
/// shapes (LDP-0003 §2.1.7). The inner block's `.dimensions` reports its own
/// extent, not a flattened list.
#[test]
fn jagged_outer_array_of_rectangular_blocks() {
  let code = r#"
fn check() returns nothing
    var blocks as array of 2D array of i32 = [[[1, 2], [3, 4]], [[5]]]
    write blocks.elements
    write blocks[1][2][2]
    write blocks[2][1][1]
    write blocks[2].dimensions
    write "{blocks}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "2\n4\n5\n[1, 1]\n[[[1, 2], [3, 4]], [[5]]]",
    "stderr: {stderr}"
  );
  assert!(!stderr.contains("HEAP LEAK"), "leak reported: {stderr}");
}

/// Each level is bounds-checked, so an index past a row's own length traps with
/// the standard bounds diagnostic instead of reading another row's memory.
#[test]
fn index_past_a_rows_length_traps() {
  let code = r#"
fn check() returns nothing
    var m as array of array of i32 = [[1, 2], [3]]
    var n as i64 = 3 as i64
    write m[1][n]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(!success, "index past a row must trap; stdout: {stdout}");
  assert!(
    stderr.contains("index out of bounds") && stderr.contains("elements=2"),
    "expected the row's live count in the message, got: {stderr}"
  );
  assert!(
    !stderr.contains("internal compiler error"),
    "the trap must not be an ICE, got: {stderr}"
  );
}

/// A jagged global's outer descriptor and every row buffer are released at
/// program exit, so module-level data is leak-free too.
#[test]
fn top_level_jagged_array_is_released() {
  let code = r#"
var rows as array of array of i32 = [[1, 2], [3]]
write rows.elements
write rows[1][2]
write "{rows}"
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "2\n2\n[[1, 2], [3]]", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "leak reported: {stderr}");
}

/// The contiguous rectangular form keeps its own layout and indexing.
#[test]
fn rectangular_arrays_stay_unchanged() {
  let code = r#"
fn check() returns nothing
    var grid as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]
    write grid.elements
    write grid[2][3]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "6\n6", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "leak reported: {stderr}");
}

/// Nested arrays of an owning element type (`text`) exercise the recursive
/// copy and destroy loops: every row buffer and every element's bytes must be
/// released exactly once.
#[test]
fn jagged_array_of_text_copies_and_destroys_recursively() {
  let code = r#"
fn check() returns nothing
    var m as array of array of text = [["a", "b"], ["c"]]
    write "{m[1][1]} {m[2][1]}"
    var copy as array of array of text = m
    copy[1][1] = "Z"
    write "{m[1][1]} {copy[1][1]}"
    write "{m}"
    debug m
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "a c\na Z\n[[a, b], [c]]", "stderr: {stderr}");
  assert!(
    stderr.contains("\"values\": [[\"a\", \"b\"], [\"c\"]]"),
    "the debug form must quote ownable element text, got: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "every nested text buffer must be released, got: {stderr}"
  );
}

/// Indexing past the outer extent still uses the outer descriptor's count.
#[test]
fn index_past_the_outer_extent_traps() {
  let code = r#"
fn check() returns nothing
    var m as array of array of i32 = [[1, 2], [3]]
    var r as i64 = 3 as i64
    write m[r][1]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(!success, "index past the rows must trap; stdout: {stdout}");
  assert!(
    stderr.contains("index out of bounds") && stderr.contains("elements=2"),
    "expected the outer live count in the message, got: {stderr}"
  );
}
