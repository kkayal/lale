//! Semantic analysis tests for the general reference model (LDP-0012, LDP-0013).
//!
//! These cover the acceptance criteria that sit in the semantic pass:
//! reference types for every value type, `ref to` addressability and literal
//! capabilities, `value at` reads/writes versus `unsafe value at` on pointers,
//! readonly write rejection, `copy of`, nesting restrictions, escape rules, and
//! the fact that storage references do not freeze their origin.

use lale::ast_builder::build_program;
use lale::semantic_analysis::{AnalyzerResults, OwnedAnalyzer, analyze_ast};
use lale::{LaleParser, Rule};
use pest::Parser;

fn analyze_code(code: &str) -> OwnedAnalyzer {
  let pairs = LaleParser::parse(Rule::program, code).expect("Parse failed");
  let program = build_program(pairs, "test.lale").expect("AST build failed");
  analyze_ast(&program)
}

fn has_error(analyzer: &OwnedAnalyzer, substring: &str) -> bool {
  analyzer.get_errors().iter().any(|e| e.contains(substring))
}

fn assert_error(code: &str, expected: &str) {
  let analyzer = analyze_code(code);
  assert!(
    !analyzer.is_valid(),
    "Expected semantic error containing '{}', but analysis passed for:\n{}",
    expected,
    code
  );
  assert!(
    has_error(&analyzer, expected),
    "Expected error containing '{}', got errors: {:?}\nCode:\n{}",
    expected,
    analyzer.get_errors(),
    code
  );
}

fn assert_accepted(code: &str, why: &str) {
  let analyzer = analyze_code(code);
  assert!(
    analyzer.get_errors().is_empty(),
    "{why}; errors: {:?}",
    analyzer.get_errors()
  );
}

// ==================== PARAMETER PASSING (LDP-0012) ====================

/// Evaluating `copy` as a definition-site annotation: the unannotated aggregate
/// parameter still warns, and the `copy`-annotated parameter does not.
#[test]
fn copy_annotation_silences_only_its_own_aggregate_warning() {
  let analyzer = analyze_code(
    r#"
type Point
  x as i32
end type

fn unannotated(p as Point) returns nothing
  write p.x
end fn

fn annotated(copy p as Point) returns nothing
  write p.x
end fn
"#,
  );
  assert!(
    analyzer.get_errors().is_empty(),
    "both parameter forms are valid; errors: {:?}",
    analyzer.get_errors()
  );
  let warnings = analyzer.get_warnings();
  let copied_warning = warnings
    .iter()
    .filter(|w| {
      w.message
        .contains("parameter 'p' of type 'Point' is copied by value at every call")
    })
    .count();
  assert_eq!(
    copied_warning, 1,
    "only the unannotated aggregate parameter warns; warnings: {warnings:?}"
  );
}

/// Passing an owning value to a reference-typed parameter without `ref to` is
/// rejected, and the diagnostic names the required call-site spelling.
#[test]
fn reference_parameter_requires_ref_to_argument() {
  assert_error(
    r#"
fn bump(x as ref of i32) returns nothing
  value at x = (value at x) + 1 as i32
end fn

fn check() returns nothing
  var n as i32 = 1
  bump(n)
end fn
"#,
    "pass a reference explicitly with `ref to n`",
  );
}

/// An existing reference value forwards directly to a reference-typed
/// parameter without taking a new `ref to`.
#[test]
fn existing_reference_value_forwards_directly() {
  assert_accepted(
    r#"
fn bump(x as ref of i32) returns nothing
  value at x = (value at x) + 1 as i32
end fn

fn forward(x as ref of i32) returns nothing
  bump(x)
end fn

fn check() returns nothing
  var n as i32 = 1
  forward(ref to n)
end fn
"#,
    "an existing reference value forwards directly",
  );
}

// ==================== REFERENCE TYPE COVERAGE ====================

