//! FFI return contracts of imported signatures (LDP-0003 §3.3.2).
//!
//! These tests pin the declaration form (`returns ref of …`, `returns copy …`,
//! the extent clause), the contract carried on the extern declaration, its IR
//! round-trip, and the diagnostics for malformed declarations.

use lale::ast_builder::build_program;
use lale::ir::{
  FfiReturnMode, FfiReturnShape, FfiReturnSpec, IrType, Module, parse_module, print_module,
};
use lale::ir_gen::IrGenerator;
use lale::semantic_analysis::{AnalyzerResults, analyze_ast};
use lale::{LaleParser, Rule};
use pest::Parser;
use std::io::Write;
use std::process::{Command, Stdio};

const ALL_FORMS: &str = r#"
import fn signature lib_ints(n as u64) returns copy array of i32 of n elements
import fn signature lib_text(p as pointer, n as u64) returns readonly ref of text of n chars
import fn signature lib_bin(p as pointer, n as u64) returns ref of binary of n bytes
import fn signature lib_mat(r as u64, c as u64) returns copy 2D array of f64 of r by c elements

write "ok"
"#;

fn analyze(code: &str) -> lale::semantic_analysis::OwnedAnalyzer {
  let pairs = LaleParser::parse(Rule::program, code).expect("parse failed");
  let program = build_program(pairs, "test.lale").expect("AST build failed");
  analyze_ast(&program)
}

fn has_error(analyzer: &lale::semantic_analysis::OwnedAnalyzer, substring: &str) -> bool {
  analyzer
    .get_errors()
    .iter()
    .any(|error| error.contains(substring))
}

fn assert_error(code: &str, expected: &str) {
  let analyzer = analyze(code);
  assert!(
    !analyzer.is_valid(),
    "expected a semantic error containing '{expected}', but analysis passed for:\n{code}"
  );
  assert!(
    has_error(&analyzer, expected),
    "expected an error containing '{expected}', got: {:?}\ncode:\n{code}",
    analyzer.get_errors()
  );
}

fn compile_to_ir(code: &str) -> Module {
  let pairs = LaleParser::parse(Rule::program, code).expect("parse failed");
  let program = build_program(pairs, "test.lale").expect("AST build failed");
  let analyzer = analyze_ast(&program);
  assert!(
    analyzer.is_valid(),
    "unexpected semantic errors: {:?}",
    analyzer.get_errors()
  );
  IrGenerator::new("test")
    .try_generate_owned(&program, &analyzer, true)
    .expect("IR generation failed")
}

fn contract(module: &Module, name: &str) -> FfiReturnSpec {
  module
    .extern_func(name)
    .unwrap_or_else(|| panic!("missing extern declaration for '{name}'"))
    .ffi_return
    .clone()
    .unwrap_or_else(|| panic!("extern '{name}' carries no FFI return contract"))
}

#[test]
fn copy_array_return_binds_its_parameter() {
  let module = compile_to_ir(ALL_FORMS);
  let spec = contract(&module, "lib_ints");
  assert_eq!(spec.mode, FfiReturnMode::Copy);
  assert_eq!(
    spec.shape,
    FfiReturnShape::Array {
      rank: 1,
      extents: vec![0]
    }
  );

  let extern_func = module.extern_func("lib_ints").expect("lib_ints");
  assert_eq!(extern_func.params, vec![IrType::U64]);
  // The foreign symbol returns a bare pointer; the descriptor is built after
  // the call, so no marshalling layer exists at the boundary.
  assert_eq!(extern_func.return_type, IrType::raw_ptr());
}

#[test]
fn readonly_ref_text_counts_chars() {
  let module = compile_to_ir(ALL_FORMS);
  let spec = contract(&module, "lib_text");
  assert_eq!(spec.mode, FfiReturnMode::Ref { readonly: true });
  assert_eq!(spec.shape, FfiReturnShape::Text { chars: 1 });
}

#[test]
fn ref_binary_counts_bytes() {
  let module = compile_to_ir(ALL_FORMS);
  let spec = contract(&module, "lib_bin");
  assert_eq!(spec.mode, FfiReturnMode::Ref { readonly: false });
  assert_eq!(spec.shape, FfiReturnShape::Binary { bytes: 1 });
}

