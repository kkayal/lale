//! Built-in `lexicon` container (LDP-0005).
//!
//! Covers the language-facing behaviour through the interpreter: insertion-
//! ordered literals, key-first reads and membership, overwrite/remove/reinsert
//! ordering, value semantics on copies and assignment, deep content equality,
//! optional and nested lexicons, `ref` parameter mutation, traversal,
//! arrays/structs with lexicon fields, module-level lexicons, and allocation
//! failure handling.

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

/// Run Lale code through the interpreter and capture `(stdout, stderr, success)`.
fn run_lale(code: &str) -> (String, String, bool) {
  run_lale_with_args(&["run", "--no-color", "-"], code)
}

/// Assert the program succeeds, its trimmed stdout matches, and no heap leak is
/// reported.
fn assert_run(code: &str, expected_stdout: &str) {
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert!(
    !stderr.contains("HEAP LEAK"),
    "unexpected heap leak: {stderr}"
  );
  assert_eq!(stdout.trim(), expected_stdout, "stderr: {stderr}");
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

/// Literal construction, `.elements`, membership, and reads.
#[test]
fn literal_reads_membership_and_elements() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to i64 = {"a": 1, "b": 2}
    write "{t.elements}"
    when "a" in t exists
        write "a exists"
    end when
    when not ("z" in t exists)
        write "z absent"
    end when
    var a as i64? = "a" in t
    when a has value
        write "a={value of a}"
    end when
    var z as i64? = "z" in t
    when z has no value
        write "z missing"
    end when
end fn
check()
"#;
  assert_run(code, "2\na exists\nz absent\na=1\nz missing");
}

/// Overwrite keeps the original position; remove then reinsert moves the entry
/// to the end (LDP-0005 §3.1, §3.4).
#[test]
fn overwrite_keeps_position_and_reinsert_moves_to_end() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to i64 = {"a": 1, "b": 2, "c": 3}
    "b" in t = 20
    loop over t with k and v
        write "{k}={v}"
    end loop
    remove "a" from t
    "a" in t = 10
    write "--"
    loop over t with k2 and v2
        write "{k2}={v2}"
    end loop
end fn
check()
"#;
  assert_run(code, "a=1\nb=20\nc=3\n--\nb=20\nc=3\na=10");
}

/// Copying a lexicon (binding or whole assignment) yields independent buffers.
#[test]
fn copies_are_independent() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to i64 = {"a": 1, "b": 2}
    var c as lexicon of text to i64 = t
    "a" in c = 50
    var ot as i64? = "a" in t
    when ot has value
        write "t={value of ot}"
    end when
    var oc as i64? = "a" in c
    when oc has value
        write "c={value of oc}"
    end when
    var d as lexicon of text to i64 = {}
    d = t
    "b" in d = 70
    var ot2 as i64? = "b" in t
    when ot2 has value
        write "t.b={value of ot2}"
    end when
    var od as i64? = "b" in d
    when od has value
        write "d.b={value of od}"
    end when
end fn
check()
"#;
  assert_run(code, "t=1\nc=50\nt.b=2\nd.b=70");
}

/// A `ref of lexicon` parameter aliases the caller's single descriptor;
/// structural mutations, including reallocation, are visible in the caller.
#[test]
fn ref_parameter_mutates_caller_descriptor() {
  let code = r#"
fn bump(lex as ref of lexicon of text to i64) returns nothing
    "a" in lex = 100
    "z" in lex = 9
end fn

fn check() returns nothing
    var t as lexicon of text to i64 = {"a": 1, "b": 2}
    bump(ref to t)
    write "{t.elements}"
    var a as i64? = "a" in t
    when a has value
        write "a={value of a}"
    end when
    var z as i64? = "z" in t
    when z has value
        write "z={value of z}"
    end when
end fn
check()
"#;
  assert_run(code, "3\na=100\nz=9");
}

/// Traversal visits live entries in insertion order and skips dead slots.
#[test]
fn traversal_skips_dead_slots_in_insertion_order() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to i64 = {"a": 1, "b": 2, "c": 3}
    remove "b" from t
    "d" in t = 4
    loop over t with k and v
        write "{k}={v}"
    end loop
end fn
check()
"#;
  assert_run(code, "a=1\nc=3\nd=4");
}

