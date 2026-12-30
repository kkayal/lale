//! Ownership stress suite for nested owning values.
//!
//! The existing suites cover each rule in isolation. This file combines them:
//! arrays of structs that own `text` or nested arrays, optional owning fields,
//! enum payloads that own an array, repeated `grow` / `shrink`, and a nested
//! copy under an allocation cap. Every run is checked with the interpreter's
//! leak detector, so a missing recursive destructor or a shallow copy shows up
//! as `HEAP LEAK` rather than as a passing output comparison.
//!
//! The cases that were blocked by [T-054] and [T-055] are active now that
//! review decision D5 is implemented.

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

/// Sweep `--alloc-fail-at` over every heap allocation the program makes and
/// check that each failure releases the buffer it was building. The residual of
/// a failed copy must not grow as more of the copy completes; a failed literal
/// must leave nothing outstanding at all.
fn assert_allocation_failures_are_clean(code: &str, max: u64) {
  let (_, stderr, success) = run_lale(code);
  assert!(success, "the uncapped run must succeed: {stderr}");

  let mut copy_baseline: Option<usize> = None;
  for index in 1..=max {
    let n = index.to_string();
    let (_, stderr, success) =
      run_lale_with_args(&["run", "--no-color", "--alloc-fail-at", &n, "-"], code);
    if success {
      assert!(
        copy_baseline.is_some(),
        "the sweep of {max} allocations never reached a copy allocation: {stderr}"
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

/// An array of structs whose field is `text`: every element's buffer is released
/// exactly once, including the ones the array literal copied in.
#[test]
fn array_of_structs_with_text_destroys_every_element() {
  let code = r#"
type Item
    name as text
end type

fn check() returns nothing
    var xs as array of Item = [Item("a"), Item("b"), Item("c")]
    write xs.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "3", "stderr: {stderr}");
  assert_eq!(
    heap_leak_count(&stderr),
    0,
    "every element's text buffer must be released: {stderr}"
  );
}

/// An array of structs whose field is an array: the array assignment is a deep
/// copy, and replacing one element leaves the other array untouched.
#[test]
fn array_of_structs_with_arrays_deep_copy_independently() {
  let code = r#"
type Row
    values as array of i32
end type

fn check() returns nothing
    var a as array of Row = [Row([1, 2])]
    var b as array of Row = a
    b[1] = Row([9, 9])
    write a[1].values[1]
    write b[1].values[1]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1\n9", "stderr: {stderr}");
  assert_eq!(
    heap_leak_count(&stderr),
    0,
    "the replaced element's old row must be released: {stderr}"
  );
}

/// An optional owning field: clearing it destroys the payload, and the struct's
/// own destruction does not free it a second time.
#[test]
fn optional_array_field_can_be_cleared_without_leaking() {
  let code = r#"
type Box
    items as array of i32?
end type

fn check() returns nothing
    var b as Box = Box([1, 2, 3])
    b.items = nothing
    write b.items has no value
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "true", "stderr: {stderr}");
  assert_eq!(
    heap_leak_count(&stderr),
    0,
    "clearing the optional must release its array payload: {stderr}"
  );
}

/// An enum payload that is a struct owning an array: destruction recurses into
/// the payload exactly once.
#[test]
fn enum_payload_struct_with_an_array_is_destroyed() {
  let code = r#"
type Payload
    items as array of i32
end type

enum E
    Full(Payload)
    Empty
end enum

fn check() returns nothing
    var e as E = Full(Payload([1, 2, 3]))
    write 1 as i32
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1", "stderr: {stderr}");
  assert_eq!(
    heap_leak_count(&stderr),
    0,
    "the payload's array buffer must be released with the enum: {stderr}"
  );
}

/// Repeated rank-1 growth and shrinkage keeps one live payload and releases the
/// buffers it replaces.
#[test]
fn repeated_grow_and_shrink_leave_no_leaks() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    grow xs by [4, 5]
    shrink xs by 2
    grow xs by [6]
    write xs.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "4", "stderr: {stderr}");
  assert_eq!(
    heap_leak_count(&stderr),
    0,
    "every replaced payload must be released: {stderr}"
  );
}

/// A copy of an array of structs owning arrays is cap-testable at every
/// allocation: a partial copy releases what it built.
#[test]
fn a_failed_nested_copy_releases_what_it_built() {
  let code = r#"
type Row
    values as array of i32
end type

fn check() returns nothing
    var source as array of Row = [Row([1, 2, 3])]
    var copy as array of Row = source
    write copy[1].values[2]
end fn

check()
"#;
  assert_allocation_failures_are_clean(code, 20);
}

/// Review matrix: an enum payload struct with two `text` fields must release
/// both buffers (T-054, §8.2.1 D5).
#[test]
fn enum_payload_struct_with_two_text_fields_releases_both() {
  let code = r#"
type Payload
    first as text
    second as text
end type

enum E
    Full(Payload)
    Empty
end enum

fn check() returns nothing
    var e as E = Full(Payload("a", "b"))
    write 1 as i32
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1", "stderr: {stderr}");
  assert_eq!(
    heap_leak_count(&stderr),
    0,
    "both text buffers must be released with the enum: {stderr}"
  );
}

