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

// ==================== Inline array views (LDP-0003 §3.2.2) ====================

/// Reading an `inline` field yields a reference over its own bytes, so `write`
/// renders the elements exactly as an owning array does (§3.4).
#[test]
fn inline_field_view_renders_with_write() {
  let code = r#"
type Sample
    t as f64
    values as inline array of i32 of 3 elements
end type

fn probe() returns nothing
    var s as Sample = Sample(1.0, [1, 2, 3])
    write s.values
end fn

probe()
"#;
  let (stdout, stderr) = run_interpreter_with_stderr(code);
  assert_eq!(stdout.trim(), "[1, 2, 3]", "stderr: {stderr}");
}

/// A rectangular inline field renders nested rows, matching the literal that
/// constructed it.
#[test]
fn inline_rectangular_view_renders_with_write() {
  let code = r#"
type Grid
    tag as i32
    cells as inline 2D array of i32 of 2 by 2 elements
end type

fn probe() returns nothing
    var g as Grid = Grid(4, [[1, 2], [3, 4]])
    write g.cells
end fn

probe()
"#;
  let (stdout, stderr) = run_interpreter_with_stderr(code);
  assert_eq!(stdout.trim(), "[[1, 2], [3, 4]]", "stderr: {stderr}");
}

/// `.elements` and `.dimensions` read the declared extents through the
/// synthesised descriptor (§4.2.14).
#[test]
fn inline_field_view_reports_elements_and_dimensions() {
  let code = r#"
type Grid
    tag as i32
    cells as inline 2D array of i32 of 2 by 3 elements
    tags as inline array of i32 of 3 elements
end type

fn probe() returns nothing
    var g as Grid = Grid(4, [[1, 2, 3], [4, 5, 6]], [7, 8, 9])
    write g.cells.elements
    write g.cells.dimensions[1]
    write g.cells.dimensions[2]
    write g.tags.elements
    write g.tags.dimensions[1]
end fn

probe()
"#;
  let (stdout, stderr) = run_interpreter_with_stderr(code);
  assert_eq!(stdout.trim(), "6\n2\n3\n3\n3", "stderr: {stderr}");
}

/// `size of` reports the content size of the inline bytes, not a descriptor
/// (§4.2.14): 3 × 4 bytes and 2 × 3 × 4 bytes.
#[test]
fn inline_field_view_size_of_is_the_content_size() {
  let code = r#"
type Grid
    tag as i32
    cells as inline 2D array of i32 of 2 by 3 elements
    tags as inline array of i32 of 3 elements
end type

fn probe() returns nothing
    var g as Grid = Grid(4, [[1, 2, 3], [4, 5, 6]], [7, 8, 9])
    write size of g.cells
    write size of g.tags
end fn

probe()
"#;
  let (stdout, stderr) = run_interpreter_with_stderr(code);
  assert_eq!(stdout.trim(), "24\n12", "stderr: {stderr}");
}

/// `copy of` an inline field is an independent owning array: mutating the copy
/// leaves the inline bytes unchanged, and the copy is released at scope exit.
#[test]
fn copy_of_an_inline_field_view_is_independent() {
  let code = r#"
type Sample
    values as inline array of i32 of 3 elements
end type

fn probe() returns nothing
    var s as Sample = Sample([1, 2, 3])
    var owned as array of i32 = copy of s.values
    owned[2] = 99 as i32
    write owned
    write s.values
end fn

probe()
"#;
  let (stdout, stderr) = run_interpreter_with_stderr(code);
  assert_eq!(stdout.trim(), "[1, 99, 3]\n[1, 2, 3]", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "`copy of` must release its payload, got: {stderr}"
  );
}

/// `ref to s.values` addresses the inline bytes: writes through the reference
/// reach the struct, and reads see later element writes.
#[test]
fn ref_to_an_inline_field_view_reads_and_writes_the_bytes() {
  let code = r#"
type Sample
    values as inline array of i32 of 3 elements
end type

fn probe() returns nothing
    var s as Sample = Sample([1, 2, 3])
    var r as ref of array of i32 = ref to s.values
    write r[2]
    r[2] = 42 as i32
    write s.values[2]
    s.values[3] = 7 as i32
    write r[3]
    write r.elements
    write size of r
end fn

probe()
"#;
  let (stdout, stderr) = run_interpreter_with_stderr(code);
  assert_eq!(stdout.trim(), "2\n42\n7\n3\n12", "stderr: {stderr}");
}

/// A reference-typed parameter over an inline field aliases the bytes with no
/// copy: the callee's element writes are visible in the struct (§3.2.3).
#[test]
fn a_ref_parameter_aliases_the_inline_bytes() {
  let code = r#"
type Sample
    values as inline array of i32 of 3 elements
end type

fn bump(xs as ref of array of i32) returns nothing
    xs[1] = xs[1] + 10 as i32
end fn

fn probe() returns nothing
    var s as Sample = Sample([1, 2, 3])
    bump(ref to s.values)
    write s.values
end fn

probe()
"#;
  let (stdout, stderr) = run_interpreter_with_stderr(code);
  assert_eq!(stdout.trim(), "[11, 2, 3]", "stderr: {stderr}");
}

