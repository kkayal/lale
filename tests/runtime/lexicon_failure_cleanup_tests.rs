//! Lexicon failure-path cleanup (LDP-0005 criterion 49).
//!
//! When operand evaluation fails after a receiver was captured, the capture
//! (a copy-on-capture snapshot, or the operation/statement temporaries created
//! while evaluating operands) is released during unwinding: no leak, no
//! retained object past the failed operation, and no destructor run twice.
//! Both reads/membership and compound-receiver mutations are covered, with
//! ordinary evaluation failures (traps) as well as `--alloc-fail-at` injection.
//!
//! Aborted runs report every live heap buffer, including live locals of
//! abandoned frames (LDP-0003 Z3.17), so the assertions compare against a
//! baseline with the same live source state and require that the failed
//! operation leaves no extra allocation behind.

use std::io::Write;
use std::process::{Command, Stdio};

/// Run Lale code through the interpreter with extra CLI arguments, capturing
/// `(stdout, stderr, success)`.
fn run_lale_with_args(args: &[&str], code: &str) -> (String, String, bool) {
  let mut child = Command::new(env!("CARGO_BIN_EXE_lale"))
    .current_dir(env!("CARGO_MANIFEST_DIR"))
    .args(args)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .expect("failed to spawn lale");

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
    output.status.success(),
  )
}

/// Count the leaked allocations reported by the interpreter.
fn heap_leak_count(stderr: &str) -> usize {
  stderr
    .lines()
    .find_map(|line| line.strip_prefix("HEAP LEAK: "))
    .and_then(|rest| rest.split_whitespace().next())
    .and_then(|count| count.parse().ok())
    .unwrap_or(0)
}

/// Run a program with the allocation cap armed at `index`.
fn run_capped(code: &str, index: u64) -> (String, String, bool) {
  let n = index.to_string();
  run_lale_with_args(&["run", "--no-color", "--alloc-fail-at", &n, "-"], code)
}

/// Assert the failure did not come from a compiler invariant.
fn assert_no_internal_error(stderr: &str, index: u64) {
  assert!(
    !stderr.contains("internal compiler error"),
    "allocation {index} caused an internal error: {stderr}"
  );
  assert!(
    !stderr.contains("memory safety violation") && !stderr.contains("overlapping regions"),
    "allocation {index} triggered a memory safety violation: {stderr}"
  );
}

/// The residual leak count of a program that traps while `setup` is live.
/// It is the baseline a failed operand evaluation is allowed to leave behind.
fn live_baseline(setup: &str) -> usize {
  let code = format!(
    r#"
var missing as text? = nothing

fn trap() returns text
    return value of missing
end fn

fn check() returns nothing
{setup}
    write trap()
end fn
check()
"#
  );
  let (_, stderr, ok) = run_lale_with_args(
    &["run", "--no-color", "--alloc-fail-at", "1000", "-"],
    &code,
  );
  assert!(!ok, "the baseline must trap: {stderr}");
  assert!(
    stderr.contains("unwrapped absent optional"),
    "the baseline must fail by the intended trap: {stderr}"
  );
  heap_leak_count(&stderr)
}

/// A read with a call-containing key takes a copy-on-capture snapshot before
/// the key runs. When the key traps, the snapshot is released during unwinding,
/// leaving exactly the baseline a non-capturing key leaves.
#[test]
fn read_capture_snapshot_is_released_when_key_evaluation_traps() {
  fn program(key_expr: &str) -> String {
    format!(
      r#"
var t as lexicon of text to i64 = {{"a": 1}}
var missing as text? = nothing

fn key_trap() returns text
    return value of missing
end fn

fn check() returns nothing
    var v as i64? = {key_expr} in t
    when v has value
        write "{{value of v}}"
    end when
end fn

check()
"#
    )
  }

  let (_, snap_err, snap_ok) = run_lale_with_args(
    &["run", "--no-color", "--alloc-fail-at", "1000", "-"],
    &program("key_trap()"),
  );
  let (_, plain_err, plain_ok) = run_lale_with_args(
    &["run", "--no-color", "--alloc-fail-at", "1000", "-"],
    &program("(value of missing)"),
  );
  assert!(!snap_ok, "the captured read must trap: {snap_err}");
  assert!(!plain_ok, "the baseline read must trap: {plain_err}");
  assert!(
    snap_err.contains("unwrapped absent optional")
      && plain_err.contains("unwrapped absent optional"),
    "the intended trap must fire: {snap_err}"
  );
  assert_eq!(
    heap_leak_count(&snap_err),
    heap_leak_count(&plain_err),
    "a failed key evaluation must release the captured snapshot:\n{snap_err}\n---\n{plain_err}"
  );
}

