//! Static folding of global dynamic-array initialisers (LDP-0003 Phase 3b).
//!
//! A module-level array must initialise to a compile-time constant (§2.1.6), and
//! that constant folds into **static storage**: the descriptor and every payload
//! — including the bytes of any `text` element — are laid out before the program
//! starts, so module load performs no runtime allocation. Because the buffers are
//! static, the destructive paths (scope exit, a moved copy, the program-exit
//! sweep) treat them as non-owning.
//!
//! "No runtime allocation" is asserted on the generated IR: a folded global
//! carries a literal initialiser, and the entry point `@main` contains no
//! `__lale_malloc_u64` call. A heap construction would show up there as one
//! allocation per payload.

use std::io::Write;
use std::process::{Command, Stdio};

/// Run a Lale program through the interpreter binary with extra arguments,
/// returning `(stdout, stderr, success)`. The printed IR goes to stderr.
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

/// Run a Lale program, returning `(stdout, stderr, success)`.
fn run_lale(code: &str) -> (String, String, bool) {
  run_lale_with_args(&["run", "--no-color", "-"], code)
}

/// The IR text of one function, from its `func @name` header to its closing
/// brace.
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

/// The declaration line of a global, including its initialiser.
fn global_line<'a>(ir: &'a str, name: &str) -> Option<&'a str> {
  let needle = format!("@{name}: ");
  ir.lines().find(|line| line.contains(&needle))
}

/// A global `array of text` literal is folded to static storage: the descriptor
/// and the element bytes are part of the module, so the entry point allocates
/// nothing (LDP-0003 §2.1.6, exit criterion 1).
#[test]
fn global_text_array_folds_without_runtime_allocation() {
  let code = r#"
var xs as array of text = ["alice", "bob"]

fn check() returns nothing
    write xs.elements
    write "{xs[1]} {xs[2]}"
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "2\nalice bob");
  let global = global_line(&ir, "xs").unwrap_or_default();
  assert!(
    global.contains("array<%text>") && global.contains("[\"alice\", \"bob\"]"),
    "the global must carry its literal initialiser, got: {global}"
  );
  let main = function_ir(&ir, "main");
  assert!(!main.is_empty(), "the entry point should be in the IR");
  assert!(
    !main.contains("__lale_malloc_u64"),
    "module load must not allocate; entry point was:\n{main}"
  );
  assert!(
    !ir.contains("HEAP LEAK"),
    "a static payload owns no heap buffer, got: {ir}"
  );
}

/// A folded global that is moved into a local, mutated, and destroyed keeps its
/// static payload: the copy is heap-owned and the global stays readable
/// (exit criterion 2).
#[test]
fn folded_global_survives_a_move_and_a_copy() {
  let code = r#"
var names as array of text = ["alice", "bob"]

fn copy_of_global() returns array of text
    return names
end fn

fn check() returns nothing
    // Binding a place deep-copies it: the local owns a heap copy.
    var local as array of text = names
    local[1] = "CHANGED"
    write "{local[1]} {names[1]}"

    // Returning a global materialises a heap copy, never moving the global.
    var back as array of text = copy_of_global()
    back[2] = "BOB"
    write "{back[2]} {names[2]}"

    write names
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "CHANGED alice\nBOB bob\n[alice, bob]");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the static payload must never be freed, and the copies freed once: {stderr}"
  );
}

/// Scalars, floats, and a rectangular block fold too, each keeping the element
/// type's own rendering.
#[test]
fn folded_scalar_and_rectangular_globals_read_back() {
  let code = r#"
var nums as array of i32 = [10, 20, 30]
var reals as array of f64 = [1.5, 2.5]
var grid as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]
var flags as array of bool = [true, false]
var chars as array of char = ['a', 'b']
var empty as array of text = []

