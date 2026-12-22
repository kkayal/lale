//! Runtime coverage for `ref of lexicon` / `readonly ref of lexicon` receivers
//! and the LDP-0005 rev 38 origin-slot freeze rules.
//!
//! Covers reads/membership/elements/traversal/equality through a reference
//! receiver, content mutation visible in the owner, readonly rejection,
//! whole-lexicon replacement rejection, origin reassignment visibility, allowed
//! content mutation in operands, compile-time origin-slot freeze violations,
//! compound array-element receivers, and read snapshots when the key call
//! reassigns the origin.

use std::io::Write;
use std::process::{Command, Stdio};

/// Run Lale code through the interpreter with extra CLI arguments, capturing
/// `(stdout, stderr, success)`.
fn run_lale_with_args(args: &[&str], code: &str) -> (String, String, bool) {
  let mut child = Command::new(env!("CARGO_BIN_EXE_lale"))
    .current_dir(env!("CARGO_MANIFEST_DIR"))
    .args(args)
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

fn run_lale(code: &str) -> (String, String, bool) {
  run_lale_with_args(&["run", "--no-color", "-"], code)
}

fn assert_run(code: &str, expected_stdout: &str) {
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "unexpected heap leak: {stderr}"
  );
  assert_eq!(stdout.trim(), expected_stdout, "stderr: {stderr}");
}

fn assert_compile_error(code: &str, expected: &str) {
  let (stdout, stderr, success) = run_lale(code);
  assert!(
    !success,
    "expected a compile error containing '{expected}', but the program ran: stdout={stdout} stderr={stderr}"
  );
  assert!(
    stderr.contains(expected),
    "expected error containing '{expected}', got:\n{stderr}"
  );
}

/// Reads, membership, `.elements`, traversal, and equality all accept a
/// `ref of lexicon` receiver.
#[test]
fn ref_lexicon_receiver_reads_membership_elements_traversal_and_equality() {
  let code = r#"
fn check() returns nothing
    var lex as lexicon of text to i64 = {"a": 1, "b": 2}
    var r as ref of lexicon of text to i64 = ref to lex
    write "{r.elements}"
    var a as i64? = "a" in r
    when a has value
        write "a={value of a}"
    end when
    var present as bool = "b" in r exists
    write "b={present}"
    loop over r with k and v
        write "{k}={v}"
    end loop
    var ro as readonly ref of lexicon of text to i64 = r
    write r == lex
    write r == ro
    write ro == lex
    write r != ro
end fn

check()
"#;
  assert_run(code, "2\na=1\nb=true\na=1\nb=2\ntrue\ntrue\ntrue\nfalse");
}

/// Writable content mutation through a reference receiver (insertion, overwrite,
/// removal) is visible in the owner, while the origin binding is not replaced.
#[test]
fn ref_lexicon_receiver_mutates_content_visible_in_owner() {
  let code = r#"
fn bump(l as ref of lexicon of text to i64) returns nothing
    "b" in l = 20
    remove "a" from l
end fn

fn check() returns nothing
    var lex as lexicon of text to i64 = {"a": 1, "b": 2}
    var r as ref of lexicon of text to i64 = ref to lex
    "c" in r = 3
    write "{lex.elements} {r.elements}"
    bump(r)
    write "{lex.elements}"
    loop over lex with k and v
        write "{k}={v}"
    end loop
    var b as i64? = "b" in lex
    when b has value
        write "b={value of b}"
    end when
    "a" in lex = 10
    bump(ref to lex)
    write "{r.elements}"
end fn

check()
"#;
  assert_run(code, "3 3\n2\nb=20\nc=3\nb=20\n2");
}

/// `readonly ref of lexicon` permits reads and traversal and rejects every
/// mutation form.
#[test]
fn readonly_ref_lexicon_receiver_allows_reads_and_rejects_mutation() {
  assert_run(
    r#"
fn count(l as readonly ref of lexicon of text to i64) returns u64
    return l.elements
end fn

fn check() returns nothing
    var lex as lexicon of text to i64 = {"a": 1, "b": 2}
    var ro as readonly ref of lexicon of text to i64 = ref to lex
    write "{count(ro)} {ro.elements}"
    var a as i64? = "a" in ro
    when a has value
        write "a={value of a}"
    end when
    loop over ro with k and v
        write "{k}={v}"
    end loop
end fn

check()
"#,
    "2 2\na=1\na=1\nb=2",
  );
  assert_compile_error(
    r#"
fn check() returns nothing
    var lex as lexicon of text to i64 = {"a": 1}
    var ro as readonly ref of lexicon of text to i64 = ref to lex
    "b" in ro = 2
end fn
check()
"#,
    "cannot mutate a lexicon through a `readonly` reference",
  );
  assert_compile_error(
    r#"
fn check() returns nothing
    var lex as lexicon of text to i64 = {"a": 1}
    var ro as readonly ref of lexicon of text to i64 = ref to lex
    remove "a" from ro
end fn
check()
"#,
    "cannot remove entries from a lexicon through a `readonly` reference",
  );
  assert_compile_error(
    r#"
fn check() returns nothing
    var lex as lexicon of text to i64 = {"a": 1}
    var other as lexicon of text to i64 = {"b": 2}
    var ro as readonly ref of lexicon of text to i64 = ref to lex
    value at ro = other
end fn
check()
"#,
    "cannot write through a `readonly` reference",
  );
}

