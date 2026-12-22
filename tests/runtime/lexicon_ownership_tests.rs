//! Lexicon ownership tests (LDP-0005).
//!
//! Focused ownership scenarios through the interpreter: recursive copy, move,
//! and destroy of nested lexicons; reassignment overwriting owned contents;
//! return/copy materialisation; module-level globals; enum, optional, struct,
//! and array containment; self-assignment; and field assignment. Every program
//! asserts a clean exit and no reported heap leak (which would also catch a
//! double free or a missed destruction).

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

/// Nested lexicons are copied, moved from a return, and destroyed recursively;
/// copy-out/write-back mutations leave the original untouched.
#[test]
fn nested_lexicons_copy_move_and_destroy_recursively() {
  let code = r#"
fn make() returns lexicon of text to lexicon of text to text
    var inner1 as lexicon of text to text = {"x": "one", "y": "two"}
    var inner2 as lexicon of text to text = {"z": "three"}
    return {"first": inner1, "second": inner2}
end fn

fn check() returns nothing
    var outer as lexicon of text to lexicon of text to text = make()
    var copy as lexicon of text to lexicon of text to text = outer
    when outer == copy
        write "equal"
    end when
    var local as lexicon of text to text = value of ("first" in copy)
    "x" in local = "ONE"
    remove "y" from local
    "first" in copy = local
    when outer != copy
        write "different"
    end when
    var orig as lexicon of text to text = value of ("first" in outer)
    var ov as text? = "x" in orig
    when ov has value
        write "orig={value of ov}"
    end when
    var copy_inner as lexicon of text to text = value of ("first" in copy)
    var cv as text? = "x" in copy_inner
    when cv has value
        write "copy={value of cv}"
    end when
    var oy as text? = "y" in copy_inner
    when oy has no value
        write "removed"
    end when
    remove "second" from copy
    when not ("second" in copy exists)
        write "second gone"
    end when
    var moved as lexicon of text to lexicon of text to text = make()
    remove "first" from moved
    write "{moved.elements}"
end fn
check()
"#;
  assert_run(
    code,
    "equal\ndifferent\norig=one\ncopy=ONE\nremoved\nsecond gone\n1",
  );
}

/// Reassigning a lexicon frees the previous entries and buffers; assigning a
/// variable deep-copies its contents (also through an array element).
#[test]
fn reassignment_releases_previous_entries() {
  let code = r#"
fn check() returns nothing
    var t as lexicon of text to text = {"a": "alpha", "b": "beta"}
    t = {"c": "gamma", "d": "delta"}
    write "{t.elements}"
    var oa as text? = "a" in t
    when oa has no value
        write "a gone"
    end when
    loop over t with k and v
        write "{k}={v}"
    end loop
    var u as lexicon of text to text = {"x": "xi"}
    t = u
    "y" in t = "psi"
    "x" in u = "XI"
    var tx as text? = "x" in t
    when tx has value
        write "t.x={value of tx}"
    end when
    var ux as text? = "x" in u
    when ux has value
        write "u.x={value of ux}"
    end when
    var arr as array of lexicon of text to text = [u, u]
    arr[1] = t
    var a1 as text? = "y" in arr[1]
    when a1 has value
        write "arr1.y={value of a1}"
    end when
    var a2 as text? = "y" in arr[2]
    when a2 has no value
        write "arr2 independent"
    end when
end fn
check()
"#;
  assert_run(
    code,
    "2\na gone\nc=gamma\nd=delta\nt.x=xi\nu.x=XI\narr1.y=psi\narr2 independent",
  );
}

/// Returned lexicons materialise as owned copies at call sites: by-value
/// parameters, equality comparisons, traversal receivers, and direct reads of
/// returned temporaries all release their copies.
#[test]
fn return_values_and_copies_materialise_cleanly() {
  let code = r#"
fn make() returns lexicon of text to text
    var t as lexicon of text to text = {"a": "alpha", "b": "beta"}
    "c" in t = "gamma"
    return t
end fn

fn count(copy lex as lexicon of text to text) returns u64
    return lex.elements
end fn

fn check() returns nothing
    write "{count(make())}"
    var a as lexicon of text to text = make()
    var b as lexicon of text to text = a
    "a" in b = "ALPHA"
    var oa as text? = "a" in a
    when oa has value
        write "a={value of oa}"
    end when
    var ob as text? = "a" in b
    when ob has value
        write "b={value of ob}"
    end when
    when a == make()
        write "equal"
    end when
    loop over make() with k and v
        write "{k}={v}"
    end loop
    write "{make().elements}"
end fn
check()
"#;
  assert_run(
    code,
    "3\na=alpha\nb=ALPHA\nequal\na=alpha\nb=beta\nc=gamma\n3",
  );
}

