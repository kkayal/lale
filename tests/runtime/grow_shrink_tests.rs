//! `grow` / `shrink` (LDP-0003).
//!
//! These tests cover the observable contract of §2.1.8: the rank-1 and
//! rectangular resize paths, capacity reuse, optional initialisers (`nothing`
//! skips), the normative evaluation order, zero-extent shape-only changes,
//! survivor moves and dropped-element destruction, struct-field and jagged-row
//! targets, the global storage transition, and the runtime failure messages.
//! Leak-freedom is asserted through the interpreter's heap-leak detector.

use std::io::Write;
use std::process::{Command, Stdio};

/// Run Lale code through the interpreter and capture `(stdout, stderr, success)`.
fn run_lale(code: &str) -> (String, String, bool) {
  run_lale_with(code, &["run", "--no-color", "-"])
}

/// Run Lale code with `--roundtrip` (serialise, deserialise, execute).
fn run_lale_roundtrip(code: &str) -> (String, String, bool) {
  run_lale_with(code, &["run", "--no-color", "--roundtrip", "-"])
}

fn run_lale_with(code: &str, args: &[&str]) -> (String, String, bool) {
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

fn assert_no_leak(stderr: &str) {
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the resize must not leak heap memory: {stderr}"
  );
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

// ==================== RANK-1 GROW AND SHRINK ====================

#[test]
fn rank_one_grow_and_shrink() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    grow xs by [7, 8]
    write xs
    write xs.elements
    shrink xs by 1
    write xs
    write xs.elements
    grow xs by []
    write xs.elements
    grow xs by 2 elements filled with 4
    write xs
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[1, 2, 3, 7, 8]\n5\n[1, 2, 3, 7]\n4\n4\n[1, 2, 3, 7, 4, 4]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

#[test]
fn grow_reuses_spare_capacity_without_moving_the_payload() {
  // A literal array starts with capacity == count, so the first grow
  // reallocates; the second fits the doubled capacity and must stay in place.
  // Element addresses make the distinction observable without `.capacity`.
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2]
    grow xs by [3]
    var p as pointer = pointer to xs[1]
    grow xs by [4]
    var q as pointer = pointer to xs[1]
    write q - p
    grow xs by [5]
    var r as pointer = pointer to xs[1]
    write r - q
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  let lines: Vec<&str> = stdout.trim().lines().collect();
  assert_eq!(lines.len(), 2, "stdout: {stdout}");
  assert_eq!(
    lines[0], "0",
    "the second grow must stay in place: {stdout}"
  );
  assert_ne!(lines[1], "0", "the third grow must reallocate: {stdout}");
  assert_no_leak(&stderr);
}

/// Z1.06: `shrink` preserves the capacity the grow established, the total count
/// drops to zero, and no element access remains valid.
#[test]
fn z1_06_shrink_preserves_capacity_and_clears_the_count() {
  let code = r#"
fn check() returns nothing
    var a as array of i32 = [1, 2, 3]
    grow a by [4, 5]
    write a.elements
    var grown as u64 = a.capacity
    var enough as bool = grown >= 5
    shrink a by 5
    write a.elements
    var kept as bool = a.capacity >= grown
    write enough
    write kept
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "5\n0\ntrue\ntrue", "stderr: {stderr}");
  assert_no_leak(&stderr);

  let no_element = r#"
fn check() returns nothing
    var a as array of i32 = [1, 2, 3]
    grow a by [4, 5]
    shrink a by 5
    write a[1]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(no_element);
  assert!(!success, "every element was removed; stdout: {stdout}");
  assert!(
    stderr.contains("array index out of bounds (index=1, elements=0)"),
    "stderr: {stderr}"
  );
}

// ==================== OPTIONAL INITIALISERS AND EVALUATION ORDER ====================

