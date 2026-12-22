//! Semantic-analysis tests for lexicons (LDP-0005).
//!
//! These cover the declaration and ownership-facing checks that sit in the
//! semantic pass rather than the type-string layer.

use lale::ast_builder::build_program;
use lale::semantic_analysis::{AnalyzerResults, analyze_ast};
use lale::{LaleParser, Rule};
use pest::Parser;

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
fn lexicon_global_nonconstant_message_names_constant_rule() {
  let analyzer = analyze_code(
    r#"
fn make() returns lexicon of text to text
    return {}
end fn

var g as lexicon of text to text = make()
"#,
  );
  assert!(has_error_containing(
    &analyzer,
    "compile-time constant initialiser"
  ));
}

#[test]
fn undefined_key_variable_uses_ordinary_diagnostic() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to text = {}
    var x as text? = missingKey in t
    write x
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    analyzer
      .get_errors()
      .iter()
      .any(|e| e.contains("missingKey") || e.contains("undefined") || e.contains("not defined")),
    "expected the ordinary undefined-variable diagnostic, got: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn reference_parameter_may_mutate_lexicon_contents() {
  let analyzer = analyze_code(
    r#"
fn add(t as ref of lexicon of text to text) returns nothing
    "a" in t = "b"
    remove "a" from t
end fn

fn use() returns nothing
    var t as lexicon of text to text = {}
    add(ref to t)
    write t.elements
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "reference-parameter content mutation is the lexicon-specific rule: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn reference_parameter_can_be_rebound_to_another_reference() {
  let analyzer = analyze_code(
    r#"
fn reseat(t as ref of lexicon of text to text, other as ref of lexicon of text to text) returns nothing
    t = other
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "rebinding a reference parameter's local reference value is allowed: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn reference_parameter_rejects_owning_value_assignment() {
  let analyzer = analyze_code(
    r#"
fn replace(t as ref of lexicon of text to text) returns nothing
    var other as lexicon of text to text = {}
    t = other
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "Type mismatch in assignment to 't'"),
    "an owning lexicon does not convert to a reference: {:?}",
    analyzer.get_errors()
  );
  assert!(
    has_error_containing(&analyzer, "References do not convert implicitly"),
    "the diagnostic must point at the ref-to/copy-of fix: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn reference_to_enum_with_lexicon_payload_can_replace_via_value_at() {
  let analyzer = analyze_code(
    r#"
enum E
    Has(lexicon of text to i64)
    Empty
end enum

fn replace(e as ref of E) returns nothing
    var empty as E = E.Empty
    value at e = empty
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "a storage reference to an enum allows whole-origin assignment through `value at`: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn readonly_reference_rejects_lexicon_mutation_and_removal() {
  let analyzer = analyze_code(
    r#"
fn f(t as readonly ref of lexicon of text to text) returns nothing
    "a" in t = "b"
    remove "a" from t
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(
      &analyzer,
      "cannot mutate a lexicon through a `readonly` reference"
    ),
    "a readonly reference rejects content mutation: {:?}",
    analyzer.get_errors()
  );
  assert!(
    has_error_containing(
      &analyzer,
      "cannot remove entries from a lexicon through a `readonly` reference"
    ),
    "a readonly reference rejects removal: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn readonly_reference_allows_lexicon_reads_membership_and_traversal() {
  let analyzer = analyze_code(
    r#"
fn count(t as readonly ref of lexicon of text to text) returns u64
    var present as bool = "a" in t exists
    loop over t with k and v
        write k
        write v
    end loop
    when present
        write t.elements
    end when
    return t.elements
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "a readonly reference permits reads, membership, traversal, and `.elements`: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn whole_lexicon_value_at_replacement_is_rejected() {
  let analyzer = analyze_code(
    r#"
fn replace(t as ref of lexicon of text to i64) returns nothing
    var other as lexicon of text to i64 = {}
    value at t = other
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(
      &analyzer,
      "whole-lexicon replacement through a reference (`value at r = other`) is rejected"
    ),
    "whole-lexicon replacement through a reference is rejected: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn global_lexicon_requires_constant_initializer() {
  let analyzer = analyze_code(
    r#"
fn make() returns lexicon of text to text
    return {}
end fn

var g as lexicon of text to text = make()

fn use() returns nothing
    write g.elements
end fn
"#,
  );
  // A function return is not a compile-time constant initialiser for a global.
  assert!(
    !analyzer.is_valid(),
    "global lexicon with a computed initializer must be rejected: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn loop_variables_are_not_in_a_loop_specific_scope() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to text = {}
    loop over t with key and value
        write key
        write value
    end loop
end fn

fn g() returns nothing
    var key as text = "x"
    write key
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "both functions should be valid with their own loop-variable scopes: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn duplicate_loop_variable_name_is_reported() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to text = {}
    var key as text = "x"
    loop over t with key and value
        write key
        write value
    end loop
end fn
"#,
  );
  assert!(
    !analyzer.is_valid(),
    "a loop-variable name already defined must be rejected: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn traversal_keys_and_values_are_ordinary_variables() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to u64 = {"a": 1}
    loop over t with k and v
        write k
        write v
    end loop
    write k
    write v
end fn
"#,
  );
  // Post-loop availability is a definite-initialization question (criterion
  // 30); the variables themselves are ordinary names in the function scope.
  assert!(
    analyzer.is_valid(),
    "traversal variables should remain ordinary variables: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn mutation_receiver_must_be_writable_storage() {
  let analyzer = analyze_code(
    r#"
fn make() returns lexicon of text to text
    var t as lexicon of text to text = {}
    return t
end fn

fn f() returns nothing
    "a" in make() = "b"
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "by-value function-call temporary"),
    "a call result is a temporary, not a writable receiver: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn removal_receiver_must_be_writable_storage() {
  let analyzer = analyze_code(
    r#"
fn make() returns lexicon of text to text
    var t as lexicon of text to text = {}
    return t
end fn

fn f() returns nothing
    remove "a" from make()
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "by-value function-call temporary"),
    "a call result is a temporary, not a writable receiver: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn mutation_receiver_literal_is_rejected_as_a_mutable_lvalue() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    "a" in {"b": 1} = 2
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "lexicon literal is not a mutable receiver"),
    "a literal is a temporary, not a writable receiver: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn removal_receiver_literal_is_rejected_as_a_mutable_lvalue() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    remove "a" from {"b": 1}
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "lexicon literal is not a mutable receiver"),
    "a literal is a temporary, not a writable receiver: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn lexicon_equality_with_unsupported_value_type_is_rejected() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var a as lexicon of text to binary = {}
    var b as lexicon of text to binary = {}
    when a == b
        write "equal"
    end when
end fn
"#,
  );
  assert!(
    has_error_containing(&analyzer, "needs a value type with a defined `==`"),
    "binary has no content `==`, so lexicon comparison with it is a compile-time error: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn lexicon_equality_with_struct_containing_binary_is_rejected() {
  let analyzer = analyze_code(
    r#"
type Blob
    data as binary
end type

fn f() returns nothing
    var a as lexicon of text to Blob = {}
    var b as lexicon of text to Blob = {}
    if a == b
        write "equal"
    end if
end fn
"#,
  );
  assert!(
    has_error_containing(&analyzer, "needs a value type with a defined `==`"),
    "a struct carrying a binary field has no equality: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn lexicon_equality_with_supported_container_value_types_is_accepted() {
  let analyzer = analyze_code(
    r#"
type Holder
    n as i64
    label as text
end type

fn f() returns nothing
    var a as lexicon of text to array of text = {"k": ["x"]}
    var b as lexicon of text to array of text = {"k": ["x"]}
    when a == b
        write "array ok"
    end when
    var c as lexicon of text to Holder = {"k": Holder(1, "x")}
    var d as lexicon of text to Holder = {"k": Holder(1, "x")}
    when c == d
        write "struct ok"
    end when
    var e as lexicon of text to lexicon of text to i64 = {"k": {"n": 1}}
    var g as lexicon of text to lexicon of text to i64 = {"k": {"n": 1}}
    when e == g
        write "nested ok"
    end when
    var h as lexicon of text to text? = {"k": nothing}
    var i as lexicon of text to text? = {"k": nothing}
    when h == i
        write "optional ok"
    end when
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "arrays, structs, nested lexicons, and optionals with equality are accepted: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn lexicon_equality_requires_the_same_lexicon_type() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var a as lexicon of text to i64 = {}
    var b as lexicon of text to text = {}
    if a == b
        write "equal"
    end if
end fn
"#,
  );
  assert!(
    !analyzer.is_valid(),
    "lexicons with different value types must not compare: {:?}",
    analyzer.get_errors()
  );
  assert!(
    has_error_containing(&analyzer, "requires the same lexicon type"),
    "expected the lexicon type-mismatch diagnostic, got: {:?}",
    analyzer.get_errors()
  );
}

// ==================== OPERATOR BOUNDARIES AND TYPE RESTRICTIONS ====================

#[test]
fn lexicon_has_no_operators_besides_equality() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var a as lexicon of text to i64 = {"x": 1}
    var b as lexicon of text to i64 = {"y": 2}
    var sum as i64 = a + b
    var less as bool = a < b
    var neg as i64 = -a
    write sum
    write less
    write neg
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "addition is not defined for a lexicon"),
    "got: {:?}",
    analyzer.get_errors()
  );
  assert!(
    has_error_containing(&analyzer, "less-than is not defined for a lexicon"),
    "got: {:?}",
    analyzer.get_errors()
  );
  assert!(
    has_error_containing(&analyzer, "negation (`-`) is not defined for a lexicon"),
    "got: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn lexicon_is_not_indexable() {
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
    "got: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn lexicon_value_type_rejects_views_and_reference_carriers() {
  let analyzer = analyze_code(
    r#"
var t as lexicon of text to view of text = {}
"#,
  );
  assert!(has_error_containing(
    &analyzer,
    "lexicon value type cannot be a view"
  ));

  let analyzer = analyze_code(
    r#"
type Holder
    borrowed as ref of text
end type

var t as lexicon of text to Holder = {}
"#,
  );
  assert!(has_error_containing(
    &analyzer,
    "lexicon value type cannot be a reference"
  ));
}

#[test]
fn folded_duplicate_keys_are_rejected_at_compile_time() {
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
    "got: {:?}",
    analyzer.get_errors()
  );
}

// ==================== RECEIVER FORMS AND ASSIGNMENT CONTEXT ====================

#[test]
fn array_element_of_lexicon_typed_array_is_a_mutable_receiver() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var xs as array of lexicon of text to i64 = [{"a": 1}]
    "b" in xs[1] = 2
    remove "a" from xs[1]
    write xs[1].elements
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "an indexed element of a lexicon-typed array is a mutable receiver: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn assignment_context_types_an_empty_literal() {
  let analyzer = analyze_code(
    r#"
type Box
    data as lexicon of text to i64
end type

fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    t = {}
    var b as Box = Box({"a": 1})
    b.data = {}
    write "{t.elements}"
    write "{b.data.elements}"
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "assignment context supplies the lexicon type for `{{}}`: {:?}",
    analyzer.get_errors()
  );
}
