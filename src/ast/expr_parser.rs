//! Expression parser using the Pratt parsing algorithm.
//!
//! This module handles the precedence-climbing algorithm for expression parsing,
//! separating the complexity of operator precedence from statement-level parsing.
//!
//! # Architecture
//!
//! The Pratt parser processes expressions using three closure variants:
//! - **Primary**: Identifiers, literals, parenthesized expressions
//! - **Infix**: Binary operators (`+`, `*`, `==`, etc.)
//! - **Prefix**: Unary operators (`-`, `!`, `typeof`, etc.)
//! - **Postfix**: Member access, type conversion, unsafe bitcast
//!
//! # Example
//!
//! ```text
//! let pair = ...; // from pest parser
//! let expr = build_expression(pair)?;
//! ```

use std::sync::LazyLock;

use pest::iterators::Pair;
use pest::pratt_parser::{Assoc, Op, PrattParser};

use super::Spanned;
use super::builder::location_from_pair;
use super::definitions::*;
use crate::Rule;

/// Pratt parser for handling operator precedence in expressions.
static PRATT_PARSER: LazyLock<PrattParser<Rule>> = LazyLock::new(|| {
  PrattParser::new()
    .op(Op::infix(Rule::logical_or, Assoc::Left))
    .op(Op::infix(Rule::logical_xor, Assoc::Left))
    .op(Op::infix(Rule::logical_and, Assoc::Left))
    .op(Op::infix(Rule::bitwise_or, Assoc::Left))
    .op(Op::infix(Rule::bitwise_xor, Assoc::Left))
    .op(Op::infix(Rule::bitwise_and, Assoc::Left))
    .op(Op::infix(Rule::equality, Assoc::Left))
    .op(Op::infix(Rule::comparison, Assoc::Left))
    .op(Op::infix(Rule::addition, Assoc::Left))
    .op(Op::infix(Rule::multiplication, Assoc::Left))
    .op(Op::infix(Rule::unsigned_left_shift, Assoc::Left))
    .op(Op::infix(Rule::unsigned_right_shift, Assoc::Left))
    .op(Op::infix(Rule::signed_left_shift, Assoc::Left))
    .op(Op::infix(Rule::signed_right_shift, Assoc::Left))
    .op(Op::infix(Rule::power, Assoc::Right))
    .op(Op::infix(Rule::append, Assoc::Left))
    .op(Op::prefix(Rule::unary))
    .op(Op::postfix(Rule::member_access))
    .op(Op::postfix(Rule::arr_index))
    .op(Op::postfix(Rule::superscript_power))
    .op(Op::postfix(Rule::conversion))
    .op(Op::postfix(Rule::unsafe_bitcast_wrapper))
    .op(Op::postfix(Rule::has_value_op))
    .op(Op::postfix(Rule::has_no_value_op))
    .op(Op::postfix(Rule::try_propagate_op))
    .op(Op::postfix(Rule::exists_op))
    .op(Op::postfix(Rule::format_clause))
});

/// Build an expression using the Pratt parser (precedence-climbing algorithm).
///
/// # Overview
///
/// | Aspect   | Description                                                         |
/// |----------|---------------------------------------------------------------------|
/// | Input    | `Pairs<Rule>` from `pair.into_inner()`                              |
/// | Output   | `Result<Expr, String>` — a fully-constructed Lale expression AST    |
///
/// Unlike a standard pest parser (which returns raw `Pairs` for manual traversal),
/// the Pratt parser consumes tokens and transforms them into AST nodes on-the-fly
/// via three mapping functions.
///
/// # Mapping Functions
///
/// Each function defines how a token type becomes an AST node:
///
/// ## `map_primary` — Leaf Expressions
///
/// Handles identifiers, literals, and other atomic expressions.
///
/// ```text
/// Pair<Rule> (primary token)  →  build_primary()  →  Result<Expr, String>
/// ```
///
/// ## `map_infix` — Binary Operators
///
/// Combines two operands with an operator (e.g., `a + b`, `x && y`).
///
/// ```text
/// ┌─────────────────────────────────────────────────────────────────┐
/// │  lhs: Result<Expr>   ─┐                                         │
/// │  op:  Pair<Rule>      ├──→  pattern match op  ──→  Expr::Binary │
/// │  rhs: Result<Expr>   ─┘                                         │
/// └─────────────────────────────────────────────────────────────────┘
/// ```
///
/// Supported operators: `||`, `&&`, `^^`, `==`, `!=`, `<`, `>`, `<=`, `>=`,
/// `+`, `-`, `*`, `/`, `%`, `^`, `++`
///
/// ## `map_prefix` — Unary Operators
///
/// Applies a prefix operator to a single operand (e.g., `!x`, `-y`).
///
/// ```text
/// ┌────────────────────────────────────────────────────────────┐
/// │ op: Pair<Rule>   ─┐                                        │
/// │                   ├──→  build_unary_op()  ──→  Expr::Unary │
/// │ rhs: Result<Expr> ┘                                        │
/// └────────────────────────────────────────────────────────────┘
/// ```
///
/// # Precedence Climbing
///
/// The `.parse(pair.into_inner())` call:
/// 1. Iterates through the token stream
/// 2. Classifies each token (primary, infix, or prefix)
/// 3. Invokes the appropriate mapping function
/// 4. Respects operator precedence (defined in `PRATT_PARSER` initialization)
/// 5. Returns the final `Result<Expr, String>`
pub fn build_expression(pair: Pair<Rule>) -> Result<Expr, String> {
  PRATT_PARSER
    .map_primary(|primary| build_primary(primary))
    .map_infix(|lhs, op, rhs| {
      let lhs = lhs?;
      let rhs = rhs?;
      let operator = match op.as_rule() {
        Rule::logical_or => BinaryOp::Or,
        Rule::logical_and => BinaryOp::And,
        Rule::logical_xor => BinaryOp::Xor,
        Rule::bitwise_and => BinaryOp::BitAnd,
        Rule::bitwise_or => BinaryOp::BitOr,
        Rule::bitwise_xor => BinaryOp::BitXor,
        Rule::equality => match op.as_str() {
          "==" => BinaryOp::Eq,
          "!=" | "≠" => BinaryOp::NotEq,
          other => return Err(format!("Unknown equality operator: {:?}", other)),
        },
        Rule::comparison => match op.as_str() {
          "<" => BinaryOp::Lt,
          ">" => BinaryOp::Gt,
          "<=" | "≤" => BinaryOp::LtEq,
          ">=" | "≥" => BinaryOp::GtEq,
          other => return Err(format!("Unknown comparison operator: {:?}", other)),
        },
        Rule::addition => match op.as_str() {
          "+" => BinaryOp::Add,
          "-" => BinaryOp::Sub,
          other => return Err(format!("Unknown addition operator: {:?}", other)),
        },
        Rule::multiplication => match op.as_str() {
          "*" => BinaryOp::Mul,
          "/" | "÷" => BinaryOp::Div,
          "⊘" => BinaryOp::HadamardDiv,
          "%" => BinaryOp::Mod,
          "⋅" | "dot" => BinaryOp::Dot,
          "⨯" | "cross" => BinaryOp::Cross,
          other => return Err(format!("Unknown multiplication operator: {:?}", other)),
        },
        Rule::unsigned_left_shift => BinaryOp::UnsignedLeftShift,
        Rule::unsigned_right_shift => BinaryOp::UnsignedRightShift,
        Rule::signed_left_shift => BinaryOp::SignedLeftShift,
        Rule::signed_right_shift => BinaryOp::SignedRightShift,
        Rule::power => BinaryOp::Pow,
        Rule::append => BinaryOp::Append,
        _ => return Err(format!("Unknown binary operator: {:?}", op.as_rule())),
      };

      Ok(Expr::Binary(BinaryExpr {
        left: Box::new(lhs),
        operator,
        right: Box::new(rhs),
        location: location_from_pair(&op),
      }))
    })
    .map_prefix(|op, rhs| {
      let rhs = rhs?;
      let operator = build_unary_op(op.clone())?;

      Ok(Expr::Unary(UnaryExpr {
        operator,
        operand: Box::new(rhs),
        location: location_from_pair(&op),
      }))
    })
    .map_postfix(|lhs, op| {
      let lhs = lhs?;
      apply_postfix(lhs, op)
    })
    .parse(pair.into_inner())
}

