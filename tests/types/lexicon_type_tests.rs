//! Type-system tests for the `lexicon` type (LDP-0005).
//!
//! Covers type-string rendering and helpers, IR type mapping, unit handling,
//! and the basic semantic diagnostics that are part of the type layer.

use lale::ast::builder::build_program;
use lale::ast::expr_parser::build_type_name;
use lale::ir::IrType;
use lale::ir_gen::type_name_to_ir_type_free;
use lale::semantic_analysis::type_compatibility::{
  TypeInference, is_lexicon_type_str, lexicon_type_parts,
};
use lale::semantic_analysis::{AnalyzerResults, analyze_ast};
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

// ==================== TYPE STRINGS ====================

#[test]
fn lexicon_type_renders_canonically() {
  let ty = parse_type("lexicon of text to f64");
  assert_eq!(
    TypeInference::type_name_to_string(&ty),
    "lexicon of text to f64"
  );
}

#[test]
fn lexicon_type_renders_optional_value_type() {
  let ty = parse_type("lexicon of text to text?");
  assert_eq!(
    TypeInference::type_name_to_string(&ty),
    "lexicon of text to text?"
  );
}

#[test]
fn lexicon_type_renders_nested_value_type() {
  let ty = parse_type("lexicon of text to lexicon of text to i32");
  assert_eq!(
    TypeInference::type_name_to_string(&ty),
    "lexicon of text to lexicon of text to i32"
  );
}

#[test]
fn lexicon_type_string_helpers() {
  assert!(is_lexicon_type_str("lexicon of text to f64"));
  assert!(!is_lexicon_type_str("f64"));
  assert!(!is_lexicon_type_str("array of lexicon of text to f64"));
  assert_eq!(
    lexicon_type_parts("lexicon of text to f64"),
    Some(("text", "f64"))
  );
  assert_eq!(
    lexicon_type_parts("lexicon of text to text?"),
    Some(("text", "text?"))
  );
  assert_eq!(lexicon_type_parts("array of f64"), None);
}

#[test]
fn lexicon_types_are_compatible_only_when_equal() {
  assert!(TypeInference::types_compatible(
    "lexicon of text to f64",
    "lexicon of text to f64"
  ));
  assert!(!TypeInference::types_compatible(
    "lexicon of text to f64",
    "lexicon of text to i32"
  ));
  assert!(!TypeInference::types_compatible(
    "lexicon of text to f64",
    "f64"
  ));
}

#[test]
fn lexicon_is_an_aggregate() {
  let ty = parse_type("lexicon of text to i32");
  assert!(TypeInference::is_aggregate(&ty));
}

#[test]
fn lexicon_type_maps_to_ir_lexicon_type() {
  let ty = parse_type("lexicon of text to f64");
  assert_eq!(
    type_name_to_ir_type_free(&ty),
    IrType::text_lexicon(IrType::F64)
  );

  let optional_value = parse_type("lexicon of text to text?");
  assert_eq!(
    type_name_to_ir_type_free(&optional_value),
    IrType::text_lexicon(IrType::optional(IrType::struct_ref("text")))
  );

  let nested = parse_type("lexicon of text to lexicon of text to u8");
  assert_eq!(
    type_name_to_ir_type_free(&nested),
    IrType::text_lexicon(IrType::text_lexicon(IrType::U8))
  );
}

// ==================== SEMANTIC TYPE CHECKS ====================

#[test]
fn lexicon_declaration_with_literal_is_valid() {
  let analyzer = analyze_code(
    r#"
var zoneTemps as lexicon of text to f64 in <K> = {"zone 1": 21.5, "zone 2": 22.9}
"#,
  );
  assert!(
    analyzer.is_valid(),
    "module-level lexicon literal is built at load time and should pass: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn lexicon_local_declaration_is_valid() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to f64 in <K> = {"zone 1": 21.5}
    var x as u64 = t.elements
    write x
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "well-typed local lexicon should pass: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn empty_lexicon_literal_needs_context() {
  let analyzer = analyze_code("var x = {}");
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "empty lexicon literal needs a declared lexicon type"
  ));
}

#[test]
fn empty_lexicon_literal_uses_declared_context() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to f64 = {}
    write t.elements
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "declared context must type the empty literal: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn non_text_key_type_is_rejected() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of u64 to text = {}
    write t.elements
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "lexicon key must be `text`"
  ));
}

