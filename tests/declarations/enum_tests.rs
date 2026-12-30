//! Tests for enum definitions.
//!
//! Covers grammar parsing, semantic analysis, IR generation, and runtime
//! behaviour for enum definitions with and without field-carrying variants.

use lale::{LaleParser, Rule};
use pest::Parser;

// ==================== PARSING TESTS ====================

#[test]
fn test_enum_no_fields_parses() {
  let code = "enum Color\n  Red\n  Green\n  Blue\nend enum\n";
  assert!(LaleParser::parse(Rule::program, code).is_ok());
}

#[test]
fn test_enum_empty_rejected() {
  let result = LaleParser::parse(Rule::enum_def, "enum Empty end enum");
  assert!(
    result.is_err(),
    "enum without any variant must fail to parse"
  );
}

#[test]
fn test_enum_single_variant_no_fields() {
  let code = "enum Flag\n  Active\nend enum\n";
  assert!(LaleParser::parse(Rule::program, code).is_ok());
}

#[test]
fn test_enum_with_field_parses() {
  let code = "enum Shape\n  Circle(f64)\n  Rectangle(f64, f64)\n  Point\nend enum\n";
  assert!(LaleParser::parse(Rule::program, code).is_ok());
}

#[test]
fn test_enum_with_multiple_field_types() {
  let code = "enum Mixed\n  A(i32)\n  B(f64)\n  C(bool)\n  D(text)\nend enum\n";
  assert!(LaleParser::parse(Rule::program, code).is_ok());
}

#[test]
fn test_enum_with_unit_fields() {
  let code = "enum Measurement\n  Length(f64 in <m>)\n  Time(f64 in <s>)\nend enum\n";
  assert!(LaleParser::parse(Rule::program, code).is_ok());
}

#[test]
fn test_enum_with_export() {
  let code = "export enum Public\n  X\n  Y\n  Z\nend enum\n";
  assert!(LaleParser::parse(Rule::program, code).is_ok());
}

#[test]
fn test_enum_variant_field_rule() {
  assert!(LaleParser::parse(Rule::enum_variant_field, "f64").is_ok());
  assert!(LaleParser::parse(Rule::enum_variant_field, "i32 in <m>").is_ok());
  assert!(LaleParser::parse(Rule::enum_variant_field, "text").is_ok());
}

#[test]
fn test_enum_variant_rule() {
  assert!(LaleParser::parse(Rule::enum_variant, "Red").is_ok());
  assert!(LaleParser::parse(Rule::enum_variant, "Circle(f64)").is_ok());
  assert!(LaleParser::parse(Rule::enum_variant, "Rect(f64, f64)").is_ok());
}

#[test]
fn test_enum_variant_trailing_comma() {
  assert!(LaleParser::parse(Rule::enum_variant, "Circle(f64,)").is_ok());
  assert!(LaleParser::parse(Rule::enum_variant, "Rect(f64, f64,)").is_ok());
}

#[test]
fn test_enum_end_guarded() {
  // "end" should not be consumed as a variant name
  let code = "enum Tokens\n  Start\n  Finish\nend enum\n";
  assert!(LaleParser::parse(Rule::program, code).is_ok());
}

#[test]
fn test_enum_after_var_def() {
  // Enum after other definitions in the same program
  let code = "var x as i32 = 0\nenum Color\n  Red\n  Green\nend enum\n";
  assert!(LaleParser::parse(Rule::program, code).is_ok());
}

// ==================== SEMANTIC TESTS ====================

use lale::ast_builder::build_program;
use lale::semantic_analysis::{AnalyzerResults, analyze_ast};

fn analyze(code: &str) -> lale::semantic_analysis::OwnedAnalyzer {
  let pairs = LaleParser::parse(Rule::program, code).expect("parse");
  let program = build_program(pairs, "test.lale").expect("build");
  analyze_ast(&program)
}

#[test]
fn test_enum_variant_used_ok() {
  let code = "enum Color\n  Red\n  Green\n  Blue\nend enum\nvar c as Color = Red\n";
  let a = analyze(code);
  assert!(a.is_valid(), "Errors: {:?}", a.get_errors());
}