/// Module-level lexicons own their entries across mutations and copies and are
/// destroyed at program exit, including a nested lexicon assigned later.
#[test]
fn module_level_lexicons_are_owned_and_destroyed() {
  let code = r#"
var g as lexicon of text to text = {"a": "alpha", "b": "beta"}
var nested as lexicon of text to lexicon of text to text = {}

fn check() returns nothing
    "c" in g = "gamma"
    "b" in g = "BETA"
    remove "a" from g
    write "{g.elements}"
    loop over g with k and v
        write "{k}={v}"
    end loop
    var local as lexicon of text to text = g
    "d" in local = "delta"
    var od as text? = "d" in g
    when od has no value
        write "global independent"
    end when
    var inner as lexicon of text to text = {"x": "one", "y": "two"}
    "in" in nested = inner
    var copy_inner as lexicon of text to text = value of ("in" in nested)
    remove "x" from copy_inner
    "z" in copy_inner = "three"
    "in" in nested = copy_inner
    var back as lexicon of text to text = value of ("in" in nested)
    write "{back.elements}"
    loop over back with k2 and v2
        write "{k2}={v2}"
    end loop
end fn
check()
"#;
  assert_run(
    code,
    "2\nb=BETA\nc=gamma\nglobal independent\n2\ny=two\nz=three",
  );
}

/// An enum variant with a lexicon payload is copied independently and its old
/// payload is destroyed when the enum is reassigned or switches variant.
#[test]
fn enum_payload_reassignment_frees_the_old_lexicon() {
  let code = r#"
enum Bag
    Has(lexicon of text to text)
    Empty
end enum

fn check() returns nothing
    var b as Bag = Bag.Has({"a": "alpha", "b": "beta"})
    var c as Bag = b
    b = Bag.Has({"d": "delta"})
    switch b
        case Has(l): write "b {l.elements}"
        case Empty: write "empty"
    end switch
    b = Bag.Empty
    switch b
        case Has(l2): write "still {l2.elements}"
        case Empty: write "empty"
    end switch
    switch c
        case Has(l3):
            write "c {l3.elements}"
            var oa as text? = "a" in l3
            when oa has value
                write "c.a={value of oa}"
            end when
        case Empty: write "empty"
    end switch
    c = Bag.Has({"e": "epsilon"})
    switch c
        case Has(l4): write "c2 {l4.elements}"
        case Empty: write "empty"
    end switch
end fn
check()
"#;
  assert_run(code, "b 1\nempty\nc 2\nc.a=alpha\nc2 1");
}

/// Struct fields and nested structs containing lexicons copy, reassign, and
/// destroy their old contents without sharing buffers.
#[test]
fn struct_fields_and_nested_structs_copy_and_reassign() {
  let code = r#"
type Holder
    left as lexicon of text to text
    right as lexicon of text to text
end type

type Wrapper
    holder as Holder
end type

fn make_holder() returns Holder
    var a as lexicon of text to text = {"a": "alpha", "b": "beta"}
    var b as lexicon of text to text = {"x": "xi"}
    return Holder(a, b)
end fn

fn check() returns nothing
    var h as Holder = make_holder()
    var copy as Holder = h
    var w as Wrapper = Wrapper(h)
    var wc as Wrapper = w
    var cl as lexicon of text to text = copy.left
    "a" in cl = "ALPHA"
    remove "b" from cl
    copy.left = cl
    write "{h.left.elements}:{h.right.elements}"
    write "{copy.left.elements}:{copy.right.elements}"
    var oa as text? = "a" in h.left
    when oa has value
        write "h.a={value of oa}"
    end when
    h.left = {"n": "new"}
    var on as text? = "n" in h.left
    when on has value
        write "h.n={value of on}"
    end when
    var old as text? = "a" in h.left
    when old has no value
        write "old gone"
    end when
    var ox as text? = "x" in h.right
    when ox has value
        write "right={value of ox}"
    end when
    wc.holder = h
    write "{wc.holder.left.elements}:{wc.holder.right.elements}"
    write "{w.holder.left.elements}:{w.holder.right.elements}"
end fn
check()
"#;
  assert_run(
    code,
    "2:1\n1:1\nh.a=alpha\nh.n=new\nold gone\nright=xi\n1:1\n2:1",
  );
}

