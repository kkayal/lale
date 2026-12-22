use lale::{LaleParser, Rule};
use pest::Parser;

/// Tests for function parameter passing under LDP-0012.
///
/// Every parameter is passed by value. `copy` is a definition-site annotation
/// that acknowledges the copy and silences the aggregate-copy warning; a
/// reference-typed parameter is spelled `xs as ref of T` (or `readonly ref of
/// T`) and the caller passes a reference explicitly with `ref to x`. The
/// legacy `ref x as T` parameter modifier no longer parses.
///
/// These tests verify the grammar and the runtime semantics:
/// - the default (no annotation) and `copy` copy the argument by value, so
///   mutation inside the function is not visible to the caller;
/// - a `ref of T` parameter aliases the caller's storage, so mutation through
///   `value at` or a projection is visible to the caller;
/// - an aggregate parameter with no modifier warns at the definition site,
///   while `copy`, reference-typed, `pointer`, and primitive-vector parameters
///   do not.

// ==================== GRAMMAR ====================

#[test]
fn test_reference_typed_parameter_parses() {
  assert!(LaleParser::parse(Rule::fn_parameter, "x as ref of u32").is_ok());
  assert!(LaleParser::parse(Rule::fn_parameter, "x as readonly ref of u32").is_ok());
}

#[test]
fn test_reference_typed_parameter_with_unit() {
  let result = LaleParser::parse(Rule::fn_parameter, "distance as ref of f64 in <m>");
  assert!(result.is_ok());
}

#[test]
fn test_parameters_mixed_copy_and_reference_type() {
  let result = LaleParser::parse(Rule::parameters, "copy a as u32, b as ref of f64");
  assert!(result.is_ok());
}

#[test]
fn test_legacy_ref_parameter_modifier_no_longer_parses() {
  assert!(
    LaleParser::parse(Rule::fn_parameter, "ref x as u32").is_err(),
    "the removed `ref` parameter modifier must not parse"
  );
  assert!(LaleParser::parse(Rule::fn_parameter, "ref distance as f64 in <m>").is_err());
  assert!(LaleParser::parse(Rule::fn_parameter, "ref b as f64").is_err());
}

#[test]
fn test_ref_word_is_distinct_from_copy_keyword() {
  assert!(LaleParser::parse(Rule::ref_word, "ref").is_ok());
  assert!(LaleParser::parse(Rule::ref_word, "copy").is_err());
  assert!(LaleParser::parse(Rule::kw_copy, "copy").is_ok());
  assert!(LaleParser::parse(Rule::kw_copy, "ref").is_err());
}

/// LDP-0012 §3.6: `ParameterPassMode::ByRef` is removed. The exhaustive match
/// is a compile-time check that only the two by-value forms exist.
#[test]
fn test_parameter_pass_mode_has_no_by_ref_variant() {
  use lale::ast::definitions::ParameterPassMode;
  fn is_explicit_copy(mode: ParameterPassMode) -> bool {
    match mode {
      ParameterPassMode::ByValue => false,
      ParameterPassMode::ByValueExplicit => true,
    }
  }
  assert!(!is_explicit_copy(ParameterPassMode::ByValue));
  assert!(is_explicit_copy(ParameterPassMode::ByValueExplicit));
}

// ==================== EXECUTION ====================

mod execution_tests {
  use std::fs;
  use std::process::Command;

  /// Helper: compiles and runs the given Lale code, returning (stdout, stderr, success).
  fn run_lale(code: &str) -> (String, String, bool) {
    let dir = tempfile::tempdir().unwrap();
    let temp_file = dir.path().join("test.lale");
    fs::write(&temp_file, code).expect("Failed to write temp file");

    let output = Command::new(env!("CARGO_BIN_EXE_lale"))
      .args(["run", temp_file.to_str().unwrap()])
      .output()
      .expect("Failed to run lale compiler");

    // tempdir auto-cleans up on drop

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    let success = output.status.success();

    (stdout, stderr, success)
  }

  #[test]
  fn test_copy_by_default_mutation_not_visible() {
    let code = r#"
fn bump(x as i32) returns nothing
    x = x + 1
end fn

var m as i32 = 5
bump(m)
write m
"#;
    let (stdout, _stderr, success) = run_lale(code);
    assert!(success);
    assert_eq!(stdout.trim(), "5");
  }

