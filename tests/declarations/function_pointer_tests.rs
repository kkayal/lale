//! Typed function pointers and indirect `call` (T-023).
//!
//! A function type is written `fn (params) returns ret`; `pointer to <fn>`
//! yields a typed code pointer, and `call cb(args)` invokes it through the
//! declared signature.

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
fn function_pointer_can_be_declared_inferred_and_called() {
  let code = r#"
fn compare(a as i32, b as i32) returns i32
    return a - b
end fn

fn run() returns nothing
    var cb as fn (i32, i32) returns i32 = pointer to compare
    var inferred = pointer to compare
    var r as i32 = 0
    r = call cb(30, 12)
    var r2 as i32 = 0
    r2 = call inferred(20, 5)
    write "{r} {r2}"
end fn

run()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "stderr: {stderr}");
  assert_eq!(stdout.trim(), "18 15", "stderr: {stderr}");
}

#[test]
fn callback_parameter_and_returned_function_pointer() {
  let code = r#"
fn add(a as i32, b as i32) returns i32
    return a + b
end fn

fn apply(op as fn (i32, i32) returns i32, x as i32, y as i32) returns i32
    return call op(x, y)
end fn

fn pick() returns fn (i32, i32) returns i32
    return pointer to add
end fn

fn run() returns nothing
    var cb as fn (i32, i32) returns i32 = pick()
    var r as i32 = 0
    r = apply(pointer to add, 3, 4)
    var r2 as i32 = 0
    r2 = call cb(10, 20)
    write "{r} {r2}"
end fn

run()
"#;
  let (stdout, stderr, success) = run_lale_roundtrip(code);
  assert!(success, "stderr: {stderr}");
  assert_eq!(stdout.trim(), "7 30", "stderr: {stderr}");
}

#[test]
fn function_pointers_in_struct_fields_globals_and_arrays() {
  let code = r#"
fn inc(a as i32) returns i32
    return a + 1
end fn

fn dec(a as i32) returns i32
    return a - 1
end fn

type Ops
    op as fn (i32) returns i32
end type

var saved as fn (i32) returns i32 = pointer to inc

fn run() returns nothing
    var o as Ops = Ops(pointer to dec)
    var cb as fn (i32) returns i32 = o.op
    var r as i32 = 0
    r = call cb(10)
    var r2 as i32 = 0
    r2 = call saved(10)
    var table as array of fn (i32) returns i32 = [pointer to inc]
    var r3 as i32 = 0
    r3 = call table[1](20)
    write "{r} {r2} {r3}"
end fn

run()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "stderr: {stderr}");
  assert_eq!(stdout.trim(), "9 11 21", "stderr: {stderr}");
}

#[test]
fn function_type_carries_units() {
  let code = r#"
fn scale(x as f64 in <m>) returns f64 in <m>
    return x * 2.0
end fn

fn run() returns nothing
    var cb as fn (f64 in <m>) returns f64 in <m> = pointer to scale
    var y as f64 in <m> = 0.0 <m>
    y = call cb(3.0 <m>)
    write "{y}"
end fn

run()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "stderr: {stderr}");
  assert_eq!(stdout.trim(), "6", "stderr: {stderr}");
}

#[test]
fn extern_function_pointer_is_called_through_pointer() {
  let code = r#"
import fn signature pow(x as f64, y as f64) returns f64

fn run() returns nothing
    var fp as fn (f64, f64) returns f64 = pointer to pow
    var r as f64 = 0.0
    r = call fp(2.0, 3.0)
    write "{r}"
end fn

run()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "stderr: {stderr}");
  assert_eq!(stdout.trim(), "8", "stderr: {stderr}");
}

#[test]
fn overloaded_function_pointer_resolves_from_explicit_type() {
  let code = r#"
fn tag(a as i32) returns i32
    return a + 1
end fn

fn tag(a as i64) returns i64
    return a + 2
end fn

fn run() returns nothing
    var cb as fn (i32) returns i32 = pointer to tag
    var r as i32 = 0
    r = call cb(5)
    var cb64 as fn (i64) returns i64 = pointer to tag
    var r64 as i64 = 0
    r64 = call cb64(5)
    write "{r} {r64}"
end fn

run()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "stderr: {stderr}");
  assert_eq!(stdout.trim(), "6 7", "stderr: {stderr}");
}

