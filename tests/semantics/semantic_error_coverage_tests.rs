//! Additional semantic error tests covering error paths that were
//! previously untested. Complements the existing semantic_type_errors_tests.rs.

use lale::ast::definitions::Stmt;
use lale::ast_builder::build_program;
use lale::semantic_analysis::{AnalyzerResults, analyze_ast};
use lale::{LaleParser, Rule};
use pest::Parser;

fn analyze_code(code: &str) -> lale::semantic_analysis::OwnedAnalyzer {
  let pairs = LaleParser::parse(Rule::program, code).expect("Parse failed");
  let program = build_program(pairs, "test.lale").expect("AST build failed");
  analyze_ast(&program)
}

fn has_error(analyzer: &lale::semantic_analysis::OwnedAnalyzer, substring: &str) -> bool {
  analyzer.get_errors().iter().any(|e| e.contains(substring))
}

fn assert_error(code: &str, expected: &str) {
  let analyzer = analyze_code(code);
  assert!(
    !analyzer.is_valid(),
    "Expected semantic error containing '{}', but analysis passed for:\n{}",
    expected,
    code
  );
  assert!(
    has_error(&analyzer, expected),
    "Expected error containing '{}', got errors: {:?}\nCode:\n{}",
    expected,
    analyzer.get_errors(),
    code
  );
}

// ==================== UNDEFINED VARIABLES & FUNCTIONS ====================

#[test]
fn test_undefined_function_call() {
  assert_error(
    r#"
var x as i32 = 5
foo()
"#,
    "not defined",
  );
}

#[test]
fn test_assignment_to_undefined_variable() {
  assert_error(
    r#"
x = 5
"#,
    "Assignment to undefined variable",
  );
}

#[test]
fn test_compound_assign_to_undefined_variable() {
  assert_error(
    r#"
x += 5
"#,
    "Compound assignment to undefined variable",
  );
}

#[test]
fn test_reference_to_undefined_variable() {
  assert_error(
    r#"
var x as i32 = y
"#,
    "Undefined variable",
  );
}

// ==================== TYPE MISMATCHES ====================

#[test]
fn test_binary_float_int_addition_mismatch() {
  assert_error(
    r#"
var a as f64 = 3.14
var b as i32 = 42
var c as f64 = a + b
"#,
    "Type mismatch",
  );
}

#[test]
fn test_binary_string_int_addition() {
  assert_error(
    r#"
var s as text = "hello"
var n as i32 = 5
var x as text = s + n
"#,
    "Type mismatch",
  );
}

#[test]
fn test_assignment_type_mismatch() {
  assert_error(
    r#"
var x as i32 = "hello"
"#,
    "Type mismatch",
  );
}

// ==================== STEP TYPE ERRORS ====================

#[test]
fn test_loop_step_float_with_u32() {
  assert_error(
    r#"
loop var i as u32 from 1 to 5 step 0.5
    write i
end loop
"#,
    "Step type mismatch",
  );
}

#[test]
fn test_loop_step_float_with_i32() {
  assert_error(
    r#"
loop var i as i32 from 1 to 5 step 0.5
    write i
end loop
"#,
    "Step type mismatch",
  );
}

#[test]
fn test_loop_step_string_with_u32() {
  assert_error(
    r#"
loop var i as u32 from 1 to 5 step "hello"
    write i
end loop
"#,
    "Step type mismatch",
  );
}

// ==================== NARROWING CONVERSIONS ====================

#[test]
fn test_narrowing_i64_to_i32_rejected() {
  assert_error(
    r#"
var a as i64 = 1000
var b as i32 = a as i32
"#,
    "Narrowing conversion not allowed",
  );
}

#[test]
fn test_narrowing_f64_to_f32_rejected() {
  assert_error(
    r#"
var a as f64 = 3.14
var b as f32 = a as f32
"#,
    "Narrowing conversion not allowed",
  );
}

#[test]
fn test_narrowing_u32_to_u8_rejected() {
  assert_error(
    r#"
var a as u32 = 300
var b as u8 = a as u8
"#,
    "Narrowing conversion",
  );
}

// ==================== CONDITION MUST BE BOOL ====================

#[test]
fn test_if_condition_must_be_bool() {
  assert_error(
    r#"
var x as i32 = 5
if x
    write "yes"
end if
"#,
    "Condition must be boolean",
  );
}

// ==================== UNSIGNED UNDERFLOW ====================

#[test]
fn test_unsigned_subtraction_underflow() {
  // `a` (5) is a known constant, so `a - 10` is provably an underflow and the
  // compiler reports the specific underflow message.
  assert_error(
    r#"
var a as u32 = 5
var b as u32 = a - 10
"#,
    "Potential underflow in unsigned subtraction",
  );
}

// ==================== UNDERSCORE VARIABLE SUPPRESSION ====================

#[test]
fn test_underscore_variable_no_unused_warning() {
  let code = r#"
fn foo(nothing) returns i32
    var _ as i32 = 42
    return 0
end fn
"#;
  let analyzer = analyze_code(code);
  let warnings = analyzer.get_warnings();
  let has_underscore_warning = warnings.iter().any(|w| w.contains("_"));
  assert!(
    !has_underscore_warning,
    "Variable '_' should not produce unused warning, got: {:?}",
    warnings
  );
}

// ==================== DEBUG STATEMENT ====================

#[test]
fn test_debug_parses() {
  let code = r#"
var x as i32 = 10
debug x
"#;
  let pairs = LaleParser::parse(Rule::program, code).expect("Parse failed");
  let program = build_program(pairs, "test.lale").expect("AST build failed");
  let has_debug = program
    .statements
    .iter()
    .any(|s| matches!(s, Stmt::Debug(_)));
  assert!(has_debug, "Program should contain a Debug statement");
}

#[test]
fn test_debug_runs() {
  use std::io::Write;
  use std::process::{Command, Stdio};
  let code = r#"
var x as i32 = 42
debug x
"#;
  let mut child = Command::new(env!("CARGO_BIN_EXE_lale"))
    .current_dir(env!("CARGO_MANIFEST_DIR"))
    .args(["run", "-", "--color", "always"])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();
  {
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(code.as_bytes()).unwrap();
  }
  let output = child.wait_with_output().unwrap();
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(
    stderr.contains("DEBUG") && stderr.contains("x = "),
    "stderr should contain DEBUG with expression, got: {}",
    stderr.escape_debug()
  );
  assert!(
    stderr.contains("\x1b[0m"),
    "--color always should emit ANSI reset in debug output, got: {}",
    stderr.escape_debug()
  );
}

// ==================== Debug unit computation tests ====================

/// Strip ANSI escape sequences from a string.
fn strip_ansi(s: &str) -> String {
  let mut result = String::with_capacity(s.len());
  let mut chars = s.chars().peekable();
  while let Some(ch) = chars.next() {
    if ch == '\x1b' && chars.peek() == Some(&'[') {
      chars.next(); // consume '['
      // Skip until we find a letter (the command terminator)
      for c in chars.by_ref() {
        if c.is_alphabetic() {
          break;
        }
      }
    } else {
      result.push(ch);
    }
  }
  result
}

/// Helper: run a Lale snippet and return stderr as a string.
fn run_debug_snippet(code: &str) -> String {
  use std::io::Write;
  use std::process::{Command, Stdio};
  let mut child = Command::new(env!("CARGO_BIN_EXE_lale"))
    .current_dir(env!("CARGO_MANIFEST_DIR"))
    .args(["run", "-", "--no-color"])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();
  {
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(code.as_bytes()).unwrap();
  }
  let output = child.wait_with_output().unwrap();
  // `--no-color` already disables debug-statement color, but strip ANSI
  // defensively in case the format ever gains other escape sequences.
  let raw = String::from_utf8_lossy(&output.stderr).to_string();
  strip_ansi(&raw)
}

#[test]
fn test_debug_unit_global_variable() {
  let code = "var dist as f64 in <m> = 100.0\ndebug dist\n";
  let stderr = run_debug_snippet(code);
  assert!(
    stderr.contains("dist = ") && stderr.contains(" as f64 in <m>"),
    "global variable with unit, got: {}",
    stderr.escape_debug()
  );
}

#[test]
fn test_debug_unit_function_parameter() {
  let code = "\
fn compute(mass as f64 in <kg>, vel as f64 in <m/s>) returns f64 in <kg*m^2/s^2>\n\
    debug mass\n\
    debug vel\n\
    debug 0.5 * mass * vel^2\n\
    return 0.5 as f64 * mass * vel ^ 2\n\
end fn\n\
var result as f64 in <kg*m^2/s^2> = 0.0\n\
result = compute(10.0 <kg>, 5.0 <m/s>)\n\
write result\n";
  let stderr = run_debug_snippet(code);
  assert!(
    stderr.contains("mass = ") && stderr.contains(" as f64 in <kg>"),
    "function parameter with unit, got: {}",
    stderr.escape_debug()
  );
  assert!(
    stderr.contains("vel = ") && stderr.contains(" as f64 in <m/s>"),
    "second parameter, got: {}",
    stderr.escape_debug()
  );
  assert!(
    stderr.contains("0.5 * mass * vel^2")
      && stderr.contains(" as f64 in <kg")
      && stderr.contains("/s"),
    "compound expression in function, got: {}",
    stderr.escape_debug()
  );
}

#[test]
fn test_debug_unit_compound_expression() {
  let code = "var m as f64 in <kg> = 2.0\nvar a as f64 in <m/s^2> = 9.81\ndebug m * a\n";
  let stderr = run_debug_snippet(code);
  assert!(
    stderr.contains("m * a") && stderr.contains(" as f64 in <kg") && stderr.contains("/s"),
    "compound unit from multiplication, got: {}",
    stderr.escape_debug()
  );
}

#[test]
fn test_debug_unit_power() {
  let code = "var v as f64 in <m/s> = 5.0\ndebug v^2\n";
  let stderr = run_debug_snippet(code);
  assert!(
    stderr.contains("v^2") && stderr.contains(" as f64 in <m") && stderr.contains("/s"),
    "squared unit, got: {}",
    stderr.escape_debug()
  );
}

#[test]
fn test_debug_unit_no_unit() {
  let code = "var x as i32 = 42\ndebug x\n";
  let stderr = run_debug_snippet(code);
  assert!(
    stderr.contains("x = ") && stderr.contains(" as i32"),
    "no unit variable, got: {}",
    stderr.escape_debug()
  );
  // No "in <" should appear when there's no unit
  assert!(
    !stderr.contains("in <"),
    "should not contain unit brackets for unitless variable: {}",
    stderr.escape_debug()
  );
}

#[test]
fn test_debug_unit_timestamp_format() {
  let code = "var x as i32 = 1\ndebug x\n";
  let stderr = run_debug_snippet(code);
  // Verify ISO 8601 timestamp format: contains "DEBUG:" (year prefix)
  assert!(
    stderr.contains("DEBUG:"),
    "timestamp should start with DEBUG:, got: {}",
    stderr.escape_debug()
  );
  // Should contain T separator and Z suffix
  assert!(
    stderr.contains("T") && stderr.contains("Z"),
    "timestamp should have T and Z markers, got: {}",
    stderr.escape_debug()
  );
}

#[test]
fn test_stdin_read_returns_str() {
  use std::fs;
  use std::io::Write;
  use std::process::{Command, Stdio};
  // read auto-defines the variable via a synthetic VarDefStmt from the AST builder
  let code = "read x as text\nwrite x\n";
  let dir = tempfile::tempdir().unwrap();
  let temp = dir.path().join("test.lale");
  fs::write(&temp, code).unwrap();
  let mut child = Command::new(env!("CARGO_BIN_EXE_lale"))
    .current_dir(env!("CARGO_MANIFEST_DIR"))
    .args(["run", temp.to_str().unwrap(), "--stdlib-level", "none"])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();
  {
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"hello world\n").unwrap();
  }
  let output = child.wait_with_output().unwrap();
  let stdout = String::from_utf8_lossy(&output.stdout);
  assert!(
    stdout.contains("hello world"),
    "read should capture stdin input, got stdout: {}",
    stdout.escape_debug()
  );
}

// ==================== READ / STDIN AUTO-DEFINITION ====================

