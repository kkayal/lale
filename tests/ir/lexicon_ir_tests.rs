//! IR contract tests for the `lexicon` type (LDP-0005 §3.7, §4).
//!
//! Verifies the `IrType::Lexicon` spelling, print/parse round-trip, and the
//! 56-byte descriptor size/alignment on the 64-bit host model.

use lale::ir::verifier::Verifier;
use lale::ir::{
  BasicBlock, BlockId, Instruction, IrBuilder, IrType, Linkage, Module, StructDef, ValueId,
  parse_module, print_module,
};

fn lexicon_module_with_key(key: IrType, value_type: IrType) -> Module {
  let mut m = Module::new_empty("lexicon_ir");
  let fid = m.add_function("f", IrType::Void, Linkage::Export);
  let func = m.function_mut(fid).expect("function exists");
  func.add_param("table", IrType::lexicon(key, value_type), None);
  let entry = BlockId::new(0);
  let mut block = BasicBlock::new(entry, "entry");
  block.instructions = vec![Instruction::RetVoid];
  func.blocks = vec![block];
  func.entry_block = entry;
  m
}

fn lexicon_module(value_type: IrType) -> Module {
  lexicon_module_with_key(IrType::struct_ref("text"), value_type)
}

#[test]
fn lexicon_type_prints_and_parses_back() {
  let m = lexicon_module(IrType::struct_ref("text"));
  let text = print_module(&m);
  assert!(
    text.contains("lexicon<%text, %text>"),
    "IR type spelling must be `lexicon<key, value>`:\n{text}"
  );
  let parsed = parse_module(&text).expect("parse printed lexicon module");
  assert_eq!(print_module(&parsed), text);

  let parsed_func = parsed.functions.first().expect("function");
  assert_eq!(
    parsed_func.params[0].ty,
    IrType::text_lexicon(IrType::struct_ref("text"))
  );
}

#[test]
fn lexicon_explicit_key_type_round_trips() {
  let m = lexicon_module_with_key(IrType::U8, IrType::I64);
  let text = print_module(&m);
  assert!(
    text.contains("lexicon<u8, i64>"),
    "the key type must be part of the IR spelling:\n{text}"
  );
  let parsed = parse_module(&text).expect("parse explicit-key lexicon module");
  assert_eq!(
    parsed.functions.first().expect("function").params[0].ty,
    IrType::lexicon(IrType::U8, IrType::I64)
  );
}

#[test]
fn optional_lexicon_value_type_round_trips() {
  let value = IrType::optional(IrType::struct_ref("text"));
  let m = lexicon_module(value.clone());
  let text = print_module(&m);
  assert!(
    text.contains("lexicon<%text, %text?>"),
    "optional value type must stay inside the lexicon type:\n{text}"
  );
  let parsed = parse_module(&text).expect("parse printed lexicon module");
  assert_eq!(print_module(&parsed), text);
  let parsed_func = parsed.functions.first().expect("function");
  assert_eq!(parsed_func.params[0].ty, IrType::text_lexicon(value));
}

#[test]
fn lexicon_type_display_and_sizes() {
  let ty = IrType::text_lexicon(IrType::struct_ref("text"));
  assert_eq!(ty.to_string(), "lexicon<%text, %text>");
  assert_eq!(ty.size_bytes(), Some(56));
  assert_eq!(ty.bit_size(), None);

  let mut m = Module::new_empty("layout");
  let fid = m.add_function("f", IrType::Void, Linkage::Export);
  let func = m.function_mut(fid).expect("function");
  func.add_param("table", ty.clone(), None);
  assert_eq!(m.type_size(&ty), Some(56));
  assert_eq!(m.type_align(&ty), Some(8));

  let optional = IrType::optional(ty);
  assert_eq!(optional.to_string(), "lexicon<%text, %text>?");
  assert_eq!(m.type_size(&optional), Some(64));
}

