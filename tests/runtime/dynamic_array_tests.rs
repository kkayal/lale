//! Dynamic arrays (LDP-0003 2b-i).
//!
//! `array of T` is a descriptor `{ ptr, rank, count, capacity }` whose payload
//! lives in a separate buffer (LDP-0003 §4.2.4, ABI §3.2). A rectangular
//! `ND array of T` shares the descriptor shape but carries one `count_i` per
//! dimension and no capacity, with elements in compact row-major order. This
//! suite covers construction from a literal, `.elements` / `.dimensions`,
//! `size of`, indexing, scope-exit release, and by-value parameters/returns
//! (2b-i-3, 2b-i-4). Whole-array formatting and element destruction are later
//! increments.

use std::io::Write;
use std::process::{Command, Stdio};

/// Run Lale code through the interpreter with extra CLI arguments, capturing
/// `(stdout, stderr, success)`.
fn run_lale_with_args(args: &[&str], code: &str) -> (String, String, bool) {
  let mut child = Command::new(env!("CARGO_BIN_EXE_lale"))
    .current_dir(env!("CARGO_MANIFEST_DIR"))
    .args(args)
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

/// Run Lale code through the interpreter and capture `(stdout, stderr, success)`.
fn run_lale(code: &str) -> (String, String, bool) {
  run_lale_with_args(&["run", "--no-color", "-"], code)
}

/// `.elements` reads the live element count from the descriptor.
#[test]
fn count_of_a_literal_frame_array() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    write xs.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "3", "stderr: {stderr}");
}

/// `size of` is `elements × element size` for a dynamic array.
#[test]
fn size_of_a_literal_frame_array() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    write size of xs
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "12", "stderr: {stderr}");
}

/// Construction and scope-exit destruction must leave the heap clean: the
/// descriptor's payload is released by the auto-free pass, and the descriptor
/// slot itself is part of the frame.
#[test]
fn construction_and_destruction_are_leak_free() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    write xs.elements
    write size of xs
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "3\n12", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "construction and destruction must not leak, got: {stderr}"
  );
}

/// The zero-product rule: an empty literal has count 0, a null `ptr`, capacity 0,
/// and no payload allocation at all, so nothing leaks.
#[test]
fn empty_literal_has_count_zero_and_no_payload() {
  let code = r#"
fn check() returns nothing
    var empty as array of i32 = []
    write empty.elements
    write size of empty
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "0\n0", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "an empty array allocates no payload, got: {stderr}"
  );
}

/// A top-level dynamic array is a global: it is constructed in `main`, observed
/// while the program runs, and its heap payload is released by the program-exit
/// pass (the descriptor itself is static storage).
#[test]
fn top_level_dynamic_array_is_observable() {
  let code = r#"
var xs as array of i32 = [1, 2, 3]
write xs.elements
write size of xs
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "3\n12", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "a global array's payload must be released at program exit, got: {stderr}"
  );
}

/// A top-level empty array has a null `ptr` and owns no payload; the program-exit
/// destroy must treat that null word as "nothing to release".
#[test]
fn top_level_empty_dynamic_array_is_released() {
  let code = r#"
var empty as array of i32 = []
write empty.elements
write size of empty
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "0\n0", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "an empty global array owns no payload, got: {stderr}"
  );
}

/// A `var` inside a loop body reuses one slot, so each iteration must release the
/// payload the previous iteration left behind.
#[test]
fn construction_inside_a_loop_is_leak_free() {
  let code = r#"
fn check() returns nothing
    loop var i as i32 from 1 to 3
        var xs as array of i32 = [i, i]
        write xs.elements
    end loop
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "2\n2\n2", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "each loop iteration must release the previous payload, got: {stderr}"
  );
}

/// A test case has no frame of its own, so its dynamic arrays are released when
/// the case scope ends. `lale test` fails on leaks, so this must stay clean.
#[test]
fn test_case_scope_releases_dynamic_arrays() {
  let code = r#"
test suite Arrays
    test case counts
        var xs as array of i32 = [1, 2, 3]
        assert xs.elements == 3 as u64
    end test case
end test suite
"#;
  let (stdout, stderr, success) = run_lale_with_args(&["run", "--no-color", "--test", "-"], code);
  assert!(success, "test run failed: {stderr}");
  assert!(
    stderr.contains("Pass: Arrays / counts") || stdout.contains("Pass: Arrays / counts"),
    "expected the case to pass, got: {stdout} / {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "a case-scope array must be released, got: {stderr}"
  );
}