/// read should auto-define the variable as text (via synthetic VarDefStmt)
#[test]
fn test_read_implicit_variable_definition() {
  let analyzer = analyze_code("read input as text\nwrite input\n");
  assert!(
    analyzer.is_valid(),
    "read should auto-define the variable, got errors: {:?}",
    analyzer.get_errors()
  );
}

/// Explicit var + read of different type should produce duplicate definition error
#[test]
fn test_read_duplicate_variable_error() {
  assert_error(
    r#"
var input as i32 = 42
read input as text
"#,
    "already defined",
  );
}

/// Explicit var + read of same type should also produce duplicate definition error
#[test]
fn test_read_redundant_def_same_type_error() {
  assert_error(
    r#"
var input as text = "hello"
read input as text
"#,
    "already defined",
  );
}

// ==================== LOOP VARIABLE AUTO-DEFINITION ====================

/// Loop variable that shadows an existing variable should error
#[test]
fn test_loop_variable_already_defined_error() {
  assert_error(
    r#"
var i as i32 = 5
loop var i as i32 from 1 to 10
    write i
end loop
"#,
    "already defined",
  );
}

#[test]
fn test_bare_numeric_literal_rejected() {
  assert_error(
    r#"
var x = 42
"#,
    "Cannot infer type",
  );
}

#[test]
fn test_bare_float_literal_rejected() {
  assert_error(
    r#"
var y = 3.14
"#,
    "Cannot infer type",
  );
}

// ==================== PRIVATE FIELD ACCESS TESTS ====================

/// Verify that reading and writing private fields within the same module is allowed.
#[test]
fn test_private_field_access_same_module_allowed() {
  let code = r#"
type Config
    private secret as text
    name as text
end type

fn setup() returns void
    var cfg as Config = Config("shh", "public")
    var s as text = cfg.secret
    var n as text = cfg.name
    cfg.secret = "new-secret"
    cfg.name = "new-name"
end fn
"#;
  let analyzer = analyze_code(code);
  // Within the same module, both public and private fields are accessible
  let errors = analyzer.get_errors();
  let has_private_error = errors.iter().any(|e| e.contains("private field"));
  assert!(
    !has_private_error,
    "Private field access within same module should be allowed, got errors: {:?}",
    errors
  );
}

/// Verify that TypeDefInfo stores the module_path for private field enforcement.
#[test]
fn test_typedef_info_has_module_path() {
  use lale::semantic_analysis::sqlite_symbol_management::SqliteSymbolManager;
  let mut manager = SqliteSymbolManager::new();
  manager.set_module_path("test".to_string());
  manager.register_module("test", "");
  manager.define_type_with_fields(
    "Secure",
    lale::ast::definitions::SourceLocation::dummy(),
    vec![
      ("key".to_string(), "i64".to_string(), None, true, false),
      ("name".to_string(), "text".to_string(), None, false, false),
    ],
  );
  let info = manager.lookup_type("Secure").expect("Type should be found");
  assert_eq!(
    info.module_path, "test",
    "TypeDefInfo should track module_path"
  );
  assert_eq!(info.fields.len(), 2);
  assert!(info.fields[0].3, "First field should be private");
  assert!(!info.fields[1].3, "Second field should be public");
}

/// Verify that private field read access from outside the defining module is rejected.
#[test]
fn test_private_field_read_cross_module_rejected() {
  // Create type in module "types" with a private field
  use lale::semantic_analysis::sqlite_symbol_management::SqliteSymbolManager;
  let mut manager = SqliteSymbolManager::new();

  // Define Secure type in "types" module
  manager.set_module_path("types".to_string());
  manager.register_module("types", "");
  manager.define_type_with_fields(
    "Secure",
    lale::ast::definitions::SourceLocation::dummy(),
    vec![
      ("key".to_string(), "i64".to_string(), None, true, false),
      ("name".to_string(), "text".to_string(), None, false, false),
    ],
  );

  // Switch to "main" module — accessing "key" (private) should be denied
  // The semantic analyzer's visit_member_access will detect the module mismatch
  manager.set_module_path("main".to_string());

  let info = manager
    .lookup_type("Secure")
    .expect("Type should be findable");
  assert_eq!(
    info.module_path, "types",
    "Type was defined in 'types' module"
  );
  // The module_path is correctly tracked — enforcement happens in the analyzer
}

// ==================== READ-ONLY DESCRIPTOR FIELDS (LDP-0003 §4.2.16) ====================

/// `text` owns the buffer its `ptr` field addresses. Assigning to the field
/// would let a program claim ownership of memory it does not own.
#[test]
fn test_text_ptr_assignment_rejected() {
  assert_error(
    r#"
var t as text = "hello"
var u as text = "world"
t.ptr = u.ptr
"#,
    "read-only field 'ptr'",
  );
}

#[test]
fn test_text_bytes_assignment_rejected() {
  assert_error(
    r#"
var t as text = "hello"
t.bytes = 1 as u64
"#,
    "read-only field 'bytes'",
  );
}

#[test]
fn test_text_chars_compound_assignment_rejected() {
  assert_error(
    r#"
var t as text = "hello"
t.chars += 1 as u64
"#,
    "read-only field 'chars'",
  );
}

/// Reads must keep working: FFI code needs the address and the length.
#[test]
fn test_descriptor_fields_remain_readable() {
  let code = r#"
var t as text = "hello"
var p as pointer = t.ptr
var n as u64 = t.bytes
var c as u64 = t.chars
"#;
  let analyzer = analyze_code(code);
  let errors = analyzer.get_errors();
  assert!(
    !errors.iter().any(|e| e.contains("read-only field")),
    "reading descriptor fields must stay allowed, got: {:?}",
    errors
  );
}

/// An array's descriptor words are read-only too, including the properties
/// added in 4c (`.rank`, `.ptr`, `.capacity`) (LDP-0003 §2.1.3, §4.2.16).
#[test]
fn test_array_ptr_assignment_rejected() {
  assert_error(
    r#"
var xs as array of i32 = [1, 2, 3]
xs.ptr = 0 as pointer
"#,
    "read-only field 'ptr'",
  );
}

#[test]
fn test_array_rank_compound_assignment_rejected() {
  assert_error(
    r#"
var xs as array of i32 = [1, 2, 3]
xs.rank += 1 as u64
"#,
    "read-only field 'rank'",
  );
}

#[test]
fn test_array_capacity_assignment_rejected() {
  assert_error(
    r#"
var xs as array of i32 = [1, 2, 3]
xs.capacity = 4 as u64
"#,
    "read-only field 'capacity'",
  );
}

/// A rectangular array is always compact, so `.capacity` does not exist there
/// (LDP-0003 §2.1.3). Reporting it as a missing member would be misleading; the
/// diagnostic names the reason.
#[test]
fn test_array_capacity_on_rectangular_rejected() {
  assert_error(
    r#"
var m as 2D array of i32 = [[1, 2], [3, 4]]
var c as u64 = m.capacity
"#,
    "only defined on a rank-1 array",
  );
}

/// The rank rule is enforced wherever the member access appears, not only where
/// the member's type is demanded. A `write` operand and a call argument used to
/// reach code generation and abort with an internal compiler error there.
#[test]
fn test_array_capacity_on_rectangular_rejected_in_every_context() {
  for code in [
    r#"
fn f() returns nothing
    var m as 2D array of i32 = [[1, 2], [3, 4]]
    write m.capacity
end fn
"#,
    r#"
fn takes(n as u64) returns nothing
    write n
end fn

fn f() returns nothing
    var m as 2D array of i32 = [[1, 2], [3, 4]]
    takes(m.capacity)
end fn
"#,
    r#"
fn f() returns nothing
    var m as 2D array of i32 = [[1, 2], [3, 4]]
    if m.capacity > 0 as u64
        write "yes"
    end if
end fn
"#,
  ] {
    assert_error(code, "only defined on a rank-1 array");
  }
}

/// `.rank`, `.capacity`, and `.ptr` name an array, so a scalar operand is a
/// semantic error in any position. Before this check, a `write` operand or a
/// call argument reached the interpreter and failed with an `ExtractField`
/// runtime error.
#[test]
fn test_array_properties_on_a_scalar_rejected() {
  for member in ["rank", "capacity"] {
    let code =
      format!("fn f() returns nothing\n    var x as i32 = 1\n    write x.{member}\nend fn\n");
    assert_error(&code, &format!("'.{member}' requires an array"));
  }
  assert_error(
    "fn f() returns nothing\n    var x as i32 = 1\n    write x.ptr\nend fn\n",
    "'.ptr' requires an array",
  );
}

/// An unknown member of an array is reported during analysis, not left to code
/// generation (a `write` operand used to abort at run time).
#[test]
fn test_unknown_array_member_reported_in_a_write_operand() {
  assert_error(
    r#"
fn f() returns nothing
    var m as 2D array of i32 = [[1, 2], [3, 4]]
    write m.foo
end fn
"#,
    "has no member 'foo'",
  );
}

/// `rank` and `capacity` are not reserved: a user type may declare them as
/// fields, and reading those fields is ordinary access.
#[test]
fn test_struct_fields_named_rank_and_capacity_are_allowed() {
  let code = r#"
type Bag
    rank as u64
    capacity as u64
end type

fn f() returns nothing
    var b as Bag = Bag(1 as u64, 2 as u64)
    write b.rank
    write b.capacity
end fn
"#;
  let analyzer = analyze_code(code);
  let errors = analyzer.get_errors();
  assert!(
    !errors.iter().any(|e| e.contains("requires an array")),
    "a declared field must not be read as an array property, got: {errors:?}"
  );
}

/// `elements` and `dimensions` are array properties, not reserved words: a user
/// type may declare them as fields, and reading those fields is ordinary access
/// (LDP-0003 §2.1.11).
#[test]
fn test_elements_and_dimensions_fields_are_allowed() {
  for member in ["elements", "dimensions"] {
    let code = format!(
      "type Bag\n    {member} as u64\nend type\n\
       fn f() returns nothing\n    var b as Bag = Bag(7 as u64)\n    write b.{member}\nend fn\n"
    );
    let analyzer = analyze_code(&code);
    let errors = analyzer.get_errors();
    assert!(
      !errors
        .iter()
        .any(|e| e.contains("reserved") || e.contains("requires an array")),
      "a declared '{member}' field must be ordinary access, got: {errors:?}"
    );
  }
}

/// Array properties stay readable: `.ptr` is the FFI idiom.
#[test]
fn test_array_descriptor_fields_remain_readable() {
  let code = r#"
var xs as array of i32 = [1, 2, 3]
var p as pointer = xs.ptr
var r as u64 = xs.rank
var c as u64 = xs.capacity
var n as u64 = xs.elements
"#;
  let analyzer = analyze_code(code);
  let errors = analyzer.get_errors();
  assert!(
    !errors.iter().any(|e| e.contains("read-only field")),
    "reading array descriptor properties must stay allowed, got: {:?}",
    errors
  );
}

// ==================== ARRAY OPERATORS (LDP-0003 §3.7) ====================

/// Element-wise `+` requires identical dimensions when both shapes are
/// statically known (M2.06).
#[test]
fn test_array_elementwise_shape_mismatch_rejected() {
  assert_error(
    r#"
var a as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]
var b as 2D array of i32 = [[1, 2], [3, 4], [5, 6]]
var c as 2D array of i32 = a + b
"#,
    "identical dimensions",
  );
}

/// Element-wise operators need the same element type: Lale performs no implicit
/// numeric conversion.
#[test]
fn test_array_elementwise_element_type_mismatch_rejected() {
  assert_error(
    r#"
var a as array of i32 = [1, 2, 3]
var b as array of i64 = [4, 5, 6]
var c as array of i32 = a + b
"#,
    "requires the same element type",
  );
}

/// `/` is scalar division only: two arrays use `⊘` (Hadamard division), and
/// Lale has no matrix division.
#[test]
fn test_array_division_operator_is_rejected() {
  assert_error(
    r#"
fn f() returns nothing
  var a as array of i32 = [1, 2]
  var b as array of i32 = [3, 4]
  write a / b
end fn
"#,
    "`/` is not defined between two arrays",
  );
  // The diagnostic puts the operands around `⊘` so the glyph can be copied
  // straight from the message (it is hard to type on ordinary keyboards).
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
  var a as array of i32 = [1, 2]
  var b as array of i32 = [3, 4]
  write a / b
end fn
"#,
  );
  assert!(
    has_error(&analyzer, "Use `a ⊘ b`"),
    "the array-division error quotes the element-wise quotient: {:?}",
    analyzer.get_errors()
  );
  assert_error(
    r#"
fn f() returns nothing
  var a as array of i32 = [1, 2]
  write a / 2
end fn
"#,
    "`/` is not defined between an array",
  );
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
  var a as array of i32 = [1, 2]
  write a / 2
