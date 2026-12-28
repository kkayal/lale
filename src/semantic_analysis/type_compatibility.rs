//! Type System and Type Checking
//!
//! This module handles type inference, type compatibility checking,
//! and type conversion for expressions.

use crate::ast::*;
use crate::types::NormalizedUnit;

/// True when a rendered type string denotes an array.
///
/// The only array spelling is `array of T` / `ND array of T` (including the
/// nested jagged form), so one predicate covers it. `[]` is the inferred type of
/// the empty array literal, which needs a declared array type for its element
/// type.
///
/// Every array-recognition site routes through this one predicate so the forms
/// cannot diverge.
pub fn is_array_type_str(type_str: &str) -> bool {
  // A lexicon whose value type is an array is not itself an array; its
  // spelling contains `array of` and must not trip the array predicate
  // (LDP-0005 §2.1). A reference or view is likewise not an owning array:
  // callers that want to look through a reference use the reference-aware
  // helpers (`dynamic_array_rank`, `reference_target_kind`).
  let type_str = type_str.trim();
  !is_lexicon_type_str(type_str)
    && parse_reference_wrapper(type_str).is_none()
    && (type_str.contains("array of") || type_str == "[]")
}

/// True when a rendered type string denotes a lexicon (`lexicon of K to V`).
pub fn is_lexicon_type_str(type_str: &str) -> bool {
  type_str.starts_with("lexicon of ") && lexicon_type_parts(type_str).is_some()
}

/// True when a rendered type string denotes a function pointer type
/// (`fn (params) returns ret`).
pub fn is_function_type_str(type_str: &str) -> bool {
  type_str.trim().starts_with("fn (")
}

/// Structured view of a rendered function type string (T-023).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionTypeInfo {
  /// Parameter types and optional units (`f64 in <m>`), as rendered spellings.
  pub parameters: Vec<(String, Option<String>)>,
  /// Return type spelling; `None` for `returns nothing`.
  pub return_type: Option<String>,
  /// Optional return unit (`returns f64 in <s>`).
  pub return_unit: Option<String>,
}

/// Split a rendered parameter list by commas at top level (outside nested
/// function-type parentheses).
fn split_function_params(inner: &str) -> Vec<&str> {
  let mut parts = Vec::new();
  let mut depth = 0usize;
  let mut start = 0usize;
  for (idx, ch) in inner.char_indices() {
    match ch {
      '(' => depth += 1,
      ')' => depth = depth.saturating_sub(1),
      ',' if depth == 0 => {
        parts.push(&inner[start..idx]);
        start = idx + 1;
      }
      _ => {}
    }
  }
  let tail = &inner[start..];
  if !tail.trim().is_empty() || !parts.is_empty() {
    parts.push(tail);
  }
  parts
}

/// A cursor parser for the canonical rendered `TypeName` spellings.
///
/// It exists so that function types (and the types nested inside them) can be
/// reconstructed from the symbol database. It mirrors the source grammar: a
/// trailing `?` binds to the outer array (unless the element is a wrapper or
/// lexicon), and a function type's `in <unit>` binds to its return type.
struct RenderedTypeParser<'a> {
  input: &'a str,
  pos: usize,
}

impl<'a> RenderedTypeParser<'a> {
  fn new(input: &'a str) -> Self {
    Self { input, pos: 0 }
  }