fn check() returns nothing
    write nums[2]
    write reals[2]
    write grid.elements
    write "{grid[2][3]}"
    write flags[2]
    write "{chars[1]}"
    write empty.elements
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "20\n2.5\n6\n6\nfalse\n97\n0");
  for (name, expected) in [
    ("nums", "[10, 20, 30]"),
    ("reals", "[1.5, 2.5]"),
    ("grid", "[[1, 2, 3], [4, 5, 6]]"),
    ("flags", "[true, false]"),
    ("chars", "[97u, 98u]"),
    ("empty", "[]"),
  ] {
    let line = global_line(&ir, name).unwrap_or_default();
    assert!(
      line.contains(expected),
      "global '{name}' must fold to '{expected}', got: {line}"
    );
  }
  let main = function_ir(&ir, "main");
  assert!(
    !main.contains("__lale_malloc_u64"),
    "module load must not allocate; entry point was:\n{main}"
  );
}

/// An element type that owns heap data folds completely: the struct's `text`
/// field, including a nested struct's, lands in static storage.
#[test]
fn folded_struct_elements_keep_their_text() {
  let code = r#"
type Address
    street as text
    number as i32
end type

type Resident
    name as text
    home as Address
end type

var residents as array of Resident = [
    Resident("ann", Address("Main", 7)),
    Resident("bob", Address("Elm", 9))
]

fn check() returns nothing
    write "{residents[1].name} {residents[1].home.street} {residents[1].home.number}"
    write "{residents[2].name} {residents[2].home.street}"
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "ann Main 7\nbob Elm");
  let global = global_line(&ir, "residents").unwrap_or_default();
  assert!(
    global.contains("name: \"ann\"") && global.contains("street: \"Main\""),
    "the element text must be part of the folded constant, got: {global}"
  );
  assert!(
    !ir.contains("HEAP LEAK"),
    "folded text bytes are static, got: {ir}"
  );
}

/// A fill literal with a constant count and value folds to a static payload.
#[test]
fn folded_fill_literal_is_static() {
  let code = r#"
var filled as array of text of 3 elements filled with "z"

fn check() returns nothing
    write filled.elements
    write filled
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "3\n[z, z, z]");
  let global = global_line(&ir, "filled").unwrap_or_default();
  assert!(
    global.contains("[\"z\", \"z\", \"z\"]"),
    "the fill must fold to a literal list, got: {global}"
  );
}

/// A global whose initialiser constructs an owning struct folds before the
/// constructor is generated, so module load neither calls the constructor nor
/// allocates (LDP-0003 §2.1.6).
#[test]
fn a_global_struct_with_an_array_field_folds_before_construction() {
  let code = r#"
type Bag
    items as array of i32
end type

var bag as Bag = Bag([1, 2, 3])

fn check() returns nothing
    write bag.items.elements
    write bag.items[2]
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "3\n2");
  let global = global_line(&ir, "bag").unwrap_or_default();
  assert!(
    global.contains("items: [1, 2, 3]"),
    "the global must carry its folded field, got: {global}"
  );
  assert!(
    !ir.contains("call @Bag"),
    "a folded global must not construct at module load"
  );
  let main = function_ir(&ir, "main");
  assert!(
    !main.contains("__lale_malloc_u64"),
    "module load must not allocate; entry point was:\n{main}"
  );
}

/// A global fill has no element-count cap: a declaration above the former
/// 1,048,576-element folding limit is still a compile-time constant and folds to
/// static data (LDP-0003 §2.1.6).
#[test]
fn a_global_fill_above_the_former_fold_cap_is_static() {
  let code = r#"
var big as array of i32 of 1048577 elements filled with 0

fn check() returns nothing
    write big.elements
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "1048577");
  let global = global_line(&ir, "big").unwrap_or_default();
  assert!(
    global.starts_with("@big: array<i32> = ["),
    "the declaration must fold to static data; the global line has {} characters",
    global.len()
  );
  assert_eq!(
    global.matches('0').count(),
    1_048_577,
    "every element of the fill must be part of the constant"
  );
}

/// A module-level array must initialise to a compile-time constant, so a call
/// in the initialiser is rejected (LDP-0003 §2.1.6).
#[test]
fn non_constant_global_array_initialiser_is_rejected() {
  let code = r#"
fn make() returns i32
    return 5
end fn

var nums as array of i32 = [make(), 2]
"#;
  let (stdout, stderr, success) = run_lale_with_args(&["run", "--no-color", "-"], code);
  assert!(
    !success,
    "a non-constant global array initialiser must be rejected; stdout: {stdout}"
  );
  assert!(
    stderr.contains("needs a compile-time constant initialiser"),
    "expected the §2.1.6 diagnostic, got: {stderr}"
  );
}

