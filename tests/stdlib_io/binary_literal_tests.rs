//! Integration tests for raw-bytes literals (`0x[...]`).
//!
//! `0x[50]` is the single-byte literal: `byte` by default, or a one-byte
//! `binary` in a binary context. `0x[01 02 AF]` is a multi-byte `binary`
//! literal; whitespace is ignored, bytes are in written order, and leading
//! zeros are preserved. Plain `0x50` remains a numeric hex literal.

use std::io::Write;
use std::process::{Command, Stdio};

/// Run a Lale program supplied on stdin and return (stdout, stderr, success).
fn run_lale(code: &str) -> (String, String, bool) {
  let mut child = Command::new(env!("CARGO_BIN_EXE_lale"))
    .current_dir(env!("CARGO_MANIFEST_DIR"))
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
  (
    String::from_utf8_lossy(&output.stdout).to_string(),
    String::from_utf8_lossy(&output.stderr).to_string(),
    output.status.success(),
  )
}

#[test]
fn test_binary_literal_preserves_bytes_and_order() {
  let code = "fn inspect() returns nothing\n\
                  var a as binary = 0x[01 02 AF]\n\
                  write a.bytes\n\
                  var p1 as pointer = a.ptr\n\
                  var p2 as pointer = a.ptr + 1 as u64\n\
                  var p3 as pointer = a.ptr + 2 as u64\n\
                  var b1 as u8 = unsafe value at p1 unsafe bitcast\n\
                  var b2 as u8 = unsafe value at p2 unsafe bitcast\n\
                  var b3 as u8 = unsafe value at p3 unsafe bitcast\n\
                  write b1\nwrite b2\nwrite b3\n\
              end fn\n\
              inspect()\n";
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "binary literal should compile: {stderr}");
  assert_eq!(stdout, "3\n1\n2\n175\n");
  assert!(!stderr.contains("HEAP LEAK"), "literal leaked: {stderr}");
}

#[test]
fn test_binary_literal_whitespace_is_ignored() {
  let code = "var a as binary = 0x[01\t  02 AF]\n\
              var b as binary = 0x[0102AF]\n\
              write a.bytes\nwrite b.bytes\n";
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "grouped literal should compile: {stderr}");
  assert_eq!(stdout, "3\n3\n");
}

#[test]
fn test_binary_literal_preserves_leading_zeros() {
  let code = "fn inspect() returns nothing\n\
                  var a as binary = 0x[0001]\n\
                  write a.bytes\n\
                  var p1 as pointer = a.ptr\n\
                  var p2 as pointer = a.ptr + 1 as u64\n\
                  var b1 as u8 = unsafe value at p1 unsafe bitcast\n\
                  var b2 as u8 = unsafe value at p2 unsafe bitcast\n\
                  write b1\nwrite b2\n\
              end fn\n\
              inspect()\n";
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "leading-zero literal should compile: {stderr}");
  assert_eq!(stdout, "2\n0\n1\n");
}

#[test]
fn test_single_byte_literal_defaults_to_byte() {
  let (stdout, stderr, success) = run_lale("var a = 0x[50]\nwrite a\n");
  assert!(success, "single byte literal should compile: {stderr}");
  assert_eq!(stdout, "0x50\n");
}

#[test]
fn test_single_byte_literal_as_binary_context() {
  let (stdout, stderr, success) = run_lale(
    "fn f() returns nothing\n\
         var a as binary = 0x[50]\n\
         write a.bytes\n\
         var p as pointer = a.ptr\n\
         var b as u8 = unsafe value at p unsafe bitcast\n\
         write b\n\
     end fn\nf()\n",
  );
  assert!(success, "one-byte binary literal should compile: {stderr}");
  assert_eq!(stdout, "1\n80\n");
}

#[test]
fn test_multi_byte_literal_is_self_typed_binary() {
  let (stdout, stderr, success) = run_lale("var a = 0x[0102]\nwrite a.bytes\n");
  assert!(success, "multi-byte literal should infer binary: {stderr}");
  assert_eq!(stdout, "2\n");
}

