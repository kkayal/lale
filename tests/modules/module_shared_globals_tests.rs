//! Cross-module shared globals: by-reference (read-write) semantics and the
//! SQLite-backed single source of truth for module exports.
//!
//! Covers:
//! - Reading a stdlib `export var` through `use` (the imported name is the
//!   _same storage_, not a copy).
//! - Writing through an imported name and observing the write.
//! - The constant initializer traveling with an IR global (`§5.29`).
//! - `SqliteSymbolManager::get_exports` returning only the named module's
//!   exported symbols (variables + functions), disambiguated by module.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use lale::ast::SourceLocation;
use lale::semantic_analysis::{FnInfo, Linkage, SqliteSymbolManager, VarScope};

/// Run `lale run -` with `code` on stdin plus `args`, returning
/// `(stdout, stderr, success)`.
fn run_stdin(code: &str, args: &[&str]) -> (String, String, bool) {
  let mut cmd = Command::new(env!("CARGO_BIN_EXE_lale"));
  cmd
    .current_dir(env!("CARGO_MANIFEST_DIR"))
    .arg("run")
    .arg("-")
    .arg("--no-color")
    .args(args)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

  let mut child = cmd.spawn().expect("Failed to spawn lale");
  child
    .stdin
    .take()
    .expect("Failed to open stdin")
    .write_all(code.as_bytes())
    .expect("Failed to write stdin");

  let output = child.wait_with_output().expect("Failed to wait on child");
  (
    String::from_utf8_lossy(&output.stdout).to_string(),
    String::from_utf8_lossy(&output.stderr).to_string(),
    output.status.success(),
  )
}

// ==================== stdlib value import (by reference) ====================

#[test]
fn test_stdlib_imported_global_reads_initial_value() {
  let (stdout, stderr, ok) = run_stdin(
    "use O_RDONLY, O_CREAT from std.file_io\nwrite O_RDONLY\nwrite O_CREAT\n",
    &[],
  );
  assert!(ok, "program should run cleanly, stderr: {stderr}");
  assert!(
    stdout.contains('0'),
    "O_RDONLY should read 0, got stdout: {stdout}"
  );
  assert!(
    stdout.contains("64"),
    "O_CREAT should read 64, got stdout: {stdout}"
  );
}

#[test]
fn test_stdlib_imported_global_is_writable() {
  let (stdout, stderr, ok) = run_stdin(
    "use O_RDONLY from std.file_io\nO_RDONLY = 99\nwrite O_RDONLY\n",
    &[],
  );
  assert!(ok, "program should run cleanly, stderr: {stderr}");
  assert!(
    stdout.contains("99"),
    "write-through should print 99, got stdout: {stdout}"
  );
}

// ==================== constant initializer in IR ====================

#[test]
fn test_global_constant_initializer_emitted_in_ir() {
  let (_stdout, stderr, ok) = run_stdin("var y as u32 = 5\n", &["--print-ir"]);
  assert!(ok, "program should compile, stderr: {stderr}");
  assert!(
    stderr.contains("@y: u32 = 5u"),
    "IR should carry the constant initializer `@y: u32 = 5u`, got: {stderr}"
  );
}

// ==================== SQLite single source of truth for exports ============

#[test]
fn test_get_exports_filters_by_module_and_linkage() {
  let mut m = SqliteSymbolManager::new();
  let loc = SourceLocation::dummy();

  // Module "math.lale" exports `e` (and keeps `hidden` internal).
  m.set_module_path("math.lale".to_string());
  m.define_variable(
    VarScope::Global,
    "e",
    &loc,
    "u32",
    None,
    Linkage::Export,
    true,
  )
  .unwrap();
  m.define_variable(
    VarScope::Global,
    "hidden",
    &loc,
    "u32",
    None,
    Linkage::Internal,
    true,
  )
  .unwrap();

  // Module "physics.lale" exports a distinct `g`.
  m.set_module_path("physics.lale".to_string());
  m.define_variable(
    VarScope::Global,
    "g",
    &loc,
    "f64",
    None,
    Linkage::Export,
    true,
  )
  .unwrap();

  let math_exports = m.get_exports("math.lale").expect("query should succeed");
  assert_eq!(math_exports.len(), 1, "only `e` is exported from math.lale");
  assert!(
    !math_exports.contains_key("hidden"),
    "internal symbols must not leak"
  );
  assert!(
    !math_exports.contains_key("g"),
    "another module's export must not leak"
  );
  let e = math_exports.get("e").expect("e should be present");
  assert_eq!(e.data_type, "u32");
  assert_eq!(e.linkage, Linkage::Export);
  assert_eq!(e.module_path, "math.lale");

  let physics_exports = m.get_exports("physics.lale").expect("query should succeed");
  assert_eq!(physics_exports.len(), 1);
  assert!(
    !physics_exports.contains_key("e"),
    "math.lale's export must not leak"
  );
  assert_eq!(physics_exports.get("g").unwrap().data_type, "f64");
  assert_eq!(
    physics_exports.get("g").unwrap().module_path,
    "physics.lale"
  );
}

