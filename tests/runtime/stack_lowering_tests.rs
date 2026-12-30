//! Count-never-changes stack lowering (LDP-0003 §6.1.3).
//!
//! A function-local dynamic array with a provably constant positive count whose
//! payload cannot escape the frame keeps its element buffer in a fixed frame
//! slot. The observable value is identical to the heap form; only the storage
//! changes. The lowering is best-effort, never a semantic promise: every missed
//! or de-optimised case keeps the heap payload, and the IR is the evidence.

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

/// The IR text of one function, from its `func @name` header to its closing
/// brace. A qualified name adds the parameter types or suite prefix, so the
/// match accepts `(`, `_`, or `:` after it.
fn function_ir(ir: &str, name: &str) -> String {
  let needle = format!("func @{name}");
  let start = match ir.match_indices(&needle).find(|(index, _)| {
    let rest = &ir[index + needle.len()..];
    rest.starts_with('(') || rest.starts_with('_') || rest.starts_with(':')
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

fn assert_no_leak(stderr: &str) {
  assert!(
    !stderr.contains("HEAP LEAK"),
    "unexpected heap leak:\n{stderr}"
  );
}

/// A lowered function must contain a frame slot named `stack_payload` and must
/// not call the heap allocator for its payload.
fn assert_lowered(body: &str, label: &str) {
  assert!(
    body.contains("stack_payload"),
    "{label}: expected a frame slot (stack_payload); got:\n{body}"
  );
  assert!(
    !body.contains("__lale_malloc_u64"),
    "{label}: a stack-lowered payload must not allocate on the heap; got:\n{body}"
  );
}

/// A de-optimised function must keep the heap payload: an allocation call and
/// no frame slot.
fn assert_heap(body: &str, label: &str) {
  assert!(
    !body.contains("stack_payload"),
    "{label}: expected the heap form, not a frame slot; got:\n{body}"
  );
  assert!(
    body.contains("__lale_malloc_u64"),
    "{label}: expected a heap payload allocation; got:\n{body}"
  );
}

/// A non-escaping literal local lowers: reads, element writes, `size of`, and
/// the observable output match the heap form; the IR shows a frame slot and no
/// `__lale_malloc_u64`. `--roundtrip` keeps both the lowered form and output.
#[test]
fn constant_literal_local_lowers_to_a_frame_slot() {
  let code = r#"
fn work() returns i32
    var a as array of i32 = [10, 20, 30]
    a[2] = 99
    write a
    write a.elements
    write size of a
    return a[2]
end fn

write work()
"#;
  for args in [
    &["run", "--no-color", "--print-ir", "-"][..],
    &["run", "--no-color", "--print-ir", "--roundtrip", "-"][..],
  ] {
    let (stdout, stderr, success) = run_lale_with_args(args, code);
    assert!(success, "program failed under {args:?}: {stderr}");
    assert_eq!(
      stdout.trim(),
      "[10, 99, 30]\n3\n12\n99",
      "stderr under {args:?}: {stderr}"
    );
    assert_no_leak(&stderr);
    let body = function_ir(&stderr, "work");
    assert!(!body.is_empty(), "work missing from IR:\n{stderr}");
    assert_lowered(&body, "literal local");
    assert!(
      body.contains("alloca [3 x i32]"),
      "the frame slot must hold 3 i32 elements:\n{body}"
    );
  }
}

/// A static fill (rank-1 `of N elements filled with v` and rank-N `of a by b`)
/// lowers the same way; the count comes from the extent clause.
#[test]
fn static_fill_local_lowers_to_a_frame_slot() {
  let code = r#"
fn filled() returns u64
    var f as array of i32 of 4 elements filled with 7
    write f
    write size of f
    return f.elements
end fn

fn grid() returns i32
    var g as 2D array of i32 of 2 by 2 elements filled with 5
    write g
    return g[2][2]
end fn

write filled()
write grid()
"#;
  let (stdout, stderr, success) =
    run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[7, 7, 7, 7]\n16\n4\n[[5, 5], [5, 5]]\n5",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);

  let filled = function_ir(&stderr, "filled");
  assert!(!filled.is_empty(), "filled missing from IR:\n{stderr}");
  assert_lowered(&filled, "rank-1 fill");
  assert!(
    filled.contains("alloca [4 x i32]"),
    "the rank-1 fill slot must hold 4 i32 elements:\n{filled}"
  );

  let grid = function_ir(&stderr, "grid");
  assert!(!grid.is_empty(), "grid missing from IR:\n{stderr}");
  assert_lowered(&grid, "rank-N fill");
  assert!(
    grid.contains("alloca [4 x i32]"),
    "the rank-N fill slot must hold 4 i32 elements:\n{grid}"
  );
}

/// A `.dimensions` binding has a constant count (the operand's rank) and lowers
/// to a frame slot, alongside the lowered matrix it reads from.
#[test]
fn dimensions_binding_lowers_to_a_frame_slot() {
  let code = r#"
fn check() returns u64
    var m as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]
    var d = m.dimensions
    write d
    write d.elements
    return d[2]
end fn

write check()
"#;
  let (stdout, stderr, success) =
    run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "[2, 3]\n2\n3", "stderr: {stderr}");
  assert_no_leak(&stderr);
  let body = function_ir(&stderr, "check");
  assert!(!body.is_empty(), "check missing from IR:\n{stderr}");
  assert_lowered(&body, "dimensions binding");
  assert!(
    body.contains("alloca [6 x i32]"),
    "the matrix slot must hold 6 i32 elements:\n{body}"
  );
  assert!(
    body.contains("alloca [2 x u64]"),
    "the dimensions slot must hold 2 u64 elements:\n{body}"
  );
}

/// Stack-lowered arrays with owning elements (text, structs with text, nested
/// arrays) destroy every owning element exactly once and leave no heap leak;
/// `--roundtrip` preserves the lowered form and the output.
#[test]
fn lowered_owning_elements_are_destroyed_once() {
  let code = r#"
type Item
    name as text
end type

fn check() returns u64
    var xs as array of Item = [Item("alpha"), Item("beta")]
    var ys as array of text of 2 elements filled with "hi"
    var rows as array of array of i32 = [[1, 2], [3, 4]]
    write xs[2].name
    write ys[2]
    write rows[2][1]
    return xs.elements
end fn

write check()
"#;
  for args in [
    &["run", "--no-color", "--print-ir", "-"][..],
    &["run", "--no-color", "--print-ir", "--roundtrip", "-"][..],
  ] {
    let (stdout, stderr, success) = run_lale_with_args(args, code);
    assert!(success, "program failed under {args:?}: {stderr}");
    assert_eq!(
      stdout.trim(),
      "beta\nhi\n3\n2",
      "stderr under {args:?}: {stderr}"
    );
    assert_no_leak(&stderr);
    let body = function_ir(&stderr, "check");
    assert!(!body.is_empty(), "check missing from IR:\n{stderr}");
    assert!(
      body.contains("alloca [2 x %Item]"),
      "the struct literal must lower its outer slot:\n{body}"
    );
    assert!(
      body.contains("alloca [2 x %text]"),
      "the text fill must lower its slot:\n{body}"
    );
    assert!(
      body.contains("alloca [2 x array<i32>]"),
      "the jagged literal must lower its outer descriptor slot:\n{body}"
    );
  }
}

/// One fixture per de-optimisation route. Each must keep the heap payload: a
/// missed escape route would let a frame buffer outlive its storage, so the
/// escape scan fails closed.
#[test]
fn deoptimisation_routes_keep_the_heap() {
  let cases: &[(&str, &str, &str, &str)] = &[
    (
      "grow",
      r#"
fn work() returns u64
    var a as array of i32 = [1, 2, 3]
    grow a by [4]
    return a.elements
end fn

write work()
"#,
      "work",
      "4",
    ),
    (
      "shrink",
      r#"
fn work() returns u64
    var a as array of i32 = [1, 2, 3]
    shrink a by 1
    return a.elements
end fn

write work()
"#,
      "work",
      "2",
    ),
    (
      "reassignment",
      r#"
fn work() returns i32
    var a as array of i32 = [1, 2, 3]
    a = [4, 5]
    return a[2]
end fn

write work()
"#,
      "work",
      "5",
    ),
    (
      "runtime fill count",
      r#"
fn work(n as u64) returns u64
    var a as array of i32 of n elements filled with 1
    return a.elements
end fn

write work(3 as u64)
"#,
      "work",
      "3",
    ),
    (
      ".ptr read",
      r#"
fn work() returns i32
    var a as array of i32 = [1, 2, 3]
    var first as i32 = unsafe value at a.ptr unsafe bitcast
    return first
end fn

write work()
"#,
      "work",
      "1",
    ),
    (
      "pointer to",
      r#"
fn work() returns u64
    var a as array of i32 = [1, 2, 3]
    var p as pointer = pointer to a
    write a[1]
    return a.elements
end fn

write work()
"#,
      "work",
      "1\n3",
    ),
    (
      "ref to",
      r#"
fn work() returns i32
    var a as array of i32 = [1, 2, 3]
    var r as ref of array of i32 = ref to a
    return r[1]
end fn

write work()
"#,
      "work",
      "1",
    ),
    (
      "ref argument",
      r#"
fn set_first(xs as ref of array of i32) returns nothing
    xs[1] = 9 as i32
end fn

fn work() returns i32
    var a as array of i32 = [1, 2, 3]
    set_first(ref to a)
    return a[1]
end fn

write work()
"#,
      "work",
      "9",
    ),
    (
      "inline field assignment",
      r#"
type Grid
    values as inline array of i32 of 3 elements
end type

fn work() returns i32
    var a as array of i32 = [1, 2, 3]
    var g as Grid = Grid([0, 0, 0])
    g.values = a
    return g.values[2]
end fn

write work()
"#,
      "work",
      "2",
    ),
    (
      "return",
      r#"
fn build() returns array of i32
    var a as array of i32 = [1, 2, 3]
    return a
end fn

fn use_built() returns u64
    var b as array of i32 = build()
    return b.elements
end fn

write use_built()
"#,
      "build",
      "3",
    ),
    (
      "loop-body declaration",
      r#"
fn work() returns nothing
    loop var i as i32 from 1 to 2
        var a as array of i32 = [1, 2, 3]
        write a.elements
    end loop
end fn

work()
"#,
      "work",
      "3\n3",
    ),
    (
      "global store",
      r#"
var shared as array of i32 = [0, 0]

fn replace() returns nothing
    var a as array of i32 = [1, 2, 3]
    shared = a
end fn

replace()
write shared[3]
"#,
      "replace",
      "3",
    ),
    (
      "suite store",
      r#"
test suite S
    var shared as array of i32 = [0, 0]

    fn replace() returns nothing
        var a as array of i32 = [1, 2, 3]
        shared = a
    end fn

    test case run
        replace()
        assert shared[3] == 3
    end test case
end test suite
"#,
      "S::replace",
      "",
    ),
  ];

  for (label, code, function, expected_stdout) in cases {
    let (stdout, stderr, success) =
      run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
    assert!(success, "{label}: program failed:\n{stderr}");
    assert_eq!(
      stdout.trim(),
      *expected_stdout,
      "{label}: stderr:\n{stderr}"
    );
    assert_no_leak(&stderr);
    let body = function_ir(&stderr, function);
    assert!(
      !body.is_empty(),
      "{label}: function '{function}' missing from IR:\n{stderr}"
    );
    assert_heap(&body, label);
  }
}

/// A copy from another array keeps the heap payload in this increment: the
/// source may still be lowered, while the copy emits a deep-copy instruction
/// and a heap allocation (LDP-0003 §6.1.3).
#[test]
fn copy_binding_keeps_the_heap() {
  let code = r#"
fn work() returns u64
    var a as array of text = ["a", "b"]
    var b as array of text = a
    write a[1]
    return b.elements
end fn

write work()
"#;
  let (stdout, stderr, success) =
    run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "a\n2", "stderr: {stderr}");
  assert_no_leak(&stderr);
  let body = function_ir(&stderr, "work");
  assert!(!body.is_empty(), "work missing from IR:\n{stderr}");
  assert!(
    body.contains("stack_payload"),
    "the source array should still be lowered:\n{body}"
  );
  assert!(
    body.contains("dyncopy"),
    "the copy must emit the deep-copy loop for owning elements:\n{body}"
  );
  assert!(
    body.contains("__lale_malloc_u64"),
    "the copy payload must be heap-allocated:\n{body}"
  );
}