  #[test]
  fn test_copy_keyword_mutation_not_visible_and_no_warning() {
    let code = r#"
fn bump(copy x as i32) returns nothing
    x = x + 1
end fn

var m as i32 = 5
bump(m)
write m
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success);
    assert_eq!(stdout.trim(), "5");
    assert!(
      !stderr.contains("copied by value"),
      "`copy` should not warn, got: {stderr}"
    );
  }

  #[test]
  fn test_reference_parameter_mutation_visible() {
    let code = r#"
fn double(x as ref of i32) returns nothing
    value at x = (value at x) * 2 as i32
end fn

var n as i32 = 21
double(ref to n)
write n
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success, "program failed: {stderr}");
    assert_eq!(stdout.trim(), "42");
    assert!(
      !stderr.contains("copied by value"),
      "a reference-typed parameter does not copy, got: {stderr}"
    );
  }

  #[test]
  fn test_aggregate_param_warns_at_definition() {
    let code = r#"
type Point
    x as i32
    y as i32
end type

fn show(p as Point) returns nothing
    write "point"
end fn

var p as Point = Point(1, 2)
show(p)
"#;
    let (_stdout, stderr, success) = run_lale(code);
    assert!(success);
    assert!(
      stderr.contains("parameter 'p' of type 'Point' is copied by value at every call"),
      "expected aggregate copy warning, got: {stderr}"
    );
    assert!(
      stderr.contains("fn show(p as readonly ref of Point)") && stderr.contains("show(ref to p)"),
      "the struct advice must offer a read-only reference and its call form, got: {stderr}"
    );
    assert!(
      stderr.contains("fn show(p as ref of Point)"),
      "the struct advice must also offer the writable reference, got: {stderr}"
    );
  }

  /// The advice printed for a struct parameter is directly usable: the `ref of`
  /// form it suggests compiles and lets the callee mutate the caller's value,
  /// without the by-value copy warning.
  #[test]
  fn test_struct_ref_parameter_advice_is_usable() {
    let code = r#"
type Point
    x as i32
    y as i32
end type

fn bump(p as ref of Point) returns nothing
    p.x = (p.x) + 1 as i32
end fn

fn check() returns nothing
    var p as Point = Point(1, 2)
    bump(ref to p)
    write p.x
end fn

check()
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success, "the reference advice must compile: {stderr}");
    assert_eq!(stdout.trim(), "2", "stderr: {stderr}");
    assert!(
      !stderr.contains("copied by value"),
      "a reference-typed parameter must not trigger the copy warning, got: {stderr}"
    );
  }

  #[test]
  fn test_text_param_warns() {
    let code = r#"
fn echo(s as text) returns nothing
    write s
end fn

var greeting as text = "hi"
echo(greeting)
"#;
    let (_stdout, stderr, success) = run_lale(code);
    assert!(success);
    assert!(
      stderr.contains("parameter 's' of type 'text' is copied by value at every call"),
      "expected str copy warning, got: {stderr}"
    );
    assert!(
      stderr.contains("fn echo(s as readonly ref of text)") && stderr.contains("echo(ref to s)"),
      "a `text` parameter must be offered a read-only reference and its call form, got: {stderr}"
    );
    assert!(
      stderr.contains("fn echo(s as ref of text)"),
      "a `text` parameter must also be offered a writable reference, got: {stderr}"
    );
  }

  #[test]
  fn test_pointer_param_does_not_warn() {
    let code = r#"
fn use_ptr(p as pointer) returns nothing
    write "ptr"
end fn

var q as pointer = 0 as pointer
use_ptr(q)
"#;
    let (_stdout, stderr, success) = run_lale(code);
    assert!(success);
    assert!(
      !stderr.contains("copied by value"),
      "pointer should not warn, got: {stderr}"
    );
  }

  #[test]
  fn test_array_param_warns_because_it_is_copied() {
    let code = r#"
fn use_vec(copy v as array of f64) returns nothing
    write "array"
end fn

var v as array of f64 = [1.0, 2.0, 3.0]
use_vec(v)
"#;
    let (_stdout, stderr, success) = run_lale(code);
    assert!(success);
    assert!(
      !stderr.contains("copied by value"),
      "an explicit `copy` silences the warning, got: {stderr}"
    );
  }

  #[test]
  fn test_ref_struct_mutation_visible() {
    let code = r#"
type Point
    x as i32
    y as i32
end type

fn set_x(p as ref of Point) returns nothing
    value at p = Point(99, 2)
end fn

var p as Point = Point(1, 2)
set_x(ref to p)
write p.x
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success, "program failed: {stderr}");
    assert_eq!(stdout.trim(), "99");
  }

  #[test]
  fn test_array_by_value_mutation_not_visible() {
    let code = r#"
fn mutate(arr as array of i32) returns nothing
    arr[1] = 99
end fn

var a as array of i32 = [1, 2, 3]
mutate(a)
write a[1]
"#;
    let (stdout, _stderr, success) = run_lale(code);
    assert!(success);
    assert_eq!(stdout.trim(), "1");
  }

  /// A `ref of array of T` parameter aliases the caller's array: element writes
  /// inside the callee are visible to the caller (LDP-0013 §3.1.4).
  #[test]
  fn test_array_ref_parameter_aliases_the_caller() {
    let code = r#"
fn mutate(arr as ref of array of i32) returns nothing
    arr[1] = 99 as i32
end fn

var a as array of i32 = [1, 2, 3]
mutate(ref to a)
write a[1]
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(
      success,
      "a `ref of array of i32` parameter must be accepted: {stderr}"
    );
    assert_eq!(
      stdout.trim(),
      "99",
      "a reference parameter must write the caller's element; stderr: {stderr}"
    );
  }

  #[test]
  fn test_2d_array_by_value_read() {
    let code = r#"
fn read_corner(m as 2D array of i32) returns i32
    return m[2][2]
end fn

var a as 2D array of i32 = [[1, 2], [3, 4]]
write read_corner(a)
"#;
    let (stdout, _stderr, success) = run_lale(code);
    assert!(success);
    assert_eq!(stdout.trim(), "4");
  }

  #[test]
  fn test_array_param_return_does_not_leak() {
    // Regression: a non-void function whose return-slot `ValueId` collided with
    // the caller's array-literal temporary used to leak the temporary.
    let code = r#"
fn read2(arr as array of i32) returns i32
    return arr[2]
end fn

var a as array of i32 = [1, 2, 3]
write read2(a)
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success);
    assert_eq!(stdout.trim(), "2");
    assert!(
      !stderr.contains("HEAP LEAK"),
      "unexpected heap leak: {stderr}"
    );
  }

  /// An owning array argument converts to an optional-array parameter. The
  /// caller deep-copies an lvalue (the source keeps its payload) and moves an
  /// rvalue; the callee adopts what it receives and its frame cleanup releases
  /// it exactly once (LDP-0003 §3.1.2).
  #[test]
  fn test_optional_array_parameter_accepts_an_owning_array() {
    let code = r#"
fn count(o as array of i32?) returns u64
    when o has value
        var xs as array of i32 = value of o
        return xs.elements
    end when
    return 0 as u64
end fn

fn make() returns array of i32
    return [1, 2, 3]
end fn

fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    write count(xs)
    write count(make())
    write count([1, 2, 3])
    write xs.elements
    var empty as array of i32? = nothing
    write count(empty)
end fn

check()
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(
      success,
      "an owning array must convert to an optional parameter: {stderr}"
    );
    assert_eq!(
      stdout.trim(),
      "3\n3\n3\n3\n0",
      "the argument and the source must stay usable; stderr: {stderr}"
    );
    assert!(
      !stderr.contains("HEAP LEAK"),
      "the transferred argument must be released exactly once: {stderr}"
    );
  }

  #[test]
  fn test_struct_text_field_deep_copy_isolated() {
    let code = r#"
type Person
    name as text
    age as i32
end type

fn mutate(p as Person) returns nothing
    unsafe value at p.name.ptr = 88 as u8
end fn

var bob as Person = Person("Bob", 30)
mutate(bob)
write bob.name
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success);
    assert_eq!(stdout.trim(), "Bob");
    assert!(
      !stderr.contains("HEAP LEAK"),
      "unexpected heap leak: {stderr}"
    );
  }

  #[test]
  fn test_array_of_str_init_and_read_no_leak() {
    let code = r#"
var a as array of text = ["Hi", "Bye"]
write a[1]
write a[2]
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success);
    assert_eq!(stdout.trim(), "Hi\nBye");
    assert!(
      !stderr.contains("HEAP LEAK"),
      "unexpected heap leak: {stderr}"
    );
  }

  #[test]
  fn test_array_of_str_by_value_deep_copy_isolated() {
    let code = r#"
fn mutate(arr as array of text) returns nothing
    unsafe value at arr[1].ptr = 88 as u8
end fn

var a as array of text = ["Hi", "Bye"]
mutate(a)
write a[1]
write a[2]
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success);
    assert_eq!(stdout.trim(), "Hi\nBye");
    assert!(
      !stderr.contains("HEAP LEAK"),
      "unexpected heap leak: {stderr}"
    );
  }

  #[test]
  fn test_optional_str_by_value_deep_copy_no_leak() {
    let code = r#"
fn echo_opt(x as text?) returns nothing
    when x has value
        write value of x
    end when
end fn

var n as text? = "Bobby"
echo_opt(n)
when n has value
    write value of n
end when
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success);
    assert_eq!(stdout.trim(), "Bobby\nBobby");
    assert!(
      !stderr.contains("HEAP LEAK"),
      "unexpected heap leak: {stderr}"
    );
  }

  #[test]
  fn test_array_of_text_by_value_deep_copy_no_leak() {
    let code = r#"
fn take_vec(copy v as array of text) returns nothing
    write "ok"
end fn

var v as array of text = ["a", "b"]
take_vec(v)
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success);
    assert_eq!(stdout.trim(), "ok");
    assert!(
      !stderr.contains("HEAP LEAK"),
      "unexpected heap leak: {stderr}"
    );
  }

  #[test]
  fn test_struct_optional_text_field_by_value_deep_copy_no_leak() {
    let code = r#"
type Person
    name as text
    nickname as text?
end type

fn show_person(p as Person) returns nothing
    write p.name
end fn

var p as Person = Person("Bob", "Bobby")
show_person(p)
write p.name
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success);
    assert_eq!(stdout.trim(), "Bob\nBob");
    assert!(
      !stderr.contains("HEAP LEAK"),
      "unexpected heap leak: {stderr}"
    );
  }

  // ==================== REFERENCE VALUE SEMANTICS (LDP-0013) ====================

  /// A storage reference sees the owner's reassignment: no freeze, no `taken`
  /// mark (LDP-0013 §3.1.4, R1.04).
  #[test]
  fn test_storage_reference_sees_origin_reassignment() {
    let code = r#"
fn check() returns nothing
    var n as i32 = 7
    var r as ref of i32 = ref to n
    n = 4 as i32
    write value at r
end fn

check()
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success, "program failed: {stderr}");
    assert_eq!(stdout.trim(), "4", "stderr: {stderr}");
  }

  /// `value at r` writes and reads the origin slot; `readonly ref` is a static
  /// capability only (LDP-0013 R1.03).
  #[test]
  fn test_storage_reference_value_at_reads_and_writes() {
    let code = r#"
fn check() returns nothing
    var n as i32 = 7
    var r as ref of i32 = ref to n
    value at r = 9 as i32
    write n
    write value at r
    var ro as readonly ref of i32 = ref to n
    write value at ro
end fn

check()
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success, "program failed: {stderr}");
    assert_eq!(stdout.trim(), "9\n9\n9", "stderr: {stderr}");
  }

  /// An optional target is a storage reference: reads reflect presence and the
  /// payload, and assignment through `value at` follows the wrap rule (R1.05).
  #[test]
  fn test_optional_reference_value_at_reads_and_writes() {
    let code = r#"
fn check() returns nothing
    var o as i32? = nothing
    var r as ref of i32? = ref to o
    value at r = 5 as i32
    write o has value
    when o has value
        write value of o
    end when
    var seen as i32? = value at r
    when seen has value
        write value of seen
    end when
    value at r = nothing
    write o has no value
end fn

check()
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success, "program failed: {stderr}");
    assert_eq!(stdout.trim(), "true\n5\n5\ntrue", "stderr: {stderr}");
  }

  /// `ref to "literal"` yields a readonly reference; a read-only parameter
  /// accepts it at the call site (LDP-0012 §3.2.4, R1.06/R1.11).
  #[test]
  fn test_readonly_reference_parameter_accepts_literal() {
    let code = r#"
fn show(s as readonly ref of text) returns nothing
    write value at s
end fn

fn check() returns nothing
    show(ref to "literal")
end fn

check()
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success, "program failed: {stderr}");
    assert_eq!(stdout.trim(), "literal", "stderr: {stderr}");
  }

  /// A bare pure `text` literal has static storage and is accepted directly
  /// where a `readonly ref of text` parameter is expected (LDP-0012 §3.2.4,
  /// §3.6 rule 2).
  #[test]
  fn test_readonly_reference_parameter_accepts_bare_literal() {
    let code = r#"
fn show(s as readonly ref of text) returns nothing
    write value at s
    write s.bytes
end fn

fn check() returns nothing
    show("literal")
end fn

check()
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success, "program failed: {stderr}");
    assert_eq!(stdout.trim(), "literal\n7", "stderr: {stderr}");
    assert!(
      !stderr.contains("HEAP LEAK"),
      "a literal reference argument must not leak: {stderr}"
    );
  }

  /// `copy of r` materialises an owned copy of a reference; the copy is
  /// independent of the origin (LDP-0012 §3.2.5, R1.12).
  #[test]
  fn test_copy_of_reference_yields_owned_copy() {
    let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2]
    var r as ref of array of i32 = ref to xs
    var c as array of i32 = copy of r
    c[1] = 9 as i32
    write xs[1]
    write c[1]
