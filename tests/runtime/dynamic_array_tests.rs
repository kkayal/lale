//! Dynamic arrays (LDP-0003).
//!
//! `array of T` is a descriptor `{ ptr, rank, count, capacity }` whose payload
//! lives in a separate buffer (LDP-0003 §4.2.4, ABI §3.2). A rectangular
//! `ND array of T` shares the descriptor shape but carries one `count_i` per
//! dimension and no capacity, with elements in compact row-major order. This
//! suite covers construction from a literal, `.elements` / `.dimensions`,
//! `size of`, indexing, scope-exit release, by-value parameters/returns,
//! whole-array formatting, and the per-element copy and
//! destruction that an owning element type (`text`, a struct with an owning
//! field) requires.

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
/// row-major payload (LDP-0003).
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

// ==================== INDEXING (LDP-0003) ====================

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

// ==================== BY-VALUE PARAMETERS AND RETURNS ============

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

/// A call result passed straight to a by-value parameter is moved into the
/// parameter: the callee's frame releases it, and the caller keeps no
/// temporary to free.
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
  assert!(
    stderr.contains("fn total(xs as readonly ref of array of i32)")
      && stderr.contains("total(ref to xs)"),
    "the array advice must offer a read-only reference and its call form, got: {stderr}"
  );
  assert!(
    stderr.contains("fn total(xs as ref of array of i32)"),
    "the array advice must also offer the writable reference, got: {stderr}"
  );
}

/// The warning's advice is directly usable: `readonly ref of array of i32`
/// accepts a `ref to` argument at the call site and copies no payload.
#[test]
fn readonly_reference_parameter_accepts_ref_to_argument() {
  let code = r#"
fn total(xs as readonly ref of array of i32) returns i32
    return xs[1] + xs[2] as i32
end fn

fn check() returns nothing
    var xs as array of i32 = [3, 4]
    write total(ref to xs)
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "the advertised call form must compile: {stderr}");
  assert_eq!(stdout.trim(), "7", "stderr: {stderr}");
  assert!(
    !stderr.contains("copied by value"),
    "a read-only reference does not copy, got: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "a reference parameter owns nothing, got: {stderr}"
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
    stderr.contains("parameter 'g' of type '2D array of i32' is copied by value at every call"),
    "the by-value warning must fire for a rectangular parameter, got: {stderr}"
  );
  assert!(
    stderr.contains("fn mutate(g as readonly ref of 2D array of i32)"),
    "the advice must keep the rank spelling, got: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "copies and transfers must not leak, got: {stderr}"
  );
}

// ==================== RECTANGULAR RANKS (LDP-0003) ====================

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
/// Z2.10: a rectangular type promises equal extents, so ragged rows are a compile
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
    stderr.contains(r#"{"type": "i32", "dimensions": [3], "values": [1, 2, 3]}"#),
    "expected the §3.4 JSON form, got: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "formatting temporaries must be released, got: {stderr}"
  );
}

/// `debug` renders every typed array operand the way `write` does: a stored
/// field and a call result are materialised for the statement, and the call
/// result's payload is released afterwards (V-12).
#[test]
fn debug_renders_field_and_rvalue_arrays() {
  let code = r#"
type Bag
    xs as array of i32
end type

fn make() returns array of i32
    return [4, 5]
end fn

fn check() returns nothing
    var b as Bag = Bag([1, 2])
    debug b.xs
    debug make()
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert!(stdout.is_empty(), "debug writes to stderr: {stdout}");
  assert!(
    stderr.contains(r#"DEBUG: b.xs = {"type": "i32", "dimensions": [2], "values": [1, 2]}"#),
    "field array debug form: {stderr}"
  );
  assert!(
    stderr.contains(r#"DEBUG: make() = {"type": "i32", "dimensions": [2], "values": [4, 5]}"#),
    "rvalue array debug form: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the rvalue payload must be released: {stderr}"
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
    "[true, false]\ntrue\nfalse\n[a, b]\na\nb",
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

/// `.rank` is the statically known rank, `.ptr` the payload address, and
/// `.capacity` the slot count (LDP-0003 §2.1.3). Reading the first element
/// through `.ptr` proves the word addresses the buffer.
#[test]
fn rank_ptr_and_capacity_report_the_descriptor() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    var grid as 2D array of i32 = [[1, 2], [3, 4]]
    var empty as array of i32 = []
    write "{xs.rank} {xs.elements} {xs.capacity}"
    write "{grid.rank} {grid.elements} {empty.rank} {empty.capacity}"
    var first as i32 = unsafe value at xs.ptr unsafe bitcast
    var grid_first as i32 = unsafe value at grid.ptr unsafe bitcast
    write "{first} {grid_first}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1 3 3\n2 4 1 0\n1 1", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the descriptor properties own nothing, got: {stderr}"
  );
}

/// The rank-1 capacity guarantees (LDP-0003 §3.6): `capacity >= elements`,
/// `grow` never decreases it, `shrink` never increases it. A reference reads
/// the same word, and a stored jagged row reports its own capacity.
#[test]
fn capacity_follows_the_rank_one_invariants() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    write "{xs.capacity} {xs.elements}"
    grow xs by [4]
    write "{xs.capacity} {xs.elements}"
    shrink xs by 1
    write "{xs.capacity} {xs.elements}"

    var r as ref of array of i32 = ref to xs
    write "{r.rank} {r.elements} {r.capacity}"

    var rows as array of array of i32 = [[1, 2, 3], [4, 5]]
    write "{rows[1].rank} {rows[1].elements} {rows[1].capacity}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "3 3\n6 4\n6 3\n1 3 6\n1 3 3",
    "stderr: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the capacity reads own nothing, got: {stderr}"
  );
}

/// A synthesised descriptor exposes the same properties: a rectangular partial
/// index reports synthetic `capacity == count` (LDP-0003 §3.5.3), and so does an
/// `inline` array field read as a reference (§3.2.2).
#[test]
fn rank_ptr_and_capacity_on_synthesised_descriptors() {
  let code = r#"
type Grid
    values as inline array of i32 of 3 elements
end type

fn check() returns nothing
    var m as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]
    var row as ref of array of i32 = ref to m[1]
    write "{row.rank} {row.elements} {row.capacity}"
    var first as i32 = unsafe value at row.ptr unsafe bitcast
    write "{first}"

    var g as Grid = Grid([7, 8, 9])
    var view as ref of array of i32 = ref to g.values
    write "{view.rank} {view.elements} {view.capacity}"
    var inline_first as i32 = unsafe value at view.ptr unsafe bitcast
    write "{inline_first}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1 3 3\n1\n1 3 3\n7", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "a view owns nothing, got: {stderr}"
  );
}

/// `unsafe decl` of a dynamic array takes its shape from the extent clause and
/// leaves the elements uninitialised (LDP-0003 §2.1.11). Writing then reading
/// them must work, and the payload is released at scope exit.
/// D1.01: `unsafe decl` takes its shape from the extent clause and leaves the
/// elements uninitialised (LDP-0003 §2.1.11).
#[test]
fn unsafe_decl_reserves_storage_from_an_extent_clause() {
  let code = r#"
fn check() returns nothing
    unsafe decl buf as 2D array of i32 of 2 by 3 elements
    write "{buf.elements} {buf.rank} {buf.dimensions[1]} {buf.dimensions[2]}"
    buf[1][1] = 11 as i32
    buf[2][3] = 23 as i32
    write "{buf[1][1]} {buf[2][3]}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "6 2 2 3\n11 23", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "an unsafe array's payload must be released at scope exit, got: {stderr}"
  );
}