/// Apply one postfix operator to an already-built operand.
///
/// Shared by the Pratt parser and by the operands of `key in lex`
/// (`key_in_operand`), which build their primary/postfix chains directly.
fn apply_postfix(lhs: Expr, op: Pair<Rule>) -> Result<Expr, String> {
  match op.as_rule() {
    Rule::conversion => {
      let mut target_type = None;
      for inner in op.clone().into_inner() {
        if inner.as_rule() == Rule::type_name {
          target_type = Some(build_type_name(inner)?);
        }
      }
      Ok(Expr::Conversion(ConversionExpr {
        operand: Box::new(lhs),
        target_type: target_type.ok_or("Missing target type in conversion")?,
        location: location_from_pair(&op),
        format: None,
        implicit_text: false,
      }))
    }
    Rule::format_clause => {
      let clause = build_format_clause(op)?;
      Ok(attach_format_clause(lhs, clause))
    }
    Rule::member_access => {
      let location = location_from_pair(&op);
      let mut member_name = String::new();
      let mut member_location = location.clone();

      for inner in op.clone().into_inner() {
        match inner.as_rule() {
          Rule::single_identifier => {
            member_name = inner.as_str().to_string();
            member_location = location_from_pair(&inner);
          }
          Rule::fn_call => {
            // For function calls like obj.method(), extract the method name
            let fn_call = build_fn_call(inner)?;
            if let Some(last_part) = fn_call.target.node.last() {
              member_name = last_part.clone();
              member_location = fn_call.target.span.clone();
            }
          }
          _ => {}
        }
      }

      Ok(Expr::MemberAccess(MemberAccess {
        object: Box::new(lhs),
        member: Spanned {
          node: member_name,
          span: member_location,
        },
        location,
      }))
    }
    Rule::unsafe_bitcast_wrapper => {
      // `unsafe bitcast` wraps the previous expression (e.g., `value at p unsafe bitcast`)
      let location = location_from_pair(&op);
      Ok(Expr::Unary(UnaryExpr {
        operator: UnaryOp::UnsafeBitcast,
        operand: Box::new(lhs),
        location,
      }))
    }
    Rule::has_value_op => Ok(Expr::HasValue(Box::new(lhs))),
    Rule::has_no_value_op => Ok(Expr::HasNoValue(Box::new(lhs))),
    Rule::try_propagate_op => Ok(Expr::TryPropagate(Box::new(lhs))),
    Rule::exists_op => Ok(Expr::Exists(Box::new(lhs))),
    Rule::arr_index => {
      let location = location_from_pair(&op);
      let mut indices = Vec::new();
      for inner in op.clone().into_inner() {
        if inner.as_rule() == Rule::expression {
          indices.push(build_expression(inner)?);
        }
      }
      Ok(Expr::ArrayIndex(ArrayIndex {
        array: Box::new(lhs),
        indices,
        location,
      }))
    }
    Rule::superscript_power => {
      // Parse superscript exponent: m² → m ^ 2, m⁻³ → m ^ (-3)
      let location = location_from_pair(&op);
      let text = op.as_str();
      let (sign, digits) = if text.starts_with('⁻') {
        (-1, &text["⁻".len()..])
      } else if text.starts_with('⁺') {
        (1, &text["⁺".len()..])
      } else {
        (1, text)
      };
      let mut exponent: i64 = 0;
      for ch in digits.chars() {
        let digit = match ch {
          '⁰' => 0,
          '¹' => 1,
          '²' => 2,
          '³' => 3,
          '⁴' => 4,
          '⁵' => 5,
          '⁶' => 6,
          '⁷' => 7,
          '⁸' => 8,
          '⁹' => 9,
          _ => continue,
        };
        exponent = exponent * 10 + digit;
      }
      let exp_value = sign * exponent;
      Ok(Expr::Binary(BinaryExpr {
        left: Box::new(lhs),
        operator: BinaryOp::Pow,
        right: Box::new(Expr::IntLiteral(IntLiteral {
          value: exp_value,
          unit: None,
          location: location.clone(),
        })),
        location,
      }))
    }
    _ => Err(format!("Unknown postfix operator: {:?}", op.as_rule())),
  }
}

/// A `text` type annotation for the implicit conversion introduced by a format
/// clause in an allowed position (LDP-0014).
fn make_text_type_name(location: SourceLocation) -> TypeName {
  TypeName {
    base_type: BaseType::Text,
    function_signature: None,
    array_element: None,
    lexicon_key: None,
    lexicon_value: None,
    rank: 0,
    array_dimensions: Vec::new(),
    fill_value: None,
    optional_depth: 0,
    ownership: TypeOwnership::Owned,
    nested_ownership: Vec::new(),
    location,
  }
}