  fn rest(&self) -> &'a str {
    &self.input[self.pos..]
  }

  fn consume_prefix(&mut self, prefix: &str) -> bool {
    if self.rest().starts_with(prefix) {
      self.pos += prefix.len();
      true
    } else {
      false
    }
  }

  fn parse_unit_suffix(&mut self) -> Option<Unit> {
    let rest = self.rest();
    let after = rest.strip_prefix(" in <")?;
    let close = after.find('>')?;
    let raw = format!("<{}>", &after[..close]);
    self.pos += " in <".len() + close + 1;
    Some(Unit {
      raw,
      location: SourceLocation::dummy(),
    })
  }

  fn parse_optional_markers(&mut self) -> u32 {
    let mut depth = 0u32;
    while self.rest().starts_with('?') {
      self.pos += 1;
      depth += 1;
    }
    depth
  }

  fn parse_type(&mut self) -> Option<TypeName> {
    for (prefix, readonly, is_view) in [
      ("readonly ref of ", true, false),
      ("readonly view of ", true, true),
      ("ref of ", false, false),
      ("view of ", false, true),
    ] {
      if self.consume_prefix(prefix) {
        let mut inner = self.parse_type()?;
        let wrapper = if is_view {
          TypeOwnership::View { readonly }
        } else {
          TypeOwnership::Ref { readonly }
        };
        inner.wrap_ownership(wrapper);
        return Some(inner);
      }
    }

    if self.rest().starts_with("fn (") {
      return self.parse_function_type();
    }

    if self.consume_prefix("lexicon of ") {
      let key = self.parse_type()?;
      if !self.consume_prefix(" to ") {
        return None;
      }
      let value = self.parse_type()?;
      let optional_depth = self.parse_optional_markers();
      return Some(TypeName {
        base_type: BaseType::Custom("lexicon".to_string()),
        function_signature: None,
        array_element: None,
        lexicon_key: Some(Box::new(key)),
        lexicon_value: Some(Box::new(value)),
        rank: 0,
        array_dimensions: Vec::new(),
        fill_value: None,
        optional_depth,
        ownership: TypeOwnership::Owned,
        nested_ownership: Vec::new(),
        location: SourceLocation::dummy(),
      });
    }

    if let Some(rank) = self.parse_rank_prefix() {
      let element = self.parse_array_element()?;
      let optional_depth = self.parse_optional_markers();
      return Some(TypeName {
        base_type: element.base_type.clone(),
        function_signature: None,
        array_element: Some(Box::new(element)),
        lexicon_key: None,
        lexicon_value: None,
        rank,
        array_dimensions: Vec::new(),
        fill_value: None,
        optional_depth,
        ownership: TypeOwnership::Owned,
        nested_ownership: Vec::new(),
        location: SourceLocation::dummy(),
      });
    }

    let rest = self.rest();
    let end = match rest
      .char_indices()
      .find(|(_, ch)| matches!(ch, ' ' | '?' | ',' | ')' | '(' | '[' | ']'))
    {
      Some((idx, _)) => idx,
      None => rest.len(),
    };
    if end == 0 {
      return None;
    }
    let token = &rest[..end];
    self.pos += end;
    let optional_depth = self.parse_optional_markers();
    let base_type = match token {
      "u8" => BaseType::U8,
      "i8" => BaseType::I8,
      "u16" => BaseType::U16,
      "i16" => BaseType::I16,
      "u32" => BaseType::U32,
      "i32" => BaseType::I32,
      "u64" => BaseType::U64,
      "i64" => BaseType::I64,
      "f16" => BaseType::F16,
      "f32" => BaseType::F32,
      "f64" => BaseType::F64,
      "text" => BaseType::Text,
      "bool" => BaseType::Bool,
      "byte" => BaseType::Byte,
      "char" => BaseType::Char,
      "pointer" => BaseType::Pointer,
      other => BaseType::Custom(other.to_string()),
    };
    Some(TypeName {
      base_type,
      function_signature: None,
      array_element: None,
      lexicon_key: None,
      lexicon_value: None,
      rank: 0,
      array_dimensions: Vec::new(),
      fill_value: None,
      optional_depth,
      ownership: TypeOwnership::Owned,
      nested_ownership: Vec::new(),
      location: SourceLocation::dummy(),
    })
  }

  /// Consume `array of ` or `ND array of `, returning the rank.
  fn parse_rank_prefix(&mut self) -> Option<u64> {
    let rest = self.rest();
    if rest.starts_with("array of ") {
      self.pos += "array of ".len();
      return Some(1);
    }
    let digits_end = match rest.find(|c: char| !c.is_ascii_digit()) {
      Some(index) => index,
      None => rest.len(),
    };
    if digits_end == 0 {
      return None;
    }
    let marker = format!("{}D array of ", &rest[..digits_end]);
    if !rest.starts_with(&marker) {
      return None;
    }
    let rank = match rest[..digits_end].parse::<u64>() {
      Ok(rank) => rank,
      Err(_) => return None,
    };
    self.pos += marker.len();
    Some(rank)
  }

  /// Parse an array element: wrappers and lexicons keep their own trailing
  /// `?`; plain scalars and nested arrays leave `?` for the outer array.
  fn parse_array_element(&mut self) -> Option<TypeName> {
    let rest = self.rest();
    if rest.starts_with("ref of ")
      || rest.starts_with("view of ")
      || rest.starts_with("readonly ref of ")
      || rest.starts_with("readonly view of ")
      || rest.starts_with("lexicon of ")
      || rest.starts_with("fn (")
    {
      return self.parse_type();
    }
    // A nested array element is parsed without consuming the outer `?`.
    let saved = self.pos;
    if let Some(rank) = self.parse_rank_prefix() {
      let element = self.parse_array_element()?;
      return Some(TypeName {
        base_type: element.base_type.clone(),
        function_signature: None,
        array_element: Some(Box::new(element)),
        lexicon_key: None,
        lexicon_value: None,
        rank,
        array_dimensions: Vec::new(),
        fill_value: None,
        optional_depth: 0,
        ownership: TypeOwnership::Owned,
        nested_ownership: Vec::new(),
        location: SourceLocation::dummy(),
      });
    }
    self.pos = saved;
    let rest = self.rest();
    let end = match rest
      .char_indices()
      .find(|(_, ch)| matches!(ch, ' ' | '?' | ',' | ')' | '(' | '[' | ']'))
    {
      Some((idx, _)) => idx,
      None => rest.len(),
    };
    if end == 0 {
      return None;
    }
    let token = &rest[..end];
    self.pos += end;
    let base_type = match token {
      "u8" => BaseType::U8,
      "i8" => BaseType::I8,
      "u16" => BaseType::U16,
      "i16" => BaseType::I16,
      "u32" => BaseType::U32,
      "i32" => BaseType::I32,
      "u64" => BaseType::U64,
      "i64" => BaseType::I64,
      "f16" => BaseType::F16,
      "f32" => BaseType::F32,
      "f64" => BaseType::F64,
      "text" => BaseType::Text,
      "bool" => BaseType::Bool,
      "byte" => BaseType::Byte,
      "char" => BaseType::Char,
      "pointer" => BaseType::Pointer,
      other => BaseType::Custom(other.to_string()),
    };
    Some(TypeName {
      base_type,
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
      location: SourceLocation::dummy(),
    })
  }

  fn parse_function_type(&mut self) -> Option<TypeName> {
    let location = SourceLocation::dummy();
    if !self.consume_prefix("fn (") {
      return None;
    }
    let params_start = self.pos;
    let mut depth = 1usize;
    let mut close = None;
    for (offset, ch) in self.rest().char_indices() {
      match ch {
        '(' => depth += 1,
        ')' => {
          depth -= 1;
          if depth == 0 {
            close = Some(self.pos + offset);
            break;
          }
        }
        _ => {}
      }
    }
    let close = close?;
    let params_end = close;
    let params_region = &self.input[params_start..params_end];
    self.pos = close + 1;
    if !self.consume_prefix(" returns ") {
      return None;
    }

    let mut parameters = Vec::new();
    let trimmed = params_region.trim();
    if !trimmed.is_empty() {
      for raw in split_function_params(trimmed) {
        let raw = raw.trim();
        if raw.is_empty() {
          return None;
        }
        let mut parser = RenderedTypeParser::new(raw);
        let type_name = parser.parse_type()?;
        let unit = parser.parse_unit_suffix();
        if parser.pos != raw.len() {
          return None;
        }
        parameters.push(FunctionTypeParameter {
          type_name,
          unit,
          location: location.clone(),
        });
      }
    }

    let return_type = if self.rest().starts_with("nothing")
      && self
        .rest()
        .chars()
        .nth("nothing".len())
        .is_none_or(|ch| !(ch.is_alphanumeric() || ch == '_'))
    {
      self.pos += "nothing".len();
      ReturnType {
        kind: ReturnTypeKind::Nothing,
        location: location.clone(),
      }
    } else {
      let type_name = self.parse_type()?;
      ReturnType {
        kind: ReturnTypeKind::Type(type_name),
        location: location.clone(),
      }
    };
    let return_unit = self.parse_unit_suffix();

    let signature = FunctionType {
      parameters,
      return_type,
      return_unit,
      location: location.clone(),
    };
    Some(TypeName {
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
}

/// Parse a rendered function type string (`fn (params) returns ret`) into a
/// `TypeName`. Returns `None` for any other spelling or a malformed string.
pub fn parse_function_type_name(type_str: &str) -> Option<TypeName> {
  let trimmed = type_str.trim();
  if !trimmed.starts_with("fn (") {
    return None;
  }
  let mut parser = RenderedTypeParser::new(trimmed);
  let ty = parser.parse_type()?;
  if parser.pos != trimmed.len() {
    return None;
  }
  Some(ty)
}

/// Convert a function type string into its structured parameter/return view.
pub fn parse_function_type_info(type_str: &str) -> Option<FunctionTypeInfo> {
  let ty = parse_function_type_name(type_str)?;
  let sig = ty.function_signature?;
  let parameters = sig
    .parameters
    .iter()
    .map(|param| {
      (
        TypeInference::type_name_to_string(&param.type_name),
        param.unit.as_ref().map(|unit| unit.raw.clone()),
      )
    })
    .collect();
  let (return_type, return_unit) = match &sig.return_type.kind {
    ReturnTypeKind::Nothing => (None, sig.return_unit.as_ref().map(|unit| unit.raw.clone())),
    ReturnTypeKind::Type(ret) => (
      Some(TypeInference::type_name_to_string(ret)),
      sig.return_unit.as_ref().map(|unit| unit.raw.clone()),
    ),
  };
  Some(FunctionTypeInfo {
    parameters,
    return_type,
    return_unit,
  })
}

/// Compare two optional unit spellings, normalising equivalent units (`<J>` ≡
/// `<kg*m^2/s^2>`).
fn unit_spellings_equivalent(a: &Option<String>, b: &Option<String>) -> bool {
  match (a, b) {
    (None, None) => true,
    (Some(ua), Some(ub)) => NormalizedUnit::parse(ua) == NormalizedUnit::parse(ub),
    _ => false,
  }
}

/// Split a rendered lexicon type string into its key and value spellings.
pub fn lexicon_type_parts(type_str: &str) -> Option<(&str, &str)> {
  type_str.strip_prefix("lexicon of ")?.split_once(" to ")
}

/// The keyword of a non-owning wrapper in a rendered type string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReferenceWrapperKind {
  /// `ref of T` / `readonly ref of T`.
  Ref,
  /// `view of T` / `readonly view of T`.
  View,
}

/// Which operations a reference wrapper permits (LDP-0012 §3.3.5, LDP-0013 §3.1.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReferenceCapability {
  /// `readonly ref of T` / `readonly view of T`: reads only.
  ReadOnly,
  /// `ref of T` / `view of T`: reads and writes through the holder.
  Writable,
}