#[test]
fn rectangular_return_binds_one_extent_per_dimension() {
  let module = compile_to_ir(ALL_FORMS);
  let spec = contract(&module, "lib_mat");
  assert_eq!(
    spec.shape,
    FfiReturnShape::Array {
      rank: 2,
      extents: vec![0, 1]
    }
  );
}

#[test]
fn contract_round_trips_through_ir_text() {
  let module = compile_to_ir(ALL_FORMS);
  let text = print_module(&module);
  let reloaded = parse_module(&text).expect("printed IR must parse");
  assert_eq!(print_module(&reloaded), text, "IR text must round-trip");

  for name in ["lib_ints", "lib_text", "lib_bin", "lib_mat"] {
    assert_eq!(
      contract(&reloaded, name),
      contract(&module, name),
      "the contract of '{name}' must survive serialisation"
    );
  }
}

#[test]
fn ordinary_imports_declare_no_contract() {
  let module = compile_to_ir(
    r#"
import fn signature absval(x as i32) returns i32
import fn signature strlen(s as pointer) returns u64
write "ok"
"#,
  );
  // A contract-free import keeps its historical behaviour: the call resolves by
  // name, with no extern declaration added.
  assert!(module.extern_func("absval").is_none());
  assert!(module.extern_func("strlen").is_none());
}

#[test]
fn copy_and_ref_are_mutually_exclusive() {
  assert_error(
    r#"
import fn signature bad(n as u64) returns copy readonly ref of array of i32 of n elements
"#,
    "a return has one ownership mode",
  );
}

#[test]
fn extent_must_name_a_parameter() {
  assert_error(
    r#"
import fn signature bad(n as u64) returns copy array of i32 of m elements
"#,
    "the extent 'm' is not a parameter of this signature",
  );
}

#[test]
fn extent_parameter_must_be_u64() {
  assert_error(
    r#"
import fn signature bad(n as i32) returns copy array of i32 of n elements
"#,
    "must be a `u64` count",
  );
}

#[test]
fn text_count_uses_chars_not_bytes() {
  assert_error(
    r#"
import fn signature bad(p as pointer, n as u64) returns ref of text of n bytes
"#,
    "a `text` return counts chars",
  );
}

#[test]
fn array_extents_belong_inside_the_type() {
  assert_error(
    r#"
import fn signature bad(n as u64) returns copy array of i32 of n elements of n elements
"#,
    "state an array return's extents inside its type",
  );
}

#[test]
fn rectangular_return_needs_one_extent_per_dimension() {
  assert_error(
    r#"
import fn signature bad(n as u64) returns copy 2D array of i32 of n elements
"#,
    "has rank 2",
  );
}

#[test]
fn text_return_needs_exactly_one_extent() {
  assert_error(
    r#"
import fn signature bad(p as pointer) returns ref of text
"#,
    "a `text` return binds exactly one extent",
  );
}

#[test]
fn plain_array_return_must_state_ownership() {
  assert_error(
    r#"
import fn signature bad(n as u64) returns array of i32 of n elements
"#,
    "an imported array return must state its ownership",
  );
}

#[test]
fn ownership_markers_are_import_only() {
  assert_error(
    r#"
fn signature forward(n as u64) returns copy array of i32 of n elements
"#,
    "only valid on an `import fn signature` declaration",
  );
}

#[test]
fn copy_array_call_builds_a_descriptor_and_deep_copies() {
  let module = compile_to_ir(
    r#"
import fn signature lib_ints(n as u64) returns copy array of i8 of n elements

fn check() returns nothing
    var xs as array of i8 = lib_ints(4 as u64)
    write xs.elements
end fn

check()
"#,
  );
  let ir = print_module(&module);
  assert!(
    ir.contains("call @lib_ints("),
    "the foreign symbol must be called for its bare pointer:\n{ir}"
  );
  assert!(
    ir.contains("buildstruct %array<i8>"),
    "the call site must build the array descriptor:\n{ir}"
  );
  assert!(
    ir.contains("deepcopy"),
    "`copy` must deep-copy the foreign buffer:\n{ir}"
  );
}