/// A rectangular literal builds the per-dimension counts and one compact
/// row-major payload (LDP-0003 2b-i-4).
#[test]
fn rectangular_array_is_constructed_from_a_nested_literal() {
  let code = r#"
fn check() returns nothing
    var grid as 2D array of i32 = [[1, 2], [3, 4]]
    write grid.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "4", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the descriptor's payload must be released at scope exit, got: {stderr}"
  );
}

// ==================== INDEXING (LDP-0003 2b-i) ====================

/// Reads the first, middle, and last element of a rank-1 dynamic array.
#[test]
fn reads_elements_by_index() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [10, 20, 30]
    write xs[1]
    write xs[3]
    write xs[2]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "10\n30\n20", "stderr: {stderr}");
}

/// An indexed write stores through the descriptor and reads back.
#[test]
fn indexed_write_reads_back() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [10, 20, 30]
    xs[2] = 99 as i32
    write xs[2]
    write xs[1]
    write xs[3]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "99\n10\n30", "stderr: {stderr}");
}

/// A global dynamic array is indexed through its descriptor in static storage.
#[test]
fn global_dynamic_array_indexing() {
  let code = r#"
var xs as array of i32 = [10, 20, 30]
xs[2] = 99 as i32
write xs[1]
write xs[2]
write xs[3]
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "10\n99\n30", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "a global array's payload must still be released, got: {stderr}"
  );
}

/// A non-literal index of 0 is a runtime trap, not an ICE. (A literal `0` is
/// rejected at compile time by the 1-based-index rule.)
#[test]
fn index_zero_traps_at_runtime() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [10, 20, 30]
    var i as u64 = 0 as u64
    write xs[i]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(!success, "index 0 must trap; stdout: {stdout}");
  assert!(
    stderr.contains("index out of bounds"),
    "expected a bounds message, got: {stderr}"
  );
  assert!(
    !stderr.contains("internal compiler error"),
    "the trap must not be an ICE, got: {stderr}"
  );
}

/// An index of `count + 1` is a runtime trap, for a read and for a write.
#[test]
fn index_past_count_traps_at_runtime() {
  let read_code = r#"
fn check() returns nothing
    var xs as array of i32 = [10, 20, 30]
    var n as i64 = 4 as i64
    write xs[n]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(read_code);
  assert!(!success, "index count+1 must trap; stdout: {stdout}");
  assert!(
    stderr.contains("index out of bounds") && stderr.contains("elements=3"),
    "expected a bounds message naming the live count, got: {stderr}"
  );
  assert!(
    !stderr.contains("internal compiler error"),
    "the trap must not be an ICE, got: {stderr}"
  );

  let write_code = r#"
fn check() returns nothing
    var xs as array of i32 = [10, 20, 30]
    var n as i64 = 4 as i64
    xs[n] = 1 as i32
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(write_code);
  assert!(
    !success,
    "an indexed write past the end must trap; stdout: {stdout}"
  );
  assert!(
    stderr.contains("index out of bounds"),
    "expected a bounds message, got: {stderr}"
  );
}

/// Indexing with every integer width the fixed-array path accepts works the same
/// way for a dynamic array.
#[test]
fn index_types_of_every_integer_width() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [10, 20, 30]
    var a as u32 = 2 as u32
    var b as i32 = 3 as i32
    var c as u8 = 1 as u8
    write xs[a]
    write xs[b]
    write xs[c]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "20\n30\n10", "stderr: {stderr}");
}

/// The legacy fixed-size spelling keeps its compile-time bounds behaviour and its
/// memory layout.
#[test]
fn legacy_fixed_array_indexing_is_unchanged() {
  let code = r#"
fn check() returns nothing
    var xs as i32[3] = [10, 20, 30]
    xs[2] = 99 as i32
    write xs[1]
    write xs[2]
    write xs[3]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "10\n99\n30", "stderr: {stderr}");
}

/// Compound assignment (`xs[i] += v`) reads and writes through the same address.
#[test]
fn compound_assignment_updates_an_element() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [10, 20, 30]
    xs[2] += 5 as i32
    write xs[2]
    xs[1] -= 1 as i32
    write xs[1]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "25\n9", "stderr: {stderr}");
}

