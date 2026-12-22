//! Cross-module runtime coverage for references to imported globals and
//! reference-typed parameters passed across module boundaries (LDP-0013
//! §3.1.4).

use std::fs;
use std::path::Path;
use std::process::Command;

fn run_main_file(dir: &Path) -> (String, String, bool) {
  let main = dir.join("main.lale");
  let out = Command::new(env!("CARGO_BIN_EXE_lale"))
    .args(["run", main.to_str().unwrap(), "--no-color"])
    .output()
    .expect("Failed to run lale");
  (
    String::from_utf8_lossy(&out.stdout).to_string(),
    String::from_utf8_lossy(&out.stderr).to_string(),
    out.status.success(),
  )
}

#[test]
fn ref_to_imported_scalar_global_reads_writes_and_sees_reassignment() {
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("state.lale"),
    "export var counter as i32 = 5\n",
  )
  .unwrap();
  fs::write(
    dir.path().join("main.lale"),
    r#"use counter from local.state

fn bump(r as ref of i32) returns nothing
    value at r = (value at r) + 1
end fn

fn check() returns nothing
    bump(ref to counter)
    write counter
    counter = 20
    var r as ref of i32 = ref to counter
    value at r = (value at r) + 2
    write counter
end fn

check()
"#,
  )
  .unwrap();

  let (stdout, stderr, ok) = run_main_file(dir.path());
  assert!(ok, "program should run, stderr: {stderr}");
  assert_eq!(stdout.trim(), "6\n22", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "stderr: {stderr}");
}

#[test]
fn ref_to_imported_lexicon_global_mutates_through_reference() {
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("state.lale"),
    "export var table as lexicon of text to i64 = {\"a\": 1}\n",
  )
  .unwrap();
  fs::write(
    dir.path().join("main.lale"),
    r#"use table from local.state

fn check() returns nothing
    var r as ref of lexicon of text to i64 = ref to table
    "b" in r = 2
    write "{table.elements} {r.elements}"
    var b as i64? = "b" in r
    when b has value
        write "b={value of b}"
    end when
end fn

check()
"#,
  )
  .unwrap();

  let (stdout, stderr, ok) = run_main_file(dir.path());
  assert!(ok, "program should run, stderr: {stderr}");
  assert_eq!(stdout.trim(), "2 2\nb=2", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "stderr: {stderr}");
}

#[test]
fn exported_functions_accept_and_forward_reference_parameters() {
  let dir = tempfile::tempdir().unwrap();
  fs::write(
    dir.path().join("helper.lale"),
    r#"export fn add(l as ref of lexicon of text to i64) returns nothing
    "b" in l = 2
end fn

export fn get_a(l as readonly ref of lexicon of text to i64) returns i64
    var v as i64? = "a" in l
    when v has value
        return value of v
    end when
    return 0 as i64
end fn
"#,
  )
  .unwrap();
  fs::write(
    dir.path().join("main.lale"),
    r#"use add, get_a from local.helper

fn check() returns nothing
    var lex as lexicon of text to i64 = {"a": 1}
    add(ref to lex)
    write "{get_a(ref to lex)} {lex.elements}"
end fn

check()
"#,
  )
  .unwrap();

  let (stdout, stderr, ok) = run_main_file(dir.path());
  assert!(ok, "program should run, stderr: {stderr}");
  assert_eq!(stdout.trim(), "1 2", "stderr: {stderr}");
  assert!(!stderr.contains("HEAP LEAK"), "stderr: {stderr}");
}
