//! Qualified Names and Natural Keys
//!
//! This module provides type-safe representations of qualified names that form the
//! natural composite keys for the redesigned symbol table schema.
//!
//! **Design Philosophy**: No implicit conversions. All qualified names are explicitly constructed
//! with their components, eliminating ID divergence bugs between IR and symbol table.

use std::fmt;

/// Qualified function name: `simple_name + "_" + param_types.join("_")`
///
/// **C Convention**: Parameter-based naming (NO return type), matching C object file conventions.
///
/// **Examples**:
/// - `"sum_i32_i32"` for `sum(a as i32, b as i32) returns i32`
/// - `"abs_f64"` for `abs(x as f64) returns f64`
/// - `"main"` for `main() returns void`
///
/// **Why no return type?**
/// 1. **C Compatibility**: C object files use parameter-based naming
/// 2. **Semantic Principle**: Return type determined by context, not function identity
/// 3. **Duplicate Detection**: Two functions cannot have same name+params with different return types
#[derive(Debug, Clone, Eq, PartialEq, Hash)]
pub struct QualifiedFunctionName(pub String);

impl QualifiedFunctionName {
  /// Construct a qualified function name from simple name and parameter types.
  ///
  /// # Arguments
  /// * `simple_name` - Function name (e.g., "sum", "abs")
  /// * `param_types` - Parameter type strings (e.g., vec!["i32", "i32"])
  ///
  /// # Returns
  /// Qualified name with format: `simple_name` or `simple_name_param1_param2_...`
  ///
  /// # Examples
  /// ```
  /// # use lale::semantic_analysis::QualifiedFunctionName;
  /// let qn = QualifiedFunctionName::new("sum", vec!["i32", "i32"]);
  /// assert_eq!(qn.as_str(), "sum_i32_i32");
  ///
  /// let qn = QualifiedFunctionName::new("main", vec![]);
  /// assert_eq!(qn.as_str(), "main");
  /// ```
  pub fn new(simple_name: &str, param_types: Vec<&str>) -> Self {
    if param_types.is_empty() {
      QualifiedFunctionName(simple_name.to_string())
    } else {
      let components: Vec<String> = param_types
        .iter()
        .map(|ty| Self::sanitize_type_component(ty))
        .collect();
      QualifiedFunctionName(format!("{}_{}", simple_name, components.join("_")))
    }
  }

  /// Construct a qualified name from a full signature: the simple name plus
  /// each parameter's type and optional physical unit.
  ///
  /// Two parameter lists with the same types but different units produce
  /// different names, and units are canonicalized through `NormalizedUnit` so
  /// equivalent spellings (`<J>` and `<kg⋅m²/s²>`) share one signature and one
  /// mangled name. A parameter without a unit produces the same component as
  /// before, so signatures without units keep their existing golden names.
  pub fn from_signature(simple_name: &str, params: &[(String, Option<String>)]) -> Self {
    if params.is_empty() {
      return QualifiedFunctionName(simple_name.to_string());
    }
    let components: Vec<String> = params
      .iter()
      .map(|(ty, unit)| Self::parameter_component(ty, unit.as_deref()))
      .collect();
    QualifiedFunctionName(format!("{}_{}", simple_name, components.join("_")))
  }

  /// Construct a qualified name from AST parameters (type annotations and
  /// units), the canonical path used for definitions, calls, and scopes.
  pub fn from_parameters(simple_name: &str, params: &[crate::ast::Parameter]) -> Self {
    let pairs: Vec<(String, Option<String>)> = params
      .iter()
      .map(|param| {
        (
          super::type_compatibility::TypeInference::type_name_to_string(&param.type_annotation),
          param.unit.as_ref().map(|unit| unit.raw.clone()),
        )
      })
      .collect();
    Self::from_signature(simple_name, &pairs)
  }

  /// The mangled component for one parameter: the sanitized type plus, when a
  /// unit is present, a canonical ASCII-safe unit suffix.
  fn parameter_component(type_name: &str, unit: Option<&str>) -> String {
    let ty = Self::sanitize_type_component(type_name);
    match unit.filter(|raw| !raw.trim().is_empty()) {
      Some(raw) => format!("{ty}__{}", Self::unit_component(raw)),
      None => ty,
    }
  }