end fn

check()
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success, "program failed: {stderr}");
    assert_eq!(stdout.trim(), "1\n9", "stderr: {stderr}");
    assert!(
      !stderr.contains("HEAP LEAK"),
      "copy of a reference must not leak: {stderr}"
    );
  }

  /// Passing an owning value to a reference-typed parameter without `ref to`
  /// is a type error naming `ref to` (LDP-0012 §3.2, R1.11).
  #[test]
  fn test_reference_parameter_requires_ref_to_argument() {
    let code = r#"
fn bump(x as ref of i32) returns nothing
    value at x = (value at x) + 1 as i32
end fn

fn check() returns nothing
    var n as i32 = 1
    bump(n)
end fn

check()
"#;
    let (_stdout, stderr, success) = run_lale(code);
    assert!(!success, "an owning argument must be rejected");
    assert!(
      stderr.contains("pass a reference explicitly with `ref to n`"),
      "the diagnostic must name the required `ref to` spelling, got: {stderr}"
    );
  }

  /// A writable count-carrying reference allows element mutation visible in
  /// the owning array (LDP-0013 R1.08).
  #[test]
  fn test_reference_element_write_is_visible_in_origin() {
    let code = r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2]
    var r as ref of array of i32 = ref to xs
    r[1] = 9 as i32
    write xs[1]