#[test]
fn ref_array_call_wraps_the_foreign_pointer() {
  let module = compile_to_ir(
    r#"
import fn signature lib_ints(n as u64) returns ref of array of i8 of n elements

fn check() returns nothing
    var r as ref of array of i8 = lib_ints(4 as u64)
    write r.elements
end fn

check()
"#,
  );
  let ir = print_module(&module);
  assert!(
    ir.contains("bitcast") && ir.contains("ref<array<i8>>"),
    "`ref` must yield a reference to a descriptor copy:\n{ir}"
  );
  assert!(
    !ir.contains("deepcopy"),
    "`ref` must not copy the foreign buffer:\n{ir}"
  );
}

#[test]
fn rectangular_call_binds_one_count_per_dimension() {
  let module = compile_to_ir(
    r#"
import fn signature lib_mat(rows as u64, cols as u64) returns copy 2D array of i8 of rows by cols elements

fn check() returns nothing
    var m as 2D array of i8 = lib_mat(2 as u64, 3 as u64)
    write m.elements
end fn

check()
"#,
  );
  let ir = print_module(&module);
  let descriptor = ir
    .lines()
    .find(|line| line.contains("buildstruct %2D array<i8>"))
    .unwrap_or_else(|| panic!("no rectangular descriptor built:\n{ir}"));
  // The two extent arguments are the call's operands, in declaration order:
  // `%0` is the row count and `%1` the column count, so the descriptor's last
  // two words must be exactly those values.
  assert!(
    ir.contains("%0 = const u64 2u") && ir.contains("%1 = const u64 3u"),
    "the call's extent arguments must be constant values:\n{ir}"
  );
  assert!(
    descriptor.contains("%0, %1"),
    "the row and column counts must both come from the call's arguments: {descriptor}"
  );
}

#[test]
fn text_call_asks_the_runtime_for_the_byte_length() {
  let module = compile_to_ir(
    r#"
import fn signature lib_text(p as pointer, n as u64) returns copy text of n chars

fn check() returns nothing
    var x as i32 = 1
    var p as pointer = pointer to x
    var t as text = lib_text(p, 3 as u64)
    write t.bytes
end fn

check()
"#,
  );
  let ir = print_module(&module);
  assert!(
    ir.contains("call @__lale_text_scan_bytes("),
    "a text return needs the code-point scan:\n{ir}"
  );
  assert!(
    ir.contains("buildstruct %text"),
    "the scan's byte length must fill the text descriptor:\n{ir}"
  );
}

// ==================== The FFI unit rule (5d) ====================

fn warnings_of(code: &str) -> Vec<String> {
  analyze(code)
    .get_warnings()
    .iter()
    .map(|warning| warning.message.clone())
    .collect()
}

/// F1.05: `xs.elements` passed to a unitless foreign count warns and names the
/// unit and the fix.
#[test]
fn element_count_passed_to_a_unitless_foreign_parameter_warns() {
  let code = r#"
import fn signature c_sum(data as pointer, count as u64) returns i32

var xs as array of i32 = [1, 2, 3]
c_sum(xs.ptr, xs.elements)
"#;
  let analyzer = analyze(code);
  assert!(
    analyzer.is_valid(),
    "a unitless foreign parameter is a warning, not an error: {:?}",
    analyzer.get_errors()
  );
  let warnings = warnings_of(code);
  assert!(
    warnings.iter().any(|warning| warning
      .contains("unit-carrying value passed to a unitless foreign parameter")),
    "expected the FFI unit warning, got: {warnings:?}"
  );
  assert!(
    warnings
      .iter()
      .any(|warning| warning.contains("`xs.elements` has unit <elements>")),
    "the warning must name the argument's unit: {warnings:?}"
  );
  assert!(
    warnings
      .iter()
      .any(|warning| warning.contains("count as u64 in <elements>")),
    "the warning must show the declared-unit fix: {warnings:?}"
  );
}