/// Membership uses the same copy-on-capture mechanism as a read (criterion 9),
/// so a failed key evaluation releases its snapshot too.
#[test]
fn membership_capture_snapshot_is_released_when_key_evaluation_traps() {
  fn program(key_expr: &str) -> String {
    format!(
      r#"
var t as lexicon of text to i64 = {{"a": 1}}
var missing as text? = nothing

fn key_trap() returns text
    return value of missing
end fn

fn check() returns nothing
    var present as bool = {key_expr} in t exists
    when present
        write "yes"
    end when
end fn

check()
"#
    )
  }

  let (_, snap_err, snap_ok) = run_lale_with_args(
    &["run", "--no-color", "--alloc-fail-at", "1000", "-"],
    &program("key_trap()"),
  );
  let (_, plain_err, plain_ok) = run_lale_with_args(
    &["run", "--no-color", "--alloc-fail-at", "1000", "-"],
    &program("(value of missing)"),
  );
  assert!(!snap_ok && !plain_ok);
  assert!(
    snap_err.contains("unwrapped absent optional")
      && plain_err.contains("unwrapped absent optional"),
    "the intended trap must fire: {snap_err}"
  );
  assert_eq!(
    heap_leak_count(&snap_err),
    heap_leak_count(&plain_err),
    "a failed membership key must release the captured snapshot:\n{snap_err}\n---\n{plain_err}"
  );
}

/// A failure inside the key call itself unwinds through the callee frame and
/// releases the caller's captured snapshot. The live source lexicon and the
/// callee's own local remain in the diagnostic residual.
#[test]
fn read_capture_snapshot_is_released_when_key_call_traps_after_allocating() {
  fn program(body: &str) -> String {
    format!(
      r#"
var missing as text? = nothing

fn make_key() returns text
    var first as text = "hello" ~ "!"
    return value of missing
end fn

fn check() returns nothing
    var t as lexicon of text to i64 = {{"a": 1}}
{body}
end fn
check()
"#
    )
  }

  let (_, captured_err, captured_ok) = run_lale_with_args(
    &["run", "--no-color", "--alloc-fail-at", "1000", "-"],
    &program("    var v as i64? = make_key() in t"),
  );
  let (_, baseline_err, baseline_ok) = run_lale_with_args(
    &["run", "--no-color", "--alloc-fail-at", "1000", "-"],
    &program("    write make_key()"),
  );
  assert!(!captured_ok && !baseline_ok);
  assert!(
    captured_err.contains("unwrapped absent optional")
      && baseline_err.contains("unwrapped absent optional"),
    "the intended trap must fire: {captured_err}"
  );
  assert_eq!(
    heap_leak_count(&captured_err),
    heap_leak_count(&baseline_err),
    "unwinding through the key call must release the snapshot:\n{captured_err}\n---\n{baseline_err}"
  );
}

/// Injection into the read path: every failure while constructing the snapshot
/// or copying the result out leaves only the live source lexicon's buffers.
#[test]
fn read_capture_snapshot_is_released_on_injected_allocation_failure() {
  let code = r#"
fn key() returns text
    return "a"
end fn

fn check() returns nothing
    var t as lexicon of text to text = {"a": "alpha"}
    var v as text? = key() in t
    when v has value
        write "{value of v}"
    end when
end fn
check()
"#;
  let baseline = live_baseline("    var t as lexicon of text to text = {\"a\": \"alpha\"}");
  assert!(
    baseline > 0,
    "the live source lexicon must be counted in the baseline"
  );

  let mut saw_read_failure = false;
  let mut reached_success = false;
  for index in 1..=24 {
    let (stdout, stderr, ok) = run_capped(code, index);
    assert_no_internal_error(&stderr, index);
    if ok {
      assert_eq!(stdout.trim(), "alpha", "stderr: {stderr}");
      assert_eq!(heap_leak_count(&stderr), 0, "stderr: {stderr}");
      reached_success = true;
      break;
    }
    if stderr.contains("allocation failed while formatting a value") {
      continue;
    }
    let leaks = heap_leak_count(&stderr);
    if stderr.contains("lexicon literal construction failed") {
      assert_eq!(
        leaks, 0,
        "a failed literal must release its partial work (allocation {index}): {stderr}"
      );
    } else {
      assert!(
        stderr.contains("allocation failed while copying a lexicon")
          || stderr.contains("allocation failed while copying a text value"),
        "allocation {index} failed in an unexpected place: {stderr}"
      );
      assert_eq!(
        leaks, baseline,
        "a failed read must release the snapshot and leave only the live source \
         (allocation {index}): {stderr}"
      );
      saw_read_failure = true;
    }
  }
  assert!(
    saw_read_failure,
    "the sweep never reached a snapshot or read copy failure"
  );
  assert!(
    reached_success,
    "the allocation cap never passed the program's allocations"
  );
}