/// LDP-0013 R1.01: `ref of T` is accepted for every value type.
#[test]
fn reference_of_every_value_type_is_accepted() {
  assert_accepted(
    r#"
type Sample
  x as i32
end type

enum Color
  Red
  Green
end enum

fn f() returns nothing
  var n as i32 = 1
  var rn as ref of i32 = ref to n
  var flag as bool = true
  var rf as ref of bool = ref to flag
  var by as byte = 0x[01]
  var rby as ref of byte = ref to by
  var ch as char = 'a'
  var rch as ref of char = ref to ch
  var p as pointer = 0 as pointer
  var rp as ref of pointer = ref to p
  var t as text = "abc"
  var rt as ref of text = ref to t
  var bin as binary = binary(0 as pointer, 0 as u64)
  var rbin as ref of binary = ref to bin
  var xs as array of i32 = [1, 2]
  var rx as ref of array of i32 = ref to xs
  var s as Sample = Sample(1)
  var rs as ref of Sample = ref to s
  var c as Color = Color.Red
  var rc as ref of Color = ref to c
  var o as i32? = nothing
  var ro as ref of i32? = ref to o
  var lex as lexicon of text to i64 = {}
  var rl as ref of lexicon of text to i64 = ref to lex
  write value at rn
  write value at rf
  write value at rby
  write value at rch
  debug value at rp
  write rt
  write rbin.bytes
  write rx[1]
  var seen_sample as Sample = value at rs
  write seen_sample.x
  var seen_color as Color = value at rc
  write seen_color == Color.Red
  var seen_opt as i32? = value at ro
  when seen_opt has value
    write value of seen_opt
  end when
  write rl.elements
end fn
"#,
    "every value type may be a reference target",
  );
}

/// LDP-0013 R1.02: nested references, references to views, and references to
/// void are rejected with diagnostics naming the restriction.
#[test]
fn ref_of_ref_view_and_void_are_rejected() {
  assert_error(
    r#"
fn f() returns nothing
  var n as i32 = 1
  var r as ref of ref of i32 = ref to n
end fn
"#,
    "`ref of ref of T` is not allowed",
  );
  assert_error(
    r#"
fn f() returns nothing
  var n as i32 = 1
  var r as ref of view of i32 = ref to n
end fn
"#,
    "`ref of view of T` is not allowed",
  );
  assert_error(
    r#"
fn f() returns nothing
  var r as ref of void = 0
end fn
"#,
    "a reference cannot target `void` / `nothing`",
  );
}

// ==================== REF TO ADDRESSABILITY AND LITERALS ====================

/// LDP-0013 R1.05: an optional target is a storage reference; `value at r`
/// reflects presence and payload and assignment follows the optional wrap rule.
#[test]
fn optional_target_reference_reads_and_writes_presence() {
  assert_accepted(
    r#"
fn f() returns nothing
  var o as i32? = nothing
  var r as ref of i32? = ref to o
  value at r = 5 as i32
  var present as bool = o has value
  var seen as i32? = value at r
  when seen has value
    write value of seen
  end when
  value at r = nothing
  write o has no value
end fn
"#,
    "an optional slot is a valid storage reference target",
  );
}

/// LDP-0013 R1.06 / R1.11: `ref to "literal"` yields a readonly reference and
/// a readonly parameter accepts it; a writable binding rejects it.
#[test]
fn ref_to_text_literal_is_readonly() {
  assert_accepted(
    r#"
fn show(s as readonly ref of text) returns nothing
  write value at s
end fn

fn check() returns nothing
  show(ref to "literal")
end fn
"#,
    "a readonly reference parameter accepts `ref to` a literal",
  );
  assert_error(
    r#"
fn f() returns nothing
  var r as ref of text = ref to "literal"
end fn
"#,
    "declared type is 'ref of text' but initializer has type 'readonly ref of text'",
  );
  assert_error(
    r#"
fn show(s as ref of text) returns nothing
  write s
end fn

fn check() returns nothing
  show(ref to "literal")
end fn
"#,
    "Argument 1 type mismatch for parameter 's': expected 'ref of text' but got 'readonly ref of text'",
  );
}

