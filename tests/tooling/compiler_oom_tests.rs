//! Compiler out-of-memory reporting and its hidden test injection
//! (LDP-0003 C4-7 / implementation-plan Phase 10).
//!
//! A compiler allocation that cannot be served must print a fixed message and
//! exit with the defined status, never a raw allocator abort. The injection
//! environment variables let the tests force the failure without requesting
//! gigabytes from the OS.

use std::io::Write;
use std::process::{Command, Stdio};

/// Run `lale run --no-color -` with the two OOM injection variables cleared
/// unless `extra_env` sets them.
fn run_lale_with_env(code: &str, extra_env: &[(&str, &str)]) -> (String, String, Option<i32>) {
  let mut command = Command::new(env!("CARGO_BIN_EXE_lale"));
  command
    .current_dir(env!("CARGO_MANIFEST_DIR"))
    .args(["run", "--no-color", "-"])
    .env_remove("LALE_COMPILER_OOM_AT")
    .env_remove("LALE_COMPILER_OOM_PHASE")
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
  for (key, value) in extra_env {
    command.env(key, value);
  }
  let mut child = command.spawn().expect("failed to spawn lale");
  {
    let mut stdin = child.stdin.take().expect("failed to open stdin");
    stdin
      .write_all(code.as_bytes())
      .expect("failed to write to stdin");
  }
  let output = child.wait_with_output().expect("failed to wait for lale");
  (
    String::from_utf8_lossy(&output.stdout).to_string(),
    String::from_utf8_lossy(&output.stderr).to_string(),
    output.status.code(),
  )
}

const FOLD_PROGRAM: &str = r#"
var big as array of i32 of 1000 elements filled with 0

fn check() returns nothing
    write big.elements
end fn

check()
"#;

/// A fold failure names the folding phase and exits with the defined status.
#[test]
fn compiler_oom_in_a_fold_reports_the_phase_and_exits() {
  let (stdout, stderr, code) = run_lale_with_env(
    FOLD_PROGRAM,
    &[
      ("LALE_COMPILER_OOM_AT", "1"),
      ("LALE_COMPILER_OOM_PHASE", "folding"),
    ],
  );
  assert_eq!(
    code,
    Some(1),
    "the compiler must exit with the defined status, stderr: {stderr}"
  );
  assert!(
    stderr.contains("out of memory while compiling"),
    "expected the fixed OOM message, got: {stderr}"
  );
  assert!(
    stderr.contains("folding a module-level initialiser"),
    "expected the fold phase label, got: {stderr}"
  );
  assert!(
    stderr.contains("the compiler cannot continue"),
    "expected the fixed suffix, got: {stderr}"
  );
  assert!(
    stdout.is_empty(),
    "no program output expected, got: {stdout}"
  );
}

/// Without a phase filter the first counted allocation fails with the generic
/// message (no phase label).
#[test]
fn compiler_oom_outside_a_phase_reports_the_generic_message() {
  let (stdout, stderr, code) = run_lale_with_env(FOLD_PROGRAM, &[("LALE_COMPILER_OOM_AT", "1")]);
  assert_eq!(
    code,
    Some(1),
    "the compiler must exit with the defined status, stderr: {stderr}"
  );
  assert!(
    stderr.contains("out of memory while compiling"),
    "expected the fixed OOM message, got: {stderr}"
  );
  assert!(
    !stderr.contains("folding a module-level initialiser"),
    "no phase label is expected outside a phase, got: {stderr}"
  );
  assert!(
    stdout.is_empty(),
    "no program output expected, got: {stdout}"
  );
}

/// With the injection disarmed the same program runs normally.
#[test]
fn compiler_oom_injection_disarmed_runs_normally() {
  let (stdout, stderr, code) = run_lale_with_env(FOLD_PROGRAM, &[]);
  assert_eq!(code, Some(0), "the program must run: {stderr}");
  assert_eq!(stdout.trim(), "1000", "stderr: {stderr}");
}

/// A phase filter that never matches leaves the injection unarmed for every
/// allocation, so the program still runs.
#[test]
fn compiler_oom_phase_filter_skips_other_phases() {
  let (stdout, stderr, code) = run_lale_with_env(
    FOLD_PROGRAM,
    &[
      ("LALE_COMPILER_OOM_AT", "1"),
      ("LALE_COMPILER_OOM_PHASE", "no such phase"),
    ],
  );
  assert_eq!(
    code,
    Some(0),
    "unmatched phase filter must not fire: {stderr}"
  );
  assert_eq!(stdout.trim(), "1000", "stderr: {stderr}");
}
