//! Borrowing long-lived storage: the whole-module eligibility rule.
//!
//! A `ref to` a module global or a suite variable is legal only when the origin
//! has internal linkage, has never been exposed to code the compiler cannot see
//! through (address taken, passed as a reference argument, exported/imported),
//! and is never replaced or resized at or above the borrowed path anywhere in
//! the module (LDP-0013 §3.1.4).
//!
//! The per-function freeze is tested in `semantic_error_coverage_tests`; this
//! file covers the cross-function, cross-case, and cross-module cases that only
//! a whole-module scan can see.

use lale::ast_builder::build_program;
use lale::semantic_analysis::{AnalyzerResults, analyze_ast};
use lale::{LaleParser, Rule};
use pest::Parser;

fn analyze_code(code: &str) -> lale::semantic_analysis::OwnedAnalyzer {
  let pairs = LaleParser::parse(Rule::program, code).expect("Parse failed");
  let program = build_program(pairs, "test.lale").expect("AST build failed");
  analyze_ast(&program)
}

fn has_error_containing(
  analyzer: &lale::semantic_analysis::OwnedAnalyzer,
  substring: &str,
) -> bool {
  analyzer.get_errors().iter().any(|e| e.contains(substring))
}

fn assert_accepted(code: &str, why: &str) {
  let analyzer = analyze_code(code);
  assert!(
    analyzer.get_errors().is_empty(),
    "{why}; errors: {:?}",
    analyzer.get_errors()
  );
}

fn assert_rejected(code: &str, expected: &str) {
  let analyzer = analyze_code(code);
  assert!(
    !analyzer.is_valid(),
    "Expected a semantic error containing '{expected}', but analysis passed"
  );
  assert!(
    has_error_containing(&analyzer, expected),
    "Expected an error containing '{expected}', got: {:?}",
    analyzer.get_errors()
  );
}

// ==================== ACCEPTED BORROWS ====================

#[test]
fn test_private_stable_global_can_be_borrowed() {
  assert_accepted(
    r#"
var g as array of i32 = [1, 2, 3]

fn peek() returns i32
  var r as ref of array of i32 = ref to g
  return r[2]
end fn
"#,
    "a module-private global that is never written is borrowable",
  );
}

#[test]
fn test_element_write_does_not_invalidate_a_whole_array_borrow() {
  // A whole-array reference holds a descriptor copy, not the elements: writing
  // an element is structurally allowed (LDP-0003 §3.1.4).
  assert_accepted(
    r#"
var g as array of i32 = [1, 2, 3]

fn bump() returns nothing
  g[2] = 20
end fn

fn peek() returns i32
  var r as ref of array of i32 = ref to g
  return r[2]
end fn
"#,
    "an element write must not invalidate a reference to the whole array",
  );
}

#[test]
fn test_sibling_field_write_does_not_invalidate_a_field_borrow() {
  assert_accepted(
    r#"
type Tagged
  label as text
  note as text
end type

var t as Tagged = Tagged("label", "note")

fn retag() returns nothing
  t.note = "changed"
end fn

fn peek() returns u64
  var r as ref of text = ref to t.label
  return r.chars
end fn
"#,
    "a write to a sibling field must not invalidate a field borrow",
  );
}

#[test]
fn test_unmutated_suite_variable_can_be_borrowed() {
  assert_accepted(
    r#"
test suite S
  var items as array of i32 = [1, 2, 3]

  test case peek
    var r as ref of array of i32 = ref to items
    assert r[2] == 2
  end test case
end test suite
"#,
    "an unmutated suite variable is the suite's stable global storage",
  );
}

#[test]
fn test_another_suite_mutating_its_own_variable_does_not_leak() {
  // Each suite is an isolated namespace; the same name in another suite is a
  // different storage location (ARCHITECTURE.md §4.5.7c).
  assert_accepted(
    r#"
test suite A
  var items as array of i32 = [1, 2, 3]

  test case peek
    var r as ref of array of i32 = ref to items
    assert r[2] == 2
  end test case
end test suite

test suite B
  var items as array of i32 = [7, 8, 9]

  test case replace
    items = [4, 5, 6]
    assert items[1] == 4
  end test case
end test suite
"#,
    "another suite's variable must not affect this suite's eligibility",
  );
}

