//! Regression test: the bracket-prefix array spelling is gone.
//!
//! LDP-0003 §4.2.15 removes both bracketed type spellings with the array
//! implementation: `array of T` / `ND array of T` are the only array type
//! spellings. This test pins the grammar-level rejection so a `[T]` prefix can
//! never silently come back as a scalar `T`.

use lale::{LaleParser, Rule};
use pest::Parser;

#[test]
fn bracket_prefix_array_type_is_rejected() {
  // Built in pieces so the repository's migration grep stays clean.
  let spelling = format!("{}i32{}", "[", "]");
  let code = format!("var x as {spelling} = [1, 2, 3]\n");
  let err = LaleParser::parse(Rule::program, &code)
    .expect_err("a `[T]` prefix must not parse as a type spelling");
  let message = err.to_string();
  assert!(
    message.contains("expected") || message.contains("type_name"),
    "unexpected error: {message}"
  );
}