#[test]
fn byte_counts_passed_to_a_unitless_foreign_parameter_warn() {
  let text_warnings = warnings_of(
    r#"
import fn signature c_write(buf as pointer, count as u64) returns i32

var t as text = "abc"
c_write(t.ptr, t.bytes)
"#,
  );
  assert!(
    text_warnings
      .iter()
      .any(|warning| warning.contains("`t.bytes` has unit <bytes>")),
    "text.bytes carries <bytes>: {text_warnings:?}"
  );

  let binary_warnings = warnings_of(
    r#"
import fn signature c_write(buf as pointer, count as u64) returns i32

var b as binary = binary(allocate(3 as u64), 3 as u64)
c_write(b.ptr, b.bytes)
"#,
  );
  assert!(
    binary_warnings
      .iter()
      .any(|warning| warning.contains("`b.bytes` has unit <bytes>")),
    "binary.bytes carries <bytes>: {binary_warnings:?}"
  );
}

/// F1.06: a declared foreign unit turns a unit mismatch into an error, not a
/// warning.
#[test]
fn a_declared_foreign_unit_turns_the_mismatch_into_an_error() {
  assert_error(
    r#"
import fn signature c_sum(data as pointer, count as u64 in <bytes>) returns i32

var xs as array of i32 = [1, 2, 3]
c_sum(xs.ptr, xs.elements)
"#,
    "Argument 2 unit mismatch for parameter 'count': expected <bytes> but got <elements>",
  );
}

#[test]
fn a_matching_declared_foreign_unit_is_silent() {
  let code = r#"
import fn signature c_sum(data as pointer, count as u64 in <elements>) returns i32

var xs as array of i32 = [1, 2, 3]
c_sum(xs.ptr, xs.elements)
"#;
  let analyzer = analyze(code);
  assert!(analyzer.is_valid(), "errors: {:?}", analyzer.get_errors());
  assert!(
    !warnings_of(code)
      .iter()
      .any(|warning| warning.contains("unitless foreign parameter")),
    "a matching declared unit needs no warning: {:?}",
    warnings_of(code)
  );
}

#[test]
fn a_unitless_lale_parameter_does_not_warn() {
  let code = r#"
fn takes_count(count as u64) returns nothing
    write count
end fn

var xs as array of i32 = [1, 2, 3]
takes_count(xs.elements)
"#;
  assert!(
    !warnings_of(code)
      .iter()
      .any(|warning| warning.contains("unitless foreign parameter")),
    "the warning is FFI-only: {:?}",
    warnings_of(code)
  );
}

#[test]
fn passing_an_array_in_place_of_two_foreign_parameters_is_an_arity_error() {
  // The boundary has two layers and no marshalling: the programmer passes
  // `xs.ptr, xs.elements` explicitly (LDP-0003 §4.2.5).
  assert_error(
    r#"
import fn signature c_sum(data as pointer, count as u64) returns i32

var xs as array of i32 = [1, 2, 3]
c_sum(xs)
"#,
    "expects 2 argument(s) but got 1",
  );
}

// ==================== End-to-end: the foreign side simulated by `malloc` ====================
//
// `malloc` is the only pointer-returning runtime entry the interpreter provides,
// so it stands in for a library getter. The buffer it returns is the *library's*:
// `ref` leaves it alone and `copy` duplicates it, so exactly that one allocation
// remains outstanding at exit in both modes. That leak is the ownership rule
// being visible, not a compiler defect.

fn run_source(source: &str) -> (String, String, bool) {
  let mut cmd = Command::new(env!("CARGO_BIN_EXE_lale"));
  cmd
    .current_dir(env!("CARGO_MANIFEST_DIR"))
    .args(["run", "-", "--no-color"])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
  let mut child = cmd.spawn().expect("failed to spawn lale");
  child
    .stdin
    .take()
    .expect("failed to open stdin")
    .write_all(source.as_bytes())
    .expect("failed to write source");
  let output = child.wait_with_output().expect("failed to wait for lale");
  (
    String::from_utf8_lossy(&output.stdout).to_string(),
    String::from_utf8_lossy(&output.stderr).to_string(),
    output.status.success(),
  )
}