// ==================== REJECTED BORROWS ====================

#[test]
fn test_global_reassigned_in_another_function_is_not_borrowable() {
  assert_rejected(
    r#"
var g as array of i32 = [1, 2, 3]

fn mutate() returns nothing
  g = [7, 8, 9]
end fn

fn peek() returns i32
  var r as ref of array of i32 = ref to g
  return r[2]
end fn
"#,
    "a reference cannot be taken to 'g': it is written at",
  );
}

#[test]
fn test_global_reassigned_before_the_borrow_is_not_borrowable() {
  // The whole-module proof is order-free: "provably never replaced" (LDP-0003
  // §8.1.2). A write earlier in the same function still disqualifies the global.
  assert_rejected(
    r#"
var g as array of i32 = [1, 2, 3]

fn peek() returns i32
  g = [7, 8, 9]
  var r as ref of array of i32 = ref to g
  return r[2]
end fn
"#,
    "a reference cannot be taken to 'g': it is written at",
  );
}

#[test]
fn test_exported_global_is_not_borrowable() {
  assert_rejected(
    r#"
export var g as array of i32 = [1, 2, 3]

fn peek() returns i32
  var r as ref of array of i32 = ref to g
  return r[2]
end fn
"#,
    "the global is exported or imported",
  );
}

#[test]
fn test_global_passed_as_reference_to_element_writer_is_borrowable() {
  // LDP-0013 §3.1.4: a count-carrying reference grants element mutation only;
  // the callee cannot resize or replace the origin through the reference. A
  // transient `ref to g` argument is therefore not an exposure to code the
  // compiler cannot see through, and the borrow stays eligible.
  assert_accepted(
    r#"
var g as array of i32 = [1, 2, 3]

fn mutate(xs as ref of array of i32) returns nothing
  xs[1] = 9 as i32
end fn

fn peek() returns i32
  var r as ref of array of i32 = ref to g
  mutate(ref to g)
  return r[2]
end fn
"#,
    "passing a transient reference for element mutation does not disqualify the borrow",
  );
}

#[test]
fn test_global_whose_address_is_taken_is_not_borrowable() {
  assert_rejected(
    r#"
var g as array of i32 = [1, 2, 3]

fn peek() returns i32
  var p as pointer = pointer to g
  var r as ref of array of i32 = ref to g
  return r[2]
end fn
"#,
    "its address is taken or it is passed by reference",
  );
}

#[test]
fn test_element_replacement_invalidates_an_element_borrow() {
  assert_rejected(
    r#"
var g as array of text = ["a", "b"]

fn replace() returns nothing
  g[2] = "z"
end fn

fn peek() returns u64
  var r as ref of text = ref to g[2]
  replace()
  return r.chars
end fn
"#,
    "a reference cannot be taken to 'g[2]': it is written at",
  );
}

#[test]
fn test_whole_struct_write_invalidates_a_field_borrow() {
  assert_rejected(
    r#"
type Tagged
  label as text
  note as text
end type

var t as Tagged = Tagged("label", "note")

fn replace() returns nothing
  t = Tagged("a", "b")
end fn

fn peek() returns u64
  var r as ref of text = ref to t.label
  replace()
  return r.chars
end fn
"#,
    "a reference cannot be taken to 't.label': it is written at",
  );
}

#[test]
fn test_referenced_field_write_invalidates_a_field_borrow() {
  assert_rejected(
    r#"
type Tagged
  label as text
  note as text
end type

var t as Tagged = Tagged("label", "note")

fn relabel() returns nothing
  t.label = "changed"
end fn

fn peek() returns u64
  var r as ref of text = ref to t.label
  relabel()
  return r.chars
end fn
"#,
    "a reference cannot be taken to 't.label': it is written at",
  );
}

#[test]
fn test_runtime_index_write_is_conservative() {
  // An unknown index may hit the referenced element, so it disqualifies the
  // borrow (the same conservatism as the element-level freeze).
  assert_rejected(
    r#"
var g as array of text = ["a", "b", "c"]

fn write_at(i as u64) returns nothing
  g[i] = "z"
end fn

fn peek(i as u64) returns u64
  var r as ref of text = ref to g[i]
  write_at(2 as u64)
  return r.chars
end fn
"#,
    "a reference cannot be taken to 'g[i]': it is written at",
  );
}

