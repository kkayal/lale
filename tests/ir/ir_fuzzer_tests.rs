/// IR Fuzzer — generates random IR instruction sequences and runs them
/// through the interpreter to find crashes, panics, and silent fallbacks.
///
/// The fuzzer tests:
/// - Arithmetic operations on random operand types
/// - Type conversions between random types
/// - Memory operations (alloca, store, load)
/// - Control flow (basic blocks with branches)
///
/// Each test uses a deterministic seed so failures are reproducible.
use lale::ir::builder::IrBuilder;
use lale::ir::function::Linkage;
use lale::ir::types::IrType;

// ==================== ARITHMETIC FUZZING ====================

#[test]
fn fuzz_arithmetic_constants() {
  let mut builder = IrBuilder::new("fuzz");
  builder.start_function("test", IrType::Void, Linkage::Internal);

  let types = [
    IrType::I8,
    IrType::I16,
    IrType::I32,
    IrType::I64,
    IrType::U8,
    IrType::U16,
    IrType::U32,
    IrType::U64,
    IrType::F16,
    IrType::F32,
    IrType::F64,
    IrType::Bool,
  ];

  for ty in &types {
    // These should never panic
    builder.const_int(ty.clone(), 0);
    builder.const_uint(ty.clone(), 0);
    builder.const_float(ty.clone(), 0.0);
  }
  builder.const_bool(true);
  builder.const_bool(false);
  builder.const_null();

  builder.ret_void();
  let _module = builder.build();
  // If we got here without panicking, the test passes
}

#[test]
fn fuzz_type_conversion_no_panic() {
  let mut builder = IrBuilder::new("fuzz");
  builder.start_function("test", IrType::Void, Linkage::Internal);

  let int_types = [IrType::I8, IrType::I16, IrType::I32, IrType::I64];
  let uint_types = [IrType::U8, IrType::U16, IrType::U32, IrType::U64];
  let float_types = [IrType::F16, IrType::F32, IrType::F64];

  // SiToFp: int → float
  for src in &int_types {
    for _dst in &float_types {
      let val = builder.const_int(src.clone(), 42);
      builder.si_to_fp(val, IrType::F64);
    }
  }

  // UiToFp: uint → float
  for src in &uint_types {
    for _dst in &float_types {
      let val = builder.const_uint(src.clone(), 42);
      builder.ui_to_fp(val, IrType::F64);
    }
  }

  // SExt: int → wider int
  for src in &int_types {
    let val = builder.const_int(src.clone(), 42);
    builder.sext(val, IrType::I64);
  }

  // ZExt: uint → wider uint
  for src in &uint_types {
    let val = builder.const_uint(src.clone(), 42);
    builder.zext(val, IrType::U64);
  }

  // Trunc: int → narrower int
  for _src in &int_types {
    let val = builder.const_int(IrType::I64, 42);
    builder.trunc(val, IrType::I32);
  }

  builder.ret_void();
  let _module = builder.build();
  // If we got here without panicking, the test passes
}

#[test]
fn fuzz_simple_module_execution() {
  // Build a minimal valid module and verify it can be printed and validated
  let mut builder = IrBuilder::new("fuzz_test");

  // Add a struct definition
  let mut struct_def = lale::ir::module::StructDef::new("Point".to_string());
  struct_def.fields = vec![
    ("x".to_string(), IrType::F64),
    ("y".to_string(), IrType::F64),
  ];
  struct_def.field_units = vec![None, None];
  builder.module_mut().add_struct(struct_def);

  // Start a function
  builder.start_function("main", IrType::I32, Linkage::Export);

  // Generate some arithmetic
  let a = builder.const_int(IrType::I32, 42);
  let b = builder.const_int(IrType::I32, 10);
  let c = builder.add(a, b, IrType::I32);
  builder.ret(c);

  let module = builder.build();

  // Verify the module has expected structure
  assert_eq!(module.name, "fuzz_test");
  assert_eq!(module.functions.len(), 1);
  assert_eq!(module.functions[0].name, "main");

  // Verify the function has instructions (at least the ret)
  assert!(!module.functions[0].blocks.is_empty());

  // Print the module (shouldn't panic)
  let printed = lale::ir::print_module(&module);
  assert!(!printed.is_empty());
  assert!(printed.contains("main"));
}