/// `pointer to xs[i]` yields the live element address, not a descriptor word.
#[test]
fn pointer_to_an_element_reads_the_live_value() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [10, 20, 30]
    var p as pointer = pointer to xs[2]
    var v as i32 = unsafe value at p unsafe bitcast
    write v
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "20", "stderr: {stderr}");
}

// ==================== BY-VALUE PARAMETERS AND RETURNS (2b-i-3) ============

/// A by-value parameter is an independent deep copy: the callee may mutate its
/// own elements, and the caller's array is untouched.
#[test]
fn by_value_parameter_is_a_deep_copy() {
  let code = r#"
fn mutate(xs as array of i32) returns nothing
    xs[1] = 99 as i32
    write xs[1]
end fn

fn check() returns nothing
    var a as array of i32 = [1, 2, 3]
    mutate(a)
    write a[1]
    write a.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "99\n1\n3", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the parameter copy must be released with the callee's frame, got: {stderr}"
  );
}

/// Returning a local transfers its payload with no copy; the value outlives the
/// callee's frame and the caller owns (and releases) it.
#[test]
fn returned_local_outlives_the_callee() {
  let code = r#"
fn make() returns array of i32
    var xs as array of i32 = [10, 20, 30]
    return xs
end fn

fn check() returns nothing
    var ys as array of i32 = make()
    write ys.elements
    write size of ys
    write ys[1]
    write ys[3]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "3\n12\n10\n30", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "a transferred payload must not leak, got: {stderr}"
  );
}

/// Returning a global materialises a heap copy: the caller's copy is independent
/// and the global keeps (and later releases) its own payload.
#[test]
fn returned_global_is_copied_not_moved() {
  let code = r#"
var g as array of i32 = [7, 8, 9]

fn fetch() returns array of i32
    return g
end fn

fn check() returns nothing
    var ys as array of i32 = fetch()
    ys[1] = 100 as i32
    write ys[1]
    write g[1]
    write g[3]
    write g.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "100\n7\n9\n3", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "neither the copy nor the global may leak, got: {stderr}"
  );
}

/// A call result passed straight to a by-value parameter is copied into the
/// parameter and the temporary is released after the call.
#[test]
fn call_result_argument_is_released() {
  let code = r#"
fn make() returns array of i32
    var xs as array of i32 = [4, 5]
    return xs
end fn

fn total(xs as array of i32) returns i32
    return xs[1] + xs[2] as i32
end fn

fn check() returns nothing
    write total(make())
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "9", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the rvalue argument's payload must be released, got: {stderr}"
  );
}

/// Different returns on different paths must not suppress each other's cleanup:
/// the local that was not returned is still released at frame exit.
#[test]
fn sibling_returns_release_the_unreturned_local() {
  let code = r#"
fn pick(flag as bool) returns array of i32
    var a as array of i32 = [1, 2]
    var b as array of i32 = [3, 4]
    if flag
        return a
    else
        return b
    end if
end fn

fn check() returns nothing
    var xs as array of i32 = pick(true)
    var ys as array of i32 = pick(false)
    write xs[1]
    write ys[1]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1\n3", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the local on the untaken return path must be released, got: {stderr}"
  );
}

/// Binding an existing array variable copies it (value semantics): mutating the
/// copy leaves the original untouched.
#[test]
fn bind_from_a_variable_copies_the_elements() {
  let code = r#"
fn check() returns nothing
    var a as array of i32 = [1, 2, 3]
    var b as array of i32 = a
    b[1] = 99 as i32
    write a[1]
    write b[1]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1\n99", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the copy owns its own payload, got: {stderr}"
  );
}

/// The aggregate-parameter warning fires for an array parameter exactly as it
/// does for `text` and struct parameters.
#[test]
fn by_value_array_parameter_warns() {
  let code = r#"
fn total(xs as array of i32) returns i32
    return xs[1]
end fn

fn check() returns nothing
    var a as array of i32 = [1]
    write total(a)
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1", "stderr: {stderr}");
  assert!(
    stderr.contains("is copied by value at every call"),
    "expected the by-value copy warning, got: {stderr}"
  );
}