#[test]
fn copy_array_call_owns_a_deep_copy() {
  let (stdout, stderr, ok) = run_source(
    r#"
import fn signature malloc(n as u64) returns copy array of i8 of n elements

fn check() returns nothing
    var xs as array of i8 = malloc(4 as u64)
    write xs.elements
    xs[1] = 7 as i8
    write xs[1]
end fn

check()
"#,
  );
  assert!(ok, "program should run, stderr: {stderr}");
  assert_eq!(stdout, "4\n7\n", "stderr: {stderr}");
  // The copy is released; only the library's original remains outstanding.
  assert!(
    stderr.contains("HEAP LEAK: 1 allocation(s) not freed"),
    "expected only the library's buffer to remain, got: {stderr}"
  );
}

#[test]
fn ref_array_call_wraps_without_copying() {
  let (stdout, stderr, ok) = run_source(
    r#"
import fn signature malloc(n as u64) returns ref of array of i8 of n elements

fn check() returns nothing
    var r as ref of array of i8 = malloc(4 as u64)
    write r.elements
    r[1] = 7 as i8
    write r[1]
end fn

check()
"#,
  );
  assert!(ok, "program should run, stderr: {stderr}");
  assert_eq!(stdout, "4\n7\n", "stderr: {stderr}");
  assert!(
    stderr.contains("HEAP LEAK: 1 allocation(s) not freed"),
    "the library's buffer must stay with the library, got: {stderr}"
  );
}

#[test]
fn readonly_ref_array_call_is_accepted() {
  let (stdout, stderr, ok) = run_source(
    r#"
import fn signature malloc(n as u64) returns readonly ref of array of i8 of n elements

fn check() returns nothing
    var r as readonly ref of array of i8 = malloc(2 as u64)
    write r.elements
    write r[1]
end fn

check()
"#,
  );
  assert!(ok, "program should run, stderr: {stderr}");
  assert_eq!(stdout, "2\n0\n", "stderr: {stderr}");
}

#[test]
fn binary_copy_and_ref_report_the_declared_length() {
  let (copy_stdout, copy_stderr, copy_ok) = run_source(
    r#"
import fn signature malloc(n as u64) returns copy binary of n bytes

fn check() returns nothing
    var b as binary = malloc(3 as u64)
    write b.bytes
end fn

check()
"#,
  );
  assert!(copy_ok, "copy run failed: {copy_stderr}");
  assert_eq!(copy_stdout, "3\n", "stderr: {copy_stderr}");

  let (ref_stdout, ref_stderr, ref_ok) = run_source(
    r#"
import fn signature malloc(n as u64) returns ref of binary of n bytes

fn check() returns nothing
    var b as ref of binary = malloc(3 as u64)
    write b.bytes
end fn

check()
"#,
  );
  assert!(ref_ok, "ref run failed: {ref_stderr}");
  assert_eq!(ref_stdout, "3\n", "stderr: {ref_stderr}");
}

#[test]
fn zero_count_text_return_builds_an_empty_text() {
  let (stdout, stderr, ok) = run_source(
    r#"
import fn signature malloc(n as u64) returns copy text of n chars

var t as text = ""
t = malloc(0 as u64)
write t.bytes
write t.chars
"#,
  );
  assert!(ok, "program should run, stderr: {stderr}");
  assert_eq!(stdout, "0\n0\n", "stderr: {stderr}");
}

#[test]
fn ref_text_return_yields_a_reference_descriptor() {
  let (stdout, stderr, ok) = run_source(
    r#"
import fn signature malloc(n as u64) returns ref of text of n chars

fn check() returns nothing
    var t as ref of text = malloc(0 as u64)
    write t.chars
    write t.bytes
end fn

check()
"#,
  );
  assert!(ok, "program should run, stderr: {stderr}");
  assert_eq!(stdout, "0\n0\n", "stderr: {stderr}");
}

/// F1.02: `(NULL, n > 0)` is a runtime contract violation, not a dereference.
#[test]
fn the_non_empty_null_contract_is_emitted() {
  let module = compile_to_ir(
    r#"
import fn signature lib_ints(n as u64) returns ref of array of i8 of n elements

fn check() returns nothing
    var r as ref of array of i8 = lib_ints(2 as u64)
    write r.elements
end fn

check()
"#,
  );
  let ir = print_module(&module);
  assert!(
    ir.contains("a null pointer for a non-empty result"),
    "every shape must reject `(NULL, n > 0)`:\n{ir}"
  );
}