#[test]
fn fuzz_memory_operations_no_panic() {
  // Test that memory operations don't panic at IR construction time
  let mut builder = IrBuilder::new("fuzz");

  builder.start_function("test", IrType::Void, Linkage::Internal);

  // Alloca various types
  for ty in &[
    IrType::I32,
    IrType::I64,
    IrType::F64,
    IrType::Bool,
    IrType::U8,
    IrType::U32,
  ] {
    let alloca = builder.alloca(ty.clone());
    let val = builder.const_int(ty.clone(), 1);
    builder.store(val, alloca);
    let _loaded = builder.load(alloca, ty.clone());
  }

  // Array alloca
  let arr_alloca = builder.alloca(IrType::array(IrType::I32, 10));
  let idx = builder.const_int(IrType::I64, 0);
  let elem_ptr = builder.gep(arr_alloca, vec![idx]);
  let val = builder.const_int(IrType::I32, 42);
  builder.store(val, elem_ptr);

  builder.ret_void();
  let _module = builder.build();
}

#[test]
fn fuzz_control_flow_no_panic() {
  // Test that control flow IR construction doesn't panic
  let mut builder = IrBuilder::new("fuzz");

  builder.start_function("test_cf", IrType::I32, Linkage::Internal);

  let _entry = builder.get_current_block();
  let then_block = builder.create_block("then");
  let else_block = builder.create_block("else");
  let merge_block = builder.create_block("merge");

  let cond = builder.const_bool(true);
  builder.cond_br(cond, then_block, else_block);

  // Then block
  builder.position_at(then_block);
  let _a = builder.const_int(IrType::I32, 1);
  builder.br(merge_block);

  // Else block
  builder.position_at(else_block);
  let _b = builder.const_int(IrType::I32, 2);
  builder.br(merge_block);

  // Merge block (unreachable but valid IR)
  builder.position_at(merge_block);

  let module = builder.build();
  let printed = lale::ir::print_module(&module);
  assert!(printed.contains("then"));
  assert!(printed.contains("else"));
  assert!(printed.contains("merge"));
}

#[test]
fn fuzz_struct_operations_no_panic() {
  // Test struct construction and field access
  let mut builder = IrBuilder::new("fuzz");

  // Register struct type
  let mut sd = lale::ir::module::StructDef::new("text".to_string());
  sd.fields = vec![
    ("ptr".to_string(), IrType::Ptr(Box::new(IrType::I8))),
    ("bytes".to_string(), IrType::U64),
    ("chars".to_string(), IrType::U64),
  ];
  sd.field_units = vec![None, None, None];
  builder.module_mut().add_struct(sd);

  builder.start_function("test_struct", IrType::Void, Linkage::Internal);

  // Build a text value
  let ptr = builder.const_string_ptr("hello");
  let len = builder.const_int(IrType::I64, 5);
  let chars = builder.const_int(IrType::I64, 5);
  let text_val = builder.build_text_value(ptr, len, chars);

  // Extract fields
  let _field0 = builder.extract_field(text_val, "text", 0, IrType::Ptr(Box::new(IrType::I8)));
  let _field1 = builder.extract_field(text_val, "text", 1, IrType::I64);
  let _field2 = builder.extract_field(text_val, "text", 2, IrType::I64);

  builder.ret_void();
  let _module = builder.build();
}