end fn

check()
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success, "program failed: {stderr}");
    assert_eq!(stdout.trim(), "9", "stderr: {stderr}");
  }

  /// A lexicon reference mutates the origin's content in place; the origin
  /// binding is not replaced and `.elements` agrees (LDP-0013 R1.09).
  #[test]
  fn test_lexicon_reference_content_mutation_is_visible() {
    let code = r#"
fn add(t as ref of lexicon of text to i64) returns nothing
    "k" in t = 1
end fn

fn check() returns nothing
    var lex as lexicon of text to i64 = {}
    var r as ref of lexicon of text to i64 = ref to lex
    add(ref to lex)
    "j" in r = 2
    write r.elements == lex.elements
    write lex.elements
end fn

check()
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success, "program failed: {stderr}");
    assert_eq!(stdout.trim(), "true\n2", "stderr: {stderr}");
  }

  /// Existing reference values forward directly to a reference-typed parameter;
  /// no `ref to` is needed to pass a reference value (LDP-0005 rev 34 Q1).
  #[test]
  fn test_reference_value_forwards_directly() {
    let code = r#"
fn bump(x as ref of i32) returns nothing
    value at x = (value at x) + 1 as i32
end fn

fn forward(x as ref of i32) returns nothing
    bump(x)
end fn

fn check() returns nothing
    var n as i32 = 1
    forward(ref to n)
    write n
end fn

check()
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success, "program failed: {stderr}");
    assert_eq!(stdout.trim(), "2", "stderr: {stderr}");
  }
}
