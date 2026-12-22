//! Type-system coverage for general `ref of T` / `readonly ref of T` types
//! (LDP-0012, LDP-0013 §3.1.4).
//!
//! Covers parsing/rendering across value-type targets, IR type mapping of the
//! reference wrapper, rejection of excluded source types (`ref of ref of T`,
//! `ref of view of T`, `ref of void`), strict reference argument typing, and
//! the FFI boundary rejection of references.

use lale::ast::builder::build_program;
use lale::ast::expr_parser::build_type_name;
use lale::ir::IrType;
use lale::ir_gen::type_name_to_ir_type_free;
use lale::semantic_analysis::AnalyzerResults;
use lale::semantic_analysis::analyze_ast;
use lale::semantic_analysis::type_compatibility::TypeInference;
use lale::{LaleParser, Rule};
use pest::Parser;

fn parse_type(src: &str) -> lale::ast::TypeName {
  let mut pairs = LaleParser::parse(Rule::type_name, src).expect("type parse");
  let pair = pairs.next().expect("type pair");
  build_type_name(pair).expect("type build")
}

fn analyze_code(code: &str) -> lale::semantic_analysis::OwnedAnalyzer {
  let pairs = LaleParser::parse(Rule::program, code).expect("Parse failed");
  let program = build_program(pairs, "test.lale").expect("AST build failed");
  analyze_ast(&program)
}

fn has_error_containing(
  analyzer: &lale::semantic_analysis::OwnedAnalyzer,
  substring: &str,
) -> bool {
  analyzer.get_errors().iter().any(|e| e.contains(substring))
}

#[test]
fn reference_types_parse_and_render_across_value_targets() {
  for spelling in [
    "ref of i32",
    "ref of f64",
    "ref of bool",
    "ref of byte",
    "ref of char",
    "ref of pointer",
    "ref of text",
    "ref of binary",
    "ref of Person",
    "ref of i32?",
    "ref of array of i32",
    "ref of 2D array of f64",
    "ref of lexicon of text to i64",
    "readonly ref of i32",
    "readonly ref of Person",
    "readonly ref of array of i32",
    "readonly ref of lexicon of text to i64",
  ] {
    let ty = parse_type(spelling);
    assert_eq!(
      TypeInference::type_name_to_string(&ty),
      spelling,
      "reference type spelling must render canonically"
    );
  }
}

#[test]
fn reference_types_map_to_one_word_ir_reference() {
  assert_eq!(
    type_name_to_ir_type_free(&parse_type("ref of i32")),
    IrType::reference(IrType::I32)
  );
  assert_eq!(
    type_name_to_ir_type_free(&parse_type("ref of Person")),
    IrType::reference(IrType::struct_ref("Person"))
  );
  assert_eq!(
    type_name_to_ir_type_free(&parse_type("ref of i32?")),
    IrType::reference(IrType::optional(IrType::I32))
  );
  assert_eq!(
    type_name_to_ir_type_free(&parse_type("ref of array of i32")),
    IrType::reference(IrType::dynamic_array(IrType::I32, 1))
  );
  assert_eq!(
    type_name_to_ir_type_free(&parse_type("ref of lexicon of text to i64")),
    IrType::reference(IrType::text_lexicon(IrType::I64))
  );
  assert_eq!(
    type_name_to_ir_type_free(&parse_type("readonly ref of i32")),
    IrType::reference(IrType::I32),
    "readonly has no IR bit; it is a compile-time capability"
  );
}

#[test]
fn scalar_struct_optional_and_lexicon_references_are_accepted() {
  let analyzer = analyze_code(
    r#"
type Point
    x as i32
    y as i32
end type

fn touch_scalar(r as ref of i32) returns nothing
    value at r = (value at r) + 1
end fn

fn touch_struct(r as ref of Point) returns nothing
    r.x = 9
end fn

fn touch_optional(r as ref of i32?) returns nothing
    value at r = 5
end fn

fn touch_lexicon(r as ref of lexicon of text to i64) returns nothing
    "b" in r = 2
end fn

fn check() returns nothing
    var n as i32 = 1
    var p as Point = Point(1, 2)
    var o as i32? = nothing
    var lex as lexicon of text to i64 = {"a": 1}
    var rn as ref of i32 = ref to n
    var rp as ref of Point = ref to p
    var ro as ref of i32? = ref to o
    var rl as ref of lexicon of text to i64 = ref to lex
    touch_scalar(rn)
    touch_struct(ref to p)
    touch_optional(ro)
    touch_lexicon(rl)
    write "{value at rn} {rp.x} {value at ro} {rl.elements}"
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "all value-type reference targets must be accepted: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn reference_source_rejects_ref_of_ref_view_and_void() {
  let analyzer = analyze_code(
    r#"
fn f(xs as array of i32) returns nothing
    var r as ref of ref of i32 = ref to xs
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "`ref of ref of T` is not allowed"),
    "nested reference must be rejected: {:?}",
    analyzer.get_errors()
  );

  let analyzer = analyze_code(
    r#"
fn f(xs as array of i32) returns nothing
    var rv as ref of view of array of i32 = ref to xs
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "`ref of view of T` is not allowed"),
    "reference to a view must be rejected: {:?}",
    analyzer.get_errors()
  );

  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var r as ref of void = 0 as i32
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "a reference cannot target `void` / `nothing`"),
    "reference to void must be rejected: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn reference_parameters_require_reference_arguments() {
  let analyzer = analyze_code(
    r#"
fn bump(r as ref of i32) returns nothing
    value at r = 9
end fn

fn check() returns nothing
    var n as i32 = 1
    bump(n)
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(
      &analyzer,
      "is an owning value 'i32'; pass a reference explicitly with `ref to n`"
    ),
    "an owning value must not convert implicitly to a reference: {:?}",
    analyzer.get_errors()
  );

  let analyzer = analyze_code(
    r#"
fn show(r as readonly ref of i32) returns i32
    return value at r
end fn

fn check() returns nothing
    var n as i32 = 1
    var ro as readonly ref of i32 = ref to n
    write "{show(ro)}"
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "a readonly reference argument must be accepted: {:?}",
    analyzer.get_errors()
  );

  let analyzer = analyze_code(
    r#"
fn bump(r as ref of i32) returns nothing
    value at r = 9
end fn

fn check() returns nothing
    var n as i32 = 1
    var ro as readonly ref of i32 = ref to n
    bump(ro)
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "References do not convert implicitly")
      && has_error_containing(&analyzer, "writable reference is required here"),
    "a readonly reference must not pass to a writable reference parameter: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn ffi_boundaries_reject_reference_parameters() {
  let analyzer = analyze_code(
    r#"
import fn signature lib_take(r as ref of i32) returns i32
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(
      &analyzer,
      "parameter 'r' of an imported function cannot be a reference"
    ),
    "import fn must reject a reference parameter: {:?}",
    analyzer.get_errors()
  );

  let analyzer = analyze_code(
    r#"
export C fn take(r as ref of i32) returns i32
    return 0
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(
      &analyzer,
      "parameter 'r' of a C-ABI export is not C-compatible: a reference has no C representation"
    ),
    "export C fn must reject a reference parameter: {:?}",
    analyzer.get_errors()
  );

  let analyzer = analyze_code(
    r#"
type Holder
    r as ref of i32
end type

export C fn take(h as Holder) returns i32
    return 0
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(
      &analyzer,
      "field 'r' of 'Holder': a reference has no C representation"
    ),
    "export C fn must reject a struct carrying a reference: {:?}",
    analyzer.get_errors()
  );
}