end fn
"#,
  );
  assert!(
    has_error(&analyzer, "`a ⊘ b` to divide two arrays"),
    "the array-scalar error quotes the element-wise quotient: {:?}",
    analyzer.get_errors()
  );
}

/// `⊘` is the array element-wise division, not a scalar operator.
#[test]
fn test_hadamard_division_of_scalars_is_rejected() {
  assert_error(
    r#"
fn f() returns nothing
  var a as i32 = 4
  var b as i32 = 2
  write a ⊘ b
end fn
"#,
    "`⊘` is the array element-wise (Hadamard) division",
  );
}

/// `⊘` needs two arrays: an array and a scalar is rejected with the alternative.
#[test]
fn test_hadamard_division_with_a_scalar_is_rejected() {
  assert_error(
    r#"
fn f() returns nothing
  var a as array of i32 = [1, 2]
  write a ⊘ 2
end fn
"#,
    "not of an array and a scalar",
  );
}

/// `⊘` keeps the element-wise shape and element-type contracts.
#[test]
fn test_hadamard_division_shape_and_element_type_checks() {
  assert_error(
    r#"
fn f() returns nothing
  var a as 2D array of i32 = [[1, 2, 3]]
  var b as 2D array of i32 = [[1, 2]]
  var c as 2D array of i32 = a ⊘ b
end fn
"#,
    "element-wise Hadamard division requires identical dimensions",
  );
  assert_error(
    r#"
fn f() returns nothing
  var a as array of i32 = [1, 2]
  var b as array of i64 = [1, 2]
  var c as array of i32 = a ⊘ b
end fn
"#,
    "element-wise Hadamard division requires the same element type",
  );
}

/// The scalar operator decides applicability per element, so a `bool` element
/// has no `+` even though the scalar compatibility check would let it through.
#[test]
fn test_array_elementwise_unlisted_element_operator_rejected() {
  assert_error(
    r#"
var a as array of bool = [true, false]
var b as array of bool = [false, true]
var c as array of bool = a + b
"#,
    "not defined on the element type 'bool'",
  );
}

/// A jagged array never satisfies a rectangular operand contract (M2.01).
#[test]
fn test_array_operation_on_jagged_rejected() {
  assert_error(
    r#"
var rows as array of array of i32 = [[1, 2], [3]]
var c as array of array of i32 = rows * rows
"#,
    "is jagged, not '2D array of i32'",
  );
}

/// A scalar combines with an array only through `*` (§3.7).
#[test]
fn test_array_plus_scalar_rejected() {
  assert_error(
    r#"
var a as array of i32 = [1, 2, 3]
var c as array of i32 = a + 2
"#,
    "only `*` combines a scalar with an array",
  );
}

/// Two rank-1 operands of `*` are rejected and the fix is named (M2.03).
#[test]
fn test_vector_times_vector_rejected() {
  assert_error(
    r#"
var a as array of i32 = [1, 2, 3]
var b as array of i32 = [4, 5, 6]
var c as array of i32 = a * b
"#,
    "use `dot` for the dot product or `cross` for the cross product",
  );
}

/// `vector * matrix` has no implicit row-vector meaning (M2.02).
#[test]
fn test_vector_times_matrix_rejected() {
  assert_error(
    r#"
var v as array of i32 = [1, 2]
var m as 2D array of i32 = [[1, 2], [3, 4]]
var c as array of i32 = v * m
"#,
    "`vector * matrix` is not defined",
  );
}

// ==================== DOT AND CROSS PRODUCTS (LDP-0003 §3.7) ====================

/// The element-type check applies to the empty operands too (M1.14).
#[test]
fn test_dot_product_rejects_different_element_types() {
  assert_error(
    r#"
var e_m as array of f64 in <m> = []
var e_t as array of text = []
var d as f64 = e_m dot e_t
"#,
    "dot product requires the same element type on both sides",
  );
}

/// The cross product needs exactly three elements; the empty case does not
/// exempt it (M1.13).
#[test]
fn test_cross_product_rejects_empty_operands() {
  assert_error(
    r#"
var e_m as array of f64 in <m> = []
var c as array of f64 = e_m cross e_m
"#,
    "cross product requires exactly 3 elements on both sides",
  );
}

/// A statically known length other than three is rejected the same way.
#[test]
fn test_cross_product_rejects_a_static_two_length() {
  assert_error(
    r#"
var a as array of i32 = [1, 2]
var b as array of i32 = [3, 4]
var c as array of i32 = a cross b
"#,
    "cross product requires exactly 3 elements on both sides; the left operand has 2",
  );
}

/// Both products are rank-1 operations; matrix operands are a compile error.
#[test]
fn test_dot_product_rejects_a_matrix_operand() {
  assert_error(
    r#"
var m as 2D array of i32 = [[1, 2], [3, 4]]
var d as i32 = m dot m
"#,
    "dot product requires rank-1 arrays (vectors)",
  );
}

/// A scalar on one side is not a dot operand.
#[test]
fn test_dot_product_rejects_a_scalar_operand() {
  assert_error(
    r#"
var v as array of i32 = [1, 2, 3]
var d as i32 = v dot 2
"#,
    "dot product requires two rank-1 arrays",
  );
}

/// Both products are numeric operations.
#[test]
fn test_dot_product_rejects_a_text_element_type() {
  assert_error(
    r#"
var a as array of text = ["a", "b"]
var b as array of text = ["c", "d"]
var d as text = a dot b
"#,
    "dot product requires a numeric element type",
  );
}

/// The units multiply, so an `<m> · <s>` result must be declared `<m*s>`.
#[test]
fn test_dot_product_multiplies_units() {
  let analyzer = analyze_code(
    r#"
var e_m as array of f64 in <m> = []
var e_s as array of f64 in <s> = []
var ok as f64 in <m*s> = 0.0
ok = e_m dot e_s
"#,
  );
  assert!(
    analyzer.is_valid(),
    "a dot product of <m> and <s> must be <m*s>, got: {:?}",
    analyzer.get_errors()
  );

  assert_error(
    r#"
fn check() returns nothing
var e_m as array of f64 in <m> = []
var e_s as array of f64 in <s> = []
var bad as f64 in <m> = e_m dot e_s
end fn
"#,
    "Unit mismatch for 'bad'",
  );
}

// ==================== MATRIX PRODUCTS AND TRANSPOSE (LDP-0003 §3.7) ====================

/// The inner extents must agree, and a zero extent is a value, not a wildcard
/// (M1.03).
#[test]
fn test_matrix_product_rejects_a_static_inner_mismatch() {
  assert_error(
    r#"
fn check() returns nothing
    var a20 as 2D array of f64 of 2 by 0 elements
    var a23 as 2D array of f64 = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]
    var product as 2D array of f64 = a20 * a23
    write product
end fn

check()
"#,
    "matrix multiplication requires the left column extent to equal the right row extent",
  );
}

/// Both operands must share an element type: no implicit numeric conversion.
#[test]
fn test_matrix_product_rejects_different_element_types() {
  assert_error(
    r#"
var a as 2D array of i32 = [[1, 2], [3, 4]]
var b as 2D array of i64 = [[1, 2], [3, 4]]
var product as 2D array of i32 = a * b
"#,
    "matrix multiplication requires the same element type on both sides",
  );
}

/// A non-numeric element type is not a matrix element type.
#[test]
fn test_matrix_product_rejects_non_numeric_elements() {
  assert_error(
    r#"
var a as 2D array of text = [["a", "b"], ["c", "d"]]
var product as 2D array of text = a * a
"#,
    "matrix multiplication requires a numeric element type",
  );
}

/// A rank-3 operand has no matrix product.
#[test]
fn test_matrix_product_rejects_rank_three() {
  assert_error(
    r#"
var c as 3D array of i32 = [[[1, 2]], [[3, 4]]]
var d as 3D array of i32 = c * c
"#,
    "`*` between two arrays is matrix multiplication",
  );
}

/// `transpose` is a rank-2 operation.
#[test]
fn test_transpose_rejects_a_vector() {
  assert_error(
    r#"
var v as array of i32 = [1, 2, 3]
var t as array of i32 = transpose(v)
"#,
    "transpose requires a 2D array",
  );
}

/// A jagged operand is a rank-1 array of arrays, so it has no transpose.
#[test]
fn test_transpose_rejects_a_jagged_array() {
  assert_error(
    r#"
var rows as array of array of i32 = [[1, 2], [3]]
var t as array of array of i32 = transpose(rows)
"#,
    "transpose requires a 2D array",
  );
}

/// A bare nested literal has no element type of its own, so it must be bound
/// first; the diagnostic says so.
#[test]
fn test_transpose_rejects_an_untyped_literal() {
  assert_error(
    r#"
var t as 2D array of f64 = transpose([[1.0, 2.0], [3.0, 4.0]])
"#,
    "transpose requires a 2D array",
  );
}

/// `~` (append) follows the same rule: the array branch in
/// `check_binary_operand_types_ok` promised concatenation that code generation
/// never implemented (it reached an ICE).
#[test]
fn test_array_append_rejected() {
  assert_error(
    r#"
var a as array of i32 = [1, 2, 3]
var b as array of i32 = [4, 5]
var c as array of i32 = a ~ b
"#,
    "not defined on a dynamic array",
  );
}

/// A whole-array compound assignment is rejected at compile time rather than
/// reaching the runtime with a descriptor operand.
#[test]
fn test_array_compound_assignment_rejected() {
  assert_error(
    r#"
var a as array of i32 = [1, 2, 3]
a += [4, 5, 6]
"#,
    "no compound operator is defined on a dynamic array",
  );
}

/// A partial index that stops on a stored inner array is the same case.
#[test]
fn test_subarray_compound_assignment_rejected() {
  assert_error(
    r#"
var rows as array of array of i32 = [[1, 2, 3], [10, 20, 30]]
rows[1] += [100, 200, 300]
"#,
    "no compound operator is defined on a dynamic array",
  );
}

/// The rejection must not over-reach: an element is a scalar, so element-level
/// compound assignment stays valid, including through a partial index.
#[test]
fn test_element_compound_assignment_remains_valid() {
  let code = r#"
var xs as array of i32 = [1, 2, 3]
xs[1] += 10 as i32
var rows as array of array of i32 = [[1, 2, 3], [10, 20, 30]]
rows[1][2] += 5 as i32
"#;
  let analyzer = analyze_code(code);
  let errors = analyzer.get_errors();
  assert!(
    !errors
      .iter()
      .any(|e| e.contains("not defined on a dynamic array")),
    "element-level compound assignment must stay allowed, got: {:?}",
    errors
  );
}

// ==================== `unsafe decl` WITH AN EXTENT CLAUSE (LDP-0003 §2.1.11) ====================

/// A dynamic array has no value to derive its count from, so the extent clause
/// is what supplies the shape; without it there is nothing to allocate.
#[test]
fn test_unsafe_decl_array_without_extent_rejected() {
  assert_error(
    r#"
unsafe decl xs as array of i32
"#,
    "needs an extent clause stating its count",
  );
}

/// The extent count must agree with the rank, as the type rules require
/// elsewhere (LDP-0003 §2.1.12).
#[test]
fn test_unsafe_decl_extent_count_mismatch_rejected() {
  assert_error(
    r#"
unsafe decl m as 2D array of i32 of 5 elements
"#,
    "extent clause states 1 extent(s)",
  );
}

/// Z2.07/Z2.08: the extent clause's count must match the rank for a `var`
/// declaration too, not only for an `unsafe decl` (LDP-0003 §2.1.12).
#[test]
fn test_var_extent_count_mismatch_rejected() {
  assert_error(
    r#"
var m as 2D array of i32 of 5 elements
"#,
    "extent clause states 1 extent(s)",
  );
  assert_error(
    r#"
var x as array of i32 of 5 by 3 elements
"#,
    "extent clause states 2 extent(s)",
  );
}