/// The whole value may be non-constant even when no literal is involved: a
/// call-producing initialiser is rejected and the diagnostic names it.
#[test]
fn non_constant_whole_array_global_is_rejected() {
  let code = r#"
fn make() returns array of i32
    return [1, 2]
end fn

var nums as array of i32 = make()
"#;
  let (stdout, stderr, success) = run_lale_with_args(&["run", "--no-color", "-"], code);
  assert!(
    !success,
    "a call-producing global array initialiser must be rejected; stdout: {stdout}"
  );
  assert!(
    stderr.contains("needs a compile-time constant initialiser") && stderr.contains("'make()'"),
    "expected the §2.1.6 diagnostic naming the call, got: {stderr}"
  );
}

/// The rule is recursive: one non-constant element inside an otherwise literal
/// array is enough to reject the declaration.
#[test]
fn non_constant_nested_element_global_is_rejected() {
  let code = r#"
fn make() returns i32
    return 5
end fn

var grid as 2D array of i32 = [[1, 2], [make(), 4]]
"#;
  let (stdout, stderr, success) = run_lale_with_args(&["run", "--no-color", "-"], code);
  assert!(
    !success,
    "a nested runtime element must reject the declaration; stdout: {stdout}"
  );
  assert!(
    stderr.contains("part of the array initialiser"),
    "expected the §2.1.6 diagnostic, got: {stderr}"
  );
}

/// A global may copy another constant array global; the seed's static payload
/// becomes the copy's initialiser, so module load performs no allocation and no
/// deep copy (LDP-0003 §2.1.6).
#[test]
fn constant_array_seed_folds_to_static_data() {
  let code = r#"
var seed as array of i32 = [1, 2]
var copy as array of i32 = seed

fn check() returns nothing
    write copy.elements
    write copy[2]
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "2\n2");
  let global = global_line(&ir, "copy").unwrap_or_default();
  assert!(
    global.contains("= [1, 2]"),
    "the seed copy must fold to static data, got: {global}"
  );
  let main = function_ir(&ir, "main");
  assert!(
    !main.contains("deepcopy") && !main.contains("__lale_malloc"),
    "module load must not copy or allocate, got:\n{main}"
  );
}

/// A copied constant owns its own static payload: writing the copy leaves the
/// seed untouched.
#[test]
fn constant_array_seed_copy_is_independent() {
  let code = r#"
var seed as array of text = ["a", "b"]
var copy as array of text = seed
copy[1] = "z"
write copy[1]
write seed[1]
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "z\na", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "static payloads need no release, got: {stderr}"
  );
}

/// A seed is only a constant while nothing writes or aliases it. A write in a
/// function body counts even when it appears before the copy (LDP-0003 §2.1.6).
#[test]
fn mutated_array_seed_is_rejected() {
  let code = r#"
var seed as array of i32 = [1, 2]
fn mutate() returns nothing
    seed[1] = 9
end fn
mutate()
var copy as array of i32 = seed
"#;
  let (stdout, stderr, success) = run_lale_with_args(&["run", "--no-color", "-"], code);
  assert!(
    !success,
    "a mutated seed must be rejected; stdout: {stdout}"
  );
  assert!(
    stderr.contains("'seed' is reassigned or aliased"),
    "expected the seed diagnostic, got: {stderr}"
  );
}

/// A reference aliases the seed, so writes through it make the copy a runtime
/// value.
#[test]
fn aliased_array_seed_is_rejected() {
  let code = r#"
var seed as array of i32 = [1, 2]

fn look() returns nothing
    var r as ref of array of i32 = ref to seed
    write r.elements
end fn

var copy as array of i32 = seed
look()
"#;
  let (stdout, stderr, success) = run_lale_with_args(&["run", "--no-color", "-"], code);
  assert!(
    !success,
    "an aliased seed must be rejected; stdout: {stdout}"
  );
  assert!(
    stderr.contains("'seed' is reassigned or aliased"),
    "expected the seed diagnostic, got: {stderr}"
  );
}