impl ReferenceCapability {
  /// True for the read-only capability.
  pub fn is_readonly(self) -> bool {
    matches!(self, Self::ReadOnly)
  }
}

/// A parsed outermost non-owning wrapper in a rendered type string.
///
/// `ref of T` and `view of T` are distinguished by `kind`; the `readonly`
/// prefix by `capability`. `target` is the complete spelling after `... of `,
/// which may itself be another wrapper (`ref of view of T` yields
/// `kind = Ref`, `target = "view of T"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReferenceWrapper<'a> {
  /// The wrapper keyword.
  pub kind: ReferenceWrapperKind,
  /// Whether the wrapper is `readonly`.
  pub capability: ReferenceCapability,
  /// The target type spelling after the wrapper prefix.
  pub target: &'a str,
}

impl<'a> ReferenceWrapper<'a> {
  /// True when the wrapper is read-only.
  pub fn is_readonly(&self) -> bool {
    self.capability.is_readonly()
  }

  /// The target type spelling after the wrapper prefix.
  pub fn target_type(&self) -> &'a str {
    self.target
  }
}

/// How a reference target is represented and constrained (LDP-0013 §3.1.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReferenceTargetKind {
  /// A non-optional count-carrying target: `array of T`, `text`, or `binary`.
  CountCarrying,
  /// A storage-slot target: numeric scalars, `bool`, `byte`, `char`, `pointer`,
  /// structs, enums, optionals (including optional arrays), and lexicons.
  Storage,
}

/// Parse the outermost `ref of` / `view of` wrapper (with optional `readonly`).
///
/// Returns `None` for owning type spellings. Nested wrappers stay in `target`;
/// call the parser again on `target` to inspect a chain. This helper is
/// structural: it does not use `is_optional_type` or `is_lexicon_type_str`, so
/// a suffix (`?`) or a lexicon target cannot confuse the classification.
pub fn parse_reference_wrapper(type_str: &str) -> Option<ReferenceWrapper<'_>> {
  if let Some(target) = type_str.strip_prefix("readonly ref of ") {
    return Some(ReferenceWrapper {
      kind: ReferenceWrapperKind::Ref,
      capability: ReferenceCapability::ReadOnly,
      target,
    });
  }
  if let Some(target) = type_str.strip_prefix("readonly view of ") {
    return Some(ReferenceWrapper {
      kind: ReferenceWrapperKind::View,
      capability: ReferenceCapability::ReadOnly,
      target,
    });
  }
  if let Some(target) = type_str.strip_prefix("ref of ") {
    return Some(ReferenceWrapper {
      kind: ReferenceWrapperKind::Ref,
      capability: ReferenceCapability::Writable,
      target,
    });
  }
  type_str
    .strip_prefix("view of ")
    .map(|target| ReferenceWrapper {
      kind: ReferenceWrapperKind::View,
      capability: ReferenceCapability::Writable,
      target,
    })
}

/// True when the rendered type has a top-level reference or view wrapper.
pub fn is_reference_type_str(type_str: &str) -> bool {
  parse_reference_wrapper(type_str).is_some()
}