#[test]
fn overloaded_function_pointer_without_context_is_an_error() {
  let code = r#"
fn tag(a as i32) returns i32
    return a + 1
end fn

fn tag(a as i64) returns i64
    return a + 2
end fn

fn run() returns nothing
    var cb = pointer to tag
    var r as i32 = 0
    r = call cb(5)
    write "{r}"
end fn

run()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(!success, "expected failure; stderr: {stderr}");
  assert!(
    stderr.contains("overloaded function 'tag' requires an explicit function pointer type"),
    "stderr: {stderr}"
  );
}

#[test]
fn mismatched_function_type_is_rejected() {
  let code = r#"
fn compare(a as i32, b as i32) returns i32
    return a - b
end fn

fn run() returns nothing
    var cb as fn (i64, i64) returns i64 = pointer to compare
    write "unreachable"
end fn

run()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(!success, "expected failure; stderr: {stderr}");
  assert!(
    stderr.contains("type mismatch") || stderr.contains("Type mismatch"),
    "stderr: {stderr}"
  );
}

#[test]
fn indirect_call_argument_errors_are_reported() {
  let wrong_count = r#"
fn compare(a as i32, b as i32) returns i32
    return a - b
end fn

fn run() returns nothing
    var cb as fn (i32, i32) returns i32 = pointer to compare
    write "{call cb(1)}"
end fn

run()
"#;
  let (_stdout, stderr, success) = run_lale(wrong_count);
  assert!(!success, "expected failure; stderr: {stderr}");
  assert!(
    stderr.contains("expects 2 argument(s) but got 1"),
    "stderr: {stderr}"
  );

  let wrong_type = r#"
fn compare(a as i32, b as i32) returns i32
    return a - b
end fn

fn run() returns nothing
    var cb as fn (i32, i32) returns i32 = pointer to compare
    write "{call cb(1 as i32, true)}"
end fn

run()
"#;
  let (_stdout, stderr, success) = run_lale(wrong_type);
  assert!(!success, "expected failure; stderr: {stderr}");
  assert!(
    stderr.contains("type mismatch in indirect call"),
    "stderr: {stderr}"
  );
}

#[test]
fn bare_call_through_a_function_pointer_variable_is_rejected() {
  let code = r#"
fn compare(a as i32, b as i32) returns i32
    return a - b
end fn

fn run() returns nothing
    var cb as fn (i32, i32) returns i32 = pointer to compare
    write "{cb(1, 2)}"
end fn

run()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(!success, "expected failure; stderr: {stderr}");
  assert!(
    stderr.contains("call it with `call cb(...)`"),
    "stderr: {stderr}"
  );
}

#[test]
fn call_requires_a_function_pointer_target() {
  let code = r#"
fn run() returns nothing
    var x as i32 = 5
    write "{call x(1)}"
end fn

run()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(!success, "expected failure; stderr: {stderr}");
  assert!(
    stderr.contains("`call` requires a function pointer"),
    "stderr: {stderr}"
  );
}

#[test]
fn indirect_call_unit_mismatch_is_rejected() {
  let code = r#"
fn scale(x as f64 in <m>) returns f64 in <m>
    return x * 2.0
end fn

fn run() returns nothing
    var cb as fn (f64 in <m>) returns f64 in <m> = pointer to scale
    var y as f64 in <m> = 0.0 <m>
    y = call cb(3.0 <s>)
    write "{y}"
end fn

run()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(!success, "expected failure; stderr: {stderr}");
  assert!(
    stderr.contains("unit mismatch in indirect call"),
    "stderr: {stderr}"
  );
}

#[test]
fn void_and_zero_argument_function_pointer() {
  let code = r#"
fn hello() returns nothing
    write "hi"
end fn

fn run() returns nothing
    var cb as fn () returns nothing = pointer to hello
    call cb()
end fn

run()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "stderr: {stderr}");
  assert_eq!(stdout.trim(), "hi", "stderr: {stderr}");
}