#[test]
fn test_get_exports_includes_functions() {
  let mut m = SqliteSymbolManager::new();
  let loc = SourceLocation::dummy();

  m.set_module_path("math.lale".to_string());
  m.define_function(
    "double",
    &loc,
    "i32",
    None,
    FnInfo {
      parameters: vec![],
      return_unit: None,
      body: vec![],
    },
    Linkage::Export,
  )
  .unwrap();

  let exports = m.get_exports("math.lale").expect("query should succeed");
  assert_eq!(exports.len(), 1);
  let double = exports.get("double").expect("double should be exported");
  assert!(
    matches!(double.kind, lale::semantic_analysis::SymbolKind::Function),
    "double should be a Function symbol"
  );
  assert_eq!(double.data_type, "i32");
  assert_eq!(double.linkage, Linkage::Export);
}

// ==================== module-aware uniqueness ====================

#[test]
fn test_define_symbol_allows_same_name_in_different_modules() {
  let mut m = SqliteSymbolManager::new();
  let loc = SourceLocation::dummy();

  m.set_module_path("math.lale".to_string());
  m.define_variable(
    VarScope::Global,
    "e",
    &loc,
    "u32",
    None,
    Linkage::Export,
    true,
  )
  .unwrap();

  // Same name in a *different* module is allowed (module-aware uniqueness).
  m.set_module_path("physics.lale".to_string());
  m.define_variable(
    VarScope::Global,
    "e",
    &loc,
    "f64",
    None,
    Linkage::Export,
    true,
  )
  .unwrap();

  // A redefinition in the *same* module is still rejected.
  let err = m
    .define_variable(
      VarScope::Global,
      "e",
      &loc,
      "f64",
      None,
      Linkage::Export,
      true,
    )
    .unwrap_err();
  assert!(err.contains("already defined"), "got: {err}");
}

// ==================== cross-module ambiguity (end-to-end) ====================

fn run_main_file(dir: &Path) -> (String, String, bool) {
  run_main_file_with(dir, &[])
}

fn run_main_file_with(dir: &Path, extra: &[&str]) -> (String, String, bool) {
  let main = dir.join("main.lale");
  let out = Command::new(env!("CARGO_BIN_EXE_lale"))
    .args(["run", main.to_str().unwrap(), "--no-color"])
    .args(extra)
    .output()
    .expect("Failed to run lale");
  (
    String::from_utf8_lossy(&out.stdout).to_string(),
    String::from_utf8_lossy(&out.stderr).to_string(),
    out.status.success(),
  )
}

#[test]
fn test_two_modules_can_export_same_named_global() {
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("math.lale"),
    "export var e as u32 = 1\nexport var m as u32 = 2\n",
  )
  .unwrap();
  fs::write(
    dir.path().join("physics.lale"),
    "export var e as f64 = 3.0\nexport var p as f64 = 4.0\n",
  )
  .unwrap();
  // Import only the non-colliding names; both modules still define `e`.
  fs::write(
    dir.path().join("main.lale"),
    "use m from local.math\nuse p from local.physics\nwrite \"ok\"\n",
  )
  .unwrap();

  let (_stdout, stderr, ok) = run_main_file(dir.path());
  assert!(ok, "should compile cleanly, stderr: {stderr}");
}