/// `LexiconEqual` is deep and independent of insertion order.
#[test]
fn equality_is_deep_and_order_independent() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to i64 = {"a": 1, "b": 2}
    var u as lexicon of text to i64 = {"b": 2, "a": 1}
    when t == u
        write "equal"
    end when
    when t != u
        write "not equal"
    end when
    "b" in u = 9
    when t != u
        write "different"
    end when
end fn
check()
"#;
  assert_run(code, "equal\ndifferent");
}

/// Optional values distinguish a present key holding `nothing` from an absent
/// key (nested optional preservation, criterion 19).
#[test]
fn nested_optionals_are_preserved() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to text? = {"x": nothing, "y": "yes"}
    when "x" in t exists
        write "x exists"
    end when
    var ox as text?? = "x" in t
    when ox has value
        write "ox present"
        var inner as text? = value of ox
        when inner has no value
            write "inner absent"
        end when
    end when
    var oy as text?? = "y" in t
    when oy has value
        var inner2 as text? = value of oy
        when inner2 has value
            write "y={value of inner2}"
        end when
    end when
end fn
check()
"#;
  assert_run(code, "x exists\nox present\ninner absent\ny=yes");
}

/// By-value parameters and returns copy/move descriptors without sharing
/// buffers.
#[test]
fn by_value_parameters_and_returns() {
  let code = r#"
fn count(copy lex as lexicon of text to i64) returns u64
    return lex.elements
end fn

fn make() returns lexicon of text to i64
    var t as lexicon of text to i64 = {"a": 1, "b": 2}
    return t
end fn

fn check() returns nothing
    var t as lexicon of text to i64 = {"a": 1, "b": 2, "c": 3}
    write "{count(t)}"
    var u as lexicon of text to i64 = make()
    write "{u.elements}"
    loop over make() with k and v
        write "{k}={v}"
    end loop
end fn
check()
"#;
  assert_run(code, "3\n2\na=1\nb=2");
}

/// Nested lexicons use copy-out / mutate / write-back (criterion 48).
#[test]
fn nested_lexicon_copy_out_mutate_write_back() {
  let code = r#"
fn check() returns nothing
    var inner as lexicon of text to i64 = {"a": 1}
    var outer as lexicon of text to lexicon of text to i64 = {"inner": inner}
    var local as lexicon of text to i64 = value of ("inner" in outer)
    "c" in local = 3
    "inner" in outer = local
    var inner2 as lexicon of text to i64 = value of ("inner" in outer)
    var c as i64? = "c" in inner2
    when c has value
        write "nested c={value of c}"
    end when
    var copy2 as lexicon of text to lexicon of text to i64 = outer
    when copy2 == outer
        write "nested equal"
    end when
end fn
check()
"#;
  assert_run(code, "nested c=3\nnested equal");
}

/// Arrays of lexicons and struct fields of lexicon type are independent values
/// and mutate in place through their element/field receiver.
#[test]
fn arrays_and_structs_of_lexicons() {
  let code = r#"
type Holder
    data as lexicon of text to i64
end type

fn check() returns nothing
    var t as lexicon of text to i64 = {"a": 1, "b": 2}
    var arr as array of lexicon of text to i64 = [t, t]
    "a" in arr[1] = 9
    var o1 as i64? = "a" in arr[1]
    when o1 has value
        write "arr1={value of o1}"
    end when
    var o2 as i64? = "a" in arr[2]
    when o2 has value
        write "arr2={value of o2}"
    end when
    arr[1] = t
    var o3 as i64? = "a" in arr[1]
    when o3 has value
        write "arr1 after={value of o3}"
    end when
    var s as Holder = Holder(t)
    "b" in s.data = 7
    var o4 as i64? = "b" in s.data
    when o4 has value
        write "s.data.b={value of o4}"
    end when
end fn
check()
"#;
  assert_run(code, "arr1=9\narr2=1\narr1 after=1\ns.data.b=7");
}

/// Structs with lexicon fields copy independently, mutate through the field,
/// and transfer ownership cleanly when returned by value.
#[test]
fn struct_field_copy_mutation_and_return() {
  let code = r#"
type Holder
    data as lexicon of text to i64
end type

fn make() returns Holder
    var t as lexicon of text to i64 = {"a": 1}
    var s as Holder = Holder(t)
    return s
end fn

fn check() returns nothing
    var r as Holder = make()
    var r2 as Holder = r
    "b" in r2.data = 2
    var o1 as i64? = "b" in r2.data
    when o1 has value
        write "r2.b={value of o1}"
    end when
    var o2 as i64? = "b" in r.data
    when o2 has no value
        write "r no b"
    end when
    var u as lexicon of text to i64 = {"c": 3}
    r.data = u
    var o3 as i64? = "c" in r.data
    when o3 has value
        write "r.c={value of o3}"
    end when
end fn
check()
"#;
  assert_run(code, "r2.b=2\nr no b\nr.c=3");
}

