//! General reference runtime coverage (LDP-0012, LDP-0013 §3.1.4).
//!
//! Exercises storage and count-carrying references through the interpreter:
//! scalar/optional/struct reads and writes, `value at` snapshots, readonly
//! rejection, `ref to` literal and temporary rules, projections, references in
//! struct/enum fields, references to globals, `copy of`, and escape rejection.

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

/// A storage reference to a scalar reads and writes the origin slot, sees the
/// owner's later reassignment, and can be rebound to another origin.
#[test]
fn scalar_storage_reference_reads_writes_and_follows_reassignment() {
  let code = r#"
fn bump(a as ref of i32) returns nothing
    value at a = (value at a) + 1
end fn

fn check() returns nothing
    var n as i32 = 7
    var r as ref of i32 = ref to n
    write value at r
    value at r = 9
    write n
    n = 12
    write value at r
    bump(r)
    write n
    var m as i32 = 20
    r = ref to m
    write value at r
    value at r = 21
    write n
    write m
end fn

check()
"#;
  assert_run(code, "7\n9\n12\n13\n20\n13\n21");
}

/// `ref of T?` targets the optional slot: `value at r` reads the current
/// presence/payload, and `value at r = v` applies the optional wrap rule. This
/// includes optional struct and optional array targets.
#[test]
fn optional_reference_target_wraps_and_reads() {
  let code = r#"
type Point
    x as i32
    y as i32
end type

fn check() returns nothing
    var o as i32? = nothing
    var r as ref of i32? = ref to o
    var before as i32? = value at r
    write before has value
    value at r = 5
    var present as i32? = value at r
    write present has value
    when present has value
        write value of present
    end when
    value at r = nothing
    var absent as i32? = value at r
    write absent has value

    var po as Point? = nothing
    var rpo as ref of Point? = ref to po
    value at rpo = Point(2, 3)
    var curp as Point? = value at rpo
    when curp has value
        var pv as Point = value of curp
        write "{pv.x} {pv.y}"
    end when

    var oa as array of i32? = [4, 5]
    var roa as ref of array of i32? = ref to oa
    write (value at roa) has value
    var av as array of i32? = value at roa
    when av has value
        var arr as array of i32 = value of av
        write arr
    end when
    value at roa = nothing
    write (value at roa) has value
end fn

check()
"#;
  assert_run(code, "false\ntrue\n5\nfalse\n2 3\ntrue\n[4, 5]\nfalse");
}

/// `readonly ref` denies every write through the holder, including `value at`
/// writes and projections, while reads remain valid.
#[test]
fn readonly_reference_rejects_writes_but_allows_reads() {
  assert_run(
    r#"
type Point
    x as i32
end type

fn check() returns nothing
    var p as Point = Point(4)
    var ro as readonly ref of Point = ref to p
    write ro.x
    var n as i32 = 1
    var rn as readonly ref of i32 = ref to n
    write value at rn
end fn

check()
"#,
    "4\n1",
  );
  assert_compile_error(
    r#"
fn check() returns nothing
    var n as i32 = 7
    var ro as readonly ref of i32 = ref to n
    value at ro = 9
end fn
check()
"#,
    "cannot write through a `readonly` reference",
  );
  assert_compile_error(
    r#"
type Point
    x as i32
end type

fn check() returns nothing
    var p as Point = Point(1)
    var ro as readonly ref of Point = ref to p
    ro.x = 5
end fn
check()
"#,
    "cannot write through a `readonly` reference",
  );
  assert_compile_error(
    r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2]
    var ro as readonly ref of array of i32 = ref to xs
    ro[1] = 5
end fn
check()
"#,
    "cannot write through a `readonly` reference",
  );
}

/// `ref to "literal"` has static storage and yields `readonly ref of text`;
/// a writable `ref of text` rejects it.
#[test]
fn ref_to_text_literal_is_readonly() {
  assert_run(
    r#"
fn take(r as readonly ref of text) returns text
    return copy of r
end fn

fn check() returns nothing
    var r as readonly ref of text = ref to "literal"
    write r
    write r.bytes
    var c as text = copy of r
    write c
    write take(ref to "literal")
end fn

check()
"#,
    "literal\n7\nliteral\nliteral",
  );
  assert_compile_error(
    r#"
fn check() returns nothing
    var r as ref of text = ref to "literal"
end fn
check()
"#,
    "declared type is 'ref of text' but initializer has type 'readonly ref of text'",
  );
}