#[test]
fn test_importing_same_name_from_two_modules_is_ambiguous() {
  let dir = tempfile::tempdir().unwrap();
  fs::write(dir.path().join("math.lale"), "export var e as u32 = 1\n").unwrap();
  fs::write(
    dir.path().join("physics.lale"),
    "export var e as f64 = 3.0\n",
  )
  .unwrap();
  fs::write(
    dir.path().join("main.lale"),
    "use e from local.math\nuse e from local.physics\n",
  )
  .unwrap();

  let (_stdout, stderr, ok) = run_main_file(dir.path());
  assert!(!ok, "importing the same name from two modules should fail");
  assert!(
    stderr.contains("imported multiple times"),
    "expected an 'imported multiple times' error, got: {stderr}"
  );
}

// ==================== user-module IR generation (end-to-end) ====================

#[test]
fn test_user_module_function_import() {
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("math.lale"),
    "export fn double(x as i32) returns i32\n    return x * 2\nend fn\n",
  )
  .unwrap();
  fs::write(
    dir.path().join("main.lale"),
    "use double from local.math\nwrite double(21)\n",
  )
  .unwrap();

  let (stdout, stderr, ok) = run_main_file(dir.path());
  assert!(ok, "program should run, stderr: {stderr}");
  assert!(
    stdout.contains("42"),
    "double(21) should print 42, got: {stdout}"
  );
}

#[test]
fn test_user_module_value_import_read_and_write() {
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("config.lale"),
    "export var retries as u32 = 3\n",
  )
  .unwrap();
  fs::write(
    dir.path().join("main.lale"),
    "use retries from local.config\nwrite retries\nretries = 5\nwrite retries\n",
  )
  .unwrap();

  let (stdout, stderr, ok) = run_main_file(dir.path());
  assert!(ok, "program should run, stderr: {stderr}");
  assert!(
    stdout.contains("3") && stdout.contains("5"),
    "should read 3 then write-through 5, got: {stdout}"
  );
}

#[test]
fn test_user_module_function_references_own_export_global() {
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("math.lale"),
    "export var base as u32 = 10\nexport fn add_base(x as u32) returns u32\n    return x + base\nend fn\n",
  )
  .unwrap();
  fs::write(
    dir.path().join("main.lale"),
    "use add_base from local.math\nwrite add_base(5)\n",
  )
  .unwrap();

  let (stdout, stderr, ok) = run_main_file(dir.path());
  assert!(ok, "program should run, stderr: {stderr}");
  assert!(
    stdout.contains("15"),
    "add_base(5) should print 15, got: {stdout}"
  );
}

#[test]
fn test_user_module_transitive_import() {
  let dir = tempfile::tempdir().unwrap();
  fs::write(dir.path().join("b.lale"), "export var g as u32 = 7\n").unwrap();
  fs::write(
    dir.path().join("a.lale"),
    "use g from local.b\nexport fn get_g() returns u32\n    return g\nend fn\n",
  )
  .unwrap();
  fs::write(
    dir.path().join("main.lale"),
    "use get_g from local.a\nwrite get_g()\n",
  )
  .unwrap();

  let (stdout, stderr, ok) = run_main_file(dir.path());
  assert!(ok, "program should run, stderr: {stderr}");
  assert!(
    stdout.contains("7"),
    "get_g() should print 7, got: {stdout}"
  );
}

// ==================== module-qualified access (`math.e`) ====================

#[test]
fn test_module_qualified_value_access_read_and_write() {
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("math.lale"),
    "export var e as u32 = 42\nexport var m as u32 = 1\n",
  )
  .unwrap();
  // `use m from local.math` brings math into the compilation; `math.e` is then reachable
  // by its qualified name without importing `e`.
  fs::write(
    dir.path().join("main.lale"),
    "use m from local.math\nwrite math.e\nmath.e = 99\nwrite math.e\n",
  )
  .unwrap();

  let (stdout, stderr, ok) = run_main_file(dir.path());
  assert!(ok, "program should run, stderr: {stderr}");
  assert!(
    stdout.contains("42") && stdout.contains("99"),
    "should read 42 then write-through 99, got: {stdout}"
  );
}