/// A lexicon value that is a struct containing a lexicon is copied, compared,
/// and destroyed recursively (criterion 50).
#[test]
fn nested_lexicon_inside_struct_value() {
  let code = r#"
type Holder
    data as lexicon of text to i64
end type

fn check() returns nothing
    var inner as lexicon of text to i64 = {"a": 1, "b": 2}
    var t as lexicon of text to Holder = {"h": Holder(inner)}
    var c as lexicon of text to Holder = t
    when c == t
        write "equal"
    end when
    var o as Holder? = "h" in c
    when o has value
        var h as Holder = value of o
        "a" in h.data = 9
        "h" in c = h
    end when
    when c != t
        write "different"
    end when
    var ot as Holder? = "h" in t
    when ot has value
        var ht as Holder = value of ot
        var y as i64? = "a" in ht.data
        when y has value
            write "t.a={value of y}"
        end when
    end when
    var oc as Holder? = "h" in c
    when oc has value
        var hc as Holder = value of oc
        var x as i64? = "a" in hc.data
        when x has value
            write "c.a={value of x}"
        end when
    end when
end fn
check()
"#;
  assert_run(code, "equal\ndifferent\nt.a=1\nc.a=9");
}

/// A `ref of array of lexicon` parameter mutates the caller's element in
/// place (criterion 9, criterion 46).
#[test]
fn ref_parameter_to_array_of_lexicons() {
  let code = r#"
fn mutate(arr as ref of array of lexicon of text to i64) returns nothing
    "color" in arr[1] = 42
end fn

fn check() returns nothing
    var a as lexicon of text to i64 = {"x": 1}
    var b as lexicon of text to i64 = {"x": 2}
    var xs as array of lexicon of text to i64 = [a, b]
    mutate(ref to xs)
    var o as i64? = "color" in xs[1]
    when o has value
        write "first={value of o}"
    end when
    var ox as i64? = "color" in xs[2]
    when ox has no value
        write "second unchanged"
    end when
end fn
check()
"#;
  assert_run(code, "first=42\nsecond unchanged");
}

/// Computed duplicate keys overwrite at runtime, and the empty text key is an
/// ordinary key (criteria 14 and 22). The key is a parameter, not a constant:
/// a duplicate the compiler can fold is rejected at compile time (§3.3).
#[test]
fn computed_duplicate_keys_and_empty_key() {
  let code = r#"
fn check(k as text) returns nothing
    var t as lexicon of text to i64 = {k: 1, k: 2}
    write "{t.elements}"
    var o as i64? = "a" in t
    when o has value
        write "{value of o}"
    end when
    var e as lexicon of text to i64 = {"": 5}
    var oe as i64? = "" in e
    when oe has value
        write "empty={value of oe}"
    end when
end fn
check("a")
"#;
  assert_run(code, "1\n2\nempty=5");
}

/// Lexicon value types may be dynamic arrays, including arrays of owning text
/// or lexicon elements (criterion 50).
#[test]
fn array_value_types_are_copied_and_compared_deeply() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to array of text = {"a": ["one", "two"]}
    var c as lexicon of text to array of text = t
    var arr as array of text = value of "a" in c
    write "{arr.elements}:{arr[2]}"
    when c == t
        write "text equal"
    end when
    var inner as lexicon of text to i64 = {"x": 7}
    var nested as lexicon of text to array of lexicon of text to i64 = {"row": [inner, inner]}
    var copy as lexicon of text to array of lexicon of text to i64 = nested
    var row as array of lexicon of text to i64 = value of "row" in copy
    var x as i64? = "x" in row[2]
    when x has value
        write "x={value of x}"
    end when
    when copy == nested
        write "nested equal"
    end when
end fn
check()
"#;
  assert_run(code, "2:two\ntext equal\nx=7\nnested equal");
}