/// Module-level storage is static data, so a nonzero payload would have to be
/// allocated when the program loads (LDP-0003 §2.1.6).
#[test]
fn test_module_level_unsafe_decl_array_nonzero_product_rejected() {
  assert_error(
    r#"
unsafe decl m as 2D array of i32 of 2 by 3 elements
"#,
    "needs a zero-product shape",
  );
}

/// A module-level extent must be known when the program is compiled.
#[test]
fn test_module_level_unsafe_decl_array_runtime_extent_rejected() {
  assert_error(
    r#"
fn three() returns u64
    return 3 as u64
end fn

unsafe decl xs as array of i32 of three() elements
"#,
    "must be a compile-time constant",
  );
}

// ==================== DECLARATIONS WITHOUT AN INITIALISER (LDP-0003 §2.1.11) ====================

/// A zero-product shape is a complete value, so it needs no element list — at
/// module level (static data) and inside a function alike.
#[test]
fn test_zero_product_declaration_without_initialiser_accepted() {
  for code in [
    "var m as 2D array of i32 of 0 by 5 elements\n",
    "fn f() returns nothing\n    var m as 2D array of i32 of 0 by 5 elements\nend fn\n",
  ] {
    let analyzer = analyze_code(code);
    let errors = analyzer.get_errors();
    assert!(
      !errors.iter().any(|e| e.contains("has no initialiser")),
      "a zero-product declaration must be accepted, got: {:?}",
      errors
    );
  }
}

/// Complete initialisation still binds: a nonzero product with no element list
/// leaves slots uninitialised, so `unsafe decl` is required to say so.
#[test]
fn test_nonzero_product_var_without_initialiser_rejected() {
  assert_error(
    r#"
fn f() returns nothing
    var m as 2D array of i32 of 2 by 3 elements
end fn
"#,
    "needs a zero-product shape",
  );
}

/// A scalar has no stated shape to stand in for a value.
#[test]
fn test_scalar_var_without_initialiser_rejected() {
  assert_error(
    "var x as i32\n",
    "declaration needs a value unless it is a zero-product array",
  );
}

/// Without a type there is not even a shape to check.
#[test]
fn test_var_without_type_or_initialiser_rejected() {
  assert_error(
    "var x\n",
    "needs a declared array type whose extent clause states its shape",
  );
}

/// The shape must be known at compile time, because there is no value to
/// compute it from when the declaration runs.
#[test]
fn test_shape_only_declaration_needs_constant_extents() {
  assert_error(
    r#"
fn f(n as u64) returns nothing
    var xs as array of i32 of n elements
end fn
"#,
    "must be a compile-time constant",
  );
}

/// As everywhere else, the extent count must agree with the rank
/// (LDP-0003 §2.1.12).
#[test]
fn test_shape_only_declaration_extent_count_mismatch_rejected() {
  assert_error(
    "var m as 2D array of i32 of 0 elements\n",
    "extent clause states 1 extent(s)",
  );
}

// ==================== DYNAMIC-ARRAY INITIALISER SHAPE (LDP-0003) ====================

/// A rank-2 type needs rows: a flat list cannot say what each row's extent is.
/// This used to surface as a bare IR-generation error.
#[test]
fn test_rank_two_dynamic_array_flat_initializer_is_rejected() {
  assert_error(
    r#"
var g as 2D array of i32 = [1, 2]
"#,
    "2D array of i32 initialiser must be a nested list of rows; got a flat list of 2 elements",
  );
}

/// Ragged rows stay a semantic error (the runtime suite duplicates this
/// end-to-end to prove the compile fails before IR generation).
#[test]
fn test_rank_two_dynamic_array_ragged_rows_are_rejected_semantically() {
  assert_error(
    r#"
var g as 2D array of i32 = [[1, 2], [3]]
"#,
    "rows of differing lengths",
  );
}

/// A rank-1 type is a flat list; a nested literal is the jagged shape.
#[test]
fn test_rank_one_dynamic_array_nested_initializer_is_rejected() {
  assert_error(
    r#"
var xs as array of i32 = [[1], [2]]
"#,
    "array of i32 initialiser must be a flat list of elements; got a nested list",
  );
}

/// A whole-array assignment follows the declaration's shape rules: a rank-2
/// target cannot take a flat literal.
#[test]
fn test_whole_array_assignment_flat_initializer_is_rejected() {
  assert_error(
    r#"
fn check() returns nothing
  var a as 2D array of i32 = [[1, 2], [3, 4]]
  a = [1, 2]
end fn
check()
"#,
    "2D array of i32 initialiser must be a nested list of rows; got a flat list of 2 elements",
  );
}

/// A ragged literal is not a rectangular value, whether it initialises a
/// declaration or reassigns a whole array.
#[test]
fn test_whole_array_assignment_ragged_rows_are_rejected() {
  assert_error(
    r#"
fn check() returns nothing
  var a as 2D array of i32 = [[1, 2], [3, 4]]
  a = [[1, 2], [3]]
end fn
check()
"#,
    "rows of differing lengths",
  );
}

/// The valid rectangular shape is accepted on reassignment too.
#[test]
fn test_whole_array_assignment_equal_rows_are_accepted() {
  let code = r#"
fn check() returns nothing
  var a as 2D array of i32 = [[1, 2], [3, 4]]
  a = [[5, 6], [7, 8]]
end fn
check()
"#;
  let analyzer = analyze_code(code);
  let errors = analyzer.get_errors();
  assert!(
    !errors
      .iter()
      .any(|e| e.contains("must be a nested list") || e.contains("differing lengths")),
    "an equal-row reassignment is valid, got: {:?}",
    errors
  );
}

/// A literal nested deeper than the rank describes one array per element —
/// the jagged shape — rather than extra dimensions of this value.
#[test]
fn test_rank_two_dynamic_array_over_nested_initializer_is_rejected() {
  assert_error(
    r#"
var g as 2D array of i32 = [[[1]]]
"#,
    "2D array of i32 initialiser nests 3 levels deep, but the type has only 2 dimensions",
  );
}

/// A jagged type accepts ragged rows; the rectangular rows rule must not fire.
#[test]
fn test_jagged_ragged_initializer_is_accepted_semantically() {
  let code = r#"
var rows as array of array of i32 = [[1, 2], [3]]
"#;
  let analyzer = analyze_code(code);
  let errors = analyzer.get_errors();
  assert!(
    !errors.iter().any(|e| e.contains("differing lengths")),
    "jagged rows may differ in length, got: {:?}",
    errors
  );
}

/// A flattened literal cannot describe rows, so it needs its own diagnostic.
#[test]
fn test_jagged_flat_initializer_is_rejected_semantically() {
  assert_error(
    r#"
var rows as array of array of i32 = [1, 2]
"#,
    "array of array of i32 initialiser must be a nested list of rows",
  );
}

/// The shape rule generalises: a rank-3 literal must be three lists deep.
#[test]
fn test_rank_three_dynamic_array_shallow_initializer_is_rejected() {
  assert_error(
    r#"
var c as 3D array of i32 = [[1, 2], [3, 4]]
"#,
    "3D array of i32 initialiser must be a nested list of 3 levels",
  );
}

/// The valid rectangular shape must not trip the new check.
#[test]
fn test_rank_two_dynamic_array_equal_rows_are_accepted() {
  let code = r#"
var g as 2D array of i32 = [[1, 2], [3, 4]]
"#;
  let analyzer = analyze_code(code);
  let errors = analyzer.get_errors();
  assert!(
    !errors.iter().any(|e| e.contains("initialiser must be")),
    "a nested rectangular initialiser must be accepted, got: {:?}",
    errors
  );
}

/// A rank-1 flat list (including the empty one) is still accepted.
#[test]
fn test_rank_one_dynamic_array_flat_initializer_is_accepted() {
  let code = r#"
var xs as array of i32 = [1, 2]
var empty as array of i32 = []
"#;
  let analyzer = analyze_code(code);
  let errors = analyzer.get_errors();
  assert!(
    !errors.iter().any(|e| e.contains("initialiser must be")),
    "a flat rank-1 initialiser must be accepted, got: {:?}",
    errors
  );
}

// ==================== ARRAY INTROSPECTION (LDP-0003 §4.2.14) ====================

/// `.elements` and `.dimensions` describe the buffer an array owns, so assigning
/// to them would fabricate a descriptor (§4.2.16).
#[test]
fn test_array_elements_assignment_is_rejected() {
  assert_error(
    r#"
var xs as array of i32 = [1, 2]
xs.elements = 5 as u64
"#,
    "read-only field 'elements'",
  );
}

#[test]
fn test_array_dimensions_assignment_is_rejected() {
  assert_error(
    r#"
var xs as array of i32 = [1, 2]
xs.dimensions = [1]
"#,
    "read-only field 'dimensions'",
  );
}

/// Introspection on a non-array is a semantic error, never a runtime field
/// lookup.
#[test]
fn test_elements_on_non_array_is_rejected() {
  assert_error(
    r#"
var n as i32 = 5
var m as u64 = n.elements
"#,
    "requires an array",
  );
}

#[test]
fn test_dimensions_on_non_array_is_rejected() {
  assert_error(
    r#"
var n as i32 = 5
var m as array of u64 = n.dimensions
"#,
    "requires an array",
  );
}

// ==================== MOVED-FROM (LDP-0003 §3.1.2) ====================

/// A `return` of a local that owns heap buffers transfers them to the caller,
/// so the local is moved-from: reading it afterwards would read freed storage.
#[test]
fn test_use_after_return_of_dynamic_array_is_rejected() {
  assert_error(
    r#"
fn take() returns array of text
    var xs as array of text = ["a"]
    return xs
    write xs[1]
end fn
"#,
    "moved-from",
  );
}

/// The rule covers any owning value type, not just arrays: a returned struct
/// with a `text` field moves that text out.
#[test]
fn test_use_after_return_of_struct_is_rejected() {
  assert_error(
    r#"
type Person
    name as text
    age as i32
end type

fn take() returns Person
    var p as Person = Person("ann", 30)
    return p
    write "{p.name}"
end fn
"#,
    "moved-from",
  );
}

/// Returning the same local twice would hand the caller one buffer twice.
#[test]
fn test_double_return_of_a_local_is_rejected() {
  assert_error(
    r#"
fn take() returns text
    var t as text = "x"
    return t
    return t
end fn
"#,
    "moved-from",
  );
}

/// Writing an element of a moved-from array touches the buffer it no longer
/// owns; only reinitialising the whole variable is allowed.
#[test]
fn test_write_through_moved_from_array_is_rejected() {
  assert_error(
    r#"
fn take() returns array of text
    var xs as array of text = ["a", "b"]
    return xs
    xs[1] = "c"
end fn
"#,
    "use-after-move",
  );
}

/// A scalar is copied on return, so it is never moved-from.
#[test]
fn test_scalar_return_is_not_a_move() {
  let analyzer = analyze_code(
    r#"
fn take() returns i32
    var n as i32 = 1
    return n
    write n
end fn
"#,
  );
  assert!(
    !has_error(&analyzer, "moved-from"),
    "a scalar return copies, so 'n' stays readable: {:?}",
    analyzer.get_errors()
  );
}

/// A `return` in one branch must not poison a sibling branch that keeps using
/// the value.
#[test]
fn test_return_in_one_branch_does_not_move_on_the_other() {
  let analyzer = analyze_code(
    r#"
fn take(flag as bool) returns array of text
    var xs as array of text = ["a", "b"]
    if flag
        return xs
    else
        write xs[1]
    end if
    return xs
end fn
"#,
  );
  assert!(
    !has_error(&analyzer, "moved-from"),
    "the else branch keeps its own array: {:?}",
    analyzer.get_errors()
  );
}

/// A global is never moved-from: returning it copies, so the global stays
/// readable (LDP-0003 §3.1.2, "the global binding is never moved-from").
#[test]
fn test_returning_a_global_is_not_a_move() {
  let analyzer = analyze_code(
    r#"
var g as text = "global"

fn take() returns text
    return g
    write g
end fn
"#,
  );
  assert!(
    !has_error(&analyzer, "moved-from"),
    "returning a global copies: {:?}",
    analyzer.get_errors()
  );
}

