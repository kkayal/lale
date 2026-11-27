//! Array operators (LDP-0003 Phase 6a–6d, §3.7).
//!
//! A rank-1 array is the vector representation and a rank-2 rectangular array
//! the matrix representation, so the component-wise operations, the dot and
//! cross products, the matrix products, `transpose`, `determinant` and
//! `inverse`, and the deep equality contract all live on arrays. This suite
//! covers element-wise `+`, `-`, `/`, `%`, scalar × array and array × scalar,
//! component-wise unary `-`, `not`, and `invert`, `dot` and `cross` (integer
//! and float, with the empty-operand rules), matrix × matrix and matrix ×
//! vector including zero inner extents, `transpose` of rectangular,
//! zero-extent, and owning-element matrices, the canonical determinant /
//! inverse elimination with its pivot and singularity rules (P1), deep `==` /
//! `!=` (including `text` elements and empty operands), units, the runtime
//! extent checks, integer overflow through the scalar operation's checked
//! arithmetic, and leak-freedom.

use std::io::Write;
use std::process::{Command, Stdio};

/// Run Lale code through the interpreter and capture `(stdout, stderr, success)`.
fn run_lale(code: &str) -> (String, String, bool) {
  run_lale_with(code, &["run", "--no-color", "-"])
}

/// Run Lale code with `--roundtrip` (serialise, deserialise, execute).
fn run_lale_roundtrip(code: &str) -> (String, String, bool) {
  run_lale_with(code, &["run", "--no-color", "--roundtrip", "-"])
}