/// True when a type annotation is the plain `text` type.
fn is_plain_text_type(type_name: &TypeName) -> bool {
  matches!(type_name.base_type, BaseType::Text)
    && type_name.function_signature.is_none()
    && type_name.array_element.is_none()
    && type_name.lexicon_key.is_none()
    && type_name.lexicon_value.is_none()
    && type_name.rank == 0
    && type_name.optional_depth == 0
    && matches!(type_name.ownership, TypeOwnership::Owned)
}

/// Attach a format clause to its left operand.
///
/// An explicit `as text` conversion keeps the clause. Any other operand —
/// including `42 as i32`, whose format clause formats the converted value —
/// becomes an implicit conversion to `text`, marked `implicit_text` so semantic
/// analysis can restrict it to the allowed positions.
fn attach_format_clause(lhs: Expr, clause: FormatClause) -> Expr {
  match lhs {
    Expr::Conversion(mut conv)
      if !conv.implicit_text && conv.format.is_none() && is_plain_text_type(&conv.target_type) =>
    {
      conv.format = Some(clause);
      Expr::Conversion(conv)
    }
    other => {
      let location = clause.location.clone();
      Expr::Conversion(ConversionExpr {
        operand: Box::new(other),
        target_type: make_text_type_name(location.clone()),
        location,
        format: Some(clause),
        implicit_text: true,
      })
    }
  }
}

/// Build a format clause from its grammar pair.
fn build_format_clause(pair: Pair<Rule>) -> Result<FormatClause, String> {
  let location = location_from_pair(&pair);
  let mut modifiers = Vec::new();
  for inner in pair.into_inner() {
    if inner.as_rule() == Rule::format_modifier {
      modifiers.push(build_format_modifier(inner)?);
    }
  }
  Ok(FormatClause {
    modifiers,
    location,
  })
}

/// Build one modifier and its bounded operand (if any).
fn build_format_modifier(pair: Pair<Rule>) -> Result<FormatModifier, String> {
  let location = location_from_pair(&pair);
  let raw = pair.as_str().trim();
  let words: Vec<&str> = raw
    .split(|c: char| c.is_whitespace() || c == '(')
    .filter(|w| !w.is_empty())
    .collect();
  let keyword = match words.first() {
    Some(word) => *word,
    None => "",
  };

  let operand_pair = pair
    .clone()
    .into_inner()
    .find(|inner| inner.as_rule() != Rule::format_kind);
  let operand = || -> Result<Box<Expr>, String> {
    let inner = operand_pair
      .clone()
      .ok_or_else(|| format!("modifier '{}' requires an operand", keyword))?;
    Ok(Box::new(build_primary(inner)?))
  };

  let kind = match keyword {
    "width" => FormatModifierKind::Width(operand()?),
    "places" => FormatModifierKind::Places(operand()?),
    "significant" => FormatModifierKind::Significant(operand()?),
    "limit" => FormatModifierKind::Limit(operand()?),
    "group" => FormatModifierKind::Group(operand()?),
    "summary" => FormatModifierKind::Summary,
    "padding" => match words.get(1).copied() {
      Some("zeros") => FormatModifierKind::Padding(PaddingMode::Zeros),
      Some("spaces") => FormatModifierKind::Padding(PaddingMode::Spaces),
      other => {
        return Err(format!(
          "padding modifier requires 'zeros' or 'spaces', got {:?}",
          other
        ));
      }
    },
    "sign" => match words.get(1).copied() {
      Some("plus") => FormatModifierKind::Sign(SignMode::Plus),
      Some("space") => FormatModifierKind::Sign(SignMode::Space),
      other => {
        return Err(format!(
          "sign modifier requires 'plus' or 'space', got {:?}",
          other
        ));
      }
    },
    "left" => FormatModifierKind::Alignment(AlignmentMode::Left),
    "right" => FormatModifierKind::Alignment(AlignmentMode::Right),
    "center" => FormatModifierKind::Alignment(AlignmentMode::Center),
    "decimal" => FormatModifierKind::Kind(FormatKind::Decimal),
    "hexadecimal" => FormatModifierKind::Kind(FormatKind::Hexadecimal),
    "octal" => FormatModifierKind::Kind(FormatKind::Octal),
    "binary" => FormatModifierKind::Kind(FormatKind::Binary),
    "scientific" => FormatModifierKind::Kind(FormatKind::Scientific),
    other => return Err(format!("unknown format modifier '{}'", other)),
  };

  Ok(FormatModifier { kind, location })
}

/// Build a unary operator.
fn build_unary_op(pair: Pair<Rule>) -> Result<UnaryOp, String> {
  let rule = pair.as_rule();
  for inner in pair.into_inner() {
    match inner.as_rule() {
      Rule::not_op => return Ok(UnaryOp::Not),
      Rule::invert_op => return Ok(UnaryOp::Invert),
      Rule::type_op => return Ok(UnaryOp::TypeOf),
      Rule::size_op => return Ok(UnaryOp::SizeOf),
      Rule::unit_op => return Ok(UnaryOp::UnitOf),
      Rule::ptr_op => return Ok(UnaryOp::PointerTo),
      Rule::ref_to_op => return Ok(UnaryOp::RefTo),
      Rule::copy_of_op => return Ok(UnaryOp::CopyOf),
      Rule::val_at_op => {
        let is_unsafe = inner
          .clone()
          .into_inner()
          .any(|part| part.as_rule() == Rule::unsafe_word);
        return Ok(if is_unsafe {
          UnaryOp::UnsafeValueAt
        } else {
          UnaryOp::ValueAt
        });
      }
      Rule::unsafe_bitcast_op => return Ok(UnaryOp::UnsafeBitcast),
      Rule::value_of_op => return Ok(UnaryOp::ValueOf),
      Rule::neg_op => return Ok(UnaryOp::Neg),
      _ => {}
    }
  }
  Err(format!("Unknown unary operator: {:?}", rule))
}