/// LDP-0012 §3.2.4 / §3.6 rule 2: a bare pure `text` literal has static
/// storage and is accepted directly where a `readonly ref of text` parameter
/// is expected; a writable parameter rejects it and names `ref to` with the
/// Lale type name `text`.
#[test]
fn readonly_reference_parameter_accepts_bare_text_literal() {
  assert_accepted(
    r#"
fn show(s as readonly ref of text) returns nothing
  write value at s
end fn

fn check() returns nothing
  show("literal")
end fn
"#,
    "a readonly reference parameter accepts a bare text literal",
  );
  assert_error(
    r#"
fn show(s as ref of text) returns nothing
  write s
end fn

fn check() returns nothing
  show("literal")
end fn
"#,
    "pass a reference explicitly with `ref to \"text\"`",
  );
}

/// LDP-0013 R1.07: `ref to` a temporary (call result or array literal) is
/// rejected because the reference would dangle.
#[test]
fn ref_to_temporaries_is_rejected() {
  assert_error(
    r#"
fn make() returns array of i32
  return [1, 2]
end fn

fn f() returns nothing
  var r as ref of array of i32 = ref to make()
end fn
"#,
    "`ref to` requires an addressable stored value",
  );
  assert_error(
    r#"
fn f() returns nothing
  var r as ref of array of i32 = ref to [1, 2]
end fn
"#,
    "`ref to` requires an addressable stored value",
  );
  assert_error(
    r#"
fn f() returns nothing
  var r as ref of i32 = ref to 5 as i32
end fn
"#,
    "`ref to` requires an addressable stored value",
  );
}

// ==================== VALUE AT AND READONLY ====================

/// LDP-0013 R1.03: `value at r` reads and `value at r = v` writes through a
/// writable reference; `unsafe value at` remains the raw-pointer form only.
#[test]
fn value_at_is_distinct_from_unsafe_value_at() {
  assert_accepted(
    r#"
fn f() returns nothing
  var n as i32 = 7
  var r as ref of i32 = ref to n
  value at r = 9 as i32
  var seen as i32 = value at r
  write seen
end fn
"#,
    "safe `value at` reads and writes a reference",
  );
  assert_error(
    r#"
fn f(p as pointer) returns nothing
  var seen as i32 = value at p
  write seen
end fn
"#,
    "safe `value at` requires a reference, got 'pointer'; use `unsafe value at` for a raw pointer",
  );
  assert_error(
    r#"
fn f() returns nothing
  var n as i32 = 1
  var r as ref of i32 = ref to n
  var seen as i32 = unsafe value at r
  write seen
end fn
"#,
    "`unsafe value at` requires a raw `pointer`, got 'ref of i32'",
  );
  assert_error(
    r#"
fn f(p as pointer) returns nothing
  value at p = 1 as i32
end fn
"#,
    "safe `value at … = …` requires a reference, got 'pointer'; use `unsafe value at` for a raw pointer",
  );
  assert_error(
    r#"
fn f() returns nothing
  var n as i32 = 1
  var r as ref of i32 = ref to n
  unsafe value at r = 2 as i32
end fn
"#,
    "`unsafe value at … = …` requires a raw `pointer`, got 'ref of i32'",
  );
}

/// LDP-0013 R1.03: a readonly reference rejects every write through it —
/// `value at r = v` and projections — while reads stay allowed.
#[test]
fn readonly_reference_rejects_writes() {
  assert_error(
    r#"
fn f() returns nothing
  var n as i32 = 1
  var ro as readonly ref of i32 = ref to n
  value at ro = 2 as i32
end fn
"#,
    "cannot write through a `readonly` reference",
  );
  assert_error(
    r#"
type Point
  x as i32
end type

fn f(ro as readonly ref of Point) returns nothing
  ro.x = 2 as i32
end fn
"#,
    "cannot write through a `readonly` reference",
  );
  assert_accepted(
    r#"
type Point
  x as i32
end type

fn f() returns nothing
  var p as Point = Point(1)
  var ro as readonly ref of Point = ref to p
  var seen as Point = value at ro
  write seen.x
  write ro.x
end fn
"#,
    "a readonly reference allows `value at r` and projection reads",
  );
}

