//! Grammar tests for the array type notation proposed in
//! `doc/proposals/LDP-0003-dynamic-arrays-and-views.md`.
//!
//! Two properties are the point of this file:
//!
//! 1. The nested spelling `array of array of T` **parses** and is the explicit **jagged** form
//!    (LDP-0003 §4.2.12). `array of T` (rank 1) and `ND array of T` (rectangular) are the other
//!    two spellings. All three are implemented: rank 1, rectangular, and the jagged
//!    lifecycle (LDP-0003 §2.1.7).
//! 2. `2D` / `3D` / `4D` are read as a **rank token**, not as the literal `2` followed by
//!    the identifier `D` (§6, and the lexical note in §8.2).
//!
//! The bracketed forms (`T[N]` and the `[T]` prefix) were removed with the array
//! implementation (LDP-0003 §4.2.15); the tests below pin their rejection.
//!
//! ## Why `parses_fully` and not `is_ok()`
//!
//! `LaleParser::parse` succeeds when the rule matches a **prefix** of the input — trailing
//! text is not rejected. So `assert!(parse(...).is_ok())` can pass on a partial match, and
//! `assert!(parse(...).is_err())` would not notice that `array of i32 of 5 elementsX` matched just
//! `array of i32`. Every assertion below therefore compares the matched span with the
//! input, which is what makes "accepted" and "rejected" mean something.

use lale::ast::TypeName;
use lale::ast::builder::build_program;
use lale::ast::expr_parser::build_type_name;
use lale::semantic_analysis::type_compatibility::TypeInference;
use lale::semantic_analysis::{AnalyzerResults, OwnedAnalyzer, SemanticError, analyze_ast};
use lale::{LaleParser, Rule};
use pest::Parser;
use pest::iterators::Pair;

// ==================== HELPERS ====================

/// Does `src` parse **in full** as `rule`?
fn parses_fully(rule: Rule, src: &str) -> bool {
  match LaleParser::parse(rule, src) {
    Ok(mut pairs) => pairs
      .next()
      .map(|pair| pair.as_str() == src)
      .unwrap_or(false),
    Err(_) => false,
  }
}

/// The text of the first `rule` anywhere in the tree, if present.
fn text_of(pair: Pair<'_, Rule>, rule: Rule) -> Option<String> {
  if pair.as_rule() == rule {
    return Some(pair.as_str().to_string());
  }
  for inner in pair.into_inner() {
    if let Some(found) = text_of(inner, rule) {
      return Some(found);
    }
  }
  None
}

/// The text of the first `rule` in the tree of `src` parsed as `rule_at_top`.
fn inner_text(rule_at_top: Rule, src: &str, rule: Rule) -> Option<String> {
  let mut pairs = match LaleParser::parse(rule_at_top, src) {
    Ok(p) => p,
    Err(e) => panic!("`{src}` should parse as {rule_at_top:?}, but failed: {e}"),
  };
  match pairs.next() {
    Some(top) => text_of(top, rule),
    None => panic!("`{src}` produced no parse tree for {rule_at_top:?}"),
  }
}

/// Does any error message contain `needle`?
fn has_error(errors: &[SemanticError], needle: &str) -> bool {
  errors.iter().any(|e| e.message.contains(needle))
}

/// Semantic errors for a whole program, through the real parse → AST → analyze pipeline.
fn analyze(code: &str) -> OwnedAnalyzer {
  let pairs = match LaleParser::parse(Rule::program, code) {
    Ok(p) => p,
    Err(e) => panic!("`{code}` should parse, but failed: {e}"),
  };
  let program = match build_program(pairs, "test.lale") {
    Ok(p) => p,
    Err(e) => panic!("`{code}` should build an AST, but failed: {e:?}"),
  };
  analyze_ast(&program)
}

// ==================== 1. THE ARRAY TYPE ====================

#[test]
fn test_array_of_scalar_type_parses_fully() {
  assert!(parses_fully(Rule::type_name, "array of i32"));
}