  /// Encode a unit as an ASCII-safe suffix built from its normalized base unit
  /// names and exact rational exponents.
  fn unit_component(raw: &str) -> String {
    let normalized = crate::types::NormalizedUnit::parse(raw);
    if normalized.is_unitless() {
      return "unitless".to_string();
    }
    let mut parts: Vec<String> = Vec::new();
    for (base, exp) in normalized.components() {
      let base_key = Self::sanitize_type_component(base);
      let sign = if exp.numerator() < 0 { "m" } else { "p" };
      let numerator = exp.numerator().unsigned_abs();
      parts.push(format!(
        "{base_key}_{sign}{numerator}_{}",
        exp.denominator()
      ));
    }
    format!("unit_{}", parts.join("_"))
  }

  /// Make a parameter type string safe to embed in a function name.
  ///
  /// The IR tokenizer splits on whitespace and on `= : , ( ) { } [ ] < > ; "`,
  /// so a source spelling such as `array of i32` or `2D array of f64`
  /// cannot appear verbatim in a printed function name: the IR would not parse
  /// back, which broke `--roundtrip` for any function taking such a parameter.
  /// Keep ASCII alphanumerics and `_`; replace every other character with `_`
  /// and collapse the resulting runs.
  ///
  /// This is crate-visible because every site that embeds a type string in a
  /// mangled name must agree with this one: the IR definition, the call target,
  /// and the symbol table's key are all built from it.
  pub(crate) fn sanitize_type_component(ty: &str) -> String {
    let mut sanitized = String::with_capacity(ty.len());
    let mut previous_was_separator = false;
    for ch in ty.chars() {
      if ch.is_ascii_alphanumeric() || ch == '_' {
        sanitized.push(ch);
        previous_was_separator = false;
      } else if !previous_was_separator {
        sanitized.push('_');
        previous_was_separator = true;
      }
    }
    sanitized
  }

  /// Extract simple name from qualified name
  ///
  /// Given qualified name, returns the first component before the first underscore,
  /// if parameters follow. If no parameters, returns the entire string.
  ///
  /// # Examples
  /// ```
  /// # use lale::semantic_analysis::QualifiedFunctionName;
  /// let qn = QualifiedFunctionName::from("sum_i32_i32");
  /// assert_eq!(qn.simple_name(), "sum");
  ///
  /// let qn = QualifiedFunctionName::from("main");
  /// assert_eq!(qn.simple_name(), "main");
  /// ```
  pub fn simple_name(&self) -> &str {
    // Find the first '_' and return everything before it
    self.0.split('_').next().unwrap_or(&self.0)
  }

  /// Extract parameter types from qualified name
  ///
  /// Given simple_name and qualified_name, extracts parameter types by removing
  /// the "simple_name_" prefix and splitting on '_'.
  ///
  /// # Arguments
  /// * `simple_name` - The simple name component (needed for anchor point)
  ///
  /// # Returns
  /// Vector of parameter type strings
  ///
  /// # Examples
  /// ```
  /// # use lale::semantic_analysis::QualifiedFunctionName;
  /// let qn = QualifiedFunctionName::from("sum_i32_i32");
  /// assert_eq!(qn.param_types("sum"), vec!["i32", "i32"]);
  ///
  /// let qn = QualifiedFunctionName::from("main");
  /// assert_eq!(qn.param_types("main"), Vec::<String>::new());
  /// ```
  pub fn param_types(&self, simple_name: &str) -> Vec<String> {
    let prefix = format!("{}_", simple_name);
    if let Some(param_str) = self.0.strip_prefix(&prefix) {
      param_str.split('_').map(|s| s.to_string()).collect()
    } else {
      Vec::new()
    }
  }

  /// Get the qualified name as a string slice
  pub fn as_str(&self) -> &str {
    &self.0
  }
}

impl From<String> for QualifiedFunctionName {
  fn from(s: String) -> Self {
    QualifiedFunctionName(s)
  }
}

impl From<&str> for QualifiedFunctionName {
  fn from(s: &str) -> Self {
    QualifiedFunctionName(s.to_string())
  }
}

impl fmt::Display for QualifiedFunctionName {
  fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
    write!(f, "{}", self.0)
  }
}

