//! Grammar and AST tests for the `lexicon` container (LDP-0005).
//!
//! Covers the additive productions of LDP-0005 §4: the lexicon type, the
//! literal, the key-first `in` family (`k in lex`, `k in lex exists`), lexicon
//! assignment, `remove ... from ...`, the traversal loop header, multi-`?`
//! optionals, and the contextual-keyword guarantees (criteria 37, 44, 45).

use lale::ast::builder::build_program;
use lale::ast::definitions::*;
use lale::ast::expr_parser::{build_expression, build_type_name};
use lale::{LaleParser, Rule};
use pest::Parser;
use pest::iterators::Pair;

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

/// Parse `src` as a complete program and build its AST.
fn program(src: &str) -> Program {
  let pairs = match LaleParser::parse(Rule::program, src) {
    Ok(pairs) => pairs,
    Err(e) => panic!("`{src}` should parse, but failed: {e}"),
  };
  match build_program(pairs, "<test>") {
    Ok(program) => program,
    Err(e) => panic!("`{src}` should build an AST, but failed: {e}"),
  }
}

/// Build the AST of a single expression source.
fn expression(src: &str) -> Expr {
  let mut pairs = LaleParser::parse(Rule::expression, src)
    .unwrap_or_else(|e| panic!("`{src}` should parse as an expression: {e}"));
  let pair = pairs.next().expect("expression parse tree");
  assert_eq!(pair.as_str(), src, "expression must consume all input");
  build_expression(pair).unwrap_or_else(|e| panic!("`{src}` should build: {e}"))
}

/// Build the AST of a single type-name source.
fn type_name(src: &str) -> TypeName {
  let mut pairs = LaleParser::parse(Rule::type_name, src)
    .unwrap_or_else(|e| panic!("`{src}` should parse as a type name: {e}"));
  let pair: Pair<Rule> = pairs.next().expect("type-name parse tree");
  assert_eq!(pair.as_str(), src, "type name must consume all input");
  build_type_name(pair).unwrap_or_else(|e| panic!("`{src}` should build: {e}"))
}

// ==================== LEXICON TYPE ====================

#[test]
fn lexicon_type_parses_key_and_value() {
  let ty = type_name("lexicon of text to f64");
  assert!(ty.is_lexicon());
  assert!(!ty.is_array());
  assert!(!ty.is_optional());
  let key = ty.lexicon_key.as_ref().expect("key type");
  let value = ty.lexicon_value.as_ref().expect("value type");
  assert!(matches!(key.base_type, BaseType::Text));
  assert!(matches!(value.base_type, BaseType::F64));
}

#[test]
fn lexicon_value_type_may_be_optional() {
  let ty = type_name("lexicon of text to text?");
  assert!(ty.is_lexicon());
  // The marker binds to the value type, not to the lexicon itself.
  assert!(!ty.is_optional());
  let value = ty.lexicon_value.as_ref().expect("value type");
  assert!(value.is_optional());
  assert_eq!(value.optional_depth, 1);
}

#[test]
fn nested_lexicon_value_type_parses() {
  let ty = type_name("lexicon of text to lexicon of text to i32");
  assert!(ty.is_lexicon());
  let value = ty.lexicon_value.as_ref().expect("value type");
  assert!(value.is_lexicon());
  assert!(matches!(
    value.lexicon_key.as_deref().unwrap().base_type,
    BaseType::Text
  ));
  assert!(matches!(
    value.lexicon_value.as_deref().unwrap().base_type,
    BaseType::I32
  ));
}

#[test]
fn array_of_lexicon_parses() {
  let ty = type_name("array of lexicon of text to text");
  assert!(ty.is_array());
  let element = ty.array_element.as_ref().expect("element type");
  assert!(element.is_lexicon());
}

#[test]
fn lexicon_type_accepts_non_text_key_for_later_diagnostic() {
  // Parsing keeps the offending key type so semantic analysis can name it
  // (criterion 2).
  let ty = type_name("lexicon of u64 to text");
  assert!(matches!(
    ty.lexicon_key.as_deref().unwrap().base_type,
    BaseType::U64
  ));
}