#[test]
fn test_same_named_exports_disambiguated_by_qualification() {
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("math.lale"),
    "export var e as u32 = 42\nexport var m as u32 = 1\n",
  )
  .unwrap();
  fs::write(
    dir.path().join("physics.lale"),
    "export var e as f64 = 3.5\nexport var p as f64 = 2.0\n",
  )
  .unwrap();
  // Import `e` from math; access `physics.e` by its qualified name.
  fs::write(
    dir.path().join("main.lale"),
    "use e from local.math\nuse p from local.physics\nwrite e\nwrite physics.e\n",
  )
  .unwrap();

  let (stdout, stderr, ok) = run_main_file(dir.path());
  assert!(ok, "program should run, stderr: {stderr}");
  assert!(
    stdout.contains("42") && stdout.contains("3.5"),
    "should read math.e=42 and physics.e=3.5, got: {stdout}"
  );
}

#[test]
fn test_module_qualified_function_call() {
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("math.lale"),
    "export var e as u32 = 42\nexport fn double(x as i32) returns i32\n    return x * 2\nend fn\n",
  )
  .unwrap();
  // `use e from local.math` brings math into the compilation; `math.double` is then
  // reachable by its qualified name without importing `double`.
  fs::write(
    dir.path().join("main.lale"),
    "use e from local.math\nwrite math.double(21)\n",
  )
  .unwrap();

  let (stdout, stderr, ok) = run_main_file(dir.path());
  assert!(ok, "program should run, stderr: {stderr}");
  assert!(
    stdout.contains("42"),
    "math.double(21) should print 42, got: {stdout}"
  );
}

#[test]
fn test_module_qualified_function_call_unknown_module_rejected() {
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("math.lale"),
    "export var e as u32 = 42\nexport fn double(x as i32) returns i32\n    return x * 2\nend fn\n",
  )
  .unwrap();
  fs::write(
    dir.path().join("main.lale"),
    "use e from local.math\nwrite typo.double(21)\n",
  )
  .unwrap();

  let (_stdout, stderr, ok) = run_main_file(dir.path());
  assert!(!ok, "a qualified call to an unknown module should fail");
  assert!(
    stderr.contains("not exported from module"),
    "expected a 'not exported from module' error, got: {stderr}"
  );
}

// ==================== Imported-global cleanup ====================

/// A non-root module's synthetic `main` (which carries its global cleanup) is
/// not merged into the root. The root epilogue is the single program-end
/// cleanup, so a resize or reassignment performed through an imported name must
/// still release the replacement heap payload (LDP-0003 §2.1.6).
#[test]
fn test_imported_array_global_resize_releases_the_heap_payload() {
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("modgrow.lale"),
    "export var g as array of i32 = [1, 2, 3]\n",
  )
  .unwrap();
  fs::write(
    dir.path().join("main.lale"),
    r#"
use g from local.modgrow

fn check() returns nothing
    write g
    g = [9, 8]
    write g
    grow g by [7]
    write g
    shrink g by 1
    write g
end fn

check()
"#,
  )
  .unwrap();

  let (stdout, stderr, ok) = run_main_file(dir.path());
  assert!(ok, "program should run, stderr: {stderr}");
  assert!(
    stdout.contains("[1, 2, 3]") && stdout.contains("[9, 8, 7]") && stdout.contains("[9, 8]"),
    "stdout: {stdout}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the imported global's heap payload must be freed: {stderr}"
  );

  // The cleanup is part of the merged root IR, so it must survive serialisation.
  let (rt_stdout, rt_stderr, rt_ok) = run_main_file_with(dir.path(), &["--roundtrip"]);
  assert!(rt_ok, "roundtrip run failed: {rt_stderr}");
  assert!(
    rt_stdout.contains("[9, 8, 7]"),
    "roundtrip stdout: {rt_stdout}"
  );
  assert!(
    !rt_stderr.contains("HEAP LEAK"),
    "the roundtrip must also free the imported global's heap payload: {rt_stderr}"
  );
}