#[test]
fn test_suite_variable_mutated_in_another_case_is_not_borrowable() {
  assert_rejected(
    r#"
test suite S
  var items as array of i32 = [1, 2, 3]

  test case peek
    var r as ref of array of i32 = ref to items
    assert r[2] == 2
  end test case

  test case replace
    items = [7, 8, 9]
    assert items[1] == 7
  end test case
end test suite
"#,
    "a reference cannot be taken to 'items': it is written at",
  );
}

#[test]
fn test_suite_variable_mutated_in_a_suite_function_is_not_borrowable() {
  assert_rejected(
    r#"
test suite S
  var items as array of i32 = [1, 2, 3]

  fn replace() returns nothing
    items = [7, 8, 9]
  end fn

  test case peek
    var r as ref of array of i32 = ref to items
    assert r[2] == 2
  end test case
end test suite
"#,
    "a reference cannot be taken to 'items': it is written at",
  );
}

// ==================== FREEZE THROUGH A `type` VALUE ====================
//
// A reference carried inside a `type` value is a binding too. The freeze walk
// descends into constructor arguments, so the origin is frozen exactly as for a
// direct `ref to` binding.

#[test]
fn test_reference_inside_a_type_value_freezes_its_origin() {
  assert_rejected(
    r#"
type Holder
  r as ref of array of i32
end type

fn f() returns i32
  var xs as array of i32 = [1, 2, 3]
  var h as Holder = Holder(ref to xs)
  xs = [4, 5, 6]
  return h.r[2]
end fn
"#,
    "cannot reassign 'xs' while a reference to it is live",
  );
}

#[test]
fn test_nested_constructor_reference_freezes_its_origin() {
  assert_rejected(
    r#"
type Inner
  r as ref of array of i32
end type

type Outer
  inner as Inner
end type

fn f() returns i32
  var xs as array of i32 = [1, 2, 3]
  var o as Outer = Outer(Inner(ref to xs))
  xs = [4, 5, 6]
  return o.inner.r[2]
end fn
"#,
    "cannot reassign 'xs' while a reference to it is live",
  );
}

#[test]
fn test_transient_copy_of_a_reference_does_not_freeze() {
  // `copy of` consumes the reference to build an owned value; the origin is not
  // held (LDP-0003 §3.1.4, "The `taken` mark").
  assert_accepted(
    r#"
fn f() returns i32
  var xs as array of i32 = [1, 2, 3]
  var c as array of i32 = copy of (ref to xs)
  xs = [4, 5, 6]
  return c[2]
end fn
"#,
    "a transient reference consumed by `copy of` must not freeze the origin",
  );
}

#[test]
fn test_reference_argument_does_not_freeze_the_caller() {
  // A reference passed to an ordinary call is consumed by the call; it cannot
  // outlive the expression, so it is not a binding (LDP-0003 §3.1.4).
  assert_accepted(
    r#"
fn first(r as ref of array of i32) returns i32
  return r[1]
end fn

fn f() returns i32
  var xs as array of i32 = [1, 2, 3]
  var a as i32 = first(ref to xs)
  xs = [4, 5, 6]
  return a
end fn
"#,
    "a transient reference passed to a call must not freeze the caller",
  );
}

#[test]
fn test_grow_in_another_function_invalidates_a_borrow() {
  // `grow` / `shrink` are invalidating writes; the whole-module scan must see
  // a resize performed in another function (LDP-0003 §2.1.8).
  assert_rejected(
    r#"
var g as array of i32 = [1, 2, 3]

fn grow_it() returns nothing
  grow g by [4]
end fn

fn peek() returns i32
  var r as ref of array of i32 = ref to g
  return r[2]
end fn
"#,
    "would dangle",
  );
}

#[test]
fn test_shrink_in_another_function_invalidates_a_borrow() {
  assert_rejected(
    r#"
var g as array of i32 = [1, 2, 3]

fn shrink_it() returns nothing
  shrink g by 1
end fn

fn peek() returns i32
  var r as ref of array of i32 = ref to g
  return r[2]
end fn
"#,
    "would dangle",
  );
}
