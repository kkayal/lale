//! Regression tests for the whole-input parse helper.
//!
//! These guard against the prefix-match hazard documented in
//! `doc/implementation_notes.md`: `LaleParser::parse` succeeds on a *prefix*
//! match, so a bare `assert!(parse(...).is_err())` can pass for the wrong
//! reason. `common::parse_fully` requires the rule to consume the entire input.

use crate::common::parse_fully;
use lale::Rule;

#[test]
fn type_name_rejects_a_partial_match() {
  // `type_name` matches the leading scalar `i32` and stops, so a
  // whole-input parse must fail rather than silently pass.
  let result = parse_fully(Rule::type_name, "i32 junk");
  assert!(result.is_err(), "expected a prefix match to be rejected");
  let err = result.unwrap_err();
  assert!(
    err.contains("matched only a prefix"),
    "unexpected error: {err}"
  );
}

#[test]
fn type_name_accepts_a_full_match() {
  assert!(parse_fully(Rule::type_name, "i32").is_ok());
  assert!(parse_fully(Rule::type_name, "array of i32").is_ok());
  assert!(parse_fully(Rule::type_name, "2D array of f64").is_ok());
}

#[test]
fn vector_type_spellings_were_removed() {
  // `vecN of T` was removed with the array migration (LDP-0003); a
  // rank-N array replaces it, so the old spelling no longer parses as a type.
  // The whole-input rule matters here: a prefix match would accept `vec3` as a
  // user type name and silently ignore `of f64`.
  for src in ["vec2 of f64", "vec3 of f64", "vec4 of u32"] {
    let result = parse_fully(Rule::type_name, src);
    assert!(
      result.is_err(),
      "`{src}` must no longer parse as a whole type"
    );
  }
}

// ==================== REFERENCES (LDP-0012, LDP-0013) ====================

#[test]
fn reference_type_spellings_parse_fully() {
  assert!(parse_fully(Rule::type_name, "ref of array of i32").is_ok());
  assert!(parse_fully(Rule::type_name, "readonly ref of 2D array of f64").is_ok());
  assert!(parse_fully(Rule::type_name, "ref of array of array of i32").is_ok());
  for spelling in [
    "ref of i32",
    "ref of Sample",
    "ref of i32?",
    "ref of lexicon of text to i64",
    "ref of array of i32?",
    "readonly ref of text",
  ] {
    assert!(
      parse_fully(Rule::type_name, spelling).is_ok(),
      "`{spelling}` must parse as a reference type"
    );
  }
}

#[test]
fn ref_to_and_copy_of_expressions_parse_fully() {
  assert!(parse_fully(Rule::expression, "ref to xs").is_ok());
  assert!(parse_fully(Rule::expression, "copy of xs").is_ok());
  assert!(parse_fully(Rule::expression, "ref to m[1]").is_ok());
  assert!(parse_fully(Rule::expression, "copy of rows[1]").is_ok());
}

#[test]
fn safe_and_unsafe_value_at_parse_fully() {
  assert!(parse_fully(Rule::expression, "value at r").is_ok());
  assert!(parse_fully(Rule::expression, "unsafe value at p").is_ok());
  assert!(parse_fully(Rule::value_at_assign, "value at r = 5").is_ok());
  assert!(parse_fully(Rule::value_at_assign, "unsafe value at p = 5").is_ok());
}

#[test]
fn reference_parameter_type_spelling_parses_fully() {
  let code = r#"
fn mutate(xs as ref of array of i32) returns nothing
  move on
end fn
"#;
  assert!(
    parse_fully(Rule::program, code).is_ok(),
    "a reference-typed parameter must parse"
  );
}

#[test]
fn legacy_ref_parameter_modifier_no_longer_parses() {
  assert!(
    parse_fully(Rule::fn_parameter, "ref xs as array of i32").is_err(),
    "the removed `ref` parameter modifier must not parse"
  );
  let code = r#"
fn mutate(ref xs as array of i32) returns nothing
  move on
end fn
"#;
  assert!(
    parse_fully(Rule::program, code).is_err(),
    "a legacy `ref x as T` parameter must be rejected (LDP-0012 #1)"
  );
}

#[test]
fn copy_parameter_annotation_parses_fully() {
  assert!(parse_fully(Rule::fn_parameter, "copy xs as array of i32").is_ok());
  assert!(parse_fully(Rule::fn_parameter, "xs as array of i32").is_ok());
}

#[test]
fn copy_of_type_position_is_not_a_type() {
  assert!(
    parse_fully(Rule::type_name, "copy of i32").is_err(),
    "`copy of T` is not a type (LDP-0012 §3.4)"
  );
  assert!(
    parse_fully(Rule::var_symbol, "var x as copy of i32").is_err(),
    "`copy of T` must not parse in a declaration"
  );
}

#[test]
fn reference_declarations_and_uses_parse_fully() {
  let code = r#"
fn f() returns nothing
  var xs as array of i32 = [1, 2, 3]
  var r as ref of array of i32 = ref to xs
  var c as array of i32 = copy of r
  write r[2]
  write c[2]
end fn
"#;
  assert!(parse_fully(Rule::program, code).is_ok());
}