/// The extent may be a runtime expression: the shape is computed when the
/// declaration executes (LDP-0003 §2.1.11), and capacity starts equal to the
/// count because a fresh array has no spare room.
#[test]
fn unsafe_decl_accepts_a_runtime_extent() {
  let code = r#"
fn reserve(n as u64) returns nothing
    unsafe decl xs as array of i32 of n elements
    write "{xs.elements} {xs.capacity}"
    loop var i as u64 from 1 to n
        xs[i] = 7 as i32
    end loop
    write "{xs[1]} {xs[n]}"
end fn

reserve(4 as u64)
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "4 4\n7 7", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "stderr: {stderr}");
}

/// A module-level `unsafe decl` is static data, so only a zero-product shape is
/// accepted; its descriptor is a named-field constant that survives IR
/// serialisation (`Constant::Array` cannot express `0 by 5`).
#[test]
fn module_level_unsafe_decl_zero_product_is_static() {
  let code = r#"
unsafe decl m as 2D array of i32 of 0 by 5 elements

write "{m.elements} {m.rank}"
write "{m.dimensions[1]} {m.dimensions[2]}"
"#;
  for args in [
    &["run", "--no-color", "-"][..],
    &["run", "--no-color", "--roundtrip", "-"][..],
  ] {
    let (stdout, stderr, success) = run_lale_with_args(args, code);
    assert!(success, "program failed under {args:?}: {stderr}");
    assert_eq!(stdout.trim(), "0 2\n0 5", "stderr under {args:?}: {stderr}");
    assert!(
      !stderr.contains("HEAP LEAK"),
      "stderr under {args:?}: {stderr}"
    );
  }
}

/// A zero-product shape is its own complete value, so a `var` may state it
/// without an element initialiser (LDP-0003 §2.1.11). The module-level form is
/// static data with a null `ptr`; the function-local one builds the same
/// descriptor when it executes. Both must survive IR serialisation.
/// Z2.09: a module-level `0 by 5` declaration is static data with a null `ptr`
/// and no runtime allocation.
#[test]
fn zero_product_declaration_without_initialiser() {
  let code = r#"
var m as 2D array of i32 of 0 by 5 elements

write "{m.elements} {m.rank}"
write "{m.dimensions[1]} {m.dimensions[2]}"

fn local() returns nothing
    var n as 2D array of i32 of 3 by 0 elements
    write "{n.elements} {n.rank}"
    write "{n.dimensions[1]} {n.dimensions[2]}"
end fn

local()
"#;
  for args in [
    &["run", "--no-color", "-"][..],
    &["run", "--no-color", "--roundtrip", "-"][..],
  ] {
    let (stdout, stderr, success) = run_lale_with_args(args, code);
    assert!(success, "program failed under {args:?}: {stderr}");
    assert_eq!(
      stdout.trim(),
      "0 2\n0 5\n0 2\n3 0",
      "stderr under {args:?}: {stderr}"
    );
    assert!(
      !stderr.contains("HEAP LEAK"),
      "stderr under {args:?}: {stderr}"
    );
  }
}

/// The number of heap allocations a run reported as left behind, or zero when it
/// reported none.
fn heap_leak_count(stderr: &str) -> usize {
  stderr
    .lines()
    .find_map(|line| line.strip_prefix("HEAP LEAK: "))
    .and_then(|rest| rest.split_whitespace().next())
    .and_then(|count| count.parse().ok())
    .unwrap_or(0)
}

/// Z3.17 (white box): sweep `--alloc-fail-at` over every heap allocation the
/// program makes, and check that each failure releases what it built.
///
/// The cap fails the n-th heap allocation, counting both the compiled
/// `__lale_malloc_u64` sites and the copies the interpreter performs itself, as a
/// real allocator under memory pressure would. Running the program once per index
/// until it succeeds shows:
///
/// - a failed **literal** releases the payload it built, so nothing is
///   outstanding when it aborts;
/// - a failed **copy** releases every buffer that copy already built, so its
///   residual is exactly the source's live buffers and does not grow with the
///   number of buffers completed before the failure.
///
/// Without the cleanup an inner failure would leave the enclosing payload and the
/// elements already stored in it, so the residual would grow with each index.
fn assert_allocation_failures_are_clean(code: &str, max: u64) {
  // The uncapped run must succeed, and the cap must be the only difference.
  let (_, stderr, success) = run_lale(code);
  assert!(success, "the uncapped run must succeed: {stderr}");

  let mut copy_baseline: Option<usize> = None;
  for index in 1..=max {
    let n = index.to_string();
    let (_, stderr, success) =
      run_lale_with_args(&["run", "--no-color", "--alloc-fail-at", &n, "-"], code);
    if success {
      // The cap is past the program's allocation count: the sweep is complete.
      let baseline = copy_baseline.unwrap_or_else(|| {
        panic!("the sweep of {max} allocations never reached a copy allocation: {stderr}")
      });
      assert!(
        baseline > 0,
        "the source must still be live when the copy aborts"
      );
      return;
    }
    // The final `write` formats a scalar into text, which is a capped
    // allocation of its own (LDP-0014); it is not part of the copy sweep.
    if stderr.contains("allocation failed while formatting a value") {
      continue;
    }
    let leaks = heap_leak_count(&stderr);
    let is_copy = stderr.contains("copying an array")
      || stderr.contains("copying a text value")
      || stderr.contains("copying a binary value");
    if stderr.contains("building an array literal") {
      assert_eq!(
        leaks, 0,
        "a failed literal must release the payload it built (allocation {index}): {stderr}"
      );
    } else if is_copy {
      match copy_baseline {
        None => copy_baseline = Some(leaks),
        Some(baseline) => assert_eq!(
          leaks, baseline,
          "a failed copy must release every buffer it built, so its residual must match \
           the first copy failure (allocation {index}): {stderr}"
        ),
      }
    } else {
      panic!("allocation {index} must fail in the literal or a copy: {stderr}");
    }
  }
  panic!("the sweep of {max} allocations did not reach the end of the program");
}

/// A nested copy of owning elements (a row of `text` values) is cap-testable at
/// every allocation it makes and releases its partial work.
#[test]
fn nested_copy_releases_a_partial_copy_under_an_allocation_cap() {
  let code = r#"
fn check() returns nothing
    var xs as array of array of text = [["a", "b"], ["c", "d"]]
    var ys as array of array of text = xs
    write ys[2][2]
end fn

check()
"#;
  assert_allocation_failures_are_clean(code, 20);
}

/// A nested array of scalar elements is copied row by row through checked
/// allocations, so a failure inside a row releases the enclosing payload.
#[test]
fn nested_scalar_copy_is_cap_testable_at_every_row() {
  let code = r#"
fn check() returns nothing
    var xs as array of array of i32 = [[1, 2], [3]]
    var ys as array of array of i32 = xs
    write ys[1][2]
end fn

check()
"#;
  assert_allocation_failures_are_clean(code, 20);
}