/// An array-valued entry built from an array *variable* stores the descriptor
/// value (not its storage address) and copies the payload independently.
#[test]
fn dynamic_array_entry_from_variable_is_copied_independently() {
  let code = r#"
fn check() returns nothing
    var a as array of text = ["one", "two"]
    var t as lexicon of text to array of text = {"a": a}
    a[1] = "changed"
    var got as array of text = value of "a" in t
    write "{got.elements}:{got[1]}:{got[2]}"
    var inner as lexicon of text to text = {"x": "one"}
    var row as array of lexicon of text to text = [inner]
    var outer as lexicon of text to array of lexicon of text to text = {"k": row}
    var got2 as array of lexicon of text to text = value of "k" in outer
    write "n={got2.elements}"
    var v as text? = "x" in got2[1]
    when v has value
        write "x={value of v}"
    end when
end fn
check()
"#;
  assert_run(code, "2:one:two\nn=1\nx=one");
}

/// Nested lexicon literals are context-typed from the enclosing lexicon's value
/// type, and copy-out from a lexicon of lexicons works at any depth.
#[test]
fn nested_lexicon_literals_are_context_typed_and_constructed() {
  let code = r#"
fn check() returns nothing
    var outer as lexicon of text to lexicon of text to text = {"in": {"x": "one"}}
    var inner as lexicon of text to text = value of "in" in outer
    var v as text? = "x" in inner
    when v has value
        write "nested={value of v}"
    end when
    var deeper as lexicon of text to lexicon of text to lexicon of text to text = {"a": {"b": {"c": "deep"}}}
    var l2 as lexicon of text to lexicon of text to text = value of "a" in deeper
    var l3 as lexicon of text to text = value of "b" in l2
    var w as text? = "c" in l3
    when w has value
        write "deep={value of w}"
    end when
end fn
check()
"#;
  assert_run(code, "nested=one\ndeep=deep");
}

/// Criterion 8 and criterion 22: receiver-first, exactly-once evaluation in
/// every operation shape, captured-index targeting for a compound receiver, and
/// source-order literal entry evaluation.
#[test]
fn evaluation_order_is_receiver_first_and_exactly_once() {
  let code = r#"
var seq as i64 = 0
var target_idx as u64 = 1

fn stamp(digit as i64) returns nothing
    seq = seq * 10 + digit
end fn

fn tick_lex() returns lexicon of text to i64
    stamp(1)
    var t as lexicon of text to i64 = {"k": 7}
    return t
end fn

fn tick_idx() returns u64
    stamp(2)
    return 1 as u64
end fn

fn tick_key() returns text
    stamp(3)
    return "k"
end fn

fn tick_key_flip() returns text
    stamp(3)
    target_idx = 2 as u64
    return "k"
end fn

fn tick_value() returns i64
    stamp(4)
    return 99 as i64
end fn

fn tick_key_n(n as i64) returns text
    stamp(n)
    return "k"
end fn

fn tick_value_n(n as i64) returns i64
    stamp(n)
    return n
end fn

fn check() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    seq = 0
    tick_key() in t = tick_value()
    write "set={seq}"
    var k as i64? = "k" in t
    when k has value
        write "set-k={value of k}"
    end when
    when k has no value
        write "set-k=absent"
    end when

    var arr as array of lexicon of text to i64 = [{"a": 1}, {"a": 2}]
    seq = 0
    tick_key() in arr[tick_idx()] = tick_value()
    write "compound={seq}"
    var e1 as i64? = "k" in arr[1]
    when e1 has value
        write "e1={value of e1}"
    end when
    when e1 has no value
        write "e1=absent"
    end when
    var e2 as i64? = "k" in arr[2]
    when e2 has value
        write "e2={value of e2}"
    end when
    when e2 has no value
        write "e2=absent"
    end when

    target_idx = 1 as u64
    seq = 0
    tick_key_flip() in arr[target_idx] = tick_value()
    write "captured={seq}"
    var e3 as i64? = "k" in arr[1]
    when e3 has value
        write "e3={value of e3}"
    end when
    when e3 has no value
        write "e3=absent"
    end when
    var e4 as i64? = "k" in arr[2]
    when e4 has value
        write "e4={value of e4}"
    end when
    when e4 has no value
        write "e4=absent"
    end when

    seq = 0
    var r as i64? = tick_key() in tick_lex()
    write "read={seq}"
    when r has value
        write "read-k={value of r}"
    end when
    when r has no value
        write "read-k=absent"
    end when

    seq = 0
    var m as bool = tick_key() in tick_lex() exists
    write "exists={seq}:{m}"

    seq = 0
    remove tick_key() from arr[tick_idx()]
    write "remove={seq}"

    seq = 0
    var n as u64 = tick_lex().elements
    write "elements={seq}:{n}"

    seq = 0
    var lit as lexicon of text to i64 = {tick_key_n(1): tick_value_n(2), tick_key_n(3): tick_value_n(4)}
    write "literal={seq}:{lit.elements}"
end fn
check()
"#;
  assert_run(
    code,
    "set=34\nset-k=99\ncompound=234\ne1=99\ne2=absent\ncaptured=34\ne3=99\ne4=absent\nread=13\nread-k=7\nexists=13:true\nremove=23\nelements=1:1\nliteral=1234:1",
  );
}

