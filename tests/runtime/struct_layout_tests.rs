//! Struct layout in the interpreter's memory model.
//!
//! Struct store/load must place fields at the ABI offsets reported by
//! `Module::struct_layout`. The interpreter previously used an 8-byte slot
//! convention, which placed the second field of `{ u32, u32 }` at offset 8 —
//! outside the struct's own eight-byte region. Reading such a struct back from
//! memory then returned the first field's value or a pointer remnant.
//!
//! The `inline` array field (`inline array of T of N elements`) is the fixed
//! form: its elements are the struct's own bytes and its value form is an
//! in-register element list (LDP-0003 §3.2.1). The tests at the end cover that
//! value path: construction, indexing, writes, copies, parameters and returns.

use std::io::Write;
use std::process::{Command, Stdio};

/// Run Lale code through the interpreter and capture stdout.
fn run_interpreter(code: &str) -> String {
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
  assert!(
    output.status.success(),
    "run failed: {}",
    String::from_utf8_lossy(&output.stderr)
  );
  String::from_utf8_lossy(&output.stdout).to_string()
}

/// Both fields of a two-`u32` struct must survive a round trip through memory.
#[test]
fn narrow_fields_survive_a_memory_round_trip() {
  let code = r#"
type Pair
    a as u32
    b as u32
end type

fn check() returns nothing
    var p as Pair = Pair(1 as u32, 2 as u32)
    var ptr as pointer = pointer to p
    var q as Pair = unsafe value at ptr unsafe bitcast
    assert q.a == 1 as u32
    assert q.b == 2 as u32
end fn

check()
write "ok"
"#;
  assert_eq!(run_interpreter(code).trim(), "ok");
}

/// Mixed-width fields must land on their natural alignment boundaries.
#[test]
fn mixed_width_fields_survive_a_memory_round_trip() {
  let code = r#"
type Mixed
    small as u8
    medium as i32
    large as f64
end type

fn check() returns nothing
    var p as Mixed = Mixed(7 as u8, 300 as i32, 1.5)
    var ptr as pointer = pointer to p
    var q as Mixed = unsafe value at ptr unsafe bitcast
    assert q.small == 7 as u8
    assert q.medium == 300 as i32
    assert q.large == 1.5
end fn

check()
write "ok"
"#;
  assert_eq!(run_interpreter(code).trim(), "ok");
}

/// A global struct is initialised through `init_globals` and read back through
/// the layout; the same offsets must apply on both sides.
#[test]
fn global_narrow_fields_read_back_correctly() {
  let code = r#"
type Pair
    a as u32
    b as u32
end type

var p as Pair = Pair(11 as u32, 22 as u32)
write "{p.a} {p.b}"
"#;
  assert_eq!(run_interpreter(code).trim(), "11 22");
}

// ==================== `inline` ARRAY FIELDS (LDP-0003 §3.2.1) ====================

/// Run Lale code and capture stdout *and* stderr.
///
/// The leak checker reports on stderr, so a value-path test that only asserts
/// stdout could hide a construction or destruction mistake.
fn run_interpreter_with_stderr(code: &str) -> (String, String) {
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
  let stdout = String::from_utf8_lossy(&output.stdout).to_string();
  let stderr = String::from_utf8_lossy(&output.stderr).to_string();
  assert!(output.status.success(), "run failed: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the program must not leak, got: {stderr}"
  );
  (stdout, stderr)
}

/// A struct with an `inline` array field constructs, and its elements read back
/// by 1-based index.
#[test]
fn inline_array_field_constructs_and_indexes() {
  let code = r#"
type Sample
    t as f64
    values as inline array of i32 of 3 elements
end type

var s as Sample = Sample(1.0, [1, 2, 3])
write s.values[1]
write s.values[2]
write s.values[3]
"#;
  let (stdout, _) = run_interpreter_with_stderr(code);
  assert_eq!(stdout.trim(), "1\n2\n3");
}

/// An element write lands in the field's own bytes and a later read sees it.
#[test]
fn inline_array_field_element_write_is_visible() {
  let code = r#"
type Sample
    t as f64
    values as inline array of i32 of 3 elements
end type

var s as Sample = Sample(1.0, [1, 2, 3])
s.values[2] = 9 as i32
write s.values[2]
write s.values[1]
"#;
  let (stdout, _) = run_interpreter_with_stderr(code);
  assert_eq!(stdout.trim(), "9\n1");
}

