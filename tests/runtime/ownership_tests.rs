//! Ownership transfer on `return` (LDP-0003 §3.1.2).
//!
//! A returned local hands its heap buffers to the caller, and the callee's frame
//! cleanup must release every local it did *not* return. The transfer is cleared
//! at the return site — not marked compile-time — so a sibling path that keeps a
//! value still frees it. These tests would fail with a leak if the transfer were
//! recorded once per function instead of once per path.

use std::io::Write;
use std::process::{Command, Stdio};

/// Run Lale code through the interpreter and capture `(stdout, stderr, success)`.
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

/// The local on the untaken return path owns heap bytes and must be released
/// by the frame cleanup, while the returned one transfers to the caller.
#[test]
fn sibling_returns_release_the_unreturned_text() {
  let code = r#"
fn pick(flag as bool) returns text
    var a as text = "made-a-{flag}"
    var b as text = "made-b-{flag}"
    if flag
        return a
    else
        return b
    end if
end fn

fn check() returns nothing
    var first as text = pick(true)
    var second as text = pick(false)
    write "{first} {second}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "made-a-true made-b-false");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the untaken branch's local must still be released, got: {stderr}"
  );
}

/// The same rule for a struct whose owning field is a `text`.
#[test]
fn sibling_returns_release_the_unreturned_struct() {
  let code = r#"
type Person
    name as text
    age as i32
end type

fn pick(flag as bool) returns Person
    var a as Person = Person("first-{flag}", 1)
    var b as Person = Person("second-{flag}", 2)
    if flag
        return a
    else
        return b
    end if
end fn

fn check() returns nothing
    var first as Person = pick(true)
    var second as Person = pick(false)
    write "{first.name} {first.age} {second.name} {second.age}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "first-true 1 second-false 2");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the untaken branch's struct must still release its text, got: {stderr}"
  );
}

/// Returning through a `when` leaves the fall-through path owning the value, so
/// the cleanup must release it there and not on the returning path.
#[test]
fn one_sided_return_keeps_the_fall_through_path_owned() {
  let code = r#"
fn maybe(flag as bool) returns text
    var t as text = "kept-{flag}"
    when flag
        return t
    end when
    write "{t}"
    return "fallback-{flag}"
end fn

fn check() returns nothing
    var returning as text = maybe(true)
    write "{returning}"
    var falling as text = maybe(false)
    write "{falling}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "kept-true\nkept-false\nfallback-false");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the fall-through path owns 't' and must release it, got: {stderr}"
  );
}

/// A struct returned from a local keeps its `text` field readable after the
/// callee's frame is gone, and the caller frees it exactly once.
#[test]
fn returned_struct_text_survives_the_callee_frame() {
  let code = r#"
type Person
    name as text
    age as i32
end type

fn make(n as i32) returns Person
    var p as Person = Person("person-{n}", n)
    return p
end fn

fn check() returns nothing
    var a as Person = make(1)
    var b as Person = make(2)
    write "{a.name} {a.age} {b.name} {b.age}"
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "person-1 1 person-2 2");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "each transferred text is released once by its caller, got: {stderr}"
  );
}

/// Reading a `text` struct field repeatedly does not free the field (T-042).
#[test]
fn repeated_text_field_reads_keep_the_buffer_owned() {
  let code = r#"
type P
    name as text
end type

fn check() returns nothing
    var p as P = P("hello")
    write p.name
    write p.name
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "hello\nhello", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the field's buffer stays owned until scope exit, got: {stderr}"
  );
}

/// A `text` parameter stored into a struct through its constructor is owned by
/// the returned struct, not the callee frame (T-042).
#[test]
fn text_parameter_stored_in_struct_survives_callee_frame() {
  let code = r#"
type P
    name as text
end type

fn make(copy label as text) returns P
    return P(label)
end fn

fn check() returns nothing
    var p as P = make("hello")
    write p.name
    write p.name
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "hello\nhello", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the constructed field owns the parameter copy; got: {stderr}"
  );
}