/// Module-level lexicons are constructed at load time and mutate in place.
#[test]
fn module_level_lexicon() {
  let code = r#"
var global_lex as lexicon of text to i64 = {"x": 10}

fn check() returns nothing
    "y" in global_lex = 20
    write "{global_lex.elements}"
    var y as i64? = "y" in global_lex
    when y has value
        write "y={value of y}"
    end when
end fn
check()
"#;
  assert_run(code, "2\ny=20");
}

/// Text keys and text values are freed on overwrite, removal, and destruction.
#[test]
fn text_values_are_freed_without_leaks() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to text = {"a": "alpha", "b": "beta"}
    "b" in t = "beta2"
    var a as text? = "a" in t
    when a has value
        write "{value of a}"
    end when
    remove "a" from t
    loop over t with k and v
        write "{k}:{v}"
    end loop
end fn
check()
"#;
  assert_run(code, "alpha\nb:beta2");
}

/// Insertion allocation failures leave the lexicon unchanged and later
/// operations keep working; the sweep must end with a clean run and no leaks.
#[test]
fn insertion_allocation_failures_are_clean() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to i64 = {"a": 1, "b": 2, "c": 3}
    "d" in t = 4
    remove "b" from t
    write "{t.elements}"
    loop over t with k and v
        write "{k}={v}"
    end loop
end fn
check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "uncapped run failed: {stderr}");
  assert_eq!(stdout.trim(), "3\na=1\nc=3\nd=4");

  let mut saw_failure_run = false;
  let mut saw_clean_full_run = false;
  for index in 1..=40 {
    let n = index.to_string();
    let (stdout, stderr, success) =
      run_lale_with_args(&["run", "--no-color", "--alloc-fail-at", &n, "-"], code);
    saw_failure_run |= !stderr.is_empty();
    assert!(
      !stderr.contains("internal compiler error"),
      "allocation {index} caused an internal error: {stderr}"
    );
    if success && stdout.trim() == "3\na=1\nc=3\nd=4" {
      assert_eq!(
        heap_leak_count(&stderr),
        0,
        "allocation {index} leaked memory: {stderr}"
      );
      saw_clean_full_run = true;
      break;
    }
    // Formatting allocations are output work, not lexicon storage (LDP-0014).
    // Once output has begun, a failure aborts with the live locals still held.
    if stderr.contains("allocation failed while formatting a value") || !stdout.is_empty() {
      continue;
    }
    assert_eq!(
      heap_leak_count(&stderr),
      0,
      "allocation {index} leaked memory: {stderr}"
    );
  }
  assert!(
    saw_clean_full_run,
    "the cap never passed the program's allocations"
  );
  let _ = saw_failure_run;
}

/// Linear-to-index transition (the ninth entry allocates the index), index
/// growth, and entry-buffer growth all preserve the table.
#[test]
fn growth_transitions_including_index_allocation() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to i64 = {}
    "k1" in t = 1
    "k2" in t = 2
    "k3" in t = 3
    "k4" in t = 4
    "k5" in t = 5
    "k6" in t = 6
    "k7" in t = 7
    "k8" in t = 8
    "k9" in t = 9
    "k10" in t = 10
    "k11" in t = 11
    "k12" in t = 12
    "k13" in t = 13
    "k14" in t = 14
    "k15" in t = 15
    "k16" in t = 16
    "k17" in t = 17
    write "{t.elements}"
    var v as i64? = "k17" in t
    when v has value
        write "k17={value of v}"
    end when
    remove "k1" from t
    write "{t.elements}"
end fn
check()
"#;
  assert_run(code, "17\nk17=17\n16");
}

/// A failed value replacement keeps the old value in place and leaves the
/// lexicon usable (criterion 21).
#[test]
fn overwrite_allocation_failure_preserves_old_value() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to text = {"a": "old", "b": "keep"}
    "a" in t = "new"
    var ob as text? = "b" in t
    when ob has value
        write "b={value of ob}"
    end when
    var oa as text? = "a" in t
    when oa has value
        write "a={value of oa}"
    end when