/// `ref to` requires addressable stored storage: call results and array
/// literals are rejected as temporaries.
#[test]
fn ref_to_temporary_is_rejected() {
  assert_compile_error(
    r#"
fn make() returns array of i32
    var xs as array of i32 = [1, 2]
    return xs
end fn

fn check() returns nothing
    var r as ref of array of i32 = ref to make()
end fn
check()
"#,
    "`ref to` requires an addressable stored value; a temporary cannot be referenced",
  );
  assert_compile_error(
    r#"
fn check() returns nothing
    var r as ref of array of i32 = ref to [1, 2, 3]
end fn
check()
"#,
    "`ref to` requires an addressable stored value; a temporary cannot be referenced",
  );
  assert_compile_error(
    r#"
fn check() returns nothing
    var r as ref of i32 = ref to 5 as i32
end fn
check()
"#,
    "`ref to` requires an addressable stored value; a temporary cannot be referenced",
  );
}

/// An optional reference target is not projected through: write the optional
/// slot or read it with `value at r`.
#[test]
fn optional_reference_target_rejects_projection() {
  assert_compile_error(
    r#"
type Point
    x as i32
end type

fn check() returns nothing
    var o as Point? = nothing
    var r as ref of Point? = ref to o
    write r.x
end fn
check()
"#,
    "cannot project field 'x' through an optional reference target",
  );
}

/// Count-carrying references read a snapshot (`value at r`), allow element
/// writes through the descriptor, and reject whole-origin replacement or
/// origin reassignment.
#[test]
fn count_carrying_reference_snapshots_and_rejects_whole_write() {
  assert_run(
    r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    var r as ref of array of i32 = ref to xs
    var snap as array of i32 = value at r
    snap[1] = 99
    write "{xs[1]} {snap[1]}"
    r[2] = 42
    write "{xs[2]} {r[2]}"
    var t as text = "abc"
    var rt as ref of text = ref to t
    var tsnap as text = value at rt
    write tsnap == t
    write size of tsnap
end fn

check()
"#,
    "1 99\n42 42\ntrue\n3",
  );
  assert_compile_error(
    r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    var r as ref of array of i32 = ref to xs
    value at r = [4, 5]
end fn
check()
"#,
    "cannot replace the whole origin 'array of i32' through a count-carrying reference",
  );
  assert_compile_error(
    r#"
fn check() returns nothing
    var t as text = "abc"
    var r as ref of text = ref to t
    value at r = "x"
end fn
check()
"#,
    "cannot replace the whole origin 'text' through a count-carrying reference",
  );
  assert_compile_error(
    r#"
fn check() returns nothing
    var xs as array of text = ["one", "two"]
    var r as ref of array of text = ref to xs
    r[1] = "new"
end fn
check()
"#,
    "cannot replace an owned-buffer element through a reference",
  );
  assert_compile_error(
    r#"
fn check() returns nothing
    var xs as array of i32 = [1, 2, 3]
    var r as ref of array of i32 = ref to xs
    xs = [4, 5]
end fn
check()
"#,
    "cannot reassign 'xs' while a reference to it is live",
  );
  assert_compile_error(
    r#"
fn check() returns nothing
    var t as text = "abc"
    var r as ref of text = ref to t
    t = "xyz"
end fn
check()
"#,
    "cannot reassign 't' while a reference to it is live",
  );
}

/// Storage references do not freeze the origin slot: reassigning a scalar or
/// struct origin is visible through the reference, and writes through the
/// reference reach the origin.
#[test]
fn storage_reference_origin_reassignment_is_visible_and_unfrozen() {
  let code = r#"
type Point
    x as i32
    y as i32
end type

fn check() returns nothing
    var n as i32 = 1
    var r as ref of i32 = ref to n
    n = 2
    write value at r
    n = 3
    value at r = 4
    write n
    var p as Point = Point(1, 2)
    var rp as ref of Point = ref to p
    p = Point(3, 4)
    write rp.x
    rp.y = 9
    write p.y
end fn

check()
"#;
  assert_run(code, "2\n4\n3\n9");
}

/// `copy of` materialises an owned value from a reference for scalars,
/// pointers, structs, and optionals, leaving the copy independent of later
/// origin changes.
#[test]
fn copy_of_scalar_pointer_struct_and_optional_references() {
  let code = r#"
type Point
    x as i32
    y as i32
end type

fn check() returns nothing
    var n as i32 = 7
    var rn as ref of i32 = ref to n
    var cn as i32 = copy of rn
    n = 8
    write "{cn} {value at rn}"

    var p as pointer = pointer to n
    var rp as ref of pointer = ref to p
    var cp as pointer = copy of rp
    write cp == p

    var pt as Point = Point(1, 2)
    var rpt as ref of Point = ref to pt
    var cpt as Point = copy of rpt
    pt.x = 5
    write "{cpt.x} {rpt.x}"

    var o as i32? = 3 as i32
    var ro as ref of i32? = ref to o
    var co as i32? = copy of ro
    value at ro = 4
    write co has value
    when co has value
        write value of co
    end when
    var cur as i32? = value at ro
    write cur has value
    when cur has value
        write value of cur
    end when
end fn

check()
"#;
  assert_run(code, "7 8\ntrue\n1 5\ntrue\n3\ntrue\n4");
}