#[test]
fn direct_member_and_index_indirect_calls() {
  let code = r#"
fn inc(x as i32) returns i32
    return x + 1
end fn

type Ops
    op as fn (i32) returns i32
end type

fn run() returns nothing
    var o as Ops = Ops(pointer to inc)
    var r as i32 = 0
    r = call o.op(4)
    var table as array of fn (i32) returns i32 = [pointer to inc]
    var r2 as i32 = 0
    r2 = call table[1](9)
    write "{r} {r2}"
end fn

run()
"#;
  let (stdout, stderr, success) = run_lale_roundtrip(code);
  assert!(success, "stderr: {stderr}");
  assert_eq!(stdout.trim(), "5 10", "stderr: {stderr}");
}

#[test]
fn higher_order_function_pointer_parameter() {
  let code = r#"
fn inc(x as i32) returns i32
    return x + 1
end fn

fn twice(op as fn (i32) returns i32, x as i32) returns i32
    return call op(call op(x))
end fn

fn run() returns nothing
    var cb as fn (i32) returns i32 = pointer to inc
    var ho as fn (fn (i32) returns i32, i32) returns i32 = pointer to twice
    var r as i32 = 0
    r = call ho(cb, 5)
    write "{r}"
end fn

run()
"#;
  let (stdout, stderr, success) = run_lale_roundtrip(code);
  assert!(success, "stderr: {stderr}");
  assert_eq!(stdout.trim(), "7", "stderr: {stderr}");
}

#[test]
fn function_pointer_reassignment_and_global_assignment() {
  let code = r#"
fn inc(x as i32) returns i32
    return x + 1
end fn

fn dec(x as i32) returns i32
    return x - 1
end fn

var saved as fn (i32) returns i32 = pointer to inc

fn choose(flag as bool) returns fn (i32) returns i32
    var cb as fn (i32) returns i32 = pointer to inc
    when flag
        cb = pointer to dec
    end when
    return cb
end fn

fn show() returns i32
    var r as i32 = 0
    r = call saved(10)
    return r
end fn

fn run() returns i32
    var cb as fn (i32) returns i32 = choose(true)
    var r as i32 = 0
    r = call cb(10)
    return r
end fn

var first as i32 = 0
var second as i32 = 0
first = run()
saved = pointer to dec
second = show()
write "{first} {second}"
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "stderr: {stderr}");
  assert_eq!(stdout.trim(), "9 9", "stderr: {stderr}");
}

#[test]
fn overloaded_function_pointer_resolves_in_all_contexts() {
  let code = r#"
fn tag(a as i32) returns i32
    return a + 1
end fn

fn tag(a as i64) returns i64
    return a + 2
end fn

fn pick() returns fn (i32) returns i32
    return pointer to tag
end fn

fn use_op(op as fn (i32) returns i32) returns i32
    return call op(1)
end fn

type Ops
    op as fn (i32) returns i32
end type

fn run() returns nothing
    var r as i32 = 0
    r = call (pick())(1)
    var r2 as i32 = 0
    r2 = use_op(pointer to tag)
    var table as array of fn (i32) returns i32 = [pointer to tag]
    var r3 as i32 = 0
    r3 = call table[1](3)
    var o as Ops = Ops(pointer to tag)
    var r4 as i32 = 0
    r4 = call o.op(4)
    var cb as fn (i32) returns i32 = pointer to tag
    cb = pointer to tag
    var r5 as i32 = 0
    r5 = call cb(5)
    write "{r} {r2} {r3} {r4} {r5}"
end fn

run()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "stderr: {stderr}");
  assert_eq!(stdout.trim(), "2 2 4 5 6", "stderr: {stderr}");
}

#[test]
fn overloaded_unit_functions_resolve_by_function_type_units() {
  let code = r#"
fn shift(x as f64 in <m>) returns f64 in <m>
    return x + 1.0 <m>
end fn

fn shift(x as f64 in <s>) returns f64 in <s>
    return x + 2.0 <s>
end fn

fn run() returns nothing
    var cb as fn (f64 in <m>) returns f64 in <m> = pointer to shift
    var y as f64 in <m> = 0.0 <m>
    y = call cb(10.0 <m>)
    write "{y}"
end fn

run()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "stderr: {stderr}");
  assert_eq!(stdout.trim(), "11", "stderr: {stderr}");
}

#[test]
fn function_pointer_with_reference_parameter() {
  let code = r#"
fn total(xs as readonly ref of array of i32) returns i32
    var s as i32 = 0
    loop var i as u64 from 1 to xs.elements
        s = s + xs[i]
    end loop
    return s
end fn

fn run() returns nothing
    var a as array of i32 = [1, 2, 3]
    var cb as fn (readonly ref of array of i32) returns i32 = pointer to total
    var r as i32 = 0
    r = call cb(ref to a)
    write "{r}"
end fn

run()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "stderr: {stderr}");
  assert_eq!(stdout.trim(), "6", "stderr: {stderr}");
}

