//! Runs the standard library's own in-language test suite through `lale test`.
//!
//! The `.lale` suites live in `stdlib/tests/public_api_tests.lale` and exercise
//! the documented public surface of `std.core`, `std.full`, and `std.file_io`.
//! This Rust test wires those suites into the normal workspace test gate.

use std::process::Command;

#[test]
fn stdlib_public_api_lale_suites_pass() {
  let output = Command::new(env!("CARGO_BIN_EXE_lale"))
    .current_dir(env!("CARGO_MANIFEST_DIR"))
    .args(["test", "--no-color", "stdlib/tests/public_api_tests.lale"])
    .output()
    .expect("failed to spawn lale test");

  let stdout = String::from_utf8_lossy(&output.stdout);
  let stderr = String::from_utf8_lossy(&output.stderr);

  assert!(
    output.status.success(),
    "stdlib public API suites failed\nstdout:\n{stdout}\nstderr:\n{stderr}"
  );
  assert!(
    !stderr.contains("Fail:"),
    "stdlib public API suites reported a failure:\n{stderr}"
  );
  for expected in [
    "Pass: Core / parse_float_valid",
    "Pass: Core / parse_int_valid",
    "Pass: Core / parse_uint_valid",
    "Pass: Full / absf_zero",
    "Pass: FileIO / open_and_read_sample",
  ] {
    assert!(
      stderr.contains(expected),
      "missing expected test result `{expected}` in stderr:\n{stderr}"
    );
  }
}