/// Reading `.ptr` exposes the payload address; a write through it changes the
/// seed, so the copy is a runtime value.
#[test]
fn ptr_exposed_array_seed_is_rejected() {
  let code = r#"
var seed as array of i32 = [1, 2]
var p as pointer = seed.ptr
unsafe value at p = 9 as i32
var copy as array of i32 = seed
"#;
  let (stdout, stderr, success) = run_lale_with_args(&["run", "--no-color", "-"], code);
  assert!(
    !success,
    "a pointer-exposed seed must be rejected; stdout: {stdout}"
  );
  assert!(
    stderr.contains("'seed' is reassigned or aliased"),
    "expected the seed diagnostic, got: {stderr}"
  );
}

/// A `grow` changes the seed's value, so a later copy is not constant.
#[test]
fn grown_array_seed_is_rejected() {
  let code = r#"
var seed as array of i32 = [1, 2]
grow seed by 1 elements filled with 3
var copy as array of i32 = seed
"#;
  let (stdout, stderr, success) = run_lale_with_args(&["run", "--no-color", "-"], code);
  assert!(!success, "a grown seed must be rejected; stdout: {stdout}");
  assert!(
    stderr.contains("'seed' is reassigned or aliased"),
    "expected the seed diagnostic, got: {stderr}"
  );
}

/// An array of enum variants is a compile-time constant: the discriminant and
/// payload are baked into static storage, and the words match the runtime
/// constructor's layout (LDP-0003 §2.1.6).
#[test]
fn enum_variant_array_folds_to_static_data() {
  let code = r#"
enum Thing
    Nothing
    Named(text)
end enum

var things as array of Thing = [Nothing as Thing, Named("x") as Thing]

fn check() returns nothing
    write things.elements
    switch things[2]
        case Named(n): write n
        case Nothing: write "nothing"
    end switch
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "2\nx");
  let global = global_line(&ir, "things").unwrap_or_default();
  assert!(
    global.contains("variant Thing__Nothing") && global.contains("variant Thing__Named"),
    "enum elements must fold to variant constants, got: {global}"
  );
  assert!(
    !function_ir(&ir, "main").contains("__lale_malloc"),
    "module load must not allocate, got:\n{}",
    function_ir(&ir, "main")
  );
}

/// An enum-valued fill folds: a typed element position supplies the enum type,
/// so the `as Enum` conversion is optional there (LDP-0003 §2.1.6).
#[test]
fn enum_fill_folds_to_static_data() {
  let code = r#"
enum Shape
    Point
    Circle(f64)
end enum

var dots as array of Shape of 3 elements filled with Point
var discs as array of Shape of 3 elements filled with Circle(2)

write dots.elements
write discs.elements
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "3\n3");
  let dots = global_line(&ir, "dots").unwrap_or_default();
  let discs = global_line(&ir, "discs").unwrap_or_default();
  assert!(
    dots.contains("variant Shape__Point"),
    "a fieldless variant fill must fold, got: {dots}"
  );
  assert!(
    discs.contains("variant Shape__Circle"),
    "a payload-carrying variant fill must fold, got: {discs}"
  );
  assert!(
    !function_ir(&ir, "main").contains("__lale_malloc"),
    "module load must not allocate, got:\n{}",
    function_ir(&ir, "main")
  );
}

/// A scalar payload folds too, and the constant survives the IR text round-trip.
#[test]
fn enum_variant_array_roundtrips() {
  let code = r#"
enum Shape
    Point
    Circle(f64)
end enum

var shapes as array of Shape = [Point as Shape, Circle(1.5) as Shape]

write shapes.elements
switch shapes[2]
    case Circle(r): write r
    case Point: write "point"
end switch
"#;
  let (stdout, stderr, success) =
    run_lale_with_args(&["run", "--no-color", "--roundtrip", "-"], code);
  assert!(success, "roundtrip failed: {stderr}");
  assert_eq!(stdout.trim(), "2\n1.5", "stderr: {stderr}");
}