/// A struct storage reference allows whole-origin replacement through
/// `value at` and field projection writes (LDP-0013 §3.1.4).
#[test]
fn struct_storage_reference_writes_origin_and_fields() {
  assert_accepted(
    r#"
type Point
  x as i32
  y as i32
end type

fn f() returns nothing
  var p as Point = Point(1, 2)
  var r as ref of Point = ref to p
  value at r = Point(9, 9)
  r.x = 5 as i32
  var seen as Point = value at r
  write seen.x
end fn
"#,
    "a storage reference writes the origin struct and projects fields",
  );
}

// ==================== COPY OF ====================

/// LDP-0013 R1.12: `copy of r` materialises an owned copy from a reference;
/// the copy is not itself a reference.
#[test]
fn copy_of_reference_yields_owned_value() {
  assert_accepted(
    r#"
fn f() returns nothing
  var n as i32 = 1
  var r as ref of i32 = ref to n
  var c as i32 = copy of r
  write c
  var xs as array of i32 = [1, 2]
  var rx as ref of array of i32 = ref to xs
  var cx as array of i32 = copy of rx
  write cx[1]
end fn
"#,
    "`copy of r` yields the owned target type",
  );
  assert_error(
    r#"
fn f() returns nothing
  var n as i32 = 1
  var r as ref of i32 = ref to n
  var c as ref of i32 = copy of r
end fn
"#,
    "declared type is 'ref of i32' but initializer has type 'i32'",
  );
}

// ==================== STORAGE REFERENCE NO FREEZE ====================

/// LDP-0013 R1.04: a storage reference holds the origin slot's address; the
/// origin is not frozen and reassignment is visible through the reference.
#[test]
fn storage_reference_does_not_freeze_its_origin() {
  assert_accepted(
    r#"
fn f() returns i32
  var n as i32 = 7
  var r as ref of i32 = ref to n
  n = 4 as i32
  return value at r
end fn
"#,
    "a storage reference sees its origin's reassignment without a freeze",
  );
  assert_accepted(
    r#"
fn f() returns nothing
  var lex as lexicon of text to i64 = {"a": 1}
  var r as ref of lexicon of text to i64 = ref to lex
  lex = {"b": 2}
  "c" in r = 3
  write r.elements
end fn
"#,
    "a lexicon storage reference permits origin reassignment and content mutation",
  );
}

// ==================== ESCAPE RULES ====================

/// LDP-0013 R1.10: a reference parameter cannot be returned, and a reference
/// cannot be stored in a global.
#[test]
fn reference_parameter_cannot_escape() {
  assert_error(
    r#"
fn f(r as ref of array of i32) returns array of i32
  return r
end fn
"#,
    "a reference cannot be returned; references never escape their function",
  );
  assert_error(
    r#"
fn f(r as ref of i32) returns i32
  return value at r
end fn

var g as ref of i32 = nothing
"#,
    "a reference cannot be stored in a global",
  );
}

/// LDP-0013 R1.10: `ref to` a local returned from its function is rejected.
#[test]
fn ref_to_local_cannot_be_returned() {
  assert_error(
    r#"
fn make() returns ref of i32
  var n as i32 = 1
  return ref to n
end fn
"#,
    "a reference cannot be returned; references never escape their function",
  );
}

/// A storage reference addresses the origin's fixed storage slot, so a ref to
/// an exported global storage slot is allowed (LDP-0013 §3.1.4).
#[test]
fn storage_reference_to_exported_global_is_allowed() {
  assert_accepted(
    r#"
export var n as i32 = 1

fn f() returns i32
  var r as ref of i32 = ref to n
  return value at r
end fn
"#,
    "an exported global's storage slot is stable for a storage reference",
  );
}