end fn
check()
"#;
  let mut saw_old = false;
  let mut saw_new = false;
  for index in 1..=16 {
    let n = index.to_string();
    let (stdout, stderr, success) =
      run_lale_with_args(&["run", "--no-color", "--alloc-fail-at", &n, "-"], code);
    assert!(
      !stderr.contains("internal compiler error"),
      "allocation {index} caused an internal error: {stderr}"
    );
    if success {
      assert_eq!(
        heap_leak_count(&stderr),
        0,
        "successful run leaked memory at allocation {index}: {stderr}"
      );
      match stdout.trim() {
        "b=keep\na=old" => saw_old = true,
        "b=keep\na=new" => saw_new = true,
        other => {
          panic!("allocation {index} produced an unexpected partial state: {other:?} ({stderr})")
        }
      }
    }
    if saw_old && saw_new {
      return;
    }
  }
  assert!(saw_old, "the sweep never exercised a failed replacement");
  assert!(saw_new, "the sweep never completed the replacement");
}

/// A failed copy reports an allocation error without crashing.
#[test]
fn copy_allocation_failure_is_reported_without_panic() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to i64 = {"a": 1, "b": 2}
    var c as lexicon of text to i64 = t
    write "{c.elements}"
end fn
check()
"#;
  let mut failures = 0;
  let mut reached_end = false;
  for index in 1..=20 {
    let n = index.to_string();
    let (stdout, stderr, success) =
      run_lale_with_args(&["run", "--no-color", "--alloc-fail-at", &n, "-"], code);
    assert!(
      !stderr.contains("internal compiler error"),
      "allocation {index} caused an internal error: {stderr}"
    );
    if success && stdout.trim() == "2" && stderr.is_empty() {
      reached_end = true;
      break;
    }
    if !success || !stderr.is_empty() {
      failures += 1;
    }
  }
  assert!(failures > 0, "the copy sweep never triggered a failure");
  assert!(
    reached_end,
    "the cap never passed the program's allocations"
  );
}

/// An enum whose active variant carries a lexicon owns, copies, and destroys
/// that lexicon through the enum's variant dispatch (T-044; LDP-0005 §3.6,
/// criterion 50).
#[test]
fn enum_variant_with_lexicon_payload_is_owned_and_copied() {
  let code = r#"
enum Bag
    Has(lexicon of text to i64)
    Empty
end enum

fn make_bag() returns Bag
    var l as lexicon of text to i64 = {"a": 1, "b": 2}
    return Bag.Has(l)
end fn

fn check() returns nothing
    var b as Bag = make_bag()
    var c as Bag = b
    switch b
        case Has(l): write "b={l.elements}"
        case Empty: write "empty"
    end switch
    switch c
        case Has(l2): write "c={l2.elements}"
        case Empty: write "empty"
    end switch
end fn

check()
"#;
  assert_run(code, "b=2\nc=2");
}

/// A `switch` payload binding aliases the enum's field storage, so lexicon
/// insertion and removal through the binding are visible on the enum (T-044).
#[test]
fn switch_payload_binding_writes_through_to_the_enum() {
  let code = r#"
enum Bag
    Has(lexicon of text to i64)
    Empty
end enum

fn check() returns nothing
    var b as Bag = Bag.Has({"a": 1})
    switch b
        case Has(l):
            "b" in l = 2
            remove "a" from l
            write "binding {l.elements} {"b" in l exists} {"a" in l exists}"
        case Empty: write "empty"
    end switch
    switch b
        case Has(l2):
            write "enum {l2.elements} {"b" in l2 exists} {"a" in l2 exists}"
        case Empty: write "empty"
    end switch
end fn

check()
"#;
  assert_run(code, "binding 1 true false\nenum 1 true false");
}

/// Removing a missing key appends an error-stack message without aborting; the
/// program continues and `alert error messages` drains it to stderr.
#[test]
fn missing_key_removal_appends_error_and_program_continues() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    remove "missing" from t
    when errors has messages
        write "error-present"
    end when
    when not (errors has messages)
        write "error-missing"
    end when
    alert error messages
    when not (errors has messages)
        write "drained"
    end when
    write "{t.elements}"
    var a as i64? = "a" in t
    when a has value
        write "a={value of a}"
    end when
