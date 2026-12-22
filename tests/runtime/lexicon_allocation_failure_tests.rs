//! Lexicon allocation-failure sweeps (LDP-0005).
//!
//! Each test sweeps `--alloc-fail-at N` over the allocation indices of a
//! program that targets a specific lexicon growth or compaction path:
//!
//! - entry-buffer growth from an empty lexicon;
//! - the 8 -> 9 linear-to-index transition (entry growth plus index creation);
//! - index growth and entry-buffer growth (16 -> 17 entries);
//! - removal compaction plus index rebuild.
//!
//! The program prints its observable state after the target operation. A failed
//! insertion is non-fatal: `LexiconSet` returns false and appends a message to
//! the error stack, so the failure branch verifies `.elements`, membership, key
//! lookups, and insertion-order traversal against the pre-failure state. A
//! fatal abort (a failed lexicon literal construction) is checked for a clean
//! diagnostic and no heap leak. Every run asserts zero heap leaks.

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

/// The observable state a probe prints when its target insertion succeeds.
const SUCCESS_OUTPUT: &str = "status=ok\nelements-ok\nhas-new=true\nhas-probe=true\nprobe-ok";

/// Build a Lale program with `setup` declarations and one target `operation`.
///
/// After the operation, the error branch prints the error-stack outcome plus
/// `.elements`, membership, a key lookup, and the insertion-order traversal.
/// The success branch checks the same facts without allocating (so the sweep
/// stops cleanly as soon as the cap passes the target operation).
fn probe_source(
  setup: &str,
  operation: &str,
  new_key: &str,
  ok_elements: u64,
  probe_key: &str,
  probe_value: i64,
) -> String {
  probe_source_with_prelude(
    "",
    setup,
    operation,
    new_key,
    ok_elements,
    probe_key,
    probe_value,
  )
}

/// [`probe_source`] with module-level declarations (for example a mutating
/// reference-parameter function) ahead of `check`.
fn probe_source_with_prelude(
  prelude: &str,
  setup: &str,
  operation: &str,
  new_key: &str,
  ok_elements: u64,
  probe_key: &str,
  probe_value: i64,
) -> String {
  format!(
    r#"
{prelude}
fn check() returns nothing
{setup}
    {operation}
    var failed as bool = false
    when errors has messages
        failed = true
        write "status=failed"
        write "elements={{t.elements}}"
        when "{new_key}" in t exists
            write "has-new=true"
        end when
        when not ("{new_key}" in t exists)
            write "has-new=false"
        end when
        when "{probe_key}" in t exists
            write "has-probe=true"
        end when
        when not ("{probe_key}" in t exists)
            write "has-probe=false"
        end when
        var probe_fail as i64? = "{probe_key}" in t
        when probe_fail has value
            write "probe={{value of probe_fail}}"
        end when
        when probe_fail has no value
            write "probe=none"
        end when
        loop over t with k and v
            write "entry {{k}}={{v}}"
        end loop
        alert error messages
    end when
    when not failed
        write "status=ok"
        when t.elements == {ok_elements}
            write "elements-ok"
        end when
        when t.elements != {ok_elements}
            write "elements-wrong"
        end when
        when "{new_key}" in t exists
            write "has-new=true"
        end when
        when not ("{new_key}" in t exists)
            write "has-new=false"
        end when
        when "{probe_key}" in t exists
            write "has-probe=true"
        end when
        when not ("{probe_key}" in t exists)
            write "has-probe=false"
        end when
        var probe_ok as i64? = "{probe_key}" in t
        when probe_ok has value
            when value of probe_ok == {probe_value}
                write "probe-ok"
            end when
            when value of probe_ok != {probe_value}
                write "probe-wrong"
            end when
        end when
        when probe_ok has no value
            write "probe-none"
        end when
    end when
end fn
check()
"#
  )
}

/// Expected stdout when the target insertion fails non-fatally.
fn failure_output(
  elements: u64,
  probe_present: bool,
  probe_value: Option<i64>,
  entries: &[(&str, i64)],
) -> String {
  let mut lines = vec![
    "status=failed".to_string(),
    format!("elements={elements}"),
    "has-new=false".to_string(),
    format!("has-probe={probe_present}"),
    match probe_value {
      Some(value) => format!("probe={value}"),
      None => "probe=none".to_string(),
    },
  ];
  for (key, value) in entries {
    lines.push(format!("entry {key}={value}"));
  }
  lines.join("\n")
}