#[test]
fn ref_value_type_is_rejected() {
  let analyzer = analyze_code(
    r#"
var x as text = "a"
var t as lexicon of text to ref of text = {}
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "lexicon value type cannot be a reference"
  ));
}

#[test]
fn ref_of_lexicon_is_accepted() {
  let analyzer = analyze_code(
    r#"
fn bump(l as ref of lexicon of text to text) returns nothing
    "b" in l = "two"
end fn

fn f() returns nothing
    var t as lexicon of text to text = {"a": "one"}
    var r as ref of lexicon of text to text = ref to t
    bump(ref to t)
    bump(r)
    write "{r.elements}"
    var v as text? = "a" in r
    when v has value
        write "{value of v}"
    end when
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "`ref of lexicon` is a valid 1.0.0 reference type: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn readonly_ref_of_lexicon_is_accepted() {
  let analyzer = analyze_code(
    r#"
fn count(l as readonly ref of lexicon of text to i64) returns u64
    return l.elements
end fn

fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    var ro as readonly ref of lexicon of text to i64 = ref to t
    write "{count(ref to t)} {count(ro)} {ro.elements}"
    loop over ro with key and value
        write "{key}={value}"
    end loop
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "`readonly ref of lexicon` is a valid 1.0.0 reference type: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn ref_of_lexicon_type_renders_with_reference_wrapper() {
  let ty = parse_type("ref of lexicon of text to i64");
  assert_eq!(
    TypeInference::type_name_to_string(&ty),
    "ref of lexicon of text to i64"
  );
  let ro = parse_type("readonly ref of lexicon of text to i64");
  assert_eq!(
    TypeInference::type_name_to_string(&ro),
    "readonly ref of lexicon of text to i64"
  );
}

#[test]
fn duplicate_compiler_resolvable_key_is_rejected() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to text = {"a": "one", "b": "two", "a": "three"}
    write t.elements
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "duplicate lexicon key 'a' in literal"
  ));
}

#[test]
fn lexicon_literal_key_type_is_checked() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var n as u64 = 1
    var t as lexicon of text to text = {n: "one"}
    write t.elements
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "lexicon key must be `text`, got 'u64'"
  ));
}

#[test]
fn key_in_requires_lexicon_receiver() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var n as i32 = 1
    var k as text = "a"
    var x as i32? = k in n
    write x
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "`in` requires a lexicon receiver"
  ));
}

#[test]
fn key_in_requires_text_key() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to text = {}
    var k as u64 = 1
    var x as text? = k in t
    write x
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "lexicon key must be `text`, got 'u64'"
  ));
}

#[test]
fn key_in_yields_optional_value_type() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to text = {"a": "b"}
    var x as text? = "a" in t
    var present as bool = "a" in t exists
    write x
    write present
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "reads and membership should type-check: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn key_in_nested_optional_is_preserved() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to text? = {"a": nothing}
    var outer as text?? = "a" in t
    var inner as text? = value of outer
    write inner
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "nested optional read should keep both layers: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn assignments_and_removal_type_check() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to text = {}
    var k as text = "a"
    k in t = "b"
    remove k from t
    write t.elements
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "assignment and removal should type-check: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn lexicon_assignment_value_type_is_checked() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to text = {}
    "a" in t = 5
    write t.elements
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "lexicon value type mismatch"
  ));
}

#[test]
fn lexicon_unit_mismatch_is_reported() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var d as f64 in <m> = 5.0
    var t as lexicon of text to f64 in <K> = {}
    "a" in t = d
    write t.elements
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "Unit mismatch in lexicon assignment"
  ));
}

#[test]
fn lexicon_elements_property_is_read_only_u64() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to text = {}
    var n as u64 = t.elements
    write n
end fn
"#,
  );
  assert!(analyzer.is_valid(), "error: {:?}", analyzer.get_errors());
}

#[test]
fn lexicon_rejects_other_members() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to text = {}
    var n as u64 = t.capacity
    write n
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "has no member 'capacity'"));
}

#[test]
fn lexicon_rejects_all_array_only_member_names() {
  for member in ["dimensions", "rank", "ptr", "capacity"] {
    let analyzer = analyze_code(&format!(
      "fn f() returns nothing\n    var t as lexicon of text to text = {{}}\n    write t.{member}\nend fn\n"
    ));
    assert!(
      !analyzer.is_valid(),
      "`.{member}` must be rejected on a lexicon"
    );
    assert!(
      has_error_containing(&analyzer, &format!("has no member '{member}'")),
      "expected a member diagnostic for `.{member}`: {:?}",
      analyzer.get_errors()
    );
  }
}