/// A rectangular inline field is row-major: `[2][3]` addresses the third element
/// of the second row.
#[test]
fn inline_rectangular_field_indexes_row_major() {
  let code = r#"
type Grid
    tag as i32
    cells as inline 2D array of i32 of 2 by 3 elements
end type

var g as Grid = Grid(4, [[1, 2, 3], [4, 5, 6]])
write g.cells[1][1]
write g.cells[2][3]
write g.cells[2][1]
g.cells[1][3] = 30 as i32
write g.cells[1][3]
"#;
  let (stdout, _) = run_interpreter_with_stderr(code);
  assert_eq!(stdout.trim(), "1\n6\n4\n30");
}

/// Copying the struct copies the inline bytes: mutating the copy leaves the
/// source unchanged.
#[test]
fn inline_array_field_copy_is_independent() {
  let code = r#"
type Sample
    t as f64
    values as inline array of i32 of 3 elements
end type

var s as Sample = Sample(1.0, [1, 2, 3])
var t as Sample = s
t.values[1] = 77 as i32
write s.values[1]
write t.values[1]
"#;
  let (stdout, _) = run_interpreter_with_stderr(code);
  assert_eq!(stdout.trim(), "1\n77");
}

/// A by-value parameter receives the inline elements (the argument is stored
/// into the callee's parameter slot, then read back).
#[test]
fn inline_array_field_survives_a_by_value_parameter() {
  let code = r#"
type Sample
    t as f64
    values as inline array of i32 of 3 elements
end type

fn third(s as Sample) returns i32
    return s.values[3]
end fn

var s as Sample = Sample(1.0, [1, 2, 3])
write third(s)
"#;
  let (stdout, _) = run_interpreter_with_stderr(code);
  assert_eq!(stdout.trim(), "3");
}

/// Returning the struct hands the inline bytes to the caller.
#[test]
fn inline_array_field_survives_a_return() {
  let code = r#"
type Sample
    t as f64
    values as inline array of i32 of 3 elements
end type

fn make() returns Sample
    var local as Sample = Sample(2.5, [7, 8, 9])
    return local
end fn

var r as Sample = make()
write r.values[1]
write r.values[3]
"#;
  let (stdout, _) = run_interpreter_with_stderr(code);
  assert_eq!(stdout.trim(), "7\n9");
}

/// An inline field followed (or preceded) by a `text` field keeps both intact:
/// the array's bytes are written element-wise at its own ABI offset.
#[test]
fn inline_array_field_coexists_with_a_text_field() {
  let code = r#"
type Mixed
    name as text
    values as inline array of i32 of 2 elements
end type

var m as Mixed = Mixed("hello", [10, 20])
write "{m.name} {m.values[2]}"
"#;
  let (stdout, stderr) = run_interpreter_with_stderr(code);
  assert_eq!(stdout.trim(), "hello 20", "stderr: {stderr}");
}

/// Indexing past the declared extent traps with the ordinary bounds message.
#[test]
fn inline_array_field_out_of_range_traps() {
  let code = r#"
type Sample
    t as f64
    values as inline array of i32 of 3 elements
end type

var s as Sample = Sample(1.0, [1, 2, 3])
write s.values[4]
"#;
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
  assert!(!output.status.success(), "an out-of-range index must trap");
  let stderr = String::from_utf8_lossy(&output.stderr).to_string();
  assert!(
    stderr.contains("array index out of bounds") && stderr.contains("elements=3"),
    "expected a bounds trap, got: {stderr}"
  );
}

/// `debug` and string embedding render the inline field as its element list, not
/// as an opaque `?`.
#[test]
fn inline_array_field_renders_in_debug_and_embedding() {
  let code = r#"
type Grid
    tag as i32
    cells as inline 2D array of i32 of 2 by 2 elements
end type

var g as Grid = Grid(4, [[1, 2], [3, 4]])
debug g
write "{g}"
"#;
  let (stdout, stderr) = run_interpreter_with_stderr(code);
  assert!(
    stderr.contains("[[1, 2], [3, 4]]"),
    "debug must render the inline field, got: {stderr}"
  );
  assert!(
    stdout.contains("[[1, 2], [3, 4]]"),
    "embedding must render the inline field, got: {stdout}"
  );
}

/// `#unit of` resolves a struct field's declared unit (and an inline field with
/// no unit is the empty string), rather than the identifier-only ICE.
#[test]
fn unit_of_a_struct_field_resolves_the_declared_unit() {
  let code = r#"
type Particle
    mass as f64 in <kg>
    values as inline array of i32 of 2 elements
end type

var p as Particle = Particle(1.5 <kg>, [1, 2])
write "mass unit={#unit of p.mass}"
write "values unit={#unit of p.values}"
"#;
  let (stdout, stderr) = run_interpreter_with_stderr(code);
  assert_eq!(
    stdout.trim(),
    "mass unit=<kg>\nvalues unit=",
    "stderr: {stderr}"
  );
}