/// Variable key: composite key `(function_qualified_name, simple_name)`
///
/// **Semantics**:
/// - **Global variable**: `function_qualified_name = None`
/// - **Local variable**: `function_qualified_name = Some("parent_fn_qualified_name")`
///
/// **Design Rationale**:
/// - Ensures uniqueness within scope (global or function-local)
/// - Natural composite key (no synthetic IDs)
/// - Easier to query: "Find all variables in function X"
/// - More normalized design
///
/// **Examples**:
/// ```
/// # use lale::semantic_analysis::VariableKey;
/// // Global variable
/// let key = VariableKey::global("PI");
/// assert_eq!(key.function_qualified_name, None);
/// assert_eq!(key.simple_name, "PI");
///
/// // Local variable
/// let key = VariableKey::local("sum_i32_i32", "buffer");
/// assert_eq!(key.function_qualified_name, Some("sum_i32_i32".to_string()));
/// assert_eq!(key.simple_name, "buffer");
/// ```
#[derive(Debug, Clone, Eq, PartialEq, Hash)]
pub struct VariableKey {
  /// NULL for globals, qualified function name for locals
  pub function_qualified_name: Option<String>,
  /// Variable name (unique within function or globally)
  pub simple_name: String,
}

impl VariableKey {
  /// Construct a global variable key
  pub fn global(simple_name: &str) -> Self {
    VariableKey {
      function_qualified_name: None,
      simple_name: simple_name.to_string(),
    }
  }

  /// Construct a local variable key
  pub fn local(function_qualified_name: &str, simple_name: &str) -> Self {
    VariableKey {
      function_qualified_name: Some(function_qualified_name.to_string()),
      simple_name: simple_name.to_string(),
    }
  }

  /// Check if this is a global variable
  pub fn is_global(&self) -> bool {
    self.function_qualified_name.is_none()
  }

  /// Check if this is a local variable
  pub fn is_local(&self) -> bool {
    self.function_qualified_name.is_some()
  }
}

impl fmt::Display for VariableKey {
  fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
    match &self.function_qualified_name {
      None => write!(f, "{}", self.simple_name),
      Some(fn_name) => write!(f, "{}::{}", fn_name, self.simple_name),
    }
  }
}

/// Qualified type name (simple name only, globally scoped)
///
/// Types are globally scoped with no nesting. The qualified name is simply
/// the simple name since there's no scope to distinguish them.
///
/// **Examples**: `"Point"`, `"text"`, `"RawMemoryRegion"`
#[derive(Debug, Clone, Eq, PartialEq, Hash)]
pub struct QualifiedTypeName(pub String);

impl QualifiedTypeName {
  /// Construct a type definition name
  pub fn new(simple_name: &str) -> Self {
    QualifiedTypeName(simple_name.to_string())
  }

  /// Get the type definition name as a string slice
  pub fn as_str(&self) -> &str {
    &self.0
  }
}

impl From<String> for QualifiedTypeName {
  fn from(s: String) -> Self {
    QualifiedTypeName(s)
  }
}

impl From<&str> for QualifiedTypeName {
  fn from(s: &str) -> Self {
    QualifiedTypeName(s.to_string())
  }
}

impl fmt::Display for QualifiedTypeName {
  fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
    write!(f, "{}", self.0)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  /// Characters the IR tokenizer treats as punctuation or separators. A mangled
  /// name may contain none of them (or whitespace), or the printed IR cannot be
  /// tokenized again.
  const IR_UNSAFE_CHARS: &[char] = &[
    ' ', '\t', '\n', '=', ':', ',', '(', ')', '{', '}', '[', ']', '<', '>', ';', '"',
  ];

  /// Every composite type spelling the front end can hand to a mangled name must
  /// produce a tokenizer-safe component (LDP-0003 `--roundtrip` fix).
  #[test]
  fn test_sanitized_parameter_types_are_ir_safe() {
    for ty in [
      "array of i32",
      "2D array of f64",
      "3D array of i32",
      "ptr<text>",
    ] {
      let mangled = QualifiedFunctionName::new("f", vec![ty]).0;
      assert!(
        !mangled.chars().any(|c| IR_UNSAFE_CHARS.contains(&c)),
        "mangled name '{mangled}' for type '{ty}' contains an IR-unsafe character"
      );
      assert!(
        !mangled.chars().any(char::is_whitespace),
        "mangled name '{mangled}' for type '{ty}' contains whitespace"
      );
    }
  }