/// The same single-cleanup rule applies to a `text` buffer stored in an
/// imported global: the exporter's cleanup has already run, so the root epilogue
/// must free the replacement buffer.
#[test]
fn test_imported_text_global_assignment_releases_the_heap_buffer() {
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("modtext.lale"),
    "export var s as text = \"abc\"\n",
  )
  .unwrap();
  fs::write(
    dir.path().join("main.lale"),
    r#"
use s from local.modtext

s = "hello, " ~ "world"
write s
"#,
  )
  .unwrap();

  let (stdout, stderr, ok) = run_main_file(dir.path());
  assert!(ok, "program should run, stderr: {stderr}");
  assert!(stdout.contains("hello, world"), "stdout: {stdout}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the imported text buffer must be freed: {stderr}"
  );
}

#[test]
fn test_separate_use_statements_for_a_global_and_a_function() {
  // Each `use` names the same module. Duplicate dependency edges used to make
  // the topological sort report an acyclic program as cyclic.
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("modmisc.lale"),
    "export var g as array of i32 = [1, 2, 3]\n\nexport fn double(x as i32) returns i32\n    return x * 2\nend fn\n",
  )
  .unwrap();
  fs::write(
    dir.path().join("main.lale"),
    "use g from local.modmisc\nuse double from local.modmisc\n\nwrite double(21)\nwrite g\n",
  )
  .unwrap();

  let (stdout, stderr, ok) = run_main_file(dir.path());
  assert!(
    ok,
    "separate `use` statements from one module must not look like a cycle: {stderr}"
  );
  assert!(
    stdout.contains("42") && stdout.contains("[1, 2, 3]"),
    "stdout: {stdout}"
  );
}

#[test]
fn test_imported_text_global_reads_its_initial_value() {
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("modtext.lale"),
    "export var s as text = \"abc\"\n",
  )
  .unwrap();
  fs::write(
    dir.path().join("main.lale"),
    "use s from local.modtext\n\nwrite s\n",
  )
  .unwrap();

  let (stdout, stderr, ok) = run_main_file(dir.path());
  assert!(ok, "program should run, stderr: {stderr}");
  assert_eq!(stdout.trim(), "abc", "stdout: {stdout}");
}

#[test]
fn test_imported_array_of_text_global_is_usable() {
  // A non-root module is generated against the merged prelude, so `text` and
  // `__lale_malloc_u64` are available while compiling its global initialiser.
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("modtexts.lale"),
    "export var xs as array of text = [\"a\", \"b\"]\n",
  )
  .unwrap();
  fs::write(
    dir.path().join("main.lale"),
    r#"
use xs from local.modtexts

fn check() returns nothing
    write xs
    grow xs by ["c"]
    write xs
end fn

check()
"#,
  )
  .unwrap();

  let (stdout, stderr, ok) = run_main_file(dir.path());
  assert!(ok, "program should run, stderr: {stderr}");
  assert!(
    stdout.contains("[a, b]") && stdout.contains("[a, b, c]"),
    "stdout: {stdout}"
  );
  assert!(!stderr.contains("HEAP LEAK"), "stderr: {stderr}");
}

#[test]
fn test_imported_struct_with_array_global_is_usable() {
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("modbag.lale"),
    "type Bag\n    items as array of i32\n    label as u8\nend type\n\nexport var bag as Bag = Bag([1, 2], 7 as u8)\n",
  )
  .unwrap();
  fs::write(
    dir.path().join("main.lale"),
    r#"
use bag from local.modbag

fn check() returns nothing
    write bag.items
    grow bag.items by [3]
    write bag.items
    write bag.label
end fn

check()
"#,
  )
  .unwrap();

  let (stdout, stderr, ok) = run_main_file(dir.path());
  assert!(ok, "program should run, stderr: {stderr}");
  assert!(
    stdout.contains("[1, 2]") && stdout.contains("[1, 2, 3]") && stdout.contains("7"),
    "stdout: {stdout}"
  );
  assert!(!stderr.contains("HEAP LEAK"), "stderr: {stderr}");

  let (rt_stdout, rt_stderr, rt_ok) = run_main_file_with(dir.path(), &["--roundtrip"]);
  assert!(rt_ok, "roundtrip run failed: {rt_stderr}");
  assert!(
    rt_stdout.contains("[1, 2, 3]"),
    "roundtrip stdout: {rt_stdout}"
  );
  assert!(!rt_stderr.contains("HEAP LEAK"), "stderr: {rt_stderr}");
}

