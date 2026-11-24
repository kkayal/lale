//! Dynamic-array struct fields (`type` fields of array type, LDP-0003 Phase 4b-1).
//!
//! A non-`inline` array field is an owning descriptor inside the aggregate. The
//! struct's own lifecycle constructs, reads, writes, copies, and destroys it;
//! `inline array of T of N elements` stays the separate fixed `[N x T]` form.
//!
//! A struct's fields are laid out at their ABI offsets and an ordinary
//! struct-typed field is flattened recursively, so a nested field path is also a
//! real address. Enum slots keep their payload fields whole (T-044). These tests
//! check the observable behaviour (element reads/writes, references, copies, the
//! leak detector).
//! particular instruction sequence.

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
    "the struct's array field must be destroyed without leaking: {stderr}"
  );
}

// ==================== CONSTRUCTION, READS, AND DESTRUCTION ====================

/// A struct field of `array of i32` is constructed from a literal, indexed,
/// measured, and rendered, and its payload is released at frame exit.
#[test]
fn construction_reads_indexing_and_destruction() {
  let code = r#"
type Bag
    items as array of i32
    label as u8
end type

fn check() returns nothing
    var b as Bag = Bag([1, 2, 3], 7 as u8)
    write "{b.items[1]} {b.items[3]} {b.label}"
    write b.items.elements
    write b.items
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1 3 7\n3\n[1, 2, 3]", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// Element writes and whole-field reassignment both reach the field's payload;
/// the previous payload is released on reassignment.
#[test]
fn element_write_and_whole_field_reassignment() {
  let code = r#"
type Bag
    items as array of i32
end type

fn check() returns nothing
    var b as Bag = Bag([1, 2, 3])
    b.items[1] = 10 as i32
    write b.items[1]
    b.items = [20, 21]
    write "{b.items[1]} {b.items[2]} {b.items.elements}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "10\n20 21 2", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// A struct copy owns an independent payload: mutating the copy's element does
/// not change the original (LDP-0003 §3.1.1).
#[test]
fn struct_copy_has_an_independent_array_field() {
  let code = r#"
type Bag
    items as array of i32
end type

fn check() returns nothing
    var b as Bag = Bag([1, 2, 3])
    var c as Bag = b
    c.items[1] = 99 as i32
    write "{b.items[1]} {c.items[1]}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1 99", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// `ref to b.items` points at a descriptor copy that reads and writes the
/// field's payload without owning it.
#[test]
fn ref_to_a_field_reads_and_writes_the_origin() {
  let code = r#"
type Bag
    items as array of i32
end type

fn check() returns nothing
    var b as Bag = Bag([1, 2, 3])
    var r as ref of array of i32 = ref to b.items
    write r[2]
    r[3] = 42 as i32
    write b.items[3]
    write r.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "2\n42\n3", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

// ==================== OWNING ELEMENT TYPES AND ROUND-TRIP ====================

/// A struct with `array of text` copies and destroys every element payload, and
/// the IR with an `array<text>` struct field survives a round-trip.
#[test]
fn array_of_text_field_is_leak_free_and_round_trips() {
  let code = r#"
type Words
    items as array of text
end type

fn check() returns nothing
    var w as Words = Words(["alpha", "beta"])
    write w.items[2]
    var c as Words = w
    c.items[1] = "gamma"
    write "{w.items[1]} {c.items[1]}"
end fn

check()
"#;
  let plain = run_lale(code);
  assert!(plain.2, "plain run failed: {}", plain.1);
  assert_eq!(plain.0.trim(), "beta\nalpha gamma", "stderr: {}", plain.1);
  assert_no_leak(&plain.1);

  let roundtrip = run_lale_roundtrip(code);
  assert!(roundtrip.2, "roundtrip run failed: {}", roundtrip.1);
  assert_eq!(roundtrip.0, plain.0, "round-trip output must match");
  assert_no_leak(&roundtrip.1);
}

// ==================== PARAMETERS, RETURNS, AND NESTING ====================

/// A struct with an array field passes by value (an independent deep copy) and
/// returns by moving a local's payload to the caller.
#[test]
fn struct_with_array_field_passes_and_returns_by_value() {
  let code = r#"
type Bag
    items as array of i32
    label as u8
end type

fn make() returns Bag
    var b as Bag = Bag([4, 5, 6], 9 as u8)
    return b
end fn

fn take(b as Bag) returns i32
    return b.items[2]
end fn

fn check() returns nothing
    var a as Bag = make()
    write "{a.items[1]} {a.items[3]} {a.label}"
    write take(a)
    write a.items[2]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "4 6 9\n5\n5", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// A field of a nested struct is read through the aggregate value; the nested
/// descriptor lives inside its container, not at a separate address.
#[test]
fn nested_struct_field_array_reads() {
  let code = r#"
type Inner
    items as array of i32
end type

type Outer
    inner as Inner
end type

fn check() returns nothing
    var o as Outer = Outer(Inner([1, 2, 3]))
    write "{o.inner.items[1]} {o.inner.items[3]}"
    var r as ref of array of i32 = ref to o.inner.items
    write r[2]
    write o.inner.items.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1 3\n2\n3", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// A nested field path is rebuilt from the root value: element writes reach the
/// field's payload, and whole-field writes rebuild every ancestor (LDP-0003
/// §2.1.8). A nested `inline` field and a nested `text` field are covered too.
#[test]
fn nested_struct_field_array_writes() {
  let code = r#"
type Inner
    items as array of i32
    values as inline array of i32 of 2 elements
    label as text
end type

type Outer
    inner as Inner
end type

fn check() returns nothing
    var o as Outer = Outer(Inner([1, 2], [7, 8], "a"))
    o.inner.items[1] = 9 as i32
    write o.inner.items[1]
    o.inner.items = [4, 5, 6]
    write "{o.inner.items[3]} {o.inner.items.elements}"
    o.inner.values[2] = 42 as i32
    write "{o.inner.values[1]} {o.inner.values[2]}"
    o.inner.label = "b"
    write o.inner.label
    o.inner.items = o.inner.items
    write o.inner.items[1]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "9\n6 3\n7 42\nb\n4", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// An `inline` array at depth three is written through the same value rebuild:
/// the element write must not clobber the containing aggregate entry.
#[test]
fn inline_array_field_at_depth_three_writes() {
  let code = r#"
type Leaf
    values as inline array of i32 of 3 elements
end type

type Middle
    leaf as Leaf
end type

type Root
    middle as Middle
end type

fn check() returns nothing
    var r as Root = Root(Middle(Leaf([1, 2, 3])))
    write r.middle.leaf.values[2]
    r.middle.leaf.values[2] = 20 as i32
    write "{r.middle.leaf.values[2]} {r.middle.leaf.values[3]}"
    write r.middle.leaf.values.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "2\n20 3\n3", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// `grow` and `shrink` on a nested field must commit the new descriptor into
/// the container; a slot copy would leave the struct holding the old one
/// (LDP-0003 §2.1.8).
#[test]
fn nested_struct_field_array_resize() {
  let code = r#"
type Inner
    items as array of i32
end type

type Outer
    inner as Inner
end type

fn check() returns nothing
    var o as Outer = Outer(Inner([1, 2]))
    grow o.inner.items by 2 elements filled with 5
    write "{o.inner.items.elements} {o.inner.items[4]}"
    shrink o.inner.items by 1
    write "{o.inner.items.elements} {o.inner.items[3]}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "4 5\n3 5", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// A `ref` to an `inline` field nested in a struct-typed field addresses the
/// field's own bytes, so writes through it reach the origin (§3.2.3). Both the
/// explicit `ref to` form and the implicit reference an inline read produces are
/// covered.
#[test]
fn ref_to_a_nested_inline_field_writes_the_origin() {
  let code = r#"
type Inner
    values as inline array of i32 of 2 elements
end type

type Outer
    inner as Inner
end type

fn check() returns nothing
    var o as Outer = Outer(Inner([7, 8]))
    var r as ref of array of i32 = ref to o.inner.values
    write r[1]
    r[2] = 42 as i32
    write o.inner.values[2]
    r[1] = 99 as i32
    write o.inner.values[1]

    var implicit as ref of array of i32 = o.inner.values
    implicit[2] = 55 as i32
    write o.inner.values[2]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "7\n42\n99\n55", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// An optional array field is absent or owns one descriptor; `value of` reads a
/// present payload and `nothing` clears it.
#[test]
fn optional_array_field_takes_a_literal_and_nothing() {
  let code = r#"
type Holder
    maybe as array of i32?
end type

fn check() returns nothing
    var h as Holder = Holder([3, 4])
    when h.maybe has value
        var xs as array of i32 = value of h.maybe
        write "{xs.elements} {xs[2]}"
    end when
    h.maybe = [7, 8, 9]
    when h.maybe has value
        var ys as array of i32 = value of h.maybe
        write "{ys.elements} {ys[3]}"
    end when
    h.maybe = nothing
    when h.maybe has no value
        write "none"
    end when
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "2 4\n3 9\nnone", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// A global struct with an array field is initialised at module load and its
/// payload is released at program exit.
#[test]
fn global_struct_with_array_field() {
  let code = r#"
type Bag
    items as array of i32
    label as u8
end type

var g as Bag = Bag([1, 2, 3], 4 as u8)
write "{g.items[2]} {g.label}"
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "2 4", "stderr: {stderr}");
  assert_no_leak(&stderr);
}