/// Build a primary expression.
fn build_primary(pair: Pair<Rule>) -> Result<Expr, String> {
  let location = location_from_pair(&pair);

  match pair.as_rule() {
    Rule::nothing_expr => Ok(Expr::NothingExpr),
    Rule::has_errors_expr => Ok(Expr::HasErrors),
    Rule::last_error_expr => Ok(Expr::LastError),
    Rule::single_identifier => {
      // A bare identifier (a single name segment)
      let path = vec![pair.as_str().to_string()];
      Ok(Expr::Identifier(IdentifierExpr { path, location }))
    }
    Rule::n_literal => build_number_literal(pair),
    Rule::bin_literal => build_binary_literal(pair),
    Rule::h_literal => Ok(Expr::HexLiteral(HexLiteral {
      value: pair.as_str().to_string(),
      location,
    })),
    Rule::c_literal => {
      let s = pair.as_str();
      let ch = if s.len() >= 3 {
        s.chars().nth(1).unwrap_or(' ')
      } else {
        ' '
      };
      Ok(Expr::CharLiteral(CharLiteral {
        value: ch,
        location,
      }))
    }
    Rule::b_literal => Ok(Expr::BoolLiteral(BoolLiteral {
      value: pair.as_str() == "true",
      location,
    })),
    Rule::s_literal => build_string_literal(pair),
    Rule::triple_string => build_triple_string(pair),
    Rule::a_literal => build_array_literal(pair),
    Rule::lexicon_literal => build_lexicon_literal(pair),
    Rule::key_in_expr => build_key_in_expr(pair),
    Rule::fn_call => Ok(Expr::FnCallExpr(build_fn_call(pair)?)),
    Rule::indirect_call => Ok(Expr::IndirectCall(build_indirect_call(pair)?)),
    Rule::comp_const => build_compiler_const(pair),
    Rule::allocate_expr => {
      // allocate(size_expr)
      let mut inner = pair.into_inner();
      // skip kw_allocate, get expression
      let size = build_expression(inner.next().ok_or("Expected size expression")?)?;
      Ok(Expr::Allocate(AllocateExpr {
        size: Box::new(size),
        location,
      }))
    }
    Rule::expression => build_expression(pair),
    _ => Err(format!("Unknown primary expression: {:?}", pair.as_rule())),
  }
}

/// Build a number literal.
fn build_number_literal(pair: Pair<Rule>) -> Result<Expr, String> {
  let location = location_from_pair(&pair);
  let mut unit = None;
  let mut value_str = pair.as_str();

  for inner in pair.clone().into_inner() {
    match inner.as_rule() {
      Rule::float => value_str = inner.as_str(),
      Rule::int => value_str = inner.as_str(),
      Rule::u_int => value_str = inner.as_str(),
      Rule::unit => unit = Some(build_unit(inner)),
      _ => {}
    }
  }

  if value_str.contains('.') || value_str.contains('e') || value_str.contains('E') {
    let cleaned = value_str.trim_start_matches('+');
    Ok(Expr::FloatLiteral(FloatLiteral {
      value: cleaned
        .parse()
        .map_err(|e| format!("Float parse error: {}", e))?,
      unit,
      location,
    }))
  } else if value_str.starts_with('-') {
    // Negative literals are always signed (IntLiteral)
    Ok(Expr::IntLiteral(IntLiteral {
      value: value_str.parse().map_err(|e| {
        format!(
          "{}:{}:{}: error: {}",
          location.source_file, location.line, location.col, e
        )
      })?,
      unit,
      location,
    }))
  } else {
    // For positive integers, try to parse as i64 first (default to signed).
    // If it doesn't fit in i64, fall back to u64 (UintLiteral).
    // This allows `0 - 5` to work (both parsed as IntLiteral/i64),
    // while still supporting large unsigned values like u64::MAX.
    let cleaned = value_str.trim_start_matches('+');
    match cleaned.parse::<i64>() {
      Ok(value) => Ok(Expr::IntLiteral(IntLiteral {
        value,
        unit,
        location,
      })),
      Err(_) => {
        // Doesn't fit in i64, try u64
        let unsigned_value: u64 = cleaned.parse().map_err(|e| {
          format!(
            "{}:{}:{}: error: {}",
            location.source_file, location.line, location.col, e
          )
        })?;
        Ok(Expr::UintLiteral(UintLiteral {
          value: unsigned_value,
          unit,
          location,
        }))
      }
    }
  }
}

/// Build a raw-bytes literal (`0x[...]`).
///
/// The grammar accepts hex digits and horizontal whitespace; this validates the
/// content: uppercase digits only, an even count, and at least one byte.
/// Whitespace is ignored, so grouping does not affect the byte sequence.
fn build_binary_literal(pair: Pair<Rule>) -> Result<Expr, String> {
  let location = location_from_pair(&pair);
  let raw = pair.as_str();
  let content = raw
    .strip_prefix("0x[")
    .and_then(|rest| rest.strip_suffix(']'))
    .ok_or_else(|| {
      format!(
        "{}:{}:{}: error: malformed binary literal",
        location.source_file, location.line, location.col
      )
    })?;
  let mut digits = String::new();
  for ch in content.chars() {
    match ch {
      ' ' | '\t' | '\r' => {}
      '0'..='9' | 'A'..='F' | 'a'..='f' => digits.push(ch.to_ascii_uppercase()),
      other => {
        return Err(format!(
          "{}:{}:{}: error: invalid character '{}' in binary literal",
          location.source_file, location.line, location.col, other
        ));
      }
    }
  }
  if digits.is_empty() {
    return Err(format!(
      "{}:{}:{}: error: binary literal must contain at least one byte",
      location.source_file, location.line, location.col
    ));
  }
  if !digits.len().is_multiple_of(2) {
    return Err(format!(
      "{}:{}:{}: error: binary literal must contain an even number of hex digits",
      location.source_file, location.line, location.col
    ));
  }
  let mut bytes = Vec::with_capacity(digits.len() / 2);
  for chunk in digits.as_bytes().chunks(2) {
    let pair = std::str::from_utf8(chunk).map_err(|_| {
      format!(
        "{}:{}:{}: error: malformed binary literal",
        location.source_file, location.line, location.col
      )
    })?;
    let byte = u8::from_str_radix(pair, 16).map_err(|_| {
      format!(
        "{}:{}:{}: error: malformed binary literal",
        location.source_file, location.line, location.col
      )
    })?;
    bytes.push(byte);
  }
  Ok(Expr::BinaryLiteral(BinaryLiteral { bytes, location }))
}