#[test]
fn assigning_to_elements_is_rejected() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to text = {}
    t.elements = 5
end fn
"#,
  );
  assert!(!analyzer.is_valid());
}

#[test]
fn traversal_variables_are_inferred() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to u64 = {"a": 1}
    loop over t with key and value
        write key
        write value
    end loop
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "traversal variables must be inferred from the lexicon type: {:?}",
    analyzer.get_errors()
  );
}

// ==================== FFI REJECTION ====================

#[test]
fn import_fn_rejects_lexicon_parameter() {
  let analyzer = analyze_code(
    r#"
import fn signature lib_take(t as lexicon of text to text) returns i32
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "parameter 't' of an imported function cannot be a lexicon"
  ));
}

#[test]
fn import_fn_rejects_lexicon_return() {
  let analyzer = analyze_code(
    r#"
import fn signature lib_make() returns lexicon of text to text
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "return type of an imported function cannot be a lexicon"
  ));
}

#[test]
fn import_fn_rejects_lexicon_nested_in_array_parameter() {
  let analyzer = analyze_code(
    r#"
import fn signature lib_take(rows as array of lexicon of text to text) returns i32
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "parameter 'rows' of an imported function contains a lexicon"
  ));
}

#[test]
fn import_fn_rejects_lexicon_nested_in_struct_return() {
  let analyzer = analyze_code(
    r#"
type Holder
    data as lexicon of text to text
end type

import fn signature lib_make() returns Holder
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "return type of an imported function contains a lexicon"
  ));
}

#[test]
fn export_c_fn_rejects_lexicon_in_struct_field() {
  let analyzer = analyze_code(
    r#"
type Holder
    data as lexicon of text to text
end type

export C fn take(h as Holder) returns i32
  return 0
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "lexicon has no C layout"));
}

#[test]
fn export_c_fn_rejects_lexicon() {
  let analyzer = analyze_code(
    r#"
export C fn take(t as lexicon of text to text) returns i32
  return 0
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "lexicon has no C layout"));
}

#[test]
fn unsafe_decl_of_lexicon_is_rejected() {
  let analyzer = analyze_code(
    r#"
unsafe decl t as lexicon of text to text
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "`unsafe decl` is not permitted for a lexicon"
  ));
}

#[test]
fn bare_key_in_boolean_context_is_rejected() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to text = {"a": "b"}
    if "a" in t
        write "yes"
    else
        move on
    end if
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(&analyzer, "Condition must be boolean"));
}

#[test]
fn exists_suffix_is_a_boolean_guard() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to text = {"a": "b"}
    if "a" in t exists
        write "yes"
    else
        move on
    end if
end fn
"#,
  );
  assert!(analyzer.is_valid(), "error: {:?}", analyzer.get_errors());
}

#[test]
fn nested_lexicon_mutation_is_rejected_with_copy_out_guidance() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var outer as lexicon of text to lexicon of text to text = {}
    "j" in ("inner" in outer) = "v"
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "nested lexicon mutation uses copy-out, mutate, and write-back"
  ));
}

#[test]
fn traversal_requires_lexicon() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var xs as array of u64 = [1, 2]
    loop over xs with key and value
        write key
        write value
    end loop
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "lexicon traversal requires a lexicon"
  ));
}

#[test]
fn removal_requires_lexicon_receiver() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var k as text = "a"
    var n as i32 = 1
    remove k from n
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(has_error_containing(
    &analyzer,
    "removal requires a lexicon receiver"
  ));
}

// ==================== LEXICON LITERAL ENTRY UNITS (criterion 20) ====================