/// A `text` element's own bytes are copied through a checked allocation, so the
/// cap reaches them and a failure releases the array payload built so far.
#[test]
fn text_element_bytes_are_cap_testable() {
  let code = r#"
fn check() returns nothing
    var xs as array of text = ["alpha", "beta"]
    var ys as array of text = xs
    write ys[1]
end fn

check()
"#;
  assert_allocation_failures_are_clean(code, 20);
}

/// A struct element's fields are copied one after another; a failure in a later
/// field releases the fields already copied and the enclosing array payload
/// (LDP-0003 Z3.17, Annex B).
#[test]
fn struct_element_copy_releases_partial_fields_under_an_allocation_cap() {
  let code = r#"
type Pair
    first as text
    second as text
end type

fn check() returns nothing
    var xs as array of Pair = [Pair("aa", "bb"), Pair("cc", "dd")]
    var ys as array of Pair = xs
    write ys[1].first
end fn

check()
"#;
  assert_allocation_failures_are_clean(code, 20);
}

/// A by-value parameter of an owning struct copies each field through the
/// compiled leaf; a later field's failure releases the earlier one.
#[test]
fn struct_parameter_copy_releases_partial_fields_under_an_allocation_cap() {
  let code = r#"
type Pair
    first as text
    second as text
end type

fn show(copy p as Pair) returns nothing
    write p.first
end fn

fn check() returns nothing
    var xs as array of Pair = [Pair("aa", "bb")]
    show(xs[1])
end fn

check()
"#;
  assert_allocation_failures_are_clean(code, 10);
}

/// An optional field copied earlier is released when a later field's copy
/// fails, so the optional payload joins the cleanup chain like any other value.
#[test]
fn optional_field_copy_is_released_when_a_later_field_fails() {
  let code = r#"
type Three
    a as text
    b as text?
    c as text
end type

fn check() returns nothing
    var xs as array of Three = [Three("a", "b", "c")]
    var ys as array of Three = xs
    write ys[1].a
end fn

check()
"#;
  assert_allocation_failures_are_clean(code, 10);
}

/// An owning enum field is copied through its active variant, so a failure in a
/// payload copy releases the enclosing array payload and the fields already
/// copied (T-044, LDP-0003 Annex B).
#[test]
fn enum_payload_copy_is_cap_testable() {
  let code = r#"
enum E
    One(text)
    Zero
end enum

type Holder
    e as E
    tail as text
end type

fn check() returns nothing
    var xs as array of Holder = [Holder(E.One("aa"), "bb")]
    var ys as array of Holder = xs
    switch ys[1].e
        case One(p):
            write p
        case Zero:
            write "zero"
    end switch
end fn

check()
"#;
  assert_allocation_failures_are_clean(code, 10);
}

/// A constructor copies each owning place-argument; a failure while copying a
/// later argument releases the earlier argument's copy.
#[test]
fn constructor_argument_copies_are_cap_testable() {
  let code = r#"
type Pair
    first as text
    second as text
end type

fn check() returns nothing
    var words as array of text = ["aa", "bb"]
    var p as Pair = Pair(words[1], words[2])
    write p.first
end fn

check()
"#;
  assert_allocation_failures_are_clean(code, 10);
}

/// A fill copies the seed once per slot; a failure releases the payload and the
/// slots already filled. The seed itself is the live source.
#[test]
fn fill_of_owning_elements_is_cap_testable() {
  let code = r#"
type Pair
    first as text
    second as text
end type

fn check() returns nothing
    var ys as array of Pair of 3 elements filled with Pair("aa", "bb")
    write ys[3].first
end fn

check()
"#;
  let (_, stderr, success) = run_lale(code);
  assert!(success, "the uncapped run must succeed: {stderr}");

  // `ys` is stack-lowered (its count is a compile-time constant), so its
  // payload is a frame slot and adds no heap allocation step; the six
  // allocations are the seed's and the slots' text copies. The seed owns two
  // text buffers and stays live on every abort; each failure must release the
  // slots already filled.
  for index in 1..=6 {
    let n = index.to_string();
    let (_, stderr, success) =
      run_lale_with_args(&["run", "--no-color", "--alloc-fail-at", &n, "-"], code);
    assert!(!success, "allocation {index} must fail: {stderr}");
    assert_eq!(
      heap_leak_count(&stderr),
      2,
      "a failed fill must leave only the seed's buffers (allocation {index}): {stderr}"
    );
  }
}

/// A fill seed read from stored storage is copied, so the fill's per-slot
/// copies and its seed release do not consume the origin (LDP-0003 §3.1.1).
#[test]
fn fill_seed_from_a_stored_element_copies_it() {
  let code = r#"
type Pair
    first as text
    second as text
end type

fn check() returns nothing
    var xs as array of Pair = [Pair("aa", "bb")]
    var ys as array of Pair of 3 elements filled with xs[1]
    write ys[3].first
    write "|"
    write xs[1].first
end fn

check()
"#;
  for args in [
    &["run", "--no-color", "-"][..],
    &["run", "--no-color", "--roundtrip", "-"][..],
  ] {
    let (stdout, stderr, success) = run_lale_with_args(args, code);
    assert!(success, "program failed under {args:?}: {stderr}");
    assert_eq!(
      stdout.trim(),
      "aa\n|\naa",
      "stderr under {args:?}: {stderr}"
    );
    assert!(
      !stderr.contains("HEAP LEAK"),
      "stderr under {args:?}: {stderr}"
    );
  }
}

/// A constructor argument copied inside an array literal receives the literal's
/// cleanup frames, so a failure releases the enclosing payload too.
#[test]
fn a_nested_copy_inside_a_literal_releases_the_enclosing_payload() {
  let code = r#"
type Pair
    first as text
    second as text
end type

fn check() returns nothing
    var words as array of text = ["aa", "bb"]
    var xs as array of Pair = [Pair(words[1], words[2])]
    var r as ref of array of Pair = ref to xs
    write r.elements
    write xs[1].first
end fn

check()
"#;
  let (_, stderr, success) = run_lale(code);
  assert!(success, "the uncapped run must succeed: {stderr}");

  // `words` is stack-lowered (constant count), so its payload lives in the frame
  // and only its two word-string buffers remain heap-owned. `ref to xs` keeps
  // `xs` on the heap, so the literal payload and both argument copies must be
  // released on failure. The three capped allocations are the literal payload
  // (1) and the two copied arguments (2, 3); every abort leaves only the live
  // source's two string buffers behind.
  for index in 1..=3 {
    let n = index.to_string();
    let (_, stderr, success) =
      run_lale_with_args(&["run", "--no-color", "--alloc-fail-at", &n, "-"], code);
    assert!(!success, "allocation {index} must fail: {stderr}");
    assert_eq!(
      heap_leak_count(&stderr),
      2,
      "a failure after the source is live must leave only the source's buffers \
       (allocation {index}): {stderr}"
    );
  }
}