/// Whole-lexicon replacement through a writable reference is rejected; only
/// entry-level mutation is allowed.
#[test]
fn whole_lexicon_replacement_through_reference_is_rejected() {
  assert_compile_error(
    r#"
fn check() returns nothing
    var lex as lexicon of text to i64 = {"a": 1}
    var other as lexicon of text to i64 = {"b": 2}
    var r as ref of lexicon of text to i64 = ref to lex
    value at r = other
end fn
check()
"#,
    "whole-lexicon replacement through a reference (`value at r = other`) is rejected",
  );
}

/// The owner's reassignment of the lexicon variable is visible through the
/// reference; reassignment is allowed before and after an operation through the
/// reference (storage references are not frozen).
#[test]
fn origin_reassignment_is_visible_through_ref_and_allowed_around_mutation() {
  let code = r#"
var g as lexicon of text to i64 = {"a": 1}

fn check() returns nothing
    var lex as lexicon of text to i64 = {"a": 1}
    var r as ref of lexicon of text to i64 = ref to lex
    lex = {"b": 2}
    write "{lex.elements} {r.elements}"
    "c" in r = 3
    write "{lex.elements}"
    lex = {"q": 5}
    write "{r.elements}"
    var q as i64? = "q" in r
    when q has value
        write "q={value of q}"
    end when

    var gr as ref of lexicon of text to i64 = ref to g
    "h" in gr = 2
    write "{g.elements}"
    g = {"z": 9}
    write "{gr.elements}"
    "y" in gr = 4
    write "{g.elements}"
end fn

check()
"#;
  assert_run(code, "1 1\n2\n1\nq=5\n2\n1\n2");
}

/// Content mutation through a reference argument during key/value operand
/// evaluation is a permitted side effect; the operation still completes
/// normally.
#[test]
fn content_mutation_in_operand_call_is_allowed() {
  let code = r#"
fn touch(l as ref of lexicon of text to i64) returns i64
    "side" in l = 7
    return 9
end fn

fn key_and_touch(l as ref of lexicon of text to i64) returns text
    "k" in l = 3
    return "a"
end fn

fn check() returns nothing
    var lex as lexicon of text to i64 = {"a": 1}
    var r as ref of lexicon of text to i64 = ref to lex
    "a" in r = touch(r)
    write "{lex.elements} {r.elements}"
    var v as i64? = key_and_touch(r) in r
    when v has value
        write "v={value of v}"
    end when
    write "{lex.elements}"
end fn

check()
"#;
  assert_run(code, "2 2\nv=9\n3");
}

/// Replacing the origin storage slot from a call during operand evaluation is a
/// compile-time freeze violation, for both a global origin and a local
/// sub-object origin.
#[test]
fn origin_slot_freeze_rejects_operand_call_replacing_origin() {
  assert_compile_error(
    r#"
var g as lexicon of text to i64 = {"a": 1}
var g_next as lexicon of text to i64 = {"z": 9}

fn replace_g() returns i64
    g = g_next
    return 5
end fn

fn f(l as ref of lexicon of text to i64) returns nothing
    "a" in l = replace_g()
end fn
"#,
    "freeze violation",
  );
  assert_compile_error(
    r#"
var g as lexicon of text to i64 = {"a": 1}
var g_next as lexicon of text to i64 = {"z": 9}

fn replace_g() returns i64
    g = g_next
    return 5
end fn

fn f(l as ref of lexicon of text to i64) returns nothing
    "a" in l = replace_g()
end fn
"#,
    "origin storage slot of receiver 'l' is frozen",
  );
  assert_compile_error(
    r#"
type Box
    lex as lexicon of text to i64
end type

fn replace_box(b as ref of Box) returns i64
    b.lex = {"z": 9}
    return 5
end fn

fn check() returns nothing
    var box as Box = Box({"a": 1})
    var r as ref of lexicon of text to i64 = ref to box.lex
    "a" in r = replace_box(ref to box)
end fn
check()
"#,
    "origin storage slot 'box.lex' of receiver 'r' is frozen",
  );
}

