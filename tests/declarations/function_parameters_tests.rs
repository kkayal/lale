use lale::{LaleParser, Rule};
use pest::Parser;

/// Tests for function parameter passing: by-value (default), `copy`, and `ref`.
///
/// These verify the grammar accepts `ref` as a parameter modifier, and that the
/// runtime semantics match `doc/ARCHITECTURE.md` §5.14d (see also
/// `doc/lale.md` §Functions, "Parameter Passing"):
/// - the default (no modifier) and `copy` copy the argument by value, so
///   mutation inside the function is not visible to the caller;
/// - `ref` passes a mutable reference, so mutation is visible to the caller;
/// - an aggregate parameter with no modifier warns at the definition site,
///   while `copy`, `ref`, `pointer`, and primitive-vector parameters do not.

// ==================== GRAMMAR ====================

#[test]
fn test_fn_parameter_ref() {
  let result = LaleParser::parse(Rule::fn_parameter, "ref x as u32");
  assert!(result.is_ok());
}

#[test]
fn test_fn_parameter_ref_with_unit() {
  let result = LaleParser::parse(Rule::fn_parameter, "ref distance as f64 in <m>");
  assert!(result.is_ok());
}

#[test]
fn test_parameters_mixed_copy_and_ref() {
  let result = LaleParser::parse(Rule::parameters, "copy a as u32, ref b as f64");
  assert!(result.is_ok());
}

#[test]
fn test_ref_keyword_is_distinct_from_copy() {
  assert!(LaleParser::parse(Rule::kw_ref, "ref").is_ok());
  assert!(LaleParser::parse(Rule::kw_ref, "copy").is_err());
  assert!(LaleParser::parse(Rule::kw_copy, "ref").is_err());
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
  fn test_ref_mutation_visible() {
    let code = r#"
fn double(ref x as i32) returns nothing
    x = x * 2
end fn

var n as i32 = 21
double(n)
write n
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success);
    assert_eq!(stdout.trim(), "42");
    assert!(
      !stderr.contains("copied by value"),
      "`ref` should not warn, got: {stderr}"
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
      stderr.contains("A struct or enum has no read-only handle"),
      "a struct has no read-only handle and the warning must say so, got: {stderr}"
    );
    assert!(
      stderr.contains("fn show(ref p as Point)"),
      "the struct advice must offer the writable `ref`, got: {stderr}"
    );
    assert!(
      !stderr.contains("readonly ref of Point"),
      "`readonly ref` is not defined for a struct, got: {stderr}"
    );
  }

  /// The advice printed for a struct parameter is directly usable: the `ref`
  /// form it suggests compiles and lets the callee mutate the caller's value,
  /// without the by-value copy warning.
  #[test]
  fn test_struct_ref_parameter_advice_is_usable() {
    let code = r#"
type Point
    x as i32
    y as i32
end type

fn bump(ref p as Point) returns nothing
    p.x = p.x + 1 as i32
end fn

fn check() returns nothing
    var p as Point = Point(1, 2)
    bump(p)
    write p.x
end fn

check()
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(success, "the `ref` advice must compile: {stderr}");
    assert_eq!(stdout.trim(), "2", "stderr: {stderr}");
    assert!(
      !stderr.contains("copied by value"),
      "`ref` must not trigger the copy warning, got: {stderr}"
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
      !stderr.contains("fn echo(ref s as text)"),
      "`ref` on a text buys nothing (it cannot be rebound), got: {stderr}"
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

fn set_x(ref p as Point) returns nothing
    p = Point(99, 2)
end fn

var p as Point = Point(1, 2)
set_x(p)
write p.x
"#;
    let (stdout, _stderr, success) = run_lale(code);
    assert!(success);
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

  /// A `ref` dynamic-array parameter aliases the caller's array: element writes
  /// inside the callee are visible to the caller (LDP-0003 §3.1.4).
  #[test]
  fn test_array_ref_parameter_aliases_the_caller() {
    let code = r#"
fn mutate(ref arr as array of i32) returns nothing
    arr[1] = 99
end fn

var a as array of i32 = [1, 2, 3]
mutate(a)
write a[1]
"#;
    let (stdout, stderr, success) = run_lale(code);
    assert!(
      success,
      "a `ref` array parameter must be accepted: {stderr}"
    );
    assert_eq!(
      stdout.trim(),
      "99",
      "a `ref` parameter must write the caller's element; stderr: {stderr}"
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
}
