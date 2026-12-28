//! Grammar and AST tests for function types and indirect `call` (T-023).

use lale::ast::{
  BaseType, Expr, IdentifierExpr, ReturnTypeKind, Stmt, TypeName, builder::build_program,
  expr_parser::build_type_name,
};
use lale::{LaleParser, Rule};
use pest::Parser;

fn parses_fully(rule: Rule, src: &str) -> bool {
  match LaleParser::parse(rule, src) {
    Ok(mut pairs) => pairs
      .next()
      .map(|pair| pair.as_str() == src)
      .unwrap_or(false),
    Err(_) => false,
  }
}

fn build_type(src: &str) -> TypeName {
  let mut pairs = LaleParser::parse(Rule::type_name, src)
    .unwrap_or_else(|e| panic!("`{src}` should parse as a type, but failed: {e}"));
  let pair = pairs
    .next()
    .expect("type_name parse should produce a top-level pair");
  build_type_name(pair)
    .unwrap_or_else(|e| panic!("`{src}` should build a TypeName, but failed: {e}"))
}

fn parse_program(src: &str) -> lale::ast::Program {
  let pairs = LaleParser::parse(Rule::program, src)
    .unwrap_or_else(|e| panic!("`{src}` should parse as a program, but failed: {e}"));
  build_program(pairs, "test.lale")
    .unwrap_or_else(|e| panic!("`{src}` should build a Program, but failed: {e:?}"))
}

fn identifier_name(expr: &Expr) -> Option<&str> {
  match expr {
    Expr::Identifier(id) => Some(id.name()),
    Expr::Grouped(inner) => identifier_name(inner),
    _ => None,
  }
}

#[test]
fn function_type_parses_parameters_and_return() {
  let ty = build_type("fn (i32, i32) returns i32");
  assert!(ty.is_function());
  assert!(matches!(ty.base_type, BaseType::Function));
  let signature = ty
    .function_signature
    .as_deref()
    .expect("function type must carry a signature");
  assert_eq!(signature.parameters.len(), 2);
  assert!(matches!(
    signature.parameters[0].type_name.base_type,
    BaseType::I32
  ));
  assert!(matches!(
    signature.parameters[1].type_name.base_type,
    BaseType::I32
  ));
  assert!(signature.parameters[0].unit.is_none());
  match &signature.return_type.kind {
    ReturnTypeKind::Type(ret) => assert!(matches!(ret.base_type, BaseType::I32)),
    ReturnTypeKind::Nothing => panic!("expected a value return type"),
  }
  assert!(signature.return_unit.is_none());
}

#[test]
fn function_type_parses_units_on_parameters_and_return() {
  let ty = build_type("fn (f64 in <m>, f64 in <s>) returns f64 in <m/s>");
  let signature = ty
    .function_signature
    .as_deref()
    .expect("function type must carry a signature");
  assert_eq!(
    signature.parameters[0]
      .unit
      .as_ref()
      .map(|u| u.raw.as_str()),
    Some("<m>")
  );
  assert_eq!(
    signature.parameters[1]
      .unit
      .as_ref()
      .map(|u| u.raw.as_str()),
    Some("<s>")
  );
  assert_eq!(
    signature.return_unit.as_ref().map(|u| u.raw.as_str()),
    Some("<m/s>")
  );
}

#[test]
fn function_type_allows_empty_parameters_and_nothing_return() {
  assert!(parses_fully(Rule::type_name, "fn () returns nothing"));
  let ty = build_type("fn () returns nothing");
  let signature = ty
    .function_signature
    .as_deref()
    .expect("function type must carry a signature");
  assert!(signature.parameters.is_empty());
  assert!(matches!(
    signature.return_type.kind,
    ReturnTypeKind::Nothing
  ));
  assert!(signature.return_unit.is_none());
}

#[test]
fn function_type_nests_as_a_parameter_type() {
  let ty = build_type("fn (fn (i32) returns i32, i32) returns i32");
  let signature = ty
    .function_signature
    .as_deref()
    .expect("function type must carry a signature");
  assert_eq!(signature.parameters.len(), 2);
  assert!(signature.parameters[0].type_name.is_function());
  let inner = signature.parameters[0]
    .type_name
    .function_signature
    .as_deref()
    .expect("inner function type");
  assert_eq!(inner.parameters.len(), 1);
  assert!(matches!(
    inner.parameters[0].type_name.base_type,
    BaseType::I32
  ));
}