/// §2.1.6 applies to the scalar family too: a call-producing initialiser is
/// rejected for a scalar and for `text`, and each diagnostic names its subject.
#[test]
fn non_constant_scalar_globals_are_rejected() {
  let code = r#"
fn make() returns i32
    return 5
end fn

fn make_text() returns text
    return "x"
end fn

var x as i32 = make()
var t as text = make_text()
"#;
  let (stdout, stderr, success) = run_lale_with_args(&["run", "--no-color", "-"], code);
  assert!(
    !success,
    "non-constant scalar globals must be rejected; stdout: {stdout}"
  );
  assert!(
    stderr.contains("'make()'") && stderr.contains("'make_text()'"),
    "each rejected initialiser must be named, got: {stderr}"
  );
}

/// Foldable scalar, `text`, and optional-scalar initialisers stay accepted.
#[test]
fn constant_scalar_globals_are_accepted() {
  let code = r#"
var a as i32 = 2 + 3
var b as bool = true
var c as bool = true and not false
var t as text = "x"
var o as i32? = nothing

fn check() returns nothing
    write a
    write b
    write c
    write t
    when o has no value
        write "none"
    end when
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "5\ntrue\ntrue\nx\nnone", "stderr: {stderr}");
}

/// Zero-product declarations are compile-time constants too: an empty literal
/// folds, and a shape-only declaration emits a null-`ptr` descriptor with no
/// payload (§2.1.6, §2.1.11).
#[test]
fn zero_product_global_declarations_are_accepted() {
  let code = r#"
var empty as array of i32 = []
var grid as 2D array of i32 of 3 by 0 elements

fn check() returns nothing
    write empty.elements
    write grid.dimensions[1]
    write grid.dimensions[2]
    write grid.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "0\n3\n0\n0", "stderr: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "a zero-product global owns no payload, got: {stderr}"
  );
}

/// A folded global is part of the module text, so `--roundtrip` re-materialises
/// the same static value.
#[test]
fn folded_global_survives_ir_roundtrip() {
  let code = r#"
var names as array of text = ["alice", "bob"]
var grid as 2D array of i32 = [[1, 2], [3, 4]]

fn check() returns nothing
    write "{names[1]} {names[2]}"
    write grid[2][1]
end fn

check()
"#;
  let (stdout, stderr, success) =
    run_lale_with_args(&["run", "--no-color", "--roundtrip", "-"], code);
  assert!(success, "round-trip run failed: {stderr}");
  assert_eq!(stdout.trim(), "alice bob\n3");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "the re-materialised payload is still static, got: {stderr}"
  );
}

// ===========================================================================
// Bit-oriented, textual, size, optional, and aggregate-read initialisers
// ===========================================================================

/// Shifts, bitwise operators, `invert`, floating-point power, and text
/// concatenation fold into the global's static initialiser (LDP-0003 §2.1.6).
/// The shared declaration also folds nested bare-literal arithmetic, which
/// needs the declared type as its operand type.
#[test]
fn bitwise_shift_power_and_concat_globals_fold() {
  let code = r#"
var shifted as u32 = 1 unsigned left shift 4
var masked as u32 = 0xF0 bitwise and 0x0F
var flipped as u32 = invert shifted
var squared as f64 = 2.0 ^ 10
var joined as text = "foo" ~ "bar"
var nested as i32 = (5 + 5) * 2

fn check() returns nothing
    write shifted
    write masked
    write flipped
    write squared
    write joined
    write nested
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(
    stdout.trim(),
    "16\n0\n4294967279\n1024\nfoobar\n20",
    "IR:\n{ir}"
  );

  for (name, literal) in [
    ("shifted", "16u"),
    ("masked", "0u"),
    ("flipped", "4294967279u"),
    ("squared", "1024.0"),
    ("joined", "\"foobar\""),
    ("nested", "20"),
  ] {
    let global = global_line(&ir, name).unwrap_or_default();
    assert!(
      global.contains(literal),
      "'{name}' must fold to {literal}, got: {global}"
    );
  }
  let main = function_ir(&ir, "main");
  assert!(
    !main.contains("__lale_malloc_u64"),
    "module load must not allocate; entry point was:\n{main}"
  );
}