/// Build a string literal.
fn build_string_literal(pair: Pair<Rule>) -> Result<Expr, String> {
  let location = location_from_pair(&pair);
  let mut parts = Vec::new();

  for inner in pair.into_inner() {
    match inner.as_rule() {
      Rule::string_text => {
        let text_location = location_from_pair(&inner);
        parts.push(StringPart::Text(Spanned::new(
          expand_escapes(inner.as_str()),
          text_location,
        )));
      }
      Rule::embedded_value => {
        for inner_pair in inner.into_inner() {
          if inner_pair.as_rule() == Rule::expression {
            parts.push(StringPart::EmbeddedValue(Box::new(build_expression(
              inner_pair,
            )?)));
          }
        }
      }
      _ => {}
    }
  }

  Ok(Expr::StringLiteral(StringLiteral { parts, location }))
}

/// Build a triple-quoted string literal (`"""…"""`) with embedded values.
fn build_triple_string(pair: Pair<Rule>) -> Result<Expr, String> {
  let location = location_from_pair(&pair);
  let mut parts = Vec::new();

  for inner in pair.into_inner() {
    match inner.as_rule() {
      Rule::triple_text => {
        let text_location = location_from_pair(&inner);
        parts.push(StringPart::Text(Spanned::new(
          expand_escapes(inner.as_str()),
          text_location,
        )));
      }
      Rule::embedded_value => {
        for inner_pair in inner.into_inner() {
          if inner_pair.as_rule() == Rule::expression {
            parts.push(StringPart::EmbeddedValue(Box::new(build_expression(
              inner_pair,
            )?)));
          }
        }
      }
      _ => {}
    }
  }

  Ok(Expr::StringLiteral(StringLiteral { parts, location }))
}

/// Expand escape sequences (\n, \t, \r, \\, \", \', \{, \}) in a string.
pub fn expand_escapes_str(s: &str) -> String {
  expand_escapes(s)
}

/// Expand escape sequences (\n, \t, \r, \\, \", \', \{, \}) in string content.
fn expand_escapes(s: &str) -> String {
  let mut result = String::with_capacity(s.len());
  let mut chars = s.chars().peekable();
  while let Some(ch) = chars.next() {
    if ch == '\\' {
      match chars.next() {
        Some('n') => result.push('\n'),
        Some('t') => result.push('\t'),
        Some('r') => result.push('\r'),
        Some('\\') => result.push('\\'),
        Some('"') => result.push('"'),
        Some('\'') => result.push('\''),
        Some('{') => result.push('{'),
        Some('}') => result.push('}'),
        Some(c) => {
          result.push('\\');
          result.push(c);
        }
        None => result.push('\\'),
      }
    } else {
      result.push(ch);
    }
  }
  result
}

/// Build a lexicon literal (`{ key: value, ... }`).
fn build_lexicon_literal(pair: Pair<Rule>) -> Result<Expr, String> {
  let location = location_from_pair(&pair);
  let mut entries = Vec::new();
  for inner in pair.into_inner() {
    if inner.as_rule() == Rule::lexicon_entry {
      let entry_location = location_from_pair(&inner);
      let mut key = None;
      let mut value = None;
      for part in inner.into_inner() {
        if part.as_rule() == Rule::expression {
          let expr = build_expression(part)?;
          if key.is_none() {
            key = Some(expr);
          } else {
            value = Some(expr);
          }
        }
      }
      entries.push(LexiconEntry {
        key: key.ok_or("lexicon entry requires a key expression")?,
        value: value.ok_or("lexicon entry requires a value expression")?,
        location: entry_location,
      });
    }
  }
  Ok(Expr::LexiconLiteral(LexiconLiteral { entries, location }))
}

/// Build one operand of `key in lex`: a primary followed by its postfix chain.
fn build_key_in_operand(pair: Pair<Rule>) -> Result<Expr, String> {
  let mut expr: Option<Expr> = None;
  for inner in pair.into_inner() {
    match expr {
      None => {
        // The primary rule is silent, so its inner rule appears directly.
        expr = Some(build_primary(inner)?);
      }
      Some(lhs) => {
        expr = Some(apply_postfix(lhs, inner)?);
      }
    }
  }
  expr.ok_or_else(|| "key-in operand requires a primary expression".to_string())
}

/// Build the key-first `in` expression (`key in lex`).
pub fn build_key_in_expr(pair: Pair<Rule>) -> Result<Expr, String> {
  let location = location_from_pair(&pair);
  let mut operands = pair
    .into_inner()
    .filter(|p| p.as_rule() == Rule::key_in_operand);
  let key = operands
    .next()
    .ok_or("key-in expression requires a key operand")?;
  let container = operands
    .next()
    .ok_or("key-in expression requires a container operand")?;
  Ok(Expr::KeyIn(KeyInExpr {
    key: Box::new(build_key_in_operand(key)?),
    container: Box::new(build_key_in_operand(container)?),
    location,
  }))
}

/// Build an array literal.
fn build_array_literal(pair: Pair<Rule>) -> Result<Expr, String> {
  let location = location_from_pair(&pair);
  let raw_text = pair.as_str();
  let mut elements = Vec::new();
  let mut expressions: Vec<Expr> = Vec::new();

  for inner in pair.into_inner() {
    if inner.as_rule() == Rule::expression {
      expressions.push(build_expression(inner)?);
    }
  }

  // Check if this is a fill literal. The new form `[fill N elements with v]`
  // yields two expressions (count, value); the legacy `[fill with v]` yields one
  // (value). The explicit count lets the new form state its own count instead of
  // reading it from the type annotation (LDP-0003 §4.2.13).
  let (fill, fill_count) = if raw_text.contains("fill") && expressions.len() == 2 {
    let value = expressions.pop();
    let count = expressions.pop();
    (value, count)
  } else if raw_text.contains("fill") && expressions.len() == 1 {
    (expressions.pop(), None)
  } else {
    elements = expressions;
    (None, None)
  };

  Ok(Expr::ArrayLiteral(ArrayLiteral {
    elements,
    fill: fill.map(Box::new),
    fill_count: fill_count.map(Box::new),
    fill_dims: Vec::new(),
    location,
  }))
}