/// A compound-receiver mutation captures the receiver by reference. A key
/// temporary built during operand evaluation is released when the value
/// expression traps, leaving the same residual as a key without a temporary.
#[test]
fn compound_receiver_mutation_releases_key_temporary_on_value_trap() {
  fn program(key_expr: &str) -> String {
    format!(
      r#"
var missing as text? = nothing

fn boom() returns text
    return value of missing
end fn

fn check() returns nothing
    var a as array of lexicon of text to text = [{{"a": "x"}}]
    {key_expr} in a[1] = boom()
end fn
check()
"#
    )
  }

  let (_, temp_err, temp_ok) = run_lale_with_args(
    &["run", "--no-color", "--alloc-fail-at", "1000", "-"],
    &program("(\"k1\" ~ \"k2\")"),
  );
  let (_, plain_err, plain_ok) = run_lale_with_args(
    &["run", "--no-color", "--alloc-fail-at", "1000", "-"],
    &program("\"k\""),
  );
  assert!(!temp_ok && !plain_ok);
  assert!(
    temp_err.contains("unwrapped absent optional")
      && plain_err.contains("unwrapped absent optional"),
    "the intended trap must fire: {temp_err}"
  );
  assert_eq!(
    heap_leak_count(&temp_err),
    heap_leak_count(&plain_err),
    "a failed compound mutation must release its key temporary:\n{temp_err}\n---\n{plain_err}"
  );
}

/// The same cleanup applies when the mutation receiver is a `ref of lexicon`
/// parameter (the single caller descriptor aliased in place, LDP-0005 §2).
#[test]
fn ref_parameter_mutation_releases_key_temporary_on_value_trap() {
  fn program(key_expr: &str) -> String {
    format!(
      r#"
var missing as text? = nothing

fn boom() returns text
    return value of missing
end fn

fn bump(t as ref of lexicon of text to text) returns nothing
    {key_expr} in t = boom()
end fn

fn check() returns nothing
    var t as lexicon of text to text = {{"a": "alpha"}}
    bump(ref to t)
end fn
check()
"#
    )
  }

  let (_, temp_err, temp_ok) = run_lale_with_args(
    &["run", "--no-color", "--alloc-fail-at", "1000", "-"],
    &program("(\"k1\" ~ \"k2\")"),
  );
  let (_, plain_err, plain_ok) = run_lale_with_args(
    &["run", "--no-color", "--alloc-fail-at", "1000", "-"],
    &program("\"k\""),
  );
  assert!(!temp_ok && !plain_ok);
  assert!(
    temp_err.contains("unwrapped absent optional")
      && plain_err.contains("unwrapped absent optional"),
    "the intended trap must fire: {temp_err}"
  );
  assert_eq!(
    heap_leak_count(&temp_err),
    heap_leak_count(&plain_err),
    "a failed ref-parameter mutation must release its key temporary:\n{temp_err}\n---\n{plain_err}"
  );
}

/// Injection into a compound-receiver mutation: the key temporary was
/// registered before the value expression runs, so a failed value copy releases
/// it. The residual is the live array element's lexicon plus the callee local
/// of the failed call.
#[test]
fn compound_receiver_mutation_releases_key_temporary_on_allocation_failure() {
  let code = r#"
var g as text = "key"

fn value_alloc() returns text
    var first as text = "hello" ~ "!"
    var second as text = g
    return second
end fn

fn check() returns nothing
    var a as array of lexicon of text to text = [{"a": "x"}]
    ("k1" ~ "k2") in a[1] = value_alloc()
    write "{a[1].elements}"
end fn
check()
"#;
  let baseline = live_baseline(
    "    var a as array of lexicon of text to text = [{\"a\": \"x\"}]\n    (\"k1\" ~ \"k2\") in a[1] = trap()",
  );
  assert!(baseline > 0, "the live lexicon element must be counted");

  let mut saw_value_failure = false;
  let mut reached_success = false;
  for index in 1..=16 {
    let (stdout, stderr, ok) = run_capped(code, index);
    assert_no_internal_error(&stderr, index);
    if ok {
      // A non-fatal insertion failure (`elements` still 1) also completes the
      // run; continue until the full success state (two entries).
      if stdout.trim() == "2" {
        assert_eq!(heap_leak_count(&stderr), 0, "stderr: {stderr}");
        reached_success = true;
        break;
      }
      continue;
    }
    if stderr.contains("allocation failed while formatting a value") {
      continue;
    }
    let leaks = heap_leak_count(&stderr);
    if stderr.contains("lexicon literal construction failed") {
      assert_eq!(
        leaks, 0,
        "a failed literal must release its partial work (allocation {index}): {stderr}"
      );
    } else {
      assert!(
        stderr.contains("allocation failed while copying a text value"),
        "allocation {index} failed in an unexpected place: {stderr}"
      );
      assert!(
        stderr.contains("value_alloc"),
        "allocation {index} should fail inside the value call: {stderr}"
      );
      // The callee's `first` local is a live local of an abandoned frame
      // (LDP-0003 Z3.17 baseline), one allocation beyond the live source.
      assert_eq!(
        leaks,
        baseline + 1,
        "a failed value evaluation must release the key temporary (allocation {index}): {stderr}"
      );
      saw_value_failure = true;
    }
  }
  assert!(
    saw_value_failure,
    "the sweep never reached a value-expression allocation failure"
  );
  assert!(
    reached_success,
    "the allocation cap never passed the program's allocations"
  );
}