/// By-value parameters and returns work for rectangular arrays: the callee gets
/// an independent copy, a returned local transfers its payload, and neither
/// leaks.
#[test]
fn rectangular_by_value_parameter_and_return() {
  let code = r#"
fn mutate(g as 2D array of i32) returns nothing
    g[1][1] = 100
end fn

fn make() returns 2D array of i32
    var g as 2D array of i32 = [[1, 2], [3, 4]]
    return g
end fn

fn check() returns nothing
    var a as 2D array of i32 = [[1, 2], [3, 4]]
    mutate(a)
    write a[1][1]
    var b as 2D array of i32 = make()
    write b.elements
    write b[2][2]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1\n4\n4", "stderr: {stderr}");
  assert!(
    stderr.contains("is copied by value at every call"),
    "the by-value warning must fire for a rectangular parameter, got: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "copies and transfers must not leak, got: {stderr}"
  );
}

// ==================== RECTANGULAR RANKS (LDP-0003 2b-i-4) ====================

/// A 2x3 literal builds per-dimension counts and one compact row-major payload.
/// The count is the product of the extents and the size is that product times
/// the element size.
#[test]
fn rectangular_2x3_is_row_major() {
  let code = r#"
fn check() returns nothing
    var grid as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]
    write grid.elements
    write size of grid
    write grid[1][1]
    write grid[1][3]
    write grid[2][1]
    write grid[2][3]
    grid[1][3] = 30
    grid[2][2] = 50
    write grid[1][3]
    write grid[2][2]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "6\n24\n1\n3\n4\n6\n30\n50",
    "stderr: {stderr}"
  );
  assert!(!stderr.contains("HEAP LEAK"), "got: {stderr}");
}

/// Writes, compound assignment, and `pointer to` all use the same row-major
/// element address as a read.
#[test]
fn rectangular_write_compound_and_pointer() {
  let code = r#"
fn check() returns nothing
    var grid as 2D array of i32 = [[1, 2], [3, 4]]
    grid[2][1] = 30
    write grid[2][1]
    grid[1][2] += 10
    write grid[1][2]
    var p as pointer = pointer to grid[2][2]
    var v as i32 = unsafe value at p unsafe bitcast
    write v
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "30\n12\n4", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "got: {stderr}");
}

/// Rank 3 generalises the same stride computation: the offset of an interior
/// element is `((i1-1)*c2 + (i2-1))*c3 + (i3-1)`.
#[test]
fn rectangular_3d_interior_element() {
  let code = r#"
fn check() returns nothing
    var cube as 3D array of i32 = [[[1, 2], [3, 4]], [[5, 6], [7, 8]]]
    write cube.elements
    write size of cube
    write cube[1][1][1]
    write cube[1][2][2]
    write cube[2][1][2]
    write cube[2][2][2]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "8\n32\n1\n4\n6\n8", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "got: {stderr}");
}

/// A zero extent in any dimension makes the count (and size) zero and the
/// descriptor's `ptr` null, so nothing is allocated or released.
#[test]
fn rectangular_zero_extent_has_no_payload() {
  let code = r#"
fn check() returns nothing
    var empty_rows as 2D array of i32 = [[], []]
    write empty_rows.elements
    write size of empty_rows
    var empty as 2D array of i32 = []
    write empty.elements
    write size of empty
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "0\n0\n0\n0", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "got: {stderr}");
}

/// Each dimension is bounds-checked against its own live count.
#[test]
fn rectangular_out_of_range_first_dimension_traps() {
  let code = r#"
fn check() returns nothing
    var grid as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]
    write grid[3][1]
end fn

check()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(!success, "an out-of-range first index must trap");
  assert!(
    stderr.contains("array index out of bounds") && !stderr.contains("internal compiler error"),
    "expected a bounds diagnostic, got: {stderr}"
  );
}

#[test]
fn rectangular_out_of_range_second_dimension_traps() {
  let code = r#"
fn check() returns nothing
    var grid as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]
    write grid[1][4]
end fn

check()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(!success, "an out-of-range second index must trap");
  assert!(
    stderr.contains("array index out of bounds") && !stderr.contains("internal compiler error"),
    "expected a bounds diagnostic, got: {stderr}"
  );
}