/// Build a compiler constant.
fn build_compiler_const(pair: Pair<Rule>) -> Result<Expr, String> {
  let text = pair.as_str();
  let location = location_from_pair(&pair);
  let kind = if text == "#main" {
    CompilerConstKind::Main
  } else if text == "#source_file" {
    CompilerConstKind::SourceFile
  } else if text == "#source_line" {
    CompilerConstKind::SourceLine
  } else if text == "#compile_time" {
    CompilerConstKind::CompileTime
  } else if text == "#compiler_version" {
    CompilerConstKind::CompilerVersion
  } else if text == "#function_name" {
    CompilerConstKind::Function
  } else if text == "#posix" {
    CompilerConstKind::Posix
  } else if text == "#linux" {
    CompilerConstKind::Linux
  } else if text == "#darwin" {
    CompilerConstKind::Darwin
  } else if text == "#wasi" {
    CompilerConstKind::Wasi
  } else if text == "#windows" {
    CompilerConstKind::Windows
  } else if text == "#debug" {
    CompilerConstKind::Debug
  } else if text == "#mode" {
    CompilerConstKind::Mode
  } else {
    return Err(format!("Unknown compiler constant: {}", text));
  };

  Ok(Expr::CompilerConst(CompilerConst { kind, location }))
}

/// Build a type name.
pub fn build_type_name(pair: Pair<Rule>) -> Result<TypeName, String> {
  let location = location_from_pair(&pair);
  let type_text = pair.as_str().to_string();

  let mut base_type = BaseType::I32;
  let array_dimensions = Vec::new();
  let array_element: Option<Box<TypeName>> = None;
  let rank: u64 = 0;

  // Count the trailing `?` markers (`text??` is a twice-wrapped optional).
  let trailing_optional = type_text.chars().rev().take_while(|c| *c == '?').count() as u32;

  for inner in pair.into_inner() {
    match inner.as_rule() {
      Rule::ownership_type => {
        // `ref of T` / `view of T` / `readonly ...` (LDP-0003 §4.2.11). The wrapper is
        // recorded on the inner type's `ownership` field; only `Owned` is implemented today.
        return build_ownership_type(inner, location.clone());
      }
      Rule::u8 => base_type = BaseType::U8,
      Rule::i8 => base_type = BaseType::I8,
      Rule::u16 => base_type = BaseType::U16,
      Rule::i16 => base_type = BaseType::I16,
      Rule::u32 => base_type = BaseType::U32,
      Rule::i32 => base_type = BaseType::I32,
      Rule::u64 => base_type = BaseType::U64,
      Rule::i64 => base_type = BaseType::I64,
      Rule::f16 => base_type = BaseType::F16,
      Rule::f32 => base_type = BaseType::F32,
      Rule::f64 => base_type = BaseType::F64,
      Rule::text => base_type = BaseType::Text,
      Rule::bool => base_type = BaseType::Bool,
      Rule::byte => base_type = BaseType::Byte,
      Rule::char => base_type = BaseType::Char,
      Rule::pointer => base_type = BaseType::Pointer,
      Rule::single_identifier => base_type = BaseType::Custom(inner.as_str().to_string()),
      Rule::array_type => {
        // `array of T?`: the marker belongs to the **array**, not to the element
        // (see the grammar note on `array_type_core`).
        let mut core: Option<Pair<Rule>> = None;
        for part in inner.into_inner() {
          if part.as_rule() == Rule::array_type_core {
            core = Some(part);
          }
        }
        let core = match core {
          Some(core) => core,
          None => {
            return Err(format!(
              "array type `{}` has no element type (expected `array of T`)",
              type_text
            ));
          }
        };
        let mut array = build_array_type(core)?;
        // `array of T?` marks the array optional, but a `?` that belongs to the
        // element type (`array of lexicon of text to i64?`, `array of ref of
        // i32?`) is not the array's marker. Subtract the markers the built
        // element already carries; the remainder is the array's own depth.
        let consumed_by_element = array
          .array_element
          .as_deref()
          .map(rendered_trailing_optional_count)
          .unwrap_or(0);
        array.optional_depth = trailing_optional.saturating_sub(consumed_by_element);
        array.location = location;
        return Ok(array);
      }
      Rule::array_type_core => return build_array_type(inner),
      // A nested array used as an element type (the jagged spelling). It has the
      // same shape minus the extent clause, so the same builder applies.
      Rule::nested_array_type => return build_array_type(inner),
      Rule::lexicon_type => return build_lexicon_type(inner),
      Rule::fn_type => return build_fn_type(inner, location),
      _ => {
        // optional_marker is silent — detected via pair text below
      }
    }
  }

  // Detect optional marker from the pair text (silent rule, no inner pair)
  Ok(TypeName {
    base_type,
    array_dimensions,
    array_element,
    lexicon_key: None,
    lexicon_value: None,
    function_signature: None,
    rank,
    fill_value: None,
    optional_depth: trailing_optional,
    ownership: TypeOwnership::Owned,
    nested_ownership: Vec::new(),
    location,
  })
}

/// Build a function type `fn (params) returns ret` (T-023).
fn build_fn_type(pair: Pair<Rule>, location: SourceLocation) -> Result<TypeName, String> {
  let mut parameters = Vec::new();
  let mut return_type: Option<ReturnType> = None;
  let mut return_unit: Option<Unit> = None;

  for inner in pair.into_inner() {
    match inner.as_rule() {
      Rule::fn_type_parameter => parameters.push(build_fn_type_parameter(inner)?),
      Rule::return_type => return_type = Some(build_fn_return_type(inner)?),
      Rule::unit => return_unit = Some(build_unit(inner)),
      _ => {}
    }
  }

  let return_type = return_type.ok_or("function type requires a return type")?;
  let signature = FunctionType {
    parameters,
    return_type,
    return_unit,
    location: location.clone(),
  };
  Ok(TypeName {
    base_type: BaseType::Function,
    function_signature: Some(Box::new(signature)),
    array_element: None,
    lexicon_key: None,
    lexicon_value: None,
    rank: 0,
    array_dimensions: Vec::new(),
    fill_value: None,
    optional_depth: 0,
    ownership: TypeOwnership::Owned,
    nested_ownership: Vec::new(),
    location,
  })
}

/// Build one parameter of a function type: `T in <u>`.
fn build_fn_type_parameter(pair: Pair<Rule>) -> Result<FunctionTypeParameter, String> {
  let location = location_from_pair(&pair);
  let mut type_name: Option<TypeName> = None;
  let mut unit: Option<Unit> = None;
  for inner in pair.into_inner() {
    match inner.as_rule() {
      Rule::type_name => type_name = Some(build_type_name(inner)?),
      Rule::unit => unit = Some(build_unit(inner)),
      _ => {}
    }
  }
  Ok(FunctionTypeParameter {
    type_name: type_name.ok_or("function type parameter requires a type")?,
    unit,
    location,
  })
}