#[test]
fn lexicon_literal_entry_unit_mismatch_after_first_is_reported() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var other as f64 in <m> = 5.0
    var t as lexicon of text to f64 in <K> = {"a": 21.5, "b": other}
    write t.elements
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "Unit mismatch in lexicon literal entry"),
    "every literal entry, not only the first, must be unit-checked: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn lexicon_literal_mixed_entries_without_declared_unit_are_rejected() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t = {"a": 1.0 <m>, "b": 2.0 <s>}
    write t.elements
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "Unit mismatch in lexicon literal entry"),
    "entries of a literal must all carry the same unit: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn lexicon_literal_unit_bearing_entry_without_declared_unit_is_rejected() {
  let analyzer = analyze_code(
    r#"
var abbreviations as lexicon of text to i64 =
{
    "IETF": 1,
    "QoS": 3,
    "RTFM": 5 <s>,
}
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "Unit mismatch in lexicon literal entry"),
    "a lexicon literal needs `in <unit>` to carry unit-bearing entries: {:?}",
    analyzer.get_errors()
  );
  assert!(
    has_error_containing(&analyzer, "all entries share the same unit"),
    "diagnostic must state that all lexicon entries share one unit: {:?}",
    analyzer.get_errors()
  );
  assert!(
    has_error_containing(&analyzer, "define a new `type`"),
    "diagnostic must suggest a new type for different units: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn lexicon_literal_unitless_entries_adopt_declared_unit() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to i64 in <s> = {"a": 1, "b": 2}
    var v as i64? in <s> = "a" in t
    write v
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "unitless entries adopt an explicitly declared lexicon unit: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn lexicon_literal_all_entries_matching_declared_unit_are_accepted() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var other as f64 in <K> = 5.0
    var t as lexicon of text to f64 in <K> = {"a": 21.5, "b": other}
    write t.elements
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "all entries carrying the declared unit are valid: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn optional_lexicon_value_requires_value_of_before_assignment() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var inner as lexicon of text to i64 = {"a": 1}
    var outer as lexicon of text to lexicon of text to i64 = {"inner": inner}
    var local as lexicon of text to i64 = "inner" in outer
    write "{local.elements}"
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "Type mismatch"),
    "an optional lexicon read needs `value of` before owning assignment: {:?}",
    analyzer.get_errors()
  );
}

// ==================== OPERATOR BOUNDARIES (LDP-0005 §3.6) ====================

#[test]
fn lexicon_arithmetic_is_rejected() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var a as lexicon of text to i64 = {"x": 1}
    var b as lexicon of text to i64 = {"y": 2}
    var c as i64 = a + b
    write c
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "addition is not defined for a lexicon"),
    "a lexicon has no arithmetic operator: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn lexicon_ordering_and_logical_operators_are_rejected() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var a as lexicon of text to i64 = {"x": 1}
    var b as lexicon of text to i64 = {"y": 2}
    var less as bool = a < b
    write less
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "less-than is not defined for a lexicon"),
    "a lexicon has no ordering operator: {:?}",
    analyzer.get_errors()
  );
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var a as lexicon of text to i64 = {"x": 1}
    var b as lexicon of text to i64 = {"y": 2}
    var both as bool = a and b
    write both
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "logical AND is not defined for a lexicon"),
    "a lexicon has no logical operator: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn lexicon_equality_with_non_lexicon_is_rejected() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var a as lexicon of text to i64 = {"x": 1}
    var n as i64 = 5 as i64
    var same as bool = a == n
    write same
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "requires the same lexicon type on both sides"),
    "lexicon equality needs two lexicons: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn lexicon_indexing_is_rejected() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    var x as i64 = t[1]
    write x
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "a lexicon cannot be indexed"),
    "indexing a lexicon must be a compile-time error: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn lexicon_unary_operators_are_rejected() {
  for (expr, expected) in [
    ("-a", "negation (`-`) is not defined for a lexicon"),
    ("not a", "`not` is not defined for a lexicon"),
    ("invert a", "`invert` is not defined for a lexicon"),
  ] {
    let code = format!(
      r#"
fn f() returns nothing
    var a as lexicon of text to i64 = {{"x": 1}}
    var b as i64? = {expr}
    write b
end fn
"#
    );
    let analyzer = analyze_code(&code);
    assert!(!analyzer.is_valid(), "{expr} must be rejected");
    assert!(
      has_error_containing(&analyzer, expected),
      "expected '{expected}' for {expr}, got: {:?}",
      analyzer.get_errors()
    );
  }
}

// ==================== VALUE-TYPE WRAPPER RESTRICTIONS ====================

#[test]
fn view_value_type_is_rejected() {
  let analyzer = analyze_code(
    r#"
var t as lexicon of text to view of text = {}
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "lexicon value type cannot be a view"),
    "a view is a non-owning wrapper and cannot be a lexicon value type: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn struct_with_ref_field_value_type_is_rejected() {
  let analyzer = analyze_code(
    r#"
var text_value as text = "x"

type Holder
    borrowed as ref of text
end type

var t as lexicon of text to Holder = {}
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "lexicon value type cannot be a reference"),
    "a struct carrying a ref field cannot be a lexicon value type: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn view_array_element_is_rejected() {
  let analyzer = analyze_code(
    r#"
fn f(xs as array of view of text) returns nothing
    write xs.elements
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "array element type cannot be a view"),
    "a view is not an array element type: {:?}",
    analyzer.get_errors()
  );
}