/// Binding an owning struct from a stored value deep-copies it: writing one
/// binding's field must not consume the other's buffer (LDP-0003 §3.1.1).
#[test]
fn binding_a_struct_from_a_stored_value_copies_it() {
  let code = r#"
type Pair
    first as text
    second as text
end type

fn check() returns nothing
    var p as Pair = Pair("aa", "bb")
    var q as Pair = p
    write q.first
    write "|"
    write p.first
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "aa\n|\naa", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "stderr: {stderr}");
}

/// The same value semantics for a `text` binding.
#[test]
fn binding_a_text_from_a_stored_value_copies_it() {
  let code = r#"
fn check() returns nothing
    var a as text = "hello"
    var b as text = a
    write b
    write "|"
    write a
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "hello\n|\nhello", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "stderr: {stderr}");
}

/// Assignment from a stored value copies an owning struct.
#[test]
fn assigning_a_struct_from_a_stored_value_copies_it() {
  let code = r#"
type Pair
    first as text
    second as text
end type

fn check() returns nothing
    var p as Pair = Pair("aa", "bb")
    var q as Pair = Pair("cc", "dd")
    q = p
    write q.first
    write "|"
    write p.first
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "aa\n|\naa", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "stderr: {stderr}");
}

/// Assignment from a stored value copies `text`.
#[test]
fn assigning_a_text_from_a_stored_value_copies_it() {
  let code = r#"
fn check() returns nothing
    var a as text = "hello"
    var b as text = "world"
    b = a
    write b
    write "|"
    write a
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "hello\n|\nhello", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "stderr: {stderr}");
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

/// A uniform fill states its own count in the extent clause (`of N elements filled
/// with v`, LDP-0003 §2.1.2). A **runtime** zero count stores an empty array
/// without evaluating the value.
#[test]
fn fill_literal_states_its_own_count() {
  let code = r#"
var xs as array of i32 of 10 elements filled with 7
write xs.elements
write size of xs

var n as u64 = 3
var zs as array of i32 of n elements filled with 5
write zs

var zero_count as u64 = 0
var empty as array of i32 of zero_count elements filled with 99
write empty.elements
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "10\n40\n[5, 5, 5]\n0");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "fill arrays must be released, got: {stderr}"
  );
}

/// A **statically** zero extent with `filled with` is a compile error: there is no
/// element to fill, so the clause can never run (LDP-0003 §2.1.2).
#[test]
fn static_zero_extent_fill_is_rejected() {
  let code = r#"
var empty as array of i32 of 0 elements filled with 99
write empty.elements
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(!success, "a static zero extent must be rejected");
  assert!(
    stderr.contains("nothing to fill"),
    "expected the zero-extent diagnostic, got: {stderr}"
  );
}

/// A scalar-only struct (no owning field) is a safe array element: a word-level
/// buffer copy/destroy is sufficient, so `array of Sample` works without the
/// per-element lifecycle that `array of text` still requires (LDP-0003 §3.1.2).
#[test]
fn array_of_scalar_struct_is_supported() {
  let code = r#"
type Sample
  x as f64
  y as f64
  z as f64
end type

var samples as array of Sample = [Sample(1.0, 2.0, 3.0), Sample(4.0, 5.0, 6.0)]
write samples.elements
write samples[1].x
write samples[2].z
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "2\n1\n6");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "scalar-struct arrays own no per-element buffers, got: {stderr}"
  );
}

/// An `array of text` owns each element's bytes, so construction, indexing, and
/// scope-exit destruction must each be element-aware: indexing hands out the
/// element value, and the descriptor's destructor releases every element before
/// the element buffer itself (LDP-0003 §3.1.1).
#[test]
fn array_of_text_constructs_indexes_copy_and_destroys() {
  let code = r#"
fn mutate(ys as array of text) returns nothing
    ys[1] = "MUTATED"
    write "{ys[1]} {ys[2]}"
end fn

fn check() returns nothing
    var xs as array of text = ["alice", "bob"]
    write xs.elements
    write "{xs[1]} {xs[2]}"
    mutate(xs)
    write "{xs[1]} {xs[2]}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  // The by-value parameter is a deep copy: mutating it leaves `xs` intact.
  assert_eq!(stdout.trim(), "2\nalice bob\nMUTATED bob\nalice bob");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "owning elements must be released one by one, got: {stderr}"
  );
}

/// A struct with an owning field is an owning element too: the deep copy of a
/// by-value parameter must copy the nested `text`, and the destructor must
/// release it once per element.
#[test]
fn array_of_struct_with_text_is_isolated_and_leak_free() {
  let code = r#"
type Person
  name as text
  age as i32
end type

fn relabel(people as array of Person) returns nothing
    people[1] = Person("changed", 99)
    write "{people[1].name} {people[1].age}"
end fn

fn check() returns nothing
    var people as array of Person = [Person("ann", 30), Person("bob", 40)]
    write people.elements
    write "{people[1].name} {people[2].name}"
    relabel(people)
    write "{people[1].name} {people[2].name}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "2\nann bob\nchanged 99\nann bob");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "struct elements own their text fields, got: {stderr}"
  );
}

/// `var a = b` deep-copies an owning element array: the two variables never
/// share an element buffer.
#[test]
fn binding_an_owning_element_array_deep_copies() {
  let code = r#"
fn check() returns nothing
    var b as array of text = ["p", "q"]
    var a as array of text = b
    a[1] = "zzz"
    write "{a[1]} {a[2]}"
    write "{b[1]} {b[2]}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "zzz q\np q");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "a binding copy must not alias its source, got: {stderr}"
  );
}

/// Storing into an owning element releases the value it overwrites, and a value
/// read from another array's element is copied in rather than aliased.
#[test]
fn owning_element_stores_release_and_copy() {
  let code = r#"
fn check() returns nothing
    var a as array of text = ["one", "two"]
    var b as array of text = ["uno", "dos"]
    b[1] = a[2]
    a[2] = "TWO"
    write "{b[1]} {a[2]}"

    loop var i as i32 from 1 to 3
        a[1] = "overwritten"
    end loop
    write "{a[1]} {a[2]}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "two TWO\noverwritten TWO");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "each overwritten element must be released, got: {stderr}"
  );
}

/// Whole-array formatting of `array of text` renders each element as `write`
/// renders it on its own, and releases only the copies it concatenates.
#[test]
fn text_element_array_formats_without_leaking() {
  let code = r#"
fn check() returns nothing
    var xs as array of text = ["alice", "bob"]
    write xs
    write "names: {xs}"
    debug xs
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "[alice, bob]\nnames: [alice, bob]");
  // `debug` writes to the diagnostics stream; the element type and unit appear
  // once for the whole array and a `text` value stays a JSON string.
  assert!(
    stderr.contains("\"type\": \"text\"")
      && stderr.contains("\"dimensions\": [2]")
      && stderr.contains("\"values\": [\"alice\", \"bob\"]"),
    "debug form missing or malformed: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "formatting must not free the array's element data, got: {stderr}"
  );
}

/// A by-value parameter of an owning element type keeps the whole value local:
/// the callee releases its copy even when it only reads.
#[test]
fn owning_element_parameter_copy_is_released() {
  let code = r#"
fn show(ys as array of text) returns u64
    write "{ys[1]}"
    return ys.elements
end fn

fn check() returns nothing
    var xs as array of text = ["solo", "duo"]
    write show(xs)
    write "{xs[2]}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "solo\n2\nduo");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the callee owns its copy and must release it, got: {stderr}"
  );
}