/// Build the return type of a function type (`returns T` / `returns nothing`).
fn build_fn_return_type(pair: Pair<Rule>) -> Result<ReturnType, String> {
  let location = location_from_pair(&pair);
  if pair.as_str().trim() == "nothing" {
    return Ok(ReturnType {
      kind: ReturnTypeKind::Nothing,
      location,
    });
  }
  for inner in pair.into_inner() {
    if inner.as_rule() == Rule::type_name {
      return Ok(ReturnType {
        kind: ReturnTypeKind::Type(build_type_name(inner)?),
        location,
      });
    }
  }
  Ok(ReturnType {
    kind: ReturnTypeKind::Nothing,
    location,
  })
}

/// Build a lexicon type `lexicon of <key> to <value>`.
///
/// The key type is retained even though semantic analysis restricts it to
/// `text` in v1.0, so the diagnostic can name the offending key type.
fn build_lexicon_type(pair: Pair<Rule>) -> Result<TypeName, String> {
  let location = location_from_pair(&pair);
  let mut key: Option<TypeName> = None;
  let mut value: Option<TypeName> = None;
  for part in pair.into_inner() {
    if part.as_rule() == Rule::type_name {
      if key.is_none() {
        key = Some(build_type_name(part)?);
      } else {
        value = Some(build_type_name(part)?);
      }
    }
  }
  let key = key.ok_or("lexicon type requires a key type (expected `lexicon of K to V`)")?;
  let value = value.ok_or("lexicon type requires a value type (expected `lexicon of K to V`)")?;
  Ok(TypeName {
    base_type: BaseType::Custom("lexicon".to_string()),
    array_element: None,
    lexicon_key: Some(Box::new(key)),
    lexicon_value: Some(Box::new(value)),
    function_signature: None,
    rank: 0,
    array_dimensions: Vec::new(),
    fill_value: None,
    optional_depth: 0,
    ownership: TypeOwnership::Owned,
    nested_ownership: Vec::new(),
    location,
  })
}

/// Number of `?` markers at the end of a rendered `TypeName` spelling.
fn rendered_trailing_optional_count(type_name: &TypeName) -> u32 {
  let mut count = type_name.optional_depth;
  if let Some(element) = &type_name.array_element {
    count += rendered_trailing_optional_count(element);
  }
  if let Some(value) = &type_name.lexicon_value {
    count += rendered_trailing_optional_count(value);
  }
  count
}

/// Build an `array of T` / `ND array of T` from its `array_type_core` pair.
///
/// The core carries the rank prefix, the element type, and the optional extent
/// clause. The outer `array_type` adds the optional marker, which always binds to
/// the array itself (see the grammar note on `array_type_core`).
fn build_array_type(pair: Pair<Rule>) -> Result<TypeName, String> {
  let location = location_from_pair(&pair);
  let type_text = pair.as_str().to_string();
  let mut element: Option<TypeName> = None;
  let mut extents: Vec<Expr> = Vec::new();
  let mut fill_value: Option<Box<Expr>> = None;
  // A plain `array of T` is rank 1; an explicit `ND` prefix overrides this.
  let mut rank: u64 = 1;
  for part in pair.into_inner() {
    match part.as_rule() {
      Rule::type_name | Rule::array_element_type => element = Some(build_type_name(part)?),
      Rule::rank => {
        rank = match part.as_str().trim_end_matches('D').parse::<u64>() {
          Ok(rank) => rank,
          Err(e) => return Err(format!("invalid array rank '{}': {}", part.as_str(), e)),
        };
      }
      Rule::extent_clause => {
        // `of N elements` / `of N by M elements` — the per-dimension initial extents
        // (optionally followed by `filled with v`; that clause is lowered in 8b).
        for ext in part.into_inner() {
          match ext.as_rule() {
            Rule::expression => extents.push(build_expression(ext)?),
            Rule::fill_tail => {
              // `of N elements filled with v` — carried out of the type so the
              // declaration or `grow` can lower it into the initialiser.
              for tail in ext.into_inner() {
                if tail.as_rule() == Rule::expression {
                  fill_value = Some(Box::new(build_expression(tail)?));
                }
              }
            }
            _ => {}
          }
        }
      }
      _ => {}
    }
  }
  let element = match element {
    Some(element) => element,
    None => {
      return Err(format!(
        "array type `{}` has no element type (expected `array of T`)",
        type_text
      ));
    }
  };
  Ok(TypeName {
    base_type: element.base_type.clone(),
    array_dimensions: extents,
    array_element: Some(Box::new(element)),
    lexicon_key: None,
    lexicon_value: None,
    function_signature: None,
    rank,
    fill_value,
    optional_depth: 0,
    ownership: TypeOwnership::Owned,
    nested_ownership: Vec::new(),
    location,
  })
}

/// Build a `ref of T` / `view of T` type, recording the ownership wrapper on the inner type.
fn build_ownership_type(pair: Pair<Rule>, location: SourceLocation) -> Result<TypeName, String> {
  let mut readonly = false;
  let mut is_view = false;
  let mut inner: Option<TypeName> = None;
  for part in pair.into_inner() {
    match part.as_rule() {
      Rule::readonly_word => readonly = true,
      Rule::view_word => is_view = true,
      Rule::ref_word => is_view = false,
      Rule::type_name => inner = Some(build_type_name(part)?),
      _ => {}
    }
  }
  let mut type_name = inner.ok_or("ownership type requires an inner type (expected `ref of T`)")?;
  // Record the full wrapper chain rather than flattening it: `ref of view of T`
  // and `ref of ref of T` must stay distinguishable for diagnostics (LDP-0003
  // §3.1.4, LDP-0012 §3.3.2). `ownership_chain()` returns the existing wrappers
  // outermost-first; the new wrapper becomes the outermost entry.
  let wrapper = if is_view {
    TypeOwnership::View { readonly }
  } else {
    TypeOwnership::Ref { readonly }
  };
  type_name.wrap_ownership(wrapper);
  type_name.location = location;
  Ok(type_name)
}

/// Build a unit.
fn build_unit(pair: Pair<Rule>) -> Unit {
  Unit {
    raw: pair.as_str().to_string(),
    location: location_from_pair(&pair),
  }
}

