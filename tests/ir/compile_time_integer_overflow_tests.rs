// =============================================================================
// Compile-time integer overflow detection for constant arithmetic
// =============================================================================
// The semantic analyzer rejects `+`/`-`/`*`/`⋅` on integer operands when both
// operands fold to known constants and the result would overflow/underflow. This
// mirrors the runtime `Checked*` trap, but fires at compile time. Non-constant
// operands stay the responsibility of the runtime trap (no compile error).

use std::io::Write;
use std::process::{Command, Stdio};

fn run_lale(code: &str, extra_args: &[&str]) -> Result<String, String> {
  let mut child = Command::new(env!("CARGO_BIN_EXE_lale"))
    .current_dir(env!("CARGO_MANIFEST_DIR"))
    .args(["run"])
    .args(extra_args)
    .arg("-")
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .map_err(|e| format!("Failed to spawn lale: {}", e))?;

  let mut stdin = child.stdin.take().ok_or("Failed to open stdin")?;
  stdin
    .write_all(code.as_bytes())
    .map_err(|e| format!("Failed to write to stdin: {}", e))?;
  drop(stdin);

  let output = child
    .wait_with_output()
    .map_err(|e| format!("Failed to wait on child: {}", e))?;

  if output.status.success() {
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
  } else {
    Err(String::from_utf8_lossy(&output.stderr).to_string())
  }
}

fn run_default(code: &str) -> Result<String, String> {
  run_lale(code, &[])
}

fn run_unchecked(code: &str) -> Result<String, String> {
  run_lale(code, &["--unchecked-overflow"])
}

/// Run a Lale program with `--print-ir` and return `(stdout, ir)`.
fn run_lale_with_ir(code: &str) -> (String, String) {
  let mut child = Command::new(env!("CARGO_BIN_EXE_lale"))
    .current_dir(env!("CARGO_MANIFEST_DIR"))
    .args(["run", "--no-color", "--print-ir", "-"])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .expect("Failed to spawn lale");

  let mut stdin = child.stdin.take().expect("Failed to open stdin");
  stdin
    .write_all(code.as_bytes())
    .expect("Failed to write to stdin");
  drop(stdin);

  let output = child.wait_with_output().expect("Failed to wait on child");
  assert!(
    output.status.success(),
    "program should compile and run; stderr:\n{}",
    String::from_utf8_lossy(&output.stderr)
  );
  (
    String::from_utf8_lossy(&output.stdout).to_string(),
    String::from_utf8_lossy(&output.stderr).to_string(),
  )
}

#[test]
fn test_signed_add_constant_overflow_is_compile_error() {
  let code = r#"
var a as i8 = 127
var b as i8 = a + 1
"#;
  let err = run_default(code).expect_err("constant signed add overflow must be a compile error");
  assert!(err.contains("integer overflow"), "got: {}", err);
}

#[test]
fn test_unsigned_add_constant_overflow_is_compile_error() {
  let code = r#"
var a as u8 = 255
var b as u8 = a + 1
"#;
  let err = run_default(code).expect_err("constant unsigned add overflow must be a compile error");
  assert!(err.contains("integer overflow"), "got: {}", err);
}

#[test]
fn test_unsigned_mul_constant_overflow_is_compile_error() {
  let code = r#"
var a as u8 = 200
var b as u8 = a * 2
"#;
  let err = run_default(code).expect_err("constant unsigned mul overflow must be a compile error");
  assert!(err.contains("integer overflow"), "got: {}", err);
}

#[test]
fn test_signed_sub_constant_underflow_is_compile_error() {
  // Negating a signed minimum expressed as `0 - MIN` (unary minus does not bind
  // to variables); `0 - (-128)` = 128 overflows i8.
  let code = r#"
var a as i8 = -128
var b as i8 = 0 as i8 - a
"#;
  let err = run_default(code).expect_err("constant signed sub underflow must be a compile error");
  assert!(err.contains("integer overflow"), "got: {}", err);
}

#[test]
fn test_non_constant_operands_do_not_error_at_compile_time() {
  // Unknown parameter values: no compile-time error; the runtime trap remains.
  let code = r#"
fn add(a as i8, b as i8) returns i8
    return a + b
end fn

write "ok"
"#;
  let output = run_default(code).expect("non-constant overflow must compile and run");
  assert!(output.contains("ok"), "got: {}", output);
}