#[test]
fn test_module_ffi_return_contract_reaches_the_merged_module() {
  // The contract on an imported signature is data that code generation and IR
  // serialisation need, unlike a contract-free extern declaration. It must
  // survive the merge of a non-root module into the root module.
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("ffiwrap.lale"),
    "import fn signature lib_ints(n as u64) returns copy array of i32 of n elements\n\n\
     export var ready as u8 = 1\n",
  )
  .unwrap();
  fs::write(
    dir.path().join("main.lale"),
    "use ready from local.ffiwrap\n\nwrite ready\n",
  )
  .unwrap();

  let (stdout, stderr, ok) = run_main_file_with(dir.path(), &["--print-ir"]);
  assert!(ok, "program should run, stderr: {stderr}");
  assert!(stdout.contains('1'), "stdout: {stdout}");
  assert!(
    stderr.contains("declare @lib_ints(u64) -> ptr [copy array 1 0]"),
    "the FFI return contract must survive the module merge; IR was:\n{stderr}"
  );
}

#[test]
fn test_module_ffi_return_call_is_materialised() {
  // The call site inside a non-root module builds the descriptor there, so the
  // generated code (not just the extern declaration) must survive the merge.
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("ffiwrap.lale"),
    "import fn signature malloc(n as u64) returns ref of array of i8 of n elements\n\n\
     export fn fetch(n as u64) returns u64\n    var r as ref of array of i8 = malloc(n)\n    return r.elements\nend fn\n",
  )
  .unwrap();
  fs::write(
    dir.path().join("main.lale"),
    "use fetch from local.ffiwrap\n\nwrite fetch(4 as u64)\n",
  )
  .unwrap();

  let (stdout, stderr, ok) = run_main_file_with(dir.path(), &["--roundtrip"]);
  assert!(ok, "program should run, stderr: {stderr}");
  assert!(
    stdout.contains('4'),
    "the descriptor must be built at the module's call site; stdout: {stdout}"
  );
}

#[test]
fn test_module_ffi_text_hook_declaration_reaches_the_root() {
  // `__lale_text_scan_bytes` is emitted by code generation and carries no
  // contract, so the merge must copy it because a merged function calls it.
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("ffiwrap.lale"),
    "import fn signature malloc(n as u64) returns copy text of n chars\n\n\
     export fn empty_text() returns text\n    var t as text = malloc(0 as u64)\n    return t\nend fn\n",
  )
  .unwrap();
  fs::write(
    dir.path().join("main.lale"),
    "use empty_text from local.ffiwrap\n\nwrite empty_text()\n",
  )
  .unwrap();

  let (stdout, stderr, ok) = run_main_file_with(dir.path(), &["--print-ir"]);
  assert!(ok, "program should run, stderr: {stderr}");
  assert_eq!(stdout, "\n", "stderr: {stderr}");
  assert!(
    stderr.contains("declare @__lale_text_scan_bytes"),
    "the compiler-emitted text hook must be declared in the merged module; IR:\n{stderr}"
  );
}

/// A semantic error in a `use`d module fails the build and is reported against
/// that module's own path (review E3/E6, decided D6).
#[test]
fn test_dependency_module_semantic_error_is_reported() {
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("bad.lale"),
    "export fn leak() returns ref of array of i32\n    var xs as array of i32 = [1, 2]\n    return ref to xs\nend fn\n",
  )
  .unwrap();
  fs::write(
    dir.path().join("main.lale"),
    "use leak from local.bad\nwrite 1 as i32\n",
  )
  .unwrap();

  let (stdout, stderr, success) = run_main_file_with(dir.path(), &[]);
  assert!(
    !success,
    "a dependency module's escape error must fail the build; stdout: {stdout}, stderr: {stderr}"
  );
  assert!(
    stderr.contains("bad.lale"),
    "the diagnostic must name the dependency module, got: {stderr}"
  );
  assert!(
    stderr.contains("reference") && stderr.contains("escape"),
    "the diagnostic must name the escape, got: {stderr}"
  );
}