/// Extract the target of the outermost reference wrapper, if any.
pub fn reference_target_type(type_str: &str) -> Option<&str> {
  parse_reference_wrapper(type_str).map(|wrapper| wrapper.target)
}

/// Classify a reference target spelling as count-carrying or storage-slot.
///
/// Optional targets (including optional arrays) are storage slots: an absent
/// optional has no descriptor to copy. A lexicon is always a storage-slot
/// target. `text` and `binary` are recognized as whole spellings, not by a
/// substring test, so `lexicon of text to …` is not mistaken for `text`.
pub fn classify_reference_target(target_type: &str) -> ReferenceTargetKind {
  let target = target_type.trim();
  if is_lexicon_type_str(target) {
    return ReferenceTargetKind::Storage;
  }
  if is_optional_owning_type(target) {
    return ReferenceTargetKind::Storage;
  }
  if is_array_type_str(target) || target == "text" || target == "binary" {
    return ReferenceTargetKind::CountCarrying;
  }
  ReferenceTargetKind::Storage
}

/// Split an array type spelling (`array of E` / `ND array of E`) into its
/// element spelling. Returns `None` for every non-array spelling.
fn split_array_spelling(type_str: &str) -> Option<&str> {
  let type_str = type_str.trim();
  if let Some(element) = type_str.strip_prefix("array of ") {
    return Some(element);
  }
  let (digits, element) = type_str.split_once("D array of ")?;
  if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
    return None;
  }
  let mut rank: u64 = 0;
  for byte in digits.bytes() {
    rank = rank.checked_mul(10)?.checked_add(u64::from(byte - b'0'))?;
  }
  (rank > 0).then_some(element)
}

/// Whether the *element* spelling of an array consumes trailing `?` markers
/// as part of its own type, rather than leaving them for the enclosing array.
///
/// In the grammar an array element cannot itself carry an optional marker; a
/// uniform `T?` suffix binds to the array. The exception is an element that is
/// a lexicon or a reference wrapper: `array of lexicon of text to i64?` has an
/// optional lexicon *value*, and `array of ref of i32?` has an optional
/// reference *target*. Those markers are not the array's own.
fn array_element_consumes_trailing_optional(element: &str) -> bool {
  let element = element.trim();
  if parse_reference_wrapper(element).is_some() || is_lexicon_type_str(element) {
    return true;
  }
  split_array_spelling(element).is_some_and(array_element_consumes_trailing_optional)
}

/// Classify the target of a reference/view type string. Returns `None` when
/// `type_str` is not a reference/view type.
pub fn reference_target_kind(type_str: &str) -> Option<ReferenceTargetKind> {
  parse_reference_wrapper(type_str).map(|wrapper| classify_reference_target(wrapper.target))
}

/// True when `type_str` is an owning optional spelling (`T?`).
///
/// This is structural: a reference (`ref of T?`), a view, or a lexicon whose
/// value type is optional (`lexicon of text to T?`) is not itself an optional
/// value, even though its rendered spelling ends in `?`.
pub fn is_optional_owning_type(type_str: &str) -> bool {
  let type_str = type_str.trim();
  if parse_reference_wrapper(type_str).is_some() || is_lexicon_type_str(type_str) {
    return false;
  }
  if let Some(element) = split_array_spelling(type_str)
    && array_element_consumes_trailing_optional(element)
  {
    return false;
  }
  TypeInference::is_optional_type(type_str)
}

/// True when the target of a reference type is optional (`ref of i32?`), or
/// `None` when `type_str` is not a reference type. `is_optional_type` itself
/// stays strictly about owning spellings.
pub fn reference_target_is_optional(type_str: &str) -> Option<bool> {
  parse_reference_wrapper(type_str).map(|wrapper| is_optional_owning_type(wrapper.target))
}

/// True when `type_str` is optional either directly or as a reference target.
pub fn is_optional_type_through_reference(type_str: &str) -> bool {
  match parse_reference_wrapper(type_str) {
    Some(wrapper) => is_optional_owning_type(wrapper.target),
    None => is_optional_owning_type(type_str),
  }
}

/// True when the target of a reference type is a lexicon.
pub fn reference_target_is_lexicon(type_str: &str) -> Option<bool> {
  parse_reference_wrapper(type_str).map(|wrapper| is_lexicon_type_str(wrapper.target))
}

/// True when `type_str` is a lexicon either directly or as a reference target.
pub fn is_lexicon_type_str_through_reference(type_str: &str) -> bool {
  match parse_reference_wrapper(type_str) {
    Some(wrapper) => is_lexicon_type_str(wrapper.target),
    None => is_lexicon_type_str(type_str),
  }
}

/// Split a reference-to-lexicon type string into its key and value spellings.
pub fn reference_lexicon_type_parts(type_str: &str) -> Option<(&str, &str)> {
  let target = reference_target_type(type_str)?;
  lexicon_type_parts(target)
}

/// Type inference for expressions
pub struct TypeInference;

impl TypeInference {
  /// Split a rendered type string into its reference capability and target.
  ///
  /// `readonly ref of T` yields `(true, "T")`; `ref of T` yields
  /// `(false, "T")`. Any other spelling returns `None`. Only the direct prefix
  /// is recognised; a reference nested in an array element is rejected in
  /// semantic analysis, so no caller needs to search deeper (LDP-0003 §3.1.4,
  /// §8.1.2).
  pub fn strip_reference_prefix(type_str: &str) -> Option<(bool, &str)> {
    let wrapper = parse_reference_wrapper(type_str)?;
    if wrapper.kind != ReferenceWrapperKind::Ref {
      return None;
    }
    Some((wrapper.is_readonly(), wrapper.target))
  }

  /// True when the rendered type string itself is a reference type.
  ///
  /// The check is a direct prefix test: a reference may not appear as an array
  /// element, so a nested occurrence is a rejected type rather than one that
  /// needs to be detected here.
  pub fn type_string_contains_reference(type_str: &str) -> bool {
    Self::strip_reference_prefix(type_str).is_some()
  }

