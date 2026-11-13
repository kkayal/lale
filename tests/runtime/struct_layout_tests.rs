//! Struct layout in the interpreter's memory model.
//!
//! Struct store/load must place fields at the ABI offsets reported by
//! `Module::struct_layout`. The interpreter previously used an 8-byte slot
//! convention, which placed the second field of `{ u32, u32 }` at offset 8 —
//! outside the struct's own eight-byte region. Reading such a struct back from
//! memory then returned the first field's value or a pointer remnant.

use std::io::Write;
use std::process::{Command, Stdio};

/// Run Lale code through the interpreter and capture stdout.
fn run_interpreter(code: &str) -> String {
  let mut child = Command::new(env!("CARGO_BIN_EXE_lale"))
    .current_dir(env!("CARGO_MANIFEST_DIR"))
    .args(["run", "--no-color", "-"])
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
  assert!(
    output.status.success(),
    "run failed: {}",
    String::from_utf8_lossy(&output.stderr)
  );
  String::from_utf8_lossy(&output.stdout).to_string()
}

/// Both fields of a two-`u32` struct must survive a round trip through memory.
#[test]
fn narrow_fields_survive_a_memory_round_trip() {
  let code = r#"
type Pair
    a as u32
    b as u32
end type

fn check() returns nothing
    var p as Pair = Pair(1 as u32, 2 as u32)
    var ptr as pointer = pointer to p
    var q as Pair = unsafe value at ptr unsafe bitcast
    assert q.a == 1 as u32
    assert q.b == 2 as u32
end fn

check()
write "ok"
"#;
  assert_eq!(run_interpreter(code).trim(), "ok");
}

/// Mixed-width fields must land on their natural alignment boundaries.
#[test]
fn mixed_width_fields_survive_a_memory_round_trip() {
  let code = r#"
type Mixed
    small as u8
    medium as i32
    large as f64
end type

fn check() returns nothing
    var p as Mixed = Mixed(7 as u8, 300 as i32, 1.5)
    var ptr as pointer = pointer to p
    var q as Mixed = unsafe value at ptr unsafe bitcast
    assert q.small == 7 as u8
    assert q.medium == 300 as i32
    assert q.large == 1.5
end fn

check()
write "ok"
"#;
  assert_eq!(run_interpreter(code).trim(), "ok");
}

/// A global struct is initialised through `init_globals` and read back through
/// the layout; the same offsets must apply on both sides.
#[test]
fn global_narrow_fields_read_back_correctly() {
  let code = r#"
type Pair
    a as u32
    b as u32
end type

var p as Pair = Pair(11 as u32, 22 as u32)
write "{p.a} {p.b}"
"#;
  assert_eq!(run_interpreter(code).trim(), "11 22");
}