/// Optional structs holding lexicons and lexicons with optional value types
/// copy and clear their payloads without leaking.
#[test]
fn optional_containment_copies_and_destroys() {
  let code = r#"
type Holder
    data as lexicon of text to text
end type

fn check() returns nothing
    var maybe as Holder? = Holder({"a": "alpha", "b": "beta"})
    var copy as Holder? = maybe
    when maybe has value
        var h as Holder = value of maybe
        "c" in h.data = "gamma"
        maybe = h
    end when
    when copy has value
        var hc as Holder = value of copy
        var oc as text? = "c" in hc.data
        when oc has no value
            write "copy independent"
        end when
        write "{hc.data.elements}"
    end when
    maybe = nothing
    when maybe has no value
        write "maybe cleared"
    end when
    when copy has value
        write "copy still present"
    end when
    copy = nothing
    var opt as lexicon of text to text? = {"a": "alpha", "b": nothing}
    var opt_copy as lexicon of text to text? = opt
    "a" in opt_copy = nothing
    "b" in opt_copy = "beta"
    var oa as text?? = "a" in opt
    when oa has value
        var inner as text? = value of oa
        when inner has value
            write "opt-a={value of inner}"
        end when
    end when
    var ca as text?? = "a" in opt_copy
    when ca has value
        var inner2 as text? = value of ca
        when inner2 has no value
            write "copy-a=nothing"
        end when
    end when
    var cb as text?? = "b" in opt_copy
    when cb has value
        var inner3 as text? = value of cb
        when inner3 has value
            write "copy-b={value of inner3}"
        end when
    end when
end fn
check()
"#;
  assert_run(
    code,
    "copy independent\n2\nmaybe cleared\ncopy still present\nopt-a=alpha\ncopy-a=nothing\ncopy-b=beta",
  );
}

/// Arrays of lexicons copy deeply, reassigning an element destroys the old
/// lexicon, and the source variables stay independent.
#[test]
fn array_containment_copies_and_reassigns() {
  let code = r#"
fn check() returns nothing
    var a as lexicon of text to text = {"a": "alpha"}
    var b as lexicon of text to text = {"b": "beta"}
    var xs as array of lexicon of text to text = [a, b]
    var copy as array of lexicon of text to text = xs
    var first as lexicon of text to text = copy[1]
    "a" in first = "ALPHA"
    copy[1] = first
    var oa as text? = "a" in xs[1]
    when oa has value
        write "xs1={value of oa}"
    end when
    var ob as text? = "a" in copy[1]
    when ob has value
        write "copy1={value of ob}"
    end when
    xs[2] = {"c": "gamma"}
    var oc as text? = "c" in xs[2]
    when oc has value
        write "xs2={value of oc}"
    end when
    var oldb as text? = "b" in xs[2]
    when oldb has no value
        write "old b gone"
    end when
    var still_b as text? = "b" in b
    when still_b has value
        write "b={value of still_b}"
    end when
end fn
check()
"#;
  assert_run(
    code,
    "xs1=alpha\ncopy1=ALPHA\nxs2=gamma\nold b gone\nb=beta",
  );
}

/// Self-assignment of a lexicon variable, a nested lexicon, a struct field, and
/// an array element preserves contents without double-freeing or leaking.
#[test]
fn self_assignment_is_safe_for_variables_fields_and_elements() {
  let code = r#"
type Holder
    data as lexicon of text to text
end type

fn check() returns nothing
    var t as lexicon of text to text = {"a": "alpha", "b": "beta"}
    t = t
    write "{t.elements}"
    loop over t with k and v
        write "{k}={v}"
    end loop
    var inner as lexicon of text to text = {"x": "one"}
    var outer as lexicon of text to lexicon of text to text = {"in": inner}
    outer = outer
    write "{outer.elements}"
    var s as Holder = Holder(t)
    s.data = s.data
    "c" in s.data = "gamma"
    var oc as text? = "c" in s.data
    when oc has value
        write "field={value of oc}"
    end when
    var ot as text? = "c" in t
    when ot has no value
        write "t independent"
    end when
    var xs as array of lexicon of text to text = [t, s.data]
    xs[1] = xs[1]
    "z" in xs[1] = "zeta"
    var oz as text? = "z" in xs[1]
    when oz has value
        write "elem={value of oz}"
    end when
    var ot2 as text? = "z" in t
    when ot2 has no value
        write "array copy independent"
    end when
end fn
check()
"#;
  assert_run(
    code,
    "2\na=alpha\nb=beta\n1\nfield=gamma\nt independent\nelem=zeta\narray copy independent",
  );
}
