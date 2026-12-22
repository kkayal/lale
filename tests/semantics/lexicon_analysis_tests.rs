//! Traversal-stability analysis for lexicons (LDP-0005 §3.5).
//!
//! These cover directional structural mutations inside an active `loop over`
//! traversal and the operations that remain allowed.

use std::process::Command;

use lale::ast_builder::build_program;
use lale::semantic_analysis::{AnalyzerResults, OwnedAnalyzer, analyze_ast};
use lale::{LaleParser, Rule};
use pest::Parser;

fn analyze_code(code: &str) -> OwnedAnalyzer {
  let pairs = LaleParser::parse(Rule::program, code).expect("Parse failed");
  let program = build_program(pairs, "test.lale").expect("AST build failed");
  analyze_ast(&program)
}

fn has_error_containing(analyzer: &OwnedAnalyzer, substring: &str) -> bool {
  analyzer.get_errors().iter().any(|e| e.contains(substring))
}

fn assert_mutation_rejected_for(code: &str, root: &str) {
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid(), "program should be rejected");
  assert!(
    has_error_containing(&analyzer, &format!("cannot mutate lexicon '{root}'")),
    "expected traversal mutation diagnostic, got: {:?}",
    analyzer.get_errors()
  );
  assert!(
    has_error_containing(&analyzer, "traversal at line"),
    "diagnostic must name both the mutation and the active traversal, got: {:?}",
    analyzer.get_errors()
  );
}

fn assert_mutation_rejected(code: &str) {
  assert_mutation_rejected_for(code, "t");
}

#[test]
fn insertion_into_traversed_lexicon_is_rejected() {
  assert_mutation_rejected(
    r#"
fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    loop over t with k and v
        "b" in t = 2
    end loop
end fn
"#,
  );
}

#[test]
fn removal_from_traversed_lexicon_is_rejected() {
  assert_mutation_rejected(
    r#"
fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    loop over t with k and v
        remove "a" from t
    end loop
end fn
"#,
  );
}

#[test]
fn whole_reassignment_of_traversed_lexicon_is_rejected() {
  assert_mutation_rejected(
    r#"
fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    loop over t with k and v
        t = {"b": 2}
    end loop
end fn
"#,
  );
}

#[test]
fn mutating_a_different_lexicon_inside_traversal_is_allowed() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    var other as lexicon of text to i64 = {}
    loop over t with k and v
        "x" in other = 10
        remove k from other
        write "{other.elements}"
    end loop
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "unexpected errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn reads_and_loop_variable_assignment_inside_traversal_are_allowed() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    loop over t with k and v
        when k in t exists
            write "{v}"
        end when
        k = k ~ "!"
        write "{t.elements}"
    end loop
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "unexpected errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn mutation_after_the_traversal_is_allowed() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    loop over t with k and v
        write "{k}:{v}"
    end loop
    "b" in t = 2
    remove "a" from t
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "unexpected errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn traversal_over_a_proven_nonempty_literal_initializer_initializes_loop_variables() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    loop over t with k and v
        write "{k}:{v}"
    end loop
    write "{k}:{v}"
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "unexpected errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn traversal_over_a_possibly_empty_lexicon_leaves_loop_variables_uninitialised() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to i64 = {}
    loop over t with k and v
        write "{k}:{v}"
    end loop
    write "{k}"
end fn
"#,
  );
  assert!(!analyzer.is_valid(), "program should be rejected");
  assert!(
    has_error_containing(&analyzer, "not definitely assigned"),
    "expected a definite-initialization diagnostic, got: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn mutation_before_traversal_removes_the_nonempty_proof() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    remove "a" from t
    loop over t with k and v
        write "{k}:{v}"
    end loop
    write "{k}"
end fn
"#,
  );
  assert!(!analyzer.is_valid(), "program should be rejected");
  assert!(
    has_error_containing(&analyzer, "not definitely assigned"),
    "expected a definite-initialization diagnostic, got: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn call_before_traversal_removes_the_nonempty_proof() {
  let analyzer = analyze_code(
    r#"
fn bump(t as ref of lexicon of text to i64) returns nothing
    "b" in t = 2
end fn

fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    bump(ref to t)
    loop over t with k and v
        write "{k}:{v}"
    end loop
    write "{k}"
end fn
"#,
  );
  assert!(!analyzer.is_valid(), "program should be rejected");
  assert!(
    has_error_containing(&analyzer, "not definitely assigned"),
    "expected a definite-initialization diagnostic, got: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn mutating_the_traversed_array_element_is_rejected() {
  assert_mutation_rejected_for(
    r#"
fn f() returns nothing
    var a as lexicon of text to i64 = {"x": 1}
    var b as lexicon of text to i64 = {"y": 2}
    var arr as array of lexicon of text to i64 = [a, b]
    loop over arr[1] with k and v
        "z" in arr[1] = 3
    end loop
end fn
"#,
    "arr",
  );
}

#[test]
fn mutating_a_different_array_element_is_allowed() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var a as lexicon of text to i64 = {"x": 1}
    var b as lexicon of text to i64 = {"y": 2}
    var arr as array of lexicon of text to i64 = [a, b]
    loop over arr[1] with k and v
        "z" in arr[2] = 3
        write "{k}:{v}"
    end loop
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "unexpected errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn resizing_containing_array_during_element_traversal_is_rejected() {
  assert_mutation_rejected_for(
    r#"
fn f() returns nothing
    var a as lexicon of text to i64 = {"x": 1}
    var b as lexicon of text to i64 = {"y": 2}
    var arr as array of lexicon of text to i64 = [a, b]
    loop over arr[1] with k and v
        grow arr by [b]
    end loop
end fn
"#,
    "arr",
  );
}

