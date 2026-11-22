// =============================================================================
// Ownership moves at a binding and at a return (LDP-0003 §3.1.2)
// =============================================================================
// An rvalue binding moves (`var a as array of text = f()`); an lvalue binding
// copies (`var a as array of text = b`). The difference is observable in the
// IR: a copy emits the per-element `dyncopy` loop with its own `malloc`, while
// a move stores the descriptor it received. Allocation counts are part of the
// language's contract (§8.1.2), so they are asserted on the generated IR rather
// than inferred from program output.

use std::io::Write;
use std::process::{Command, Stdio};

/// Run a Lale program through the interpreter binary with extra arguments,
/// returning `(stdout, stderr)`. The printed IR goes to stderr.
fn run_lale_full(code: &str, extra_args: &[&str]) -> Result<(String, String), String> {
  let mut child = Command::new(env!("CARGO_BIN_EXE_lale"))
    .current_dir(env!("CARGO_MANIFEST_DIR"))
    .args(["run"])
    .args(extra_args)
    .arg("-")
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .map_err(|e| format!("Failed to spawn lale: {e}"))?;

  let mut stdin = child.stdin.take().ok_or("Failed to open stdin")?;
  stdin
    .write_all(code.as_bytes())
    .map_err(|e| format!("Failed to write to stdin: {e}"))?;
  drop(stdin);

  let output = child
    .wait_with_output()
    .map_err(|e| format!("Failed to wait on child: {e}"))?;

  let stdout = String::from_utf8_lossy(&output.stdout).to_string();
  let stderr = String::from_utf8_lossy(&output.stderr).to_string();

  if output.status.success() {
    Ok((stdout, stderr))
  } else {
    Err(format!("stdout:\n{stdout}\nstderr:\n{stderr}"))
  }
}

/// The IR text of one function, from its `func @name` header to its closing
/// brace. A qualified name adds the parameter types after the simple name
/// (`bind_copy_array_of_text`), so the match accepts `(` or `_` after it.
fn function_ir(ir: &str, name: &str) -> String {
  let needle = format!("func @{name}");
  let start = match ir.match_indices(&needle).find(|(index, _)| {
    let rest = &ir[index + needle.len()..];
    rest.starts_with('(') || rest.starts_with('_')
  }) {
    Some((index, _)) => index,
    None => return String::new(),
  };
  let rest = &ir[start..];
  let end = match rest.find("\n}") {
    Some(end) => end + 2,
    None => rest.len(),
  };
  rest[..end].to_string()
}

/// `var moved as array of text = make()` moves the call's result: the callee
/// built the payload, and the binding adds no second allocation.
#[test]
fn rvalue_binding_moves_without_allocating() {
  let code = r#"
fn make() returns array of text
    var local as array of text = ["x", "y"]
    return local
end fn

fn bind_move() returns u64
    var moved as array of text = make()
    return moved.elements
end fn

write bind_move()
"#;
  let (stdout, ir) = run_lale_full(code, &["--print-ir"]).expect("program should run");
  assert_eq!(stdout.trim(), "2");
  let body = function_ir(&ir, "bind_move");
  assert!(
    !body.is_empty(),
    "bind_move should be in the IR; got:\n{ir}"
  );
  assert!(
    !body.contains("dyncopy"),
    "an rvalue binding must move, not deep-copy; got:\n{body}"
  );
  assert!(
    !body.contains("__lale_malloc_u64"),
    "an rvalue binding must not allocate a second payload; got:\n{body}"
  );
}

/// `var copied as array of text = source` copies: the binding allocates its own
/// payload and copies each element (LDP-0003 §3.1.2).
#[test]
fn lvalue_binding_deep_copies() {
  let code = r#"
fn bind_copy(source as array of text) returns u64
    var copied as array of text = source
    return copied.elements
end fn

var base as array of text = ["p", "q"]
write bind_copy(base)
"#;
  let (stdout, ir) = run_lale_full(code, &["--print-ir"]).expect("program should run");
  assert_eq!(stdout.trim(), "2");
  let body = function_ir(&ir, "bind_copy");
  assert!(
    !body.is_empty(),
    "bind_copy should be in the IR; got:\n{ir}"
  );
  assert!(
    body.contains("dyncopy.cond"),
    "an lvalue binding must deep-copy its source; got:\n{body}"
  );
  assert!(
    body.contains("__lale_malloc_u64"),
    "an lvalue binding must allocate its own payload; got:\n{body}"
  );
}

/// A returned local transfers its payload: the return site clears the local's
/// descriptor (null `ptr`, zero extents) so the frame cleanup's element loop and
/// `Destroy` cannot free the transferred buffer.
#[test]
fn returning_a_local_does_not_destroy_it() {
  let code = r#"
fn make() returns array of text
    var local as array of text = ["x", "y"]
    return local
end fn

var got as array of text = []
got = make()
write "{got[1]}"
"#;
  let (stdout, ir) = run_lale_full(code, &["--print-ir"]).expect("program should run");
  assert_eq!(stdout.trim(), "x");
  let body = function_ir(&ir, "make");
  assert!(!body.is_empty(), "make should be in the IR; got:\n{ir}");
  let cleared = match body.find("const ptr null") {
    Some(position) => position,
    None => panic!("the returned slot must be cleared; got:\n{body}"),
  };
  let returned = match body.rfind("ret ") {
    Some(position) => position,
    None => panic!("make must return; got:\n{body}"),
  };
  assert!(
    cleared < returned,
    "the descriptor must be cleared before the return; got:\n{body}"
  );
}

/// A struct with an owning field transfers as well: the frame cleanup must skip
/// its `text` data so the caller's copy stays valid (§3.1.2).
#[test]
fn returning_a_struct_local_transfers_its_text() {
  let code = r#"
type Person
    name as text
    age as i32
end type

fn make_person() returns Person
    var n as i32 = 7
    var p as Person = Person("ann-{n}", 30)
    return p
end fn

var q as Person = make_person()
write "{q.name} {q.age}"
"#;
  let (stdout, ir) = run_lale_full(code, &["--print-ir"]).expect("program should run");
  // A dangling read here used to print an empty name, because the callee's
  // frame cleanup freed the transferred `text` data.
  assert_eq!(stdout.trim(), "ann-7 30");
  let body = function_ir(&ir, "make_person");
  assert!(
    !body.is_empty(),
    "make_person should be in the IR; got:\n{ir}"
  );
  // The return site clears the owning field (the struct is rebuilt with an
  // empty `text` and stored back), so the frame cleanup's free is a no-op on
  // this path only.
  assert!(
    body.contains("buildstruct %Person") && body.contains("buildstruct %text"),
    "the returned struct's owning field must be cleared at the return site; got:\n{body}"
  );
}