/// A local origin does not alias an unrelated global of the same lexicon type,
/// so a call replacing that global is allowed in the operand.
#[test]
fn local_origin_reference_receiver_allows_unrelated_global_replacement() {
  let code = r#"
var g as lexicon of text to i64 = {"g": 1}

fn replace_g() returns i64
    g = {"z": 2}
    return 5
end fn

fn check() returns nothing
    var lex as lexicon of text to i64 = {"a": 1}
    var r as ref of lexicon of text to i64 = ref to lex
    "a" in r = replace_g()
    write "{lex.elements}"
    write "{g.elements}"
end fn

check()
"#;
  assert_run(code, "1\n1");
}

/// A compound receiver through a reference to an array of lexicons mutates the
/// selected element in the owner.
#[test]
fn compound_ref_array_element_receiver_mutates_owner() {
  let code = r#"
fn check() returns nothing
    var a as lexicon of text to i64 = {"x": 1}
    var b as lexicon of text to i64 = {"y": 2}
    var xs as array of lexicon of text to i64 = [a, b]
    var r as ref of array of lexicon of text to i64 = ref to xs
    "k" in r[1] = 5
    remove "x" from r[1]
    var o as i64? = "k" in xs[1]
    when o has value
        write "{value of o}"
    end when
    var ox as i64? = "x" in xs[1]
    when ox has no value
        write "x removed"
    end when
    write "{xs[1].elements} {xs[2].elements}"
end fn

check()
"#;
  assert_run(code, "5\nx removed\n1 1");
}

/// A read through a reference receiver captures the receiver object before the
/// key call; reassigning the origin during the key call does not change the
/// captured read, and the origin keeps its new value.
#[test]
fn ref_receiver_read_snapshot_survives_origin_reassignment() {
  let code = r#"
var g as lexicon of text to i64 = {"a": 1}

fn key_and_rebind() returns text
    g = {"b": 2}
    return "a"
end fn

fn check() returns nothing
    var r as ref of lexicon of text to i64 = ref to g
    var v as i64? = key_and_rebind() in r
    when v has value
        write "v={value of v}"
    end when
    when v has no value
        write "v=absent"
    end when
    var b as i64? = "b" in r
    when b has value
        write "b={value of b}"
    end when
    write "elements={g.elements}"
    var present as bool = key_and_rebind() in r exists
    write "exists={present}"
    write "elements2={g.elements}"
end fn

check()
"#;
  assert_run(code, "v=1\nb=2\nelements=1\nexists=false\nelements2=1");
}

/// Failure cleanup through a local reference receiver: a value trap releases
/// the key temporary exactly as for an owning or parameter receiver.
#[test]
fn local_ref_receiver_mutation_releases_key_temporary_on_value_trap() {
  fn program(key_expr: &str) -> String {
    format!(
      r#"
var missing as text? = nothing

fn boom() returns text
    return value of missing
end fn

fn check() returns nothing
    var t as lexicon of text to text = {{"a": "alpha"}}
    var r as ref of lexicon of text to text = ref to t
    {key_expr} in r = boom()
end fn
check()
"#
    )
  }

  let (_, temp_err, temp_ok) = run_lale_with_args(
    &["run", "--no-color", "--alloc-fail-at", "1000", "-"],
    &program("(\"k1\" ~ \"k2\")"),
  );
  let (_, plain_err, plain_ok) = run_lale_with_args(
    &["run", "--no-color", "--alloc-fail-at", "1000", "-"],
    &program("\"k\""),
  );
  assert!(!temp_ok && !plain_ok);
  assert!(
    temp_err.contains("unwrapped absent optional")
      && plain_err.contains("unwrapped absent optional"),
    "the intended trap must fire: {temp_err}"
  );
  let leaks = |stderr: &str| -> usize {
    stderr
      .lines()
      .find_map(|line| line.strip_prefix("HEAP LEAK: "))
      .and_then(|rest| rest.split_whitespace().next())
      .and_then(|count| count.parse().ok())
      .unwrap_or(0)
  };
  assert_eq!(
    leaks(&temp_err),
    leaks(&plain_err),
    "a failed reference-receiver mutation must release its key temporary:\n{temp_err}\n---\n{plain_err}"
  );
}