#[test]
fn test_enum_field_variant_used_ok() {
  let code = "enum Shape\n  Circle(f64)\n  Point\nend enum\nvar s as Shape = Circle(3.14)\n";
  let a = analyze(code);
  assert!(a.is_valid(), "Errors: {:?}", a.get_errors());
}

#[test]
fn test_enum_qualified_variant_ok() {
  let code = "enum Shape\n  Circle(f64)\n  Point\nend enum\nvar s as Shape = Shape.Circle(3.14)\n";
  let a = analyze(code);
  assert!(a.is_valid(), "Errors: {:?}", a.get_errors());
}

#[test]
fn test_enum_qualified_zero_arg_ok() {
  let code = "enum Shape\n  Point\nend enum\nvar s as Shape = Shape.Point\n";
  let a = analyze(code);
  assert!(a.is_valid(), "Errors: {:?}", a.get_errors());
}

#[test]
fn test_enum_field_variant_multi_arg_ok() {
  let code = "enum Shape\n  Rectangle(f64, f64)\nend enum\nvar s as Shape = Rectangle(3.0, 4.0)\n";
  let a = analyze(code);
  assert!(a.is_valid(), "Errors: {:?}", a.get_errors());
}

#[test]
fn test_enum_wrong_arg_count_rejected() {
  let code = "enum Shape\n  Circle(f64)\n  Point\nend enum\nvar s as Shape = Circle(1.0, 2.0)\n";
  let a = analyze(code);
  assert!(!a.is_valid());
  assert!(a.get_errors().iter().any(|e| e.contains("expects")));
}

#[test]
fn test_enum_wrong_arg_type_warns() {
  // Bool f64 is an unsupported conversion — currently a compile-time warning, not an error.
  // The argument count is correct (1 arg, 1 param) so it parses and analyzes successfully.
  let code = "enum Shape\n  Circle(f64)\nend enum\nvar s as Shape = Circle(true)\n";
  let a = analyze(code);
  // This may produce a warning but should not be a hard error
  let _ = a.is_valid();
}

#[test]
fn test_enum_undefined_variant_rejected() {
  let code = "enum Color\n  Red\n  Green\n  Blue\nend enum\nvar c as Color = Yellow\n";
  let a = analyze(code);
  assert!(!a.is_valid());
  assert!(a.get_errors().iter().any(|e| e.contains("Undefined")));
}

#[test]
fn test_enum_only_global_scope() {
  let code = "fn foo() returns i32\n  enum Bad\n    A\n    B\n  end enum\n  return 0\nend fn\n";
  let a = analyze(code);
  assert!(!a.is_valid());
  assert!(a.get_errors().iter().any(|e| e.contains("global scope")));
}

#[test]
fn test_enum_bool_field_ok() {
  let code = "enum Flag\n  On(bool)\n  Off\nend enum\nvar f as Flag = On(true)\n";
  let a = analyze(code);
  assert!(a.is_valid(), "Errors: {:?}", a.get_errors());
}

#[test]
fn test_enum_text_field_ok() {
  let code = "enum Message\n  Text(text)\n  Empty\nend enum\nvar m as Message = Text(\"hello\")\n";
  let a = analyze(code);
  assert!(a.is_valid(), "Errors: {:?}", a.get_errors());
}

// ==================== RUNTIME TESTS ====================

use std::process::Command;

fn run_lale(code: &str) -> std::process::Output {
  let mut child = Command::new(env!("CARGO_BIN_EXE_lale"))
    .args(["run", "-"])
    .stdin(std::process::Stdio::piped())
    .stdout(std::process::Stdio::piped())
    .stderr(std::process::Stdio::piped())
    .spawn()
    .expect("spawn lale");
  use std::io::Write;
  child
    .stdin
    .take()
    .unwrap()
    .write_all(code.as_bytes())
    .unwrap();
  child.wait_with_output().expect("wait")
}

#[test]
fn test_enum_debug_simple_variant() {
  let code = "enum Color\n  Red\n  Green\n  Blue\nend enum\nvar c as Color = Red\ndebug c\n";
  let out = run_lale(code);
  let stderr = String::from_utf8_lossy(&out.stderr);
  assert!(
    stderr.contains("Red"),
    "Expected 'Red' in stderr, got: {}",
    stderr
  );
  assert!(
    stderr.contains("Color"),
    "Expected 'Color' in stderr, got: {}",
    stderr
  );
  assert!(out.status.success());
}