#[test]
fn function_type_is_valid_as_an_array_element() {
  let ty = build_type("array of fn (i32) returns i32");
  assert!(ty.is_array());
  let element = ty.array_element.as_deref().expect("array element");
  assert!(element.is_function());
}

#[test]
fn malformed_function_types_are_rejected() {
  assert!(!parses_fully(Rule::type_name, "fn (i32 returns i32"));
  assert!(!parses_fully(Rule::type_name, "fn (i32) returns"));
  assert!(!parses_fully(Rule::type_name, "fn i32 returns i32"));
}

#[test]
fn indirect_call_parses_in_expression_and_statement_position() {
  let program = parse_program(
    "fn cb(x as i32) returns i32\n    return x\nend fn\nvar r as i32 = call cb(1)\ncall cb(2)\n",
  );

  let var_def = match &program.statements[1] {
    Stmt::VarDef(def) => def,
    other => panic!("expected VarDef, got {other:?}"),
  };
  let value = var_def.value.as_ref().expect("initializer");
  let Expr::IndirectCall(call) = value else {
    panic!("expected IndirectCall expression, got {value:?}");
  };
  assert_eq!(identifier_name(&call.target), Some("cb"));
  assert_eq!(call.arguments.len(), 1);

  match &program.statements[2] {
    Stmt::IndirectCall(call) => {
      assert_eq!(identifier_name(&call.target), Some("cb"));
      assert_eq!(call.arguments.len(), 1);
    }
    other => panic!("expected IndirectCall statement, got {other:?}"),
  }
}

#[test]
fn indirect_call_target_accepts_member_and_index_chains() {
  let member_program = parse_program(
    "type Ops\n    op as fn (i32) returns i32\nend type\nvar o as Ops = Ops(pointer to f)\nvar r as i32 = call o.op(1)\n",
  );
  let var_def = match &member_program.statements[2] {
    Stmt::VarDef(def) => def,
    other => panic!("expected VarDef, got {other:?}"),
  };
  match var_def.value.as_ref().expect("initializer") {
    Expr::IndirectCall(call) => {
      let Expr::MemberAccess(access) = call.target.as_ref() else {
        panic!("expected member target, got {:?}", call.target);
      };
      assert_eq!(access.member.node, "op");
    }
    other => panic!("expected IndirectCall, got {other:?}"),
  }

  let index_program = parse_program("var r as i32 = call table[1](2)\n");
  let var_def = match &index_program.statements[0] {
    Stmt::VarDef(def) => def,
    other => panic!("expected VarDef, got {other:?}"),
  };
  match var_def.value.as_ref().expect("initializer") {
    Expr::IndirectCall(call) => {
      assert!(matches!(call.target.as_ref(), Expr::ArrayIndex(_)));
    }
    other => panic!("expected IndirectCall, got {other:?}"),
  }
}

#[test]
fn indirect_call_target_can_be_parenthesized() {
  let program = parse_program("var r as i32 = call (get_cb())(1)\n");
  let var_def = match &program.statements[0] {
    Stmt::VarDef(def) => def,
    other => panic!("expected VarDef, got {other:?}"),
  };
  match var_def.value.as_ref().expect("initializer") {
    Expr::IndirectCall(call) => {
      let Expr::FnCallExpr(fn_call) = call.target.as_ref() else {
        panic!(
          "expected parenthesized FnCallExpr target, got {:?}",
          call.target
        );
      };
      assert_eq!(fn_call.target.node.join("."), "get_cb");
    }
    other => panic!("expected IndirectCall, got {other:?}"),
  }
}

#[test]
fn plain_identifier_named_call_still_parses_as_identifier() {
  // `call` is contextual: without a following target and `(`, it stays an
  // ordinary identifier.
  let program = parse_program("var call as i32 = 1\nvar x as i32 = call\n");
  let var_def = match &program.statements[1] {
    Stmt::VarDef(def) => def,
    other => panic!("expected VarDef, got {other:?}"),
  };
  match var_def.value.as_ref().expect("initializer") {
    Expr::Identifier(IdentifierExpr { path, .. }) => assert_eq!(path, &vec!["call".to_string()]),
    other => panic!("expected Identifier, got {other:?}"),
  }
}