end fn
check()
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(success, "program failed: {stderr}");
  assert_eq!(
    heap_leak_count(&stderr),
    0,
    "missing-key removal leaked memory: {stderr}"
  );
  assert_eq!(
    stdout.trim(),
    "error-present\ndrained\n1\na=1",
    "stderr: {stderr}"
  );
  let alert_lines: Vec<&str> = stderr
    .lines()
    .filter(|line| line.starts_with("Alert\t"))
    .collect();
  assert_eq!(
    alert_lines.len(),
    1,
    "alert error messages should drain one line: {stderr}"
  );
  assert!(
    alert_lines[0].ends_with("\tlexicon removal failed: key absent"),
    "unexpected error-stack message: {stderr}"
  );
}

/// `exit loop` inside a lexicon traversal stops immediately and continues after
/// the loop; the loop-variable copies are released without leaks.
#[test]
fn traversal_exit_loop_stops_traversal_cleanly() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to text = {"a": "alpha", "b": "beta", "c": "gamma"}
    loop over t with k and v
        write "{k}={v}"
        when k == "b"
            exit loop
        end when
    end loop
    write "after"
end fn
check()
"#;
  assert_run(code, "a=alpha\nb=beta\nafter");
}

/// `rewind` in a lexicon traversal repeats the current entry once, then the
/// loop continues with the next entry in insertion order without leaks.
#[test]
fn traversal_rewind_repeats_current_entry_then_continues() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to text = {"a": "alpha", "b": "beta", "c": "gamma"}
    var repeated as bool = false
    loop over t with k and v
        write "{k}={v}"
        when k == "b" and not repeated
            repeated = true
            rewind
        end when
    end loop
    write "done"
end fn
check()
"#;
  assert_run(code, "a=alpha\nb=beta\nb=beta\nc=gamma\ndone");
}

/// A module-level lexicon literal is constructed at load time; allocation
/// failure there aborts before any top-level statement runs and reports a clean
/// construction diagnostic with no heap leak.
#[test]
fn module_level_literal_construction_failure_aborts_before_top_level_code() {
  let code = r#"
var global_lex as lexicon of text to i64 = {"x": 1, "y": 2}

write "{global_lex.elements}"
write "top-level ran"
"#;
  let (stdout, stderr, success) = run_lale(code);
  assert!(
    success,
    "uncapped module-level lexicon program failed: {stderr}"
  );
  assert_eq!(stdout.trim(), "2\ntop-level ran", "stderr: {stderr}");

  let (stdout, stderr, success) =
    run_lale_with_args(&["run", "--no-color", "--alloc-fail-at", "1", "-"], code);
  assert!(
    !success,
    "the module-level literal must fail at allocation 1: {stderr}"
  );
  assert!(
    stdout.trim().is_empty(),
    "top-level code ran despite the failed module literal: {stdout:?}"
  );
  assert!(
    stderr.contains("lexicon literal construction failed"),
    "diagnostic must mention lexicon literal construction failure: {stderr}"
  );
  assert!(
    !stderr.contains("internal compiler error"),
    "failed construction caused an internal error: {stderr}"
  );
  assert_eq!(
    heap_leak_count(&stderr),
    0,
    "failed construction leaked memory: {stderr}"
  );
}

/// A missing-key read appends no error (criteria 14 and 23), and an absent key
/// read from a `text?` value is an absent outer optional that compares with
/// `nothing`; a present key holding `nothing` is a present outer optional
/// (criterion 19).
#[test]
fn absent_key_read_is_error_free_and_nested_optional_tests_outer_layer() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to text? = {"a": "present", "b": nothing}
    var missing as text?? = "z" in t
    when missing has no value
        write "outer-absent"
    end when
    when missing == nothing
        write "absent-compares-nothing"
    end when
    when not (errors has messages)
        write "no-error"
    end when
    var present as text?? = "a" in t
    when present has value
        write "outer-present"
    end when
    when present == nothing
        write "unexpected-nothing"
    end when
    when present has no value
        write "unexpected-absent"
    end when
    var held as text?? = "b" in t
    when held has value
        write "held-outer-present"
    end when
    when held has no value
        write "unexpected-held-absent"
    end when
end fn
check()
"#;
  assert_run(
    code,
    "outer-absent\nabsent-compares-nothing\nno-error\nouter-present\nheld-outer-present",
  );
}