#[test]
fn multi_optional_marker_parses() {
  let ty = type_name("text??");
  assert_eq!(ty.optional_depth, 2);
  let single = type_name("text?");
  assert_eq!(single.optional_depth, 1);
}

#[test]
fn lexicon_type_with_unit_annotation_in_declaration() {
  let program = program("var zoneTemps as lexicon of text to f64 in <K> = {}");
  match &program.statements[0] {
    Stmt::VarDef(def) => {
      assert!(
        def
          .type_annotation
          .as_ref()
          .expect("annotation")
          .is_lexicon()
      );
      assert_eq!(def.unit.as_ref().expect("unit").raw, "<K>");
    }
    other => panic!("expected a var definition, got {other:?}"),
  }
}

#[test]
fn ref_of_lexicon_parses_for_semantic_rejection() {
  let ty = type_name("ref of lexicon of text to text");
  assert!(ty.is_lexicon());
  assert!(ty.is_reference());
}

// ==================== LEXICON LITERAL ====================

#[test]
fn var_initializer_lexicon_literal_may_start_on_next_line() {
  assert!(parses_fully(
    Rule::program,
    r#"var abbreviations as lexicon of text to text =
{
    "IETF": "Internet Engineering Task Force",
    "QoS": "Quality of Service",
    "RTFM": "Read the field manual",
}
"#
  ));
}

#[test]
fn lexicon_literal_forms_parse() {
  assert!(parses_fully(Rule::expression, "{}"));
  assert!(parses_fully(Rule::expression, "{ \"a\": \"b\" }"));
  assert!(parses_fully(Rule::expression, "{ \"a\": \"b\", }"));
  assert!(parses_fully(
    Rule::expression,
    "{\n    \"zone 1\": 21.5,\n    \"zone 2\": 22.9,\n}"
  ));
}

#[test]
fn lexicon_literal_builds_entries() {
  let expr = expression("{ \"a\": 1, \"b\": 2, }");
  match expr {
    Expr::LexiconLiteral(lit) => {
      assert_eq!(lit.entries.len(), 2);
      assert!(matches!(lit.entries[0].key, Expr::StringLiteral(_)));
      assert!(matches!(lit.entries[1].value, Expr::IntLiteral(_)));
    }
    other => panic!("expected a lexicon literal, got {other:?}"),
  }
}

#[test]
fn empty_lexicon_literal_builds() {
  match expression("{}") {
    Expr::LexiconLiteral(lit) => assert!(lit.entries.is_empty()),
    other => panic!("expected an empty lexicon literal, got {other:?}"),
  }
}

#[test]
fn lexicon_literal_requires_key_and_value() {
  assert!(!parses_fully(Rule::expression, "{ \"a\" }"));
  assert!(!parses_fully(Rule::expression, "{ \"a\": }"));
  assert!(!parses_fully(Rule::expression, "{ : \"b\" }"));
}

// ==================== KEY-IN EXPRESSION ====================

#[test]
fn key_in_read_parses() {
  let expr = expression("k in lex");
  match expr {
    Expr::KeyIn(key_in) => {
      assert!(matches!(*key_in.key, Expr::Identifier(_)));
      assert!(matches!(*key_in.container, Expr::Identifier(_)));
    }
    other => panic!("expected a key-in expression, got {other:?}"),
  }
}

#[test]
fn quoted_and_computed_keys_parse() {
  assert!(matches!(expression("\"color\" in lex"), Expr::KeyIn(_)));
  assert!(matches!(
    expression("(prefix ~ \"lor\") in lex"),
    Expr::KeyIn(_)
  ));
}