  /// Rank of a rendered dynamic-array type string.
  ///
  /// `array of i32` is rank 1 and `2D array of f64` is rank 2. Returns `None`
  /// for every other spelling.
  pub fn dynamic_array_rank(type_str: &str) -> Option<u64> {
    Self::split_dynamic_array(type_str).map(|(rank, _)| rank)
  }

  /// Element type of a rendered dynamic-array type string.
  ///
  /// `array of i32` yields `i32` and `2D array of f64` yields `f64`. Extents are
  /// values, not part of the type, so `array of i32 of 5 elements` renders
  /// without them. Returns `None` for a non-dynamic spelling.
  pub fn dynamic_array_element_type(type_str: &str) -> Option<&str> {
    Self::split_dynamic_array(type_str).map(|(_, element)| element)
  }

  /// The type a chain of indices reaches, as a rendered type string.
  ///
  /// Each dynamic-array layer has a rank `r`. Consuming `i` indices from a
  /// rank-`r` layer yields a rank-`r - i` array when `i < r` (a rectangular
  /// partial index, LDP-0003 §2.1.7) and descends to the element when `i >= r`,
  /// continuing with any remaining indices. A scalar stops the walk. A leading
  /// reference is read through: indexing a reference yields the target's
  /// element or sub-array, not another reference.
  pub fn index_result_type(type_str: &str, index_count: usize) -> String {
    let mut current = match Self::strip_reference_prefix(type_str) {
      Some((_, inner)) => inner,
      None => type_str,
    };
    let mut remaining = index_count;
    while remaining > 0 {
      let Some((rank, element)) = Self::split_dynamic_array(current) else {
        break;
      };
      let rank = rank as usize;
      if remaining < rank {
        return Self::render_array_type(rank - remaining, element);
      }
      remaining -= rank;
      current = element;
    }
    current.to_string()
  }

  /// Render a dynamic-array type with the given rank and element spelling.
  pub fn render_array_type(rank: usize, element: &str) -> String {
    if rank <= 1 {
      format!("array of {element}")
    } else {
      format!("{rank}D array of {element}")
    }
  }

  /// Split a rendered dynamic-array type into its rank and its element spelling.
  ///
  /// Both spellings are handled: `array of T` is rank 1 and `ND array of T` is
  /// rank N. A reference to an array is split through its wrapper, so reads
  /// (`m[1]`, `.elements`, `size of`) treat a reference like its target
  /// (LDP-0003 §3.1.4). Anything that is not a dynamic-array type returns
  /// `None`.
  fn split_dynamic_array(type_str: &str) -> Option<(u64, &str)> {
    let type_str = match Self::strip_reference_prefix(type_str) {
      Some((_, inner)) => inner,
      None => type_str,
    };
    if let Some(inner) = type_str.strip_prefix("array of ") {
      return Some((1, inner));
    }
    let (digits, element) = type_str.split_once("D array of ")?;
    // The rank token is ASCII digits; anything else means this is not a
    // dynamic-array spelling. Parsing by hand keeps a malformed prefix from
    // being reported as an error: "not a rank" is an answer, not a failure.
    let mut rank: u64 = 0;
    for byte in digits.bytes() {
      if !byte.is_ascii_digit() {
        return None;
      }
      rank = rank.checked_mul(10)?.checked_add(u64::from(byte - b'0'))?;
    }
    if rank == 0 {
      return None;
    }
    Some((rank, element))
  }

  // Convert a BaseType to its string representation.
  pub fn base_type_to_string(base_type: &BaseType) -> String {
    match base_type {
      BaseType::U8 => "u8".to_string(),
      BaseType::I8 => "i8".to_string(),
      BaseType::U16 => "u16".to_string(),
      BaseType::I16 => "i16".to_string(),
      BaseType::U32 => "u32".to_string(),
      BaseType::I32 => "i32".to_string(),
      BaseType::U64 => "u64".to_string(),
      BaseType::I64 => "i64".to_string(),
      BaseType::F16 => "f16".to_string(),
      BaseType::F32 => "f32".to_string(),
      BaseType::F64 => "f64".to_string(),
      BaseType::Text => "text".to_string(),
      BaseType::Bool => "bool".to_string(),
      BaseType::Byte => "byte".to_string(),
      BaseType::Char => "char".to_string(),
      BaseType::Pointer => "pointer".to_string(),
      BaseType::Function => "fn".to_string(),
      BaseType::Custom(name) => name.clone(),
    }
  }

  /// Convert a TypeName to its string representation.
  /// Produces format: base_type (no dims) or base_type[dim1][dim2]... (with dims)
  pub fn type_name_to_string(type_name: &TypeName) -> String {
    let _base = match &type_name.base_type {
      BaseType::U8 => "u8".to_string(),
      BaseType::I8 => "i8".to_string(),
      BaseType::U16 => "u16".to_string(),
      BaseType::I16 => "i16".to_string(),
      BaseType::U32 => "u32".to_string(),
      BaseType::I32 => "i32".to_string(),
      BaseType::U64 => "u64".to_string(),
      BaseType::I64 => "i64".to_string(),
      BaseType::F16 => "f16".to_string(),
      BaseType::F32 => "f32".to_string(),
      BaseType::F64 => "f64".to_string(),
      BaseType::Text => "text".to_string(),
      BaseType::Bool => "bool".to_string(),
      BaseType::Byte => "byte".to_string(),
      BaseType::Char => "char".to_string(),
      BaseType::Pointer => "pointer".to_string(),
      BaseType::Function => "fn".to_string(),
      BaseType::Custom(name) => name.clone(),
    };

    Self::type_name_to_string_with_dimensions(type_name)
  }