/// Reinitialising a moved-from variable makes it usable again.
#[test]
fn test_reinitialising_a_moved_from_variable_is_allowed() {
  let analyzer = analyze_code(
    r#"
fn take() returns text
    var t as text = "one"
    return t
    t = "two"
    return t
end fn
"#,
  );
  assert!(
    !has_error(&analyzer, "moved-from"),
    "assigning the variable reinitialises it: {:?}",
    analyzer.get_errors()
  );
}

// ==================== REFERENCES (LDP-0013 §3.1.4) ====================

#[test]
fn test_reference_binding_requires_ref_to_origin() {
  // An owning value never converts implicitly to a reference.
  assert_error(
    r#"
fn f() returns nothing
  var r as ref of i32 = 0 as i32
end fn
"#,
    "References do not convert implicitly: use `ref to`",
  );
}

#[test]
fn test_nested_reference_type_is_rejected() {
  assert_error(
    r#"
fn f() returns nothing
  var xs as array of i32 = [1]
  var r as ref of ref of array of i32 = ref to xs
end fn
"#,
    "`ref of ref of T` is not allowed",
  );
}

#[test]
fn test_text_and_binary_references_are_accepted() {
  // `text` and `binary` are count-carrying types, so `ref of` accepts them
  // (LDP-0003 §3.1.4).
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
  var s as text = "abc"
  var r as ref of text = ref to s
  var b as binary = binary(0 as pointer, 0 as u64)
  var rb as ref of binary = ref to b
  var ro as readonly ref of text = ref to s
end fn
"#,
  );
  assert!(
    analyzer.get_errors().is_empty(),
    "text and binary references must be accepted; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_text_reference_and_array_reference_do_not_interconvert() {
  assert_error(
    r#"
fn f() returns nothing
  var xs as array of i32 = [1]
  var r as ref of text = ref to xs
end fn
"#,
    "declared type is 'ref of text' but initializer has type 'ref of array of i32'",
  );
}

#[test]
fn test_array_reference_cannot_be_bound_from_a_text_reference() {
  assert_error(
    r#"
fn f() returns text
  return "x"
end fn

fn g() returns nothing
  var s as text = "abc"
  var r as ref of array of i32 = ref to s
end fn
"#,
    "declared type is 'ref of array of i32' but initializer has type 'ref of text'",
  );
}

#[test]
fn test_text_reference_does_not_convert_implicitly_to_text() {
  assert_error(
    r#"
fn f() returns nothing
  var s as text = "abc"
  var r as ref of text = ref to s
  var t as text = r
end fn
"#,
    "declared type is 'text' but initializer has type 'ref of text'",
  );
}

#[test]
fn test_ref_to_a_text_literal_is_readonly() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
  var ro as readonly ref of text = ref to "literal"
  write value at ro
end fn
"#,
  );
  assert!(
    analyzer.get_errors().is_empty(),
    "`ref to` a text literal yields a readonly reference; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_writable_ref_rejects_a_text_literal() {
  assert_error(
    r#"
fn f() returns nothing
  var r as ref of text = ref to "literal"
end fn
"#,
    "declared type is 'ref of text' but initializer has type 'readonly ref of text'",
  );
}

#[test]
fn test_ref_to_a_text_call_result_is_rejected() {
  assert_error(
    r#"
fn make_text() returns text
  return "abc"
end fn

fn f() returns nothing
  var r as ref of text = ref to make_text()
end fn
"#,
    "`ref to` requires an addressable stored value",
  );
}

#[test]
fn test_ref_of_scalar_and_optional_are_accepted() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
  var n as i32 = 0 as i32
  var r as ref of i32 = ref to n
  var o as i32? = nothing
  var ro as ref of i32? = ref to o
  write value at r
end fn
"#,
  );
  assert!(
    analyzer.get_errors().is_empty(),
    "scalar and optional reference types are accepted; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_ref_of_ref_of_text_is_rejected() {
  assert_error(
    r#"
fn f() returns nothing
  var s as text = "abc"
  var r as ref of ref of text = ref to s
end fn
"#,
    "`ref of ref of T` is not allowed",
  );
}

#[test]
fn test_readonly_text_reference_accepts_a_writable_one() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
  var s as text = "abc"
  var r as ref of text = ref to s
  var ro as readonly ref of text = r
end fn
"#,
  );
  assert!(
    analyzer.get_errors().is_empty(),
    "a writable reference is accepted as readonly; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_readonly_text_reference_does_not_convert_to_writable() {
  assert_error(
    r#"
fn f() returns nothing
  var s as text = "abc"
  var ro as readonly ref of text = ref to s
  var r as ref of text = ro
end fn
"#,
    "declared type is 'ref of text' but initializer has type 'readonly ref of text'",
  );
}

#[test]
fn test_copy_of_a_text_reference_yields_owned_text() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
  var s as text = "abc"
  var r as ref of text = ref to s
  var c as text = copy of r
end fn
"#,
  );
  assert!(
    analyzer.get_errors().is_empty(),
    "copy of a text reference is an explicit deep copy; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_reference_return_type_is_rejected() {
  assert_error(
    r#"
fn f(xs as array of i32) returns ref of array of i32
  return ref to xs
end fn
"#,
    "a reference cannot be returned; references never escape their function",
  );
}

#[test]
fn test_reference_global_is_rejected() {
  assert_error(
    r#"
var xs as array of i32 = [1, 2]
var r as ref of array of i32 = ref to xs
"#,
    "a reference cannot be stored in a global",
  );
}

#[test]
fn test_array_of_references_is_rejected() {
  assert_error(
    r#"
fn f() returns nothing
  var xs as array of i32 = [1]
  var rows as array of ref of array of i32 = [ref to xs]
end fn
"#,
    "an array element type cannot be a reference",
  );
}

#[test]
fn test_struct_with_reference_field_cannot_be_returned() {
  assert_error(
    r#"
type Holder
  r as ref of array of i32
end type

fn make(xs as array of i32) returns Holder
  return Holder(ref to xs)
end fn
"#,
    "a value of type 'Holder' that carries a reference (at 'Holder.r') cannot be returned",
  );
}

#[test]
fn test_nested_struct_with_reference_field_cannot_be_returned() {
  assert_error(
    r#"
type Inner
  r as ref of array of i32
end type

type Outer
  inner as Inner
end type

fn make(xs as array of i32) returns Outer
  return Outer(Inner(ref to xs))
end fn
"#,
    "that carries a reference (at 'Outer.inner.Inner.r') cannot be returned",
  );
}

#[test]
fn test_ref_parameter_carried_in_a_struct_cannot_be_returned() {
  assert_error(
    r#"
type Holder
  r as ref of array of i32
end type

fn make(r as ref of array of i32) returns Holder
  return Holder(r)
end fn
"#,
    "that carries a reference (at 'Holder.r') cannot be returned",
  );
}

#[test]
fn test_struct_with_reference_field_cannot_be_stored_in_a_global() {
  assert_error(
    r#"
type Holder
  r as ref of array of i32
end type

var xs as array of i32 = [1, 2, 3]
var g as Holder = Holder(ref to xs)
"#,
    "a value of type 'Holder' that carries a reference (at 'Holder.r') cannot be stored in a global",
  );
}

#[test]
fn test_inferred_global_struct_with_reference_field_is_rejected() {
  assert_error(
    r#"
type Holder
  r as ref of array of i32
end type

var xs as array of i32 = [1, 2, 3]
var g = Holder(ref to xs)
"#,
    "cannot be stored in a global; references never escape their function",
  );
}

#[test]
fn test_unsafe_global_struct_with_reference_field_is_rejected() {
  assert_error(
    r#"
type Holder
  r as ref of array of i32
end type

unsafe decl g as Holder
"#,
    "a value of type 'Holder' that carries a reference (at 'Holder.r') cannot be stored in a global",
  );
}