/// A returned local's element buffer transfers to the caller: the callee's
/// frame cleanup must not touch it, and the caller owns and releases it.
#[test]
fn returned_owning_element_array_outlives_the_callee() {
  let code = r#"
fn make() returns array of text
    var local as array of text = ["x", "y"]
    return local
end fn

fn check() returns nothing
    var got as array of text = make()
    write "{got[1]} {got[2]}"
    got[2] = "Y"
    write "{got[2]}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "x y\nY");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "a transferred payload must be released exactly once, got: {stderr}"
  );
}

/// A rectangular array of an owning element type copies per element too, so a
/// by-value parameter shares no `text` payload with its caller.
#[test]
fn rectangular_owning_element_parameter_is_isolated() {
  let code = r#"
fn show_grid(g as 2D array of text) returns nothing
    g[1][1] = "ZZ"
    write "{g[1][1]} {g[2][2]}"
end fn

fn check() returns nothing
    var grid as 2D array of text = [["a", "b"], ["c", "d"]]
    write grid.elements
    write "{grid[1][1]} {grid[2][2]}"
    show_grid(grid)
    write "{grid[1][1]} {grid[2][2]}"
    write grid
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "4\na d\nZZ d\na d\n[[a, b], [c, d]]");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "a rectangular copy must own its own element payloads, got: {stderr}"
  );
}

/// Writing (or debugging) a single owning element must not free the array's
/// element data: the array still owns it and releases it once at scope exit.
#[test]
fn writing_an_owning_element_does_not_free_it() {
  let code = r#"
fn check() returns nothing
    var xs as array of text = ["alice", "bob"]
    write xs[1]
    write "{xs[2]}"
    write xs
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "alice\nbob\n[alice, bob]");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the element's bytes belong to the array, got: {stderr}"
  );
}

/// Reading a local after a `return` transferred it is a compile error, not a
/// runtime use-after-free (LDP-0003 §3.1.2, the moved-from linear check).
#[test]
fn use_after_move_is_a_compile_error() {
  let code = r#"
fn take() returns array of text
    var xs as array of text = ["a", "b"]
    return xs
    write xs[1]
end fn

var got as array of text = take()
write "{got[1]}"
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(!success, "the program must be rejected; stdout: {stdout}");
  assert!(
    stderr.contains("moved-from"),
    "the diagnostic must name the move, got: {stderr}"
  );
  assert!(
    !stderr.contains("internal compiler error"),
    "a use-after-move is a semantic error, not a crash: {stderr}"
  );
}

/// Returning a local struct transfers its owning field: the caller keeps a
/// usable `text`, and the callee's frame cleanup does not free it.
#[test]
fn returned_struct_keeps_its_text_field() {
  let code = r#"
type Person
    name as text
    age as i32
end type

fn make_person() returns Person
    var n as i32 = 7
    var p as Person = Person("ann-{n}", 30)
    return p
end fn

fn check() returns nothing
    var q as Person = make_person()
    write "{q.name} {q.age}"
    // A later allocation must not be able to reuse bytes the callee freed.
    var i as i32 = 1
    var filler as text = "padding-padding-padding-{i}"
    write "{filler}"
    write "{q.name}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "ann-7 30\npadding-padding-padding-1\nann-7");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the transferred text is released exactly once by the caller, got: {stderr}"
  );
}

/// A returned *field* of a local struct is copied: the field's owner (the local)
/// still owns it, so handing it out directly would dangle.
#[test]
fn returned_struct_field_is_copied() {
  let code = r#"
type Person
    name as text
    age as i32
end type

fn make_name() returns text
    var n as i32 = 9
    var p as Person = Person("bob-{n}", 40)
    return p.name
end fn

fn check() returns nothing
    var name as text = make_name()
    write "{name}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "bob-9");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the returned copy is released exactly once, got: {stderr}"
  );
}

// ============ WHOLE-ARRAY REASSIGNMENT AND RValue MOVES (§3.1.2) ============

/// The IR text of one function, from its `func @name` header to its closing
/// brace. Function names are qualified with the sanitised parameter types.
fn function_ir(ir: &str, name: &str) -> String {
  let needle = format!("func @{name}");
  let start = match ir.match_indices(&needle).find(|(index, _)| {
    let rest = &ir[index + needle.len()..];
    rest.starts_with('(') || rest.starts_with('_')
  }) {
    Some((index, _)) => index,
    None => return String::new(),
  };
  let rest = &ir[start..];
  let end = match rest.find("\n}") {
    Some(end) => end + 2,
    None => rest.len(),
  };
  rest[..end].to_string()
}

/// `a = b` deep-copies (LDP-0003 §3.1.2, "Reassignment — rvalue moves, lvalue
/// copies"): the source keeps its payload, and `a`'s old buffer is released.
#[test]
fn whole_array_assignment_deep_copies() {
  let code = r#"
fn check() returns nothing
    var a as array of i32 = [1, 2, 3]
    var b as array of i32 = [4, 5, 6]
    a = b
    a[1] = 99 as i32
    write a[1]
    write b[1]
    write b.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "99\n4\n3", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the copy and the reassigned target must both be released, got: {stderr}"
  );
}

/// `a = a` copies the right side before releasing `a`'s old buffer, so the
/// self-assignment is safe.
#[test]
fn whole_array_self_assignment_is_safe() {
  let code = r#"
fn check() returns nothing
    var n as i32 = 7
    var a as array of text = ["one-{n}", "two-{n}"]
    a = a
    write "{a[1]} {a[2]}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "one-7 two-7", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "self-assignment must release the old payload exactly once, got: {stderr}"
  );
}

/// `a = f()` moves the call's result into `a` (no copy) and releases `a`'s old
/// buffer. The IR proves the move: the caller performs no `deepcopy` of the
/// result.
#[test]
fn whole_array_assignment_moves_an_rvalue() {
  let code = r#"
fn make() returns array of i32
    var xs as array of i32 = [7, 8, 9]
    return xs
end fn

fn check() returns nothing
    var a as array of i32 = [1, 2]
    a = make()
    write a[1]
    write a.elements
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "7\n3", "stderr: {ir}");
  assert!(
    !ir.contains("HEAP LEAK"),
    "the moved result must be released by the target, got: {ir}"
  );
  let check = function_ir(&ir, "check");
  assert!(
    !check.is_empty()
      && !check
        .lines()
        .filter(|line| line.contains("deepcopy"))
        .any(|line| line.contains("array<i32>")),
    "`a = f()` must move, not copy; entry point was:\n{check}"
  );
}

/// Owning element types reassign without leaking: the old payload's elements
/// are destructed before the new value is stored.
#[test]
fn whole_array_text_assignment_releases_old_elements() {
  let code = r#"
fn make(n as i32) returns array of text
    var xs as array of text = ["x-{n}", "y-{n}"]
    return xs
end fn

fn check() returns nothing
    var n as i32 = 3
    var a as array of text = ["a-{n}", "b-{n}"]
    var b as array of text = ["c-{n}", "d-{n}"]
    a = b
    a[1] = "changed-{n}"
    write "{a[1]} {a[2]} | {b[1]} {b[2]}"
    a = make(n)
    write "{a[1]} {a[2]}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "changed-3 d-3 | c-3 d-3\nx-3 y-3",
    "stderr: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "reassignment must release every old element, got: {stderr}"
  );
}

