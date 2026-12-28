//! IR contract tests for typed function pointers (T-023): `IrType::Fn`,
//! `FnAddr`, `CallIndirect`, verification, and print/parse round-trip.

use lale::ir::verifier::Verifier;
use lale::ir::{
  BasicBlock, BlockId, FuncId, FuncRef, Instruction, IrType, Linkage, Module, ValueId,
  parse_module, print_module,
};

fn fn_ptr_ty() -> IrType {
  IrType::fn_type(vec![IrType::I32, IrType::I32], IrType::I32)
}

fn add_compare(module: &mut Module) -> FuncId {
  let id = module.add_function("compare", IrType::I32, Linkage::Internal);
  let func = module.function_mut(id).expect("function exists");
  let a = func.add_param("a", IrType::I32, None);
  let _b = func.add_param("b", IrType::I32, None);
  let entry = BlockId::new(0);
  let mut block = BasicBlock::new(entry, "entry");
  block.instructions = vec![Instruction::Ret { val: a }];
  func.blocks = vec![block];
  func.entry_block = entry;
  id
}

fn main_with_instructions(instructions: Vec<Instruction>) -> Module {
  let mut module = Module::new_empty("fnptr_ir");
  let main = module.add_function("main", IrType::Void, Linkage::Export);
  let func = module.function_mut(main).expect("main exists");
  let entry = BlockId::new(0);
  let mut block = BasicBlock::new(entry, "entry");
  block.instructions = instructions;
  func.blocks = vec![block];
  func.entry_block = entry;
  module
}

fn valid_call_module() -> Module {
  let mut module = Module::new_empty("fnptr_ir");
  let compare = add_compare(&mut module);
  let apply = module.add_function("apply", IrType::Void, Linkage::Internal);
  {
    let func = module.function_mut(apply).expect("apply exists");
    let _op = func.add_param("op", fn_ptr_ty(), None);
    let entry = BlockId::new(0);
    let mut block = BasicBlock::new(entry, "entry");
    block.instructions = vec![Instruction::RetVoid];
    func.blocks = vec![block];
    func.entry_block = entry;
  }
  let main = module.add_function("main", IrType::Void, Linkage::Export);
  let func = module.function_mut(main).expect("main exists");
  let entry = BlockId::new(0);
  let mut block = BasicBlock::new(entry, "entry");
  block.instructions = vec![
    Instruction::FnAddr {
      dst: ValueId::new(0),
      func: FuncRef::Id(compare),
    },
    Instruction::ConstInt {
      dst: ValueId::new(1),
      ty: IrType::I32,
      val: 1,
    },
    Instruction::ConstInt {
      dst: ValueId::new(2),
      ty: IrType::I32,
      val: 2,
    },
    Instruction::CallIndirect {
      dst: ValueId::new(3),
      func_ptr: ValueId::new(0),
      args: vec![ValueId::new(1), ValueId::new(2)],
      source_file: None,
      source_line: None,
      source_col: None,
    },
    Instruction::RetVoid,
  ];
  func.blocks = vec![block];
  func.entry_block = entry;
  module
}

#[test]
fn function_pointer_type_display_and_sizes() {
  let ty = fn_ptr_ty();
  assert_eq!(ty.to_string(), "fn<i32, i32> returns i32");
  assert!(ty.is_fn());
  assert!(!ty.is_ptr());
  assert_eq!(ty.bit_size(), Some(64));
  assert_eq!(ty.size_bytes(), Some(8));
  let module = Module::new_empty("layout");
  assert_eq!(module.type_size(&ty), Some(8));
  assert_eq!(module.type_align(&ty), Some(8));

  assert_eq!(
    IrType::fn_type(Vec::new(), IrType::Void).to_string(),
    "fn<> returns void"
  );
  assert_eq!(
    IrType::fn_type(vec![IrType::F64], IrType::struct_ref("text")).to_string(),
    "fn<f64> returns %text"
  );
}

#[test]
fn function_pointer_module_verifies_and_round_trips() {
  let module = valid_call_module();
  Verifier::verify_module(&module).expect("valid function pointer IR must verify");

  let text = print_module(&module);
  assert!(
    text.contains("fn<i32, i32> returns i32"),
    "function pointer type must be printed:\n{text}"
  );
  assert!(
    text.contains("= fnaddr @compare"),
    "FnAddr must be printed:\n{text}"
  );
  assert!(
    text.contains("= callindirect %0(%1, %2)"),
    "CallIndirect must be printed:\n{text}"
  );

  let parsed = parse_module(&text).expect("parse printed function pointer module");
  assert_eq!(print_module(&parsed), text);
  Verifier::verify_module(&parsed).expect("parsed function pointer IR must verify");
  assert_eq!(
    print_module(&parse_module(&print_module(&parsed)).expect("reparse")),
    text
  );
}

