//! Function overloading by full signature: name + parameter types + units (T-007).
//!
//! Overloads resolve by argument types and units, malformed duplicates are
//! compile-time errors, and C externs (`import fn`) stay plain, unmangled names
//! without overloading.

use std::io::Write;
use std::process::{Command, Stdio};

/// Run a Lale program on stdin, returning `(stdout, stderr, success)`.
fn run_lale(code: &str) -> (String, String, bool) {
  run_lale_with(code, &["run", "--no-color", "-"])
}

/// Run a Lale program on stdin with `--roundtrip`.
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

  child
    .stdin
    .take()
    .expect("failed to open stdin")
    .write_all(code.as_bytes())
    .expect("failed to write to stdin");

  let output = child.wait_with_output().expect("failed to wait for lale");
  (
    String::from_utf8_lossy(&output.stdout).to_string(),
    String::from_utf8_lossy(&output.stderr).to_string(),
    output.status.success(),
  )
}

#[test]
fn overloading_by_parameter_type_dispatches_the_matching_signature() {
  let code = r#"
fn describe(x as i32) returns i32
    return x + 1 as i32
end fn

fn describe(x as f64) returns f64
    return x + 0.5 as f64
end fn

write "{describe(5 as i32)} {describe(5.0 as f64)}"
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "stderr: {stderr}");
  assert_eq!(stdout.trim(), "6 5.5", "stderr: {stderr}");
}

#[test]
fn overloading_by_arity_dispatches_the_matching_signature() {
  let code = r#"
fn sum(a as i32) returns i32
    return a
end fn

fn sum(a as i32, b as i32) returns i32
    return a + b
end fn

write "{sum(4 as i32)} {sum(4 as i32, 5 as i32)}"
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "stderr: {stderr}");
  assert_eq!(stdout.trim(), "4 9", "stderr: {stderr}");
}

#[test]
fn overloading_by_unit_dispatches_and_preserves_return_unit() {
  let code = r#"
fn shift(x as f64 in <m>) returns f64 in <m>
    return x + 1.0 <m>
end fn

fn shift(x as f64 in <s>) returns f64 in <s>
    return x + 2.0 <s>
end fn

var distance as f64 in <m> = 10.0 <m>
var time as f64 in <s> = 10.0 <s>
write "{shift(distance)} {shift(time)}"
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "stderr: {stderr}");
  assert_eq!(stdout.trim(), "11 12", "stderr: {stderr}");
}

#[test]
fn overloading_survives_the_ir_round_trip() {
  let code = r#"
fn tag(x as i32) returns i32
    return x + 1 as i32
end fn

fn tag(x as i64) returns i64
    return x + 2 as i64
end fn

write "{tag(1 as i32)} {tag(1 as i64)}"
"#;
  let (stdout, stderr, success) = run_lale_roundtrip(code);
  assert!(success, "round-trip failed; stderr: {stderr}");
  assert_eq!(stdout.trim(), "2 3", "stderr: {stderr}");
}

#[test]
fn duplicate_signature_is_a_compile_error() {
  let code = r#"
fn dup(x as i32) returns i32
    return x
end fn

fn dup(x as i32) returns i32
    return x + 1 as i32
end fn

write "{dup(1 as i32)}"
"#;
  let (_, stderr, success) = run_lale(code);
  assert!(!success, "duplicate signature must be rejected");
  assert!(
    stderr.contains("already defined"),
    "expected a duplicate-signature diagnostic, got: {stderr}"
  );
}

#[test]
fn return_type_alone_does_not_overload() {
  let code = r#"
fn dup(x as i32) returns i32
    return x
end fn

fn dup(x as i32) returns f64
    return x as f64
end fn
"#;
  let (_, stderr, success) = run_lale(code);
  assert!(
    !success,
    "two functions with the same parameter signature must collide"
  );
  assert!(
    stderr.contains("already defined"),
    "expected a duplicate-signature diagnostic, got: {stderr}"
  );
}

#[test]
fn equivalent_unit_spellings_are_the_same_signature() {
  let code = r#"
fn energy(x as f64 in <J>) returns f64 in <J>
    return x
end fn

fn energy(x as f64 in <kg*m^2/s^2>) returns f64 in <kg*m^2/s^2>
    return x
end fn
"#;
  let (_, stderr, success) = run_lale(code);
  assert!(
    !success,
    "J and kg*m^2/s^2 are the same normalized signature"
  );
  assert!(
    stderr.contains("already defined"),
    "expected a duplicate-signature diagnostic, got: {stderr}"
  );
}

#[test]
fn ambiguous_call_is_a_compile_error() {
  let code = r#"
fn f(x as i32) returns i32
    return x
end fn

fn f(x as i64) returns i64
    return x
end fn

write "{f(5)}"
"#;
  let (_, stderr, success) = run_lale(code);
  assert!(!success, "a bare literal cannot choose between overloads");
  assert!(
    stderr.contains("Ambiguous call to 'f'"),
    "expected an ambiguity diagnostic, got: {stderr}"
  );
  assert!(
    stderr.contains("f(i32)") && stderr.contains("f(i64)"),
    "the diagnostic must list the candidates, got: {stderr}"
  );
}

#[test]
fn no_matching_overload_is_a_compile_error() {
  let code = r#"
fn f(x as i32) returns i32
    return x
end fn

fn f(x as f64) returns f64
    return x
end fn

var flag as bool = true
write "{f(flag)}"
"#;
  let (_, stderr, success) = run_lale(code);
  assert!(!success, "no overload accepts a bool");
  assert!(
    stderr.contains("No overload of 'f' matches"),
    "expected a no-matching-overload diagnostic, got: {stderr}"
  );
}

#[test]
fn c_extern_cannot_be_overloaded_and_keeps_its_plain_name() {
  let code = r#"
import fn signature custom_add(x as i32) returns i32
import fn signature custom_add(x as i64) returns i64
"#;
  let (_, stderr, success) = run_lale(code);
  assert!(!success, "an import fn cannot be overloaded");
  assert!(
    stderr.contains("cannot be overloaded"),
    "expected a C-extern overloading diagnostic, got: {stderr}"
  );

  let plain = r#"
import fn signature custom_add(x as i32) returns i32

fn use_custom(v as i32) returns i32
    return custom_add(v)
end fn

write "ok"
"#;
  let (_, stderr, success) = run_lale_with(plain, &["run", "--no-color", "--print-ir", "-"]);
  assert!(success, "stderr: {stderr}");
  assert!(
    stderr.contains("call @custom_add("),
    "the call must target the plain C name, got:\n{stderr}"
  );
  assert!(
    !stderr.contains("custom_add_i32"),
    "the extern name must not be mangled, got:\n{stderr}"
  );
}