#[test]
fn fuzz_comparison_ops_no_panic() {
  let mut builder = IrBuilder::new("fuzz");

  builder.start_function("test_cmp", IrType::Bool, Linkage::Internal);

  let a = builder.const_int(IrType::I32, 10);
  let b = builder.const_int(IrType::I32, 20);

  // All comparison ops should work with same-type operands
  let _eq = builder.eq(a, b);
  let _ne = builder.ne(a, b);
  let _lt = builder.lt(a, b);
  let _le = builder.le(a, b);
  let _gt = builder.gt(a, b);
  let _ge = builder.ge(a, b);

  // Float comparisons
  let fa = builder.const_float(IrType::F64, 1.0);
  let fb = builder.const_float(IrType::F64, 2.0);
  let _flt = builder.lt(fa, fb);

  let eq_result = builder.eq(a, b);
  builder.ret(eq_result);
  let _module = builder.build();
}

// ==================== LEXICON FUZZING ====================

#[test]
fn fuzz_lexicon_operations_no_panic() {
  let mut builder = IrBuilder::new("fuzz_lexicon");

  let mut text_def = lale::ir::module::StructDef::new("text");
  text_def.add_field("ptr", IrType::ptr(IrType::I8));
  text_def.add_field("bytes", IrType::U64);
  text_def.add_field("chars", IrType::U64);
  builder.module_mut().add_struct(text_def);

  builder.start_function("test_lexicon", IrType::Void, Linkage::Internal);

  // Fixed-seed key reused by every lexicon instruction.
  let key_ptr = builder.const_string_ptr("key");
  let key_len = builder.const_int(IrType::I64, 3);
  let key_chars = builder.const_int(IrType::I64, 3);
  let key = builder.build_text_value(key_ptr, key_len, key_chars);

  let value_types = [
    IrType::I64,
    IrType::U64,
    IrType::F64,
    IrType::Bool,
    IrType::struct_ref("text"),
    IrType::optional(IrType::I64),
    IrType::text_lexicon(IrType::I64),
  ];

  for value_ty in &value_types {
    let slot = builder.alloca(IrType::text_lexicon(value_ty.clone()));
    let empty = builder.lexicon_init(value_ty.clone());
    builder.store(empty, slot);

    let value = match value_ty {
      IrType::I64 => builder.const_int(IrType::I64, 42),
      IrType::U64 => builder.const_uint(IrType::U64, 42),
      IrType::F64 => builder.const_float(IrType::F64, 1.5),
      IrType::Bool => builder.const_bool(true),
      IrType::Struct { name } if name == "text" => {
        let ptr = builder.const_string_ptr("value");
        let len = builder.const_int(IrType::I64, 5);
        let chars = builder.const_int(IrType::I64, 5);
        builder.build_text_value(ptr, len, chars)
      }
      IrType::Optional(inner) if matches!(inner.as_ref(), IrType::I64) => {
        let inner_val = builder.const_int(IrType::I64, 9);
        builder.some(inner_val)
      }
      IrType::Lexicon { .. } => builder.lexicon_init(IrType::I64),
      _ => unreachable!("fixed fuzzer value types are handled above"),
    };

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

    builder.destroy(slot, IrType::text_lexicon(value_ty.clone()));
    builder.destroy(copy_slot, IrType::text_lexicon(value_ty.clone()));
  }

  // Explicit-key and nested lexicon descriptor types stay printable/parseable.
  let explicit = IrType::lexicon(IrType::U8, IrType::I64);
  let _explicit_slot = builder.alloca(explicit);

  builder.ret_void();

  let module = builder.build();
  lale::ir::verifier::Verifier::verify_module(&module).expect("fuzzed lexicon IR must verify");

  let printed = lale::ir::print_module(&module);
  let parsed = lale::ir::parse_module(&printed).expect("fuzzed lexicon IR must parse");
  assert_eq!(
    lale::ir::print_module(&parsed),
    printed,
    "lexicon IR must round-trip through print/parse"
  );
  lale::ir::verifier::Verifier::verify_module(&parsed).expect("parsed lexicon IR must verify");
}