#[test]
fn lexicon_instruction_family_round_trips() {
  let mut m = Module::new_empty("lexicon_ops");
  let fid = m.add_function("f", IrType::Void, Linkage::Export);
  let func = m.function_mut(fid).expect("function exists");
  let text_ty = IrType::struct_ref("text");
  let entry = BlockId::new(0);
  let mut block = BasicBlock::new(entry, "entry");
  block.instructions = vec![
    Instruction::LexiconInit {
      dst: ValueId::new(0),
    },
    Instruction::LexiconGet {
      dst: ValueId::new(1),
      container: ValueId::new(2),
      key: ValueId::new(3),
      value_ty: text_ty.clone(),
    },
    Instruction::LexiconExists {
      dst: ValueId::new(4),
      container: ValueId::new(2),
      key: ValueId::new(3),
      value_ty: text_ty.clone(),
    },
    Instruction::LexiconSet {
      dst: ValueId::new(5),
      container: ValueId::new(2),
      key: ValueId::new(3),
      value: ValueId::new(1),
      value_ty: text_ty.clone(),
    },
    Instruction::LexiconRemove {
      dst: ValueId::new(6),
      container: ValueId::new(2),
      key: ValueId::new(3),
      value_ty: text_ty,
    },
    Instruction::LexiconElements {
      dst: ValueId::new(7),
      container: ValueId::new(2),
    },
    Instruction::LexiconSlotCount {
      dst: ValueId::new(8),
      container: ValueId::new(2),
    },
    Instruction::LexiconEntryAt {
      dst: ValueId::new(9),
      container: ValueId::new(2),
      slot: ValueId::new(10),
      value_ty: IrType::I64,
    },
    Instruction::LexiconCopy {
      dst: ValueId::new(11),
      container: ValueId::new(2),
      value_ty: IrType::I64,
    },
    Instruction::LexiconEqual {
      dst: ValueId::new(12),
      lhs: ValueId::new(2),
      rhs: ValueId::new(13),
      value_ty: IrType::I64,
    },
    Instruction::RetVoid,
  ];
  func.blocks = vec![block];
  func.entry_block = entry;

  let text = print_module(&m);
  for opcode in [
    "= lexinit",
    "= lexget",
    "= lexexists",
    "= lexset",
    "= lexremove",
    "= lexelements",
    "= lexslots",
    "= lexentryat",
    "= lexcopy",
    "= lexequal",
  ] {
    assert!(text.contains(opcode), "missing `{opcode}` in:\n{text}");
  }
  let parsed = parse_module(&text).expect("parse printed lexicon instruction module");
  assert_eq!(print_module(&parsed), text);
  assert_eq!(parsed.functions[0].blocks[0].instructions.len(), 11);
}

#[test]
fn nested_lexicon_value_type_round_trips() {
  let inner = IrType::text_lexicon(IrType::I64);
  let outer = IrType::text_lexicon(inner.clone());
  assert_eq!(outer.to_string(), "lexicon<%text, lexicon<%text, i64>>");
  let m = lexicon_module(inner);
  let text = print_module(&m);
  let parsed = parse_module(&text).expect("parse nested lexicon type");
  assert_eq!(print_module(&parsed), text);
  let parsed_func = parsed.functions.first().expect("function");
  assert_eq!(parsed_func.params[0].ty, outer);

  // A movement of the descriptor is a single `Move` (no copy instruction).
  let mut m = Module::new_empty("move");
  let fid = m.add_function("g", IrType::Void, Linkage::Export);
  let func = m.function_mut(fid).expect("function");
  let entry = BlockId::new(0);
  let mut block = BasicBlock::new(entry, "entry");
  block.instructions = vec![
    Instruction::Move {
      dst: ValueId::new(0),
      src: ValueId::new(1),
    },
    Instruction::RetVoid,
  ];
  func.blocks = vec![block];
  func.entry_block = entry;
  let text = print_module(&m);
  let parsed = parse_module(&text).expect("parse move");
  assert!(matches!(
    parsed.functions[0].blocks[0].instructions[0],
    Instruction::Move { .. }
  ));
}

fn valid_lexicon_builder_module() -> Module {
  let mut builder = IrBuilder::new("lexicon_verify");

  let mut text_def = StructDef::new("text");
  text_def.add_field("ptr", IrType::ptr(IrType::I8));
  text_def.add_field("bytes", IrType::U64);
  text_def.add_field("chars", IrType::U64);
  builder.module_mut().add_struct(text_def);

  builder.start_function("f", IrType::Void, Linkage::Export);

  let value_ty = IrType::I64;
  let slot = builder.alloca(IrType::text_lexicon(value_ty.clone()));
  let empty = builder.lexicon_init(value_ty.clone());
  builder.store(empty, slot);

  let key_ptr = builder.const_string_ptr("key");
  let key_len = builder.const_int(IrType::I64, 3);
  let key_chars = builder.const_int(IrType::I64, 3);
  let key = builder.build_text_value(key_ptr, key_len, key_chars);
  let value = builder.const_int(IrType::I64, 42);

  let _set = builder.lexicon_set(slot, key, value, value_ty.clone());
  let _exists = builder.lexicon_exists(slot, key, value_ty.clone());
  let _get = builder.lexicon_get(slot, key, value_ty.clone());
  let _elements = builder.lexicon_elements(slot);
  let _slots = builder.lexicon_slot_count(slot);
  let slot_index = builder.const_uint(IrType::U64, 0);
  let _entry = builder.lexicon_entry_at(slot, slot_index, value_ty.clone());

  let copy = builder.lexicon_copy(slot, value_ty.clone());
  let copy_slot = builder.alloca(IrType::text_lexicon(value_ty.clone()));
  builder.store(copy, copy_slot);
  let _equal = builder.lexicon_equal(slot, copy_slot, value_ty.clone());
  let _removed = builder.lexicon_remove(slot, key, value_ty.clone());

  builder.ret_void();
  builder.build()
}

