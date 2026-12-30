//! Acceptance tests for LDP-0014 output formatting.

use std::io::Write;
use std::process::{Command, Stdio};

fn run_lale_args(code: &str, extra: &[&str]) -> (String, String, bool) {
  let mut child = Command::new(env!("CARGO_BIN_EXE_lale"))
    .current_dir(env!("CARGO_MANIFEST_DIR"))
    .args(["run", "-", "--no-color"])
    .args(extra)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .expect("Failed to spawn lale");
  {
    let mut stdin = child.stdin.take().expect("Failed to open stdin");
    stdin
      .write_all(code.as_bytes())
      .expect("Failed to write to stdin");
  }
  let output = child.wait_with_output().expect("Failed to wait on child");
  (
    String::from_utf8_lossy(&output.stdout).to_string(),
    String::from_utf8_lossy(&output.stderr).to_string(),
    output.status.success(),
  )
}

fn run_lale(code: &str) -> (String, String, bool) {
  run_lale_args(code, &[])
}

fn assert_ok(code: &str) -> String {
  let (stdout, stderr, ok) = run_lale(code);
  assert!(ok, "program failed: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "formatting leaked memory: {stderr}"
  );
  stdout
}

fn assert_semantic_error(code: &str, needle: &str) {
  let (_, stderr, ok) = run_lale(code);
  assert!(!ok, "expected failure but program succeeded");
  assert!(
    stderr.contains(needle),
    "expected '{needle}' in stderr, got: {stderr}"
  );
}

// ==================== Grammar, positions, precedence, diagnostics ====================