#[test]
fn test_valid_constant_arithmetic_does_not_error() {
  let code = r#"
var a as i8 = 100
var b as i8 = a + 20
write "b = {b}"
"#;
  let output = run_default(code).expect("valid constant arithmetic must compile and run");
  assert!(output.contains("120"), "got: {}", output);
}

#[test]
fn test_abs_of_constant_signed_minimum_is_compile_error() {
  let code = r#"
var a as i8 = -128
var b as i8 = abs(a)
"#;
  let err = run_default(code).expect_err("constant abs of i8::MIN must be a compile error");
  assert!(err.contains("integer overflow"), "got: {}", err);
  assert!(err.contains("abs"), "got: {}", err);
}

#[test]
fn test_abs_of_literal_signed_minimum_is_compile_error() {
  let code = r#"
var x as i16 = abs(-32768)
"#;
  let err = run_default(code).expect_err("constant abs of i16::MIN must be a compile error");
  assert!(err.contains("integer overflow"), "got: {}", err);
}

#[test]
fn test_abs_constant_minimum_is_compile_error_even_unchecked() {
  let code = r#"
var x as i8 = abs(-128)
"#;
  let err = run_unchecked(code)
    .expect_err("abs of a constant signed minimum must still be rejected in unchecked mode");
  assert!(err.contains("integer overflow"), "got: {}", err);
}

#[test]
fn test_abs_of_constant_folds_and_can_seed_another_constant() {
  let code = r#"
var a as i8 = -5
var b as i8 = abs(a)
var c as i8 = b + 1
write "{c}"
"#;
  let output = run_default(code).expect("constant abs must fold");
  assert_eq!(output.trim(), "6");
}

#[test]
fn test_abs_constant_is_folded_into_the_ir_global_initializer() {
  let code = r#"
var b as i8 = abs(-5)
var c as i8 = b + 1
write "{b} {c}"
"#;
  let (stdout, ir) = run_lale_with_ir(code);
  assert_eq!(stdout.trim(), "5 6");
  assert!(
    ir.contains("@b: i8 = 5"),
    "expected folded initializer for b, IR:\n{ir}"
  );
  assert!(
    ir.contains("@c: i8 = 6"),
    "expected folded initializer for c, IR:\n{ir}"
  );
}

#[test]
fn test_abs_of_constant_minimum_as_call_argument_is_compile_error() {
  let code = r#"
fn take(v as i8) returns nothing
    write "{v}"
end fn
take(abs(-128))
"#;
  let err = run_default(code)
    .expect_err("constant abs minimum passed as an argument must be a compile error");
  assert!(err.contains("integer overflow"), "got: {}", err);
  assert_eq!(
    err
      .matches("integer overflow in constant expression")
      .count(),
    1,
    "the error must be reported once, got: {}",
    err
  );
}

#[test]
fn test_abs_of_constant_minimum_in_return_is_compile_error() {
  let code = r#"
fn f() returns i8
    return abs(-128)
end fn
write "{f()}"
"#;
  let err =
    run_default(code).expect_err("constant abs minimum in a return must be a compile error");
  assert!(err.contains("integer overflow"), "got: {}", err);
  assert_eq!(
    err
      .matches("integer overflow in constant expression")
      .count(),
    1,
    "the error must be reported once, got: {}",
    err
  );
}

#[test]
fn test_abs_constant_in_call_argument_and_return_is_accepted() {
  let code = r#"
fn take(v as i8) returns i8
    return v
end fn
fn f() returns i8
    return abs(-5)
end fn
write "{take(abs(-7))} {f()}"
"#;
  let output = run_default(code).expect("in-range constant abs in call/return must compile");
  assert_eq!(output.trim(), "7 5");
}

#[test]
fn test_unchecked_overflow_disables_compile_time_check() {
  // `--unchecked-overflow` opts out of both the runtime trap and the compile-time
  // check; the constant add wraps instead (i64 is the native width, so wrapping
  // is exact).
  let code = r#"
var a as i64 = 9223372036854775807
var b as i64 = a + 1
write "b = {b}"
"#;
  let output = run_unchecked(code).expect("unchecked overflow must wrap, not error");
  assert!(output.contains("-9223372036854775808"), "got: {}", output);
}