  /// Convert a TypeName to its string representation with array information.
  /// For the dynamic spellings this is `array of T` / `ND array of T`; a nested
  /// jagged element keeps its own spelling, so `array of array of i32` renders
  /// as itself (LDP-0003 §2.1.12).
  pub fn type_name_to_string_with_dimensions(type_name: &TypeName) -> String {
    let body = if let Some(signature) = &type_name.function_signature {
      Self::render_function_type(signature)
    } else if let Some(element) = &type_name.array_element {
      let elem = Self::type_name_to_string(element);
      let prefix = if type_name.rank > 1 {
        format!("{}D ", type_name.rank)
      } else {
        String::new()
      };
      let mut s = format!("{}array of {}", prefix, elem);
      for _ in 0..type_name.optional_depth {
        s.push('?');
      }
      s
    } else if let Some(value) = &type_name.lexicon_value {
      let key = match &type_name.lexicon_key {
        Some(key) => Self::type_name_to_string(key),
        None => unreachable!("lexicon TypeName with a value type must carry a key type"),
      };
      let value = Self::type_name_to_string(value);
      let mut s = format!("lexicon of {key} to {value}");
      for _ in 0..type_name.optional_depth {
        s.push('?');
      }
      s
    } else {
      // Extents are values, not part of the type, so the rendering carries the
      // element and the rank only (LDP-0003 §2.1.10, §2.1.12).
      let base = match &type_name.base_type {
        BaseType::U8 => "u8".to_string(),
        BaseType::I8 => "i8".to_string(),
        BaseType::U16 => "u16".to_string(),
        BaseType::I16 => "i16".to_string(),
        BaseType::U32 => "u32".to_string(),
        BaseType::I32 => "i32".to_string(),
        BaseType::U64 => "u64".to_string(),
        BaseType::I64 => "i64".to_string(),
        BaseType::F16 => "f16".to_string(),
        BaseType::F32 => "f32".to_string(),
        BaseType::F64 => "f64".to_string(),
        BaseType::Text => "text".to_string(),
        BaseType::Bool => "bool".to_string(),
        BaseType::Byte => "byte".to_string(),
        BaseType::Char => "char".to_string(),
        BaseType::Pointer => "pointer".to_string(),
        BaseType::Function => "fn".to_string(),
        BaseType::Custom(name) => name.clone(),
      };

      let mut result = base;
      for _ in 0..type_name.optional_depth {
        result.push('?');
      }
      result
    };

    // Render the ownership wrapper chain, if any (LDP-0003 §4.2.11). The chain
    // is outermost-first, so applying it in reverse rebuilds `ref of view of T`
    // (and rejected nesting such as `ref of ref of T`) with each wrapper's own
    // keyword and `readonly` capability.
    let chain = type_name.ownership_chain();
    if chain.is_empty() {
      return body;
    }
    let mut rendered = body;
    for wrapper in chain.iter().rev() {
      let (keyword, readonly) = match wrapper {
        TypeOwnership::Owned => continue,
        TypeOwnership::Ref { readonly } => ("ref", *readonly),
        TypeOwnership::View { readonly } => ("view", *readonly),
      };
      let prefix = if readonly {
        format!("readonly {keyword} of ")
      } else {
        format!("{keyword} of ")
      };
      rendered = format!("{prefix}{rendered}");
    }
    rendered
  }

  /// Render a function type signature as `fn (T in <u>, ...) returns R in <u>`.
  pub fn render_function_type(signature: &FunctionType) -> String {
    let parameters = signature
      .parameters
      .iter()
      .map(|param| {
        let ty = Self::type_name_to_string(&param.type_name);
        match &param.unit {
          Some(unit) => format!("{ty} in {}", unit.raw),
          None => ty,
        }
      })
      .collect::<Vec<_>>()
      .join(", ");
    let return_type = match &signature.return_type.kind {
      ReturnTypeKind::Nothing => "nothing".to_string(),
      ReturnTypeKind::Type(ret) => {
        let ty = Self::type_name_to_string(ret);
        match &signature.return_unit {
          Some(unit) => format!("{ty} in {}", unit.raw),
          None => ty,
        }
      }
    };
    format!("fn ({parameters}) returns {return_type}")
  }

  /// Check if a type string represents an optional type (ends with `?`).
  pub fn is_optional_type(type_str: &str) -> bool {
    type_str.ends_with('?')
  }

  /// Whether a `TypeName` is an aggregate that is deep-copied when passed by
  /// value: `text`, an array, or a user-defined struct/enum. Optionals classify
  /// by their inner type (`text?` is aggregate, `i32?` is not).
  pub fn is_aggregate(type_name: &TypeName) -> bool {
    // A reference is an 8-byte pointer to a descriptor copy (LDP-0003 §3.1.4),
    // so passing one by value copies nothing bulky and the aggregate warning
    // does not apply.
    if type_name.is_reference() {
      return false;
    }
    // Every array spelling carries its element in `array_element`.
    if type_name.is_array() {
      return true;
    }
    matches!(type_name.base_type, BaseType::Text | BaseType::Custom(_))
  }

  /// Get the inner type of an optional type by stripping the trailing `?`.
  /// Returns the original type string if the type is not optional.
  pub fn optional_inner_type(type_str: &str) -> &str {
    type_str.strip_suffix('?').unwrap_or(type_str)
  }