#[test]
fn mutating_through_reference_receiver_during_its_traversal_is_rejected() {
  assert_mutation_rejected_for(
    r#"
fn f() returns nothing
    var lex as lexicon of text to i64 = {"a": 1}
    var r as ref of lexicon of text to i64 = ref to lex
    loop over r with k and v
        "b" in r = 2
    end loop
end fn
"#,
    "r",
  );
}

#[test]
fn reassigning_reference_origin_during_reference_traversal_is_rejected() {
  assert_mutation_rejected_for(
    r#"
fn f() returns nothing
    var lex as lexicon of text to i64 = {"a": 1}
    var r as ref of lexicon of text to i64 = ref to lex
    loop over r with k and v
        lex = {"b": 2}
    end loop
end fn
"#,
    "lex",
  );
}

#[test]
fn rebinding_reference_during_its_traversal_is_rejected() {
  assert_mutation_rejected_for(
    r#"
fn f() returns nothing
    var lex as lexicon of text to i64 = {"a": 1}
    var other as lexicon of text to i64 = {"b": 2}
    var r as ref of lexicon of text to i64 = ref to lex
    loop over r with k and v
        r = ref to other
    end loop
end fn
"#,
    "r",
  );
}

#[test]
fn ref_call_that_mutates_traversed_lexicon_is_rejected() {
  let analyzer = analyze_code(
    r#"
fn bump(t as ref of lexicon of text to i64) returns nothing
    "b" in t = 2
end fn

fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    loop over t with k and v
        bump(ref to t)
    end loop
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "cannot call 'bump'"),
    "expected the interprocedural reference mutation diagnostic, got: {:?}",
    analyzer.get_errors()
  );
  assert!(
    has_error_containing(&analyzer, "traversal at line"),
    "diagnostic must name the active traversal, got: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn transitive_ref_forwarding_mutation_is_rejected() {
  let analyzer = analyze_code(
    r#"
fn leaf(t as ref of lexicon of text to i64) returns nothing
    "b" in t = 2
end fn

fn forward(t as ref of lexicon of text to i64) returns nothing
    leaf(t)
end fn

fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    loop over t with k and v
        forward(ref to t)
    end loop
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "cannot call 'forward'"),
    "transitive reference forwarding must be followed to the mutation: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn ref_call_that_only_reads_is_allowed() {
  let analyzer = analyze_code(
    r#"
fn count_entries(t as readonly ref of lexicon of text to i64) returns u64
    return t.elements
end fn

fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    var total as u64 = 0
    loop over t with k and v
        total = total + count_entries(ref to t)
    end loop
    write "{total}"
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "a read-only reference call that only reads the traversed lexicon is safe: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn by_value_call_mutating_its_copy_is_allowed() {
  let analyzer = analyze_code(
    r#"
fn bump_copy(copy t as lexicon of text to i64) returns nothing
    "b" in t = 2
end fn

fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    loop over t with k and v
        bump_copy(t)
    end loop
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "a by-value call receives an independent copy and cannot mutate the traversal: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn ref_call_on_a_different_lexicon_is_allowed() {
  let analyzer = analyze_code(
    r#"
fn bump(t as ref of lexicon of text to i64) returns nothing
    "b" in t = 2
end fn

fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    var other as lexicon of text to i64 = {}
    loop over t with k and v
        bump(ref to other)
    end loop
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "mutating a different lexicon through its own reference parameter is allowed: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn call_that_mutates_traversed_global_is_rejected() {
  let analyzer = analyze_code(
    r#"
var g as lexicon of text to i64 = {"a": 1}

fn mutate_global(n as i64) returns nothing
    "b" in g = n
end fn

fn f() returns nothing
    loop over g with k and v
        mutate_global(2)
    end loop
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "can mutate the traversed global lexicon 'g'"),
    "Q2 must reject a by-value call that reaches the traversed global: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn nested_call_that_mutates_traversed_global_is_rejected() {
  let analyzer = analyze_code(
    r#"
var g as lexicon of text to i64 = {"a": 1}

fn leaf() returns nothing
    "b" in g = 2
end fn

fn wrapper() returns nothing
    leaf()
end fn

fn f() returns nothing
    loop over g with k and v
        wrapper()
    end loop
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "cannot call 'wrapper'"),
    "Q2 must follow the reachable call graph to the global mutation: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn call_mutating_a_different_global_is_allowed() {
  let analyzer = analyze_code(
    r#"
var g as lexicon of text to i64 = {"a": 1}
var h as lexicon of text to i64 = {"x": 10}

fn bump_other() returns nothing
    "y" in h = 20
end fn

fn f() returns nothing
    loop over g with k and v
        bump_other()
    end loop
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "a global mutation on a different lexicon is allowed inside the traversal: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn recursive_ref_forwarding_with_mutation_is_rejected() {
  let analyzer = analyze_code(
    r#"
fn walk(t as ref of lexicon of text to i64, n as i64) returns nothing
    when n > 0
        walk(t, n - 1)
    end when
    "done" in t = n
end fn

fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    loop over t with k and v
        walk(ref to t, 2)
    end loop
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "cannot call 'walk'"),
    "a recursive reference-forwarding chain that reaches a mutation must be rejected: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn recursive_ref_forwarding_without_mutation_is_allowed() {
  let analyzer = analyze_code(
    r#"
fn walk(t as readonly ref of lexicon of text to i64, n as i64) returns u64
    when n > 0
        return walk(t, n - 1)
    end when
    return t.elements
end fn

fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    loop over t with k and v
        var n as u64 = walk(ref to t, 2)
        write "{n}"
    end loop
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "a recursive reference-forwarding chain with no mutation is safe: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn type_constructor_calls_inside_traversal_are_allowed() {
  let analyzer = analyze_code(
    r#"
type Point
    x as i64
end type

fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    loop over t with k and v
        var p as Point = Point(v)
        write "{p.x}"
    end loop
end fn
"#,
  );
  assert!(
    analyzer.is_valid(),
    "type constructors are not user calls with traversal effects: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn ref_call_on_an_array_containing_the_traversed_element_is_rejected() {
  let analyzer = analyze_code(
    r#"
fn touch(xs as ref of array of lexicon of text to i64) returns nothing
    "z" in xs[1] = 3
end fn

fn f() returns nothing
    var a as lexicon of text to i64 = {"x": 1}
    var b as lexicon of text to i64 = {"y": 2}
    var arr as array of lexicon of text to i64 = [a, b]
    loop over arr[1] with k and v
        touch(ref to arr)
    end loop
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert!(
    has_error_containing(&analyzer, "cannot call 'touch'"),
    "passing the containing array by reference can mutate the traversed element: {:?}",
    analyzer.get_errors()
  );
}

// ---------------------------------------------------------------------------
// Receiver-freeze checks for lexicon mutations (LDP-0005 §2.2.1, criteria 9
// and 51).
// ---------------------------------------------------------------------------

fn assert_freeze_violation(code: &str, needles: &[&str]) {
  let analyzer = analyze_code(code);
  assert!(!analyzer.is_valid(), "program should be rejected");
  let errors = analyzer.get_errors();
  for needle in needles {
    assert!(
      errors.iter().any(|error| error.contains(needle)),
      "expected an error containing {needle:?}, got: {errors:?}"
    );
  }
}

fn assert_analysis_accepts(code: &str, why: &str) {
  let analyzer = analyze_code(code);
  assert!(
    analyzer.is_valid(),
    "{why}: unexpected errors: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn simple_receiver_freeze_rejects_global_reassignment_in_value_operand() {
  assert_freeze_violation(
    r#"
var lex as lexicon of text to i64 = {"a": 1}
var next_lex as lexicon of text to i64 = {"b": 2}

fn get_value_and_reassign_lex() returns i64
    lex = next_lex
    return 5
end fn

fn f() returns nothing
    "a" in lex = get_value_and_reassign_lex()
end fn
"#,
    &[
      "freeze violation",
      "cannot call 'get_value_and_reassign_lex'",
      "the receiver 'lex' is frozen",
      "lexicon assignment",
      "can replace the global 'lex'",
    ],
  );
}

#[test]
fn simple_receiver_freeze_rejects_global_reassignment_in_key_operand() {
  assert_freeze_violation(
    r#"
var lex as lexicon of text to i64 = {"a": 1}
var next_lex as lexicon of text to i64 = {"b": 2}

fn get_key_and_reassign_lex() returns text
    lex = next_lex
    return "a"
end fn

fn f() returns nothing
    get_key_and_reassign_lex() in lex = 5
end fn
"#,
    &[
      "freeze violation",
      "the receiver 'lex' is frozen",
      "can replace the global 'lex'",
    ],
  );
}

#[test]
fn removal_freeze_rejects_global_reassignment_in_key_operand() {
  assert_freeze_violation(
    r#"
var lex as lexicon of text to i64 = {"a": 1}
var next_lex as lexicon of text to i64 = {"b": 2}

fn get_key_and_reassign_lex() returns text
    lex = next_lex
    return "a"
end fn

fn f() returns nothing
    remove get_key_and_reassign_lex() from lex
end fn
"#,
    &[
      "freeze violation",
      "the receiver 'lex' is frozen",
      "lexicon removal",
    ],
  );
}

#[test]
fn compound_receiver_freeze_rejects_global_array_reassignment_in_value_operand() {
  assert_freeze_violation(
    r#"
var arr as array of lexicon of text to i64 = [{"color": 1}]
var next_arr as array of lexicon of text to i64 = [{"other": 2}]

fn get_value_and_reassign_arr() returns i64
    arr = next_arr
    return 5
end fn

fn f() returns nothing
    "color" in arr[1] = get_value_and_reassign_arr()
end fn
"#,
    &[
      "freeze violation",
      "the outer array 'arr' is frozen",
      "can replace the global 'arr'",
    ],
  );
}

#[test]
fn compound_receiver_freeze_rejects_array_grow_in_value_operand() {
  assert_freeze_violation(
    r#"
var arr as array of lexicon of text to i64 = [{"color": 1}]

fn grow_arr() returns i64
    grow arr by [{"other": 2}]
    return 5
end fn

fn f() returns nothing
    "color" in arr[1] = grow_arr()
end fn
"#,
    &[
      "freeze violation",
      "the outer array 'arr' is frozen",
      "can replace the global 'arr'",
    ],
  );
}

#[test]
fn compound_receiver_freeze_begins_before_index_evaluation() {
  assert_freeze_violation(
    r#"
var arr as array of lexicon of text to i64 = [{"color": 1}]
var next_arr as array of lexicon of text to i64 = [{"other": 2}]

fn get_index_and_reassign_arr() returns u64
    arr = next_arr
    return 1 as u64
end fn

fn f() returns nothing
    "color" in arr[get_index_and_reassign_arr()] = 5
end fn
"#,
    &[
      "freeze violation",
      "the outer array 'arr' is frozen",
      "can replace the global 'arr'",
    ],
  );
}

#[test]
fn compound_receiver_freeze_rejects_element_replacement() {
  assert_freeze_violation(
    r#"
var arr as array of lexicon of text to i64 = [{"color": 1}, {"x": 2}]
var repl as lexicon of text to i64 = {"other": 2}

fn replace_captured_element() returns i64
    arr[1] = repl
    return 5
end fn

fn f() returns nothing
    "color" in arr[1] = replace_captured_element()
end fn
"#,
    &[
      "freeze violation",
      "the captured element 'arr[1]' is frozen",
      "can replace the global 'arr'",
    ],
  );
}

#[test]
fn compound_receiver_element_freeze_rejects_unknown_index_replacement() {
  assert_freeze_violation(
    r#"
var arr as array of lexicon of text to i64 = [{"color": 1}, {"x": 2}]
var repl as lexicon of text to i64 = {"other": 2}

fn replace_first_element() returns i64
    arr[1] = repl
    return 5
end fn

fn f() returns nothing
    var i as u64 = 1
    "color" in arr[i] = replace_first_element()
end fn
"#,
    &[
      "freeze violation",
      "the captured element 'arr[i]' is frozen",
    ],
  );
}

#[test]
fn compound_receiver_element_replacement_at_a_different_constant_slot_is_allowed() {
  assert_analysis_accepts(
    r#"
var arr as array of lexicon of text to i64 = [{"color": 1}, {"x": 2}]
var repl as lexicon of text to i64 = {"other": 2}

fn replace_other_element() returns i64
    arr[2] = repl
    return 5
end fn

fn f() returns nothing
    "color" in arr[1] = replace_other_element()
end fn
"#,
    "replacing a provably different constant element slot is an ordinary operand side effect",
  );
}

#[test]
fn lexicon_content_mutation_during_operand_evaluation_is_allowed() {
  assert_analysis_accepts(
    r#"
fn bump(l as ref of lexicon of text to i64) returns i64
    "b" in l = 2
    return 5
end fn

fn f() returns nothing
    var lex as lexicon of text to i64 = {"a": 1}
    "a" in lex = bump(ref to lex)
end fn
"#,
    "mutating the receiver's contents does not replace the receiver object",
  );
}

#[test]
fn compound_receiver_element_content_mutation_during_operand_evaluation_is_allowed() {
  assert_analysis_accepts(
    r#"
fn bump(l as ref of lexicon of text to i64) returns i64
    "b" in l = 2
    return 5
end fn

fn f() returns nothing
    var arr as array of lexicon of text to i64 = [{"color": 1}]
    "color" in arr[1] = bump(ref to arr[1])
end fn
"#,
    "mutating the captured element's contents does not replace the element",
  );
}

#[test]
fn replacing_a_different_global_during_operand_evaluation_is_allowed() {
  assert_analysis_accepts(
    r#"
var lex as lexicon of text to i64 = {"a": 1}
var other as lexicon of text to i64 = {"x": 1}
var other_next as lexicon of text to i64 = {"y": 2}

fn replace_other() returns i64
    other = other_next
    return 5
end fn

fn f() returns nothing
    "a" in lex = replace_other()
end fn
"#,
    "a replacement write to an unrelated global does not touch the frozen receiver",
  );
}

#[test]
fn reads_and_membership_do_not_freeze_the_receiver() {
  assert_analysis_accepts(
    r#"
var lex as lexicon of text to i64 = {"a": 1}
var next_lex as lexicon of text to i64 = {"b": 2}

fn get_key_and_reassign_lex() returns text
    lex = next_lex
    return "a"
end fn

fn f() returns nothing
    var present as bool = get_key_and_reassign_lex() in lex exists
    var count as u64 = lex.elements
    write "{present} {count}"
end fn
"#,
    "reads and membership tests do not freeze the receiver (criterion 10)",
  );
}

#[test]
fn ref_parameter_receiver_freeze_rejects_a_same_typed_global_replacement() {
  assert_freeze_violation(
    r#"
var g as lexicon of text to i64 = {"x": 1}
var g_next as lexicon of text to i64 = {"y": 2}

fn replace_g() returns i64
    g = g_next
    return 5
end fn

fn f(lex as ref of lexicon of text to i64) returns nothing
    "a" in lex = replace_g()
end fn
"#,
    &[
      "freeze violation",
      "origin storage slot of receiver 'lex' is frozen",
      "can replace the global 'g'",
    ],
  );
}

#[test]
fn ref_parameter_receiver_allows_a_differently_typed_global_replacement() {
  assert_analysis_accepts(
    r#"
var next as i64 = 0

fn next_id() returns i64
    next = next + 1
    return next
end fn

fn f(lex as ref of lexicon of text to i64) returns nothing
    "a" in lex = next_id()
end fn
"#,
    "a global of a different type cannot alias the reference-parameter receiver",
  );
}

// ---------------------------------------------------------------------------
// Cross-module analysis scope (LDP-0005 criterion 36): functions and globals
// in `use`d modules belong to the reachable call graph and global set.
// ---------------------------------------------------------------------------

/// Compile and run a temp-directory program with helper modules.
fn run_lale_with_modules(modules: &[(&str, &str)], main: &str) -> (String, String, bool) {
  let dir = tempfile::tempdir().expect("Failed to create temp dir");
  for (name, source) in modules {
    std::fs::write(dir.path().join(name), source).expect("Failed to write module file");
  }
  let main_path = dir.path().join("main.lale");
  std::fs::write(&main_path, main).expect("Failed to write main.lale");
  let output = Command::new(env!("CARGO_BIN_EXE_lale"))
    .args(["run", main_path.to_str().expect("main path is UTF-8")])
    .output()
    .expect("Failed to run lale");
  (
    String::from_utf8_lossy(&output.stdout).to_string(),
    String::from_utf8_lossy(&output.stderr).to_string(),
    output.status.success(),
  )
}

#[test]
fn cross_module_traversal_rejects_imported_global_mutation() {
  let (_stdout, stderr, ok) = run_lale_with_modules(
    &[(
      "helper.lale",
      r#"
export var g as lexicon of text to i64 = {"a": 1}

export fn mutate_g() returns nothing
    "b" in g = 2
end fn
"#,
    )],
    r#"
use g, mutate_g from local.helper

fn f() returns nothing
    loop over g with k and v
        mutate_g()
    end loop
end fn

f()
"#,
  );
  assert!(!ok, "cross-module global mutation must be rejected");
  assert!(
    stderr.contains("can mutate the traversed global lexicon 'g'"),
    "criterion 36: an imported function's global effect must be in the summary, got: {stderr}"
  );
}

#[test]
fn cross_module_receiver_freeze_rejects_imported_global_replacement() {
  let (_stdout, stderr, ok) = run_lale_with_modules(
    &[(
      "helper.lale",
      r#"
export var g as lexicon of text to i64 = {"a": 1}
var next_g as lexicon of text to i64 = {"b": 2}

export fn replace_g() returns i64
    g = next_g
    return 5
end fn
"#,
    )],
    r#"
use g, replace_g from local.helper

fn f() returns nothing
    "a" in g = replace_g()
end fn

f()
"#,
  );
  assert!(
    !ok,
    "cross-module replacement of a frozen receiver must be rejected"
  );
  assert!(
    stderr.contains("freeze violation"),
    "expected a receiver-freeze diagnostic, got: {stderr}"
  );
  assert!(
    stderr.contains("the receiver 'g' is frozen"),
    "diagnostic must name the frozen receiver, got: {stderr}"
  );
}

#[test]
fn cross_module_module_qualified_traversal_rejects_global_mutation() {
  let (_stdout, stderr, ok) = run_lale_with_modules(
    &[(
      "helper.lale",
      r#"
export var g as lexicon of text to i64 = {"a": 1}

export fn mutate_g() returns nothing
    "b" in g = 2
end fn
"#,
    )],
    r#"
use all from local.helper

fn f() returns nothing
    loop over helper.g with k and v
        helper.mutate_g()
    end loop
end fn

f()
"#,
  );
  assert!(!ok, "module-qualified traversal mutation must be rejected");
  assert!(
    stderr.contains("can mutate the traversed global lexicon 'g'"),
    "module-qualified reference must map to the defining module's global, got: {stderr}"
  );
}

#[test]
fn cross_module_module_qualified_receiver_freeze_rejects_global_replacement() {
  let (_stdout, stderr, ok) = run_lale_with_modules(
    &[(
      "helper.lale",
      r#"
export var g as lexicon of text to i64 = {"a": 1}
var next_g as lexicon of text to i64 = {"b": 2}

export fn replace_g() returns i64
    g = next_g
    return 5
end fn
"#,
    )],
    r#"
use all from local.helper

fn f() returns nothing
    "a" in helper.g = helper.replace_g()
end fn

f()
"#,
  );
  assert!(
    !ok,
    "module-qualified frozen receiver replacement must be rejected"
  );
  assert!(
    stderr.contains("freeze violation"),
    "expected a receiver-freeze diagnostic, got: {stderr}"
  );
  assert!(
    stderr.contains("the receiver 'helper.g' is frozen"),
    "diagnostic must keep the source spelling of the receiver, got: {stderr}"
  );
}

// ==================== DEFINITE INITIALIZATION (criterion 30) ====================

#[test]
fn empty_literal_followed_by_nonempty_assignment_restores_the_proof() {
  assert_analysis_accepts(
    r#"
fn f() returns nothing
    var t as lexicon of text to i64 = {}
    t = {"a": 1}
    loop over t with k and v
        write "{k}:{v}"
    end loop
    write "{k}"
end fn
"#,
    "a non-empty assignment re-establishes the non-emptiness proof",
  );
}

#[test]
fn copy_of_a_proven_nonempty_lexicon_is_proven_nonempty() {
  assert_analysis_accepts(
    r#"
fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    var u as lexicon of text to i64 = t
    loop over u with k and v
        write "{k}:{v}"
    end loop
    write "{k}"
end fn
"#,
    "a copy of a proven-nonempty lexicon is itself proven non-empty",
  );
}

#[test]
fn intervening_insertion_conservatively_removes_the_proof() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    "b" in t = 2
    loop over t with k and v
        write "{k}:{v}"
    end loop
    write "{k}"
end fn
"#,
  );
  assert!(!analyzer.is_valid(), "program should be rejected");
  assert!(
    has_error_containing(&analyzer, "not definitely assigned"),
    "any mutation conservatively removes the proof, got: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn intervening_reassignment_to_empty_removes_the_proof() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    t = {}
    loop over t with k and v
        write "{k}:{v}"
    end loop
    write "{k}"
end fn
"#,
  );
  assert!(!analyzer.is_valid(), "program should be rejected");
  assert!(
    has_error_containing(&analyzer, "not definitely assigned"),
    "reassigning an empty literal removes the proof, got: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn intervening_read_only_ref_call_conservatively_removes_the_proof() {
  let analyzer = analyze_code(
    r#"
fn count(t as readonly ref of lexicon of text to i64) returns u64
    return t.elements
end fn

fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    var n as u64 = count(ref to t)
    loop over t with k and v
        write "{k}:{v}"
    end loop
    write "{k}"
    write "{n}"
end fn
"#,
  );
  assert!(!analyzer.is_valid(), "program should be rejected");
  assert!(
    has_error_containing(&analyzer, "not definitely assigned"),
    "any call conservatively clears the proof, got: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn proof_from_one_branch_does_not_survive_the_construct() {
  let analyzer = analyze_code(
    r#"
fn f(cond as bool) returns nothing
    var t as lexicon of text to i64 = {}
    when cond
        t = {"a": 1}
    end when
    loop over t with k and v
        write "{k}:{v}"
    end loop
    write "{k}"
end fn
"#,
  );
  assert!(!analyzer.is_valid(), "program should be rejected");
  assert!(
    has_error_containing(&analyzer, "not definitely assigned"),
    "a proof established in only one branch cannot survive the join, got: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn proof_from_both_branches_survives_the_construct() {
  assert_analysis_accepts(
    r#"
fn f(cond as bool) returns nothing
    var t as lexicon of text to i64 = {}
    if cond
        t = {"a": 1}
    else
        t = {"b": 2}
    end if
    loop over t with k and v
        write "{k}:{v}"
    end loop
    write "{k}"
end fn
"#,
    "a proof established on every branch survives the join",
  );
}

#[test]
fn proof_from_a_loop_body_does_not_survive_the_loop() {
  let analyzer = analyze_code(
    r#"
fn f(n as i32) returns nothing
    var t as lexicon of text to i64 = {}
    loop var i as i32 from 1 to n
        t = {"a": 1}
    end loop
    loop over t with k and v
        write "{k}:{v}"
    end loop
    write "{k}"
end fn
"#,
  );
  assert!(!analyzer.is_valid(), "program should be rejected");
  assert!(
    has_error_containing(&analyzer, "not definitely assigned"),
    "a loop body may not execute, so its proof cannot survive the loop, got: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn global_lexicon_nonempty_initializer_is_not_a_post_loop_proof() {
  let analyzer = analyze_code(
    r#"
var g as lexicon of text to i64 = {"a": 1}

fn f() returns nothing
    loop over g with k and v
        write "{k}:{v}"
    end loop
    write "{k}"
end fn
"#,
  );
  assert!(!analyzer.is_valid(), "program should be rejected");
  assert!(
    has_error_containing(&analyzer, "not definitely assigned"),
    "a global's non-empty initializer is not a proof inside a function, got: {:?}",
    analyzer.get_errors()
  );
}

#[test]
fn global_lexicon_traversal_is_accepted_without_a_post_loop_use() {
  assert_analysis_accepts(
    r#"
var g as lexicon of text to i64 = {"a": 1}

fn f() returns nothing
    loop over g with k and v
        write "{k}:{v}"
    end loop
end fn
"#,
    "a global traversal is accepted when the loop variables are not used afterwards",
  );
}

#[test]
fn rvalue_traversal_receiver_is_treated_as_possibly_empty() {
  let analyzer = analyze_code(
    r#"
fn make() returns lexicon of text to i64
    return {"a": 1}
end fn

fn f() returns nothing
    loop over make() with k and v
        write "{k}:{v}"
    end loop
    write "{k}"
end fn
"#,
  );
  assert!(!analyzer.is_valid(), "program should be rejected");
  assert!(
    has_error_containing(&analyzer, "not definitely assigned"),
    "an rvalue receiver is conservatively possibly empty, got: {:?}",
    analyzer.get_errors()
  );
}

// ==================== DIAGNOSTIC SNAPSHOTS (criterion 34) ====================

fn assert_exact_error(
  analyzer: &OwnedAnalyzer,
  expected: &str,
  expected_line: usize,
  expected_col: usize,
) {
  let errors = analyzer.get_errors();
  assert!(
    errors.iter().any(|error| error.message == expected
      && error.location.line == expected_line
      && error.location.col == expected_col),
    "expected error at {expected_line}:{expected_col}: {expected:?}\ngot: {errors:?}"
  );
}

#[test]
fn traversal_violation_diagnostic_snapshot() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    loop over t with k and v
        "b" in t = 2
    end loop
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert_exact_error(
    &analyzer,
    "cannot mutate lexicon 't' while it is being traversed (traversal at line 4, column 9); \
     copy the lexicon, mutate the copy, and write it back after the loop (LDP-0005 §3.5, \
     criterion 31)",
    5,
    9,
  );
}

#[test]
fn traversal_call_violation_diagnostic_snapshot() {
  let analyzer = analyze_code(
    r#"
fn bump(t as ref of lexicon of text to i64) returns nothing
    "b" in t = 2
end fn

fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    loop over t with k and v
        bump(ref to t)
    end loop
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert_exact_error(
    &analyzer,
    "cannot call 'bump' while lexicon 't' is being traversed (traversal at line 8, column 9): \
     'bump' can mutate the traversed lexicon through reference parameter 't'; copy the lexicon, \
     mutate the copy, and write it back after the loop (LDP-0005 §3.5, criterion 31)",
    9,
    9,
  );
}

#[test]
fn traversal_container_stability_diagnostic_snapshot() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var a as lexicon of text to i64 = {"x": 1}
    var b as lexicon of text to i64 = {"y": 2}
    var arr as array of lexicon of text to i64 = [a, b]
    loop over arr[1] with k and v
        grow arr by [b]
    end loop
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert_exact_error(
    &analyzer,
    "cannot mutate lexicon 'arr' while it is being traversed (traversal at line 6, column 9); \
     copy the lexicon, mutate the copy, and write it back after the loop (LDP-0005 §3.5, \
     criterion 31)",
    7,
    14,
  );
}

#[test]
fn nested_lexicon_copy_out_guidance_snapshot() {
  let analyzer = analyze_code(
    r#"
fn f() returns nothing
    var outer as lexicon of text to lexicon of text to text = {}
    "j" in ("inner" in outer) = "v"
end fn
"#,
  );
  assert!(!analyzer.is_valid());
  assert_exact_error(
    &analyzer,
    "a lexicon read (`k in outer`) yields an optional value, not a mutable lvalue; \
     nested lexicon mutation uses copy-out, mutate, and write-back (LDP-0005 §6, \
     criterion 48)",
    4,
    5,
  );
}

/// A call to an imported function inside a traversal of a global lexicon is
/// rejected because its global effect cannot be proven safe (criterion 31).
#[test]
fn opaque_imported_call_in_global_traversal_is_rejected() {
  let analyzer = analyze_code(
    r#"
import fn signature external_touch() returns nothing

var lex as lexicon of text to i64 = {"a": 1}

fn f() returns nothing
    loop over lex with k and v
        external_touch()
        write k
    end loop
end fn
"#,
  );
  assert!(!analyzer.is_valid(), "opaque call must be rejected");
  assert!(has_error_containing(
    &analyzer,
    "reaches an imported function whose global effect cannot be proven safe"
  ));
}

/// The same opaque call cannot alias a local traversal receiver, so it is
/// allowed there.
#[test]
fn opaque_imported_call_in_local_traversal_is_allowed() {
  assert_analysis_accepts(
    r#"
import fn signature external_touch() returns nothing

fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    loop over t with k and v
        external_touch()
        write k
    end loop
end fn
"#,
    "an opaque call cannot alias a local traversal receiver",
  );
}

/// Mutually recursive reference forwarding still reaches the mutation through
/// the fixed-point summary (criterion 31).
#[test]
fn mutually_recursive_ref_forwarding_with_mutation_is_rejected() {
  let analyzer = analyze_code(
    r#"
fn ping(t as ref of lexicon of text to i64, n as i64) returns nothing
    when n > 0
        pong(t, n - 1)
    end when
end fn

fn pong(t as ref of lexicon of text to i64, n as i64) returns nothing
    when n > 0
        ping(t, n - 1)
    end when
    "deep" in t = 1
end fn

fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    loop over t with k and v
        ping(ref to t, 2)
        write k
    end loop
end fn
"#,
  );
  assert!(
    !analyzer.is_valid(),
    "mutual recursion mutation must be rejected"
  );
  assert!(has_error_containing(
    &analyzer,
    "can mutate the traversed lexicon through reference parameter"
  ));
}

/// A replacement write forwarded through a reference parameter is a
/// receiver-freeze violation at the call site (criterion 51).
#[test]
fn transitive_ref_forwarding_replacement_is_a_receiver_freeze_violation() {
  assert_freeze_violation(
    r#"
type Holder
    data as lexicon of text to i64
end type

fn replace_data(h as ref of Holder) returns nothing
    value at h = Holder({"z": 9})
end fn

fn forward_replace(h as ref of Holder) returns nothing
    replace_data(h)
end fn

fn operand(h as ref of Holder) returns i64
    forward_replace(h)
    return 1
end fn

fn f(h as ref of Holder) returns nothing
    "k" in h.data = operand(h)
end fn
"#,
    &[
      "freeze violation",
      "can replace a value through reference parameter 'h'",
    ],
  );
}

// ---------------------------------------------------------------------------
// Reference-receiver origin-slot freeze (LDP-0005 rev 38, §2.2.1)
// ---------------------------------------------------------------------------

/// A reference receiver whose local subobject origin is known freezes that
/// origin storage slot from receiver evaluation through operation completion.
/// Replacing the containing struct during operand evaluation is rejected.
#[test]
fn reference_receiver_local_subobject_origin_freeze_rejects_replacement() {
  assert_freeze_violation(
    r#"
type Holder
    data as lexicon of text to i64
end type

fn replace_holder(h as ref of Holder) returns i64
    value at h = Holder({"z": 9})
    return 1
end fn

fn f() returns nothing
    var h as Holder = Holder({"a": 1})
    var r as ref of lexicon of text to i64 = ref to h.data
    "a" in r = replace_holder(ref to h)
end fn
"#,
    &[
      "freeze violation",
      "origin storage slot 'h.data' of receiver 'r' is frozen",
      "can replace a value through reference parameter 'h'",
    ],
  );
}

/// A reference receiver whose global origin is known freezes that slot while
/// the value operand is evaluated; a call that replaces the global is rejected.
#[test]
fn reference_receiver_global_origin_freeze_rejects_value_operand_replacement() {
  assert_freeze_violation(
    r#"
var g as lexicon of text to i64 = {"a": 1}
var g_next as lexicon of text to i64 = {"b": 2}

fn replace_g() returns i64
    g = g_next
    return 5
end fn

fn f() returns nothing
    var r as ref of lexicon of text to i64 = ref to g
    "a" in r = replace_g()
end fn
"#,
    &[
      "freeze violation",
      "origin storage slot 'g' of receiver 'r' is frozen",
      "can replace the global 'g'",
    ],
  );
}

/// The same origin-slot freeze applies while the key operand is evaluated.
#[test]
fn reference_receiver_global_origin_freeze_rejects_key_operand_replacement() {
  assert_freeze_violation(
    r#"
var g as lexicon of text to i64 = {"a": 1}
var g_next as lexicon of text to i64 = {"b": 2}

fn key_and_replace_g() returns text
    g = g_next
    return "a"
end fn

fn f() returns nothing
    var r as ref of lexicon of text to i64 = ref to g
    key_and_replace_g() in r = 5
end fn
"#,
    &[
      "freeze violation",
      "origin storage slot 'g' of receiver 'r' is frozen",
      "can replace the global 'g'",
    ],
  );
}

/// A reference receiver whose global subobject origin is known freezes the
/// field slot: replacing that field during operand evaluation is rejected.
#[test]
fn reference_receiver_global_subobject_origin_freeze_rejects_replacement() {
  assert_freeze_violation(
    r#"
type Holder
    data as lexicon of text to i64
end type

var h as Holder = Holder({"a": 1})
var next_lex as lexicon of text to i64 = {"b": 2}

fn replace_field() returns i64
    h.data = next_lex
    return 5
end fn

fn f() returns nothing
    var r as ref of lexicon of text to i64 = ref to h.data
    "a" in r = replace_field()
end fn
"#,
    &[
      "freeze violation",
      "origin storage slot 'h.data' of receiver 'r' is frozen",
      "can replace the global 'h'",
    ],
  );
}

/// The origin-slot freeze is operation-scoped: reassigning the origin before
/// or after the mutation is allowed (it does not set the function-scoped
/// `taken` mark).
#[test]
fn reference_receiver_origin_reassignment_before_and_after_is_allowed() {
  assert_analysis_accepts(
    r#"
var g as lexicon of text to i64 = {"a": 1}
var next_lex as lexicon of text to i64 = {"b": 2}

fn f() returns nothing
    var r as ref of lexicon of text to i64 = ref to g
    g = next_lex
    "a" in r = 1
    g = next_lex
end fn
"#,
    "reassigning the origin outside operand evaluation is allowed",
  );
  assert_analysis_accepts(
    r#"
fn f() returns nothing
    var lex as lexicon of text to i64 = {"a": 1}
    var next_lex as lexicon of text to i64 = {"b": 2}
    var r as ref of lexicon of text to i64 = ref to lex
    lex = next_lex
    "a" in r = 1
    lex = next_lex
end fn
"#,
    "a local origin may be reassigned before and after the operation",
  );
}

/// Content mutation through a reference parameter during operand evaluation is
/// a permitted side effect: it changes entries, not the origin storage slot.
#[test]
fn reference_receiver_content_mutation_during_operand_is_allowed() {
  assert_analysis_accepts(
    r#"
fn bump(l as ref of lexicon of text to i64) returns i64
    "b" in l = 2
    return 5
end fn

fn f() returns nothing
    var lex as lexicon of text to i64 = {"a": 1}
    var r as ref of lexicon of text to i64 = ref to lex
    "a" in r = bump(ref to lex)
end fn
"#,
    "mutating the origin's contents does not replace the origin storage slot",
  );
}

/// Replacing an unrelated global during operand evaluation does not touch the
/// frozen origin slot.
#[test]
fn reference_receiver_unrelated_global_replacement_is_allowed() {
  assert_analysis_accepts(
    r#"
var lex as lexicon of text to i64 = {"a": 1}
var other as lexicon of text to i64 = {"x": 1}
var other_next as lexicon of text to i64 = {"y": 2}

fn replace_other() returns i64
    other = other_next
    return 5
end fn

fn f() returns nothing
    var r as ref of lexicon of text to i64 = ref to lex
    "a" in r = replace_other()
end fn
"#,
    "a replacement write to an unrelated global leaves the frozen origin untouched",
  );
}

/// Reads and membership through a reference receiver do not freeze its origin
/// slot: replacing the origin during the key operand is allowed.
#[test]
fn reference_receiver_reads_do_not_freeze_the_origin() {
  assert_analysis_accepts(
    r#"
var g as lexicon of text to i64 = {"a": 1}
var g_next as lexicon of text to i64 = {"b": 2}

fn key_and_replace_g() returns text
    g = g_next
    return "a"
end fn

fn f() returns nothing
    var r as ref of lexicon of text to i64 = ref to g
    var present as bool = key_and_replace_g() in r exists
    var count as u64 = r.elements
    write "{present} {count}"
end fn
"#,
    "reads and membership through a reference receiver do not freeze the origin",
  );
}