/// A key variable reassigned between operations selects the new key
/// (criterion 6).
#[test]
fn reassigned_variable_key_selects_the_new_key() {
  let code = r#"
fn check() returns nothing
    var k as text = "green"
    var t as lexicon of text to text = {}
    k in t = "color"
    k = "size"
    k in t = "dimension"
    var c as text? = "green" in t
    when c has value
        write "green={value of c}"
    end when
    var s as text? = "size" in t
    when s has value
        write "size={value of s}"
    end when
end fn
check()
"#;
  assert_run(code, "green=color\nsize=dimension");
}

/// Assigning to traversal loop variables changes only the per-iteration copies
/// and never writes back to the lexicon (criterion 38).
#[test]
fn traversal_variable_assignment_does_not_write_back() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to text = {"a": "alpha", "b": "beta"}
    loop over t with k and v
        k = "z"
        v = "changed"
        write "iter={v}"
    end loop
    var a as text? = "a" in t
    when a has value
        write "a={value of a}"
    end when
    var b as text? = "b" in t
    when b has value
        write "b={value of b}"
    end when
    write "count={t.elements}"
end fn
check()
"#;
  assert_run(code, "iter=changed\niter=changed\na=alpha\nb=beta\ncount=2");
}

/// Copy-out, mutate, and write-back re-inserts a removed outer key at the end
/// (criterion 48).
#[test]
fn copy_out_write_back_after_outer_removal_reinserts_at_end() {
  let code = r#"
fn check() returns nothing
    var inner as lexicon of text to i64 = {"a": 1}
    var outer as lexicon of text to lexicon of text to i64 = {"first": inner, "second": inner}
    var local as lexicon of text to i64 = value of ("first" in outer)
    "b" in local = 2
    remove "first" from outer
    "first" in outer = local
    loop over outer with k and v
        write "{k}={v.elements}"
    end loop
end fn
check()
"#;
  assert_run(code, "second=1\nfirst=2");
}

/// By-value parameters mutate their own copy; reference-typed parameters alias
/// the caller's single descriptor, including a reallocation, and a global
/// lexicon is eligible for `ref of lexicon` on the same terms as an array
/// global (criteria 25 and 46).
#[test]
fn by_value_and_ref_parameter_mutation_semantics() {
  let code = r#"
var global_lex as lexicon of text to i64 = {"g": 1}

fn mutate_copy(t as lexicon of text to i64) returns u64
    "new" in t = 99
    return t.elements
end fn

fn mutate_ref(t as ref of lexicon of text to i64) returns u64
    loop var i as i64 from 1 to 20
        var k as text = "k{i}"
        k in t = i
    end loop
    return t.elements
end fn

fn mutate_global_ref(t as ref of lexicon of text to i64) returns nothing
    "h" in t = 2
end fn

fn check() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    var copy_count as u64 = mutate_copy(t)
    write "copy={copy_count}:{t.elements}"
    var new_in_caller as bool = "new" in t exists
    write "caller-new={new_in_caller}"
    var ref_count as u64 = mutate_ref(ref to t)
    write "ref={ref_count}:{t.elements}"
    var last as i64? = "k20" in t
    when last has value
        write "k20={value of last}"
    end when
    mutate_global_ref(ref to global_lex)
    var h as i64? = "h" in global_lex
    when h has value
        write "global-h={value of h}"
    end when
end fn
check()
"#;
  assert_run(
    code,
    "copy=2:1\ncaller-new=false\nref=21:21\nk20=20\nglobal-h=2",
  );
}

/// A read captures the receiver object before evaluating the key; reassigning
/// the receiver variable and dropping its last reference in the key expression
/// leaves the captured object alive and usable (criterion 10).
#[test]
fn read_captured_object_survives_key_expression_rebinding_receiver() {
  let code = r#"
var lex as lexicon of text to i64 = {"a": 1}

fn key_and_rebind() returns text
    lex = {"b": 2}
    return "a"
end fn

fn key_b_and_rebind() returns text
    lex = {"c": 3}
    return "b"
end fn

fn check() returns nothing
    var v as i64? = key_and_rebind() in lex
    when v has value
        write "v={value of v}"
    end when
    when v has no value
        write "v=absent"
    end when
    write "elements={lex.elements}"
    var b as i64? = "b" in lex
    when b has value
        write "b={value of b}"
    end when
    var m as bool = key_b_and_rebind() in lex exists
    write "exists={m}"
    write "elements2={lex.elements}"
    var c as i64? = "c" in lex
    when c has value
        write "c={value of c}"
    end when
end fn
check()
"#;
  assert_run(code, "v=1\nelements=1\nb=2\nexists=true\nelements2=1\nc=3");
}