#[test]
fn format_clause_allowed_positions_and_keywords_as_identifiers() {
  let code = r#"
var width as i32 = 7
var places as i32 = 2
var limit as i32 = 3
var group as i32 = 2
var summary as i32 = 1
var decimal as i32 = 1
var hexadecimal as i32 = 1
var scientific as i32 = 1
fn check() returns nothing
    write "{width format width 4}"
    write "{width as text format width 4}"
    var t as text = width as text format width 4
    write t
    write inline "{places}"
    debug width
end fn
check()
"#;
  let (stdout, stderr, ok) = run_lale(code);
  assert!(ok, "program failed: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "leaked: {stderr}");
  assert_eq!(stdout, "   7\n   7\n   7\n2");
  assert!(
    stderr.contains("DEBUG: width = 7 as i32"),
    "debug output missing: {stderr}"
  );
}

#[test]
fn format_clause_rejected_outside_allowed_positions() {
  assert_semantic_error(
    "var a as i32 = 1\nvar b as i32 = 2\nvar t as text = (a format width 2) ~ \"x\"\n",
    "top-level value",
  );
  let (_, stderr, ok) =
    run_lale("var a as i32 = 1\nwrite \"{a as text format width 2 format width 3}\"\n");
  assert!(!ok, "a second format clause must be rejected");
  assert!(
    stderr.contains("grammar error") || stderr.contains("Parse error"),
    "expected parse rejection, got: {stderr}"
  );
  assert_semantic_error(
    "var a as i32 = 1\nwarn a format width 3\n",
    "top-level value",
  );
  assert_semantic_error(
    "var a as i32 = 1\nwrite \"{a format limit 2}\"\n",
    "not applicable",
  );
}

#[test]
fn format_clause_empty_list_is_parse_error() {
  let (_, stderr, ok) = run_lale("var a as i32 = 1\nwrite \"{a format}\"\n");
  assert!(!ok, "an empty format list must be rejected");
  assert!(
    stderr.contains("grammar error") || stderr.contains("Parse error"),
    "expected parse error, got: {stderr}"
  );
}

#[test]
fn precedence_examples_and_targeted_diagnostic() {
  let bad = r#"
fn check() returns nothing
    var a as i32 = 1
    var b as i32 = 2
    write "{a + b as text format width 6}"
end fn
check()
"#;
  let (_, stderr, ok) = run_lale(bad);
  assert!(!ok);
  assert!(
    stderr.contains("Did you mean `(a + b) as text format width 6`?"),
    "missing precedence hint: {stderr}"
  );

  let good = r#"
fn check() returns nothing
    var a as i32 = 1
    var b as text = "x"
    write "{(a as text format width 6) ~ b}"
    var c as i32 = 2
    write "{(a + c) as text format width 6}"
end fn
check()
"#;
  assert_eq!(assert_ok(good), "     1x\n     3\n");
}

// ==================== Numeric formatting ====================

#[test]
fn numeric_rounding_places_significant_and_zero() {
  let code = r#"
fn check() returns nothing
    var a as f64 = 2.5
    var b as f64 = 3.5
    var c as f64 = 9.99
    var d as f64 = -0.001
    var e as f64 = 1.2
    var f as f64 = 1234.5
    var g as f64 = 0.0000999999
    var z as f64 = 0.0
    var nz as f64 = -0.0
    write "{a format places 0}"
    write "{b format places 0}"
    write "{c format places 1}"
    write "{d format places 1}"
    write "{e format significant 4}"
    write "{f format significant 3}"
    write "{g format significant 1}"
    write "{z format significant 4}"
    write "{nz format significant 4}"
end fn
check()
"#;
  assert_eq!(
    assert_ok(code),
    "2\n4\n10.0\n-0.0\n1.200\n1230\n0.0001\n0\n-0\n"
  );
}

#[test]
fn numeric_scientific_and_explicit_zero_spellings() {
  let code = r#"
fn check() returns nothing
    var a as f64 = 1.23456e5
    var b as f64 = 1.0e5
    var z as f64 = 0.0
    var nz as f64 = -0.0
    write "{a format scientific, places 2}"
    write "{b format scientific, places 0}"
    write "{z format scientific}"
    write "{nz format scientific, places 2}"
    write "{z format scientific, significant 4}"
    write "{z format scientific, places 2}"
end fn
check()
"#;
  assert_eq!(
    assert_ok(code),
    "1.23e+05\n1e+05\n0e+00\n-0.00e+00\n0.000e+00\n0.00e+00\n"
  );
}

#[test]
fn numeric_grouping_fractional_and_scientific() {
  let code = r#"
fn check() returns nothing
    var f as f64 = 1234.5678
    var s as f64 = 1.23456e5
    var n as i32 = 1234
    var neg as i32 = -1234
    write "{f format group 2}"
    write "{s format scientific, places 4, group 2}"
    write "{n format width 8, padding zeros, group 3}"
    write "{neg format width 8, padding zeros, group 3}"
    write "{n format width 8, group 3}"
end fn
check()
"#;
  assert_eq!(
    assert_ok(code),
    "12 34.56 78\n1.23 46e+05\n0001 234\n-001 234\n   1 234\n"
  );
}

#[test]
fn numeric_signs_and_padding_order() {
  let code = r#"
fn check() returns nothing
    var p as i32 = 42
    var n as i32 = -42
    write "{p format sign plus, width 4, padding zeros}"
    write "{n format sign plus, width 4, padding zeros}"
    write "{p format sign space, width 4, padding zeros}"
    write "{n format sign space, width 4, padding zeros}"
    write "{p format width 4, left}"
    write "{p format width 4, center}"
    write "{p format width 4, center, padding spaces}"
end fn
check()
"#;
  assert_eq!(
    assert_ok(code),
    "+042\n-042\n 042\n-042\n42  \n 42 \n 42 \n"
  );
}

#[test]
fn numeric_minimum_signed_values_use_sign_magnitude() {
  let code = r#"
fn check() returns nothing
    var i8min as i8 = -128 as i8
    var i16min as i16 = -32768 as i16
    var i32min as i32 = -2147483648 as i32
    var i64min as i64 = -9223372036854775808 as i64
    write "{i8min format hexadecimal}"
    write "{i16min format hexadecimal}"
    write "{i32min format hexadecimal}"
    write "{i64min format hexadecimal}"
    write "{i8min format octal}"
    write "{i8min format binary}"
end fn
check()
"#;
  assert_eq!(
    assert_ok(code),
    "-80\n-8000\n-80000000\n-8000000000000000\n-200\n-10000000\n"
  );
}

#[test]
fn default_float_representation_is_unchanged() {
  let code = r#"
fn check() returns nothing
    var a as f64 = 21.0
    var b as f64 = 1.0e16
    var c as f64 = 0.00001
    var d as f64 = 1.0e308
    write a
    write b
    write c
    write d
end fn
check()
"#;
  assert_eq!(assert_ok(code), "21\n1e16\n1e-5\n1e308\n");
}

#[test]
fn significant_on_integer_is_rejected() {
  assert_semantic_error(
    "var a as i32 = 5\nwrite \"{a format significant 3}\"\n",
    "not applicable",
  );
}

// ==================== Binary, byte, summary ====================

#[test]
fn binary_and_byte_defaults_and_composite_quoting() {
  let code = r#"
type Packet
    data as binary
    flag as byte
end type
fn check() returns nothing
    var b as binary = 0x[0102AF]
    var a as byte = 0x[50]
    write b
    write a
    var p as Packet = Packet(0x[0102AF], 0x[50])
    write p
end fn
check()
"#;
  assert_eq!(
    assert_ok(code),
    "0102AF\n50\n{\"Packet\": {\"data\": \"0102AF\", \"flag\": \"50\"}}\n"
  );
}

#[test]
fn binary_group_limit_and_empty_cases() {
  let code = r#"
use all from std.full
fn check() returns nothing
    var b as binary = 0x[010203040506]
    write "{b format limit 5}"
    write "{b format limit 5, group 2}"
    write "{b format limit 6}"
    write "{b format group 2}"
    var empty as binary = binary(__lale_malloc(1 as u64), 0 as u64)
    write "{empty}"
    write "{empty format limit 0}"
    write "{b format limit 0}"
end fn
check()
"#;
  assert_eq!(
    assert_ok(code),
    "0102030405...\n0102 0304 05...\n010203040506\n0102 0304 0506\n\n\n...\n"
  );
}

#[test]
fn summary_counters_dedup_and_layout() {
  let code = r#"
type Inner
    a as binary
end type
type Outer
    inner as Inner
    b as binary
end type
fn check() returns nothing
    var b as binary = 0x[0102]
    var c as binary = 0x[0304]
    write "{b} {b format summary} {b}"
    write "{b format summary} {c format summary} {b format summary}"
    var inner as Inner = Inner(b)
    var outer as Outer = Outer(inner, b)
    write "{outer format summary}"
    write "{b format summary, width 35}"
    var frozen as text = b as text format summary
    write "{frozen}"
    write "{c format summary}"
end fn
check()
"#;
  let stdout = assert_ok(code);
  let mut lines = stdout.lines();
  assert_eq!(lines.next().unwrap(), "0102 binary object 1 (2 bytes) 0102");
  assert_eq!(
    lines.next().unwrap(),
    "binary object 1 (2 bytes) binary object 2 (2 bytes) binary object 1 (2 bytes)"
  );
  assert_eq!(
    lines.next().unwrap(),
    "{\"Outer\": {\"inner\": {\"Inner\": {\"a\": binary object 1 (2 bytes)}}, \"b\": binary object 1 (2 bytes)}}"
  );
  assert_eq!(lines.next().unwrap(), "          binary object 1 (2 bytes)");
  assert_eq!(lines.next().unwrap(), "binary object 1 (2 bytes)");
  assert_eq!(lines.next().unwrap(), "binary object 1 (2 bytes)");
}

#[test]
fn summary_rejected_on_text_byte_and_composite_without_binary() {
  assert_semantic_error(
    "var t as text = \"x\"\nwrite \"{t format summary}\"\n",
    "not applicable",
  );
  assert_semantic_error(
    "var a as byte = 0x[50]\nwrite \"{a format summary}\"\n",
    "not applicable",
  );
  assert_semantic_error(
    "type P\n  a as i32\nend type\nvar p as P = P(1)\nwrite \"{p format summary}\"\n",
    "not applicable",
  );
}

// ==================== Text, limit, unicode, width ====================

#[test]
fn text_limit_width_and_code_points() {
  let combining = "e\u{301}x";
  let code = format!(
    "fn check() returns nothing\n    \
     var t as text = \"abcde\"\n    \
     write \"{{t format limit 3}}\"\n    \
     write \"{{t format limit 3, width 8}}\"\n    \
     write \"{{t format width 8, left}}\"\n    \
     var combining as text = \"{combining}\"\n    \
     write \"|{{combining format width 4}}|\"\nend fn\ncheck()\n"
  );
  let stdout = assert_ok(&code);
  let lines: Vec<&str> = stdout.lines().collect();
  assert_eq!(lines[0], "abc...");
  assert_eq!(lines[1], "abc...  ");
  assert_eq!(lines[2], "abcde   ");
  assert_eq!(lines[3], "|e\u{301}x |");
}

#[test]
fn center_puts_odd_remainder_on_the_left() {
  let code = r#"
fn check() returns nothing
    var a as i32 = 42
    write "{a format width 5, center}"
end fn
check()
"#;
  assert_eq!(assert_ok(code), "  42 \n");
}

#[test]
fn padding_zeros_rejected_with_left_and_center() {
  assert_semantic_error(
    "var a as i32 = 1\nwrite \"{a format width 4, left, padding zeros}\"\n",
    "only valid with right alignment",
  );
  assert_semantic_error(
    "var a as i32 = 1\nwrite \"{a format width 4, center, padding zeros}\"\n",
    "only valid with right alignment",
  );
}

#[test]
fn padding_zeros_on_text_only_composite_is_rejected() {
  assert_semantic_error(
    "type P\n  a as text\nend type\nvar p as P = P(\"x\")\nwrite \"{p format width 6, padding zeros}\"\n",
    "not applicable",
  );
}

// ==================== Dynamic parameters ====================

#[test]
fn dynamic_parameter_validation() {
  assert_semantic_error(
    "var a as i32 = 1\nvar w as i32 = 3\nwrite \"{a format width w}\"\n",
    "unitless `u32` operand",
  );
  assert_semantic_error(
    "var a as i32 = 1\nwrite \"{a format width -1}\"\n",
    "non-negative `u32`",
  );
  assert_semantic_error(
    "var a as f64 = 1.0\nwrite \"{a format significant 0}\"\n",
    "constant `significant 0`",
  );
  assert_semantic_error(
    "var a as i32 = 12\nwrite \"{a format group (4 - 4)}\"\n",
    "constant `group 0`",
  );
  let runtime = r#"
fn f(g as u32) returns nothing
    var a as i32 = 12
    write "{a format group (g - g)}"
end fn
f(0)
"#;
  let (_, stderr, ok) = run_lale(runtime);
  assert!(!ok);
  assert!(
    stderr.contains("requires a value of at least 1 (got 0)"),
    "expected runtime group-0 error, got: {stderr}"
  );
}

#[test]
fn computed_significant_zero_and_large_width_fail_at_runtime() {
  let sig = r#"
fn f(n as u32) returns nothing
    var a as f64 = 1.5
    write "{a format significant (n - n)}"
end fn
f(2)
"#;
  let (_, stderr, ok) = run_lale(sig);
  assert!(!ok);
  assert!(
    stderr.contains("requires a value of at least 1 (got 0)"),
    "stderr: {stderr}"
  );

  for code in [
    "var a as i32 = 1\nwrite \"{a format width 4294967295}\"\n",
    "var f as f64 = 1.0\nwrite \"{f format places 4294967295}\"\n",
    "var f as f64 = 1.0\nwrite \"{f format significant 4294967295}\"\n",
  ] {
    let (_, stderr, ok) = run_lale(code);
    assert!(
      !ok,
      "an oversized formatting request must fail; stderr: {stderr}"
    );
    assert!(
      stderr.contains("exceeds the supported limit") || stderr.contains("exceeds the supported"),
      "expected resource error, got: {stderr}"
    );
  }
}

// ==================== Composites, enums, arrays, lexicons ====================

#[test]
fn composite_formatting_applies_applicable_modifiers_recursively() {
  let code = r#"
type Row
    name as text
    count as i32
    data as binary
end type
fn check() returns nothing
    var r as Row = Row("abc", 255, 0x[0102])
    write "{r format width 6}"
    write "{r format hexadecimal}"
    write "{r format limit 2}"
end fn
check()
"#;
  assert_eq!(
    assert_ok(code),
    "{\"Row\": {\"name\": \"abc   \", \"count\":    255, \"data\": \"  0102\"}}\n\
{\"Row\": {\"name\": \"abc\", \"count\": FF, \"data\": \"0102\"}}\n\
{\"Row\": {\"name\": \"ab...\", \"count\": 255, \"data\": \"0102\"}}\n"
  );
}

#[test]
fn composite_modifier_operand_evaluated_once_per_clause() {
  let code = r#"
var calls as i32 = 3
fn next_limit() returns u32
    calls = calls + 1 as i32
    return 2
end fn
type Row
    a as text
    b as text
end type
fn check() returns nothing
    var r as Row = Row("abcd", "efgh")
    write "{r format limit next_limit()}"
    write calls
end fn
check()
"#;
  assert_eq!(
    assert_ok(code),
    "{\"Row\": {\"a\": \"ab...\", \"b\": \"ef...\"}}\n4\n"
  );
}

#[test]
fn composite_rejects_modifier_applying_to_no_embedded_value() {
  assert_semantic_error(
    "type P\n  a as i32\n  b as text\nend type\nvar p as P = P(1, \"x\")\nwrite \"{p format summary}\"\n",
    "not applicable",
  );
  assert_semantic_error(
    "type P\n  a as text\n  b as text\nend type\nvar p as P = P(\"x\", \"y\")\nwrite \"{p format hexadecimal}\"\n",
    "not applicable",
  );
}

#[test]
fn composite_text_width_and_limit_exclude_quotes() {
  let code = r#"
type P
    a as text
end type
fn check() returns nothing
    var p as P = P("abcd")
    write "{p format width 6}"
    write "{p format limit 1}"
end fn
check()
"#;
  assert_eq!(
    assert_ok(code),
    "{\"P\": {\"a\": \"abcd  \"}}\n{\"P\": {\"a\": \"a...\"}}\n"
  );
}

#[test]
fn composite_as_text_matches_write_and_escapes_text() {
  let code = r#"
type P
    a as text
end type
fn check() returns nothing
    var p as P = P("a\"b\\c\n")
    write p
    write p as text
end fn
check()
"#;
  let stdout = assert_ok(code);
  let lines: Vec<&str> = stdout.lines().collect();
  assert_eq!(lines[0], lines[1]);
  assert_eq!(lines[0], "{\"P\": {\"a\": \"a\\\"b\\\\c\\n\"}}");
}

#[test]
fn enum_rendering_bare_payload_single_multi_and_quoted() {
  let code = r#"
enum Shape
    Circle(f64)
    Box(text, binary, byte)
    Pair(i32, i32)
    Point
end enum
fn check() returns nothing
    var c as Shape = Circle(3.14)
    var p as Shape = Point
    var b as Shape = Box("hi", 0x[0102], 0x[50])
    var two as Shape = Pair(1, 2)
    write c
    write c as text
    write p
    write b
    write two
    write "{c format places 1}"
end fn
check()
"#;
  assert_eq!(
    assert_ok(code),
    "Circle(3.14)\nCircle(3.14)\nPoint\nBox(\"hi\", \"0102\", \"50\")\nPair(1, 2)\nCircle(3.1)\n"
  );
}

#[test]
fn enum_modifier_recurses_to_applicable_payload_fields() {
  let code = r#"
enum E
    V(i32)
    T(text)
end enum
fn check() returns nothing
    var v as E = V(255)
    var t as E = T("abcd")
    write "{v format hexadecimal}"
    write "{t format limit 2}"
end fn
check()
"#;
  assert_eq!(assert_ok(code), "V(FF)\nT(\"ab...\")\n");
}

#[test]
fn array_elements_quote_binary_and_byte_and_apply_modifiers() {
  let code = r#"
fn check() returns nothing
    var bs as array of byte = [0x[50], 0x[0A]]
    write bs
    var xs as array of binary = [0x[0102], 0x[0304]]
    write xs
    var nums as array of i32 = [255, 16]
    write "{nums format hexadecimal}"
    write "{xs format limit 1}"
end fn
check()
"#;
  assert_eq!(
    assert_ok(code),
    "[\"50\", \"0A\"]\n[\"0102\", \"0304\"]\n[FF, 10]\n[\"01...\", \"03...\"]\n"
  );
}

#[test]
fn lexicon_static_applicability_from_value_type() {
  let good = r#"
fn check() returns nothing
    var lex as lexicon of text to i32 = {}
    write "{lex format hexadecimal}"
    var other as lexicon of text to i32 = {"a": 255}
    write other
    write "{other format hexadecimal}"
end fn
check()
"#;
  assert_eq!(assert_ok(good), "{}\n{\"a\": 255}\n{\"a\": FF}\n");

  assert_semantic_error(
    "var lex as lexicon of text to text = {}\nwrite \"{lex format hexadecimal}\"\n",
    "not applicable",
  );
}

// ==================== Optionals ====================

#[test]
fn optional_present_absent_and_static_applicability() {
  let code = r#"
fn check() returns nothing
    var present as i32? = 7 as i32
    var absent as i32? = nothing
    write "{present format width 6}"
    write "{absent format width 9}"
    var text_opt as text? = "abcdef"
    write "{text_opt format limit 3}"
    var absent_text as text? = nothing
    write "{absent_text format limit 3}"
end fn
check()
"#;
  let stdout = assert_ok(code);
  let lines: Vec<&str> = stdout.lines().collect();
  assert_eq!(lines[0], "     7");
  assert_eq!(lines[1], "nothing  ");
  assert_eq!(lines[2], "abc...");
  assert_eq!(lines[3], "not...");
}

#[test]
fn optional_limit_on_integer_rejected() {
  assert_semantic_error(
    "var a as i32? = 1 as i32\nwrite \"{a format limit 2}\"\n",
    "not applicable",
  );
}

#[test]
fn optional_present_and_absent_alignment_jitter_is_intentional() {
  let code = r#"
fn check() returns nothing
    var present as i32? = 7 as i32
    var absent as i32? = nothing
    write "{present format width 10}"
    write "{absent format width 10}"
end fn
check()
"#;
  assert_eq!(assert_ok(code), "         7\nnothing   \n");
}

#[test]
fn combined_optional_composite_limit() {
  let code = r#"
type P
    i as i32?
    t as text?
    b as binary?
end type
fn check() returns nothing
    var oi as i32? = 123456 as i32
    var ot as text? = "hello world"
    var ob as binary? = 0x[010203040506]
    var p as P = P(oi, ot, ob)
    write "{p format limit 5}"
    var ni as i32? = nothing
    var nt as text? = nothing
    var nb as binary? = nothing
    var q as P = P(ni, nt, nb)
    write "{q format limit 5}"
end fn
check()
"#;
  assert_eq!(
    assert_ok(code),
    "{\"P\": {\"i\": 123456, \"t\": \"hello...\", \"b\": \"0102030405...\"}}\n\
{\"P\": {\"i\": nothing, \"t\": nothi..., \"b\": nothi...}}\n"
  );

  assert_semantic_error(
    "type Q\n  i as i32?\nend type\nfn f() returns nothing\n  var oi as i32? = 1 as i32\n  var q as Q = Q(oi)\n  write \"{q format limit 2}\"\nend fn\nf()\n",
    "not applicable",
  );
}

// ==================== References and pointers ====================

#[test]
fn references_read_through_with_target_modifiers() {
  let code = r#"
fn check() returns nothing
    var x as i32 = 255
    var r as ref of i32 = ref to x
    write "{r format hexadecimal, width 4}"
end fn
check()
"#;
  assert_eq!(assert_ok(code), "  FF\n");
}

#[test]
fn pointer_non_debug_forms_are_rejected_with_debug_hint() {
  let programs = [
    "fn f() returns nothing\n  var x as i32 = 1\n  var p as pointer = pointer to x\n  write p\nend fn\nf()\n",
    "fn f() returns nothing\n  var x as i32 = 1\n  var p as pointer = pointer to x\n  var t as text = p as text\nend fn\nf()\n",
    "fn f() returns nothing\n  var x as i32 = 1\n  var p as pointer = pointer to x\n  write \"{p}\"\nend fn\nf()\n",
    "fn f() returns nothing\n  var x as i32 = 1\n  var p as pointer = pointer to x\n  var op as pointer? = p\n  write \"{op}\"\nend fn\nf()\n",
    "fn f() returns nothing\n  var x as i32 = 1\n  var p as pointer = pointer to x\n  var rp as ref of pointer = ref to p\n  write \"{rp}\"\nend fn\nf()\n",
    "type P\n  ptr as pointer\nend type\nfn f() returns nothing\n  var x as i32 = 1\n  var p as pointer = pointer to x\n  var s as P = P(p)\n  write s\nend fn\nf()\n",
  ];
  for program in programs {
    assert_semantic_error(program, "`pointer` values are printed with `debug`");
  }
}

#[test]
fn debug_pointer_representation_and_pointer_bearing_values() {
  let code = r#"
type P
    ptr as pointer
end type
fn check() returns nothing
    var x as i32 = 1
    var p as pointer = pointer to x
    debug p
    debug p format width 20
    var op as pointer? = p
    debug op
    var absent as pointer? = nothing
    debug absent
    var rp as ref of pointer = ref to p
    debug rp
    var s as P = P(p)
    debug s
end fn
check()
"#;
  let (_, stderr, ok) = run_lale(code);
  assert!(ok, "debug pointer program failed: {stderr}");
  assert!(stderr.contains("= 0x"), "no pointer address: {stderr}");
  assert!(
    stderr.contains("{\"P\": {\"ptr\": {\"value\": \"0x"),
    "composite pointer metadata missing: {stderr}"
  );
  assert!(
    stderr.contains("as pointer?"),
    "optional pointer type missing: {stderr}"
  );
  assert!(
    stderr.contains("= nothing as pointer?"),
    "absent optional pointer must render nothing: {stderr}"
  );
}

#[test]
fn debug_pointer_modifiers_and_format_kind_rejection() {
  assert_semantic_error(
    "fn f() returns nothing\n  var x as i32 = 1\n  var p as pointer = pointer to x\n  debug p format hexadecimal\nend fn\nf()\n",
    "not applicable",
  );
  let code = r#"
fn check() returns nothing
    var p as pointer = 0 as pointer
    debug p
end fn
check()
"#;
  let (_, stderr, ok) = run_lale(code);
  assert!(ok, "null pointer debug failed: {stderr}");
  assert!(
    stderr.contains("0x0"),
    "null pointer must print 0x0: {stderr}"
  );
}

#[test]
fn release_build_omits_debug_pointers() {
  let code = r#"
fn check() returns nothing
    var x as i32 = 1
    var p as pointer = pointer to x
    debug p
    write "ok"
end fn
check()
"#;
  let (stdout, stderr, ok) = run_lale_args(code, &["--release"]);
  assert!(ok, "release build failed: {stderr}");
  assert_eq!(stdout.trim(), "ok");
  assert!(
    !stderr.contains("0x"),
    "release build must omit debug pointer output: {stderr}"
  );
}

// ==================== Units, locale, atomicity, resources ====================

#[test]
fn unit_bearing_values_format_without_unit_and_units_rejected_in_parameters() {
  let code = r#"
fn check() returns nothing
    var d as f64 in <m> = 2.5
    write "{d format width 5, sign plus}"
end fn
check()
"#;
  assert_eq!(assert_ok(code), " +2.5\n");

  assert_semantic_error(
    "var d as f64 in <m> = 2.5\nwrite \"{d format width (d)}\"\n",
    "unitless",
  );
}

#[test]
fn numeric_formatting_is_locale_independent() {
  let code = r#"
fn check() returns nothing
    var f as f64 = 1234.5
    var n as i32 = 255
    var s as f64 = 1.2345e5
    write "{f format group 3}"
    write "{n format hexadecimal}"
    write "{s format scientific, places 3}"
end fn
check()
"#;
  let expected = "1 234.5\nFF\n1.234e+05\n";
  for locale in ["C", "de_DE.UTF-8", "fr_FR.UTF-8"] {
    let mut child = Command::new(env!("CARGO_BIN_EXE_lale"))
      .current_dir(env!("CARGO_MANIFEST_DIR"))
      .env("LC_ALL", locale)
      .env("LANG", locale)
      .args(["run", "-", "--no-color"])
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .stderr(Stdio::piped())
      .spawn()
      .expect("Failed to spawn lale");
    {
      let mut stdin = child.stdin.take().expect("Failed to open stdin");
      stdin
        .write_all(code.as_bytes())
        .expect("Failed to write to stdin");
    }
    let output = child.wait_with_output().expect("Failed to wait on child");
    assert_eq!(
      String::from_utf8_lossy(&output.stdout),
      expected,
      "locale {locale} output changed"
    );
  }
}

#[test]
fn formatting_atomicity_emits_nothing_on_later_slot_failure() {
  let code = r#"
fn f(g as u32) returns nothing
    var a as i32 = 4
    write "{a} {a format group (g - g)}"
end fn
f(0)
"#;
  let (stdout, stderr, ok) = run_lale(code);
  assert!(!ok);
  assert!(
    stdout.is_empty(),
    "a failed format statement must emit no partial output, got: {stdout:?}"
  );
  assert!(
    stderr.contains("requires a value of at least 1"),
    "error must reach the normal error stack: {stderr}"
  );
}

#[test]
fn formatting_atomicity_for_write_inline_and_debug() {
  let inline_code = r#"
fn f(g as u32) returns nothing
    var a as i32 = 4
    write inline "prefix {a} {a format group (g - g)}"
end fn
f(0)
"#;
  let (stdout, stderr, ok) = run_lale(inline_code);
  assert!(!ok);
  assert!(
    stdout.is_empty(),
    "write inline emitted partial output: {stdout:?}"
  );
  assert!(stderr.contains("requires a value of at least 1"));

  let debug_code = r#"
fn f(g as u32) returns nothing
    var a as i32 = 4
    debug "{a} {a format group (g - g)}"
end fn
f(0)
"#;
  let (_, stderr, ok) = run_lale(debug_code);
  assert!(!ok);
  assert!(stderr.contains("requires a value of at least 1"));
  assert!(
    !stderr.contains("DEBUG:"),
    "debug must not emit a partial prefix: {stderr}"
  );
}

#[test]
fn formatting_allocation_failure_reaches_runtime_error() {
  let code = r#"
fn check() returns nothing
    var a as i32 = 42
    write "{a format width 6}"
end fn
check()
"#;
  let (_, stderr, ok) = run_lale_args(code, &["--alloc-fail-at", "1"]);
  assert!(!ok, "an injected allocation failure must fail the run");
  assert!(
    stderr.contains("allocation failed while formatting a value"),
    "expected a formatting allocation failure, got: {stderr}"
  );
}

#[test]
fn format_clause_in_warn_alert_log_slots() {
  let code = r#"
fn check() returns nothing
    var a as i32 = 7
    warn "w={a format width 3}"
    alert "a={a format width 3}"
    log "l={a format width 3}"
end fn
check()
"#;
  let (_, stderr, ok) = run_lale(code);
  assert!(
    ok,
    "template-slot formatting in warn/alert/log failed: {stderr}"
  );
  assert!(
    stderr.contains("w=  7"),
    "warn slot output missing: {stderr}"
  );
  assert!(
    stderr.contains("a=  7"),
    "alert slot output missing: {stderr}"
  );
}

#[test]
fn matrix_rejects_inapplicable_modifiers_and_kinds() {
  assert_semantic_error(
    "var t as text = \"x\"\nwrite \"{t format hexadecimal}\"\n",
    "not applicable",
  );
  assert_semantic_error(
    "var t as text = \"x\"\nwrite \"{t format group 2}\"\n",
    "not applicable",
  );
  assert_semantic_error(
    "var a as byte = 0x[50]\nwrite \"{a format group 2}\"\n",
    "not applicable",
  );
  assert_semantic_error(
    "var a as i32 = 5\nwrite \"{a format places 2}\"\n",
    "not applicable",
  );
  assert_semantic_error(
    "var a as f64 = 1.5\nwrite \"{a format binary}\"\n",
    "not applicable",
  );
}

#[test]
fn units_on_modifier_operands_are_rejected() {
  assert_semantic_error(
    "fn f(w as u32 in <m>) returns nothing\n  var a as i32 = 1\n  write \"{a format width w}\"\nend fn\nf(2)\n",
    "must be unitless",
  );
}