/// Reassigning a `text` variable releases its old buffer, whether the new value
/// comes from an array element, a literal, or another text variable (T-040,
/// LDP-0003 §3.1.2).
#[test]
fn text_reassignment_releases_the_previous_buffer() {
  let code = r#"
fn check() returns nothing
    var xs as array of text = ["a", "b"]
    var s as text = "start"
    s = xs[1]
    write s
    s = "new"
    write s
    var a as text = "left"
    var b as text = "right"
    b = a
    write b
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "a\nnew\nleft", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "a reassigned text buffer must be released, got: {stderr}"
  );
}

/// An rvalue argument is moved into a by-value parameter: the callee's body has
/// no copy, so the whole call chain allocates only in `make`.
#[test]
fn rvalue_argument_is_moved() {
  let code = r#"
fn make() returns array of i32
    var xs as array of i32 = [4, 5]
    return xs
end fn

fn total(xs as array of i32) returns i32
    return xs[1]
end fn

fn check() returns nothing
    write total(make())
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "4", "stderr: {ir}");
  assert!(
    !ir.contains("HEAP LEAK"),
    "the move must not leak, got: {ir}"
  );
  let callee = function_ir(&ir, "total_array_of_i32");
  assert!(!callee.is_empty(), "the callee should be in the IR:\n{ir}");
  assert!(
    !callee.contains("deepcopy") && !callee.contains("__lale_malloc_u64"),
    "a by-value array parameter takes ownership instead of copying; callee was:\n{callee}"
  );
  let caller = function_ir(&ir, "check");
  assert!(
    !caller.contains("__lale_malloc_u64"),
    "`total(make())` must not allocate in the caller; entry point was:\n{caller}"
  );
}

/// An lvalue argument is still deep-copied by the caller: mutating the copy
/// leaves the argument untouched.
#[test]
fn lvalue_argument_is_copied() {
  let code = r#"
fn mutate(xs as array of i32) returns nothing
    xs[1] = 99 as i32
end fn

fn check() returns nothing
    var a as array of i32 = [1, 2]
    mutate(a)
    write a[1]
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "1", "stderr: {ir}");
  assert!(
    !ir.contains("HEAP LEAK"),
    "the copy must be released, got: {ir}"
  );
  let callee = function_ir(&ir, "mutate_array_of_i32");
  assert!(
    !callee.contains("deepcopy") && !callee.contains("__lale_malloc_u64"),
    "the callee must take ownership without copying; callee was:\n{callee}"
  );
  let caller = function_ir(&ir, "check");
  assert!(
    caller.contains("deepcopy"),
    "the caller must copy an lvalue argument; entry point was:\n{caller}"
  );
}

/// A call result indexed directly is a temporary of its statement; its payload
/// and the copied owning element are released at the end of that statement.
#[test]
fn indexed_call_result_is_released_at_statement_end() {
  let code = r#"
fn make(n as i32) returns array of text
    var xs as array of text = ["x-{n}", "y-{n}"]
    return xs
end fn

fn check() returns nothing
    var n as i32 = 5
    write make(n)[2]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "y-5", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the temporary array and its copied element must be released, got: {stderr}"
  );
}

/// `size of f()` evaluates and releases the temporary array.
#[test]
fn sized_call_result_is_released_at_statement_end() {
  let code = r#"
fn make() returns array of i32
    var xs as array of i32 = [1, 2, 3]
    return xs
end fn

fn check() returns nothing
    write size of make()
    write make().elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "12\n3", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "a size query must release the temporary it evaluated, got: {stderr}"
  );
}

/// A field read from a struct rvalue borrows the temporary; the temporary (and
/// the field's text data) is released at the end of the statement.
#[test]
fn struct_call_result_field_is_released_at_statement_end() {
  let code = r#"
type Person
    name as text
    age as i32
end type

fn make(n as i32) returns Person
    var p as Person = Person("alice-{n}", 30)
    return p
end fn

fn check() returns nothing
    var n as i32 = 6
    write "{make(n).name}"
    var s as text = make(n).name
    write s
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "alice-6\nalice-6", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the struct temporary and the bound field copy must both be released, got: {stderr}"
  );
}

/// Reassigning from a literal constructs the new payload, then releases the old
/// one, for both a rank-1 and a rectangular array.
#[test]
fn whole_array_assignment_from_a_literal() {
  let code = r#"
fn check() returns nothing
    var a as array of i32 = [1, 2]
    a = [5, 6, 7]
    write a.elements
    write a[3]

    var g as 2D array of i32 = [[1, 2], [3, 4]]
    g = [[5, 6], [7, 8], [9, 10]]
    write g.elements
    write g[3][2]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "3\n7\n6\n10", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the old payload must be released when a literal replaces it, got: {stderr}"
  );
}

// ============ ARRAY REFERENCES AND RECTANGULAR PARTIAL INDICES ========

/// `ref to xs` points at a copy of the descriptor without copying the payload;
/// indexing, `.elements`, `size of`, and rendering all read the origin.
#[test]
fn reference_reads_the_origin_without_copying() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [10, 20, 30]
    var r as ref of array of i32 = ref to xs
    write r[2]
    write r.elements
    write size of r
    write r
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "20\n3\n12\n[10, 20, 30]", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "a reference owns nothing and frees nothing, got: {stderr}"
  );
}

/// An element write through a writable reference mutates the origin; an origin
/// write is visible through the reference.
#[test]
fn reference_and_origin_share_element_writes() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    var r as ref of array of i32 = ref to xs
    r[2] = 99 as i32
    write xs[2]
    xs[3] = 7 as i32
    write r[3]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "99\n7", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "writes through a reference do not allocate, got: {stderr}"
  );
}

/// `copy of r` materialises an independent owning array.
#[test]
fn copy_of_a_reference_is_independent() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    var r as ref of array of i32 = ref to xs
    var c as array of i32 = copy of r
    c[1] = 42 as i32
    write c[1]
    write xs[1]
    write c.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "42\n1\n3", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the copy owns its payload and releases it, got: {stderr}"
  );
}

/// `copy of xs` on an owning array is an explicit deep copy.
#[test]
fn copy_of_an_owning_array_is_independent() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    var c as array of i32 = copy of xs
    c[2] = 55 as i32
    write c[2]
    write xs[2]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "55\n2", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "an explicit copy owns its payload, got: {stderr}"
  );
}

/// A parenthesised `copy of (ref to xs)` is the short spelling of
/// "materialise an owned copy from a temporary reference". Because the
/// reference is transient (consumed by `copy of`), it does not freeze `xs`.
#[test]
fn copy_of_a_parenthesised_ref_to_is_independent() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    var c as array of i32 = copy of (ref to xs)
    c[1] = 9 as i32
    write xs[1]
    write c[1]
    xs = [4, 5, 6]
    write xs[1]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1\n9\n4", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the copy owns its payload; the transient reference owns nothing, got: {stderr}"
  );
}