#[test]
fn parsed_function_pointer_operand_keeps_its_function_type() {
  let text = print_module(&valid_call_module());
  let parsed = parse_module(&text).expect("parse");
  let main = parsed
    .function_by_name("main")
    .expect("main function exists");
  let instructions: Vec<&Instruction> = main
    .blocks
    .iter()
    .flat_map(|block| block.instructions.iter())
    .collect();
  assert!(
    instructions
      .iter()
      .any(|instr| matches!(instr, Instruction::FnAddr { .. })),
    "parsed module must keep FnAddr"
  );
  assert!(
    instructions
      .iter()
      .any(|instr| matches!(instr, Instruction::CallIndirect { .. })),
    "parsed module must keep CallIndirect"
  );
  Verifier::verify_module(&parsed).expect("parsed module must verify");
}

#[test]
fn verifier_rejects_call_indirect_on_non_function_operand() {
  let module = main_with_instructions(vec![
    Instruction::ConstInt {
      dst: ValueId::new(0),
      ty: IrType::I32,
      val: 0,
    },
    Instruction::CallIndirect {
      dst: ValueId::new(1),
      func_ptr: ValueId::new(0),
      args: vec![],
      source_file: None,
      source_line: None,
      source_col: None,
    },
    Instruction::RetVoid,
  ]);
  let errors = Verifier::verify_module(&module).expect_err("non-function operand must fail");
  assert!(
    errors
      .iter()
      .any(|error| error.message.contains("must have a function type")),
    "errors: {errors:?}"
  );
}

#[test]
fn verifier_rejects_call_indirect_wrong_argument_count() {
  let mut module = Module::new_empty("fnptr_ir");
  let compare = add_compare(&mut module);
  let main = module.add_function("main", IrType::Void, Linkage::Export);
  let func = module.function_mut(main).expect("main exists");
  let entry = BlockId::new(0);
  let mut block = BasicBlock::new(entry, "entry");
  block.instructions = vec![
    Instruction::FnAddr {
      dst: ValueId::new(0),
      func: FuncRef::Id(compare),
    },
    Instruction::ConstInt {
      dst: ValueId::new(1),
      ty: IrType::I32,
      val: 1,
    },
    Instruction::CallIndirect {
      dst: ValueId::new(2),
      func_ptr: ValueId::new(0),
      args: vec![ValueId::new(1)],
      source_file: None,
      source_line: None,
      source_col: None,
    },
    Instruction::RetVoid,
  ];
  func.blocks = vec![block];
  func.entry_block = entry;

  let errors = Verifier::verify_module(&module).expect_err("wrong arity must fail");
  assert!(
    errors
      .iter()
      .any(|error| error.message.contains("expects 2 argument(s), got 1")),
    "errors: {errors:?}"
  );
}

#[test]
fn verifier_rejects_call_indirect_argument_type_mismatch() {
  let mut module = Module::new_empty("fnptr_ir");
  let compare = add_compare(&mut module);
  let main = module.add_function("main", IrType::Void, Linkage::Export);
  let func = module.function_mut(main).expect("main exists");
  let entry = BlockId::new(0);
  let mut block = BasicBlock::new(entry, "entry");
  block.instructions = vec![
    Instruction::FnAddr {
      dst: ValueId::new(0),
      func: FuncRef::Id(compare),
    },
    Instruction::ConstInt {
      dst: ValueId::new(1),
      ty: IrType::I32,
      val: 1,
    },
    Instruction::ConstFloat {
      dst: ValueId::new(2),
      ty: IrType::F64,
      val: 2.0,
    },
    Instruction::CallIndirect {
      dst: ValueId::new(3),
      func_ptr: ValueId::new(0),
      args: vec![ValueId::new(1), ValueId::new(2)],
      source_file: None,
      source_line: None,
      source_col: None,
    },
    Instruction::RetVoid,
  ];
  func.blocks = vec![block];
  func.entry_block = entry;

  let errors = Verifier::verify_module(&module).expect_err("argument type mismatch must fail");
  assert!(
    errors
      .iter()
      .any(|error| error.message.contains("argument 2 has type")),
    "errors: {errors:?}"
  );
}

#[test]
fn verifier_rejects_fnaddr_to_missing_function() {
  let module = main_with_instructions(vec![
    Instruction::FnAddr {
      dst: ValueId::new(0),
      func: FuncRef::Id(FuncId::new(99)),
    },
    Instruction::RetVoid,
  ]);
  let errors = Verifier::verify_module(&module).expect_err("missing function must fail");
  assert!(
    errors.iter().any(|error| error
      .message
      .contains("FnAddr: function id 99 does not exist")),
    "errors: {errors:?}"
  );
}