/// A rectangular type promises equal extents, so ragged rows are a compile
/// error rather than a silent truncation.
#[test]
fn rectangular_initializer_with_unequal_rows_is_a_compile_error() {
  let code = r#"
fn check() returns nothing
    var grid as 2D array of i32 = [[1, 2], [3]]
    write grid.elements
end fn

check()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(!success, "ragged rows must be rejected");
  assert!(
    stderr.contains("differing lengths") && !stderr.contains("internal compiler error"),
    "expected the ragged-row diagnostic, got: {stderr}"
  );
}

/// The legacy bracketed two-dimensional spelling and its indexing are unchanged.
/// `.elements` is exercised on the dynamic rectangular spelling in the tests
/// above; fixed arrays are the Phase 3b regression baseline.
#[test]
fn legacy_fixed_2d_array_indexing_is_unchanged() {
  let code = r#"
fn check() returns nothing
    var grid as i32[2][3] = [[1, 2, 3], [4, 5, 6]]
    write grid[1][1]
    write grid[2][3]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1\n6", "stderr: {stderr}");
}

/// A rectangular global is constructed once and its payload is released by the
/// program-exit pass.
#[test]
fn top_level_rectangular_array_is_released() {
  let code = r#"
var grid as 2D array of i32 = [[1, 2], [3, 4]]
write grid.elements
write grid[2][2]
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "4\n4", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "a global rectangular array's payload must be released at exit, got: {stderr}"
  );
}

// ==================== FORMATTING (LDP-0003 §3.4) ====================

/// §3.4: `write` and embedded values use plain array formatting with no type
/// or unit annotations. An embedded array works alone, inside surrounding text,
/// and more than once in one string.
#[test]
fn embedded_rank_one_array_is_plain() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    write "{xs}"
    write "values: {xs}."
    write "{xs} and {xs}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[1, 2, 3]\nvalues: [1, 2, 3].\n[1, 2, 3] and [1, 2, 3]",
    "stderr: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "formatting temporaries must be released, got: {stderr}"
  );
}

/// §3.4: plain `write` of an array (no embedding braces) uses the same plain
/// format. Before this branch the descriptor's `ptr` word was treated as text
/// data, which wrote raw element bytes.
#[test]
fn write_whole_array_is_plain() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    write xs
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "[1, 2, 3]", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "formatting temporaries must be released, got: {stderr}"
  );
}

/// §3.4: `debug` uses JSON that states the element type and unit once, with a
/// `dimensions` list and the values.
#[test]
fn debug_rank_one_array_is_json() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    debug xs
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "",
    "debug writes to stderr; stdout: {stdout}"
  );
  assert!(
    stderr.contains(r#"{"type": "i32", "unit": "", "dimensions": [3], "values": [1, 2, 3]}"#),
    "expected the §3.4 JSON form, got: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "formatting temporaries must be released, got: {stderr}"
  );
}

/// §3.4: an empty rank-1 array renders as `[]`, not as a type name or a crash.
/// Its debug form reports the zero extent explicitly.
#[test]
fn empty_array_formats_as_empty_brackets() {
  let code = r#"
fn check() returns nothing
    var empty as array of i32 = []
    write "{empty}"
    debug empty
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "[]", "stderr: {stderr}");
  assert!(
    stderr.contains(r#""dimensions": [0], "values": []"#),
    "expected a zero extent and no values, got: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "an empty array owns no payload, got: {stderr}"
  );
}

/// §3.4 is explicit for rank 1 and silent on nested rows. Nested brackets are
/// the reading that matches the source literal, so a rectangular array renders
/// exactly as the literal that constructs it, including a zero extent.
#[test]
fn rectangular_array_formats_with_nested_brackets() {
  let code = r#"
fn check() returns nothing
    var grid as 2D array of i32 = [[1, 2], [3, 4]]
    write "{grid}"
    debug grid
    var cube as 3D array of i32 = [[[1, 2], [3, 4]], [[5, 6], [7, 8]]]
    write "{cube}"
    var empty_rows as 2D array of i32 = [[], []]
    write "{empty_rows}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[[1, 2], [3, 4]]\n[[[1, 2], [3, 4]], [[5, 6], [7, 8]]]\n[[], []]",
    "stderr: {stderr}"
  );
  assert!(
    stderr.contains(r#""dimensions": [2, 2], "values": [1, 2, 3, 4]"#),
    "expected flat row-major debug values with dimensions, got: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "formatting temporaries must be released, got: {stderr}"
  );
}

