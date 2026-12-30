//! Lexicon output and composite formatting consistency (T-059, LDP-0005 §3.7).
//!
//! `write` / embedded output is values-only; `debug` carries `value`, `type`,
//! and optional bare `unit`. Lexicons use `"key": value` for text keys and the
//! pair form `key => value` for non-text keys. Binary values print as typed
//! `binary object N (M bytes)` placeholders with content-based dedup per print.

use std::io::Write;
use std::process::{Command, Stdio};

fn run_lale(code: &str) -> (String, String, bool) {
  let mut child = Command::new(env!("CARGO_BIN_EXE_lale"))
    .current_dir(env!("CARGO_MANIFEST_DIR"))
    .args(["run", "--no-color", "-"])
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

#[test]
fn write_text_lexicon_uses_quoted_keys_and_values() {
  let code = r#"
var abbreviations as lexicon of text to text =
{
    "IETF": "Internet Engineering Task Force",
    "QoS": "Quality of Service",
    "RTFM": "Read the field manual",
}

write abbreviations
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "unexpected heap leak: {stderr}"
  );
  assert_eq!(
    stdout.trim(),
    r#"{"IETF": "Internet Engineering Task Force", "QoS": "Quality of Service", "RTFM": "Read the field manual"}"#,
    "stderr: {stderr}"
  );
}

#[test]
fn debug_lexicon_shows_declared_unit_on_entries() {
  let code = r#"
var abbreviations as lexicon of text to i64 in <s> =
{
    "IETF": 1,
    "QoS": 3,
    "RTFM": 5 <s>,
}

write abbreviations
debug abbreviations
write #unit of abbreviations
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "{\"IETF\": 1, \"QoS\": 3, \"RTFM\": 5}\ns");
  assert!(
    stderr.contains(
      r#"{"IETF": {"value": 1, "type": "i64", "unit": "s"}, "QoS": {"value": 3, "type": "i64", "unit": "s"}, "RTFM": {"value": 5, "type": "i64", "unit": "s"}}"#
    ),
    "declared lexicon unit in debug: {stderr}"
  );
}

#[test]
fn empty_nested_and_embedded_lexicons() {
  let code = r#"
type Reading
    value as f64 in <°C>
    samples as u64
end type

fn check() returns nothing
    var empty as lexicon of text to i64 = {}
    write empty
    var inner as lexicon of text to Reading = {"north": Reading(21.5 <°C>, 12)}
    var all as lexicon of text to lexicon of text to Reading = {"greenhouse": inner}
    write all
    write "lex={all}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  let expected = r#"{"greenhouse": {"north": {"Reading": {"value": 21.5, "samples": 12}}}}"#;
  assert_eq!(
    stdout.trim(),
    format!("{}\n{expected}\nlex={expected}", "{}")
  );
}

#[test]
fn nested_lexicon_of_struct_with_text_prints_without_leaks() {
  let code = r#"
type Measurement
    value as f64 in <°C>
    note as text
end type

fn check() returns nothing
    var inner as lexicon of text to Measurement = {"north": Measurement(21.5 <°C>, "clear"), "south": Measurement(22.9 <°C>, "shade")}
    var all as lexicon of text to lexicon of text to Measurement = {"greenhouse": inner}
    write all
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "unexpected heap leak: {stderr}"
  );
  assert_eq!(
    stdout.trim(),
    r#"{"greenhouse": {"north": {"Measurement": {"value": 21.5, "note": "clear"}}, "south": {"Measurement": {"value": 22.9, "note": "shade"}}}}"#
  );
}

#[test]
fn debug_lexicon_keeps_types_units_and_omits_absent_units() {
  let code = r#"
type Reading
    value as f64 in <°C>
    samples as u64
end type

fn check() returns nothing
    var inner as lexicon of text to Reading = {"north": Reading(21.5 <°C>, 12)}
    var all as lexicon of text to lexicon of text to Reading = {"greenhouse": inner}
    debug all
    var temps as lexicon of text to f64 in <K> = {"a": 21.5}
    debug temps
end fn

check()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert!(
    stderr.contains(
      r#""north": {"Reading": {"value": {"value": 21.5, "type": "f64", "unit": "°C"}, "samples": {"value": 12, "type": "u64"}}}"#
    ),
    "debug lexicon shape: {stderr}"
  );
  assert!(
    !stderr.contains("\"unit\": \"<"),
    "units must be bare in output: {stderr}"
  );
  assert!(
    stderr.contains(r#""a": {"value": 21.5, "type": "f64", "unit": "K"}"#),
    "lexicon value unit in debug: {stderr}"
  );
}

#[test]
fn lexicon_with_optional_values_writes_nothing_and_present_values() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to f64? = {"a": 1.5, "b": nothing}
    write t
    debug t
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), r#"{"a": 1.5, "b": nothing}"#);
  assert!(
    stderr.contains(r#""a": {"value": 1.5, "type": "f64?"}"#),
    "optional debug value: {stderr}"
  );
}

