//! Static folding of global dynamic-array initialisers (LDP-0003 Phase 3b).
//!
//! A module-level array must initialise to a compile-time constant (§2.1.6), and
//! that constant folds into **static storage**: the descriptor and every payload
//! — including the bytes of any `text` element — are laid out before the program
//! starts, so module load performs no runtime allocation. Because the buffers are
//! static, the destructive paths (scope exit, a moved copy, the program-exit
//! sweep) treat them as non-owning.
//!
//! "No runtime allocation" is asserted on the generated IR: a folded global
//! carries a literal initialiser, and the entry point `@main` contains no
//! `__lale_malloc_u64` call. A heap construction would show up there as one
//! allocation per payload.

use std::io::Write;
use std::process::{Command, Stdio};

/// Run a Lale program through the interpreter binary with extra arguments,
/// returning `(stdout, stderr, success)`. The printed IR goes to stderr.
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

/// Run a Lale program, returning `(stdout, stderr, success)`.
fn run_lale(code: &str) -> (String, String, bool) {
  run_lale_with_args(&["run", "--no-color", "-"], code)
}

/// The IR text of one function, from its `func @name` header to its closing
/// brace.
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

/// The declaration line of a global, including its initialiser.
fn global_line<'a>(ir: &'a str, name: &str) -> Option<&'a str> {
  let needle = format!("@{name}: ");
  ir.lines().find(|line| line.contains(&needle))
}

/// A global `array of text` literal is folded to static storage: the descriptor
/// and the element bytes are part of the module, so the entry point allocates
/// nothing (LDP-0003 §2.1.6, exit criterion 1).
#[test]
fn global_text_array_folds_without_runtime_allocation() {
  let code = r#"
var xs as array of text = ["alice", "bob"]

fn check() returns nothing
    write xs.elements
    write "{xs[1]} {xs[2]}"
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "2\nalice bob");
  let global = global_line(&ir, "xs").unwrap_or_default();
  assert!(
    global.contains("array<%text>") && global.contains("[\"alice\", \"bob\"]"),
    "the global must carry its literal initialiser, got: {global}"
  );
  let main = function_ir(&ir, "main");
  assert!(!main.is_empty(), "the entry point should be in the IR");
  assert!(
    !main.contains("__lale_malloc_u64"),
    "module load must not allocate; entry point was:\n{main}"
  );
  assert!(
    !ir.contains("HEAP LEAK"),
    "a static payload owns no heap buffer, got: {ir}"
  );
}

/// A folded global that is moved into a local, mutated, and destroyed keeps its
/// static payload: the copy is heap-owned and the global stays readable
/// (exit criterion 2).
#[test]
fn folded_global_survives_a_move_and_a_copy() {
  let code = r#"
var names as array of text = ["alice", "bob"]

fn copy_of_global() returns array of text
    return names
end fn

fn check() returns nothing
    // Binding a place deep-copies it: the local owns a heap copy.
    var local as array of text = names
    local[1] = "CHANGED"
    write "{local[1]} {names[1]}"

    // Returning a global materialises a heap copy, never moving the global.
    var back as array of text = copy_of_global()
    back[2] = "BOB"
    write "{back[2]} {names[2]}"

    write names
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "CHANGED alice\nBOB bob\n[alice, bob]");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the static payload must never be freed, and the copies freed once: {stderr}"
  );
}

/// Scalars, floats, and a rectangular block fold too, each keeping the element
/// type's own rendering.
#[test]
fn folded_scalar_and_rectangular_globals_read_back() {
  let code = r#"
var nums as array of i32 = [10, 20, 30]
var reals as array of f64 = [1.5, 2.5]
var grid as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]
var flags as array of bool = [true, false]
var chars as array of char = ['a', 'b']
var empty as array of text = []

fn check() returns nothing
    write nums[2]
    write reals[2]
    write grid.elements
    write "{grid[2][3]}"
    write flags[2]
    write "{chars[1]}"
    write empty.elements
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "20\n2.5\n6\n6\nfalse\n97\n0");
  for (name, expected) in [
    ("nums", "[10, 20, 30]"),
    ("reals", "[1.5, 2.5]"),
    ("grid", "[[1, 2, 3], [4, 5, 6]]"),
    ("flags", "[true, false]"),
    ("chars", "[97u, 98u]"),
    ("empty", "[]"),
  ] {
    let line = global_line(&ir, name).unwrap_or_default();
    assert!(
      line.contains(expected),
      "global '{name}' must fold to '{expected}', got: {line}"
    );
  }
  let main = function_ir(&ir, "main");
  assert!(
    !main.contains("__lale_malloc_u64"),
    "module load must not allocate; entry point was:\n{main}"
  );
}

/// An element type that owns heap data folds completely: the struct's `text`
/// field, including a nested struct's, lands in static storage.
#[test]
fn folded_struct_elements_keep_their_text() {
  let code = r#"
type Address
    street as text
    number as i32
end type

type Resident
    name as text
    home as Address
end type

var residents as array of Resident = [
    Resident("ann", Address("Main", 7)),
    Resident("bob", Address("Elm", 9))
]

fn check() returns nothing
    write "{residents[1].name} {residents[1].home.street} {residents[1].home.number}"
    write "{residents[2].name} {residents[2].home.street}"
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "ann Main 7\nbob Elm");
  let global = global_line(&ir, "residents").unwrap_or_default();
  assert!(
    global.contains("name: \"ann\"") && global.contains("street: \"Main\""),
    "the element text must be part of the folded constant, got: {global}"
  );
  assert!(
    !ir.contains("HEAP LEAK"),
    "folded text bytes are static, got: {ir}"
  );
}