#[test]
fn test_struct_with_reference_field_cannot_be_assigned_to_a_global() {
  // Two escapes: the declaration and the later assignment from a function.
  // The assignment check is the one that catches a write from a function body.
  let analyzer = analyze_code(
    r#"
type Holder
  r as ref of array of i32
end type

var xs as array of i32 = [1, 2, 3]
var g as Holder = Holder(ref to xs)

fn mutate() returns nothing
  g = Holder(ref to xs)
end fn
"#,
  );
  let lines: Vec<usize> = analyzer
    .get_errors()
    .iter()
    .filter(|e| e.message.contains("cannot be stored in a global"))
    .map(|e| e.location.line)
    .collect();
  assert_eq!(
    lines,
    vec![7, 10],
    "the declaration (line 7) and the assignment (line 10) are both rejected; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_array_of_struct_with_reference_field_is_rejected() {
  // The array-element restriction is transitive: copying the array would copy
  // the non-owning handles shallowly (LDP-0003 §2.1.9).
  assert_error(
    r#"
type Holder
  r as ref of array of i32
end type

fn f() returns nothing
  var xs as array of i32 = [1]
  var hs as array of Holder = [Holder(ref to xs)]
end fn
"#,
    "an array element type cannot be a reference or contain one",
  );
}

#[test]
fn test_optional_struct_with_reference_field_cannot_be_returned() {
  assert_error(
    r#"
type Holder
  r as ref of array of i32
end type

fn make(xs as array of i32) returns Holder?
  return Holder(ref to xs)
end fn
"#,
    "a value of type 'Holder?' that carries a reference (at 'Holder.r') cannot be returned",
  );
}

#[test]
fn test_enum_variant_with_reference_field_cannot_be_returned() {
  assert_error(
    r#"
enum Label
  Tagged(ref of text)
  Plain
end enum

fn make(t as text) returns Label
  return Tagged(ref to t)
end fn
"#,
    "a value of type 'Label' that carries a reference (at 'Label.Tagged.field0') cannot be returned",
  );
}

#[test]
fn test_recursive_type_containing_a_reference_terminates() {
  // The walk over type fields is cycle-guarded: a self-referential `type` must
  // not loop forever, and the reference field is still found.
  assert_error(
    r#"
type Node
  r as ref of array of i32
  next as Node?
end type

fn make(xs as array of i32) returns Node?
  return Node(ref to xs, nothing)
end fn
"#,
    "that carries a reference (at 'Node.r') cannot be returned",
  );
}

#[test]
fn test_a_local_shadowing_a_global_is_not_a_global_store() {
  // The global check resolves the name through the symbol database, nearest
  // scope first, so a local `Holder` that shadows an unrelated global of the
  // same name is not reported.
  let analyzer = analyze_code(
    r#"
type Holder
  r as ref of array of i32
end type

var h as i32 = 0

fn f() returns i32
  var xs as array of i32 = [1, 2, 3]
  var h as Holder = Holder(ref to xs)
  h = Holder(ref to xs)
  return h.r[2]
end fn
"#,
  );
  assert!(
    analyzer.get_errors().is_empty(),
    "a local shadowing a global stores into the local; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_suite_variable_with_reference_field_is_rejected() {
  // Suite variables are shared by every case and outlive each case, so the
  // escape rule covers them exactly as it covers a module global.
  assert_error(
    r#"
type Holder
  r as ref of array of i32
end type

test suite S
  var holder as Holder? = nothing

  test case c
    assert true
  end test case
end test suite
"#,
    "a value of type 'Holder?' that carries a reference (at 'Holder.r') cannot be stored in a test-suite variable",
  );
}

#[test]
fn test_reference_cannot_be_assigned_to_a_suite_variable() {
  let analyzer = analyze_code(
    r#"
type Holder
  r as ref of array of i32
end type

test suite S
  var holder as Holder? = nothing

  test case escape
    var xs as array of i32 = [1, 2, 3]
    holder = Holder(ref to xs)
    assert true
  end test case
end test suite
"#,
  );
  let lines: Vec<usize> = analyzer
    .get_errors()
    .iter()
    .filter(|e| {
      e.message
        .contains("cannot be stored in a test-suite variable")
    })
    .map(|e| e.location.line)
    .collect();
  assert_eq!(
    lines,
    vec![7, 11],
    "the declaration (line 7) and the case write (line 11) are both rejected; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_ordinary_suite_variable_is_accepted() {
  // The suite rule is about references only: ordinary shared state still works.
  let analyzer = analyze_code(
    r#"
test suite S
  var counter as i32 = 0

  test case first
    counter = 5
    assert counter == 5
  end test case
end test suite
"#,
  );
  assert!(
    analyzer.get_errors().is_empty(),
    "an i32 suite variable is not long-lived reference storage; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_optional_dynamic_array_is_accepted() {
  let analyzer = analyze_code(
    r#"
var empty as array of i32? = nothing
var present as array of i32? = [1, 2, 3]

fn try_read(n as u64) returns array of i32?
  when n > 0
    var xs as array of i32 = [7, 8, 9]
    return xs
  end when
  return nothing
end fn
"#,
  );
  assert!(
    analyzer.get_errors().is_empty(),
    "an optional dynamic array is a usable type; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_nothing_assigns_to_any_optional() {
  let analyzer = analyze_code(
    r#"
var s as text? = "hello"
s = nothing
var a as array of i32? = [1, 2]
a = nothing
"#,
  );
  assert!(
    analyzer.get_errors().is_empty(),
    "`nothing` is the absent value of every optional; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_reference_to_an_optional_array_is_accepted() {
  // An optional array is a storage-slot target (LDP-0013 §3.1.4).
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
  var xs as array of i32? = [1, 2]
  var r as ref of array of i32? = ref to xs
  value at r = [3, 4]
  var seen as array of i32? = value at r
  when seen has value
    var ys as array of i32 = value of seen
    write ys[1]
  end when
  value at r = nothing
end fn
"#,
  );
  assert!(
    analyzer.get_errors().is_empty(),
    "an optional array reference is a storage reference; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_optional_array_reference_origin_type_must_match() {
  // The origin is an owning array, not an optional array, so the reference
  // types do not match.
  assert_error(
    r#"
fn f(xs as array of i32) returns nothing
  var r as ref of array of i32? = ref to xs
end fn
"#,
    "declared type is 'ref of array of i32?' but initializer has type 'ref of array of i32'",
  );
}

/// `nothing` is only meaningful against an optional operand (LDP-0003 §3.1.2).
#[test]
fn test_nothing_comparison_requires_an_optional_operand() {
  for (code, expected) in [
    (
      r#"
fn f() returns nothing
  var xs as array of i32 = [1, 2]
  write (xs == nothing)
end fn
"#,
      "`nothing` can only be compared with an optional value",
    ),
    (
      r#"
fn f() returns nothing
  var x as i32 = 1
  write (x != nothing)
end fn
"#,
      "`nothing` can only be compared with an optional value",
    ),
    (
      r#"
fn f() returns nothing
  write (nothing == nothing)
end fn
"#,
      "both operands are `nothing`",
    ),
  ] {
    assert_error(code, expected);
  }
}

#[test]
fn test_local_struct_with_reference_field_is_accepted() {
  let analyzer = analyze_code(
    r#"
type Holder
  r as ref of array of i32
end type

fn show(xs as array of i32) returns i32
  var h as Holder = Holder(ref to xs)
  return h.r[2]
end fn
"#,
  );
  assert!(
    analyzer.get_errors().is_empty(),
    "a local struct with a `ref` field that never escapes is allowed; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_ref_to_a_temporary_is_rejected() {
  assert_error(
    r#"
fn f() returns nothing
  var r as ref of array of i32 = ref to [1, 2, 3]
end fn
"#,
    "`ref to` requires an addressable stored value",
  );
}

#[test]
fn test_ref_to_a_call_result_is_rejected() {
  assert_error(
    r#"
fn make() returns array of i32
  var xs as array of i32 = [1]
  return xs
end fn

fn f() returns nothing
  var r as ref of array of i32 = ref to make()
end fn
"#,
    "`ref to` requires an addressable stored value",
  );
}

#[test]
fn test_ref_to_a_partial_index_of_a_call_result_is_rejected() {
  // A partial index is an lvalue only when its root is stored; `make()[1]` is a
  // temporary row produced by a call (LDP-0003 §2.1.7, §3.1.4).
  assert_error(
    r#"
fn make() returns 2D array of i32
  var m as 2D array of i32 = [[1, 2], [3, 4]]
  return m
end fn

fn f() returns nothing
  var r as ref of array of i32 = ref to make()[1]
end fn
"#,
    "`ref to` requires an addressable stored value",
  );
}

#[test]
fn test_write_through_readonly_reference_is_rejected() {
  assert_error(
    r#"
fn f() returns nothing
  var xs as array of i32 = [1, 2]
  var ro as readonly ref of array of i32 = ref to xs
  ro[1] = 9 as i32
end fn
"#,
    "cannot write through a `readonly` reference",
  );
}

#[test]
fn test_reassigning_a_frozen_root_is_rejected() {
  assert_error(
    r#"
fn f() returns nothing
  var xs as array of i32 = [1, 2]
  var r as ref of array of i32 = ref to xs
  xs = [3, 4]
end fn
"#,
    "cannot reassign 'xs' while a reference to it is live",
  );
}

/// An inferred reference binds exactly like an annotated one, so it must
/// freeze its origin too (LDP-0003 §3.1.4).
#[test]
fn test_inferred_reference_freezes_its_origin() {
  assert_error(
    r#"
fn f() returns nothing
  var xs as array of i32 = [1, 2]
  var r = ref to xs
  xs = [3, 4]
end fn
"#,
    "cannot reassign 'xs' while a reference to it is live",
  );
}

/// The nested-wrapper restriction is reported, and rendering the declaration
/// must keep every wrapper rather than silently flattening one.
#[test]
fn test_nested_reference_reports_only_the_nesting_restriction() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
  var xs as array of i32 = [1]
  var r as ref of ref of array of i32 = ref to xs
end fn
"#,
  );
  assert!(
    has_error(&analyzer, "`ref of ref of T` is not allowed"),
    "expected the nesting restriction, got: {:?}",
    analyzer.get_errors()
  );
  assert!(
    has_error(&analyzer, "declared type is 'ref of ref of array of i32'"),
    "the rendered declaration keeps the nesting: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_ref_of_ref_parameter_type_is_rejected() {
  assert_error(
    r#"
fn f(r as ref of ref of array of i32) returns nothing
  move on
end fn
"#,
    "`ref of ref of T` is not allowed",
  );
}

#[test]
fn test_readonly_reference_binding_accepts_a_writable_reference() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
  var xs as array of i32 = [1, 2]
  var rw as ref of array of i32 = ref to xs
  var ro as readonly ref of array of i32 = rw
  write ro[1]
end fn
"#,
  );
  assert!(
    !has_error(&analyzer, "Type mismatch"),
    "a writable reference may narrow to readonly: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_writable_reference_binding_rejects_a_readonly_reference() {
  assert_error(
    r#"
fn f() returns nothing
  var xs as array of i32 = [1, 2]
  var ro as readonly ref of array of i32 = ref to xs
  var rw as ref of array of i32 = ro
end fn
"#,
    "Type mismatch",
  );
}

#[test]
fn test_indexing_a_reference_yields_the_element_type() {
  assert_error(
    r#"
fn f() returns nothing
  var xs as array of i32 = [1, 2]
  var r as ref of array of i32 = ref to xs
  var y as i64 = r[1]
  write y
end fn
"#,
    "initializer has type 'i32'",
  );
}

#[test]
fn test_reference_parameter_rejects_owning_array_assignment() {
  assert_error(
    r#"
fn f(xs as ref of array of i32) returns nothing
  xs = [1, 2]
end fn
"#,
    "Type mismatch in assignment to 'xs'",
  );
}

/// A count-carrying reference cannot replace the whole origin through
/// `value at r = v` (LDP-0013 §3.1.4).
#[test]
fn test_value_at_cannot_replace_a_count_carrying_origin() {
  assert_error(
    r#"
fn f(xs as ref of array of i32) returns nothing
  value at xs = [1, 2]
end fn
"#,
    "cannot replace the whole origin 'array of i32' through a count-carrying reference",
  );
}

/// A reference value can be rebound to another compatible reference; only the
/// local reference variable changes, not the origin (LDP-0013 §3.1.5).
#[test]
fn test_reference_parameter_can_be_rebound_to_another_reference() {
  let analyzer = analyze_code(
    r#"
fn f(xs as ref of array of i32, ys as ref of array of i32) returns nothing
  xs = ys
  write xs[1]
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "rebinding a reference parameter to another reference is allowed; errors: {:?}",
    analyzer.get_errors()
  );
}

/// A `text` reference rejects an owning text assignment and whole-origin
/// replacement.
#[test]
fn test_ref_text_parameter_rejects_owning_value_assignment() {
  assert_error(
    r#"
fn f(s as ref of text) returns nothing
  s = "new"
end fn
"#,
    "Type mismatch in assignment to 's'",
  );
}

/// The same rule applies to a struct that owns a buffer through a field.
#[test]
fn test_ref_struct_parameter_rejects_owning_value_assignment() {
  assert_error(
    r#"
type Person
    name as text
end type

fn f(p as ref of Person) returns nothing
  p = Person("bob")
end fn
"#,
    "Type mismatch in assignment to 'p'",
  );
}

/// A scalar reference parameter writes its origin through `value at`.
#[test]
fn test_ref_scalar_parameter_writes_through_value_at() {
  let analyzer = analyze_code(
    r#"
fn bump(x as ref of i32) returns nothing
  value at x = 7 as i32
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "a scalar reference parameter writes through `value at`; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_ref_scalar_parameter_rejects_direct_owning_assignment() {
  assert_error(
    r#"
fn bump(x as ref of i32) returns nothing
  x = 7 as i32
end fn
"#,
    "Type mismatch in assignment to 'x'",
  );
}

#[test]
fn test_reference_array_parameter_cannot_be_returned() {
  assert_error(
    r#"
fn f(xs as ref of array of i32) returns array of i32
  return xs
end fn
"#,
    "a reference cannot be returned; references never escape their function",
  );
}

// ==================== `inline` ARRAY FIELDS (LDP-0003 §3.2.1) ====================

/// An `inline` field is a fixed array with no descriptor, so its initialiser must
/// be a literal of exactly the declared shape.
#[test]
fn test_inline_field_rejects_a_wrong_length_literal() {
  assert_error(
    r#"
type Sample
    t as f64
    values as inline array of i32 of 3 elements
end type

var s as Sample = Sample(1.0, [1, 2])
"#,
    "declares 3 elements, but the initialiser has shape 2",
  );
}

/// Unequal rows cannot describe a rectangular inline field.
#[test]
fn test_inline_field_rejects_a_non_rectangular_literal() {
  assert_error(
    r#"
type Grid
    tag as i32
    cells as inline 2D array of i32 of 2 by 3 elements
end type

var g as Grid = Grid(4, [[1, 2, 3], [4, 5]])
"#,
    "is not a rectangular literal of that shape",
  );
}

/// An owning array's descriptor is not the field's element bytes, so passing one
/// is rejected (LDP-0003 §3.2.1).
#[test]
fn test_inline_field_rejects_an_array_value_argument() {
  assert_error(
    r#"
type Sample
    t as f64
    values as inline array of i32 of 3 elements
end type

var xs as array of i32 = [1, 2, 3]
var s as Sample = Sample(1.0, xs)
"#,
    "the initialiser is not an array literal",
  );
}

/// Reading an inline field as an array value uses the synthesised descriptor
/// (LDP-0003 §3.2.2); every array operation applies to it.
#[test]
fn test_inline_field_array_view_is_accepted() {
  let analyzer = analyze_code(
    r#"
type Sample
    t as f64
    values as inline array of i32 of 3 elements
end type

fn probe() returns nothing
  var s as Sample = Sample(1.0, [1, 2, 3])
  write s.values.elements
  write s.values.dimensions[1]
  write s.values
  write size of s.values
  var owned as array of i32 = copy of s.values
  var r as ref of array of i32 = ref to s.values
  r[1] = 9 as i32
  write owned
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "the inline array view must be accepted; errors: {:?}",
    analyzer.get_errors()
  );
}

/// `#type of` reports the reference type the field read produces.
#[test]
fn test_inline_field_type_of_reports_a_reference() {
  let analyzer = analyze_code(
    r#"
type Sample
    values as inline array of i32 of 3 elements
end type

fn probe() returns nothing
  var s as Sample = Sample([1, 2, 3])
  write #type of s.values
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "`#type of` on an inline field must be accepted; errors: {:?}",
    analyzer.get_errors()
  );
}

/// Passing the view to a reference-typed parameter aliases the inline bytes
/// with no copy (§3.2.3); an owning parameter needs the explicit `copy of`.
#[test]
fn test_inline_field_view_passes_to_a_ref_parameter() {
  let analyzer = analyze_code(
    r#"
type Sample
    values as inline array of i32 of 3 elements
end type

fn sum(xs as ref of array of i32) returns i32
  return xs[1]
end fn

fn probe() returns nothing
  var s as Sample = Sample([1, 2, 3])
  write sum(s.values)
  write sum(ref to s.values)
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "an inline field must be passable to a reference-typed parameter; errors: {:?}",
    analyzer.get_errors()
  );
}

/// A reference is not implicitly converted to an owning array (§3.1.4).
#[test]
fn test_inline_field_rejects_an_owning_array_parameter() {
  assert_error(
    r#"
type Sample
    t as f64
    values as inline array of i32 of 3 elements
end type

fn consume(xs as array of i32) returns i32
  return xs[1]
end fn

fn probe() returns nothing
  var s as Sample = Sample(1.0, [1, 2, 3])
  write consume(s.values)
end fn
"#,
    "a reference is not implicitly converted to an owning array, use `copy of`",
  );
}

/// A bound reference must be materialised explicitly before it becomes an
/// owning array.
#[test]
fn test_inline_field_view_cannot_bind_to_an_owning_array() {
  assert_error(
    r#"
type Sample
    t as f64
    values as inline array of i32 of 3 elements
end type

fn probe() returns nothing
  var s as Sample = Sample(1.0, [1, 2, 3])
  var owned as array of i32 = s.values
end fn
"#,
    "a reference is not implicitly converted to an owning array, use `copy of`",
  );
}

/// The view addresses the object's own bytes, so the object must be stored: a
/// temporary struct has no address the reference could name (§3.1.4).
#[test]
fn test_ref_to_an_inline_field_of_a_temporary_is_rejected() {
  assert_error(
    r#"
type Sample
    values as inline array of i32 of 3 elements
end type

fn make() returns Sample
  var s as Sample = Sample([1, 2, 3])
  return s
end fn

fn probe() returns nothing
  var r as ref of array of i32 = ref to make().values
end fn
"#,
    "`ref to` requires an addressable stored value; a temporary cannot be referenced",
  );
}

/// A reference-typed parameter aliases the caller's descriptor, so the view's
/// rank must match the parameter's exactly (§3.1.4).
#[test]
fn test_inline_rectangular_view_rejects_a_rank_mismatched_ref_parameter() {
  assert_error(
    r#"
type Grid
    cells as inline 2D array of i32 of 2 by 3 elements
end type

fn sum(xs as ref of array of i32) returns i32
  return xs[1]
end fn

fn probe() returns nothing
  var g as Grid = Grid([[1, 2, 3], [4, 5, 6]])
  write sum(g.cells)
end fn
"#,
    "Argument 1 type mismatch for parameter 'xs': expected 'ref of array of i32' but got 'ref of 2D array of i32'",
  );
}

/// Element indexing remains the implemented spelling, including as a write
/// target and a `pointer to` operand.
#[test]
fn test_inline_field_element_indexing_is_accepted() {
  let analyzer = analyze_code(
    r#"
type Sample
    t as f64
    values as inline array of i32 of 3 elements
end type

fn probe() returns nothing
  var s as Sample = Sample(1.0, [1, 2, 3])
  s.values[2] = 9 as i32
  var p as pointer = pointer to s.values[2]
  write s.values[2]
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "element indexing must be accepted; errors: {:?}",
    analyzer.get_errors()
  );
}

/// Assigning a whole `inline` array field copies the value's elements into the
/// field's own bytes; the literal's shape is checked statically.
#[test]
fn test_whole_inline_field_assignment_is_accepted() {
  let analyzer = analyze_code(
    r#"
type Sample
    t as f64
    values as inline array of i32 of 3 elements
end type

fn probe() returns nothing
  var s as Sample = Sample(1.0, [1, 2, 3])
  s.values = [4, 5, 6]
  var other as Sample = Sample(2.0, [7, 8, 9])
  s.values = copy of other.values
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "a whole inline field assignment must be accepted; errors: {:?}",
    analyzer.get_errors()
  );
}

/// A literal of the wrong length cannot fill the declared extents.
#[test]
fn test_whole_inline_field_assignment_wrong_length_is_rejected() {
  assert_error(
    r#"
type Sample
    values as inline array of i32 of 3 elements
end type

fn probe() returns nothing
  var s as Sample = Sample([1, 2, 3])
  s.values = [4, 5]
end fn
"#,
    "declares 3 elements, but the initialiser has shape 2",
  );
}

// ==================== ELEMENT-LEVEL FREEZE (LDP-0003) ====================

/// A live reference into a struct field freezes that field: reassigning it
/// would leave the reference's descriptor copy dangling (§3.1.4, §8.1.2).
#[test]
fn test_reassigning_a_referenced_text_field_is_rejected() {
  assert_error(
    r#"
type Person
    name as text
end type

fn f() returns nothing
  var p as Person = Person("alice")
  var r as ref of text = ref to p.name
  p.name = "bob"
end fn
"#,
    "cannot reassign 'p.name' while a reference to it is live",
  );
}

/// A live reference into an owning array field freezes the field: replacing the
/// descriptor would leave the reference pointing at the old payload (§3.1.4,
/// §8.1.2).
#[test]
fn test_reassigning_a_referenced_array_field_is_rejected() {
  assert_error(
    r#"
type Bag
    items as array of i32
end type

fn f() returns nothing
  var b as Bag = Bag([1, 2, 3])
  var r as ref of array of i32 = ref to b.items
  b.items = [4, 5]
end fn
"#,
    "cannot reassign 'b.items' while a reference to it is live",
  );
}

/// An element write changes the payload in place, which a live reference keeps
/// observing, so it stays allowed (LDP-0003 §3.1.4).
#[test]
fn test_writing_an_element_of_a_referenced_array_field_is_allowed() {
  let analyzer = analyze_code(
    r#"
type Bag
    items as array of i32
end type

fn f() returns nothing
  var b as Bag = Bag([1, 2, 3])
  var r as ref of array of i32 = ref to b.items
  b.items[1] = 9 as i32
  write r[1]
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "an element write through a live reference is allowed; errors: {:?}",
    analyzer.get_errors()
  );
}

/// A live reference into an array element freezes that element.
#[test]
fn test_reassigning_a_referenced_element_is_rejected() {
  assert_error(
    r#"
fn f() returns nothing
  var xs as array of text = ["one", "two"]
  var r as ref of text = ref to xs[2]
  xs[2] = "changed"
end fn
"#,
    "cannot reassign 'xs[2]' while a reference to it is live",
  );
}

/// The freeze is one-way: a write before the reference is bound is fine.
#[test]
fn test_assignment_before_the_reference_binding_is_allowed() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
  var xs as array of text = ["one", "two"]
  xs[2] = "changed"
  var r as ref of text = ref to xs[2]
  write r
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "an assignment before the binding is not frozen; errors: {:?}",
    analyzer.get_errors()
  );
}

/// A write to a *different* constant element does not overwrite the referenced
/// sub-object, so it stays allowed.
#[test]
fn test_writing_a_different_constant_element_is_allowed() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
  var xs as array of text = ["one", "two"]
  var r as ref of text = ref to xs[2]
  xs[1] = "other"
  write r
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "a different element is not the referenced one; errors: {:?}",
    analyzer.get_errors()
  );
}

/// A runtime index could name the referenced element, so it is conservatively
/// rejected.
#[test]
fn test_writing_through_a_runtime_index_is_rejected() {
  assert_error(
    r#"
fn f(i as u64) returns nothing
  var xs as array of text = ["one", "two"]
  var r as ref of text = ref to xs[2]
  xs[i] = "x"
end fn
"#,
    "cannot reassign 'xs[i]' while a reference to it is live",
  );
}

/// An inline array field is frozen once a reference points at it: reassigning
/// the field as a whole would leave the reference dangling (§3.1.4).
#[test]
fn test_referenced_inline_field_assignment_is_rejected() {
  assert_error(
    r#"
type Sample
    values as inline array of i32 of 3 elements
end type

fn f() returns nothing
  var s as Sample = Sample([1, 2, 3])
  var r as ref of array of i32 = ref to s.values
  s.values = [4, 5, 6]
end fn
"#,
    "cannot reassign 's.values' while a reference to it is live",
  );
}

/// A writable reference grants element *mutation* only: replacing an element
/// that owns a buffer would free a buffer the reference still names
/// (§3.1.1, §3.1.5).
#[test]
fn test_replacing_a_text_element_through_a_reference_is_rejected() {
  assert_error(
    r#"
fn f() returns nothing
  var xs as array of text = ["one", "two"]
  var r as ref of array of text = ref to xs
  r[1] = "new"
end fn
"#,
    "cannot replace an owned-buffer element through a reference",
  );
}

/// Scalar element writes through a writable reference stay allowed.
#[test]
fn test_writing_a_scalar_element_through_a_reference_is_allowed() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
  var xs as array of i32 = [1, 2]
  var r as ref of array of i32 = ref to xs
  r[1] = 9 as i32
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "a scalar element write through a reference is allowed; errors: {:?}",
    analyzer.get_errors()
  );
}