/// Sweep `--alloc-fail-at N` from 1 until the program completes cleanly.
///
/// Returns `(fatal_runs, nonfatal_failures)` and asserts that no run reports
/// an internal compiler error, a memory safety violation, or a heap leak.
fn sweep_allocation_indices(
  code: &str,
  failure_stdout: &str,
  min_nonfatal_failures: usize,
) -> (usize, usize) {
  let mut fatal_runs = 0usize;
  let mut nonfatal_failures = 0usize;
  let mut saw_full_success = false;
  for index in 1..=64 {
    let n = index.to_string();
    let (stdout, stderr, success) =
      run_lale_with_args(&["run", "--no-color", "--alloc-fail-at", &n, "-"], code);
    assert!(
      !stderr.contains("internal compiler error"),
      "allocation {index} caused an internal error: {stderr}"
    );
    assert!(
      !stderr.contains("memory safety violation") && !stderr.contains("overlapping regions"),
      "allocation {index} triggered a memory safety violation: {stderr}"
    );
    assert_eq!(
      heap_leak_count(&stderr),
      0,
      "allocation {index} leaked memory: {stderr}"
    );
    if !success {
      fatal_runs += 1;
      assert!(
        stdout.trim().is_empty(),
        "allocation {index} wrote output before aborting: {stdout:?} ({stderr})"
      );
      assert!(
        stderr.contains("lexicon literal construction failed: allocation failed"),
        "allocation {index} aborted without the lexicon literal diagnostic: {stderr}"
      );
      continue;
    }
    if stdout.trim() == SUCCESS_OUTPUT {
      assert!(
        stderr.trim().is_empty(),
        "allocation {index} succeeded with unexpected diagnostics: {stderr}"
      );
      saw_full_success = true;
      break;
    }
    assert_eq!(
      stdout.trim(),
      failure_stdout,
      "allocation {index} produced an unexpected partial state (stderr: {stderr})"
    );
    let stderr_lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(
      stderr_lines.len(),
      1,
      "allocation {index} should append exactly one error message: {stderr}"
    );
    let alert = stderr_lines[0];
    assert!(
      alert.starts_with("Alert\t")
        && alert.ends_with("\tlexicon insertion failed: allocation failed"),
      "allocation {index} appended an unexpected error: {stderr}"
    );
    nonfatal_failures += 1;
  }
  assert!(saw_full_success, "the sweep never reached a clean full run");
  assert!(
    nonfatal_failures >= min_nonfatal_failures,
    "the sweep exercised only {nonfatal_failures} non-fatal failure(s), \
     expected at least {min_nonfatal_failures}"
  );
  (fatal_runs, nonfatal_failures)
}

/// Run the uncapped baseline and check it produces the clean success state.
fn assert_uncapped_baseline(code: &str) {
  let (stdout, stderr, success) = run_lale_with_args(&["run", "--no-color", "-"], code);
  assert!(success, "uncapped run failed: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "uncapped run leaked memory: {stderr}"
  );
  assert_eq!(stdout.trim(), SUCCESS_OUTPUT, "stderr: {stderr}");
}

/// Inserting into the empty lexicon allocates the key copy and the entry
/// buffer; failing either leaves the lexicon empty and error-free apart from
/// the appended insertion message.
#[test]
fn entry_buffer_growth_failure_preserves_empty_lexicon() {
  let code = probe_source(
    r#"    var t as lexicon of text to i64 = {}"#,
    r#""new" in t = 4"#,
    "new",
    1,
    "new",
    4,
  );
  assert_uncapped_baseline(&code);
  let failure = failure_output(0, false, None, &[]);
  let (fatal_runs, nonfatal_failures) = sweep_allocation_indices(&code, &failure, 2);
  assert_eq!(
    fatal_runs, 0,
    "an empty literal has no fatal construction path"
  );
  assert_eq!(
    nonfatal_failures, 2,
    "both the key copy and the entry-buffer allocation should fail cleanly"
  );
}

/// The same insertion through a `ref of lexicon` parameter aliases the origin
/// descriptor: allocation failure leaves the origin lexicon observably
/// unchanged (LDP-0005 criteria 25 and 46).
#[test]
fn ref_parameter_insertion_failure_preserves_origin_lexicon() {
  let prelude = r#"fn insert_new(t as ref of lexicon of text to i64) returns nothing
    "new" in t = 4
end fn
"#;
  let code = probe_source_with_prelude(
    prelude,
    r#"    var t as lexicon of text to i64 = {}"#,
    r#"insert_new(ref to t)"#,
    "new",
    1,
    "new",
    4,
  );
  assert_uncapped_baseline(&code);
  let failure = failure_output(0, false, None, &[]);
  let (fatal_runs, nonfatal_failures) = sweep_allocation_indices(&code, &failure, 2);
  assert_eq!(
    fatal_runs, 0,
    "a reference-parameter insertion has no fatal construction path"
  );
  assert_eq!(
    nonfatal_failures, 2,
    "both the key copy and the entry-buffer allocation should fail cleanly"
  );
}