/// Build a function call.
/// Note: This is in expr_parser rather than builder to avoid circular dependencies,
/// since fn_call expressions need to call build_expression(), and expression parsing
/// is delegated to this module.
pub fn build_fn_call(pair: Pair<Rule>) -> Result<FnCall, String> {
  let location = location_from_pair(&pair);
  let mut leading = Vec::new();
  let mut trailing = Vec::new();
  let mut inline_comments = Vec::new();
  let mut target: Option<Spanned<Vec<String>>> = None;
  let mut arguments = Vec::new();
  let mut unit: Option<Unit> = None;
  let mut in_leading = true;
  let mut last_was_expr = false;

  for inner in pair.into_inner() {
    match inner.as_rule() {
      Rule::doc => {
        let content_pair = inner
          .clone()
          .into_inner()
          .find(|p| p.as_rule() == Rule::content);
        let content_text = content_pair
          .map(|p| p.as_str().to_string())
          .unwrap_or_default();
        let doc = AttachedComment::Doc(DocStmt {
          content: content_text,
          location: location_from_pair(&inner),
        });
        if in_leading {
          leading.push(doc);
        } else {
          inline_comments.push(doc);
        }
        last_was_expr = false;
      }
      Rule::comment => {
        let content_pair = inner
          .clone()
          .into_inner()
          .find(|p| p.as_rule() == Rule::content);
        let content_text = content_pair
          .map(|p| p.as_str().to_string())
          .unwrap_or_default();
        let comment = AttachedComment::Comment(CommentStmt {
          content: content_text,
          location: location_from_pair(&inner),
        });
        if in_leading {
          leading.push(comment);
        } else {
          inline_comments.push(comment);
        }
        last_was_expr = false;
      }
      Rule::qualified_identifier => {
        in_leading = false;
        for seg in inner.into_inner() {
          if seg.as_rule() == Rule::single_identifier {
            let id_location = location_from_pair(&seg);
            let id_str = seg.as_str().to_string();
            match &mut target {
              None => target = Some(Spanned::new(vec![id_str], id_location)),
              Some(t) => t.node.push(id_str),
            }
          }
        }
        last_was_expr = false;
      }
      Rule::expression => {
        in_leading = false;
        arguments.push(build_expression(inner)?);
        last_was_expr = true;
      }
      Rule::unit => {
        unit = Some(build_unit(inner));
        last_was_expr = false;
      }
      _ => {
        last_was_expr = false;
      }
    }
  }

  // The last inline comment (if any, and if it came after an expression) should be trailing
  if last_was_expr && !inline_comments.is_empty() {
    if let Some(comment) = inline_comments.pop() {
      trailing.push(comment);
    }
  } else if !inline_comments.is_empty() {
    // Check if the very last item we processed was a comment - make it trailing
    if let Some(comment) = inline_comments.pop() {
      trailing.push(comment);
    }
  }

  Ok(FnCall {
    target: target.ok_or("Function call requires a target")?,
    arguments,
    unit,
    location,
    comments: AttachedComments { leading, trailing },
    inline_comments,
  })
}

/// Build an indirect call `call <target>(args)` (T-023).
pub fn build_indirect_call(pair: Pair<Rule>) -> Result<IndirectCall, String> {
  let location = location_from_pair(&pair);
  let mut leading = Vec::new();
  let mut trailing = Vec::new();
  let mut inline_comments = Vec::new();
  let mut target: Option<Expr> = None;
  let mut arguments = Vec::new();
  let mut unit: Option<Unit> = None;
  let mut in_leading = true;

  for inner in pair.into_inner() {
    match inner.as_rule() {
      Rule::doc => {
        let content_pair = inner
          .clone()
          .into_inner()
          .find(|p| p.as_rule() == Rule::content);
        let content_text = content_pair
          .map(|p| p.as_str().to_string())
          .unwrap_or_default();
        let doc = AttachedComment::Doc(DocStmt {
          content: content_text,
          location: location_from_pair(&inner),
        });
        if in_leading {
          leading.push(doc);
        } else {
          inline_comments.push(doc);
        }
      }
      Rule::comment => {
        let content_pair = inner
          .clone()
          .into_inner()
          .find(|p| p.as_rule() == Rule::content);
        let content_text = content_pair
          .map(|p| p.as_str().to_string())
          .unwrap_or_default();
        let comment = AttachedComment::Comment(CommentStmt {
          content: content_text,
          location: location_from_pair(&inner),
        });
        if in_leading {
          leading.push(comment);
        } else {
          inline_comments.push(comment);
        }
      }
      Rule::call_target => {
        in_leading = false;
        target = Some(build_call_target(inner)?);
      }
      Rule::expression => {
        in_leading = false;
        arguments.push(build_expression(inner)?);
      }
      Rule::unit => {
        unit = Some(build_unit(inner));
      }
      _ => {}
    }
  }

  if !inline_comments.is_empty()
    && let Some(comment) = inline_comments.pop()
  {
    trailing.push(comment);
  }

  Ok(IndirectCall {
    target: Box::new(target.ok_or("Indirect call requires a target")?),
    arguments,
    unit,
    location,
    comments: AttachedComments { leading, trailing },
    inline_comments,
  })
}

/// Build the target expression of an indirect call: an identifier or a
/// parenthesized expression followed by `.member` and `[index]` postfixes.
fn build_call_target(pair: Pair<Rule>) -> Result<Expr, String> {
  let mut target: Option<Expr> = None;
  for inner in pair.into_inner() {
    match inner.as_rule() {
      Rule::single_identifier if target.is_none() => {
        let location = location_from_pair(&inner);
        let path = vec![inner.as_str().to_string()];
        target = Some(Expr::Identifier(IdentifierExpr { path, location }));
      }
      Rule::expression => target = Some(build_expression(inner)?),
      Rule::call_member => {
        let location = location_from_pair(&inner);
        let mut member_name = String::new();
        let mut member_location = location.clone();
        for part in inner.into_inner() {
          if part.as_rule() == Rule::single_identifier {
            member_name = part.as_str().to_string();
            member_location = location_from_pair(&part);
          }
        }
        let object = target.ok_or("member access on a missing indirect-call target")?;
        target = Some(Expr::MemberAccess(MemberAccess {
          object: Box::new(object),
          member: Spanned {
            node: member_name,
            span: member_location,
          },
          location,
        }));
      }
      Rule::arr_index => {
        let location = location_from_pair(&inner);
        let mut indices = Vec::new();
        for part in inner.into_inner() {
          if part.as_rule() == Rule::expression {
            indices.push(build_expression(part)?);
          }
        }
        let array = target.ok_or("indexing a missing indirect-call target")?;
        target = Some(Expr::ArrayIndex(ArrayIndex {
          array: Box::new(array),
          indices,
          location,
        }));
      }
      _ => {}
    }
  }
  target.ok_or("Indirect call requires a target".to_string())
}