fn run_lale_with(code: &str, args: &[&str]) -> (String, String, bool) {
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

fn assert_no_leak(stderr: &str) {
  assert!(
    !stderr.contains("HEAP LEAK"),
    "an array operator must not leak heap memory: {stderr}"
  );
}

// ==================== ELEMENT-WISE BINARY OPERATORS ====================

/// `+`, `-`, `⊘`, `%` apply the scalar rule to each element, in order.
#[test]
fn elementwise_arithmetic_on_rank_one_arrays() {
  let code = r#"
fn check() returns nothing
    var a as array of i32 = [10, 20, 30]
    var b as array of i32 = [3, 5, 7]
    var sum as array of i32 = a + b
    write sum
    var difference as array of i32 = a - b
    write difference
    var quotient as array of i32 = a ⊘ b
    write quotient
    var remainder as array of i32 = a % b
    write remainder
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[13, 25, 37]\n[7, 15, 23]\n[3, 4, 4]\n[1, 0, 2]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
  let roundtrip = run_lale_roundtrip(code);
  assert!(roundtrip.2, "roundtrip run failed: {}", roundtrip.1);
  assert_eq!(
    stdout, roundtrip.0,
    "round-trip output must match the plain run"
  );
}

/// A rank-2 rectangular operand combines element-wise and keeps its shape.
#[test]
fn elementwise_arithmetic_on_rectangular_arrays() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of i32 = [[1, 2], [3, 4]]
    var n as 2D array of i32 = [[10, 20], [30, 40]]
    var sum as 2D array of i32 = m + n
    write sum
    write sum.dimensions
    write sum.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[[11, 22], [33, 44]]\n[2, 2]\n4",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

// ==================== SCALAR × ARRAY ====================

/// `s * a` and `a * s` are both defined; the scalar follows the element type.
#[test]
fn scalar_times_array_in_both_orders() {
  let code = r#"
fn check() returns nothing
    var a as array of i32 = [1, 2, 3]
    var left as array of i32 = 4 * a
    write left
    var right as array of i32 = a * 4
    write right
    var m as 2D array of i32 = [[1, 2], [3, 4]]
    var scaled as 2D array of i32 = 2 * m
    write scaled
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[4, 8, 12]\n[4, 8, 12]\n[[2, 4], [6, 8]]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

/// A float scalar and float elements keep working, including the `f64` literal
/// inferred from the element type.
#[test]
fn scalar_times_float_array() {
  let code = r#"
fn check() returns nothing
    var a as array of f64 = [1.5, 2.5]
    var scaled as array of f64 = a * 2.0
    write scaled
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "[3, 5]", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

// ==================== COMPONENT-WISE UNARY OPERATORS ====================

#[test]
fn componentwise_negation_not_and_invert() {
  let code = r#"
fn check() returns nothing
    var a as array of i32 = [1, -2, 3]
    var negated as array of i32 = -a
    write negated
    var flags as array of bool = [true, false]
    var flipped as array of bool = not flags
    write flipped
    var bits as array of i64 = [0, 1]
    var inverted as array of i64 = invert bits
    write inverted
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[-1, 2, -3]\n[false, true]\n[-1, -2]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

// ==================== DEEP EQUALITY ====================

/// Equality compares the counts, then the elements with their own `==`; `!=`
/// is its negation (LDP-0003 §3.1.2).
#[test]
fn deep_equality_compares_counts_then_elements() {
  let code = r#"
fn check() returns nothing
    var a as array of i32 = [1, 2, 3]
    var same as array of i32 = [1, 2, 3]
    var different as array of i32 = [1, 2, 4]
    var shorter as array of i32 = [1, 2]
    write a == same
    write a == different
    write a != different
    write a == shorter
    write shorter != a
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "true\nfalse\ntrue\nfalse\ntrue",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

/// A `text` element compares as `text`; an empty array equals only an empty one.
/// Z1.09: equality compares counts first, so `e == e`, `one == e`, and
/// `one == one` are true, false, and true.
#[test]
fn deep_equality_of_text_and_empty_arrays() {
  let code = r#"
fn check() returns nothing
    var left as array of text = ["ab", "cd"]
    var same as array of text = ["ab", "cd"]
    var other as array of text = ["ab", "ce"]
    write left == same
    write left == other
    var empty as array of i32 = []
    var also_empty as array of i32 = []
    write empty == also_empty
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "true\nfalse\ntrue", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// A rectangular comparison compares every extent, so `2×3` and `3×2` are not
/// equal even though their element counts match.
#[test]
fn deep_equality_compares_each_extent() {
  let code = r#"
fn check() returns nothing
    var a as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]
    var b as 2D array of i32 = [[1, 2], [3, 4], [5, 6]]
    write a == b
    write a.elements == b.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "false\ntrue", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

// ==================== UNITS ====================

/// The scalar operator's unit rules apply per element: `+` keeps the common
/// unit, `⊘` divides them, and scalar `*` multiplies.
#[test]
fn units_follow_the_scalar_rules() {
  let code = r#"
fn check() returns nothing
    var a as array of f64 in <m> = [1.0, 2.0]
    var b as array of f64 in <m> = [3.0, 4.0]
    var sum as array of f64 in <m> = a + b
    write sum
    write #unit of sum
    var ratio as array of f64 = a ⊘ b
    write #unit of ratio
    var scaled as array of f64 in <m> = 2.0 * a
    write #unit of scaled
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "[4, 6]\n<m>\n<1>\n<m>", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

// ==================== ZERO EXTENTS ====================

/// A zero-product operand yields a zero-product result with a null payload and
/// no allocation (LDP-0003 §2.1.8).
#[test]
fn zero_extent_operands_produce_zero_extent_results() {
  let code = r#"
fn check() returns nothing
    var empty as array of i32 = []
    var doubled as array of i32 = empty + empty
    write doubled.elements
    write doubled
    var m as 2D array of i32 = [[], []]
    var shifted as 2D array of i32 = m + m
    write shifted.dimensions
    write shifted.elements
    write m == shifted
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "0\n[]\n[2, 0]\n0\ntrue", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

// ==================== RUNTIME EXTENT CHECK ====================

/// When an extent is only known at run time, the operation checks it before
/// reading any element and aborts with the shape rule named (LDP-0003 §3.7).
#[test]
fn runtime_extent_mismatch_aborts_before_reading_elements() {
  let code = r#"
fn add(left as array of i32, right as array of i32) returns array of i32
    return left + right
end fn

fn check() returns nothing
    var a as array of i32 = [1, 2, 3]
    var b as array of i32 = [4, 5]
    var sum as array of i32 = add(a, b)
    write sum
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(!success, "the extent mismatch must abort");
  assert!(
    stderr.contains("element-wise addition requires identical dimensions"),
    "stderr: {stderr}"
  );
  assert!(
    !stdout.contains('['),
    "no result may be observed after the abort: {stdout}"
  );
}

/// The runtime check accepts equal extents that the declarations state
/// separately.
#[test]
fn runtime_extent_check_accepts_equal_shapes() {
  let code = r#"
fn add(left as array of i32, right as array of i32) returns array of i32
    return left + right
end fn

fn check() returns nothing
    var a as array of i32 = [1, 2, 3]
    var b as array of i32 = [4, 5, 6]
    write add(a, b)
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "[5, 7, 9]", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// A `grow` changes an extent, so the shape recorded at the declaration is not
/// trusted afterwards; the runtime check sees the live counts.
#[test]
fn grown_array_shape_is_checked_at_run_time() {
  let code = r#"
fn check() returns nothing
    var a as array of i32 = [1, 2]
    grow a by [3]
    var b as array of i32 = [4, 5, 6]
    write a + b
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "[5, 7, 9]", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

// ==================== CHECKED ELEMENT ARITHMETIC ====================

/// Each element goes through the scalar operation, so integer overflow traps
/// exactly as `a + b` would for the scalar.
#[test]
fn elementwise_integer_overflow_traps() {
  let code = r#"
fn check() returns nothing
    var big as array of i64 = [9223372036854775807]
    var sum as array of i64 = big + [1]
    write sum
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(!success, "overflow must trap");
  assert!(
    stderr.to_lowercase().contains("overflow"),
    "the trap must name overflow: {stderr}"
  );
  assert!(!stdout.contains('['), "no result after the trap: {stdout}");
}

/// Division by zero is checked per element, with the scalar diagnostic.
#[test]
fn elementwise_division_by_zero_traps() {
  let code = r#"
fn check() returns nothing
    var numerator as array of i32 = [4, 5]
    var denominator as array of i32 = [2, 0]
    var quotient as array of i32 = numerator ⊘ denominator
    write quotient
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(!success, "division by zero must trap");
  assert!(
    stderr.contains("division by zero"),
    "the trap must name division by zero: {stderr}"
  );
  assert!(!stdout.contains('['), "no result after the trap: {stdout}");
}

// ==================== DOT PRODUCT ====================

/// The dot product sums the pairwise products. Integer elements are the case
/// the vector implementation used to fail on, so they are tested first.
#[test]
fn dot_product_of_integer_arrays() {
  let code = r#"
fn check() returns nothing
    var a as array of i32 = [1, 2, 3]
    var b as array of i32 = [4, 5, 6]
    var d as i32 = a dot b
    write d
    var u as array of u32 = [2, 3]
    var v as array of u32 = [4, 5]
    var du as u32 = u dot v
    write du
    var neg as array of i64 = [-1, 2]
    var pos as array of i64 = [3, 4]
    var dn as i64 = neg dot pos
    write dn
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "32\n23\n5", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// The `⋅` spelling and literal operands take the element type from the
/// declaration of the result.
#[test]
fn dot_product_of_float_arrays_with_literal_operands() {
  let code = r#"
fn check() returns nothing
    var f as f64 = [1.5, 2.0] dot [2.0, 4.0]
    write f
    var g as f64 = [1.0, 2.0, 3.0] ⋅ [4.0, 5.0, 6.0]
    write g
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "11\n32", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// Two equal empty arrays are valid operands and give the additive identity in
/// the product of the operand units (M1.04, M1.05).
#[test]
fn dot_product_of_empty_operands_yields_zero() {
  let code = r#"
fn check() returns nothing
    var e_m as array of f64 in <m> = []
    var e_s as array of f64 in <s> = []
    var square as f64 in <m*m> = e_m dot e_m
    var cross_unit as f64 in <m*s> = e_m dot e_s
    var empty_i as array of i32 = []
    var also_empty as array of i32 = []
    var zero as i32 = empty_i dot also_empty
    write square
    write cross_unit
    write zero
    write #unit of square
    write #unit of cross_unit
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "0\n0\n0\n<m*m>\n<m*s>", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// The count equality is checked at run time when the extents are not
/// statically known.
#[test]
fn dot_product_runtime_count_mismatch_aborts() {
  let code = r#"
fn dot_of(left as array of i32, right as array of i32) returns i32
    return left dot right
end fn

fn check() returns nothing
    var a as array of i32 = [1, 2]
    var b as array of i32 = [3, 4, 5]
    write dot_of(a, b)
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(!success, "the count mismatch must abort");
  assert!(
    stderr.contains("dot product requires equal element counts"),
    "stderr: {stderr}"
  );
  assert!(!stdout.contains('['), "no result after the abort: {stdout}");
}

/// Each element goes through the scalar operation, so an overflowing product or
/// sum traps exactly as the scalar multiplication would.
#[test]
fn dot_product_integer_overflow_traps() {
  let code = r#"
fn check() returns nothing
    var big as array of i64 = [9223372036854775807]
    var two as array of i64 = [2]
    write big dot two
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(!success, "overflow must trap");
  assert!(
    stderr.to_lowercase().contains("overflow"),
    "the trap must name overflow: {stderr}"
  );
  assert!(!stdout.contains('1'), "no result after the trap: {stdout}");
}

// ==================== CROSS PRODUCT ====================

/// The cross product of two three-element arrays is a fresh three-element
/// array: `e1 × e2 = e3`.
#[test]
fn cross_product_of_integer_arrays() {
  let code = r#"
fn check() returns nothing
    var e1 as array of i32 = [1, 0, 0]
    var e2 as array of i32 = [0, 1, 0]
    var e3 as array of i32 = e1 cross e2
    write e3
    write e3.elements
    var a as array of i32 = [1, 2, 3]
    var b as array of i32 = [4, 5, 6]
    write a ⨯ b
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[0, 0, 1]\n3\n[-3, 6, -3]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

/// The result elements carry the product of the operand units.
#[test]
fn cross_product_multiplies_units() {
  let code = r#"
fn check() returns nothing
    var a as array of f64 in <m> = [1.0, 0.0, 0.0]
    var b as array of f64 in <m> = [0.0, 1.0, 0.0]
    var c as array of f64 in <m*m> = a cross b
    write c
    write #unit of c
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "[0, 0, 1]\n<m*m>", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// A length other than three is checked at run time when the extent is not
/// statically known, and the empty case is not exempt.
#[test]
fn cross_product_runtime_length_mismatch_aborts() {
  let code = r#"
fn cross_of(left as array of i32, right as array of i32) returns array of i32
    return left cross right
end fn

fn check() returns nothing
    var two as array of i32 = [1, 2]
    write cross_of(two, two)
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(!success, "a non-three length must abort");
  assert!(
    stderr.contains("cross product requires exactly 3 elements on both sides"),
    "stderr: {stderr}"
  );
  assert!(!stdout.contains('['), "no result after the abort: {stdout}");
}

/// M1.13: `cross` of empty operands is rejected — the empty case does not waive
/// the length-3 rule.
#[test]
fn m1_13_cross_rejects_empty_operands() {
  let code = r#"
fn check() returns nothing
    var e as array of f64 = []
    var c as array of f64 = e cross e
    write c.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(
    !success,
    "an empty cross must be rejected; stdout: {stdout}"
  );
  assert!(
    stderr.contains("cross product requires exactly 3 elements on both sides"),
    "stderr: {stderr}"
  );
}

/// M1.14: `dot` of two empty arrays with different element types is rejected —
/// the empty case does not waive the element-type check.
#[test]
fn m1_14_dot_rejects_an_empty_element_type_mismatch() {
  let code = r#"
fn check() returns nothing
    var e_i as array of i32 = []
    var e_t as array of text = []
    var d as i32 = e_i dot e_t
    write d
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(
    !success,
    "a mixed-element dot must be rejected; stdout: {stdout}"
  );
  assert!(
    stderr.contains("dot product requires the same element type on both sides"),
    "stderr: {stderr}"
  );
}

// ==================== MATRIX MULTIPLICATION ====================

/// `*` between two rank-2 arrays is matrix multiplication: square, row ×
/// column, and non-square products.
#[test]
fn matrix_times_matrix() {
  let code = r#"
fn check() returns nothing
    var a as 2D array of i32 = [[1, 2], [3, 4]]
    var b as 2D array of i32 = [[5, 6], [7, 8]]
    var c as 2D array of i32 = a * b
    write c
    write c.dimensions
    var row as 2D array of i32 = [[1, 2, 3]]
    var column as 2D array of i32 = [[1], [2], [3]]
    write row * column
    var left as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]
    var right as 2D array of i32 = [[1, 2], [3, 4], [5, 6]]
    var p as 2D array of i32 = left * right
    write p
    write p.dimensions
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[[19, 22], [43, 50]]\n[2, 2]\n[[14]]\n[[22, 28], [49, 64]]\n[2, 2]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

/// Matrix × vector gives a rank-1 result of the matrix's row extent.
#[test]
fn matrix_times_vector() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of i32 = [[1, 2], [3, 4]]
    var v as array of i32 = [5, 6]
    var w as array of i32 = m * v
    write w
    write w.elements
    write m * [5, 6]
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "[17, 39]\n2\n[17, 39]", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// A zero inner extent is valid and produces the additive identity: the inner
/// sum is empty (M1.01, M1.02, M1.06).
#[test]
fn matrix_product_with_zero_inner_extent() {
  let code = r#"
fn check() returns nothing
    var a20 as 2D array of f64 of 2 by 0 elements in <m>
    var a03 as 2D array of f64 of 0 by 3 elements in <s>
    var product as 2D array of f64 in <m*s> = a20 * a03
    write product.dimensions
    write product.elements
    write product
    var a30 as 2D array of f64 of 3 by 0 elements
    var square as 2D array of f64 = a03 * a30
    write square.dimensions
    var empty as array of f64 in <m> = []
    var vector as array of f64 in <m*m> = a20 * empty
    write vector.elements
    write vector
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[2, 3]\n6\n[[0, 0, 0], [0, 0, 0]]\n[0, 0]\n2\n[0, 0]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

/// M1.07: a `0 × 0` matrix times an empty vector is a length-0 vector.
#[test]
fn m1_07_zero_by_zero_times_an_empty_vector() {
  let code = r#"
fn check() returns nothing
    var z as 2D array of f64 of 0 by 0 elements
    var e as array of f64 = []
    var v as array of f64 = z * e
    write v.elements
    write v
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "0\n[]", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// The element unit is the product of the operand element units.
#[test]
fn matrix_product_multiplies_units() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of f64 in <m> = [[1.0, 2.0], [3.0, 4.0]]
    var s as 2D array of f64 in <s> = [[1.0, 0.0], [0.0, 1.0]]
    var product as 2D array of f64 in <m*s> = m * s
    var v as array of f64 in <m> = [1.0, 2.0]
    var applied as array of f64 in <m*m> = m * v
    write #unit of product
    write #unit of applied
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "<m*s>\n<m*m>", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// The inner extents are checked at run time when they are not statically
/// known, before any element is read.
#[test]
fn matrix_product_runtime_inner_mismatch_aborts() {
  let code = r#"
fn multiply(copy a as 2D array of i32, copy b as 2D array of i32) returns 2D array of i32
    return a * b
end fn

fn check() returns nothing
    var a as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]
    write multiply(a, a)
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(!success, "the inner mismatch must abort");
  assert!(
    stderr.contains("matrix multiplication requires the left column extent to equal the right"),
    "stderr: {stderr}"
  );
  assert!(!stdout.contains('['), "no result after the abort: {stdout}");
}

// ==================== TRANSPOSE ====================

/// `transpose` swaps the two extents and leaves the source untouched.
#[test]
fn transpose_swaps_the_extents() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]
    var t as 2D array of i32 = transpose(m)
    write t
    write t.dimensions
    write m
    var square as 2D array of i32 = [[1, 2], [3, 4]]
    write transpose(square)
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[[1, 4], [2, 5], [3, 6]]\n[3, 2]\n[[1, 2, 3], [4, 5, 6]]\n[[1, 3], [2, 4]]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

/// A zero-extent source transposes to an empty result with the swapped shape and
/// no payload (M1.08, M1.09).
#[test]
fn transpose_of_zero_extent_matrices() {
  let code = r#"
fn check() returns nothing
    var tall as 2D array of i32 of 3 by 0 elements
    var t as 2D array of i32 = transpose(tall)
    write t.dimensions
    write t.elements
    write t
    var zero as 2D array of f64 of 0 by 0 elements
    var z as 2D array of f64 = transpose(zero)
    write z.dimensions
    write z.elements
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[0, 3]\n0\n[]\n[0, 0]\n0",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

/// An owning element type is deep-copied, and the unit is preserved.
#[test]
fn transpose_copies_owning_elements_and_keeps_units() {
  let code = r#"
fn check() returns nothing
    var words as 2D array of text = [["a", "b"], ["c", "d"]]
    var matrix as 2D array of f64 in <m> = [[1.0, 2.0], [3.0, 4.0]]
    var transposed as 2D array of f64 in <m> = transpose(matrix)
    write transpose(words)
    write #unit of transposed
    write transposed
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[[a, c], [b, d]]\n<m>\n[[1, 3], [2, 4]]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

// ==================== DETERMINANT AND INVERSE ====================

/// The canonical elimination of LDP-0003 §3.7 gives the mathematical
/// determinant: a 2×2, a singular 2×2 (exactly zero), a 1×1, the empty product
/// of a 0×0 matrix (M1.10), a 3-cycle permutation (sign parity, P1.05), and the
/// 4×4 fixture of P1.11.
#[test]
fn determinant_of_small_matrices() {
  let code = r#"
fn check() returns nothing
    var two as 2D array of f64 = [[1.0, 2.0], [3.0, 4.0]]
    write determinant(two)
    var singular as 2D array of f64 = [[1.0, 2.0], [2.0, 4.0]]
    write determinant(singular)
    var one as 2D array of f64 = [[7.5]]
    write determinant(one)
    var empty as 2D array of f64 of 0 by 0 elements
    write determinant(empty)
    var cycle as 2D array of f64 = [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]]
    write determinant(cycle)
    var four as 2D array of f64 = [[1.0, 2.0, -1.0, 0.0], [-1.0, 0.0, 2.0, -1.0], [1.0, 2.0, 1.0, 1.0], [0.0, -1.0, -2.0, 2.0]]
    write determinant(four)
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "-2\n0\n7.5\n1\n1\n9", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// P1.03: a magnitude tie in column 1 (`|1| == |1|`) selects the lowest row, so
/// the elimination is the unswapped one. The black-box contract is the
/// determinant and the exact inverse; the pivot-row decision itself is asserted
/// by `p1_12_dump_pivots_shows_the_tie_and_the_singular_pivot`.
#[test]
fn p1_03_magnitude_tie_keeps_the_lowest_row() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of f64 = [[1.0, 2.0], [1.0, -3.0]]
    write determinant(m)
    var inv as 2D array of f64? = inverse(m)
    write inv has value
    when inv has value
        write value of inv
    end when
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "-5\ntrue\n[[0.6, 0.4], [0.2, -0.2]]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

/// P1.04: the tie-break compares magnitudes, not signed values — `|1|` and
/// `|-1|` tie, so the lowest row wins again. Values are the unswapped
/// elimination's.
#[test]
fn p1_04_opposite_sign_tie_keeps_the_lowest_row() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of f64 = [[1.0, 0.0], [-1.0, 5.0]]
    write determinant(m)
    var inv as 2D array of f64? = inverse(m)
    write inv has value
    when inv has value
        write value of inv
    end when
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "5\ntrue\n[[1, 0], [0.2, 0.2]]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

/// P1.12: `--dump-pivots` records the full elimination trace — every pivot
/// selection (`column`, `row`, `value`, 1-based) and every elimination update
/// (`row`, `column`, `new_value`) — so a harness can diff the interpreter's
/// sequence bit-for-bit, and later a second backend's. The trace is opt-in: a
/// normal run prints none of it.
#[test]
fn p1_12_dump_pivots_reports_the_elimination_trace() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of f64 = [[2.0, 1.0], [1.0, 3.0]]
    write determinant(m)
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale_with(code, &["run", "--no-color", "--dump-pivots", "-"]);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "5", "stderr: {stderr}");
  let trace: Vec<&str> = stderr
    .lines()
    .filter(|line| line.starts_with("pivot ") || line.starts_with("eliminate "))
    .collect();
  assert_eq!(
    trace,
    [
      "pivot column=1 row=1 value=2.0",
      "eliminate row=2 column=1 value=0.5",
      "eliminate row=2 column=2 value=2.5",
      "pivot column=2 row=2 value=2.5",
    ],
    "unexpected trace:\n{stderr}"
  );
  assert_no_leak(&stderr);

  let (_, plain_stderr, plain_success) = run_lale(code);
  assert!(plain_success, "program failed: {plain_stderr}");
  assert!(
    !plain_stderr.contains("pivot ") && !plain_stderr.contains("eliminate "),
    "the trace must be opt-in, got:\n{plain_stderr}"
  );
}

/// P1.12: the trace makes the pivot rule directly assertable. A magnitude tie
/// reports the lowest row (P1.03), and a singular matrix's exactly-zero pivot
/// appears before the routine gives up (P1.01).
#[test]
fn p1_12_dump_pivots_shows_the_tie_and_the_singular_pivot() {
  let tie = r#"
fn check() returns nothing
    var m as 2D array of f64 = [[1.0, 2.0], [1.0, -3.0]]
    write determinant(m)
end fn

check()
"#;
  let (_, tie_stderr, tie_success) =
    run_lale_with(tie, &["run", "--no-color", "--dump-pivots", "-"]);
  assert!(tie_success, "program failed: {tie_stderr}");
  let first_pivot = tie_stderr.lines().find(|line| line.starts_with("pivot "));
  assert_eq!(
    first_pivot,
    Some("pivot column=1 row=1 value=1.0"),
    "the tie must keep row 1, got:\n{tie_stderr}"
  );

  let singular = r#"
fn check() returns nothing
    var m as 2D array of f64 = [[1.0, 2.0], [2.0, 4.0]]
    write determinant(m)
end fn

check()
"#;
  let (stdout, singular_stderr, singular_success) =
    run_lale_with(singular, &["run", "--no-color", "--dump-pivots", "-"]);
  assert!(singular_success, "program failed: {singular_stderr}");
  assert_eq!(stdout.trim(), "0", "stderr: {singular_stderr}");
  let last_pivot = singular_stderr
    .lines()
    .rfind(|line| line.starts_with("pivot "));
  assert_eq!(
    last_pivot,
    Some("pivot column=2 row=2 value=0.0"),
    "the singular pivot must appear, got:\n{singular_stderr}"
  );
}

/// `inverse` returns the optional matrix: present for an invertible operand
/// with the exact reciprocal, absent for a singular one, and present with a
/// zero-extent payload for a 0×0 matrix (M1.11).
#[test]
fn inverse_returns_the_optional_matrix() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of f64 = [[2.0, 0.0], [0.0, 4.0]]
    var inv as 2D array of f64? = inverse(m)
    var present as bool = inv has value
    write present
    when inv has value
        write value of inv
    end when

    var singular as 2D array of f64 = [[1.0, 2.0], [2.0, 4.0]]
    var absent_inverse as 2D array of f64? = inverse(singular)
    var absent as bool = absent_inverse has no value
    write absent

    var empty as 2D array of f64 of 0 by 0 elements
    var empty_inverse as 2D array of f64? = inverse(empty)
    var empty_present as bool = empty_inverse has value
    write empty_present
    when empty_inverse has value
        write (value of empty_inverse).elements
        write (value of empty_inverse).dimensions
    end when
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "true\n[[0.5, 0], [0, 0.25]]\ntrue\ntrue\n0\n[0, 0]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

/// The determinant of a stored optional payload can be written and then used
/// again: reading `value of` does not release a payload the optional owns.
#[test]
fn optional_payload_reads_do_not_release_the_origin() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of f64 = [[2.0, 0.0], [0.0, 4.0]]
    var inv as 2D array of f64? = inverse(m)
    when inv has value
        write value of inv
        write (value of inv) * m
    end when
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "[[0.5, 0], [0, 0.25]]\n[[1, 0], [0, 1]]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

/// Underflow is not singularity (P1.02): `diag(1e-308, 1e-308)` has non-zero
/// pivots, so its inverse exists, while the determinant underflows to `0`.
/// P1.09: a zero pivot implies singularity (`inverse` is `nothing` and
/// `determinant` is `0.0`), but a zero determinant does not imply a zero pivot;
/// underflow is the counterexample.
#[test]
fn determinant_underflow_is_not_singularity() {
  let code = r#"
fn check() returns nothing
    var tiny as 2D array of f64 = [[1e-308, 0.0], [0.0, 1e-308]]
    write determinant(tiny)
    var inv as 2D array of f64? = inverse(tiny)
    var present as bool = inv has value
    write present
    when inv has value
        write value of inv
        write (value of inv) * tiny
    end when
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "0\ntrue\n[[1e308, 0], [0, 1e308]]\n[[0.9999999999999999, 0], [0, 0.9999999999999999]]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

/// There is no epsilon tolerance (P1.08): a tiny but non-zero pivot still
/// inverts, and the determinant keeps its exact value.
#[test]
fn determinant_uses_no_tolerance() {
  let code = r#"
fn check() returns nothing
    var near as 2D array of f64 = [[1.0, 1.0], [1.0, 1.0 + 1e-15]]
    write determinant(near)
    var inv as 2D array of f64? = inverse(near)
    var present as bool = inv has value
    write present
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "1.1102230246251565e-15\ntrue",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

/// A non-finite entry is not a zero pivot (P1.06, P1.07, P1.13, P1.14), and an
/// exactly-zero pivot still means singular (P1.15). Results follow IEEE 754.
#[test]
fn determinant_and_inverse_accept_non_finite_entries() {
  let code = r#"
fn check() returns nothing
    var inf_bits as u64 = 9218868437227405312
    var inf as f64 = unsafe bitcast inf_bits as f64
    var nan_bits as u64 = 9221120237041090560
    var nan as f64 = unsafe bitcast nan_bits as f64

    var inf_matrix as 2D array of f64 = [[inf, 1.0], [1.0, 1.0]]
    var inf_inverse as 2D array of f64? = inverse(inf_matrix)
    var inf_present as bool = inf_inverse has value
    write inf_present
    write determinant(inf_matrix)

    var nan_matrix as 2D array of f64 = [[nan, 1.0], [1.0, 1.0]]
    var nan_inverse as 2D array of f64? = inverse(nan_matrix)
    var nan_present as bool = nan_inverse has value
    write nan_present
    write determinant(nan_matrix)

    var nan_tie as 2D array of f64 = [[nan, 1.0], [nan, 1.0]]
    var tie_inverse as 2D array of f64? = inverse(nan_tie)
    var tie_present as bool = tie_inverse has value
    write tie_present
    write determinant(nan_tie)

    var diag_inf as 2D array of f64 = [[inf, 0.0], [0.0, 0.0]]
    var diag_inverse as 2D array of f64? = inverse(diag_inf)
    var diag_present as bool = diag_inverse has value
    write diag_present
    write determinant(diag_inf)

    var inf_identity as 2D array of f64 = [[inf, 0.0], [0.0, 1.0]]
    var identity_inverse as 2D array of f64? = inverse(inf_identity)
    var identity_present as bool = identity_inverse has value
    write identity_present
    when identity_inverse has value
        write value of identity_inverse
    end when
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "true\nInfinity\ntrue\nNaN\ntrue\nNaN\nfalse\n0\ntrue\n[[0, 0], [0, 1]]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

/// A runtime extent that is not square aborts before any element is read: the
/// static rule rejects the shapes it can see, so this needs a parameter.
#[test]
fn determinant_runtime_shape_must_be_square() {
  let code = r#"
fn determinant_of(copy m as 2D array of f64) returns f64
    return determinant(m)
end fn

fn check() returns nothing
    var square as 2D array of f64 = [[1.0, 0.0], [0.0, 2.0]]
    write determinant_of(square)
    var wide as 2D array of f64 = [[1.0, 0.0, 0.0], [0.0, 2.0, 0.0]]
    write determinant_of(wide)
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(!success, "a non-square runtime shape must abort");
  assert_eq!(stdout.trim(), "2", "only the square result is written");
  assert!(
    stderr.contains("requires a square matrix"),
    "the error names the rule: {stderr}"
  );
}

/// `determinant` raises the element unit to the square extent and `inverse`
/// takes its reciprocal (P1.10 and its inverse analogue). The declared types
/// are the check: a wrong unit fails to compile, so this must simply run.
#[test]
fn determinant_and_inverse_follow_the_unit_rule() {
  let code = r#"
fn check() returns nothing
    var k3 as 2D array of f64 in <K> = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
    var determinant_unit as f64 in <K*K*K> = determinant(k3)
    write determinant_unit

    var k2 as 2D array of f64 in <K> = [[2.0, 0.0], [0.0, 4.0]]
    var square_unit as f64 in <K*K> = determinant(k2)
    write square_unit

    var inv as 2D array of f64? = inverse(k2)
    when inv has value
        var reciprocal as f64 = k2[1][1] * (value of inv)[1][1]
        write reciprocal
    end when
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "1\n8\n1", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// P1.10: a fill declaration has a statically known shape and unit, so
/// `#unit of determinant(m)` is a compile-time check of the unit rule.
#[test]
fn p1_10_determinant_unit_is_static_for_a_fill() {
  let code = r#"
fn check() returns nothing
    var m as 2D array of f64 of 3 by 3 elements filled with 0 in <K>
    write #unit of determinant(m)
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(stdout.trim(), "<K³>", "stderr: {stderr}");
  assert_no_leak(&stderr);
}

/// Every shape a matrix value takes reaches the operation: a reference, a copy,
/// a partial index of a stored 3D array field, and a function returning the
/// optional inverse.
#[test]
fn determinant_accepts_references_copies_and_fields() {
  let code = r#"
type Grid
    cells as 3D array of f64
end type

fn returns_inverse(copy m as 2D array of f64) returns 2D array of f64?
    return inverse(m)
end fn

fn check() returns nothing
    var m as 2D array of f64 = [[2.0, 1.0], [1.0, 2.0]]
    write determinant(ref to m)
    write determinant(copy of m)

    var grid as Grid = Grid([[[1.0, 0.0], [0.0, 1.0]], [[2.0, 1.0], [1.0, 2.0]]])
    write determinant(grid.cells[1])
    write determinant(grid.cells[2])

    var inv as 2D array of f64? = returns_inverse(m)
    when inv has value
        write value of inv
    end when
end fn

check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    stdout.trim(),
    "3\n3\n1\n3\n[[0.6666666666666666, -0.3333333333333333], \
     [-0.3333333333333333, 0.6666666666666666]]",
    "stderr: {stderr}"
  );
  assert_no_leak(&stderr);
}

// ==================== IR ROUND TRIP ====================

/// The generated code uses only existing instructions, so a serialise /
/// deserialise cycle must not change the result.
#[test]
fn array_operators_survive_ir_roundtrip() {
  let code = r#"
fn check() returns nothing
    var a as array of i32 = [1, 2, 3]
    var b as array of i32 = [10, 20, 30]
    write a + b
    write a * 3
    write a == b
    write a dot b
    write a cross b
    var m as 2D array of i32 = [[1, 2], [3, 4]]
    write m * m
    write m * [1, 2]
    write transpose(m)
    var f as 2D array of f64 = [[2.0, 0.0], [0.0, 4.0]]
    write determinant(f)
    var inverse_f as 2D array of f64? = inverse(f)
    when inverse_f has value
        write value of inverse_f
    end when
end fn

check()
"#;
  let (plain_stdout, plain_stderr, plain_success) = run_lale(code);
  assert!(plain_success, "program failed: {plain_stderr}");
  let (roundtrip_stdout, roundtrip_stderr, roundtrip_success) = run_lale_roundtrip(code);
  assert!(roundtrip_success, "roundtrip failed: {roundtrip_stderr}");
  assert_eq!(
    plain_stdout, roundtrip_stdout,
    "the roundtrip changed the output"
  );
}

/// A global float array constant keeps its element values across a serialise /
/// deserialise cycle: the printer writes a float-exact spelling (`2.0`, not
/// `2`), so the parser rebuilds `f64` elements instead of integers.
#[test]
fn global_float_array_constants_survive_ir_roundtrip() {
  let code = r#"
var flat as array of f64 = [2.0, 0.0, -3.5]
var matrix as 2D array of f64 = [[2.0, 0.0], [0.0, 3.0]]

write flat
write matrix
write determinant(matrix)
"#;
  let (plain_stdout, plain_stderr, plain_success) = run_lale(code);
  assert!(plain_success, "program failed: {plain_stderr}");
  let (roundtrip_stdout, roundtrip_stderr, roundtrip_success) = run_lale_roundtrip(code);
  assert!(roundtrip_success, "roundtrip failed: {roundtrip_stderr}");
  assert_eq!(
    plain_stdout, roundtrip_stdout,
    "a global float array changed across the roundtrip"
  );
  assert_eq!(plain_stdout.trim(), "[2, 0, -3.5]\n[[2, 0], [0, 3]]\n6");
}