#[test]
fn export_c_function_pointer_is_callable() {
  let code = r#"
export C fn addone(x as i32) returns i32
    return x + 1
end fn

fn run() returns nothing
    var cb as fn (i32) returns i32 = pointer to addone
    var r as i32 = 0
    r = call cb(4)
    write "{r}"
end fn

run()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "stderr: {stderr}");
  assert_eq!(stdout.trim(), "5", "stderr: {stderr}");
}

#[test]
fn function_pointer_works_in_lale_test_mode() {
  let code = r#"
fn inc(x as i32) returns i32
    return x + 1
end fn

test suite fp
    test case indirect_call
        var cb as fn (i32) returns i32 = pointer to inc
        var r as i32 = 0
        r = call cb(1)
        assert r == 2 as i32
    end test case
end test suite
"#;
  let (stdout, stderr, success) = run_lale_with(code, &["test", "--no-color", "-"]);
  assert!(success, "stderr: {stderr}");
  assert!(
    stderr.contains("Pass: fp / indirect_call"),
    "stdout: {stdout}; stderr: {stderr}"
  );
}

#[test]
fn function_pointer_comparison_is_rejected_at_compile_time() {
  let code = r#"
fn inc(x as i32) returns i32
    return x + 1
end fn

fn run() returns nothing
    var cb as fn (i32) returns i32 = pointer to inc
    write "{cb == cb}"
end fn

run()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(!success, "expected failure; stderr: {stderr}");
  assert!(
    stderr.contains("not defined for a function pointer"),
    "stderr: {stderr}"
  );
}

#[test]
fn overloaded_function_pointer_no_match_is_an_error() {
  let code = r#"
fn tag(a as i32) returns i32
    return a + 1
end fn

fn tag(a as i64) returns i64
    return a + 2
end fn

fn run() returns nothing
    var cb as fn (i32) returns i64 = pointer to tag
    write "unreachable"
end fn

run()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(!success, "expected failure; stderr: {stderr}");
  assert!(
    stderr.contains("No overload of 'tag' matches function type"),
    "stderr: {stderr}"
  );
}

#[test]
fn unsafe_value_at_on_function_pointer_is_rejected() {
  let code = r#"
fn inc(x as i32) returns i32
    return x + 1
end fn

fn run() returns nothing
    var cb as fn (i32) returns i32 = pointer to inc
    var r as i32 = unsafe value at cb
    write "{r}"
end fn

run()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(!success, "expected failure; stderr: {stderr}");
  assert!(
    stderr.contains("requires a raw `pointer`"),
    "stderr: {stderr}"
  );
}

#[test]
fn callback_taking_extern_is_rejected_at_runtime() {
  let code = r#"
import fn signature qsort(base as pointer, n as u64, size as u64, cmp as fn (pointer, pointer) returns i32) returns nothing

fn compare(a as pointer, b as pointer) returns i32
    return 0 as i32
end fn

fn run() returns nothing
    var p as pointer = 0 as pointer
    qsort(p, 0, 4, pointer to compare)
end fn

run()
"#;
  let (_stdout, stderr, success) = run_lale(code);
  assert!(!success, "expected failure; stderr: {stderr}");
  assert!(
    stderr.contains("Undefined function: 'qsort' not found"),
    "stderr: {stderr}"
  );
}

#[test]
fn print_ast_includes_function_types_and_indirect_calls() {
  let code = r#"
fn f(x as i32) returns i32
    return x
end fn

fn run() returns nothing
    var cb as fn (i32) returns i32 = pointer to f
    call cb(1)
    write "{call cb(2)}"
end fn

run()
"#;
  let (stdout, stderr, success) = run_lale_with(code, &["run", "--no-color", "--print-ast", "-"]);
  assert!(success, "--print-ast failed; stderr: {stderr}");
  assert!(stdout.contains("IndirectCall"), "stdout: {stdout}");
  assert!(
    stdout.contains("Function(fn (i32) returns i32)"),
    "stdout: {stdout}"
  );
}
