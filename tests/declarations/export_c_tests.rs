//! The `C` modifier on an export: `export C fn` (LDP-0003 §3.3).
//!
//! `C` is a *contextual* modifier after `export` (never a reserved word). It
//! selects the C ABI and the plain C symbol name, and restricts the signature to
//! types that have a C layout: the documented fixed-width scalars, `bool`,
//! `pointer`, and a user `type` whose fields are all allowed (`inline` arrays
//! included). A C-ABI export is part of the **C** name space only — `use` does
//! not import it into other Lale modules.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use lale::{LaleParser, Rule};
use pest::Parser;

/// Run a Lale program on stdin, returning `(stdout, stderr, success)`.
fn run_lale(code: &str) -> (String, String, bool) {
  run_lale_with(code, &["run", "--no-color", "-"])
}

/// Run a Lale program on stdin with `--roundtrip`.
fn run_lale_roundtrip(code: &str) -> (String, String, bool) {
  run_lale_with(code, &["run", "--no-color", "--roundtrip", "-"])
}

/// Run a Lale program on stdin and return the printed IR (which goes to stderr).
fn print_ir(code: &str) -> String {
  let (_, stderr, success) = run_lale_with(code, &["run", "--no-color", "--print-ir", "-"]);
  assert!(success, "the program should compile, stderr: {stderr}");
  stderr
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

/// Run `main.lale` in `dir`, returning `(stdout, stderr, success)`.
fn run_main_file(dir: &Path) -> (String, String, bool) {
  let out = Command::new(env!("CARGO_BIN_EXE_lale"))
    .args([
      "run",
      dir.join("main.lale").to_str().expect("utf-8 path"),
      "--no-color",
    ])
    .output()
    .expect("failed to run lale");
  (
    String::from_utf8_lossy(&out.stdout).to_string(),
    String::from_utf8_lossy(&out.stderr).to_string(),
    out.status.success(),
  )
}

const TOTAL_C: &str = r#"
export C fn total_c(data as pointer, count as u64) returns i32
    var total as i32 = 0
    var cursor as pointer = data
    loop var i as u64 from 1 to count
        var value as i32 = unsafe value at cursor unsafe bitcast
        total = total + value
        cursor = cursor + 4
    end loop
    return total
end fn
"#;

// ==================== GRAMMAR ====================

#[test]
fn export_c_fn_parses() {
  let result = LaleParser::parse(
    Rule::fn_def,
    "export C fn total_c(data as pointer, count as u64) returns i32 return 0 end fn",
  );
  assert!(
    result.is_ok(),
    "`export C fn` must parse: {:?}",
    result.err()
  );
}

#[test]
fn c_stays_an_ordinary_identifier() {
  for source in [
    "var C as i32 = 5",
    "fn C() returns i32 return 1 end fn",
    "export fn C() returns i32 return 1 end fn",
  ] {
    let parsed = LaleParser::parse(Rule::program, source);
    assert!(
      parsed.is_ok(),
      "`C` must stay usable as an identifier in '{source}': {:?}",
      parsed.err()
    );
  }
}

#[test]
fn export_c_is_rejected_on_a_variable() {
  let parsed = LaleParser::parse(Rule::program, "export C var x as i32 = 1");
  assert!(parsed.is_err(), "`C` is only meaningful after `export fn`");
}

// ==================== NAMING ====================

/// The C symbol is the plain function name — no parameter suffix — and it is
/// still an exported IR symbol (LDP-0003 §3.3).
#[test]
fn export_c_fn_keeps_its_plain_ir_name() {
  let ir = print_ir(&format!("{TOTAL_C}\nwrite 0 as i32\n"));
  assert!(
    ir.contains("export func @total_c("),
    "a C-ABI export must be named plainly and exported, got:\n{ir}"
  );
  assert!(
    !ir.contains("func @total_c_ptr_u64"),
    "a C-ABI export must not be mangled, got:\n{ir}"
  );
}

/// A Lale-ABI export keeps the mangled name, so the two forms stay distinct.
#[test]
fn lale_export_still_mangles() {
  let ir = print_ir(
    r#"
export fn total(xs as pointer) returns i32
    return 0
end fn

write 0 as i32
"#,
  );
  assert!(
    ir.contains("export func @total_pointer("),
    "a Lale-ABI export keeps its mangled name, got:\n{ir}"
  );
}

#[test]
fn a_lale_function_with_the_c_symbol_name_collides() {
  let (_, stderr, success) = run_lale(
    r#"
fn widget() returns i32
    return 1
end fn

export C fn widget(a as i32) returns i32
    return a
end fn
"#,
  );
  assert!(!success, "the collision must be rejected");
  assert!(
    stderr.contains("collides with the function 'widget'"),
    "expected a name-collision error, got: {stderr}"
  );
}

#[test]
fn duplicate_c_exports_are_rejected() {
  let (_, stderr, success) = run_lale(
    r#"
export C fn foo(a as i32) returns i32
    return a
end fn

export C fn foo(b as i64) returns i64
    return b
end fn
"#,
  );
  assert!(!success, "C has no name overloading");
  assert!(
    stderr.contains("C-ABI export 'foo' is already defined"),
    "expected a duplicate C symbol error, got: {stderr}"
  );
}

// ==================== TYPE RESTRICTIONS ====================

/// The rejection message names the offending type and the fix.
fn assert_rejected(code: &str, needle: &str) {
  let (_, stderr, success) = run_lale(code);
  assert!(!success, "the declaration must be rejected:\n{stderr}");
  assert!(
    stderr.contains(needle),
    "expected an error containing '{needle}', got:\n{stderr}"
  );
}

#[test]
fn array_parameter_is_rejected() {
  assert_rejected(
    r#"
export C fn bad(xs as array of i32) returns i32
    return 0
end fn
"#,
    "an `array of T` has no C layout",
  );
}

#[test]
fn array_return_is_rejected() {
  assert_rejected(
    r#"
export C fn bad(n as u64) returns array of i32
    return [1]
end fn
"#,
    "the return type of a C-ABI export is not C-compatible",
  );
}

#[test]
fn text_binary_optional_enum_and_reference_are_rejected() {
  assert_rejected(
    r#"
export C fn bad(s as text) returns i32
    return 0
end fn
"#,
    "`text` is not a C type",
  );
  assert_rejected(
    r#"
export C fn bad(b as binary) returns i32
    return 0
end fn
"#,
    "`binary` is not a C type",
  );
  assert_rejected(
    r#"
export C fn bad(v as i32?) returns i32
    return 0
end fn
"#,
    "an optional (`T?`) has no C representation",
  );
  assert_rejected(
    r#"
enum Color
    Red
    Green
end enum

export C fn bad(c as Color) returns i32
    return 0
end fn
"#,
    "enum 'Color' has no defined C layout",
  );
  assert_rejected(
    r#"
export C fn bad(x as ref of i32) returns i32
    return value at x
end fn
"#,
    "a reference has no C representation",
  );
  assert_rejected(
    r#"
export C fn bad(v as ref of array of i32) returns i32
    return 0
end fn
"#,
    "a reference has no C representation",
  );
  assert_rejected(
    r#"
export C fn bad(v as readonly ref of text) returns i32
    return 0
end fn
"#,
    "a reference has no C representation",
  );
}

#[test]
fn imported_function_reference_parameters_are_rejected() {
  assert_rejected(
    r#"
import fn signature bad(x as ref of i32) returns i32
"#,
    "parameter 'x' of an imported function cannot be a reference",
  );
  assert_rejected(
    r#"
import fn signature bad(v as ref of array of i32) returns i32
"#,
    "parameter 'v' of an imported function cannot be a reference",
  );
  assert_rejected(
    r#"
import fn signature bad(s as readonly ref of text) returns i32
"#,
    "parameter 's' of an imported function cannot be a reference",
  );
}

#[test]
fn owning_array_struct_field_is_rejected() {
  assert_rejected(
    r#"
type Bag
    items as array of i32
end type

export C fn bad(bag as Bag) returns i32
    return 0
end fn
"#,
    "field 'items' of 'Bag'",
  );
}

#[test]
fn f16_and_char_are_rejected() {
  assert_rejected(
    r#"
export C fn bad(x as f16) returns i32
    return 0
end fn
"#,
    "`f16` has no portable C type",
  );
  assert_rejected(
    r#"
export C fn bad(ch as char) returns i32
    return 0
end fn
"#,
    "not C `char`",
  );
}

#[test]
fn export_c_in_a_test_suite_is_rejected() {
  assert_rejected(
    r#"
test suite Smoke
    export C fn helper() returns i32
        return 1
    end fn

    test case runs
        assert helper() == 1
    end test case
end test suite
"#,
    "a C-ABI export must be defined at module scope",
  );
}

// ==================== ALLOWED TYPES ====================

/// Scalars, `pointer`, and a `type` whose fields are all allowed — including an
/// `inline` array — cross the C boundary. The functions are callable from Lale
/// inside their module, which is how the values are checked until AOT exists.
#[test]
fn scalars_and_inline_array_structs_are_allowed() {
  let code = r#"
type Vec3
    x as f64
    y as f64
    z as f64
end type

type Grid
    count as u32
    values as inline array of f64 of 3 elements
end type

export C fn norm2(v as Vec3) returns f64
    return v.x * v.x + v.y * v.y + v.z * v.z
end fn

export C fn grid_sum(g as Grid) returns f64
    var total as f64 = 0.0
    loop var i as u64 from 1 to 3
        total = total + g.values[i]
    end loop
    return total
end fn

fn check() returns nothing
    var v as Vec3 = Vec3(1.0, 2.0, 2.0)
    write norm2(v)
    var g as Grid = Grid(3 as u32, [1.5, 2.5, 3.0])
    write grid_sum(g)
end fn

check()
"#;
  let plain = run_lale(code);
  let roundtrip = run_lale_roundtrip(code);
  assert!(plain.2, "plain run failed: {}", plain.1);
  assert!(roundtrip.2, "roundtrip run failed: {}", roundtrip.1);
  assert_eq!(plain.0.trim(), "9\n7", "stderr: {}", plain.1);
  assert_eq!(
    plain.0, roundtrip.0,
    "round-trip output must match the plain run"
  );
  assert!(
    !plain.1.contains("HEAP LEAK"),
    "the structs own nothing and must not leak: {}",
    plain.1
  );
}

#[test]
fn a_c_export_is_callable_from_lale_in_its_own_module() {
  let code = format!(
    "{TOTAL_C}\n\
fn check() returns nothing\n    \
var xs as array of i32 = [10, 20, 30]\n    \
write total_c(xs.ptr, xs.elements)\n\
end fn\n\n\
check()\n"
  );
  let plain = run_lale(&code);
  let roundtrip = run_lale_roundtrip(&code);
  assert!(plain.2, "plain run failed: {}", plain.1);
  assert!(roundtrip.2, "roundtrip run failed: {}", roundtrip.1);
  assert_eq!(plain.0.trim(), "60", "stderr: {}", plain.1);
  assert_eq!(
    plain.0, roundtrip.0,
    "round-trip output must match the plain run"
  );
}

// ==================== MODULE VISIBILITY ====================

/// A C-ABI export belongs to the C name space: `use` must not import it, while
/// a Lale-ABI `export fn` in the same module is importable (LDP-0003 §3.3).
#[test]
fn c_export_is_not_importable_with_use() {
  let dir = tempfile::tempdir().expect("temp dir");
  fs::write(
    dir.path().join("lib.lale"),
    "export C fn lib_total(a as i32, b as i32) returns i32\n    return a + b\nend fn\n\n\
     export fn lib_ping() returns i32\n    return 5\nend fn\n",
  )
  .expect("write lib");

  fs::write(
    dir.path().join("main.lale"),
    "use lib_ping from local.lib\nwrite lib_ping()\n",
  )
  .expect("write main");
  let (stdout, stderr, ok) = run_main_file(dir.path());
  assert!(ok, "the Lale export must import cleanly: {stderr}");
  assert_eq!(stdout.trim(), "5", "stderr: {stderr}");

  fs::write(
    dir.path().join("main.lale"),
    "use lib_total from local.lib\nwrite lib_total(1 as i32, 2 as i32)\n",
  )
  .expect("write main");
  let (_, stderr, ok) = run_main_file(dir.path());
  assert!(!ok, "a C-ABI export must not be importable with `use`");
  assert!(
    stderr.contains("is a C-ABI export, not a Lale module export"),
    "expected the C-ABI visibility diagnostic, got: {stderr}"
  );
}

/// Two modules may not define the same plain C symbol (C has one flat name
/// space); the collision is reported, not silently merged.
#[test]
fn two_modules_cannot_define_the_same_c_symbol() {
  let dir = tempfile::tempdir().expect("temp dir");
  fs::write(
    dir.path().join("first.lale"),
    "export C fn shared(a as i32) returns i32\n    return a\nend fn\n\n\
     export fn first_marker() returns i32\n    return 1\nend fn\n",
  )
  .expect("write first");
  fs::write(
    dir.path().join("second.lale"),
    "export C fn shared(b as i64) returns i64\n    return b\nend fn\n\n\
     export fn second_marker() returns i32\n    return 2\nend fn\n",
  )
  .expect("write second");
  fs::write(
    dir.path().join("main.lale"),
    "use first_marker from local.first\nuse second_marker from local.second\n\
     write first_marker() + second_marker()\n",
  )
  .expect("write main");
  let (_, stderr, ok) = run_main_file(dir.path());
  assert!(
    !ok,
    "two C-ABI exports with the same plain name must be rejected"
  );
  assert!(
    stderr.contains("C-ABI export 'shared'"),
    "expected a C symbol collision diagnostic, got: {stderr}"
  );
}