/// Assigning a reference copies the 8-byte pointer (rebinding), and rebinding
/// one reference does not change another.
#[test]
fn rebinding_a_reference_changes_only_the_reference() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    var ys as array of i32 = [4, 5, 6]
    var r1 as ref of array of i32 = ref to xs
    var r2 as ref of array of i32 = r1
    write r2[1]
    r2 = ref to ys
    write r2[1]
    write r1[1]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1\n4\n1", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "reference rebinding copies no payload, got: {stderr}"
  );
}

/// A by-value `ref of array of T` parameter writes through the copied pointer.
#[test]
fn by_value_reference_parameter_writes_through_the_pointer() {
  let code = r#"
fn take(r as ref of array of i32) returns nothing
    r[2] = 42 as i32
end fn

fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    var r as ref of array of i32 = ref to xs
    take(r)
    write xs[2]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "42", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "a reference parameter owns nothing, got: {stderr}"
  );
}

/// A `readonly ref` may be passed to another `readonly ref` parameter and read.
#[test]
fn readonly_reference_parameter_reads_the_origin() {
  let code = r#"
fn total(r as readonly ref of array of i32) returns i32
    return r[1] + r[2] as i32
end fn

fn check() returns nothing
    var xs as array of i32 = [3, 4]
    var rw as ref of array of i32 = ref to xs
    var ro as readonly ref of array of i32 = rw
    write total(ro)
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "7", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "readonly reference reads do not allocate, got: {stderr}"
  );
}

/// `m[i]` on a rectangular array is an lvalue of the row type: its remaining
/// shape is readable and a full index still reaches the element.
#[test]
fn rectangular_partial_index_reads_shape_and_element() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]
    write m[1].elements
    write m[1].dimensions[1]
    write m[1][2]
    write m[2][3]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "3\n3\n2\n6", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "reading a partial index allocates nothing, got: {stderr}"
  );
}

/// Binding a rectangular row deep-copies it: mutating the row leaves the matrix
/// untouched, and the row's payload is released with its frame.
#[test]
fn binding_a_rectangular_row_deep_copies() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]
    var row as array of i32 = m[1]
    row[1] = 100 as i32
    write m[1][1]
    write row[1]
    write row.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1\n100\n3", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the row copy owns its payload, got: {stderr}"
  );
}

/// `ref to m[i]` points into the matrix's payload: writes through the reference
/// are visible through `m`, and the matrix's own shape stays readable.
#[test]
fn ref_to_a_rectangular_row_writes_into_the_matrix() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]
    var r as ref of array of i32 = ref to m[2]
    write r[1]
    r[2] = 55 as i32
    write m[2][2]
    write m[2].elements
    write m[1].elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "4\n55\n3\n3", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the reference points into the origin's payload, got: {stderr}"
  );
}

/// Partial indices generalise to rank 3: a partial index leaves a lower-rank
/// rectangular array, and `ref to` that plane writes into the cube.
#[test]
fn partial_indices_on_a_three_dimensional_array() {
  let code = r#"
fn check() returns nothing
    var v as 3D array of f64 = [[[1.0, 2.0], [3.0, 4.0]], [[5.0, 6.0], [7.0, 8.0]]]
    write v[1].dimensions[1]
    write v[1].dimensions[2]
    write v[2][1][2]
    var plane as 2D array of f64 = v[1]
    write plane[2][2]
    var r as ref of 2D array of f64 = ref to v[2]
    r[2][1] = 9.5
    write v[2][2][1]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "2\n2\n6\n4\n9.5", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "planes, copies, and references must not leak, got: {stderr}"
  );
}

/// Returning a rectangular row copies it (the matrix keeps its payload), and
/// the returned row outlives the callee.
#[test]
fn returning_a_rectangular_row_copies_it() {
  let code = r#"
fn second_row() returns array of i32
    var m as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]
    return m[2]
end fn

fn check() returns nothing
    var row as array of i32 = second_row()
    write row.elements
    write row[2]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "3\n5", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the returned copy is owned by the caller, got: {stderr}"
  );
}

/// An unannotated `var r = ref to xs` infers the reference type, not a raw
/// pointer, so every read path works and the binding freezes its origin
/// (LDP-0003 §3.1.4).
#[test]
fn inferred_reference_binds_and_reads() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    var r = ref to xs
    r[1] = 9 as i32
    write xs[1]
    write r[2]
    write r.elements
    var c = copy of r
    c[2] = 8 as i32
    write xs[2]
    write c[2]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "9\n2\n3\n2\n8", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "an inferred reference and its copy own only the copy's payload, got: {stderr}"
  );
}

// ============ TEXT / BINARY REFERENCES (LDP-0003 §3.1.4) ============

/// A `ref of text` is a pointer to a copy of the text descriptor: rendering,
/// `.bytes`, `.chars`, `.ptr`, `size of`, and `copy of` all read the origin.
#[test]
fn text_reference_reads_measure_and_render() {
  let code = r#"
fn check() returns nothing
    var s as text = "abc"
    var r as ref of text = ref to s
    write r
    write r.bytes
    write r.chars
    write size of r
    var p as pointer = r.ptr
    assert p == s.ptr
    var c as text = copy of r
    write c
    write c.bytes
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "abc\n3\n3\n3\nabc\n3", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "a text reference owns nothing, got: {stderr}"
  );
}

/// `ref to` a stored `text` field reads the field's descriptor without copying
/// the bytes and without freeing them.
#[test]
fn text_reference_to_a_struct_field_reads_the_origin() {
  let code = r#"
type Person
    name as text
    age as i32
end type

fn check() returns nothing
    var person as Person = Person("alice", 30)
    var r as ref of text = ref to person.name
    write r
    write r.chars
    write size of r
    var c as text = copy of r
    write c
    write person.name.bytes
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "alice\n5\n5\nalice\n5", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the reference and the struct own their buffers independently, got: {stderr}"
  );
}

/// `ref to` an element of an `array of text` addresses the element's descriptor;
/// the array still owns and frees it.
#[test]
fn text_reference_to_an_array_element_reads_the_origin() {
  let code = r#"
fn check() returns nothing
    var xs as array of text = ["one", "two"]
    var r as ref of text = ref to xs[2]
    write r
    write r.bytes
    var c as text = copy of r
    write c
    write xs[1]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "two\n3\ntwo\none", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the array owns its element text and the copy owns its own, got: {stderr}"
  );
}

/// A `ref of binary` reads the descriptor's `bytes` (and `size of`), and
/// `copy of` produces an independent owned `binary`.
#[test]
fn binary_reference_measures_and_copies() {
  let code = r#"
use all from std.full

fn check() returns nothing
    var b as binary = binary(__lale_malloc(4 as u64), 4 as u64)
    var r as ref of binary = ref to b
    write r.bytes
    write size of r
    var c as binary = copy of r
    write c.bytes
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "4\n4\n4", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the binary reference owns nothing, got: {stderr}"
  );
}