#[test]
fn struct_write_and_debug_use_corrected_single_brace_shape() {
  let code = r#"
type Point
    x as f64
    y as f64
end type

type Measurement
    value as f64 in <m>
    tolerance as f64 in <mm>
end type

var p = Point(1.5, 2.5)
write p
write "{p}"
debug p
var m = Measurement(5.0 <m>, 0.1 <mm>)
write m
debug m
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "{\"Point\": {\"x\": 1.5, \"y\": 2.5}}\n{\"Point\": {\"x\": 1.5, \"y\": 2.5}}\n{\"Measurement\": {\"value\": 5, \"tolerance\": 0.1}}"
  );
  assert!(
    stderr.contains(
      r#"{"Point": {"x": {"value": 1.5, "type": "f64"}, "y": {"value": 2.5, "type": "f64"}}}"#
    ),
    "debug struct shape: {stderr}"
  );
  assert!(
    stderr.contains(
      r#"{"Measurement": {"value": {"value": 5, "type": "f64", "unit": "m"}, "tolerance": {"value": 0.1, "type": "f64", "unit": "mm"}}}"#
    ),
    "debug struct units: {stderr}"
  );
  assert!(!stdout.contains("<m>"), "write must omit units: {stdout}");
}

#[test]
fn array_debug_omits_unit_when_unitless_and_uses_bare_unit() {
  let code = r#"
fn check() returns nothing
    var arr as array of i32 = [1, 2]
    debug arr
    var metres as array of f64 in <m> = [1.0, 2.0]
    debug metres
end fn

check()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert!(
    stderr.contains(r#"{"type": "i32", "dimensions": [2], "values": [1, 2]}"#),
    "unitless array debug must omit unit: {stderr}"
  );
  assert!(
    stderr.contains(r#"{"type": "f64", "unit": "m", "dimensions": [2], "values": [1, 2]}"#),
    "unit-bearing array debug: {stderr}"
  );
}

#[test]
fn binary_placeholders_dedup_within_a_print_and_reset_across_prints() {
  let code = r#"
use all from std.full

type Attachment
    data as binary
    id as u64
end type

fn check() returns nothing
    var b as binary = binary(__lale_malloc(4 as u64), 4 as u64)
    unsafe value at b.ptr = 7 as u8
    var same as binary = copy of b
    var other as binary = binary(__lale_malloc(2 as u64), 2 as u64)
    var a = Attachment(b, 1)
    write a format summary
    write a format summary
    var xs as array of binary = [b, same, other]
    write xs format summary
    var t as lexicon of text to binary = {"x": b, "y": same, "z": other}
    write t format summary
    debug a format summary
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    [
      r#"{"Attachment": {"data": binary object 1 (4 bytes), "id": 1}}"#,
      r#"{"Attachment": {"data": binary object 1 (4 bytes), "id": 1}}"#,
      r#"[binary object 1 (4 bytes), binary object 1 (4 bytes), binary object 2 (2 bytes)]"#,
      r#"{"x": binary object 1 (4 bytes), "y": binary object 1 (4 bytes), "z": binary object 2 (2 bytes)}"#,
    ]
    .join("\n")
  );
  assert!(
    stderr.contains(r#""data": {"value": binary object 1 (4 bytes), "type": "binary"}"#),
    "debug binary metadata: {stderr}"
  );
  assert!(
    !stderr.contains("\"ptr\"") && !stderr.contains("\"bytes\""),
    "binary must not dump its internal descriptor: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "unexpected heap leak: {stderr}"
  );
}

#[test]
fn write_of_struct_returning_call_and_array_element() {
  // T-041: `write` of a struct value produced by a call or read from an array
  // uses the same single-brace rendering as a variable.
  let code = r#"
type Point
    x as i32
    y as i32
end type

type Person
    name as text
end type

fn origin() returns Point
    return Point(1, 2)
end fn

fn check() returns nothing
    write origin()
    var people as array of Person = [Person("Ada"), Person("Grace")]
    write people[1]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "{\"Point\": {\"x\": 1, \"y\": 2}}\n{\"Person\": {\"name\": \"Ada\"}}",
    "stderr: {stderr}"
  );
  assert!(!stderr.contains("HEAP LEAK"), "stderr: {stderr}");
}