  /// Check if two types are compatible (for assignment without explicit conversion).
  /// Types must match exactly; implicit conversions are not allowed.
  /// Exception: numeric literals are flexible and infer their type from context.
  /// Exception: optional types accept their inner concrete type (T → T? coercion).
  /// Comparison is case-insensitive to handle type name variations.
  pub fn types_compatible(lhs_type: &str, rhs_type: &str) -> bool {
    // Exact match always compatible (case-insensitive)
    if lhs_type.to_lowercase() == rhs_type.to_lowercase() {
      return true;
    }
    // Function types are structural: both sides must name the same signature.
    if let (Some(lhs_fn), Some(rhs_fn)) = (
      parse_function_type_info(lhs_type),
      parse_function_type_info(rhs_type),
    ) {
      if lhs_fn.parameters.len() != rhs_fn.parameters.len()
        || !unit_spellings_equivalent(&lhs_fn.return_unit, &rhs_fn.return_unit)
      {
        return false;
      }
      let params_match = lhs_fn.parameters.iter().zip(rhs_fn.parameters.iter()).all(
        |((lhs_ty, lhs_unit), (rhs_ty, rhs_unit))| {
          Self::types_compatible(lhs_ty, rhs_ty)
            && Self::types_compatible(rhs_ty, lhs_ty)
            && unit_spellings_equivalent(lhs_unit, rhs_unit)
        },
      );
      let returns_match = match (&lhs_fn.return_type, &rhs_fn.return_type) {
        (None, None) => true,
        (Some(lhs_ret), Some(rhs_ret)) => {
          Self::types_compatible(lhs_ret, rhs_ret) && Self::types_compatible(rhs_ret, lhs_ret)
        }
        _ => false,
      };
      return params_match && returns_match;
    }
    // Reference variance (LDP-0003 §3.1.4): a writable reference may be used
    // where a `readonly` one is expected, never the other way round. An owning
    // array and a reference never convert implicitly.
    if let (Some((lhs_readonly, lhs_inner)), Some((rhs_readonly, rhs_inner))) = (
      Self::strip_reference_prefix(lhs_type),
      Self::strip_reference_prefix(rhs_type),
    ) {
      return (!rhs_readonly || lhs_readonly) && lhs_inner.eq_ignore_ascii_case(rhs_inner);
    }
    // Optional type coercion: a concrete T wraps into T?. The reverse is
    // not implicit: an optional T? requires `has value` / `value of` before
    // it can be used as T. A lexicon whose value type is optional is not an
    // optional lexicon, so use the structural predicate here.
    if is_optional_owning_type(lhs_type) {
      let lhs_inner = Self::optional_inner_type(lhs_type);
      if lhs_inner.to_lowercase() == rhs_type.to_lowercase() {
        return true;
      }
    }
    // Empty array type compatible with any array type (for array literal inference)
    if ((is_array_type_str(lhs_type)) && rhs_type == "[]")
      || (lhs_type == "[]" && (is_array_type_str(rhs_type)))
    {
      return true;
    }

    false
  }

  /// Check if a type string is a numeric type (case-insensitive).
  pub fn is_numeric_type(type_str: &str) -> bool {
    let normalized = type_str.to_lowercase();
    matches!(
      normalized.as_str(),
      "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f16" | "f32" | "f64"
    )
  }
}

/// Type checking operations for expressions
pub struct TypeChecker;

impl TypeChecker {
  /// Check if expression is a numeric value (literal or arithmetic expression) that can infer its type from context.
  /// This includes:
  /// - Direct numeric literals
  /// - Grouped/parenthesized numeric expressions
  /// - Binary arithmetic operations (which produce numeric results)
  /// - Unary operations on numeric values (except logical NOT)
  /// - Introspection operations that return numeric types (`size of`)
  pub fn is_numeric_valued(expr: &Expr) -> bool {
    match expr {
      // Direct numeric literals
      Expr::IntLiteral(_) | Expr::UintLiteral(_) | Expr::FloatLiteral(_) | Expr::HexLiteral(_) => {
        true
      }
      Expr::Grouped(inner) => Self::is_numeric_valued(inner),
      // Arithmetic expressions
      Expr::Binary(bin) => matches!(
        bin.operator,
        BinaryOp::Add
          | BinaryOp::Sub
          | BinaryOp::Mul
          | BinaryOp::Div
          | BinaryOp::Mod
          | BinaryOp::Pow
      ),
      // Unary operations
      Expr::Unary(un) => match un.operator {
        UnaryOp::Not => false,
        UnaryOp::TypeOf | UnaryOp::UnitOf => false, // String results
        UnaryOp::SizeOf => true,                    // Returns numeric u64
        UnaryOp::Neg | UnaryOp::Invert => Self::is_numeric_valued(&un.operand),
        _ => false,
      },
      _ => false,
    }
  }

  /// Check if an expression is a numeric *literal* or numeric *introspection*
  /// (`size of`) that can infer its type from an assignment
  /// context, possibly parenthesized or negated.
  ///
  /// Unlike [`Self::is_numeric_valued`], this deliberately excludes binary
  /// arithmetic: the result type of `x + y` is already determined by its
  /// operands (e.g. `u64` when `x` and `y` are `u64`), so it must not be
  /// silently coerced to a different numeric type on assignment.
  pub fn is_numeric_literal_expr(expr: &Expr) -> bool {
    match expr {
      Expr::IntLiteral(_) | Expr::UintLiteral(_) | Expr::FloatLiteral(_) | Expr::HexLiteral(_) => {
        true
      }
      Expr::Grouped(inner) => Self::is_numeric_literal_expr(inner),
      Expr::Unary(un) => match un.operator {
        UnaryOp::SizeOf => true,
        UnaryOp::Neg | UnaryOp::Invert => Self::is_numeric_literal_expr(&un.operand),
        _ => false,
      },
      _ => false,
    }
  }

  /// Check if an expression is (possibly parenthesized) binary arithmetic.
  /// The result type of such an expression is fixed by its operands, so it is
  /// treated differently from a bare literal when checking assignment.
  pub fn is_binary_arithmetic(expr: &Expr) -> bool {
    match expr {
      Expr::Binary(bin) => matches!(
        bin.operator,
        BinaryOp::Add
          | BinaryOp::Sub
          | BinaryOp::Mul
          | BinaryOp::Div
          | BinaryOp::Mod
          | BinaryOp::Pow
      ),
      Expr::Grouped(inner) => Self::is_binary_arithmetic(inner),
      _ => false,
    }
  }

  /// Check if an expression is a floating-point literal (possibly parenthesized
  /// or negated). A float literal may narrow to a smaller float type (precision
  /// loss is by design) but must not be converted to an integer type (that
  /// silently drops the fractional part — the same rule as a float variable).
  pub fn is_float_literal(expr: &Expr) -> bool {
    match expr {
      Expr::FloatLiteral(_) => true,
      Expr::Grouped(inner) => Self::is_float_literal(inner),
      Expr::Unary(un) => matches!(un.operator, UnaryOp::Neg) && Self::is_float_literal(&un.operand),
      _ => false,
    }
  }

