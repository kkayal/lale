//! Module-load construction for `lexicon` globals in imported modules (LDP-0005
//! §2, criterion 27; Phase 6).
//!
//! A module-level lexicon in a non-root module is constructed at load time in
//! dependency order, before the root's top-level code runs. Failure during that
//! construction is fatal and leaves no partially initialised global observable.

use std::process::Command;

/// Compile and run a temp-directory program with helper modules and extra CLI
/// arguments. Returns `(stdout, stderr, success)`.
fn run_lale_with_modules(
  modules: &[(&str, &str)],
  main: &str,
  extra_args: &[&str],
) -> (String, String, bool) {
  let dir = tempfile::tempdir().expect("Failed to create temp dir");
  for (name, source) in modules {
    std::fs::write(dir.path().join(name), source).expect("Failed to write module file");
  }
  let main_path = dir.path().join("main.lale");
  std::fs::write(&main_path, main).expect("Failed to write main.lale");

  let mut command = Command::new(env!("CARGO_BIN_EXE_lale"));
  command.current_dir(env!("CARGO_MANIFEST_DIR"));
  command.args(["run", "--no-color"]);
  command.args(extra_args);
  command.arg(main_path.to_str().expect("main path is UTF-8"));
  let output = command.output().expect("Failed to run lale");
  (
    String::from_utf8_lossy(&output.stdout).to_string(),
    String::from_utf8_lossy(&output.stderr).to_string(),
    output.status.success(),
  )
}

/// A lexicon global exported by an imported module is initialised at module
/// load, so the root sees its entries and can mutate them in place.
#[test]
fn imported_module_lexicon_global_is_constructed_at_load() {
  let (stdout, stderr, ok) = run_lale_with_modules(
    &[(
      "helper.lale",
      r#"
export var g as lexicon of text to i64 = {"a": 1}

export fn mutate_g() returns nothing
    "b" in g = 2
end fn
"#,
    )],
    r#"
use g, mutate_g from local.helper

fn show() returns nothing
    write "{g.elements}"
    var x as i64? = "a" in g
    when x has value
        write "a={value of x}"
    end when
    mutate_g()
    write "{g.elements}"
    var y as i64? = "b" in g
    when y has value
        write "b={value of y}"
    end when
end fn

show()
"#,
    &[],
  );
  assert!(ok, "program failed: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "imported module lexicon leaked: {stderr}"
  );
  assert_eq!(stdout.trim(), "1\na=1\n2\nb=2", "stderr: {stderr}");
}

/// Two imported modules with lexicon globals both initialise; a dependent
/// module's initialisation runs in dependency order before the root uses it.
#[test]
fn imported_module_lexicon_globals_initialize_in_dependency_order() {
  let (stdout, stderr, ok) = run_lale_with_modules(
    &[
      (
        "helper_a.lale",
        r#"
export var a as lexicon of text to i64 = {"a": 1}

export fn touch_a() returns u64
    return a.elements
end fn
"#,
      ),
      (
        "helper_b.lale",
        r#"
use touch_a from local.helper_a

export var b as lexicon of text to i64 = {"b": 2}

export fn check_both() returns nothing
    write "{b.elements}"
    write "{touch_a()}"
end fn
"#,
      ),
    ],
    r#"
use check_both from local.helper_b

check_both()
"#,
    &[],
  );
  assert!(ok, "program failed: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "imported module lexicon leaked: {stderr}"
  );
  assert_eq!(stdout.trim(), "1\n1", "stderr: {stderr}");
}

/// Allocation failure during an imported module's lexicon construction aborts
/// before any root top-level code runs, with a clean diagnostic and no leak.
#[test]
fn imported_module_lexicon_failure_aborts_before_root_top_level_code() {
  let modules = &[(
    "helper.lale",
    r#"
export var g as lexicon of text to i64 = {"x": 1, "y": 2}
"#,
  )];
  let main = r#"
use g from local.helper

write "top-level ran"
write "{g.elements}"
"#;

  let (stdout, stderr, ok) = run_lale_with_modules(modules, main, &[]);
  assert!(ok, "uncapped program failed: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "imported module lexicon leaked: {stderr}"
  );
  assert_eq!(stdout.trim(), "top-level ran\n2", "stderr: {stderr}");

  let (stdout, stderr, ok) = run_lale_with_modules(modules, main, &["--alloc-fail-at", "1"]);
  assert!(!ok, "the module-level literal must fail at allocation 1");
  assert!(
    stdout.trim().is_empty(),
    "root top-level code ran despite the failed module literal: {stdout:?}"
  );
  assert!(
    stderr.contains("lexicon literal construction failed"),
    "diagnostic must mention lexicon literal construction failure: {stderr}"
  );
  assert!(
    !stderr.contains("internal compiler error"),
    "failed module construction caused an internal error: {stderr}"
  );
  assert!(
    !stderr.contains("HEAP LEAK"),
    "failed module construction leaked memory: {stderr}"
  );
}

/// Reassigning an imported module lexicon destroys the previous descriptor's
/// entries before storing the new value (no leak of the old key and buffers).
#[test]
fn reassigning_imported_module_lexicon_frees_previous_entries() {
  let (stdout, stderr, ok) = run_lale_with_modules(
    &[(
      "helper.lale",
      r#"
export var g as lexicon of text to i64 = {"a": 1}
"#,
    )],
    r#"
use g from local.helper

fn replace() returns nothing
    g = {"b": 2}
    write "{g.elements}"
    var v as i64? = "b" in g
    when v has value
        write "b={value of v}"
    end when
end fn

replace()
"#,
    &[],
  );
  assert!(ok, "program failed: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "reassigning an imported lexicon leaked its previous entries: {stderr}"
  );
  assert_eq!(stdout.trim(), "1\nb=2", "stderr: {stderr}");
}

/// Text keys and values in an imported module lexicon are released at program
/// exit through the root cleanup pass.
#[test]
fn imported_module_text_lexicon_is_freed_at_exit() {
  let (stdout, stderr, ok) = run_lale_with_modules(
    &[(
      "helper.lale",
      r#"
export var g as lexicon of text to text = {"a": "alpha", "b": "beta"}
"#,
    )],
    r#"
use g from local.helper

fn show() returns nothing
    var a as text? = "a" in g
    when a has value
        write "{value of a}"
    end when
end fn

show()
"#,
    &[],
  );
  assert!(ok, "program failed: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "imported text lexicon leaked at exit: {stderr}"
  );
  assert_eq!(stdout.trim(), "alpha", "stderr: {stderr}");
}