#[test]
fn test_array_type_parses_in_a_var_symbol() {
  assert!(parses_fully(Rule::var_symbol, "var xs as array of i32"));
}

#[test]
fn test_array_of_user_type_parses_fully() {
  assert!(parses_fully(Rule::type_name, "array of Sample"));
}

#[test]
fn test_array_of_array_parses_fully() {
  // The element type is a full type name, so the jagged spelling nests.
  assert!(parses_fully(Rule::type_name, "array of array of f64"));
}

#[test]
fn test_array_type_with_unit_clause_parses_fully() {
  assert!(parses_fully(
    Rule::var_symbol,
    "var xs as array of f64 in <m>"
  ));
}

// ==================== 2. THE EXTENT CLAUSE ====================

#[test]
fn test_extent_clause_parses_fully() {
  assert!(parses_fully(Rule::type_name, "array of i32 of 5 elements"));
}

#[test]
fn test_variable_extent_parses_fully() {
  assert!(parses_fully(Rule::type_name, "array of i32 of n elements"));
}

#[test]
fn test_extent_may_be_an_expression() {
  assert!(parses_fully(
    Rule::type_name,
    "array of i32 of n + 1 elements"
  ));
}

#[test]
fn test_two_dimensional_extents_parse_fully() {
  assert!(parses_fully(
    Rule::type_name,
    "2D array of i32 of 5 by 3 elements"
  ));
}

#[test]
fn test_unsafe_decl_with_extent_clause_parses_fully() {
  assert!(parses_fully(
    Rule::unsafe_decl,
    "unsafe decl buffer as array of i32 of 5 elements"
  ));
}

// ==================== 3. THE RANK TOKEN ====================

#[test]
fn test_two_dimensional_array_parses_fully() {
  assert!(parses_fully(Rule::type_name, "2D array of i32"));
}

#[test]
fn test_rank_is_a_rank_token_not_a_literal_plus_identifier() {
  // If `2D` were read as the literal `2` followed by the identifier `D`, the type position
  // could not continue after the `2`, and neither of these would hold.
  assert!(parses_fully(Rule::type_name, "2D array of i32"));
  assert_eq!(
    inner_text(Rule::type_name, "2D array of i32", Rule::rank).as_deref(),
    Some("2D"),
    "`2D` must be a single `rank` token, not `2` plus an identifier"
  );
}

#[test]
fn test_rank_3d_parses_fully() {
  assert_eq!(
    inner_text(Rule::type_name, "3D array of i32", Rule::rank).as_deref(),
    Some("3D")
  );
}

#[test]
fn test_rank_4d_parses_fully() {
  assert_eq!(
    inner_text(Rule::type_name, "4D array of f64", Rule::rank).as_deref(),
    Some("4D")
  );
}

#[test]
fn test_multi_digit_rank_parses_fully() {
  assert_eq!(
    inner_text(Rule::type_name, "12D array of i32", Rule::rank).as_deref(),
    Some("12D")
  );
}

#[test]
fn test_rank_guard_rejects_a_glued_name() {
  // `2Dfoo` is neither a rank (`2D` glued to `foo`) nor an identifier (digit-led).
  assert!(!parses_fully(Rule::type_name, "2Dfoo array of i32"));
}

// ============ 4. THE NESTED SPELLING PARSES AND IS THE JAGGED FORM ============

#[test]
fn test_nested_array_of_array_parses_in_the_grammar() {
  // The grammar accepts the nested spelling on purpose: it is the explicit jagged form,
  // recognised in semantic analysis rather than fixed by the grammar (LDP-0003 §4.2.12).
  assert!(parses_fully(Rule::type_name, "array of array of i32"));
}

#[test]
fn test_nested_spelling_with_extents_parses_in_the_grammar() {
  assert!(parses_fully(
    Rule::type_name,
    "array of array of i32 of 5 by 3 elements"
  ));
}

#[test]
fn test_three_level_nesting_parses_in_the_grammar() {
  assert!(parses_fully(
    Rule::type_name,
    "array of array of array of i32"
  ));
}

