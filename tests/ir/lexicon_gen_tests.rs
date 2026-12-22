//! IR-generation tests for `lexicon` lowering (LDP-0005, Phase 6).
//!
//! These compile Lale source to IR and assert that the lexicon operations lower
//! to the LDP-0005 instruction family, that module-level lexicons are built at
//! runtime rather than folded into static data, and that traversal loops lower
//! to the slot-scan structure.

use lale::ast::builder::build_program;
use lale::ir::print_module;
use lale::ir_gen::IrGenerator;
use lale::semantic_analysis::{AnalyzerResults, analyze_ast};
use lale::{LaleParser, Rule};
use pest::Parser;

/// Compile Lale source and return the generated IR module.
fn generate_ir_for_source(source: &str) -> Result<lale::ir::Module, String> {
  let pairs = LaleParser::parse(Rule::program, source).map_err(|e| format!("Parse error: {e}"))?;
  let program = build_program(pairs, "test.lale").map_err(|e| format!("Build error: {e}"))?;
  let analyzer = analyze_ast(&program);
  if !analyzer.is_valid() {
    let errors: Vec<_> = analyzer
      .get_errors()
      .iter()
      .map(|e| e.message.clone())
      .collect();
    return Err(format!("Semantic errors: {}", errors.join("; ")));
  }
  // The normal pipeline loads builtins.lale into the module before generating
  // user code; the `text` struct layout is needed by lexicon literal code.
  let mut module = lale::ir::Module::new("test");
  IrGenerator::load_builtins_into_module(&mut module, true)
    .map_err(|e| format!("Builtins error: {e}"))?;
  let ir_gen = IrGenerator::with_module_and_stdlib(module, "main", lale::config::StdlibLevel::None);
  ir_gen
    .try_generate_owned(&program, &analyzer, true)
    .map_err(|e| format!("IR generation error: {e}"))
}

fn compile_ok(source: &str) -> String {
  let module = generate_ir_for_source(source).expect("source must compile to IR");
  print_module(&module)
}

#[test]
fn lexicon_literal_lowers_to_lexinit_and_lexset_with_fail_cleanup() {
  let ir = compile_ok(
    r#"
fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1, "b": 2}
    write "{t.elements}"
end fn
"#,
  );
  assert!(ir.contains("= lexinit"), "missing lexinit:\n{ir}");
  assert!(ir.contains("= lexset"), "missing lexset:\n{ir}");
  assert!(
    ir.contains("lexicon<%text, i64>"),
    "missing lexicon type spelling:\n{ir}"
  );
  assert!(
    ir.contains("lexicon.literal.fail"),
    "literal construction must have a fail path that destroys the partial lexicon:\n{ir}"
  );
  assert!(
    ir.contains("failunless"),
    "literal construction failure must abort with a diagnostic:\n{ir}"
  );
}

#[test]
fn lexicon_reads_membership_and_elements_lower_to_instructions() {
  let ir = compile_ok(
    r#"
fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    var v as i64? = "a" in t
    var e as bool = "a" in t exists
    var n as u64 = t.elements
    write "{n}"
    write e
    when v has value
        write "{value of v}"
    end when
end fn
"#,
  );
  assert!(ir.contains("= lexget"), "missing lexget:\n{ir}");
  assert!(ir.contains("= lexexists"), "missing lexexists:\n{ir}");
  assert!(ir.contains("= lexelements"), "missing lexelements:\n{ir}");
}

#[test]
fn lexicon_mutation_lowers_to_lexset_and_lexremove() {
  let ir = compile_ok(
    r#"
fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    "b" in t = 2
    remove "a" from t
    write "{t.elements}"
end fn
"#,
  );
  assert!(ir.contains("= lexset"), "missing lexset:\n{ir}");
  assert!(ir.contains("= lexremove"), "missing lexremove:\n{ir}");
}