/// Passing a lowered local by value copies it for the callee, so the callee
/// never sees the frame slot: the caller stays lowered (LDP-0003 §3.1.2).
#[test]
fn by_value_argument_copies_without_escaping() {
  let code = r#"
fn total(copy xs as array of i32) returns u64
    return xs.elements
end fn

fn work() returns u64
    var a as array of i32 = [1, 2, 3]
    return total(a)
end fn

write work()
"#;
  let (stdout, stderr, success) =
    run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "3", "stderr: {stderr}");
  assert_no_leak(&stderr);
  let body = function_ir(&stderr, "work");
  assert!(!body.is_empty(), "work missing from IR:\n{stderr}");
  assert_lowered(&body, "by-value argument");
}

/// The stack-lowered payload adds no step to the heap allocation count: a
/// literal with no owning elements makes no capped allocation at all, and a
/// fill of two owning elements has exactly two copy allocations (no payload
/// step).
#[test]
fn lowered_payload_adds_no_allocation_step() {
  let literal_code = r#"
fn check() returns nothing
    var a as array of i32 = [1, 2, 3]
    write a.elements
end fn

check()
"#;
  // Allocation 2 fails: the only capped allocation before it is the scalar
  // output formatting of `a.elements` (LDP-0014), not the lowered payload.
  let (stdout, stderr, success) = run_lale_with_args(
    &["run", "--no-color", "--alloc-fail-at", "2", "-"],
    literal_code,
  );
  assert!(
    success,
    "a stack-lowered literal makes no capped heap allocation beyond output formatting: {stderr}"
  );
  assert_eq!(stdout.trim(), "3");
  assert_no_leak(&stderr);

  let fill_code = r#"
fn check() returns nothing
    var a as array of text of 2 elements filled with "hi"
    write a[1]
end fn

check()
"#;
  for (index, should_fail) in [("1", true), ("2", true), ("3", false)] {
    let (stdout, stderr, success) = run_lale_with_args(
      &["run", "--no-color", "--alloc-fail-at", index, "-"],
      fill_code,
    );
    assert_eq!(
      !success, should_fail,
      "allocation {index}: expected failure={should_fail}; stderr:\n{stderr}"
    );
    if success {
      assert_eq!(stdout.trim(), "hi");
      assert_no_leak(&stderr);
    }
  }
}