/// `zero_first(copy of s.values)` passes an owned copy, so the callee's write
/// does not reach the struct; `zero_first_ref(ref to s.values)` mutates the
/// inline bytes through the reference.
#[test]
fn a_ref_parameter_mutates_and_a_copy_parameter_does_not() {
  let code = r#"
type Sample
    values as inline array of i32 of 3 elements
end type

fn zero_first(copy xs as array of i32) returns i32
    var first as i32 = xs[1]
    xs[1] = 0 as i32
    return first
end fn

fn zero_first_ref(xs as ref of array of i32) returns i32
    var first as i32 = xs[1]
    xs[1] = 0 as i32
    return first
end fn

fn probe() returns nothing
    var s as Sample = Sample([4, 5, 6])
    write zero_first(copy of s.values)
    write s.values[1]
    write zero_first_ref(ref to s.values)
    write s.values[1]
end fn

probe()
"#;
  let (stdout, stderr) = run_interpreter_with_stderr(code);
  assert_eq!(stdout.trim(), "4\n4\n4\n0", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the borrowed copy must be released, got: {stderr}"
  );
}

/// `#type of` reports the reference spelling the field read produces.
#[test]
fn type_of_an_inline_field_view_is_a_reference() {
  let code = r#"
type Grid
    cells as inline 2D array of i32 of 2 by 2 elements
    tags as inline array of i32 of 2 elements
end type

fn probe() returns nothing
    var g as Grid = Grid([[1, 2], [3, 4]], [5, 6])
    write #type of g.cells
    write #type of g.tags
end fn

probe()
"#;
  let (stdout, stderr) = run_interpreter_with_stderr(code);
  assert_eq!(
    stdout.trim(),
    "ref of 2D array of i32\nref of array of i32",
    "stderr: {stderr}"
  );
}

/// A whole-field assignment copies the value's elements into the field's own
/// bytes (from a literal and from `copy of`), and releases its temporary.
#[test]
fn whole_inline_field_assignment_updates_the_bytes() {
  let code = r#"
type Sample
    values as inline array of i32 of 3 elements
end type

fn probe() returns nothing
    var s as Sample = Sample([1, 2, 3])
    s.values = [7, 8, 9]
    write s.values
    var other as Sample = Sample([10, 11, 12])
    s.values = copy of other.values
    write s.values
    write other.values
end fn

probe()
"#;
  let (stdout, stderr) = run_interpreter_with_stderr(code);
  assert_eq!(
    stdout.trim(),
    "[7, 8, 9]\n[10, 11, 12]\n[10, 11, 12]",
    "stderr: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the assigned temporary must be released, got: {stderr}"
  );
}

/// A whole-field assignment from an rvalue call result moves it and releases it.
#[test]
fn whole_inline_field_assignment_from_a_call_result() {
  let code = r#"
type Sample
    values as inline array of i32 of 3 elements
end type

fn make() returns array of i32
    var xs as array of i32 = [4, 5, 6]
    return xs
end fn

fn probe() returns nothing
    var s as Sample = Sample([1, 2, 3])
    s.values = make()
    write s.values
end fn

probe()
"#;
  let (stdout, stderr) = run_interpreter_with_stderr(code);
  assert_eq!(stdout.trim(), "[4, 5, 6]", "stderr: {stderr}");
}

/// A runtime extent mismatch aborts before the field is modified.
#[test]
fn whole_inline_field_assignment_rejects_a_runtime_length_mismatch() {
  let code = r#"
type Sample
    values as inline array of i32 of 3 elements
end type

fn probe() returns nothing
    var s as Sample = Sample([1, 2, 3])
    var short as array of i32 = [7, 8]
    s.values = short
    write s.values
end fn

probe()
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
  assert!(!output.status.success(), "a length mismatch must abort");
  let stderr = String::from_utf8_lossy(&output.stderr).to_string();
  let stdout = String::from_utf8_lossy(&output.stdout).to_string();
  assert!(
    stderr.contains("inline field 'values' declares 3 element(s)"),
    "expected the shape diagnostic, got: {stderr}"
  );
  assert!(
    !stdout.contains("[7, 8]") && !stdout.contains("[1, 2, 3]"),
    "the field must not be written or read after the abort, got: {stdout}"
  );
}

/// A field name is resolved against the object's **own** type, not by scanning
/// every registered layout. `y` is field 1 of `A` and field 0 of `B`; the
/// synthetic `optional_T` structs also carry a field called `value`. A
/// name-based scan picked whichever layout came first, so one of the reads or
/// writes landed at the wrong offset — and the choice changed between runs.
#[test]
fn a_shared_field_name_resolves_against_the_object_type() {
  let code = r#"
type A
    x as i32
    y as i32
end type

type B
    y as i32
    z as i32
end type

fn check() returns nothing
    var a as A = A(1 as i32, 2 as i32)
    var b as B = B(3 as i32, 4 as i32)
    a.y = 7 as i32
    b.y = 8 as i32
    write a.x
    write a.y
    write b.y
    write b.z
end fn

check()
"#;
  let stdout = run_interpreter(code);
  assert_eq!(stdout.trim(), "1\n7\n8\n4", "got: {stdout}");
}

/// A nested field whose name also exists on a synthetic optional struct is read
/// and written through the nested struct, not through the optional's payload.
#[test]
fn a_nested_field_named_value_uses_the_containing_struct() {
  let code = r#"
type Inner
    value as i32?
end type

type Outer
    inner as Inner
end type

fn check() returns nothing
    var o as Outer = Outer(Inner(1 as i32))
    o.inner.value = 5 as i32
    write o.inner.value has value
    write value of o.inner.value
end fn

check()
"#;
  let stdout = run_interpreter(code);
  assert_eq!(stdout.trim(), "true\n5", "got: {stdout}");
}
