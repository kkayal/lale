//! IR coverage for general reference types and lexicon reference receivers
//! (LDP-0013 §3.1.4, LDP-0005 §4.4).
//!
//! Verifies the `ref<T>` type spelling, print/parse round-trips (including
//! `ref<lexicon<...>>`), lowering of reference-typed parameters, that mutation
//! through a lexicon reference does not copy the descriptor, and that a
//! reference-receiver read with a call in the key snapshots with `lexcopy`.

use lale::ast::builder::build_program;
use lale::ir::print_module;
use lale::ir::{BasicBlock, BlockId, Instruction, IrType, Linkage, Module, parse_module};
use lale::ir_gen::IrGenerator;
use lale::semantic_analysis::{AnalyzerResults, analyze_ast};
use lale::{LaleParser, Rule};
use pest::Parser;

/// Compile Lale source to an IR module, loading builtins for `text`.
fn generate_ir_for_source(source: &str) -> Result<Module, String> {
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

fn module_with_reference_param(reference_ty: IrType) -> Module {
  let mut m = Module::new_empty("reference_ir");
  let fid = m.add_function("f", IrType::Void, Linkage::Export);
  let func = m.function_mut(fid).expect("function exists");
  func.add_param("r", reference_ty, None);
  let entry = BlockId::new(0);
  let mut block = BasicBlock::new(entry, "entry");
  block.instructions = vec![Instruction::RetVoid];
  func.blocks = vec![block];
  func.entry_block = entry;
  m
}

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

#[test]
fn reference_types_print_parse_and_are_one_word() {
  for (target, expected) in [
    (IrType::I32, "ref<i32>"),
    (IrType::struct_ref("Point"), "ref<%Point>"),
    (IrType::optional(IrType::I32), "ref<i32?>"),
    (IrType::array(IrType::I32, 4), "ref<[4 x i32]>"),
    (IrType::dynamic_array(IrType::I32, 1), "ref<array<i32>>"),
    (IrType::dynamic_array(IrType::I32, 2), "ref<2D array<i32>>"),
    (
      IrType::text_lexicon(IrType::I64),
      "ref<lexicon<%text, i64>>",
    ),
    (
      IrType::text_lexicon(IrType::optional(IrType::struct_ref("text"))),
      "ref<lexicon<%text, %text?>>",
    ),
  ] {
    let reference_ty = IrType::reference(target.clone());
    assert_eq!(reference_ty.to_string(), expected);
    assert_eq!(reference_ty.size_bytes(), Some(8));
    assert_eq!(reference_ty.bit_size(), Some(64));

    let module = module_with_reference_param(reference_ty.clone());
    let text = print_module(&module);
    assert!(
      text.contains(&format!("r: {expected}")),
      "parameter must print as `{expected}`:\n{text}"
    );
    let parsed = parse_module(&text).expect("parse printed reference module");
    assert_eq!(print_module(&parsed), text);
    let parsed_func = parsed.functions.first().expect("function");
    assert_eq!(parsed_func.params[0].ty, reference_ty);
  }
}

#[test]
fn compiled_reference_types_round_trip_through_ir_text() {
  let ir = compile_ok(
    r#"
type Pair
    x as i32
    y as i32
end type

fn read_pair(p as ref of Pair) returns i32
    return p.x
end fn

fn count(l as readonly ref of lexicon of text to i64) returns u64
    return l.elements
end fn

fn f() returns nothing
    var p as Pair = Pair(1, 2)
    var x as i32 = read_pair(ref to p)
    var lex as lexicon of text to i64 = {"a": 1}
    var n as u64 = count(ref to lex)
    write "{x} {n}"
end fn
"#,
  );
  assert!(ir.contains("ref<%Pair>"), "missing ref<%Pair>:\n{ir}");
  assert!(
    ir.contains("ref<lexicon<%text, i64>>"),
    "missing ref<lexicon<...>>:\n{ir}"
  );
  let parsed = parse_module(&ir).expect("parse printed reference IR");
  assert_eq!(print_module(&parsed), ir);
}

#[test]
fn ref_lexicon_receiver_mutation_lowers_without_lexcopy() {
  let ir = compile_ok(
    r#"
fn bump(t as ref of lexicon of text to i64) returns nothing
    "b" in t = 2
end fn

fn count(t as readonly ref of lexicon of text to i64) returns u64
    return t.elements
end fn

fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    var r as ref of lexicon of text to i64 = ref to t
    bump(r)
    write "{count(r)}"
end fn
"#,
  );
  let bump = function_ir(&ir, "bump");
  assert!(
    bump.contains("= lexset"),
    "ref-receiver mutation must lower to lexset:\n{bump}"
  );
  let count = function_ir(&ir, "count");
  assert!(
    count.contains("= lexelements"),
    "ref-receiver `.elements` must lower to lexelements:\n{count}"
  );
  assert!(
    !ir.contains("lexcopy"),
    "a reference receiver must not copy the descriptor:\n{ir}"
  );
  assert!(
    ir.contains("ref<lexicon<%text, i64>>"),
    "reference parameter type must be printed:\n{ir}"
  );
}

#[test]
fn ref_receiver_read_with_key_call_snapshots_with_lexcopy() {
  let ir = compile_ok(
    r#"
fn key() returns text
    return "a"
end fn

fn f() returns nothing
    var t as lexicon of text to i64 = {"a": 1}
    var r as ref of lexicon of text to i64 = ref to t
    var v as i64? = key() in r
    when v has value
        write "{value of v}"
    end when
end fn
"#,
  );
  let body = function_ir(&ir, "f");
  let copy = body
    .find("= lexcopy")
    .unwrap_or_else(|| panic!("reference-receiver read must snapshot with lexcopy:\n{body}"));
  let after_copy = &body[copy..];
  let key_call = after_copy
    .find("call @key()")
    .unwrap_or_else(|| panic!("key call must remain in the body:\n{body}"));
  let register = after_copy
    .find("cleanupregister")
    .unwrap_or_else(|| panic!("snapshot must be registered for cleanup:\n{body}"));
  let release = after_copy
    .find("cleanuprelease")
    .unwrap_or_else(|| panic!("snapshot cleanup must be released:\n{body}"));
  assert!(
    register < key_call,
    "expected the snapshot to be registered before the key call:\n{body}"
  );
  assert!(
    key_call < release,
    "expected the snapshot cleanup release after the key call:\n{body}"
  );
}