/// Review matrix: assigning a stored `text` to a struct field deep-copies it and
/// releases the overwritten field (T-055, §8.2.1 D5).
#[test]
fn struct_field_assignment_from_a_stored_text_is_a_copy() {
  let code = r#"
type Person
    name as text
end type

fn check() returns nothing
    var p as Person = Person("Bob")
    var s as text = "Alice"
    p.name = s
    write s
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "Alice", "stderr: {stderr}");
  assert_eq!(
    heap_leak_count(&stderr),
    0,
    "the overwritten field must be released and the source left owned: {stderr}"
  );
}

/// An enum variant with two direct `text` fields releases both (T-054).
#[test]
fn enum_variant_with_two_text_fields_releases_both() {
  let code = r#"
enum E
    Pair(text, text)
    Empty
end enum

fn check() returns nothing
    var e as E = Pair("a", "b")
    write 1 as i32
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1", "stderr: {stderr}");
  assert_eq!(
    heap_leak_count(&stderr),
    0,
    "both direct text buffers must be released: {stderr}"
  );
}

/// A payload field that follows a multiword payload starts at a later slot
/// word: the destructor must free the text after the `i64`, not the second
/// word of the first text (T-044, T-054).
#[test]
fn enum_variant_with_text_after_a_scalar_releases_both_texts() {
  let code = r#"
enum E
    Triple(text, i64, text)
    Empty
end enum

fn check() returns nothing
    var e as E = Triple("a", 7 as i64, "bc")
    write 1 as i32
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1", "stderr: {stderr}");
  assert_eq!(
    heap_leak_count(&stderr),
    0,
    "both text buffers must be released, including the one after the scalar: {stderr}"
  );
}

/// A nested struct-field assignment copies the stored value and releases the
/// overwritten field (T-055).
#[test]
fn nested_struct_field_assignment_copies_and_releases() {
  let code = r#"
type Inner
    name as text
end type

type Outer
    inner as Inner
end type

fn check() returns nothing
    var o as Outer = Outer(Inner("Bob"))
    var s as text = "Alice"
    o.inner.name = s
    write s
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "Alice", "stderr: {stderr}");
  assert_eq!(
    heap_leak_count(&stderr),
    0,
    "the nested field must be copied and the old value released: {stderr}"
  );
}

/// A `text` payload of an enum nested inside another enum is freed at scope
/// exit (T-060).
#[test]
fn nested_enum_text_payload_releases_at_scope_exit() {
  let code = r#"
enum Inner
    Empty
    Tag(text)
end enum

enum Outer
    None
    Wrap(Inner)
end enum

fn check() returns nothing
    var o as Outer = Wrap(Inner.Tag("hello"))
    write "done"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "done", "stderr: {stderr}");
  assert_eq!(
    heap_leak_count(&stderr),
    0,
    "the nested enum's text buffer must be released: {stderr}"
  );
}

/// Nested variants carrying different numbers of `text` fields release every
/// buffer exactly once (T-060).
#[test]
fn nested_enum_variants_with_different_text_counts_release_all() {
  let code = r#"
enum Inner
    Empty
    One(text)
    Two(text, text)
end enum

enum Outer
    None
    Wrap(Inner)
end enum

fn check() returns nothing
    var a as Outer = Wrap(Inner.One("a"))
    var b as Outer = Wrap(Inner.Two("b", "c"))
    var c as Outer = Wrap(Inner.Empty)
    write "ok"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "ok", "stderr: {stderr}");
  assert_eq!(
    heap_leak_count(&stderr),
    0,
    "every text buffer in every variant must be released once: {stderr}"
  );
}

/// A nested enum with no `text` variant keeps the null-slot path a no-op
/// (T-060).
#[test]
fn nested_enum_without_text_is_a_noop() {
  let code = r#"
enum Inner
    Empty
    Count(i32)
end enum

enum Outer
    None
    Wrap(Inner)
end enum

fn check() returns nothing
    var o as Outer = Wrap(Inner.Count(7))
    write "ok"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "ok", "stderr: {stderr}");
  assert_eq!(heap_leak_count(&stderr), 0, "stderr: {stderr}");
}

/// Reassigning a `text` inside a nested enum through a switch binding releases
/// both the old and the new buffer at exit (T-060).
#[test]
fn nested_enum_text_reassignment_through_switch_binding() {
  let code = r#"
enum Inner
    Empty
    Tag(text)
end enum

enum Outer
    None
    Wrap(Inner)
end enum

fn check() returns nothing
    var o as Outer = Wrap(Inner.Tag("old"))
    switch o
        case Wrap(inner):
            switch inner
                case Tag(t):
                    t = "new"
                    write t
                case Empty: move on
            end switch
        case None: move on
    end switch
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "new", "stderr: {stderr}");
  assert_eq!(
    heap_leak_count(&stderr),
    0,
    "reassignment must release the old buffer and exit must release the new one: {stderr}"
  );
}

/// The nested-enum text cleanup survives the IR round-trip (T-060).
#[test]
fn nested_enum_text_releases_through_roundtrip() {
  let code = r#"
enum Inner
    Empty
    Tag(text)
end enum

enum Outer
    None
    Wrap(Inner)
end enum

fn check() returns nothing
    var o as Outer = Wrap(Inner.Tag("hello"))
    write "done"
end fn

check()
"#;
  let (stdout, stderr, success) =
    run_lale_with_args(&["run", "--no-color", "--roundtrip", "-"], code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "done", "stderr: {stderr}");
  assert_eq!(heap_leak_count(&stderr), 0, "stderr: {stderr}");
}