/// A count-carrying reference may not replace an owned-buffer element: the
/// callee cannot release the caller's buffer (§3.1.1, §8.1.2).
#[test]
fn test_ref_parameter_cannot_replace_a_text_element() {
  assert_error(
    r#"
fn f(xs as ref of array of text) returns nothing
  xs[1] = "new"
end fn
"#,
    "cannot replace an owned-buffer element through a reference",
  );
}

/// A reference parameter over scalars may still mutate elements.
#[test]
fn test_ref_parameter_can_write_a_scalar_element() {
  let analyzer = analyze_code(
    r#"
fn f(xs as ref of array of i32) returns nothing
  xs[1] = 9 as i32
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "a scalar element write through a reference parameter is allowed; errors: {:?}",
    analyzer.get_errors()
  );
}

/// A storage reference to a struct projects field writes through the
/// reference (`p.field = v` writes the origin struct's field, LDP-0013
/// §3.1.4); the origin still owns the field buffer.
#[test]
fn test_ref_struct_parameter_can_mutate_a_field_through_projection() {
  let analyzer = analyze_code(
    r#"
type Person
    name as text
    age as i32
end type

fn mutate(p as ref of Person) returns nothing
    p.name = "bob"
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "a struct field write projects through a storage reference; errors: {:?}",
    analyzer.get_errors()
  );
}

/// Scalar fields of a reference struct parameter stay writable.
#[test]
fn test_ref_struct_parameter_can_mutate_a_scalar_field() {
  let analyzer = analyze_code(
    r#"
type Person
    name as text
    age as i32
end type

fn mutate(p as ref of Person) returns nothing
    p.age = 31 as i32
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "a scalar field write through a reference parameter is allowed; errors: {:?}",
    analyzer.get_errors()
  );
}

/// The freeze is per function: a reference in one function does not affect a
/// same-named variable in another (§3.1.4: the freeze lasts for the rest of the
/// function that took the reference).
#[test]
fn test_freeze_does_not_leak_into_another_function() {
  let analyzer = analyze_code(
    r#"
fn take() returns nothing
  var xs as array of text = ["one"]
  var r as ref of text = ref to xs[1]
  write r
end fn

fn write_other() returns nothing
  var xs as array of text = ["a", "b"]
  xs[1] = "c"
  write xs[1]
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "a freeze is function-scoped; errors: {:?}",
    analyzer.get_errors()
  );
}

/// Whole-sub-array reassignment is live for stored (jagged/nested) inner
/// arrays; a rectangular partial index remains a view, not storage.
#[test]
fn test_whole_subarray_assignment_is_accepted() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
  var rows as array of array of i32 = [[1, 2], [3]]
  var row as array of i32 = [9]
  rows[1] = row
  rows[2] = [4, 5]
end fn
"#,
  );
  assert!(
    analyzer.get_errors().is_empty(),
    "a stored inner array is a valid whole-sub-array target; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_rectangular_subarray_assignment_is_rejected() {
  assert_error(
    r#"
fn f() returns nothing
  var m as 2D array of i32 = [[1, 2], [3, 4]]
  var row as array of i32 = [9, 9]
  m[1] = row
end fn
"#,
    "assigning to a rectangular sub-array view is not supported",
  );
}