#[test]
fn unparenthesised_computed_key_is_a_parse_error() {
  // Criterion 43: `prefix ~ "lor" in lex` must not parse.
  assert!(!parses_fully(Rule::expression, "prefix ~ \"lor\" in lex"));
  assert!(!parses_fully(
    Rule::program,
    "var prefix as text = \"co\"\nvar lex as lexicon of text to text = {}\nvar x as text? = prefix ~ \"lor\" in lex"
  ));
}

#[test]
fn exists_suffix_attaches_to_key_in() {
  let expr = expression("k in lex exists");
  match expr {
    Expr::Exists(inner) => assert!(matches!(*inner, Expr::KeyIn(_))),
    other => panic!("expected an exists expression, got {other:?}"),
  }
}

#[test]
fn value_of_groups_key_in_as_its_operand() {
  let expr = expression("value of k in lex");
  match expr {
    Expr::Unary(unary) => {
      assert!(matches!(unary.operator, UnaryOp::ValueOf));
      assert!(matches!(*unary.operand, Expr::KeyIn(_)));
    }
    other => panic!("expected `value of (k in lex)`, got {other:?}"),
  }
}

#[test]
fn key_in_requires_surrounding_space() {
  // Criterion 44: `kin lex` / `k inlex` are identifiers, not the operator.
  assert!(!parses_fully(Rule::expression, "kin lex"));
  assert!(!parses_fully(Rule::expression, "k inlex"));
  assert!(matches!(expression("kin"), Expr::Identifier(_)));
  assert!(matches!(expression("inlex"), Expr::Identifier(_)));
}

#[test]
fn key_in_supports_postfix_operands() {
  // The container may carry its own postfix chain.
  match expression("k in arr[1]") {
    Expr::KeyIn(key_in) => assert!(matches!(*key_in.container, Expr::ArrayIndex(_))),
    other => panic!("expected key-in with an indexed container, got {other:?}"),
  }
  // `exists` is not part of a key-in operand chain: it attaches outside.
  match expression("k in lex exists") {
    Expr::Exists(inner) => assert!(matches!(*inner, Expr::KeyIn(_))),
    other => panic!("expected outer exists, got {other:?}"),
  }
}

// ==================== STATEMENTS ====================

#[test]
fn lexicon_assign_statement_builds() {
  let program = program("k in lex = \"green\"");
  match &program.statements[0] {
    Stmt::LexiconAssign(assign) => {
      assert!(matches!(assign.key, Expr::Identifier(_)));
      assert!(matches!(assign.container, Expr::Identifier(_)));
      assert!(matches!(assign.value, Expr::StringLiteral(_)));
    }
    other => panic!("expected a lexicon assignment, got {other:?}"),
  }
}

#[test]
fn compound_receiver_lexicon_assign_builds() {
  let program = program("k in arr[1] = \"green\"");
  match &program.statements[0] {
    Stmt::LexiconAssign(assign) => {
      assert!(matches!(assign.container, Expr::ArrayIndex(_)));
    }
    other => panic!("expected a lexicon assignment, got {other:?}"),
  }
}

#[test]
fn remove_statement_builds() {
  let program = program("remove k from lex");
  match &program.statements[0] {
    Stmt::LexiconRemove(remove) => {
      assert!(matches!(remove.key, Expr::Identifier(_)));
      assert!(matches!(remove.container, Expr::Identifier(_)));
    }
    other => panic!("expected a lexicon removal, got {other:?}"),
  }
}

#[test]
fn remove_stays_usable_as_identifier_and_call() {
  // `remove` as a variable assignment.
  let parsed = program("remove = 5");
  assert!(matches!(&parsed.statements[0], Stmt::Assign(_)));

  // `remove(...)` is a function call, not the removal statement.
  let parsed = program("remove(items)");
  assert!(matches!(&parsed.statements[0], Stmt::FnCall(_)));

  // `remove` as a declaration name.
  let parsed = program("var remove as i32 = 1");
  assert!(matches!(&parsed.statements[0], Stmt::VarDef(_)));
}

// ==================== TRAVERSAL LOOP ====================