/// A fill literal with a constant count and value folds to a static payload.
#[test]
fn folded_fill_literal_is_static() {
  let code = r#"
var filled as array of text of 3 elements filled with "z"

fn check() returns nothing
    write filled.elements
    write filled
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "3\n[z, z, z]");
  let global = global_line(&ir, "filled").unwrap_or_default();
  assert!(
    global.contains("[\"z\", \"z\", \"z\"]"),
    "the fill must fold to a literal list, got: {global}"
  );
}

/// A module-level array must initialise to a compile-time constant, so a call
/// in the initialiser is rejected (LDP-0003 §2.1.6).
#[test]
fn non_constant_global_array_initialiser_is_rejected() {
  let code = r#"
fn make() returns i32
    return 5
end fn

var nums as array of i32 = [make(), 2]
"#;
  let (stdout, stderr, success) = run_lale_with_args(&["run", "--no-color", "-"], code);
  assert!(
    !success,
    "a non-constant global array initialiser must be rejected; stdout: {stdout}"
  );
  assert!(
    stderr.contains("needs a compile-time constant initialiser"),
    "expected the §2.1.6 diagnostic, got: {stderr}"
  );
}

/// The whole value may be non-constant even when no literal is involved: a
/// call-producing initialiser is rejected and the diagnostic names it.
#[test]
fn non_constant_whole_array_global_is_rejected() {
  let code = r#"
fn make() returns array of i32
    return [1, 2]
end fn

var nums as array of i32 = make()
"#;
  let (stdout, stderr, success) = run_lale_with_args(&["run", "--no-color", "-"], code);
  assert!(
    !success,
    "a call-producing global array initialiser must be rejected; stdout: {stdout}"
  );
  assert!(
    stderr.contains("needs a compile-time constant initialiser") && stderr.contains("'make()'"),
    "expected the §2.1.6 diagnostic naming the call, got: {stderr}"
  );
}

/// The rule is recursive: one non-constant element inside an otherwise literal
/// array is enough to reject the declaration.
#[test]
fn non_constant_nested_element_global_is_rejected() {
  let code = r#"
fn make() returns i32
    return 5
end fn

var grid as 2D array of i32 = [[1, 2], [make(), 4]]
"#;
  let (stdout, stderr, success) = run_lale_with_args(&["run", "--no-color", "-"], code);
  assert!(
    !success,
    "a nested runtime element must reject the declaration; stdout: {stdout}"
  );
  assert!(
    stderr.contains("part of the array initialiser"),
    "expected the §2.1.6 diagnostic, got: {stderr}"
  );
}

/// §2.1.6 applies to the scalar family too: a call-producing initialiser is
/// rejected for a scalar and for `text`, and each diagnostic names its subject.
#[test]
fn non_constant_scalar_globals_are_rejected() {
  let code = r#"
fn make() returns i32
    return 5
end fn

fn make_text() returns text
    return "x"
end fn

var x as i32 = make()
var t as text = make_text()
"#;
  let (stdout, stderr, success) = run_lale_with_args(&["run", "--no-color", "-"], code);
  assert!(
    !success,
    "non-constant scalar globals must be rejected; stdout: {stdout}"
  );
  assert!(
    stderr.contains("'make()'") && stderr.contains("'make_text()'"),
    "each rejected initialiser must be named, got: {stderr}"
  );
}

/// Foldable scalar, `text`, and optional-scalar initialisers stay accepted.
#[test]
fn constant_scalar_globals_are_accepted() {
  let code = r#"
var a as i32 = 2 + 3
var b as bool = true
var c as bool = true and not false
var t as text = "x"
var o as i32? = nothing

fn check() returns nothing
    write a
    write b
    write c
    write t
    when o has no value
        write "none"
    end when
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "5\ntrue\ntrue\nx\nnone", "stderr: {stderr}");
}

/// Zero-product declarations are compile-time constants too: an empty literal
/// folds, and a shape-only declaration emits a null-`ptr` descriptor with no
/// payload (§2.1.6, §2.1.11).
#[test]
fn zero_product_global_declarations_are_accepted() {
  let code = r#"
var empty as array of i32 = []
var grid as 2D array of i32 of 3 by 0 elements

fn check() returns nothing
    write empty.elements
    write grid.dimensions[1]
    write grid.dimensions[2]
    write grid.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "0\n3\n0\n0", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "a zero-product global owns no payload, got: {stderr}"
  );
}

/// A folded global is part of the module text, so `--roundtrip` re-materialises
/// the same static value.
#[test]
fn folded_global_survives_ir_roundtrip() {
  let code = r#"
var names as array of text = ["alice", "bob"]
var grid as 2D array of i32 = [[1, 2], [3, 4]]

fn check() returns nothing
    write "{names[1]} {names[2]}"
    write grid[2][1]
end fn

check()
"#;
  let (stdout, stderr, success) =
    run_lale_with_args(&["run", "--no-color", "--roundtrip", "-"], code);
  assert!(success, "round-trip run failed: {stderr}");
  assert_eq!(stdout.trim(), "alice bob\n3");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the re-materialised payload is still static, got: {stderr}"
  );
}