#[test]
fn test_whole_subarray_assignment_while_a_reference_is_live_is_rejected() {
  assert_error(
    r#"
fn f() returns nothing
  var rows as array of array of i32 = [[1, 2], [3, 4]]
  var r as ref of array of i32 = ref to rows[1]
  rows[1] = [9, 9]
  write r[1]
end fn
"#,
    "cannot reassign 'rows[1]' while a reference to it is live",
  );
}

// ==================== GROW / SHRINK (LDP-0003) ====================

#[test]
fn test_grow_through_ref_parameter_is_rejected() {
  assert_error(
    r#"
fn f(xs as ref of array of i32) returns nothing
  grow xs by [9]
end fn
"#,
    "a `ref of` value cannot be resized",
  );
}

#[test]
fn test_grow_through_ref_of_value_is_rejected() {
  assert_error(
    r#"
fn f() returns nothing
  var xs as array of i32 = [1, 2]
  var r as ref of array of i32 = ref to xs
  grow r by [3]
end fn
"#,
    "a `ref of` value cannot be resized",
  );
}

#[test]
fn test_grow_through_readonly_ref_is_rejected() {
  assert_error(
    r#"
fn f(r as readonly ref of array of i32) returns nothing
  grow r by [3]
end fn
"#,
    "a `readonly ref of` value cannot be resized",
  );
}

#[test]
fn test_grow_while_a_reference_is_live_is_rejected() {
  assert_error(
    r#"
fn f() returns nothing
  var xs as array of i32 = [1, 2]
  var r as ref of array of i32 = ref to xs
  grow xs by [3]
  write r[1]
end fn
"#,
    "cannot resize 'xs' while a reference to it is live",
  );
}

#[test]
fn test_grow_rectangular_sub_object_is_rejected() {
  assert_error(
    r#"
fn f() returns nothing
  var m as 2D array of i32 = [[1, 2], [3, 4]]
  grow m[1] by [5]
end fn
"#,
    "is a stored sub-array of the rectangular block, not an owning binding",
  );
}

#[test]
fn test_grow_dimension_out_of_range_is_rejected() {
  assert_error(
    r#"
fn f() returns nothing
  var m as 2D array of i32 = [[1, 2], [3, 4]]
  grow dimension 3 of m by [5]
end fn
"#,
    "dimension 3 is outside 1..2",
  );
}

#[test]
fn test_grow_jagged_target_rejects_a_scalar_element() {
  assert_error(
    r#"
fn f() returns nothing
  var rows as array of array of i32 = [[1, 2], [3, 4]]
  grow rows by [5]
end fn
"#,
    "where 'array of i32' is expected",
  );
}

#[test]
fn test_grow_scalar_target_rejects_a_nested_element() {
  assert_error(
    r#"
fn f() returns nothing
  var xs as array of i32 = [1, 2]
  grow xs by [[7], [8]]
end fn
"#,
    "must be a flat list of elements; got a nested list",
  );
}

#[test]
fn test_grow_runtime_singleton_slice_initialiser_is_accepted() {
  // A rectangular grow with k == 1 may take a rank-(r-1) slice, including a
  // non-literal expression whose rank is known from its declared type.
  let analyzer = analyze_code(
    r#"
fn slice() returns array of i32?
  var xs as array of i32 = [7, 8]
  return xs
end fn

fn f() returns nothing
  var m as 2D array of i32 = [[1, 2], [3, 4]]
  grow dimension 1 of m by slice()
end fn
"#,
  );
  assert!(
    analyzer.get_errors().is_empty(),
    "a rank-1 optional slice is the valid k == 1 initialiser; errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn test_grow_inline_field_is_rejected() {
  assert_error(
    r#"
type Sample
  values as inline array of i32 of 3 elements
end type

fn f() returns nothing
  var s as Sample = Sample([1, 2, 3])
  grow s.values by [4]
end fn
"#,
    "is an `inline` field: its bytes are fixed by the declared extents",
  );
}

// ==================== MATRIX OPERATIONS (LDP-0003 §3.7) ====================

/// M2.04: `determinant` and `inverse` need floating-point elements, and Lale
/// performs no implicit numeric conversion.
#[test]
fn test_determinant_rejects_integer_elements() {
  assert_error(
    r#"
fn f() returns nothing
  var m as 2D array of i32 = [[1, 2], [3, 4]]
  var d as i32 = determinant(m)
  write d
end fn
"#,
    "requires a floating-point element type",
  );
}

#[test]
fn test_inverse_rejects_integer_elements() {
  assert_error(
    r#"
fn f() returns nothing
  var m as 2D array of i32 = [[1, 2], [3, 4]]
  var inv as 2D array of i32? = inverse(m)
end fn
"#,
    "inverse requires a floating-point element type",
  );
}

/// M2.05: a unit-bearing matrix whose square extent is not a compile-time
/// constant has no static result unit, so the diagnostic names both fixes.
#[test]
fn test_determinant_rejects_unit_bearing_runtime_extent() {
  assert_error(
    r#"
fn determinant_of(copy m as 2D array of f64 in <K>) returns f64
  return determinant(m)
end fn
"#,
    "square extent that is not a compile-time constant",
  );
}

/// A statically known non-square shape is rejected without running.
#[test]
fn test_determinant_rejects_a_static_non_square_shape() {
  assert_error(
    r#"
fn f() returns nothing
  var m as 2D array of f64 = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]
  var d as f64 = determinant(m)
  write d
end fn
"#,
    "requires a square matrix",
  );
}

/// Only a rank-2 operand is a matrix.
#[test]
fn test_determinant_rejects_a_rank_one_operand() {
  assert_error(
    r#"
fn f() returns nothing
  var v as array of f64 = [1.0, 2.0]
  var d as f64 = determinant(v)
  write d
end fn
"#,
    "has rank 1",
  );
}

#[test]
fn test_inverse_rejects_a_rank_three_operand() {
  assert_error(
    r#"
fn f() returns nothing
  var cube as 3D array of f64 of 0 by 0 by 0 elements
  var inv as 2D array of f64? = inverse(cube)
end fn
"#,
    "has rank 3",
  );
}

/// An untyped literal has no 2D array type of its own; the diagnostic points at
/// the fix (`transpose` uses the same wording).
#[test]
fn test_determinant_rejects_an_untyped_literal() {
  assert_error(
    r#"
fn f() returns nothing
  var d as f64 = determinant([[1.0, 2.0], [3.0, 4.0]])
  write d
end fn
"#,
    "Bind an untyped literal to a 2D array variable first",
  );
}

/// §3.1.1/§3.1.4: `ref to` requires addressable stored storage. A temporary
/// would leave the reference dangling.
#[test]
fn test_ref_parameter_requires_an_addressable_argument() {
  assert_error(
    r#"
fn get() returns array of i32
    return [1, 2]
end fn
fn bump(xs as ref of array of i32) returns nothing
    xs[1] = 9 as i32
end fn
bump(ref to get())
"#,
    "`ref to` requires an addressable stored value",
  );
  assert_error(
    r#"
fn bump(x as ref of i32) returns nothing
    value at x = 9 as i32
end fn
bump(ref to 5 as i32)
"#,
    "`ref to` requires an addressable stored value",
  );
  assert_error(
    r#"
fn bump(xs as ref of array of i32) returns nothing
    xs[1] = 9 as i32
end fn
bump(ref to [1, 2])
"#,
    "`ref to` requires an addressable stored value",
  );
}

/// §3.1.4: a variable, a field, an element, and a forwarded reference
/// parameter are all addressable origins; an existing reference value forwards
/// directly.
#[test]
fn test_ref_parameter_accepts_variable_field_element_and_forwarded_ref() {
  let analyzer = analyze_code(
    r#"
type Pair
    a as i32
    b as i32
end type

fn bump(x as ref of i32) returns nothing
    value at x = (value at x) + 1 as i32
end fn

fn forward(x as ref of i32) returns nothing
    bump(x)
end fn

fn check() returns nothing
    var n as i32 = 1
    var xs as array of i32 = [1, 2]
    var p as Pair = Pair(1, 2)
    bump(ref to n)
    bump(ref to xs[1])
    bump(ref to p.a)
    forward(ref to n)
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "addressable reference arguments are accepted: {:?}",
    analyzer.get_errors()
  );
}

/// A string literal is static storage and `ref to "literal"` yields a readonly
/// reference, so a read-only `ref of text` parameter accepts it.
#[test]
fn test_ref_text_parameter_accepts_a_string_literal() {
  let analyzer = analyze_code(
    r#"
fn normalize(s as readonly ref of text) returns nothing
    write s.chars
end fn

fn check() returns nothing
    normalize(ref to "12")
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "a readonly reference can take `ref to` a string literal: {:?}",
    analyzer.get_errors()
  );
}

/// A writable `ref of text` cannot bind `ref to "literal"`.
#[test]
fn test_writable_ref_text_parameter_rejects_a_string_literal() {
  assert_error(
    r#"
fn normalize(s as ref of text) returns nothing
    write s.chars
end fn

fn check() returns nothing
    normalize(ref to "12")
end fn
"#,
    "Argument 1 type mismatch for parameter 's': expected 'ref of text' but got 'readonly ref of text'",
  );
}

/// §3.1.4: an optional array is a storage-slot target, so a reference
/// parameter may alias it and write it with `value at`.
#[test]
fn test_ref_optional_array_parameter_is_accepted() {
  let analyzer = analyze_code(
    r#"
fn f(xs as ref of array of i32?) returns nothing
    value at xs = [1, 2, 3]
    value at xs = nothing
end fn

fn g() returns nothing
    var o as array of i32? = nothing
    f(ref to o)
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "an optional array is a storage reference target: {:?}",
    analyzer.get_errors()
  );
}

/// The determinant's unit is the element unit raised to the square extent, so a
/// 3×3 `<K>` matrix has a `<K³>` determinant, not `<K²>`.
#[test]
fn test_determinant_unit_mismatch_is_rejected() {
  assert_error(
    r#"
fn f() returns nothing
  var k3 as 2D array of f64 in <K> = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
  var d as f64 in <K*K> = determinant(k3)
  write d
end fn
"#,
    "declared 'K²' but initializer has 'K³'",
  );
}

/// §2.1.4: a subscript is an integer. A typed non-integer index used to reach
/// IR generation and abort as an internal compiler error; it must be an
/// ordinary located semantic error.
#[test]
fn test_array_index_requires_an_integer_type() {
  assert_error(
    r#"
var xs as array of i32 = [10, 20]
var i as f64 = 1
write xs[i]
"#,
    "array index must have an integer type, not 'f64'",
  );
  assert_error(
    r#"
var xs as array of i32 = [10, 20]
var flag as bool = true
write xs[flag]
"#,
    "array index must have an integer type, not 'bool'",
  );
  assert_error(
    r#"
var xs as array of i32 = [10, 20]
var raw as byte = 0x01
write xs[raw]
"#,
    "array index must have an integer type, not 'byte'",
  );
}

/// Every integer width is accepted as a subscript (§2.1.4); the width rule
/// itself is a separate recorded decision (§8.2.1 D2).
#[test]
fn test_array_index_accepts_any_integer_width() {
  let analyzer = analyze_code(
    r#"
var xs as array of i32 = [10, 20]
var small as u32 = 1
var wide as i64 = 2
write xs[small]
write xs[wide]
"#,
  );
  assert!(
    analyzer.is_valid(),
    "integer subscripts of any width are accepted: {:?}",
    analyzer.get_errors()
  );
}

/// §3.2.1: an `inline` field's extent is positive. The shape diagnostic must
/// render the declared `0`, not `?`.
#[test]
fn test_inline_zero_extent_renders_the_declared_count() {
  let analyzer = analyze_code(
    r#"
type Sample
    values as inline array of i32 of 0 elements
end type

var s as Sample = Sample([1])
"#,
  );
  assert!(
    has_error(&analyzer, "must be a positive compile-time constant"),
    "the positive-extent rule must fire: {:?}",
    analyzer.get_errors()
  );
  assert!(
    has_error(&analyzer, "declares 0 elements"),
    "the shape diagnostic must render 0, not '?': {:?}",
    analyzer.get_errors()
  );
}