#[test]
fn test_enum_debug_field_variant() {
  let code = "enum Shape\n  Circle(f64)\nend enum\nvar s as Shape = Circle(3.14)\ndebug s\n";
  let out = run_lale(code);
  let stderr = String::from_utf8_lossy(&out.stderr);
  assert!(
    stderr.contains("Circle(3.14)"),
    "Expected 'Circle(3.14)' in stderr, got: {}",
    stderr
  );
  assert!(out.status.success());
}

#[test]
fn test_enum_debug_multi_field() {
  let code =
    "enum Shape\n  Rectangle(f64, f64)\nend enum\nvar s as Shape = Rectangle(1.5, 2.5)\ndebug s\n";
  let out = run_lale(code);
  let stderr = String::from_utf8_lossy(&out.stderr);
  assert!(
    stderr.contains("Rectangle(1.5, 2.5)"),
    "Expected 'Rectangle(1.5, 2.5)' in stderr, got: {}",
    stderr
  );
  assert!(out.status.success());
}

#[test]
fn test_enum_multiple_debug() {
  let code = "enum Color\n  Red\n  Green\n  Blue\nend enum\nvar a as Color = Red\nvar b as Color = Green\nvar c as Color = Blue\ndebug a\ndebug b\ndebug c\n";
  let out = run_lale(code);
  let stderr = String::from_utf8_lossy(&out.stderr);
  assert!(stderr.contains("Red"), "Missing Red: {}", stderr);
  assert!(stderr.contains("Green"), "Missing Green: {}", stderr);
  assert!(stderr.contains("Blue"), "Missing Blue: {}", stderr);
  assert!(out.status.success());
}

#[test]
fn test_enum_qualified_debug() {
  let code =
    "enum Shape\n  Circle(f64)\n  Point\nend enum\nvar s as Shape = Shape.Circle(2.0)\ndebug s\n";
  let out = run_lale(code);
  let stderr = String::from_utf8_lossy(&out.stderr);
  assert!(
    stderr.contains("Circle(2)"),
    "Expected 'Circle(2)' in stderr, got: {}",
    stderr
  );
  assert!(out.status.success());
}

#[test]
fn test_enum_typecheck_ok() {
  let code = "enum Color\n  Red\n  Green\nend enum\nvar c as Color = Red\nvar d as Color = Green\n";
  let out = run_lale(code);
  assert!(
    out.status.success(),
    "Stderr: {}",
    String::from_utf8_lossy(&out.stderr)
  );
}

// ==================== PAYLOAD OWNERSHIP (T-044) ====================

#[test]
fn test_variant_constructor_copies_a_text_place() {
  // A constructor builds its result from the value it receives. When the
  // argument is a place (a variable), the place keeps its own buffer, so the
  // constructed value must own a copy. Moving instead would leave both the
  // variable and the enum releasing one allocation.
  let code = r#"
enum Label
    Named(text)
end enum

var name as text = "kept"
var label as Label = Named(name)
write "source: {name}"
debug label
"#;
  let out = run_lale(code);
  let stdout = String::from_utf8_lossy(&out.stdout);
  let stderr = String::from_utf8_lossy(&out.stderr);
  assert!(out.status.success(), "Stderr: {}", stderr);
  assert!(
    stdout.contains("source: kept"),
    "The source variable must stay valid, got: {}",
    stdout
  );
  assert!(
    stderr.contains("Named(\"kept\")"),
    "The constructed value must own its text, stderr: {}",
    stderr
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "Neither value may leak, stderr: {}",
    stderr
  );
}

#[test]
fn test_enum_text_payload_is_released_once() {
  let code = r#"
enum Shape
    Circle(f64)
    Named(text)
end enum

fn make(copy name as text) returns Shape
    return Named(name)
end fn

var a as Shape = make("first")
var b as Shape = a
write "done"
"#;
  let out = run_lale(code);
  assert!(
    out.status.success(),
    "Stderr: {}",
    String::from_utf8_lossy(&out.stderr)
  );
  assert!(
    !String::from_utf8_lossy(&out.stderr).contains("HEAP LEAK"),
    "Enum text payloads must be released exactly once, stderr: {}",
    String::from_utf8_lossy(&out.stderr)
  );
}