/// A float element formats through the same scalar conversion as `write`, so
/// the array's elements match the scalar rendering exactly.
#[test]
fn f64_array_elements_match_scalar_formatting() {
  let code = r#"
fn check() returns nothing
    var xs as array of f64 = [1.5, 2.25, 3.0]
    write "{xs}"
    write xs[1]
    write xs[2]
    write xs[3]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[1.5, 2.25, 3]\n1.5\n2.25\n3",
    "stderr: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "formatting temporaries must be released, got: {stderr}"
  );
}

/// Bool and char elements use the same conversions as their scalar writes. A
/// `char` is lowered to `u32` in IR, so it renders as its code point, exactly
/// as `write charValue` does today.
#[test]
fn bool_and_char_array_elements_match_scalar_formatting() {
  let code = r#"
fn check() returns nothing
    var flags as array of bool = [true, false]
    write "{flags}"
    write flags[1]
    write flags[2]
    var cs as array of char = ['a', 'b']
    write "{cs}"
    write cs[1]
    write cs[2]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[true, false]\ntrue\nfalse\n[97, 98]\n97\n98",
    "stderr: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "formatting temporaries must be released, got: {stderr}"
  );
}

// ==================== OPERATOR RENAME (LDP-0003 §4.2.14) ====================

/// `.elements` is the total element count: the rank-1 `count` word or the
/// product of a rectangular array's extents (zero if any extent is zero).
#[test]
fn elements_reports_rank_one_and_rectangular_counts() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [10, 20, 30]
    var grid as 2D array of i32 = [[1, 2], [3, 4]]
    var zero_rows as 2D array of i32 = [[], []]
    write xs.elements
    write grid.elements
    write zero_rows.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "3\n4\n0", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "a count query owns nothing, got: {stderr}"
  );
}

/// `.dimensions` is an owning rank-1 `array of u64` of the per-dimension
/// counts. Binding it to a variable deep-copies the temporary and releases it;
/// writing it directly releases the temporary after rendering.
#[test]
fn dimensions_reports_per_dimension_counts() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    var grid as 2D array of i32 = [[1, 2], [3, 4]]
    var zero_rows as 2D array of i32 = [[], []]
    write xs.dimensions
    write grid.dimensions
    write zero_rows.dimensions
    var copied as array of u64 = grid.dimensions
    write "{copied}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[3]\n[2, 2]\n[2, 0]\n[2, 2]",
    "stderr: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the `.dimensions` temporary must be released, got: {stderr}"
  );
}

/// A `.dimensions` array passed by value to a parameter is released after the
/// call copies it, and a returned `.dimensions` transfers its payload.
#[test]
fn dimensions_flow_through_parameters_and_returns() {
  let code = r#"
fn show(d as array of u64) returns nothing
    write "{d}"
end fn

fn dims_of(grid as 2D array of i32) returns array of u64
    return grid.dimensions
end fn

fn check() returns nothing
    var grid as 2D array of i32 = [[1, 2], [3, 4]]
    show(grid.dimensions)
    var d as array of u64 = dims_of(grid)
    write "{d}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "[2, 2]\n[2, 2]", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "dimension arrays must be released or transferred, got: {stderr}"
  );
}

/// `size of` reports shallow content size: `.elements × sizeof(T)` for arrays,
/// `.bytes` for `text` and `binary`, and a pure text literal folds.
#[test]
fn size_of_reports_content_size() {
  let code = r#"
use all from std.full

fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    var grid as 2D array of i32 = [[1, 2], [3, 4]]
    var zero_rows as 2D array of i32 = [[], []]
    var t as text = "hello"
    var b as binary = binary(__lale_malloc(3 as u64), 3 as u64)
    write size of xs
    write size of grid
    write size of zero_rows
    write size of t
    write size of "abc"
    write size of b
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "12\n16\n0\n5\n3\n3", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "a size query owns nothing, got: {stderr}"
  );
}

/// The runtime bounds diagnostic reports `elements`, not `length` (§2.1.4).
#[test]
fn bounds_diagnostic_reports_elements() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    write xs[4]
end fn

check()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(!success, "an out-of-range index must trap");
  assert!(
    stderr.contains("array index out of bounds (index=4, elements=3)"),
    "expected the elements vocabulary, got: {stderr}"
  );
}