#[test]
fn test_multi_byte_literal_rejected_in_byte_context() {
  let (_, stderr, success) = run_lale("var a as byte = 0x[0102]\n");
  assert!(!success, "multi-byte literal should not be a byte");
  assert!(
    stderr.contains("Type mismatch"),
    "expected a type mismatch error: {stderr}"
  );
}

#[test]
fn test_numeric_hex_is_not_a_byte_literal() {
  let (_, stderr, success) = run_lale("var a as byte = 0x50\n");
  assert!(!success, "plain 0x50 must not be a byte literal");
  assert!(
    stderr.contains("Type mismatch"),
    "expected a type mismatch error: {stderr}"
  );

  let (stdout, stderr, success) = run_lale("var a as byte = 0x50 as byte\nwrite a\n");
  assert!(
    success,
    "explicit numeric-to-byte conversion should still work: {stderr}"
  );
  assert_eq!(stdout, "0x50\n");
}

#[test]
fn test_binary_literal_lowercase_digits_rejected() {
  let (_, stderr, success) = run_lale("var a as binary = 0x[0a]\n");
  assert!(!success, "lowercase hex digits should be rejected");
  assert!(
    stderr.contains("uppercase"),
    "expected an uppercase-digits error: {stderr}"
  );
}

#[test]
fn test_binary_literal_odd_digit_count_rejected() {
  let (_, stderr, success) = run_lale("var a as binary = 0x[010]\n");
  assert!(!success, "odd digit count should be rejected");
  assert!(
    stderr.contains("even number of hex digits"),
    "expected an odd-length error: {stderr}"
  );
}

#[test]
fn test_binary_literal_empty_rejected() {
  let (_, stderr, success) = run_lale("var a as binary = 0x[]\n");
  assert!(!success, "empty binary literal should be rejected");
  assert!(
    stderr.contains("at least one byte"),
    "expected an empty-literal error: {stderr}"
  );
}

#[test]
fn test_binary_literal_module_level_constants() {
  let code = "var a as binary = 0x[0102AF]\n\
              var b as byte = 0x[50]\n\
              write a.bytes\nwrite b\n";
  let (stdout, stderr, success) = run_lale(code);
  assert!(
    success,
    "module-level binary/byte literals should be constants: {stderr}"
  );
  assert_eq!(stdout, "3\n0x50\n");
}

#[test]
fn test_binary_literal_static_references() {
  let code = "fn size_of_binary(x as readonly ref of binary) returns u64\n\
                  return x.bytes\n\
              end fn\n\
              fn read_byte(x as readonly ref of byte) returns byte\n\
                  return value at x\n\
              end fn\n\
              write size_of_binary(ref to 0x[0102AF])\n\
              write size_of_binary(0x[0102AF])\n\
              write read_byte(ref to 0x[50])\n\
              write read_byte(0x[50])\n";
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "static literal references should work: {stderr}");
  assert_eq!(stdout, "3\n3\n0x50\n0x50\n");
}

#[test]
fn test_binary_literal_in_aggregate_constants() {
  let code = "type Packet\n\
                  tag as byte\n\
                  payload as binary\n\
              end type\n\
              var p as Packet = Packet(0x[07], 0x[01 02])\n\
              write p.tag\nwrite p.payload.bytes\n";
  let (stdout, stderr, success) = run_lale(code);
  assert!(
    success,
    "binary literals inside constant structs should work: {stderr}"
  );
  assert_eq!(stdout, "0x07\n2\n");
}

#[test]
fn test_binary_literal_copies_and_does_not_leak() {
  let code = "fn f() returns u64\n\
                  var a as binary = 0x[0102]\n\
                  var b as binary = a\n\
                  return b.bytes\n\
              end fn\n\
              write f()\n";
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "binary literal copy should compile: {stderr}");
  assert_eq!(stdout, "2\n");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "binary literal leaked: {stderr}"
  );
}

#[test]
fn test_binary_literal_size_of_is_constant() {
  let code = "var n as u64 = size of 0x[0102AF]\nwrite n\n";
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "size of literal should work: {stderr}");
  assert_eq!(stdout, "3\n");
}
