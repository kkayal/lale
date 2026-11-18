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
fn calling_a_contracted_import_is_gated_until_codegen_lands() {
  // Phase 5a accepts the declaration but Phase 5b builds the descriptor at the
  // call site. Until then the bare pointer must not be consumed as a value.
  assert_error(
    r#"
import fn signature lib_ints(n as u64) returns copy array of i32 of n elements
var xs as array of i32 = lib_ints(3)
"#,
    "must be built into an array, `text`, or `binary` descriptor at the call site",
  );
}