#[test]
fn ref_parameter_mutation_uses_the_alias_without_copying() {
  let ir = compile_ok(
    r#"
fn bump(t as ref of lexicon of text to i64) returns nothing
    "b" in t = 2
end fn

fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    bump(ref to t)
    write "{t.elements}"
end fn
"#,
  );
  // `bump` receives the caller's descriptor directly: the mutation is a
  // `lexset` on the reference value, and no `lexcopy` is performed for the
  // reference argument at the call site.
  let bump_start = ir.find("func @bump").expect("bump function present");
  let bump_end = ir[bump_start..]
    .find("\n}\n")
    .map(|offset| bump_start + offset)
    .unwrap_or(ir.len());
  let bump_body = &ir[bump_start..bump_end];
  assert!(
    bump_body.contains("= lexset"),
    "ref-parameter mutation must lower to lexset:\n{bump_body}"
  );
  assert!(
    !bump_body.contains("lexcopy"),
    "ref-parameter mutation must not copy the descriptor:\n{bump_body}"
  );
}

#[test]
fn read_snapshot_registers_and_releases_failure_cleanup() {
  let ir = compile_ok(
    r#"
fn key() returns text
    return "a"
end fn

fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    var v as i64? = key() in t
    when v has value
        write "{value of v}"
    end when
end fn
"#,
  );
  let f_start = ir.find("func @f").expect("f function present");
  let f_end = ir[f_start..]
    .find("\n}\n")
    .map(|offset| f_start + offset)
    .unwrap_or(ir.len());
  let body = &ir[f_start..f_end];
  let copy = body
    .find("= lexcopy")
    .expect("the call-containing key read lowers to a snapshot lexcopy");
  let after_copy = &body[copy..];
  let register_offset = after_copy
    .find("cleanupregister")
    .expect("the snapshot must be registered for failure-path cleanup");
  let release_offset = after_copy
    .find("cleanuprelease")
    .expect("the snapshot cleanup must be released on the normal path");
  assert!(
    register_offset < release_offset,
    "expected cleanupregister before cleanuprelease after lexcopy in:\n{body}"
  );
}

#[test]
fn lexicon_equality_lowers_to_lexequal() {
  let ir = compile_ok(
    r#"
fn f() returns nothing
    var a as lexicon of text to i64 = {"x": 1}
    var b as lexicon of text to i64 = {"x": 1}
    var same as bool = a == b
    write same
end fn
"#,
  );
  assert!(ir.contains("= lexequal"), "missing lexequal:\n{ir}");
}

#[test]
fn lexicon_traversal_lowers_to_slot_scan_with_exit_and_rewind() {
  let ir = compile_ok(
    r#"
fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1, "b": 2}
    var again as bool = true
    loop over t with k and v
        write "{k}={v}"
        when k == "b" and again
            again = false
            rewind
        end when
        when k == "z"
            exit loop
        end when
    end loop
end fn
"#,
  );
  assert!(ir.contains("= lexslots"), "missing lexslots:\n{ir}");
  assert!(ir.contains("= lexentryat"), "missing lexentryat:\n{ir}");
  assert!(
    ir.contains("lexloop.header"),
    "traversal must lower to a slot-scan loop:\n{ir}"
  );
}

#[test]
fn module_level_lexicon_is_built_at_runtime_without_static_initializer() {
  let source = r#"
var g as lexicon of text to i64 = {"a": 1}

write "{g.elements}"
"#;
  let pairs = LaleParser::parse(Rule::program, source).expect("parse");
  let program = build_program(pairs, "test.lale").expect("build");
  let analyzer = analyze_ast(&program);
  assert!(analyzer.is_valid(), "{:?}", analyzer.get_errors());
  let mut module = lale::ir::Module::new("test");
  IrGenerator::load_builtins_into_module(&mut module, true).expect("builtins");
  let module = IrGenerator::with_module_and_stdlib(module, "main", lale::config::StdlibLevel::None)
    .try_generate_owned(&program, &analyzer, true)
    .expect("IR generation");
  let global = module.global_by_name("g").expect("global g present");
  assert!(
    global.initializer.is_none(),
    "a lexicon global must not be folded into a static initializer"
  );
  let ir = print_module(&module);
  assert!(ir.contains("= lexinit"), "missing runtime lexinit:\n{ir}");
  assert!(ir.contains("= lexset"), "missing runtime lexset:\n{ir}");
}