// ==================== FOLDED COMPUTED DUPLICATE KEYS ====================

#[test]
fn folded_computed_duplicate_keys_are_rejected() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to text = {"a" ~ "b": "one", "ab": "two"}
    write t.elements
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "duplicate lexicon key 'ab' in literal"),
    "a computed key the folder evaluates must be duplicate-checked: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn constant_variable_duplicate_keys_are_rejected() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var k as text = "a"
    var t as lexicon of text to i64 = {"a": 1, k: 2}
    write t.elements
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "duplicate lexicon key 'a' in literal"),
    "a constant text variable key must be duplicate-checked: {:?}",
    analyzer.get_errors()
  );
}

// ==================== RECEIVER FORMS AND CONTEXTS ====================

#[test]
fn reads_accept_any_lexicon_valued_receiver() {
  let analyzer = analyze_code(
    r#"
type Config
    settings as lexicon of text to text
end type

fn get() returns lexicon of text to text
    return {"a": "b"}
end fn

fn f(c as Config) returns nothing
    var xs as array of lexicon of text to text = [{"a": "b"}]
    var x as text? = "a" in get()
    var y as text? = "a" in c.settings
    var z as text? = "a" in xs[1]
    var m as bool = "a" in get() exists
    write x
    write y
    write z
    write m
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "reads and membership accept any lexicon-valued receiver: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn mutation_accepts_array_element_and_field_receivers() {
  let analyzer = analyze_code(
    r#"
type Box
    data as lexicon of text to i64
end type

fn f(b as Box) returns nothing
    var xs as array of lexicon of text to i64 = [{"a": 1}]
    "b" in xs[1] = 2
    remove "a" from xs[1]
    "k" in b.data = 1
    remove "k" from b.data
    write b.data.elements
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "fields and array elements are mutable lexicon receivers: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn empty_lexicon_literal_is_typed_by_assignment_context() {
  let analyzer = analyze_code(
    r#"
type Box
    data as lexicon of text to i64
end type

fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    t = {}
    var xs as array of lexicon of text to i64 = [{"a": 1}]
    xs[1] = {}
    var b as Box = Box({"a": 1})
    b.data = {}
    write "{t.elements}"
    write "{xs[1].elements}"
    write "{b.data.elements}"
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "empty literals take their types from the assignment target (criterion 11): {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn empty_lexicon_literal_in_return_and_argument_position_is_accepted() {
  let analyzer = analyze_code(
    r#"
fn make() returns lexicon of text to i64
    return {}
end fn

fn take(t as lexicon of text to i64) returns u64
    return t.elements
end fn

fn f() returns nothing
    var n as u64 = take({})
    var t as lexicon of text to i64 = make()
    write "{n}"
    write "{t.elements}"
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "`{{}}` is accepted in return and argument position: {:?}",
    analyzer.get_errors()
  );
}

// ==================== C-ABI HELPER ====================

#[test]
fn c_abi_helper_rejects_lexicon_and_carriers() {
  use lale::ast::definitions::SourceLocation;
  use lale::semantic_analysis::c_abi::c_abi_type_problem;
  use lale::semantic_analysis::sqlite_symbol_management::SqliteSymbolManager;

  let mut manager = SqliteSymbolManager::new();
  let reason =
    c_abi_type_problem(&manager, "lexicon of text to i64").expect("a lexicon has no C layout");
  assert!(
    reason.contains("lexicon has no C layout"),
    "expected the lexicon C-ABI reason, got: {reason}"
  );

  manager.set_module_path("test".to_string());
  manager.register_module("test", "");
  manager.define_type_with_fields(
    "Holder",
    SourceLocation::dummy(),
    vec![(
      "data".to_string(),
      "lexicon of text to i64".to_string(),
      None,
      false,
      false,
    )],
  );
  let reason =
    c_abi_type_problem(&manager, "Holder").expect("a struct carrying a lexicon has no C layout");
  assert!(
    reason.contains("field 'data' of 'Holder'"),
    "expected the struct-field C-ABI reason, got: {reason}"
  );
}