/// Z3.14: a `grow` value that evaluates to `nothing` is skipped, and the
/// value expression runs exactly once.
#[test]
fn nothing_skips_the_grow_and_the_initialiser_runs_once() {
  let code = r#"
var calls as u64 = 0

fn counted_none() returns array of i32?
    calls = calls + 1
    return nothing
end fn

fn counted_two() returns array of i32?
    calls = calls + 1
    var xs as array of i32 = [7, 8]
    return xs
end fn

fn check_skip() returns nothing
    calls = 0
    var xs as array of i32 = [1, 2, 3]
    grow xs by counted_none()
    write calls
    write xs
end fn

fn check_once() returns nothing
    calls = 0
    var xs as array of i32 = [1, 2, 3]
    grow xs by counted_two()
    write calls
    write xs
end fn

check_skip()
check_once()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "1\n[1, 2, 3]\n1\n[1, 2, 3, 7, 8]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

#[test]
fn shrink_amount_is_evaluated_once() {
  let code = r#"
var calls as u64 = 0

fn amount() returns u64
    calls = calls + 1
    return 2 as u64
end fn

fn check() returns nothing
    calls = 0
    var xs as array of i32 = [1, 2, 3, 4]
    shrink xs by amount()
    write calls
    write xs
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1\n[1, 2]", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

// ==================== RECTANGULAR RESIZING ====================

/// Z3.16: a successful rectangular grow evaluates its value exactly once
/// (`calls` is 1 in each case).
#[test]
fn zero_extent_rectangular_grows_change_the_shape_only() {
  let code = r#"
var calls as u64 = 0

fn counted_slice() returns array of i32?
    calls = calls + 1
    var xs as array of i32 = [1]
    return xs
end fn

fn counted_2d() returns 2D array of i32?
    calls = calls + 1
    var m as 2D array of i32 = [[1, 2], [3, 4]]
    return m
end fn

fn check_z301() returns nothing
    calls = 0
    var m as 2D array of i32 = [[1], [2], [3]]
    shrink dimension 2 of m by 1
    write m.dimensions
    grow dimension 1 of m by counted_slice()
    write calls
    write m.dimensions
    write m.elements
end fn

fn check_z302() returns nothing
    calls = 0
    var m as 2D array of i32 = [[1, 2, 3, 4, 5]]
    shrink dimension 1 of m by 1
    write m.dimensions
    grow dimension 2 of m by counted_2d()
    write calls
    write m.dimensions
    write m.elements
end fn

fn check_z303() returns nothing
    calls = 0
    var z as u64 = 0
    var m as 2D array of i32 = [[1, 2], [3, 4]]
    grow dimension 1 of m by z elements filled with 0
    write calls
    write m.dimensions
    write m.elements
    write m
end fn

check_z301()
check_z302()
check_z303()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[3, 0]\n1\n[4, 0]\n0\n[0, 5]\n1\n[0, 7]\n0\n0\n[2, 2]\n4\n[[1, 2], [3, 4]]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

/// Z3.06/Z3.07: a rank-1 slice grows rows (singleton-slice omission), while a
/// rank-1 value on dimension 2 appends a column.
#[test]
fn rectangular_singleton_slice_and_column_forms() {
  let code = r#"
fn check_rows() returns nothing
    var m as 2D array of i32 = [[1, 2], [3, 4]]
    grow dimension 1 of m by [7, 8]
    write m
end fn

fn check_columns() returns nothing
    var m as 2D array of i32 = [[1, 2], [3, 4]]
    grow dimension 2 of m by [7, 8]
    write m
end fn

check_rows()
check_columns()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[[1, 2], [3, 4], [7, 8]]\n[[1, 2, 7], [3, 4, 8]]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

/// Z3.13: growing a column then shrinking it restores the original values.
#[test]
fn rectangular_grow_then_shrink_restores_the_original() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of i32 = [[1, 2], [3, 4]]
    grow dimension 2 of m by [9, 9]
    write m
    shrink dimension 2 of m by 1
    write m
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[[1, 2, 9], [3, 4, 9]]\n[[1, 2], [3, 4]]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

#[test]
fn zero_to_non_empty_rectangular_grow() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of i32 = [[1, 2, 3, 4, 5]]
    shrink dimension 1 of m by 1
    write m.dimensions
    grow dimension 1 of m by [[1, 2, 3, 4, 5], [6, 7, 8, 9, 10]]
    write m
    write m.dimensions
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[0, 5]\n[[1, 2, 3, 4, 5], [6, 7, 8, 9, 10]]\n[2, 5]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

#[test]
fn runtime_rectangular_shape_mismatch_aborts_before_modifying() {
  let code = r#"
fn wrong() returns 2D array of i32?
    var m as 2D array of i32 = [[1, 2, 3, 4], [5, 6, 7, 8]]
    return m
end fn

fn check() returns nothing
    var m as 2D array of i32 = [[1, 2, 3, 4, 5]]
    shrink dimension 1 of m by 1
    grow dimension 1 of m by wrong()
    write m
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(!success, "the shape mismatch must abort");
  assert!(
    stderr.contains("the initialiser's extent along dimension 2 is 4, but the new block needs 5"),
    "stderr: {stderr}"
  );
  assert!(
    !stdout.contains("6"),
    "the target must not be observed after the abort: {stdout}"
  );
}

// ==================== OWNING ELEMENTS: DESTRUCTION AND SURVIVOR MOVE ====================

/// Z3.09: shrinking a `text` matrix to zero columns releases the payload and
/// destructs every dropped element exactly once.
#[test]
fn rectangular_text_shrink_destructs_every_dropped_element() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of text = [["a", "b"], ["c", "d"]]
    write m.dimensions
    shrink dimension 2 of m by 2
    write m.dimensions
    write m.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "[2, 2]\n[2, 0]\n0", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// Z3.18: growing a `text` matrix keeps every survivor's backing bytes, and
/// shrinking it back destructs the dropped elements exactly once.
#[test]
fn text_survivors_move_without_leaking() {
  let code = r#"
fn check_rank_one() returns nothing
    var xs as array of text = ["a", "b", "c"]
    grow xs by ["d"]
    write xs
    shrink xs by 1
    write xs
end fn

fn check_rectangular() returns nothing
    var m as 2D array of text = [["a", "b"], ["c", "d"]]
    grow dimension 2 of m by ["e", "f"]
    write m
    shrink dimension 2 of m by 1
    write m
end fn

check_rank_one()
check_rectangular()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[a, b, c, d]\n[a, b, c]\n[[a, b, e], [c, d, f]]\n[[a, b], [c, d]]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

// ==================== TARGETS ====================

#[test]
fn jagged_rows_and_struct_fields_are_resize_targets() {
  let code = r#"
type Bag
    items as array of i32
end type

type Grid
    rows as array of array of i32
end type

fn check_jagged() returns nothing
    var rows as array of array of i32 = [[1, 2], [3, 4]]
    grow rows[1] by [5]
    write rows
    shrink rows[2] by 1
    write rows
end fn

fn check_field() returns nothing
    var bag as Bag = Bag([1, 2, 3])
    grow bag.items by [4]
    write bag.items
    shrink bag.items by 1
    write bag.items
end fn

fn check_nested_field_row() returns nothing
    var g as Grid = Grid([[1, 2], [3, 4]])
    grow g.rows[1] by [5]
    write g.rows
end fn

check_jagged()
check_field()
check_nested_field_row()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[[1, 2, 5], [3, 4]]\n[[1, 2, 5], [3]]\n[1, 2, 3, 4]\n[1, 2, 3]\n[[1, 2, 5], [3, 4]]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

#[test]
fn nested_jagged_grow_accepts_a_nested_initialiser() {
  // A rank-1 grow of `array of array of T` takes one outer layer; the nested
  // literal supplies the element arrays (LDP-0003 §2.1.7, §2.1.8).
  let code = r#"
type Bag
    items as array of text
end type

fn check_jagged() returns nothing
    var rows as array of array of i32 = [[1, 2], [3, 4]]
    grow rows by [[5, 6]]
    write rows
    shrink rows by 1
    write rows
end fn

fn check_jagged_text() returns nothing
    var rows as array of array of text = [["a"], ["b"]]
    grow rows by [["c"]]
    write rows
    shrink rows by 2
    write rows
end fn

fn check_text_field() returns nothing
    var bag as Bag = Bag(["a", "b"])
    grow bag.items by ["c"]
    write bag.items
    shrink bag.items by 2
    write bag.items
end fn

check_jagged()
check_jagged_text()
check_text_field()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[[1, 2], [3, 4], [5, 6]]\n[[1, 2], [3, 4]]\n[[a], [b], [c]]\n[[a]]\n[a, b, c]\n[a]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

#[test]
fn global_arrays_and_global_fields_transition_to_heap() {
  let code = r#"
type Bag
    items as array of i32
end type

var g as array of i32 = [1, 2, 3]
var gt as array of text = ["a", "b"]
var gb as Bag = Bag([1, 2])

fn check_globals() returns nothing
    grow g by [4, 5]
    write g
    shrink g by 1
    write g
    grow gt by ["c"]
    write gt
    shrink gt by 1
    write gt
end fn

fn check_global_field() returns nothing
    grow gb.items by [3]
    write gb.items
    shrink gb.items by 1
    write gb.items
end fn

check_globals()
check_global_field()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[1, 2, 3, 4, 5]\n[1, 2, 3, 4]\n[a, b, c]\n[a, b]\n[1, 2, 3]\n[1, 2]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

// ==================== FAILURES ====================

/// Z1.07: shrinking past the end aborts and names the requested amount and the
/// live count.
#[test]
fn rank_one_shrink_past_the_end_aborts() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    shrink xs by 4
end fn

check()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(!success, "the shrink must abort");
  assert!(
    stderr.contains("cannot shrink by 4; the array has 3 elements"),
    "stderr: {stderr}"
  );
}

/// Z3.11: shrinking a dimension past its extent aborts before modifying it.
#[test]
fn rectangular_shrink_past_the_extent_aborts() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of i32 = [[1, 2], [3, 4]]
    shrink dimension 1 of m by 3
end fn

check()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(!success, "the shrink must abort");
  assert!(
    stderr.contains("cannot shrink dimension 1 by 3; the extent is 2"),
    "stderr: {stderr}"
  );
}

/// A failed rank-1 reallocation leaves the old array intact: the leak report
/// lists exactly the live source buffers, never a partially built replacement.
#[test]
fn rank_one_grow_allocation_failure_leaves_the_old_array_intact() {
  let code = r#"
fn check() returns nothing
    var xs as array of text = ["a", "b"]
    grow xs by ["c"]
    write xs[3]
end fn

check()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(success, "the uncapped run must succeed: {stderr}");

  // 1: the source literal fails (nothing built); 2: the `by` literal fails
  // (the source is live); 3: the resize fails (the source and the `by` literal
  // are live, and no replacement buffer exists).
  for (index, expected) in [(1u32, 0usize), (2, 3), (3, 5)] {
    let n = index.to_string();
    let (_stdout, stderr, success) =
      run_lale_with(code, &["run", "--no-color", "--alloc-fail-at", &n, "-"]);
    assert!(!success, "allocation {index} must fail: {stderr}");
    assert_eq!(
      heap_leak_count(&stderr),
      expected,
      "allocation {index} must leave exactly the live sources: {stderr}"
    );
    if index == 3 {
      assert!(
        stderr.contains("allocation failed while resizing an array"),
        "the reallocation must be the failing site: {stderr}"
      );
    }
  }

  let (stdout, stderr, success) =
    run_lale_with(code, &["run", "--no-color", "--alloc-fail-at", "4", "-"]);
  assert!(success, "the cap past the resize must succeed: {stderr}");
  assert_eq!(stdout.trim(), "c", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// The same for a rectangular grow: a failed reallocation leaves the old block
/// and the initialiser intact, and a later failure sees only the grown block.
#[test]
fn rectangular_grow_allocation_failure_leaves_the_old_array_intact() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of text = [["a"], ["c"]]
    grow dimension 2 of m by [["x"], ["y"]]
    write m.dimensions
    write m[2][2]
end fn

check()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(success, "the uncapped run must succeed: {stderr}");

  // 3: the resize fails — the old 2×1 block and the 2×1 initializer are live;
  // 4: after a successful grow, the `.dimensions` query fails — the grown 2×2
  // block is live and the old block and the initializer are gone.
  for (index, expected) in [(3u32, 6usize), (4, 5)] {
    let n = index.to_string();
    let (_stdout, stderr, success) =
      run_lale_with(code, &["run", "--no-color", "--alloc-fail-at", &n, "-"]);
    assert!(!success, "allocation {index} must fail: {stderr}");
    assert_eq!(
      heap_leak_count(&stderr),
      expected,
      "allocation {index} must leave exactly the live values: {stderr}"
    );
    if index == 3 {
      assert!(
        stderr.contains("allocation failed while resizing an array"),
        "the reallocation must be the failing site: {stderr}"
      );
    }
  }

  // The cap past the resize must succeed; the output's scalar formatting
  // allocations (LDP-0014) follow the resize, so scan for the first clean cap.
  let mut passed = false;
  for index in 5..=20 {
    let n = index.to_string();
    let (stdout, stderr, success) =
      run_lale_with(code, &["run", "--no-color", "--alloc-fail-at", &n, "-"]);
    if success {
      assert_eq!(stdout.trim(), "[2, 2]\ny", "stderr: {stderr}");
      assert_no_leak(&stderr);
      passed = true;
      break;
    }
  }
  assert!(passed, "the cap past the resize must succeed");
}

/// A failed rectangular shrink leaves the old block intact; after a successful
/// shrink only the surviving elements are live (the removed ones are freed).
#[test]
fn rectangular_shrink_allocation_failure_leaves_the_old_array_intact() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of text = [["a", "b"], ["c", "d"]]
    shrink dimension 2 of m by 1
    write m.dimensions
    write m[2][1]
end fn

check()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(success, "the uncapped run must succeed: {stderr}");

  // 2: the resize fails — all four source elements are still live;
  // 3: after a successful shrink, the `.dimensions` query fails — only the two
  // surviving elements remain (the removed ones were destructed).
  for (index, expected) in [(2u32, 5usize), (3, 3)] {
    let n = index.to_string();
    let (_stdout, stderr, success) =
      run_lale_with(code, &["run", "--no-color", "--alloc-fail-at", &n, "-"]);
    assert!(!success, "allocation {index} must fail: {stderr}");
    assert_eq!(
      heap_leak_count(&stderr),
      expected,
      "allocation {index} must leave exactly the live values: {stderr}"
    );
    if index == 2 {
      assert!(
        stderr.contains("allocation failed while resizing an array"),
        "the reallocation must be the failing site: {stderr}"
      );
    }
  }

  // The cap past the resize must succeed; the output's scalar formatting
  // allocations (LDP-0014) follow the resize, so scan for the first clean cap.
  let mut passed = false;
  for index in 4..=20 {
    let n = index.to_string();
    let (stdout, stderr, success) =
      run_lale_with(code, &["run", "--no-color", "--alloc-fail-at", &n, "-"]);
    if success {
      assert_eq!(stdout.trim(), "[2, 1]\nc", "stderr: {stderr}");
      assert_no_leak(&stderr);
      passed = true;
      break;
    }
  }
  assert!(passed, "the cap past the resize must succeed");
}

// ==================== IR ROUND-TRIP ====================

#[test]
fn grow_and_shrink_survive_the_ir_roundtrip() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of i32 = [[1, 2], [3, 4]]
    grow dimension 1 of m by [7, 8]
    write m
    grow dimension 2 of m by [9, 9, 9]
    write m
    shrink dimension 2 of m by 1
    shrink dimension 1 of m by 1
    write m
end fn

check()
"#;
  let (plain_stdout, plain_stderr, plain_success) = run_lale(code);
  assert!(plain_success, "plain run failed: {plain_stderr}");
  let (roundtrip_stdout, roundtrip_stderr, roundtrip_success) = run_lale_roundtrip(code);
  assert!(
    roundtrip_success,
    "roundtrip run failed: {roundtrip_stderr}"
  );
  assert_eq!(
    plain_stdout, roundtrip_stdout,
    "the IR round-trip changed the result"
  );
  assert_no_leak(&plain_stderr);
  assert_no_leak(&roundtrip_stderr);
}

// ==================== WHOLE-SUB-ARRAY ASSIGNMENT ====================

#[test]
fn whole_subarray_assignment_copies_moves_and_releases() {
  // `rows[1] = row` targets the stored inner descriptor: an lvalue RHS is
  // deep-copied, a literal or rvalue is moved, and the replaced inner array is
  // released (LDP-0003 §2.1.8, §8.1.2).
  let code = r#"
type Grid
    rows as array of array of i32
end type

fn check_copy() returns nothing
    var rows as array of array of i32 = [[1, 2], [3, 4]]
    var row as array of i32 = [9, 9]
    rows[1] = row
    write rows
    write row
end fn

fn check_literal() returns nothing
    var rows as array of array of i32 = [[1, 2], [3, 4]]
    rows[1] = [7, 8, 9]
    write rows
end fn

fn check_text() returns nothing
    var rows as array of array of text = [["a"], ["b"]]
    var row as array of text = ["x", "y"]
    rows[2] = row
    write rows
    rows[1] = ["c"]
    write rows
end fn

fn check_field() returns nothing
    var g as Grid = Grid([[1, 2], [3, 4]])
    var row as array of i32 = [5, 6, 7]
    g.rows[1] = row
    write g.rows
    g.rows[2] = [8]
    write g.rows
end fn

fn check_self() returns nothing
    var rows as array of array of i32 = [[1, 2], [3, 4]]
    rows[1] = rows[1]
    write rows
end fn

check_copy()
check_literal()
check_text()
check_field()
check_self()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[[9, 9], [3, 4]]\n[9, 9]\n[[7, 8, 9], [3, 4]]\n[[a], [x, y]]\n[[c], [x, y]]\n[[5, 6, 7], [3, 4]]\n[[5, 6, 7], [8]]\n[[1, 2], [3, 4]]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

/// §2.1.8: a statically zero fill has no element to fill, so it is a compile
/// error; a runtime zero remains a no-op (§8.2.1 D3).
#[test]
fn a_static_zero_fill_grow_is_a_compile_error() {
  for code in [
    "var xs as array of i32 = [1, 2]\ngrow xs by 0 elements filled with 0\n",
    "var m as 2D array of i32 = [[1, 2], [3, 4]]\ngrow dimension 1 of m by 0 elements filled with 0\n",
  ] {
    let (_stdout, stderr, success) = run_lale(code);
    assert!(!success, "expected a compile error for: {code}");
    assert!(
      stderr.contains("nothing to fill"),
      "expected the static-zero diagnostic, got: {stderr}"
    );
  }
}
