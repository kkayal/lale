//! Optional dynamic arrays (`array of T?`, LDP-0003 Phase 4b-0).
//!
//! An optional array is the generic optional packing around an array descriptor:
//! it is either `nothing` or one owned descriptor. It exists so `grow` can take
//! an optional initialiser (`nothing` skips the grow, §2.1.8 / Annex B) and so
//! `inverse` can return the optional form of a rank-2 array (Phase 6).
//!
//! These tests cover construction (`nothing`, an auto-wrapped literal), `has
//! value` / `value of`, copy independence, reassignment (including clearing to
//! `nothing`), parameters and returns, the IR round-trip, and leak-free
//! destruction for locals and globals.

use std::io::Write;
use std::process::{Command, Stdio};

/// Run Lale code through the interpreter and capture `(stdout, stderr, success)`.
fn run_lale(code: &str) -> (String, String, bool) {
  run_lale_with(code, &["run", "--no-color", "-"])
}

/// Run Lale code with `--roundtrip` (serialise, deserialise, execute).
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

fn assert_no_leak(stderr: &str) {
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the optional array must be destroyed without leaking: {stderr}"
  );
}

/// A stored optional array is a valid `grow` initialiser: a present value is
/// appended, and `nothing` skips the grow. Binding the producer's result to a
/// variable first (rather than calling it inline) used to collapse the type
/// spelling to the bare word `array` and fail during code generation.
#[test]
fn grow_accepts_a_stored_optional_initialiser() {
  let code = r#"
fn try_read(n as u64) returns array of i32?
    when n > 0 as u64
        var xs as array of i32 = [7, 8, 9]
        return xs
    end when
    return nothing
end fn

fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    var more as array of i32? = try_read(3 as u64)
    grow xs by more
    write xs.elements

    var none as array of i32? = try_read(0 as u64)
    grow xs by none
    write xs.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "6\n6", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

#[test]
fn nothing_and_present_are_both_constructible() {
  let code = r#"
fn check() returns nothing
    var empty as array of i32? = nothing
    when empty has no value
        write "none"
    end when

    var present as array of i32? = [1, 2, 3]
    when present has value
        var xs as array of i32 = value of present
        write xs.elements
        write xs[2]
    end when
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "none\n3\n2", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

#[test]
fn a_copy_of_an_optional_array_is_independent() {
  let code = r#"
fn check() returns nothing
    var original as array of i32? = [1, 2, 3]
    var copy as array of i32? = original

    when copy has value
        var changed as array of i32 = value of copy
        changed[1] = 99
    end when

    when original has value
        var read_back as array of i32 = value of original
        write read_back[1]
    end when
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "1",
    "modifying the copy must not reach the original: {stderr}"
  );
  assert_no_leak(&stderr);
}

#[test]
fn reassignment_replaces_and_releases_the_payload() {
  let code = r#"
fn check() returns nothing
    var xs as array of i32? = [1, 2, 3]
    xs = [5, 6]
    when xs has value
        var read_back as array of i32 = value of xs
        write read_back[2]
    end when

    xs = nothing
    when xs has no value
        write "cleared"
    end when

    xs = [7, 8, 9]
    when xs has value
        var last as array of i32 = value of xs
        write last[3]
    end when
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "6\ncleared\n9", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

#[test]
fn optional_arrays_pass_to_and_return_from_functions() {
  let code = r#"
fn try_read(n as u64) returns array of i32?
    when n > 0
        var xs as array of i32 = [7, 8, 9]
        return xs
    end when
    return nothing
end fn

fn count(o as array of i32?) returns u64
    if o has value
        var xs as array of i32 = value of o
        return xs.elements
    else
        return 0 as u64
    end if
end fn

fn check() returns nothing
    var good as array of i32? = try_read(1 as u64)
    var empty as array of i32? = try_read(0 as u64)
    write count(good)
    write count(empty)
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "3\n0", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

#[test]
fn a_local_optional_array_is_destroyed_at_frame_exit() {
  let code = r#"
fn build() returns i32
    var xs as array of i32? = [1, 2, 3]
    when xs has value
        var read_back as array of i32 = value of xs
        return read_back[2]
    end when
    return 0
end fn

write build()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "2", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

#[test]
fn optional_arrays_survive_the_ir_roundtrip() {
  let code = r#"
fn try_read(n as u64) returns array of i32?
    when n > 0
        var xs as array of i32 = [4, 5]
        return xs
    end when
    return nothing
end fn

fn check() returns nothing
    var present as array of i32? = try_read(1 as u64)
    when present has value
        var xs as array of i32 = value of present
        write xs[1]
    end when

    var empty as array of i32? = try_read(0 as u64)
    when empty has no value
        write "none"
    end when
end fn

check()
"#;
  let plain = run_lale(code);
  let roundtrip = run_lale_roundtrip(code);
  assert!(plain.2, "plain run failed: {}", plain.1);
  assert!(roundtrip.2, "roundtrip run failed: {}", roundtrip.1);
  assert_eq!(
    plain.0, roundtrip.0,
    "round-trip output must match the plain run"
  );
  assert_eq!(plain.0.trim(), "4\nnone", "stderr: {}", plain.1);
  assert_no_leak(&plain.1);
  assert_no_leak(&roundtrip.1);
}

/// A returned array literal transfers its payload into the optional result
/// instead of being deep-copied and left behind: the literal is an owned rvalue,
/// so the return moves it (LDP-0003 §3.1.2).
#[test]
fn returning_an_array_literal_through_an_optional_moves_the_payload() {
  let code = r#"
fn maybe(flag as bool) returns array of i32?
    if flag
        return [1, 2, 3]
    else
        return nothing
    end if
end fn

fn maybe_grid(flag as bool) returns 2D array of f64?
    if flag
        return [[1.5, 2.5], [3.5, 4.5]]
    else
        return nothing
    end if
end fn

fn check() returns nothing
    var present as array of i32? = maybe(true)
    when present has value
        var xs as array of i32 = value of present
        write xs.elements
    end when
    var absent as array of i32? = maybe(false)
    write (absent has no value)
    var grid as 2D array of f64? = maybe_grid(true)
    when grid has value
        var m as 2D array of f64 = value of grid
        write m[2][2]
    end when
end fn

check()
"#;
  let plain = run_lale(code);
  let roundtrip = run_lale_roundtrip(code);
  assert!(plain.2, "plain run failed: {}", plain.1);
  assert!(roundtrip.2, "roundtrip run failed: {}", roundtrip.1);
  assert_eq!(plain.0.trim(), "3\ntrue\n4.5", "stderr: {}", plain.1);
  assert_eq!(
    plain.0, roundtrip.0,
    "round-trip output must match the plain run"
  );
  assert_no_leak(&plain.1);
  assert_no_leak(&roundtrip.1);
}

/// A by-value optional-array parameter is handed to the callee, which returns
/// it again: the payload crosses two boundaries without an extra copy or a
/// double release.
#[test]
fn an_optional_array_parameter_can_be_returned() {
  let code = r#"
fn identity(o as array of i32?) returns array of i32?
    return o
end fn

fn count(o as array of i32?) returns u64
    when o has value
        var xs as array of i32 = value of o
        return xs.elements
    end when
    return 0 as u64
end fn

fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    var back as array of i32? = identity(xs)
    write count(back)
    write count(xs)
    write count(identity(xs))
end fn

check()
"#;
  let plain = run_lale(code);
  let roundtrip = run_lale_roundtrip(code);
  assert!(plain.2, "plain run failed: {}", plain.1);
  assert!(roundtrip.2, "roundtrip run failed: {}", roundtrip.1);
  assert_eq!(plain.0.trim(), "3\n3\n3", "stderr: {}", plain.1);
  assert_eq!(
    plain.0, roundtrip.0,
    "round-trip output must match the plain run"
  );
  assert_no_leak(&plain.1);
  assert_no_leak(&roundtrip.1);
}

/// Reassigning an optional array from a call moves the call's payload. The
/// stored descriptor used to point at a buffer the statement-end release had
/// already freed, so the next read failed at run time.
#[test]
fn reassigning_from_a_call_moves_the_payload() {
  let code = r#"
fn make() returns array of i32
    return [1, 2, 3]
end fn

fn check() returns nothing
    var o as array of i32? = [9]
    o = make()
    when o has value
        var xs as array of i32 = value of o
        write xs[2]
    end when
end fn

check()
"#;
  let plain = run_lale(code);
  let roundtrip = run_lale_roundtrip(code);
  assert!(plain.2, "plain run failed: {}", plain.1);
  assert!(roundtrip.2, "roundtrip run failed: {}", roundtrip.1);
  assert_eq!(plain.0.trim(), "2", "stderr: {}", plain.1);
  assert_eq!(
    plain.0, roundtrip.0,
    "round-trip output must match the plain run"
  );
  assert_no_leak(&plain.1);
  assert_no_leak(&roundtrip.1);
}

/// `== nothing` / `!= nothing` is the expression form of the presence test
/// (LDP-0003 §3.1.2). Both operand orders, a parenthesised `nothing`, the
/// scalar optional form, and a later `value of` are covered.
#[test]
fn optional_equality_with_nothing_tests_presence() {
  let code = r#"
fn maybe(flag as bool) returns array of i32?
    if flag
        return [1, 2]
    else
        return nothing
    end if
end fn

fn check() returns nothing
    var present as array of i32? = maybe(true)
    var absent as array of i32? = maybe(false)
    write (present == nothing)
    write (present != nothing)
    write (nothing == present)
    write (nothing != absent)
    write (absent == nothing)
    write (absent != nothing)
    write (absent == (nothing))

    var n as i32? = nothing
    var m as i32? = 5 as i32?
    write (n == nothing)
    write (n != nothing)
    write (m == nothing)
    write (m != nothing)

    when present has value
        var xs as array of i32 = value of present
        write xs.elements
    end when
end fn

check()
"#;
  let plain = run_lale(code);
  let roundtrip = run_lale_roundtrip(code);
  assert!(plain.2, "plain run failed: {}", plain.1);
  assert!(roundtrip.2, "roundtrip run failed: {}", roundtrip.1);
  assert_eq!(
    plain.0.trim(),
    "false\ntrue\nfalse\nfalse\ntrue\nfalse\ntrue\ntrue\nfalse\nfalse\ntrue\n2",
    "stderr: {}",
    plain.1
  );
  assert_eq!(
    plain.0, roundtrip.0,
    "round-trip output must match the plain run"
  );
  assert_no_leak(&plain.1);
  assert_no_leak(&roundtrip.1);
}

/// The presence comparison takes any optional operand: a struct field and a
/// call result (an owned rvalue) as well as a variable.
#[test]
fn optional_equality_with_nothing_reads_a_field_and_an_rvalue() {
  let code = r#"
type Holder
    maybe as array of i32?
end type

fn maybe(flag as bool) returns array of i32?
    if flag
        return [3, 4]
    else
        return nothing
    end if
end fn

fn check() returns nothing
    var h as Holder = Holder([3, 4])
    write (h.maybe != nothing)
    h.maybe = nothing
    write (h.maybe == nothing)
    write (maybe(true) == nothing)
    write (maybe(false) != nothing)
end fn

check()
"#;
  let plain = run_lale(code);
  let roundtrip = run_lale_roundtrip(code);
  assert!(plain.2, "plain run failed: {}", plain.1);
  assert!(roundtrip.2, "roundtrip run failed: {}", roundtrip.1);
  assert_eq!(
    plain.0.trim(),
    "true\ntrue\nfalse\nfalse",
    "stderr: {}",
    plain.1
  );
  assert_eq!(
    plain.0, roundtrip.0,
    "round-trip output must match the plain run"
  );
  assert_no_leak(&plain.1);
  assert_no_leak(&roundtrip.1);
}