#[test]
fn copy_zero_product_selects_a_null_pointer() {
  let module = compile_to_ir(
    r#"
import fn signature lib_ints(n as u64) returns copy array of i8 of n elements

fn check() returns nothing
    var xs as array of i8 = lib_ints(0 as u64)
    write xs.elements
end fn

check()
"#,
  );
  let ir = print_module(&module);
  assert!(
    ir.contains("ffi.return.empty"),
    "a zero-product copy must null its pointer word:\n{ir}"
  );
}

/// F1.01/F1.07: a zero-count rank-1 `ref` is a valid empty value and keeps the
/// library's pointer verbatim for release through the library's deallocator.
#[test]
fn zero_count_ref_preserves_the_origin_pointer() {
  let (stdout, stderr, ok) = run_source(
    r#"
import fn signature malloc(n as u64) returns ref of array of i8 of n elements

fn check() returns nothing
    var r as ref of array of i8 = malloc(0 as u64)
    write r.elements
    write unsafe bitcast r.ptr as u64
end fn

check()
"#,
  );
  assert!(ok, "program should run, stderr: {stderr}");
  let mut lines = stdout.lines();
  assert_eq!(lines.next(), Some("0"), "count must be zero: {stdout}");
  let pointer: u64 = lines
    .next()
    .expect("the pointer line")
    .parse()
    .expect("the pointer must print as a number");
  assert!(
    pointer != 0,
    "a zero-count rank-1 `ref` must keep the library's pointer: {stdout}"
  );
}

#[test]
fn zero_count_copy_does_not_take_the_foreign_pointer() {
  let (stdout, stderr, ok) = run_source(
    r#"
import fn signature malloc(n as u64) returns copy array of i8 of n elements

fn check() returns nothing
    var xs as array of i8 = malloc(0 as u64)
    write xs.elements
end fn

check()
"#,
  );
  assert!(ok, "program should run, stderr: {stderr}");
  assert_eq!(stdout, "0\n", "stderr: {stderr}");
  // The copy owns nothing, so it must not adopt the library's buffer; exactly
  // the library's zero-byte allocation therefore remains outstanding.
  assert!(
    stderr.contains("HEAP LEAK: 1 allocation(s) not freed"),
    "the copy must not adopt the foreign pointer, got: {stderr}"
  );
}

/// F1.03/F1.04: a rectangular zero-product result drops a stray non-null
/// pointer, accepts the empty value, and never frees it.
#[test]
fn rectangular_zero_product_drops_a_stray_pointer() {
  // F1.03: `malloc(0)` yields a non-null pointer while the extent product is
  // zero. Lale drops it (the descriptor's `ptr` is null), accepts the value, and
  // neither crashes nor frees the foreign allocation.
  let (stdout, stderr, ok) = run_source(
    r#"
import fn signature malloc(n as u64) returns ref of 2D array of i8 of n by n elements

fn check() returns nothing
    var m as ref of 2D array of i8 = malloc(0 as u64)
    write m.elements
    write m.dimensions
end fn

check()
"#,
  );
  assert!(
    ok,
    "a stray pointer must not abort the program, stderr: {stderr}"
  );
  assert_eq!(stdout, "0\n[0, 0]\n", "stderr: {stderr}");
  // The stray allocation is the foreign side's contract breach: Lale must not
  // free it, so exactly that one allocation remains outstanding.
  assert!(
    stderr.contains("HEAP LEAK: 1 allocation(s) not freed"),
    "Lale must not free the stray foreign pointer, got: {stderr}"
  );
}

#[test]
fn text_scan_rejects_a_buffer_shorter_than_declared() {
  // The simulated buffer is zero-filled, so it holds no code point at all.
  let (_stdout, stderr, ok) = run_source(
    r#"
import fn signature malloc(n as u64) returns copy text of n chars

var t as text = ""
t = malloc(4 as u64)
write t.bytes
"#,
  );
  assert!(!ok, "a short text buffer must abort; stderr: {stderr}");
  assert!(
    stderr.contains("fewer than the declared 4"),
    "expected the code-point mismatch, got: {stderr}"
  );
}