/// An integer `^` is not folded: the interpreter's `Pow` converts to `f64` while
/// the instruction keeps the integer result type, so folding would bake a
/// representation the runtime does not produce. The initialiser is rejected.
#[test]
fn integer_power_initialiser_is_rejected() {
  let code = r#"
var p as i32 = 2 ^ 3
"#;
  let (stdout, stderr, success) = run_lale_with_args(&["run", "--no-color", "-"], code);
  assert!(
    !success,
    "an integer `^` must stay on the runtime path; stdout: {stdout}"
  );
  assert!(
    stderr.contains("compile-time constant initialiser"),
    "expected the constant-requirement diagnostic, got: {stderr}"
  );
}

/// `size of` folds when the content length is static: a text literal, a
/// constant `text` value, and a constant array's `count × element size`
/// (LDP-0003 §4.2.14, §2.1.6).
#[test]
fn size_of_constant_initialisers_fold() {
  let code = r#"
var xs as array of i32 = [10, 20, 30]
var grid as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]
var label as text = "abc"
var literal_bytes as u64 = size of "hello"
var text_bytes as u64 = size of label
var array_bytes as u64 = size of xs
var grid_bytes as u64 = size of grid
var scalar_bytes as u64 = size of 1 as i32

fn check() returns nothing
    write literal_bytes
    write text_bytes
    write array_bytes
    write grid_bytes
    write scalar_bytes
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "5\n3\n12\n24\n4", "IR:\n{ir}");
  let main = function_ir(&ir, "main");
  assert!(
    !main.contains("__lale_malloc_u64"),
    "module load must not allocate; entry point was:\n{main}"
  );
}

/// An element, a row, and a struct field read out of a constant array fold into
/// the reader's static initialiser (LDP-0003 §2.1.6).
#[test]
fn constant_array_reads_fold() {
  let code = r#"
type Point
    x as i32
    y as i32
end type

var xs as array of i32 = [10, 20, 30]
var grid as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]
var pts as array of Point = [Point(1, 2), Point(3, 4)]

var second as i32 = xs[2]
var corner as i32 = grid[2][3]
var row as array of i32 = grid[2]
var point as Point = pts[2]
var field as i32 = pts[2].x

fn check() returns nothing
    write second
    write corner
    write row
    write point.x
    write field
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "20\n6\n[4, 5, 6]\n3\n3", "IR:\n{ir}");
  assert_eq!(
    global_line(&ir, "second").unwrap_or_default().trim(),
    "@second: i32 = 20"
  );
  assert!(
    global_line(&ir, "row")
      .unwrap_or_default()
      .contains("[4, 5, 6]"),
    "the row must fold to its own array constant, got: {:?}",
    global_line(&ir, "row")
  );
  assert!(
    global_line(&ir, "point")
      .unwrap_or_default()
      .contains("x: 3, y: 4"),
    "the struct read must fold field by field, got: {:?}",
    global_line(&ir, "point")
  );
}

/// A read past the folded extent, and a read of an array that is written
/// anywhere in the module, are runtime facts and stay rejected. The mutation may
/// sit in a function declared after the reader (LDP-0003 §2.1.6).
#[test]
fn rejected_constant_array_reads() {
  let out_of_range = r#"
var xs as array of i32 = [10, 20, 30]
var bad as i32 = xs[5]
"#;
  let (_, stderr, success) = run_lale_with_args(&["run", "--no-color", "-"], out_of_range);
  assert!(!success, "an out-of-range index must be rejected");
  assert!(
    stderr.contains("compile-time constant initialiser"),
    "expected the constant-requirement diagnostic, got: {stderr}"
  );

  let mutated = r#"
var xs as array of i32 = [10, 20, 30]
var second as i32 = xs[2]
var count as u64 = size of xs

fn mutate() returns nothing
    xs[1] = 99
end fn
"#;
  let (_, stderr, success) = run_lale_with_args(&["run", "--no-color", "-"], mutated);
  assert!(!success, "a mutated array's read must be rejected");
  assert!(
    stderr.matches("compile-time constant initialiser").count() >= 2,
    "both the element read and `size of` must be rejected, got: {stderr}"
  );

  let grown = r#"
var xs as array of i32 = [10, 20, 30]
var count as u64 = size of xs

fn mutate() returns nothing
    grow xs by 2 elements filled with 0
end fn
"#;
  let (_, stderr, success) = run_lale_with_args(&["run", "--no-color", "-"], grown);
  assert!(!success, "a resized array's `size of` must be rejected");
  assert!(
    stderr.contains("compile-time constant initialiser"),
    "expected the constant-requirement diagnostic, got: {stderr}"
  );
}