fn module_with_params_and_instruction(params: &[(&str, IrType)], instr: Instruction) -> Module {
  let mut m = Module::new_empty("lexicon_bad");
  let fid = m.add_function("f", IrType::Void, Linkage::Export);
  let func = m.function_mut(fid).expect("function exists");
  for (name, ty) in params {
    func.add_param(*name, ty.clone(), None);
  }
  let entry = BlockId::new(0);
  let mut block = BasicBlock::new(entry, "entry");
  block.instructions = vec![instr, Instruction::RetVoid];
  func.blocks = vec![block];
  func.entry_block = entry;
  m
}

#[test]
fn verifier_accepts_valid_lexicon_ir() {
  let module = valid_lexicon_builder_module();
  Verifier::verify_module(&module).expect("valid lexicon IR must verify");

  let text = print_module(&module);
  let parsed = parse_module(&text).expect("parse printed lexicon module");
  Verifier::verify_module(&parsed).expect("parsed lexicon IR must verify");
}

#[test]
fn verifier_rejects_lexicon_undefined_operand() {
  let m = module_with_params_and_instruction(
    &[
      ("table", IrType::ptr(IrType::text_lexicon(IrType::I64))),
      ("key", IrType::struct_ref("text")),
    ],
    Instruction::LexiconGet {
      dst: ValueId::new(2),
      container: ValueId::new(99),
      key: ValueId::new(1),
      value_ty: IrType::I64,
    },
  );
  let errors = Verifier::verify_module(&m).expect_err("undefined container must be rejected");
  assert!(
    errors
      .iter()
      .any(|e| e.message.contains("LexiconGet") && e.message.contains("container operand 99")),
    "errors: {errors:?}"
  );
}

#[test]
fn verifier_rejects_lexicon_wrong_container_type() {
  let m = module_with_params_and_instruction(
    &[
      ("not_a_table", IrType::I64),
      ("key", IrType::struct_ref("text")),
    ],
    Instruction::LexiconElements {
      dst: ValueId::new(2),
      container: ValueId::new(0),
    },
  );
  let errors = Verifier::verify_module(&m).expect_err("non-lexicon container must be rejected");
  assert!(
    errors.iter().any(|e| {
      e.message.contains("LexiconElements")
        && e.message.contains("container operand 0")
        && e.message.contains("lexicon")
    }),
    "errors: {errors:?}"
  );
}

#[test]
fn verifier_rejects_lexicon_wrong_key_type() {
  let m = module_with_params_and_instruction(
    &[
      ("table", IrType::ptr(IrType::text_lexicon(IrType::I64))),
      ("not_text", IrType::I64),
    ],
    Instruction::LexiconExists {
      dst: ValueId::new(2),
      container: ValueId::new(0),
      key: ValueId::new(1),
      value_ty: IrType::I64,
    },
  );
  let errors = Verifier::verify_module(&m).expect_err("non-text key must be rejected");
  assert!(
    errors
      .iter()
      .any(|e| e.message.contains("LexiconExists") && e.message.contains("key operand 1")),
    "errors: {errors:?}"
  );
}

#[test]
fn verifier_rejects_lexicon_value_type_mismatch() {
  let m = module_with_params_and_instruction(
    &[
      ("table", IrType::ptr(IrType::text_lexicon(IrType::I64))),
      ("key", IrType::struct_ref("text")),
    ],
    Instruction::LexiconGet {
      dst: ValueId::new(2),
      container: ValueId::new(0),
      key: ValueId::new(1),
      value_ty: IrType::F64,
    },
  );
  let errors = Verifier::verify_module(&m).expect_err("mismatched value type must be rejected");
  assert!(
    errors
      .iter()
      .any(|e| e.message.contains("LexiconGet") && e.message.contains("declared value type")),
    "errors: {errors:?}"
  );

  let m = module_with_params_and_instruction(
    &[
      ("table", IrType::ptr(IrType::text_lexicon(IrType::I64))),
      ("key", IrType::struct_ref("text")),
      ("value", IrType::F64),
    ],
    Instruction::LexiconSet {
      dst: ValueId::new(3),
      container: ValueId::new(0),
      key: ValueId::new(1),
      value: ValueId::new(2),
      value_ty: IrType::I64,
    },
  );
  let errors = Verifier::verify_module(&m).expect_err("mismatched set value must be rejected");
  assert!(
    errors
      .iter()
      .any(|e| e.message.contains("LexiconSet") && e.message.contains("value operand 2")),
    "errors: {errors:?}"
  );
}