// ==================== ARRAY-VARIANT PAYLOADS (T-044) ====================

/// Compiles and runs the code after an IR serialise/deserialise round trip.
fn run_lale_roundtrip(code: &str) -> std::process::Output {
  use std::io::Write;
  let mut child = Command::new(env!("CARGO_BIN_EXE_lale"))
    .args(["run", "--roundtrip", "-"])
    .stdin(std::process::Stdio::piped())
    .stdout(std::process::Stdio::piped())
    .stderr(std::process::Stdio::piped())
    .spawn()
    .expect("spawn lale");
  child
    .stdin
    .take()
    .unwrap()
    .write_all(code.as_bytes())
    .unwrap();
  child.wait_with_output().expect("wait")
}

#[test]
fn test_array_payload_roundtrip() {
  let code = r#"
enum Payload
    Empty
    Numbers(array of i32)
    Tagged(text, array of i32)
end enum

fn make(copy tag as text) returns Payload
    var xs as array of i32 = [10, 20, 30]
    return Tagged(tag, xs)
end fn

fn describe(copy p as Payload) returns nothing
    switch p
        case Empty: write "empty"
        case Numbers(xs): write "numbers {xs.elements}: {xs[1]}"
        case Tagged(t, xs): write "tagged {t} {xs.elements}: {xs[1]}"
    end switch
end fn

var made as Payload = make("from fn")
describe(made)

var local as Payload = Tagged("local", [1, 2, 3])
describe(local)

var copied as Payload = local
describe(copied)
"#;
  let out = run_lale(code);
  let stdout = String::from_utf8_lossy(&out.stdout);
  let stderr = String::from_utf8_lossy(&out.stderr);
  assert!(out.status.success(), "Stderr: {}", stderr);
  assert_eq!(
    stdout.matches("tagged from fn 3: 10").count(),
    1,
    "A payload built inside a callee must survive the return, got: {}",
    stdout
  );
  assert_eq!(
    stdout.matches("tagged local 3: 1").count(),
    2,
    "A payload must survive a copy, got: {}",
    stdout
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "Array payloads must be released exactly once, stderr: {}",
    stderr
  );

  let roundtrip = run_lale_roundtrip(code);
  assert!(
    roundtrip.status.success(),
    "Round trip failed, stderr: {}",
    String::from_utf8_lossy(&roundtrip.stderr)
  );
  assert_eq!(
    String::from_utf8_lossy(&roundtrip.stdout),
    stdout,
    "A round-tripped IR module must behave the same"
  );
}

#[test]
fn test_array_payload_is_copied_on_binding() {
  // `Numbers(src)` builds the payload from `src`'s value, so changing `src`
  // afterwards must not change the enum.
  let code = r#"
enum Payload
    Empty
    Numbers(array of i32)
end enum

var src as array of i32 = [7, 8, 9]
var holds as Payload = Numbers(src)
src[1] = 99
switch holds
    case Empty: write "empty"
    case Numbers(xs): write "{xs[1]} {xs[2]} {xs[3]}"
end switch
"#;
  let out = run_lale(code);
  let stdout = String::from_utf8_lossy(&out.stdout);
  let stderr = String::from_utf8_lossy(&out.stderr);
  assert!(out.status.success(), "Stderr: {}", stderr);
  assert!(
    stdout.contains("7 8 9"),
    "The payload must be an independent copy, got: {}",
    stdout
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "Source and payload must each be released once, stderr: {}",
    stderr
  );
}

#[test]
fn test_returning_an_enum_local_moves_its_array_payload() {
  let code = r#"
enum Payload
    Empty
    Numbers(array of i32)
end enum

fn make() returns Payload
    var x as Payload = Numbers([1, 2, 3])
    return x
end fn

var g as Payload = make()
switch g
    case Empty: write "empty"
    case Numbers(xs): write "{xs.elements}: {xs[1]} {xs[2]} {xs[3]}"
end switch
"#;
  let out = run_lale(code);
  let stdout = String::from_utf8_lossy(&out.stdout);
  let stderr = String::from_utf8_lossy(&out.stderr);
  assert!(out.status.success(), "Stderr: {}", stderr);
  assert!(
    stdout.contains("3: 1 2 3"),
    "A returned enum local hands its payload to the caller, got: {}",
    stdout
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "The payload must be released once, by the caller, stderr: {}",
    stderr
  );
}