/// A constant optional folds as a presence tag plus payload, `value of` over it
/// is its payload, and the pair survives an IR round trip (LDP-0003 §2.1.6).
#[test]
fn constant_optionals_fold_and_unwrap() {
  let code = r#"
var present as i32? = 5 as i32?
var absent as i32? = nothing
var x as i32 = value of present

fn check() returns nothing
    write x
    when present has value
        write value of present
    end when
    when absent has no value
        write "none"
    end when
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "5\n5\nnone", "IR:\n{ir}");
  assert_eq!(
    global_line(&ir, "present").unwrap_or_default().trim(),
    "@present: i32? = optional some 5"
  );
  assert_eq!(
    global_line(&ir, "absent").unwrap_or_default().trim(),
    "@absent: i32? = optional none"
  );
  assert_eq!(
    global_line(&ir, "x").unwrap_or_default().trim(),
    "@x: i32 = 5"
  );

  let (stdout, stderr, success) =
    run_lale_with_args(&["run", "--no-color", "--roundtrip", "-"], code);
  assert!(success, "round-trip failed: {stderr}");
  assert_eq!(stdout.trim(), "5\n5\nnone", "stderr: {stderr}");
}

/// `value of` on an absent constant optional is not a value: the program would
/// abort at runtime, so the initialiser is rejected rather than folded.
#[test]
fn value_of_absent_constant_is_rejected() {
  let code = r#"
var absent as i32? = nothing
var x as i32 = value of absent
"#;
  let (_, stderr, success) = run_lale_with_args(&["run", "--no-color", "-"], code);
  assert!(
    !success,
    "unwrapping `nothing` at module level must be rejected"
  );
  assert!(
    stderr.contains("compile-time constant initialiser"),
    "expected the constant-requirement diagnostic, got: {stderr}"
  );
}

/// A declaration nested in top-level control flow runs in source order inside
/// the synthetic `main`, so it may compute a per-iteration value; its reader is
/// not a constant and is rejected only if it claims to be one.
#[test]
fn loop_body_declaration_may_compute_per_iteration() {
  let code = r#"
var v as f64 = 2.0
var total as f64 = 0.0

loop var i as u32 from 1 to 3
    var vel as f64 = v * (i as f64)
    total = total + vel
end loop

fn check() returns nothing
    write total
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "12", "stderr: {stderr}");
}

/// A declaration inside a loop body is re-executed on every pass, so it is a
/// frame local even at module scope: a nested loop's inner counter must reset
/// (§2.1.6; the declaration is not module-level storage).
#[test]
fn a_top_level_loop_body_declaration_reinitialises_each_pass() {
  let code = r#"
var total as i64 = 0
var i as i64 = 1

loop when i <= 2
    var j as i64 = 1
    loop when j <= 2
        total = total * (10 as i64) + 1
        j = j + 1
    end loop when not (j <= 2)
    i = i + 1
end loop when not (i <= 2)

fn check() returns nothing
    write total
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1111", "stderr: {stderr}");
}

/// An optional array literal folds as a present optional whose payload is the
/// array's own static data, so module load allocates nothing (LDP-0003 §2.1.6).
#[test]
fn optional_array_literal_folds_to_static_data() {
  let code = r#"
var xs as array of i32? = [1, 2, 3]

fn check() returns nothing
    when xs has value
        var m as array of i32 = value of xs
        write m
        write m.elements
    end when
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "[1, 2, 3]\n3", "IR:\n{ir}");
  assert!(
    global_line(&ir, "xs")
      .unwrap_or_default()
      .contains("optional some [1, 2, 3]"),
    "the optional array must fold, got: {:?}",
    global_line(&ir, "xs")
  );
  let main = function_ir(&ir, "main");
  assert!(
    !main.contains("__lale_malloc_u64"),
    "module load must not allocate; entry point was:\n{main}"
  );
}