/// A failed lexicon literal releases the key/value temporaries already built,
/// including a temporary returned by a nested call.
#[test]
fn lexicon_literal_failure_releases_entry_temporaries() {
  let code = r#"
fn mk() returns text
    return "x" ~ "y"
end fn

fn check() returns nothing
    var t as lexicon of text to text = {"a": "v", "b": mk()}
    write "{t.elements}"
end fn
check()
"#;
  let mut saw_failure = false;
  let mut reached_success = false;
  for index in 1..=16 {
    let (stdout, stderr, ok) = run_capped(code, index);
    assert_no_internal_error(&stderr, index);
    if ok {
      assert_eq!(stdout.trim(), "2", "stderr: {stderr}");
      assert_eq!(heap_leak_count(&stderr), 0, "stderr: {stderr}");
      reached_success = true;
      break;
    }
    if stderr.contains("allocation failed while formatting a value") {
      continue;
    }
    assert!(
      stderr.contains("lexicon literal construction failed"),
      "allocation {index} aborted for an unexpected reason: {stderr}"
    );
    assert_eq!(
      heap_leak_count(&stderr),
      0,
      "a failed literal must release its key/value temporaries (allocation {index}): {stderr}"
    );
    saw_failure = true;
  }
  assert!(
    saw_failure,
    "the sweep never reached a fatal literal construction failure"
  );
  assert!(
    reached_success,
    "the allocation cap never passed the program's allocations"
  );
}

/// A traversal entry read deep-copies the key before the value. A failure while
/// copying the value releases the already-copied key; every failure in the
/// entry read leaves only the live source lexicon.
#[test]
fn traversal_entry_copy_failure_releases_partial_key_copy() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to text = {"a": "alpha"}
    loop over t with k and v
        write "{k}={v}"
    end loop
end fn
check()
"#;
  let baseline = live_baseline("    var t as lexicon of text to text = {\"a\": \"alpha\"}");
  assert!(baseline > 0, "the live source lexicon must be counted");

  let mut read_failures = 0usize;
  let mut reached_success = false;
  for index in 1..=16 {
    let (stdout, stderr, ok) = run_capped(code, index);
    assert_no_internal_error(&stderr, index);
    if ok {
      assert_eq!(stdout.trim(), "a=alpha", "stderr: {stderr}");
      assert_eq!(heap_leak_count(&stderr), 0, "stderr: {stderr}");
      reached_success = true;
      break;
    }
    if stderr.contains("allocation failed while formatting a value") {
      continue;
    }
    let leaks = heap_leak_count(&stderr);
    if stderr.contains("lexicon literal construction failed") {
      assert_eq!(
        leaks, 0,
        "a failed literal must release its partial work (allocation {index}): {stderr}"
      );
    } else {
      assert!(
        stderr.contains("allocation failed while copying a text value"),
        "allocation {index} failed in an unexpected place: {stderr}"
      );
      assert_eq!(
        leaks, baseline,
        "a failed entry read must release a partial key copy (allocation {index}): {stderr}"
      );
      read_failures += 1;
    }
  }
  assert!(
    read_failures >= 2,
    "the sweep must reach both the key copy and the value copy failure, saw {read_failures}"
  );
  assert!(
    reached_success,
    "the allocation cap never passed the program's allocations"
  );
}

/// A successful read with a captured snapshot and a successful compound
/// mutation destroy each value exactly once: correct output and no leak.
#[test]
fn capture_and_mutation_success_paths_destroy_once() {
  let code = r#"
fn key() returns text
    return "a"
end fn

fn key2() returns text
    return "y"
end fn

fn check() returns nothing
    var t as lexicon of text to text = {"a": "alpha", "b": "beta"}
    var v as text? = key() in t
    when v has value
        write "{value of v}"
    end when
    when v has no value
        write "none"
    end when
    var a as array of lexicon of text to i64 = [{"x": 1}]
    key2() in a[1] = 9
    write "{a[1].elements}"
end fn
check()
"#;
  let (stdout, stderr, ok) = run_lale_with_args(&["run", "--no-color", "-"], code);
  assert!(ok, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "alpha\n2", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "successful capture/mutation must not leak or double-destroy: {stderr}"
  );
}