/// The ninth insertion transitions from linear mode to the index and grows the
/// entry buffer; failing any of those allocations (key copy, entry buffer, or
/// index) leaves the eight pre-existing entries in place and in order.
#[test]
fn linear_to_index_transition_failure_preserves_eight_entries() {
  let setup = r#"    var t as lexicon of text to i64 = {"k1": 1, "k2": 2, "k3": 3, "k4": 4, "k5": 5, "k6": 6, "k7": 7, "k8": 8}"#;
  let code = probe_source(setup, r#""k9" in t = 9"#, "k9", 9, "k8", 8);
  assert_uncapped_baseline(&code);
  let entries: Vec<(&str, i64)> = [
    ("k1", 1),
    ("k2", 2),
    ("k3", 3),
    ("k4", 4),
    ("k5", 5),
    ("k6", 6),
    ("k7", 7),
    ("k8", 8),
  ]
  .to_vec();
  let failure = failure_output(8, true, Some(8), &entries);
  let (fatal_runs, nonfatal_failures) = sweep_allocation_indices(&code, &failure, 3);
  assert!(
    fatal_runs > 0,
    "the literal construction failures must be exercised"
  );
  assert!(nonfatal_failures >= 3);
}

/// The seventeenth insertion grows the entry buffer (16 -> 32) and rebuilds
/// the index (32 -> 64); every failure preserves the sixteen entries.
#[test]
fn index_growth_failure_preserves_sixteen_entries() {
  let setup = r#"    var t as lexicon of text to i64 = {"k1": 1, "k2": 2, "k3": 3, "k4": 4, "k5": 5, "k6": 6, "k7": 7, "k8": 8, "k9": 9, "k10": 10, "k11": 11, "k12": 12, "k13": 13, "k14": 14, "k15": 15, "k16": 16}"#;
  let code = probe_source(setup, r#""k17" in t = 17"#, "k17", 17, "k16", 16);
  assert_uncapped_baseline(&code);
  let entries: Vec<(&str, i64)> = [
    ("k1", 1),
    ("k2", 2),
    ("k3", 3),
    ("k4", 4),
    ("k5", 5),
    ("k6", 6),
    ("k7", 7),
    ("k8", 8),
    ("k9", 9),
    ("k10", 10),
    ("k11", 11),
    ("k12", 12),
    ("k13", 13),
    ("k14", 14),
    ("k15", 15),
    ("k16", 16),
  ]
  .to_vec();
  let failure = failure_output(16, true, Some(16), &entries);
  let (fatal_runs, nonfatal_failures) = sweep_allocation_indices(&code, &failure, 3);
  assert!(
    fatal_runs > 0,
    "the literal construction failures must be exercised"
  );
  assert!(nonfatal_failures >= 3);
}

/// Removing seven entries leaves dead slots; the next insertion compacts the
/// entry buffer and rebuilds the index. A failed key copy or index allocation
/// preserves the nine surviving entries in insertion order.
#[test]
fn removal_compaction_and_index_rebuild_failure_preserves_state() {
  let setup = r#"    var t as lexicon of text to i64 = {"k1": 1, "k2": 2, "k3": 3, "k4": 4, "k5": 5, "k6": 6, "k7": 7, "k8": 8, "k9": 9, "k10": 10, "k11": 11, "k12": 12, "k13": 13, "k14": 14, "k15": 15, "k16": 16}
    remove "k2" from t
    remove "k4" from t
    remove "k6" from t
    remove "k8" from t
    remove "k10" from t
    remove "k12" from t
    remove "k14" from t"#;
  let code = probe_source(setup, r#""new" in t = 99"#, "new", 10, "k1", 1);
  assert_uncapped_baseline(&code);
  let entries: Vec<(&str, i64)> = [
    ("k1", 1),
    ("k3", 3),
    ("k5", 5),
    ("k7", 7),
    ("k9", 9),
    ("k11", 11),
    ("k13", 13),
    ("k15", 15),
    ("k16", 16),
  ]
  .to_vec();
  let failure = failure_output(9, true, Some(1), &entries);
  let (fatal_runs, nonfatal_failures) = sweep_allocation_indices(&code, &failure, 2);
  assert!(
    fatal_runs > 0,
    "the literal construction failures must be exercised"
  );
  assert!(nonfatal_failures >= 2);
}