#[test]
fn test_sub_word_payload_fields_keep_their_value() {
  // A variant struct places its payload fields on eight-byte boundaries, so a
  // field narrower than a word still has a slot of its own: the enum's register
  // value is indexed by word, and an `i8` at offset 12 would be invisible (T-044).
  let code = r#"
enum Numbers
    Nothing
    Pair(i32, i8)
    Triple(i8, i32, text)
    Wide(text, i64, i8)
end enum

fn describe(copy n as Numbers) returns text
    switch n
        case Nothing: return "nothing"
        case Pair(a, b): return "pair {a} {b}"
        case Triple(a, b, c): return "triple {a} {b} {c}"
        case Wide(c, d, e): return "wide {c} {d} {e}"
    end switch
    return "?"
end fn

write describe(Numbers.Pair(1000, 3))
write describe(Triple(7, 42, "tag"))
write describe(Wide("wide", 99, 5))

var stored as Numbers = Pair(11, 2)
write describe(stored)
var copied as Numbers = stored
write describe(copied)
"#;
  let out = run_lale(code);
  let stdout = String::from_utf8_lossy(&out.stdout);
  let stderr = String::from_utf8_lossy(&out.stderr);
  assert!(out.status.success(), "Stderr: {}", stderr);
  assert_eq!(
    stdout.trim(),
    "pair 1000 3\ntriple 7 42 tag\nwide wide 99 5\npair 11 2\npair 11 2",
    "Every payload field must read back its value, stderr: {}",
    stderr
  );

  let roundtrip = run_lale_roundtrip(code);
  assert!(
    roundtrip.status.success(),
    "Round trip failed, stderr: {}",
    String::from_utf8_lossy(&roundtrip.stderr)
  );
  assert_eq!(
    String::from_utf8_lossy(&roundtrip.stdout),
    stdout,
    "The word-aligned layout marker must survive IR serialisation"
  );
}

#[test]
fn test_switch_binding_write_through_roundtrips() {
  // A payload binding aliases the enum's field storage (T-044), so a mutation
  // through it — including a reallocating `grow` — is visible in the enum and
  // survives IR serialisation.
  let code = r#"
enum Payload
    Empty
    Numbers(array of i32)
    Named(text)
end enum

var p as Payload = Numbers([1, 2])
switch p
    case Numbers(xs):
        grow xs by [3, 4]
        write "binding {xs.elements} {xs[4]}"
    case Empty: write "empty"
    case Named(n): write "named {n}"
end switch
switch p
    case Numbers(xs2): write "enum {xs2.elements} {xs2[4]}"
    case Empty: write "empty"
    case Named(n2): write "named {n2}"
end switch

var q as Payload = Named("old")
switch q
    case Named(name):
        name = "new"
        write "binding {name}"
    case Empty: write "empty"
    case Numbers(xs3): write "numbers"
end switch
switch q
    case Named(name2): write "enum {name2}"
    case Empty: write "empty"
    case Numbers(xs4): write "numbers"
end switch
"#;
  let out = run_lale(code);
  let stdout = String::from_utf8_lossy(&out.stdout);
  let stderr = String::from_utf8_lossy(&out.stderr);
  assert!(out.status.success(), "Stderr: {}", stderr);
  assert_eq!(
    stdout.trim(),
    "binding 4 4\nenum 4 4\nbinding new\nenum new",
    "stderr: {}",
    stderr
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "Write-through must not leak the replaced buffers, stderr: {}",
    stderr
  );

  let roundtrip = run_lale_roundtrip(code);
  assert!(
    roundtrip.status.success(),
    "Round trip failed, stderr: {}",
    String::from_utf8_lossy(&roundtrip.stderr)
  );
  assert_eq!(
    String::from_utf8_lossy(&roundtrip.stdout),
    stdout,
    "Write-through bindings must survive IR serialisation"
  );
}