/// Interpolation, `value at` snapshots, `debug`, and equality all read through
/// the reference, and the origin's bytes survive (concatenation consumes the
/// snapshot copy, not the origin).
#[test]
fn text_reference_renders_concatenates_and_compares() {
  let code = r#"
fn check() returns nothing
    var s as text = "abc"
    var r as ref of text = ref to s
    write "embedded={r}"
    write (value at r) ~ "!"
    write copy of r == "abc"
    debug r
    write s
    write r
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "embedded=abc\nabc!\ntrue\nabc\nabc",
    "stderr: {stderr}"
  );
  assert!(
    stderr.contains("DEBUG: r = abc"),
    "debug must render the referenced text, got: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the origin must survive concatenation, got: {stderr}"
  );
}

/// A by-value `ref of text` parameter receives the 8-byte pointer (no copy) and
/// reads the caller's origin; `readonly` is a static capability only.
#[test]
fn text_reference_parameters_read_the_origin() {
  let code = r#"
fn show(r as ref of text) returns nothing
    write r
    write r.bytes
end fn

fn show_ro(r as readonly ref of text) returns nothing
    write r
end fn

fn check() returns nothing
    var s as text = "hello"
    var r as ref of text = ref to s
    show(r)
    show_ro(r)
    write size of r
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "hello\n5\nhello\n5", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "passing a reference copies no payload, got: {stderr}"
  );
}

/// The `text` advice from the copy warning is directly usable: `readonly ref
/// of text` accepts `ref to` at the call site and stays copy-free.
#[test]
fn readonly_text_parameter_accepts_ref_to_argument() {
  let code = r#"
fn show_ro(r as readonly ref of text) returns nothing
    write r
end fn

fn check() returns nothing
    var s as text = "hello"
    show_ro(ref to s)
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "the advertised call form must compile: {stderr}");
  assert_eq!(stdout.trim(), "hello", "stderr: {stderr}");
  assert!(
    !stderr.contains("copied by value"),
    "a read-only reference does not copy, got: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "a reference parameter owns nothing, got: {stderr}"
  );
}

/// `copy of` a text reference owns its bytes: the copy has its own buffer, so it
/// is independent of the origin (and of the reference into it). Reassigning the
/// *origin* while the reference is live is the element-level freeze, so it
/// is not exercised here.
#[test]
fn text_reference_copy_is_independent() {
  let code = r#"
fn check() returns nothing
    var s as text = "abc"
    var r as ref of text = ref to s
    var c as text = copy of r
    write c == s
    assert c.ptr != s.ptr
    write s
    write r
    write c
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "true\nabc\nabc\nabc", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the copy owns its own buffer and both are released once, got: {stderr}"
  );
}

// ============ ELEMENT-LEVEL FREEZE (LDP-0003 §3.1.4, §8.1.2) ========

/// A write to a *different* element does not disturb a reference into `xs[2]`:
/// the referenced element still reads its original value.
#[test]
fn writing_another_element_leaves_a_referenced_element_intact() {
  let code = r#"
fn check() returns nothing
    var xs as array of text = ["one", "two"]
    var r as ref of text = ref to xs[2]
    xs[1] = "other"
    write r
    write r.bytes
    write xs[1]
    write xs.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "two\n3\nother\n2", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the array owns both elements and the reference owns nothing, got: {stderr}"
  );
}

/// A writable reference grants element mutation: the write is visible through
/// the origin, and the reference still reads the same storage.
#[test]
fn writing_through_a_writable_reference_reaches_the_origin() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    var r as ref of array of i32 = ref to xs
    r[1] = 9 as i32
    write xs[1]
    write r[1]
    write xs.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "9\n9\n3", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "element mutation allocates nothing, got: {stderr}"
  );
}

/// A reference into a jagged row permits writes *inside* that row, and the
/// origin — the row's own descriptor and payload — sees them.
#[test]
fn writing_inside_a_referenced_row_reaches_the_origin() {
  let code = r#"
fn check() returns nothing
    var rows as array of array of i32 = [[1, 2], [3]]
    var r as ref of array of i32 = ref to rows[1]
    rows[1][2] = 9 as i32
    write r[2]
    write rows[1][2]
    write rows[1].elements
    write r.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "9\n9\n2\n2", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the row descriptor is shared, not copied or freed, got: {stderr}"
  );
}

/// A variant constructor returns a value of the **enum** type (`lale.md`
/// § Variant Constructors), so a fill of enum elements needs no `as`: the
/// clause's value already has the element type.
#[test]
fn fill_accepts_an_enum_variant_value() {
  let code = r#"
enum Thing
    Nothing
    Named(text)
    Numbers(array of i32)
end enum

var blanks as array of Thing of 3 elements filled with Nothing
var names as array of Thing of 2 elements filled with Named("shared")
var counted as array of Thing of 2 elements filled with Numbers([1, 2])

write blanks.elements
write names.elements
write counted.elements

switch names[2]
    case Named(n1): write n1
    case Nothing: write "nothing"
    case Numbers(x1): write x1.elements
end switch

switch counted[1]
    case Numbers(x2): write "{x2[1]} {x2[2]}"
    case Nothing: write "nothing"
    case Named(n2): write n2
end switch

// Each element owns an independent copy of the evaluated value.
switch blanks[3]
    case Nothing: write "empty"
    case Named(n3): write n3
    case Numbers(x3): write x3.elements
end switch
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "3\n2\n2\nshared\n1 2\nempty",
    "stderr: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the fill's seed and its per-element copies must each be released, got: {stderr}"
  );
}

/// `grow`'s uniform clause accepts a variant value under the same rule.
#[test]
fn grow_accepts_an_enum_variant_value() {
  let code = r#"
enum Thing
    Nothing
    Named(text)
end enum

var xs as array of Thing = []
grow xs by 2 elements filled with Named("grown")
write xs.elements
switch xs[1]
    case Named(n): write n
    case Nothing: write "nothing"
end switch
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "2\ngrown", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "grow must release its seed and leave each element owning its own copy, got: {stderr}"
  );
}

/// §2.1.3: `.elements` and `.dimensions` carry `<elements>`; `debug` must render
/// the unit for a function-local array.
#[test]
fn debug_renders_the_element_count_unit() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    debug xs.elements
    debug xs.dimensions
end fn

check()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert!(
    stderr.contains("DEBUG: xs.elements = 3 as u64 in elements"),
    "expected the element-count unit, got: {stderr}"
  );
  assert!(
    stderr.contains(r#""unit": "elements", "dimensions": [1], "values": [3]"#),
    "expected the element-count unit on .dimensions, got: {stderr}"
  );
}

/// AST-build errors include the declaration's `file:line:col`.
#[test]
fn ast_build_errors_carry_a_source_location() {
  let (_stdout, stderr, success) = run_lale("var z as array of i32 of 0 elements filled with 0\n");
  assert!(!success);
  assert!(
    stderr.contains("-:1:1: nothing to fill"),
    "the zero-extent error must be located, got: {stderr}"
  );

  let (_stdout, stderr, success) = run_lale("var xs as array of i32 of 3 elements = [1, 2, 3]\n");
  assert!(!success);
  assert!(
    stderr.contains("-:1:1: the element count is stated twice"),
    "the double-count error must be located, got: {stderr}"
  );

  let (_stdout, stderr, success) =
    run_lale("type T\n    x as array of i32 of 2 elements filled with 0\nend type\n");
  assert!(!success);
  assert!(
    stderr.contains("-:2:5: a uniform-fill clause"),
    "the type-field fill error must be located, got: {stderr}"
  );
}