#[test]
fn traversal_loop_builds() {
  let program = program("loop over abbrev with key and meaning\n    write key\nend loop");
  match &program.statements[0] {
    Stmt::Loop(loop_stmt) => {
      let traversal = loop_stmt.traversal.as_ref().expect("traversal header");
      assert_eq!(traversal.key_var.node, "key");
      assert_eq!(traversal.value_var.node, "meaning");
      assert!(matches!(traversal.container, Expr::Identifier(_)));
      assert!(loop_stmt.range.is_none());
      assert_eq!(loop_stmt.body.len(), 1);
    }
    other => panic!("expected a loop statement, got {other:?}"),
  }
}

#[test]
fn regular_and_conditional_loops_still_parse() {
  assert!(parses_fully(Rule::program, "loop\n    write 1\nend loop"));
  assert!(parses_fully(
    Rule::program,
    "loop var i as i32 from 1 to 3\n    write i\nend loop"
  ));
  assert!(parses_fully(
    Rule::program,
    "loop when true\n    write 1\nend loop"
  ));
}

#[test]
fn traversal_header_requires_two_variables() {
  assert!(!parses_fully(
    Rule::program,
    "loop over abbrev with key\n    write key\nend loop"
  ));
  assert!(!parses_fully(
    Rule::program,
    "loop over abbrev with key and val and extra\n    write key\nend loop"
  ));
  assert!(!parses_fully(
    Rule::program,
    "loop over abbrev\n    write 1\nend loop"
  ));
}

// ==================== CONTEXTUAL WORDS ====================

#[test]
fn contextual_words_remain_identifiers() {
  for name in [
    "lexicon", "exists", "remove", "over", "with", "and", "from", "in", "to",
  ] {
    let src = format!("var {name} as i32 = 1");
    assert!(
      parses_fully(Rule::program, &src),
      "`{name}` must remain usable as an identifier"
    );
  }
  // `lexicon` followed by `of ... to ...` is a type, but as a variable name it
  // is an ordinary identifier.
  let program = program("var lexicon as text = \"x\"");
  assert!(matches!(&program.statements[0], Stmt::VarDef(_)));
}

#[test]
fn lexicon_keyword_is_contextual_in_expressions() {
  // A variable named `lexicon` is not a type constructor outside type position.
  assert!(matches!(expression("lexicon"), Expr::Identifier(_)));
  assert!(matches!(expression("lexicon in lex"), Expr::KeyIn(_)));
}

#[test]
fn lex_dot_quoted_key_is_a_parse_error() {
  // Criterion 15/41: a lexicon is not a struct; `lex."name"` is not syntax.
  assert!(!parses_fully(Rule::expression, "lex.\"name\""));
}

#[test]
fn exists_and_from_require_word_boundaries() {
  // `exists` is a suffix only after a complete operand: `lexexists` is one
  // identifier (criterion 44).
  match expression("k in lexexists") {
    Expr::KeyIn(key_in) => match *key_in.container {
      Expr::Identifier(id) => assert_eq!(id.name(), "lexexists"),
      other => panic!("expected identifier container, got {other:?}"),
    },
    other => panic!("expected a key-in read, got {other:?}"),
  }
  // `from` is only the removal `from`, never a prefix of an identifier.
  assert!(!parses_fully(Rule::program, "remove k fromlex"));
  assert!(matches!(expression("fromlex"), Expr::Identifier(_)));
}

#[test]
fn traversal_variables_reject_annotations() {
  assert!(!parses_fully(
    Rule::program,
    "loop over t with k as i64 and v\n    write k\nend loop"
  ));
  assert!(!parses_fully(
    Rule::program,
    "loop over t with k and v as text\n    write k\nend loop"
  ));
}

#[test]
fn count_and_capacity_operators_are_rejected() {
  // Criterion 15/41: lexicons expose only the `.elements` property; the old
  // `count of` / `capacity of` query forms are not grammar.
  assert!(!parses_fully(Rule::expression, "count of t"));
  assert!(!parses_fully(Rule::expression, "capacity of t"));
}