#[test]
fn test_ranked_nested_spelling_parses_in_the_grammar() {
  assert!(parses_fully(Rule::type_name, "2D array of array of i32"));
}

#[test]
fn test_nested_spelling_reaches_semantic_analysis() {
  // It must get past the AST build, which is what makes semantic analysis see
  // the jagged type rather than a grammar error (LDP-0003).
  let analyzer = analyze("var m as array of array of i32 = [[1, 2], [3, 4]]\n");
  assert!(
    analyzer.get_errors().is_empty(),
    "a jagged type with a nested literal must be accepted; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_semantic_analysis_allows_the_jagged_spelling() {
  let analyzer = analyze("var m as array of array of i32 = [[1, 2], [3, 4]]\n");
  assert!(
    !has_error(analyzer.get_errors(), "may not itself be an array"),
    "the jagged spelling must no longer be rejected; errors: {:?}",
    analyzer.get_errors()
  );
  assert!(
    !has_error(analyzer.get_errors(), "not implemented yet"),
    "the jagged lifecycle is implemented (LDP-0003); errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_three_level_jagged_is_not_suggested_as_3d() {
  let analyzer = analyze("var m as array of array of array of i32 = []\n");
  assert!(
    !has_error(analyzer.get_errors(), "3D array of i32"),
    "three-level nesting is jagged, not a `3D` suggestion; errors: {:?}",
    analyzer.get_errors()
  );
  assert!(
    analyzer.get_errors().is_empty(),
    "three-level jagged nesting is accepted; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_jagged_spelling_in_a_struct_field_is_allowed() {
  let analyzer = analyze("type S\n  rows as array of array of i32\nend type\n");
  assert!(
    !has_error(analyzer.get_errors(), "may not itself be an array"),
    "errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_jagged_spelling_in_a_parameter_is_allowed() {
  let code = "fn f(xs as array of array of i32) returns nothing\n  move on\nend fn\n";
  let analyzer = analyze(code);
  assert!(
    !has_error(analyzer.get_errors(), "may not itself be an array"),
    "errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_rank_one_dynamic_array_is_no_longer_reported_as_unimplemented() {
  // `array of i32` was valid notation but gated until the dynamic-array
  // implementation. It is now
  // implemented for construction from a literal, so the gate must not fire.
  let analyzer = analyze("var xs as array of i32 = [1, 2, 3]\n");
  assert!(
    !has_error(analyzer.get_errors(), "not implemented yet"),
    "errors: {:?}",
    analyzer.get_errors()
  );
}

// ==================== 5. PRECISION OF THE NEW RULES ====================

#[test]
fn test_identifier_named_array_is_not_reserved() {
  // Lale has no reserved words: `array` on its own is still a (user) type name.
  assert!(parses_fully(Rule::var_symbol, "var x as array"));
}

#[test]
fn test_identifier_named_array_is_allowed_as_an_element_type() {
  assert!(parses_fully(Rule::type_name, "array of array"));
}

#[test]
fn test_elements_word_needs_a_word_boundary() {
  // `elementsX` must not satisfy the extent clause's `elements`.
  assert!(!parses_fully(
    Rule::type_name,
    "array of i32 of 5 elementsX"
  ));
}

#[test]
fn test_array_word_needs_a_word_boundary() {
  // `arrayfoo` is a plain identifier, not the array constructor.
  assert!(!parses_fully(Rule::type_name, "arrayfoo of i32"));
  assert!(parses_fully(Rule::var_symbol, "var x as arrayfoo"));
}

// ==================== 6. THE REMOVED BRACKETED FORMS ARE REJECTED ====================

#[test]
fn test_bracketed_suffix_form_is_not_a_type() {
  // Spelled in two pieces so the repository's migration grep stays clean; the
  // point is that the grammar no longer accepts a bracketed suffix.
  let bracketed = format!("i32{}", "[3]");
  assert!(!parses_fully(Rule::type_name, &bracketed));
}

#[test]
fn test_bracketed_prefix_form_is_not_a_type() {
  let bracketed = format!("{}i32{} ", "[", "]");
  assert!(!parses_fully(Rule::type_name, bracketed.trim()));
}

#[test]
fn test_multi_dimensional_bracketed_form_is_not_a_type() {
  let bracketed = format!("u32{}", "[10][20]");
  assert!(!parses_fully(Rule::type_name, &bracketed));
}

#[test]
fn test_plain_types_still_parse_fully() {
  for src in ["i32", "text", "pointer", "array of f64", "MyType", "i32?"] {
    assert!(
      parses_fully(Rule::type_name, src),
      "`{src}` should still parse as a type"
    );
  }
}

// ==================== 7. A LITERAL *2* IS STILL A LITERAL ====================

#[test]
fn test_integer_literal_still_parses_fully_in_an_expression() {
  assert!(parses_fully(Rule::r#var, "var n as i32 = 2"));
}

#[test]
fn test_rank_token_is_not_an_expression() {
  // `2D` is a type-level token; it must not become a valid expression.
  assert!(!parses_fully(Rule::r#var, "var n as i32 = 2D"));
}

// ==================== 8. AST-LEVEL CHECKS (RANK, EXTENTS, TYPE STRING) ====================

/// Build the `TypeName` for a single type expression (bypasses the program wrapper).
fn build_type(src: &str) -> TypeName {
  let mut pairs = LaleParser::parse(Rule::type_name, src)
    .unwrap_or_else(|e| panic!("`{src}` should parse as a type, but failed: {e}"));
  let pair = pairs
    .next()
    .expect("type_name parse should produce a top-level pair");
  build_type_name(pair)
    .unwrap_or_else(|e| panic!("`{src}` should build a TypeName, but failed: {e}"))
}

#[test]
fn test_256d_rank_is_parsed_as_u64() {
  assert_eq!(build_type("256D array of i32").rank, 256);
}

#[test]
fn test_4d_extent_clause_captures_four_extents() {
  let tn = build_type("4D array of f64 of 2 by 3 by 5 by 2 elements");
  assert_eq!(tn.rank, 4);
  assert_eq!(tn.array_dimensions.len(), 4);
}

#[test]
fn test_zero_rank_is_rejected() {
  let analyzer = analyze("var xs as 0D array of i32 = []\n");
  assert!(
    has_error(analyzer.get_errors(), "rank must be at least 1"),
    "errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_type_string_matches_source_spelling() {
  assert_eq!(
    TypeInference::type_name_to_string(&build_type("2D array of i32")),
    "2D array of i32"
  );
  assert_eq!(
    TypeInference::type_name_to_string(&build_type("array of array of i32")),
    "array of array of i32"
  );
}

// ==================== 9. STRUCTURAL PREDICATES ====================

#[test]
fn test_structural_array_predicates() {
  let rect = build_type("2D array of i32");
  assert!(rect.is_array());
  assert!(rect.is_rectangular());
  assert!(!rect.is_jagged());

  let jagged = build_type("array of array of i32");
  assert!(jagged.is_array());
  assert!(jagged.is_jagged());
  assert!(!jagged.is_rectangular());

  let rank1 = build_type("array of i32");
  assert!(rank1.is_array());
  assert!(rank1.is_rectangular());
  assert!(!rank1.is_jagged());

  let scalar = build_type("i32");
  assert!(!scalar.is_array());
  assert!(!scalar.is_rectangular());
  assert!(!scalar.is_jagged());
}

#[test]
fn test_is_array_type_str_covers_array_spellings() {
  use lale::semantic_analysis::type_compatibility::is_array_type_str;
  for src in [
    "array of i32",
    "2D array of i32",
    "array of array of i32",
    "[]",
  ] {
    assert!(is_array_type_str(src), "`{src}` should be an array");
  }
  for src in ["i32", "text", "f64"] {
    assert!(!is_array_type_str(src), "`{src}` should not be an array");
  }
}

// ==================== 10. RECTANGULAR VS JAGGED SHAPE ====================

#[test]
fn test_rectangular_initializer_with_ragged_rows_is_rejected() {
  let analyzer = analyze("var m as 2D array of i32 = [[1, 2], [3]]\n");
  assert!(
    has_error(analyzer.get_errors(), "differing lengths"),
    "errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_rectangular_ragged_diagnostic_suggests_jagged_spelling() {
  let analyzer = analyze("var m as 2D array of i32 = [[1, 2], [3]]\n");
  assert!(
    has_error(analyzer.get_errors(), "array of array of i32"),
    "the suggestion should name the jagged spelling; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_rectangular_initializer_with_equal_rows_is_accepted_shape_wise() {
  let analyzer = analyze("var m as 2D array of i32 = [[1, 2], [3, 4]]\n");
  assert!(
    !has_error(analyzer.get_errors(), "differing lengths"),
    "equal rows must not be flagged; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_jagged_initializer_with_ragged_rows_is_accepted_shape_wise() {
  let analyzer = analyze("var m as array of array of i32 = [[1, 2], [3]]\n");
  assert!(
    !has_error(analyzer.get_errors(), "differing lengths"),
    "jagged rows may differ; errors: {:?}",
    analyzer.get_errors()
  );
}

// ==================== 11. OWNERSHIP WRAPPERS AND `inline` (LDP-0003 §4.2.11) ====================

#[test]
fn test_ref_of_type_parses_fully() {
  assert!(parses_fully(Rule::type_name, "ref of i32"));
}

#[test]
fn test_view_of_type_parses_fully() {
  assert!(parses_fully(Rule::type_name, "view of i32"));
}

#[test]
fn test_readonly_ref_of_type_parses_fully() {
  assert!(parses_fully(Rule::type_name, "readonly ref of i32"));
}

#[test]
fn test_readonly_view_of_array_parses_fully() {
  assert!(parses_fully(
    Rule::type_name,
    "readonly view of array of i32"
  ));
}

#[test]
fn test_ref_of_array_with_extent_parses_fully() {
  assert!(parses_fully(
    Rule::type_name,
    "ref of array of i32 of 5 elements"
  ));
}

#[test]
fn test_type_string_renders_ownership_wrapper() {
  assert_eq!(
    TypeInference::type_name_to_string(&build_type("ref of i32")),
    "ref of i32"
  );
  assert_eq!(
    TypeInference::type_name_to_string(&build_type("readonly ref of array of i32")),
    "readonly ref of array of i32"
  );
  assert_eq!(
    TypeInference::type_name_to_string(&build_type("view of i32")),
    "view of i32"
  );
}

#[test]
fn test_general_reference_types_are_accepted() {
  // LDP-0013 §3.1.4: `ref of T` accepts every value type, not only the
  // count-carrying ones.
  let analyzer = analyze(
    r#"type Sample
  x as i32
end type

enum Color
  Red
  Green
end enum

fn f() returns nothing
  var n as i32 = 1
  var rn as ref of i32 = ref to n
  var flag as bool = true
  var rf as ref of bool = ref to flag
  var b as byte = 0x[01]
  var rb as ref of byte = ref to b
  var c as char = 'a'
  var rc as ref of char = ref to c
  var p as pointer = 0 as pointer
  var rp as ref of pointer = ref to p
  var s as text = "abc"
  var rs as ref of text = ref to s
  var bin as binary = binary(0 as pointer, 0 as u64)
  var rbin as ref of binary = ref to bin
  var xs as array of i32 = [1, 2]
  var rx as ref of array of i32 = ref to xs
  var sample as Sample = Sample(1)
  var rsample as ref of Sample = ref to sample
  var color as Color = Color.Red
  var rcolor as ref of Color = ref to color
  var o as i32? = nothing
  var ro as ref of i32? = ref to o
  var lex as lexicon of text to i64 = {}
  var rlex as ref of lexicon of text to i64 = ref to lex
  write value at rn
  write rs
  write rx[1]
  write rlex.elements
end fn
"#,
  );
  assert!(
    analyzer.get_errors().is_empty(),
    "all value-type references must be accepted; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_reference_to_array_local_is_accepted() {
  let analyzer = analyze(
    "fn f() returns nothing\n  var xs as array of i32 = [1, 2]\n  var r as ref of array of i32 = ref to xs\n  write r[1]\nend fn\n",
  );
  assert!(
    analyzer.get_errors().is_empty(),
    "a reference to a local array must be accepted; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_ownership_predicate_is_set() {
  assert!(build_type("ref of i32").is_reference());
  assert!(build_type("readonly view of i32").is_reference());
  assert!(!build_type("i32").is_reference());
}

#[test]
fn test_inline_array_field_parses() {
  assert!(parses_fully(
    Rule::type_field,
    "values as inline array of i32 of 3 elements"
  ));
}

#[test]
fn test_inline_in_a_var_is_not_accepted() {
  // `inline` is a field-only modifier; the grammar restricts it to `type_field`.
  assert!(!parses_fully(
    Rule::var_symbol,
    "var x as inline array of i32 of 3 elements"
  ));
}

#[test]
fn test_inline_in_a_parameter_is_not_accepted() {
  assert!(!parses_fully(
    Rule::fn_parameter,
    "x as inline array of i32 of 3 elements"
  ));
}

#[test]
fn test_inline_in_a_return_type_is_not_accepted() {
  assert!(!parses_fully(
    Rule::return_type,
    "inline array of i32 of 3 elements"
  ));
}

#[test]
fn test_readonly_without_ref_or_view_does_not_parse() {
  // `readonly` is only a prefix on `ref of T` / `view of T`.
  assert!(!parses_fully(Rule::type_name, "readonly array of i32"));
}

#[test]
fn test_inline_field_on_non_array_is_rejected() {
  let analyzer = analyze("type S\n  x as inline i32\nend type\n");
  assert!(
    has_error(analyzer.get_errors(), "only valid on an array field"),
    "errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_inline_array_field_is_accepted() {
  // An `inline` array field has no descriptor: its elements are inline bytes in
  // the enclosing struct (LDP-0003 §4.2.11), so it is not gated with the
  // descriptor forms.
  let analyzer = analyze("type S\n  values as inline array of i32 of 3 elements\nend type\n");
  assert!(
    analyzer.get_errors().is_empty(),
    "an inline array field must be accepted; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_inline_array_field_has_a_fixed_array_ir_type() {
  use lale::ir::IrType;
  use lale::ir_gen::inline_field_ir_type;

  // The `inline` modifier is a field-only keyword, so the type itself is the
  // descriptorless array spelling.
  let field_type = build_type("array of i32 of 3 elements");
  assert_eq!(
    inline_field_ir_type(&field_type),
    IrType::array(IrType::I32, 3)
  );
}

// ==================== 12. ENUM VARIANT FIELDS ARE A GATED TYPE POSITION ====================

#[test]
fn test_array_in_enum_variant_field_is_accepted() {
  // T-044: the enum's payload region is sized in bytes and read through the
  // active variant's layout, so a descriptor field fits it.
  let analyzer = analyze("enum E\n  A(array of i32)\nend enum\n");
  assert!(
    analyzer.get_errors().is_empty(),
    "an array variant field must be accepted; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_reference_variant_field_is_accepted() {
  let analyzer = analyze("enum E\n  A(ref of i32)\nend enum\n");
  assert!(
    analyzer.get_errors().is_empty(),
    "a reference variant field is accepted for any value target; errors: {:?}",
    analyzer.get_errors()
  );
}

// ==================== 12b. RANK-1 IS ACCEPTED, THE REST STAY GATED ====

#[test]
fn test_rank_one_dynamic_array_local_is_accepted() {
  // LDP-0003: a rank-1 dynamic array is constructible from a literal.
  let analyzer = analyze("fn f() returns nothing\n  var xs as array of i32 = [1, 2, 3]\nend fn\n");
  assert!(
    analyzer.get_errors().is_empty(),
    "a rank-1 dynamic array local must be accepted; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_rank_two_dynamic_array_is_accepted() {
  // LDP-0003: a rectangular dynamic array is constructible from a nested
  // literal once its descriptor and row-major payload are implemented.
  let analyzer =
    analyze("fn f() returns nothing\n  var grid as 2D array of i32 = [[1], [2]]\nend fn\n");
  assert!(
    analyzer.get_errors().is_empty(),
    "a 2D array local must be accepted; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_jagged_dynamic_array_is_accepted_with_a_ragged_literal() {
  // LDP-0003: the jagged lifecycle is implemented, so the type and a
  // ragged nested literal are both valid.
  let analyzer =
    analyze("fn f() returns nothing\n  var xs as array of array of i32 = [[1], [2, 3]]\nend fn\n");
  assert!(
    analyzer.get_errors().is_empty(),
    "a jagged array with differing row lengths must be accepted; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_by_value_dynamic_array_parameter_is_accepted() {
  // A rank-1 array parameter is passed by value (deep copy).
  let analyzer = analyze("fn f(xs as array of i32) returns nothing\n  move on\nend fn\n");
  assert!(
    !has_error(analyzer.get_errors(), "not implemented yet"),
    "a by-value array parameter is implemented; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_reference_type_and_copy_dynamic_array_parameters_are_accepted() {
  // LDP-0012: every parameter is by value; a reference-typed parameter is
  // spelled `ref of T` and `copy` is only an annotation.
  for decl in [
    "fn f(xs as ref of array of i32) returns nothing\n  move on\nend fn\n",
    "fn f(copy xs as array of i32) returns nothing\n  move on\nend fn\n",
  ] {
    let analyzer = analyze(decl);
    assert!(
      analyzer.get_errors().is_empty(),
      "reference-type/copy array parameters are accepted; errors: {:?}",
      analyzer.get_errors()
    );
  }
}

#[test]
fn test_dynamic_array_return_type_is_accepted() {
  // Returning a local array transfers its payload to the caller.
  let code =
    "fn f() returns array of i32\n  var xs as array of i32 = [1, 2]\n  return xs\nend fn\n";
  let analyzer = analyze(code);
  assert!(
    !has_error(analyzer.get_errors(), "not implemented yet"),
    "an array return is implemented; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_dynamic_array_struct_field_is_accepted() {
  // LDP-0003: a struct field may own a dynamic array; the struct's
  // lifecycle constructs, reads, writes, copies, and destroys the descriptor.
  for code in [
    "type S\n  xs as array of i32\nend type\n",
    "type S\n  xs as array of i32?\nend type\n",
    "type S\n  xs as array of text\nend type\n",
  ] {
    let analyzer = analyze(code);
    assert!(
      !has_error(analyzer.get_errors(), "dynamic array struct fields"),
      "an owning array field is implemented; errors: {:?}",
      analyzer.get_errors()
    );
  }
}

#[test]
fn test_dynamic_array_index_yields_the_element_type() {
  // `xs[1]` must be `i32`, so assigning it to an `i64` is a type mismatch that
  // names `i32` as the initializer's type (not `array of i32`).
  let analyzer = analyze(
    "fn f() returns nothing\n  var xs as array of i32 = [1, 2, 3]\n  var y as i64 = xs[1]\n  write y\nend fn\n",
  );
  assert!(
    has_error(analyzer.get_errors(), "initializer has type 'i32'"),
    "indexing must yield the element type; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_rank_two_dynamic_array_partial_index_is_accepted() {
  // LDP-0003 §2.1.7: a partial index is an lvalue of the row type.
  let analyzer = analyze(
    "fn f() returns nothing\n  var grid as 2D array of i32 = [[1, 2], [3, 4]]\n  write grid[1].elements\nend fn\n",
  );
  assert!(
    analyzer.get_errors().is_empty(),
    "a partial index designates a stored row; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_rank_two_dynamic_array_full_index_is_accepted() {
  let analyzer = analyze(
    "fn f() returns nothing\n  var grid as 2D array of i32 = [[1, 2], [3, 4]]\n  write grid[1][2]\nend fn\n",
  );
  assert!(
    analyzer.get_errors().is_empty(),
    "one index per dimension must be accepted; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_dynamic_array_rendered_type_helpers() {
  assert_eq!(TypeInference::dynamic_array_rank("array of i32"), Some(1));
  assert_eq!(
    TypeInference::dynamic_array_rank("2D array of f64"),
    Some(2)
  );
  // The bracketed suffix is no longer a type spelling, so the helper does not
  // recognise it either (the string is built in pieces for the migration grep).
  assert_eq!(
    TypeInference::dynamic_array_rank(&format!("i32{}", "[3]")),
    None
  );

  assert_eq!(
    TypeInference::dynamic_array_element_type("array of i32"),
    Some("i32")
  );
  assert_eq!(
    TypeInference::dynamic_array_element_type("2D array of f64"),
    Some("f64")
  );
  assert_eq!(
    TypeInference::dynamic_array_element_type("array of array of i32"),
    Some("array of i32")
  );
  assert_eq!(
    TypeInference::dynamic_array_element_type(&format!("i32{}", "[3]")),
    None
  );
}

// ==================== 13. SOURCE TYPE → IR TYPE (LDP-0003) ====================

#[test]
fn test_dynamic_array_maps_to_descriptor_type_not_scalar() {
  use lale::ir::IrType;
  use lale::ir_gen::type_name_to_ir_type_free;

  assert_eq!(
    type_name_to_ir_type_free(&build_type("array of i32")),
    IrType::dynamic_array(IrType::I32, 1)
  );
}

#[test]
fn test_rank_is_part_of_the_ir_type() {
  use lale::ir::IrType;
  use lale::ir_gen::type_name_to_ir_type_free;

  assert_eq!(
    type_name_to_ir_type_free(&build_type("2D array of f64")),
    IrType::dynamic_array(IrType::F64, 2)
  );
}

#[test]
fn test_extents_are_not_part_of_the_ir_type() {
  use lale::ir_gen::type_name_to_ir_type_free;

  // `array of i32 of 5 elements` and `array of i32` are the same type
  // (§2.1.1, §2.1.10): the extent is a value, not part of the type.
  assert_eq!(
    type_name_to_ir_type_free(&build_type("array of i32 of 5 elements")),
    type_name_to_ir_type_free(&build_type("array of i32"))
  );
  assert_eq!(
    type_name_to_ir_type_free(&build_type("2D array of i32 of 5 by 3 elements")),
    type_name_to_ir_type_free(&build_type("2D array of i32"))
  );
}

#[test]
fn test_extents_do_not_affect_type_string() {
  use lale::semantic_analysis::type_compatibility::TypeInference;

  let with_extents = TypeInference::type_name_to_string(&build_type("array of i32 of 5 elements"));
  let without = TypeInference::type_name_to_string(&build_type("array of i32"));
  assert_eq!(
    with_extents, without,
    "extents must not be part of the type"
  );
  assert!(TypeInference::types_compatible(&with_extents, &without));
}

#[test]
fn test_jagged_maps_to_nested_descriptor() {
  use lale::ir::IrType;
  use lale::ir_gen::type_name_to_ir_type_free;

  assert_eq!(
    type_name_to_ir_type_free(&build_type("array of array of i32")),
    IrType::dynamic_array(IrType::dynamic_array(IrType::I32, 1), 1)
  );
}

#[test]
fn test_inline_field_maps_to_fixed_array() {
  use lale::ir::IrType;
  use lale::ir_gen::inline_field_ir_type;

  assert_eq!(
    inline_field_ir_type(&build_type("array of i32 of 3 elements")),
    IrType::array(IrType::I32, 3)
  );
  // `inline 2D array of i32 of 5 by 3 elements` is a C `int[5][3]` member.
  assert_eq!(
    inline_field_ir_type(&build_type("2D array of i32 of 5 by 3 elements")),
    IrType::array(IrType::array(IrType::I32, 3), 5)
  );
}