/// `copy of` works for arrays, `text`, `binary`, and lexicons: an array
/// element mutation after the copy stays out of the copy, and a lexicon copy
/// keeps its own descriptors.
#[test]
fn copy_of_array_text_binary_and_lexicon_references() {
  let code = r#"
use all from std.full

fn check() returns nothing
    var xs as array of i32 = [1, 2]
    var ra as ref of array of i32 = ref to xs
    var ca as array of i32 = copy of ra
    xs[1] = 9
    write "{ca[1]} {ra[1]}"

    var t as text = "hi"
    var rt as ref of text = ref to t
    var ct as text = copy of rt
    write ct

    var b as binary = binary(__lale_malloc(4 as u64), 4 as u64)
    var rb as ref of binary = ref to b
    var cb as binary = copy of rb
    write "{cb.bytes} {rb.bytes}"

    var lex as lexicon of text to i64 = {"a": 1}
    var rl as ref of lexicon of text to i64 = ref to lex
    var cl as lexicon of text to i64 = copy of rl
    "b" in lex = 2
    write "{cl.elements} {rl.elements}"
end fn

check()
"#;
  assert_run(code, "1 9\nhi\n4 4\n1 2");
}

/// Member and index projections through a reference are writable lvalues,
/// including compound assignment.
#[test]
fn projections_through_references_update_origin_with_compound_assignment() {
  let code = r#"
type Point
    x as i32
    y as i32
end type

type Outer
    inner as Point
end type

fn check() returns nothing
    var p as Point = Point(1, 2)
    var rp as ref of Point = ref to p
    rp.x += 10
    write "{p.x} {rp.x}"
    rp.y = 7
    write p.y

    var xs as array of i32 = [1, 2, 3]
    var ra as ref of array of i32 = ref to xs
    ra[2] += 5
    write "{xs[2]} {ra[2]}"

    var o as Outer = Outer(Point(3, 4))
    var ro as ref of Outer = ref to o
    ro.inner.x += 1
    write "{o.inner.x} {ro.inner.x}"
end fn

check()
"#;
  assert_run(code, "11 11\n7\n7 7\n4 4");
}

/// A struct field and an enum variant may hold a reference; reading and
/// writing through the stored reference reaches the same origin.
#[test]
fn reference_in_struct_and_enum_fields_reads_and_writes_origin() {
  let code = r#"
type Holder
    borrowed as ref of i32
end type

enum Tagged
    Has(ref of i32)
    Empty
end enum

fn check() returns nothing
    var n as i32 = 5
    var h as Holder = Holder(ref to n)
    write value at h.borrowed
    value at h.borrowed = 8
    write n

    var t as Tagged = Tagged.Has(ref to n)
    switch t
        case Has(r): value at r = 11
        case Empty: write "empty"
    end switch
    write n
    switch t
        case Has(r2): write value at r2
        case Empty: write "empty"
    end switch
end fn

check()
"#;
  assert_run(code, "5\n8\n11\n11");
}

/// A storage reference may target a module global: writes through it reach the
/// global, and reassigning the global is visible through the reference.
#[test]
fn reference_to_global_reads_writes_and_follows_reassignment() {
  let code = r#"
var g as i32 = 5

fn bump(a as ref of i32) returns nothing
    value at a = (value at a) + 1
end fn

fn check() returns nothing
    var r as ref of i32 = ref to g
    write value at r
    value at r = 9
    write g
    bump(r)
    write g
    g = 20
    write value at r
end fn

check()
"#;
  assert_run(code, "5\n9\n10\n20");
}

/// References never escape their function: returning one, storing one in a
/// global, and returning a local's reference are all compile errors.
#[test]
fn reference_escape_is_rejected() {
  assert_compile_error(
    r#"
fn make() returns ref of i32
    var n as i32 = 1
    return ref to n
end fn
check()
"#,
    "a reference cannot be returned; references never escape their function",
  );
  assert_compile_error(
    r#"
fn pass(r as ref of i32) returns ref of i32
    return r
end fn
"#,
    "a reference cannot be returned; references never escape their function",
  );
  assert_compile_error(
    r#"
var g as ref of i32 = 0 as i32
"#,
    "a reference cannot be stored in a global; references never escape their function",
  );
}

/// Safe `value at` and raw-pointer `unsafe value at` are distinct forms.
#[test]
fn safe_and_unsafe_value_at_are_distinct() {
  assert_compile_error(
    r#"
fn check() returns nothing
    var n as i32 = 1
    var p as pointer = pointer to n
    write value at p
end fn
check()
"#,
    "safe `value at` requires a reference, got 'pointer'; use `unsafe value at` for a raw pointer",
  );
  assert_compile_error(
    r#"
fn check() returns nothing
    var n as i32 = 1
    var r as ref of i32 = ref to n
    write unsafe value at r
end fn
check()
"#,
    "`unsafe value at` requires a raw `pointer`, got 'ref of i32'",
  );
}