/// `value of` folds only while the optional binding is a program-wide constant:
/// a write in a later function makes the payload a runtime fact (LDP-0003
/// §2.1.6).
#[test]
fn value_of_reassigned_constant_is_rejected() {
  let code = r#"
var maybe as i32? = 5 as i32?
var x as i32 = value of maybe

fn change() returns nothing
    maybe = nothing
end fn
"#;
  let (_, stderr, success) = run_lale_with_args(&["run", "--no-color", "-"], code);
  assert!(
    !success,
    "unwrapping a reassigned optional at module level must be rejected"
  );
  assert!(
    stderr.contains("'maybe' is reassigned or aliased"),
    "expected the deferred binding diagnostic, got: {stderr}"
  );
}

/// `value of` over an optional *aggregate* constant yields that payload: an
/// array's static block and a struct's fields both fold (LDP-0003 §2.1.6).
#[test]
fn optional_aggregate_unwrap_folds() {
  let code = r#"
type Point
    x as i32
    y as i32
end type

var xs as array of i32? = [1, 2, 3]
var p as Point? = Point(4, 5)

var m as array of i32 = value of xs
var q as Point = value of p

fn check() returns nothing
    write m
    write q.x
    write q.y
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(stdout.trim(), "[1, 2, 3]\n4\n5", "IR:\n{ir}");
  assert!(
    global_line(&ir, "m")
      .unwrap_or_default()
      .contains("[1, 2, 3]"),
    "the unwrapped array must fold, got: {:?}",
    global_line(&ir, "m")
  );
  assert!(
    global_line(&ir, "q")
      .unwrap_or_default()
      .contains("x: 4, y: 5"),
    "the unwrapped struct must fold, got: {:?}",
    global_line(&ir, "q")
  );
  let main = function_ir(&ir, "main");
  assert!(
    !main.contains("__lale_malloc_u64"),
    "module load must not allocate; entry point was:\n{main}"
  );
}

/// An absent optional aggregate has no payload, so unwrapping it at module level
/// would abort at run time; the initialiser is rejected rather than folded.
#[test]
fn value_of_absent_optional_aggregate_is_rejected() {
  let code = r#"
var xs as array of i32? = nothing
var m as array of i32 = value of xs
"#;
  let (_, stderr, success) = run_lale_with_args(&["run", "--no-color", "-"], code);
  assert!(
    !success,
    "unwrapping an absent optional aggregate must be rejected"
  );
  assert!(
    stderr.contains("compile-time constant initialiser"),
    "expected the constant-requirement diagnostic, got: {stderr}"
  );
}

/// `size of` an aggregate uses the ABI layout, not a scalar default: a 12-byte
/// struct is 12, a 16-byte struct is 16, an enum is its word, and an optional
/// includes its tag and padding (LDP-0003 §4.2.14). The same values fold into a
/// module-level initialiser.
#[test]
fn size_of_aggregates_uses_the_abi_layout() {
  let code = r#"
type P
    a as i32
    b as i32
    c as i32
end type

type Q
    a as f64
    b as f64
end type

enum Color
    Red
    Blue
end enum

var p as P = P(1, 2, 3)
var q as Q = Q(1.0, 2.0)
var c as Color = Red
var maybe as i64? = nothing

var p_bytes as u64 = size of p
var q_bytes as u64 = size of q
var c_bytes as u64 = size of c
var optional_bytes as u64 = size of maybe

fn check() returns nothing
    write p_bytes
    write q_bytes
    write c_bytes
    write optional_bytes
    write size of p
    write size of q
end fn

check()
"#;
  let (stdout, ir, success) = run_lale_with_args(&["run", "--no-color", "--print-ir", "-"], code);
  assert!(success, "program failed: {ir}");
  assert_eq!(
    stdout.trim(),
    "12\n16\n8\n16\n12\n16",
    "the runtime and the folded values must agree; IR:\n{ir}"
  );
  for (name, value) in [
    ("p_bytes", "12u"),
    ("q_bytes", "16u"),
    ("c_bytes", "8u"),
    ("optional_bytes", "16u"),
  ] {
    let global = global_line(&ir, name).unwrap_or_default();
    assert!(
      global.contains(value),
      "'{name}' must fold to {value}, got: {global}"
    );
  }
  let main = function_ir(&ir, "main");
  assert!(
    !main.contains("__lale_malloc_u64"),
    "module load must not allocate; entry point was:\n{main}"
  );
}