  /// Get human-readable operator name for error messages.
  pub fn operator_name(op: &BinaryOp) -> &'static str {
    match op {
      BinaryOp::Add => "addition",
      BinaryOp::Sub => "subtraction",
      BinaryOp::Mul => "multiplication",
      BinaryOp::Div => "division",
      BinaryOp::HadamardDiv => "Hadamard division",
      BinaryOp::Mod => "modulo",
      BinaryOp::Pow => "power",
      BinaryOp::Eq => "equality",
      BinaryOp::NotEq => "inequality",
      BinaryOp::Lt => "less-than",
      BinaryOp::LtEq => "less-than-or-equal",
      BinaryOp::Gt => "greater-than",
      BinaryOp::GtEq => "greater-than-or-equal",
      BinaryOp::And => "logical AND",
      BinaryOp::Or => "logical OR",
      BinaryOp::Xor => "logical XOR",
      BinaryOp::BitAnd => "bitwise AND",
      BinaryOp::BitOr => "bitwise OR",
      BinaryOp::BitXor => "bitwise XOR",
      BinaryOp::UnsignedLeftShift => "unsigned left shift",
      BinaryOp::UnsignedRightShift => "unsigned right shift",
      BinaryOp::SignedLeftShift => "signed left shift",
      BinaryOp::SignedRightShift => "signed right shift",
      BinaryOp::Append => "append",
      BinaryOp::Dot => "dot product",
      BinaryOp::Cross => "cross product",
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parses_reference_wrapper_kind_capability_and_target() {
    let writable = parse_reference_wrapper("ref of array of i32").expect("ref wrapper");
    assert_eq!(writable.kind, ReferenceWrapperKind::Ref);
    assert_eq!(writable.capability, ReferenceCapability::Writable);
    assert!(!writable.is_readonly());
    assert_eq!(writable.target_type(), "array of i32");

    let readonly = parse_reference_wrapper("readonly ref of text").expect("readonly ref wrapper");
    assert_eq!(readonly.kind, ReferenceWrapperKind::Ref);
    assert_eq!(readonly.capability, ReferenceCapability::ReadOnly);
    assert!(readonly.is_readonly());
    assert_eq!(readonly.target_type(), "text");

    let view = parse_reference_wrapper("view of i32").expect("view wrapper");
    assert_eq!(view.kind, ReferenceWrapperKind::View);
    assert_eq!(view.target, "i32");

    assert!(parse_reference_wrapper("i32").is_none());
  }

  #[test]
  fn nested_wrapper_preserves_inner_wrapper_spelling() {
    let outer = parse_reference_wrapper("ref of view of i32").expect("outer wrapper");
    assert_eq!(outer.kind, ReferenceWrapperKind::Ref);
    assert_eq!(outer.target_type(), "view of i32");
    let inner = parse_reference_wrapper(outer.target_type()).expect("inner wrapper");
    assert_eq!(inner.kind, ReferenceWrapperKind::View);
    assert_eq!(inner.target_type(), "i32");
  }

  #[test]
  fn classifies_count_carrying_and_storage_targets() {
    assert_eq!(
      reference_target_kind("ref of array of i32"),
      Some(ReferenceTargetKind::CountCarrying)
    );
    assert_eq!(
      reference_target_kind("ref of text"),
      Some(ReferenceTargetKind::CountCarrying)
    );
    assert_eq!(
      reference_target_kind("ref of binary"),
      Some(ReferenceTargetKind::CountCarrying)
    );
    // An optional target, including an optional array, is addressed through its
    // storage slot rather than a descriptor copy.
    assert_eq!(
      reference_target_kind("ref of array of i32?"),
      Some(ReferenceTargetKind::Storage)
    );
    assert_eq!(
      reference_target_kind("ref of i32?"),
      Some(ReferenceTargetKind::Storage)
    );
    for target in [
      "ref of i32",
      "ref of bool",
      "ref of byte",
      "ref of char",
      "ref of pointer",
      "ref of Point",
      "ref of Color",
      "ref of lexicon of text to i64",
    ] {
      assert_eq!(
        reference_target_kind(target),
        Some(ReferenceTargetKind::Storage),
        "target {target}"
      );
    }
    assert!(reference_target_kind("i32").is_none());
  }

  #[test]
  fn reference_aware_optional_and_lexicon_helpers_do_not_corrupt_owning_helpers() {
    assert!(TypeInference::is_optional_type("i32?"));
    // `is_optional_type` keeps its owning-spelling suffix rule unchanged; a
    // reference-aware caller must use the explicit target helper.
    assert!(TypeInference::is_optional_type("ref of i32?"));
    assert_eq!(reference_target_is_optional("ref of i32?"), Some(true));
    assert_eq!(reference_target_is_optional("ref of i32"), Some(false));
    assert!(is_optional_type_through_reference("ref of i32?"));

    assert!(is_lexicon_type_str("lexicon of text to i64"));
    assert!(!is_lexicon_type_str("ref of lexicon of text to i64"));
    assert_eq!(
      reference_target_is_lexicon("ref of lexicon of text to i64"),
      Some(true)
    );
    assert!(is_lexicon_type_str_through_reference(
      "ref of lexicon of text to i64"
    ));
    assert_eq!(
      reference_lexicon_type_parts("ref of lexicon of text to i64"),
      Some(("text", "i64"))
    );
  }

  #[test]
  fn structural_optional_classification_ignores_nested_optional_values() {
    assert!(is_optional_owning_type("i32?"));
    assert!(is_optional_owning_type("array of i32?"));
    assert!(is_optional_owning_type("2D array of f64?"));
    assert!(!is_optional_owning_type("i32"));
    assert!(!is_optional_owning_type("ref of i32?"));
    assert!(!is_optional_owning_type("readonly ref of array of i32?"));
    assert!(!is_optional_owning_type("lexicon of text to i64?"));
    assert!(!is_optional_owning_type("array of lexicon of text to i64?"));
    assert!(!is_optional_owning_type("array of ref of i32?"));
    assert_eq!(
      reference_target_kind("ref of array of lexicon of text to i64?"),
      Some(ReferenceTargetKind::CountCarrying)
    );
    assert_eq!(
      reference_target_kind("ref of lexicon of text to i64?"),
      Some(ReferenceTargetKind::Storage)
    );
  }
}