  /// Plain types must keep the existing mangling exactly, so golden names such as
  /// `sum_i32_i32` are unchanged.
  #[test]
  fn test_plain_types_keep_the_existing_mangling() {
    assert_eq!(
      QualifiedFunctionName::new("sum", vec!["i32", "i32"]).as_str(),
      "sum_i32_i32"
    );
    assert_eq!(
      QualifiedFunctionName::new("f", vec!["text"]).as_str(),
      "f_text"
    );
    assert_eq!(
      QualifiedFunctionName::new("g", vec!["Point"]).as_str(),
      "g_Point"
    );
  }

  #[test]
  fn test_signature_mangling_includes_units_and_normalizes() {
    let no_unit = QualifiedFunctionName::from_signature("f", &[("f64".to_string(), None)]);
    let metres =
      QualifiedFunctionName::from_signature("f", &[("f64".to_string(), Some("m".to_string()))]);
    let seconds =
      QualifiedFunctionName::from_signature("f", &[("f64".to_string(), Some("s".to_string()))]);
    assert_eq!(no_unit.as_str(), "f_f64");
    assert_ne!(metres.as_str(), no_unit.as_str());
    assert_ne!(metres.as_str(), seconds.as_str());

    // Equivalent unit spellings produce one signature.
    let joule =
      QualifiedFunctionName::from_signature("f", &[("f64".to_string(), Some("J".to_string()))]);
    let base = QualifiedFunctionName::from_signature(
      "f",
      &[("f64".to_string(), Some("kg*m^2/s^2".to_string()))],
    );
    assert_eq!(joule.as_str(), base.as_str());

    // Units never introduce IR-tokenizer punctuation.
    for name in [metres.as_str(), seconds.as_str(), joule.as_str()] {
      assert!(
        !name.chars().any(|c| IR_UNSAFE_CHARS.contains(&c)),
        "mangled name '{name}' contains an IR-unsafe character"
      );
    }
  }

  #[test]
  fn test_qualified_function_name_construction() {
    let qn = QualifiedFunctionName::new("sum", vec!["i32", "i32"]);
    assert_eq!(qn.as_str(), "sum_i32_i32");

    let qn = QualifiedFunctionName::new("abs", vec!["f64"]);
    assert_eq!(qn.as_str(), "abs_f64");

    let qn = QualifiedFunctionName::new("main", vec![]);
    assert_eq!(qn.as_str(), "main");
  }

  #[test]
  fn test_qualified_function_name_simple_name() {
    let qn = QualifiedFunctionName::from("sum_i32_i32");
    assert_eq!(qn.simple_name(), "sum");

    let qn = QualifiedFunctionName::from("main");
    assert_eq!(qn.simple_name(), "main");
  }

  #[test]
  fn test_qualified_function_name_param_extraction() {
    let qn = QualifiedFunctionName::from("sum_i32_i32");
    let params: Vec<String> = qn.param_types("sum");
    assert_eq!(params, vec!["i32".to_string(), "i32".to_string()]);

    let qn = QualifiedFunctionName::from("openFile_text_text");
    let params: Vec<String> = qn.param_types("openFile");
    assert_eq!(params, vec!["text".to_string(), "text".to_string()]);

    let qn = QualifiedFunctionName::from("main");
    let params: Vec<String> = qn.param_types("main");
    assert_eq!(params, Vec::<String>::new());
  }

  #[test]
  fn test_variable_key_global() {
    let key = VariableKey::global("PI");
    assert!(key.is_global());
    assert!(!key.is_local());
    assert_eq!(key.simple_name, "PI");
  }

  #[test]
  fn test_variable_key_local() {
    let key = VariableKey::local("sum_i32_i32", "buffer");
    assert!(!key.is_global());
    assert!(key.is_local());
    assert_eq!(key.simple_name, "buffer");
    assert_eq!(key.function_qualified_name, Some("sum_i32_i32".to_string()));
  }

  #[test]
  fn test_variable_key_display() {
    let global = VariableKey::global("PI");
    assert_eq!(global.to_string(), "PI");

    let local = VariableKey::local("sum_i32_i32", "buffer");
    assert_eq!(local.to_string(), "sum_i32_i32::buffer");
  }

  #[test]
  fn test_type_def_name() {
    let rn = QualifiedTypeName::new("Point");
    assert_eq!(rn.as_str(), "Point");
  }
}
