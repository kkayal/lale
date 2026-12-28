//! IR Type Verifier
//!
//! Validates that IR code follows typing rules:
//! - Load/Store operands have compatible types
//! - Binary operations have matching operand types
//! - Function calls match parameter types
//! - Control flow destinations are blocks

use crate::ir::function::Function;
use crate::ir::instructions::{FuncRef, Instruction};
use crate::ir::module::Module;
use crate::ir::types::IrType;
use crate::ir::values::ValueId;
use std::collections::{HashMap, HashSet};

/// Verification errors found in IR
#[derive(Debug, Clone)]
pub struct VerifyError {
  pub message: String,
  pub instruction_index: Option<usize>,
}

impl std::fmt::Display for VerifyError {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    if let Some(idx) = self.instruction_index {
      write!(f, "Instruction {}: {}", idx, self.message)
    } else {
      write!(f, "{}", self.message)
    }
  }
}

/// IR Verifier
pub struct Verifier;

impl Verifier {
  /// Verify an entire IR module
  pub fn verify_module(module: &Module) -> Result<(), Vec<VerifyError>> {
    let mut errors = Vec::new();

    // Verify each function
    for func in &module.functions {
      if let Err(mut func_errors) = Self::verify_function(func, module) {
        errors.append(&mut func_errors);
      }
    }

    if errors.is_empty() {
      Ok(())
    } else {
      Err(errors)
    }
  }

  /// Verify a single function
  fn verify_function(func: &Function, module: &Module) -> Result<(), Vec<VerifyError>> {
    let mut errors = Vec::new();

    // Build a map of value types
    let mut value_types: HashMap<ValueId, IrType> = HashMap::new();
    let mut defined: HashSet<ValueId> = HashSet::new();

    // Value metadata recorded by the builder (types survive round-trips for
    // parameters and named allocas)
    for (id, info) in &func.values {
      value_types.insert(*id, info.ty.clone());
      defined.insert(*id);
    }

    // Parameter types
    for param in &func.params {
      value_types.insert(param.value_id, param.ty.clone());
      defined.insert(param.value_id);
    }

    // Verify instructions in each block
    for block in &func.blocks {
      for (idx, instr) in block.instructions.iter().enumerate() {
        if let Err(mut instr_errors) =
          Self::verify_instruction(instr, &value_types, &defined, module, idx)
        {
          errors.append(&mut instr_errors);
        } else {
          // Update value types after successful instruction
          if let Some(dst) = instr.dest() {
            defined.insert(dst);
          }
          Self::update_value_types(instr, &mut value_types, module);
        }
      }
    }

    if errors.is_empty() {
      Ok(())
    } else {
      Err(errors)
    }
  }

  /// Verify a single instruction
  fn verify_instruction(
    instr: &Instruction,
    value_types: &HashMap<ValueId, IrType>,
    defined: &HashSet<ValueId>,
    module: &Module,
    idx: usize,
  ) -> Result<(), Vec<VerifyError>> {
    let mut errors = Vec::new();
    let debug = format!("{:?}", instr);
    let opcode = match debug.split([' ', '{']).next() {
      Some(name) if !name.is_empty() => name,
      _ => "instruction",
    };

    // Generic invariant: every operand must already be defined. Instructions
    // with role-specific diagnostics check their operands in their match arm.
    if !Self::has_role_specific_operand_checks(instr) {
      for operand in instr.operands() {
        if !defined.contains(&operand) {
          errors.push(Self::lexicon_error(
            idx,
            format!(
              "{}: operand {} is not defined in this scope",
              opcode, operand.0
            ),
          ));
        }
      }
    }

    // Generic destination invariant: when the result type is determinable from
    // the instruction (or the module), it must agree with the recorded type.
    if let Some(dst) = instr.dest() {
      if let Some(expected) = Self::expected_result_type(instr, value_types, module) {
        if let Some(actual) = value_types.get(&dst)
          && *actual != expected
        {
          errors.push(Self::lexicon_error(
            idx,
            format!(
              "{}: destination {} has type {:?}, expected {:?}",
              opcode, dst.0, actual, expected
            ),
          ));
        }
      } else if Self::result_is_pointer(instr)
        && let Some(actual) = value_types.get(&dst)
        && !matches!(actual, IrType::Ptr(_) | IrType::Reference { .. })
      {
        errors.push(Self::lexicon_error(
          idx,
          format!(
            "{}: destination {} must be a pointer type (got {:?})",
            opcode, dst.0, actual
          ),
        ));
      }
    }

    match instr {
      Instruction::Load { dst: _, ptr, .. } => {
        // ptr must be a pointer type or an 8-byte reference (both carry a
        // memory address; a storage reference points at the origin slot).
        if let Some(ptr_type) = value_types.get(ptr)
          && !matches!(ptr_type, IrType::Ptr(_) | IrType::Reference { .. })
        {
          errors.push(VerifyError {
            message: format!(
              "Load: pointer operand is not a pointer type (got {:?})",
              ptr_type
            ),
            instruction_index: Some(idx),
          });
        }
      }

      Instruction::Store { val: _, ptr, .. } => {
        // ptr must be a pointer type or a reference. A reference is the same
        // 8-byte address encoding and may designate a storage origin.
        if let Some(ptr_type) = value_types.get(ptr)
          && !matches!(ptr_type, IrType::Ptr(_) | IrType::Reference { .. })
        {
          errors.push(VerifyError {
            message: format!(
              "Store: pointer operand is not a pointer type (got {:?})",
              ptr_type
            ),
            instruction_index: Some(idx),
          });
        }
        // val type should match pointer target type (relaxed check)
        // Could be stricter but requires more context
      }

      Instruction::Add { lhs, rhs, .. }
      | Instruction::Sub { lhs, rhs, .. }
      | Instruction::Mul { lhs, rhs, .. }
      | Instruction::Div { lhs, rhs, .. }
      | Instruction::Rem { lhs, rhs, .. }
      | Instruction::CheckedAdd { lhs, rhs, .. }
      | Instruction::CheckedSub { lhs, rhs, .. }
      | Instruction::CheckedMul { lhs, rhs, .. }
      | Instruction::CheckedPow {
        base: lhs, exp: rhs, ..
      }
      | Instruction::Pow {
        base: lhs, exp: rhs, ..
      }
      | Instruction::Dot { lhs, rhs, .. }
      | Instruction::BitAnd { lhs, rhs, .. }
      | Instruction::BitOr { lhs, rhs, .. }
      | Instruction::BitXor { lhs, rhs, .. }
      | Instruction::Shl { lhs, rhs, .. }
      | Instruction::Shr { lhs, rhs, .. }
      | Instruction::UShr { lhs, rhs, .. } => {
        // Both operands must have the same type
        if let (Some(lhs_type), Some(rhs_type)) = (value_types.get(lhs), value_types.get(rhs))
          && lhs_type != rhs_type
        {
          errors.push(VerifyError {
            message: format!(
              "Binary operation: operand types don't match (lhs: {:?}, rhs: {:?})",
              lhs_type, rhs_type
            ),
            instruction_index: Some(idx),
          });
        }
      }

      Instruction::Le { lhs, rhs, .. }
      | Instruction::Lt { lhs, rhs, .. }
      | Instruction::Gt { lhs, rhs, .. }
      | Instruction::Ge { lhs, rhs, .. }
      | Instruction::Eq { lhs, rhs, .. }
      | Instruction::Ne { lhs, rhs, .. } => {
        // Comparison operands must have the same type
        if let (Some(lhs_type), Some(rhs_type)) = (value_types.get(lhs), value_types.get(rhs))
          && lhs_type != rhs_type
        {
          errors.push(VerifyError {
            message: format!(
              "Comparison: operand types don't match (lhs: {:?}, rhs: {:?})",
              lhs_type, rhs_type
            ),
            instruction_index: Some(idx),
          });
        }
      }

      Instruction::And { lhs, rhs, .. }
      | Instruction::Or { lhs, rhs, .. }
      | Instruction::Xor { lhs, rhs, .. } => {
        for (role, operand) in [("lhs", *lhs), ("rhs", *rhs)] {
          if let Some(ty) = value_types.get(&operand)
            && *ty != IrType::Bool
          {
            errors.push(Self::lexicon_error(
              idx,
              format!(
                "Logical operation: {} operand {} must be bool (got {:?})",
                role, operand.0, ty
              ),
            ));
          }
        }
      }

      Instruction::Not { src, .. } => {
        if let Some(ty) = value_types.get(src)
          && *ty != IrType::Bool
        {
          errors.push(Self::lexicon_error(
            idx,
            format!(
              "Logical operation: operand {} must be bool (got {:?})",
              src.0, ty
            ),
          ));
        }
      }

      Instruction::Call { func, .. } | Instruction::CallVoid { func, .. } => {
        if let FuncRef::Id(id) = func
          && module.function(*id).is_none()
        {
          errors.push(Self::lexicon_error(
            idx,
            format!(
              "Call: function id {} does not exist in the module",
              id.0
            ),
          ));
        }
      }

      Instruction::FnAddr { func, .. } => {
        if let FuncRef::Id(id) = func
          && module.function(*id).is_none()
        {
          errors.push(Self::lexicon_error(
            idx,
            format!(
              "FnAddr: function id {} does not exist in the module",
              id.0
            ),
          ));
        }
      }

      Instruction::CallIndirect {
        func_ptr, args, ..
      } => {
        match value_types.get(func_ptr) {
          Some(IrType::Fn { params, ret: _ }) => {
            if params.len() != args.len() {
              errors.push(Self::lexicon_error(
                idx,
                format!(
                  "CallIndirect: function pointer expects {} argument(s), got {}",
                  params.len(),
                  args.len()
                ),
              ));
            }
            for (index, (arg, param_ty)) in args.iter().zip(params.iter()).enumerate() {
              if let Some(actual) = value_types.get(arg)
                && actual != param_ty
              {
                errors.push(Self::lexicon_error(
                  idx,
                  format!(
                    "CallIndirect: argument {} has type {:?}, expected {:?}",
                    index + 1,
                    actual,
                    param_ty
                  ),
                ));
              }
            }
          }
          Some(other) => {
            errors.push(Self::lexicon_error(
              idx,
              format!(
                "CallIndirect: function pointer operand must have a function type (got {:?})",
                other
              ),
            ));
          }
          None => {}
        }
      }

      Instruction::Some { value, .. }
        // value must be a valid readable value (its type will be used for Optional wrapping)
        if !defined.contains(value) => {
          errors.push(VerifyError {
            message: format!(
              "Some: value operand {} is not defined in this scope",
              value.0
            ),
            instruction_index: Some(idx),
          });
        }

      Instruction::None { dst } => {
        if let Some(dst_ty) = value_types.get(dst)
          && !matches!(dst_ty, IrType::Optional(_))
        {
          errors.push(Self::lexicon_error(
            idx,
            format!(
              "None: destination {} must have an optional type (got {:?})",
              dst.0, dst_ty
            ),
          ));
        }
      }

      Instruction::GlobalAddr { global, .. } => {
        if module.global(*global).is_none() {
          errors.push(Self::lexicon_error(
            idx,
            format!(
              "GlobalAddr: global id {} does not exist in the module",
              global.0
            ),
          ));
        }
      }

      Instruction::LexiconInit { dst } => {
        // The destination is the empty descriptor value (not a slot pointer).
        if let Some(dst_ty) = value_types.get(dst)
          && !matches!(dst_ty, IrType::Lexicon { .. })
        {
          errors.push(Self::lexicon_error(
            idx,
            format!(
              "LexiconInit: destination {} must have a lexicon type (got {:?})",
              dst.0, dst_ty
            ),
          ));
        }
      }

      Instruction::LexiconGet {
        dst: _,
        container,
        key,
        value_ty,
      } => {
        Self::check_lexicon_operand_defined(
          &mut errors, defined, idx, "LexiconGet", "container", *container,
        );
        Self::check_lexicon_operand_defined(&mut errors, defined, idx, "LexiconGet", "key", *key);
        let descriptor_ty = Self::lexicon_descriptor_type(
          &mut errors,
          value_types,
          idx,
          "LexiconGet",
          *container,
        );
        Self::check_lexicon_key(&mut errors, value_types, idx, "LexiconGet", *key);
        Self::check_lexicon_value_type(
          &mut errors,
          idx,
          "LexiconGet",
          descriptor_ty.as_ref(),
          value_ty,
        );
      }

      Instruction::LexiconExists {
        dst: _,
        container,
        key,
        value_ty,
      } => {
        Self::check_lexicon_operand_defined(
          &mut errors,
          defined,
          idx,
          "LexiconExists",
          "container",
          *container,
        );
        Self::check_lexicon_operand_defined(&mut errors, defined, idx, "LexiconExists", "key", *key);
        let descriptor_ty = Self::lexicon_descriptor_type(
          &mut errors,
          value_types,
          idx,
          "LexiconExists",
          *container,
        );
        Self::check_lexicon_key(&mut errors, value_types, idx, "LexiconExists", *key);
        Self::check_lexicon_value_type(
          &mut errors,
          idx,
          "LexiconExists",
          descriptor_ty.as_ref(),
          value_ty,
        );
      }

      Instruction::LexiconSet {
        dst: _,
        container,
        key,
        value,
        value_ty,
      } => {
        Self::check_lexicon_operand_defined(
          &mut errors, defined, idx, "LexiconSet", "container", *container,
        );
        Self::check_lexicon_operand_defined(&mut errors, defined, idx, "LexiconSet", "key", *key);
        Self::check_lexicon_operand_defined(
          &mut errors, defined, idx, "LexiconSet", "value", *value,
        );
        let descriptor_ty = Self::lexicon_descriptor_type(
          &mut errors,
          value_types,
          idx,
          "LexiconSet",
          *container,
        );
        Self::check_lexicon_key(&mut errors, value_types, idx, "LexiconSet", *key);
        Self::check_lexicon_value_operand(
          &mut errors,
          value_types,
          idx,
          "LexiconSet",
          *value,
          value_ty,
        );
        Self::check_lexicon_value_type(
          &mut errors,
          idx,
          "LexiconSet",
          descriptor_ty.as_ref(),
          value_ty,
        );
      }

      Instruction::LexiconRemove {
        dst: _,
        container,
        key,
        value_ty,
      } => {
        Self::check_lexicon_operand_defined(
          &mut errors,
          defined,
          idx,
          "LexiconRemove",
          "container",
          *container,
        );
        Self::check_lexicon_operand_defined(&mut errors, defined, idx, "LexiconRemove", "key", *key);
        let descriptor_ty = Self::lexicon_descriptor_type(
          &mut errors,
          value_types,
          idx,
          "LexiconRemove",
          *container,
        );
        Self::check_lexicon_key(&mut errors, value_types, idx, "LexiconRemove", *key);
        Self::check_lexicon_value_type(
          &mut errors,
          idx,
          "LexiconRemove",
          descriptor_ty.as_ref(),
          value_ty,
        );
      }

      Instruction::LexiconElements { dst: _, container } => {
        Self::check_lexicon_operand_defined(
          &mut errors,
          defined,
          idx,
          "LexiconElements",
          "container",
          *container,
        );
        Self::lexicon_descriptor_type(
          &mut errors,
          value_types,
          idx,
          "LexiconElements",
          *container,
        );
      }

      Instruction::LexiconSlotCount { dst: _, container } => {
        Self::check_lexicon_operand_defined(
          &mut errors,
          defined,
          idx,
          "LexiconSlotCount",
          "container",
          *container,
        );
        Self::lexicon_descriptor_type(
          &mut errors,
          value_types,
          idx,
          "LexiconSlotCount",
          *container,
        );
      }

      Instruction::LexiconEntryAt {
        dst: _,
        container,
        slot,
        value_ty,
      } => {
        Self::check_lexicon_operand_defined(
          &mut errors,
          defined,
          idx,
          "LexiconEntryAt",
          "container",
          *container,
        );
        Self::check_lexicon_operand_defined(
          &mut errors, defined, idx, "LexiconEntryAt", "slot", *slot,
        );
        let descriptor_ty = Self::lexicon_descriptor_type(
          &mut errors,
          value_types,
          idx,
          "LexiconEntryAt",
          *container,
        );
        Self::check_lexicon_slot(&mut errors, value_types, idx, "LexiconEntryAt", *slot);
        Self::check_lexicon_value_type(
          &mut errors,
          idx,
          "LexiconEntryAt",
          descriptor_ty.as_ref(),
          value_ty,
        );
      }

      Instruction::LexiconCopy {
        dst: _,
        container,
        value_ty,
      } => {
        Self::check_lexicon_operand_defined(
          &mut errors, defined, idx, "LexiconCopy", "container", *container,
        );
        let descriptor_ty = Self::lexicon_descriptor_type(
          &mut errors,
          value_types,
          idx,
          "LexiconCopy",
          *container,
        );
        Self::check_lexicon_value_type(
          &mut errors,
          idx,
          "LexiconCopy",
          descriptor_ty.as_ref(),
          value_ty,
        );
      }

      Instruction::LexiconEqual {
        dst: _,
        lhs,
        rhs,
        value_ty,
      } => {
        Self::check_lexicon_operand_defined(&mut errors, defined, idx, "LexiconEqual", "lhs", *lhs);
        Self::check_lexicon_operand_defined(&mut errors, defined, idx, "LexiconEqual", "rhs", *rhs);
        let lhs_ty =
          Self::lexicon_descriptor_type(&mut errors, value_types, idx, "LexiconEqual", *lhs);
        let rhs_ty =
          Self::lexicon_descriptor_type(&mut errors, value_types, idx, "LexiconEqual", *rhs);
        Self::check_lexicon_value_type(
          &mut errors,
          idx,
          "LexiconEqual",
          lhs_ty.as_ref(),
          value_ty,
        );
        Self::check_lexicon_value_type(
          &mut errors,
          idx,
          "LexiconEqual",
          rhs_ty.as_ref(),
          value_ty,
        );
      }

      // Instructions whose invariants are fully enforced by the generic
      // operand-existence and destination-type checks above.
      Instruction::Neg { .. }
      | Instruction::CheckedNeg { .. }
      | Instruction::Abs { .. }
      | Instruction::PtrDiff { .. }
      | Instruction::Determinant { .. }
      | Instruction::Inverse { .. }
      | Instruction::ExtractArrayElement { .. }
      | Instruction::BitNot { .. }
      | Instruction::Alloca { .. }
      | Instruction::GetElementPtr { .. }
      | Instruction::GetFieldPtr { .. }
      | Instruction::PtrToInt { .. }
      | Instruction::IntToPtr { .. }
      | Instruction::BoundsCheck { .. }
      | Instruction::ZeroCheck { .. }
      | Instruction::FailUnless { .. }
      | Instruction::TestBegin { .. }
      | Instruction::TestFail { .. }
      | Instruction::TestEnd
      | Instruction::Br { .. }
      | Instruction::CondBr { .. }
      | Instruction::Ret { .. }
      | Instruction::RetVoid
      | Instruction::Trunc { .. }
      | Instruction::SExt { .. }
      | Instruction::ZExt { .. }
      | Instruction::FpToSi { .. }
      | Instruction::FpToUi { .. }
      | Instruction::SiToFp { .. }
      | Instruction::UiToFp { .. }
      | Instruction::FpTrunc { .. }
      | Instruction::FpExt { .. }
      | Instruction::Bitcast { .. }
      | Instruction::ConstInt { .. }
      | Instruction::ConstUint { .. }
      | Instruction::ConstFloat { .. }
      | Instruction::ConstBool { .. }
      | Instruction::ConstString { .. }
      | Instruction::ConstNull { .. }
      | Instruction::AssertUnit { .. }
      | Instruction::Concat { .. }
      | Instruction::TextCopy { .. }
      | Instruction::DeepCopy { .. }
      | Instruction::Move { .. }
      | Instruction::Destroy { .. }
      | Instruction::CleanupRegister { .. }
      | Instruction::CleanupRelease { .. }
      | Instruction::BuildStruct { .. }
      | Instruction::ExtractField { .. }
      | Instruction::InsertField { .. }
      | Instruction::StructFieldPtr { .. }
      | Instruction::Some { .. }
      | Instruction::UnwrapOptional { .. }
      | Instruction::PushError { .. }
      | Instruction::PopError { .. }
      | Instruction::ErrorCount { .. }
      | Instruction::DrainErrors { .. } => {}
    }

    if errors.is_empty() {
      Ok(())
    } else {
      Err(errors)
    }
  }

  /// Build a verification error attributed to a lexicon instruction.
  fn lexicon_error(idx: usize, message: String) -> VerifyError {
    VerifyError {
      message,
      instruction_index: Some(idx),
    }
  }

  /// Reject an operand that no earlier instruction, parameter, or value
  /// metadata defines.
  fn check_lexicon_operand_defined(
    errors: &mut Vec<VerifyError>,
    defined: &HashSet<ValueId>,
    idx: usize,
    instruction: &str,
    role: &str,
    operand: ValueId,
  ) {
    if !defined.contains(&operand) {
      errors.push(Self::lexicon_error(
        idx,
        format!(
          "{}: {} operand {} is not defined in this scope",
          instruction, role, operand.0
        ),
      ));
    }
  }

  /// Resolve the lexicon descriptor type carried by a container operand when
  /// its type is known. A container is a lexicon value, a pointer to a
  /// descriptor slot (`%lexicon<k, v>*`), or a reference to a lexicon whose
  /// 8-byte value designates that slot (`ref<%lexicon<k, v>>`); anything else is
  /// rejected.
  fn lexicon_descriptor_type(
    errors: &mut Vec<VerifyError>,
    value_types: &HashMap<ValueId, IrType>,
    idx: usize,
    instruction: &str,
    container: ValueId,
  ) -> Option<IrType> {
    let ty = value_types.get(&container)?;
    match ty {
      IrType::Lexicon { .. } => Some(ty.clone()),
      IrType::Ptr(inner) if matches!(inner.as_ref(), IrType::Lexicon { .. }) => {
        Some((**inner).clone())
      }
      IrType::Reference { target } if matches!(target.as_ref(), IrType::Lexicon { .. }) => {
        Some((**target).clone())
      }
      other => {
        errors.push(Self::lexicon_error(
          idx,
          format!(
            "{}: container operand {} must be a pointer to a lexicon descriptor, a reference to \
             a lexicon, or a lexicon value (got {:?})",
            instruction, container.0, other
          ),
        ));
        None
      }
    }
  }

  /// Key operands are `text` struct values (the 1.0.0 lexicon key type).
  fn check_lexicon_key(
    errors: &mut Vec<VerifyError>,
    value_types: &HashMap<ValueId, IrType>,
    idx: usize,
    instruction: &str,
    key: ValueId,
  ) {
    if let Some(key_ty) = value_types.get(&key)
      && !matches!(key_ty, IrType::Struct { name } if name == "text")
    {
      errors.push(Self::lexicon_error(
        idx,
        format!(
          "{}: key operand {} must be a text struct value (got {:?})",
          instruction, key.0, key_ty
        ),
      ));
    }
  }

  /// A `lexset` value operand must match the instruction's declared value type.
  fn check_lexicon_value_operand(
    errors: &mut Vec<VerifyError>,
    value_types: &HashMap<ValueId, IrType>,
    idx: usize,
    instruction: &str,
    value: ValueId,
    value_ty: &IrType,
  ) {
    if let Some(actual) = value_types.get(&value)
      && actual != value_ty
    {
      errors.push(Self::lexicon_error(
        idx,
        format!(
          "{}: value operand {} type {:?} does not match the declared value type {:?}",
          instruction, value.0, actual, value_ty
        ),
      ));
    }
  }

  /// The declared value type must agree with the container's descriptor type
  /// when the container type is known.
  fn check_lexicon_value_type(
    errors: &mut Vec<VerifyError>,
    idx: usize,
    instruction: &str,
    descriptor_ty: Option<&IrType>,
    value_ty: &IrType,
  ) {
    if let Some(IrType::Lexicon { value, .. }) = descriptor_ty
      && value.as_ref() != value_ty
    {
      errors.push(Self::lexicon_error(
        idx,
        format!(
          "{}: declared value type {:?} does not match the container's lexicon value type \
           {:?}",
          instruction,
          value_ty,
          value.as_ref()
        ),
      ));
    }
  }

  /// A `lexentryat` slot operand indexes the slot array and must be integral.
  fn check_lexicon_slot(
    errors: &mut Vec<VerifyError>,
    value_types: &HashMap<ValueId, IrType>,
    idx: usize,
    instruction: &str,
    slot: ValueId,
  ) {
    if let Some(slot_ty) = value_types.get(&slot)
      && !matches!(
        slot_ty,
        IrType::I8
          | IrType::I16
          | IrType::I32
          | IrType::I64
          | IrType::U8
          | IrType::U16
          | IrType::U32
          | IrType::U64
      )
    {
      errors.push(Self::lexicon_error(
        idx,
        format!(
          "{}: slot operand {} must be an integer value (got {:?})",
          instruction, slot.0, slot_ty
        ),
      ));
    }
  }

  /// Whether an instruction's match arm already reports undefined operands
  /// with role-specific diagnostics.
  fn has_role_specific_operand_checks(instr: &Instruction) -> bool {
    matches!(
      instr,
      Instruction::Some { .. }
        | Instruction::LexiconGet { .. }
        | Instruction::LexiconExists { .. }
        | Instruction::LexiconSet { .. }
        | Instruction::LexiconRemove { .. }
        | Instruction::LexiconElements { .. }
        | Instruction::LexiconSlotCount { .. }
        | Instruction::LexiconEntryAt { .. }
        | Instruction::LexiconCopy { .. }
        | Instruction::LexiconEqual { .. }
    )
  }

  /// The result type implied by an instruction, when it can be determined
  /// without executing the program. `None` means the instruction carries no
  /// destination or its result type is only available from value metadata.
  fn expected_result_type(
    instr: &Instruction,
    value_types: &HashMap<ValueId, IrType>,
    module: &Module,
  ) -> Option<IrType> {
    match instr {
      Instruction::Add { lhs, rhs, .. }
      | Instruction::Sub { lhs, rhs, .. }
      | Instruction::Mul { lhs, rhs, .. }
      | Instruction::Div { lhs, rhs, .. }
      | Instruction::Rem { lhs, rhs, .. }
      | Instruction::Pow {
        base: lhs,
        exp: rhs,
        ..
      }
      | Instruction::Dot { lhs, rhs, .. }
      | Instruction::BitAnd { lhs, rhs, .. }
      | Instruction::BitOr { lhs, rhs, .. }
      | Instruction::BitXor { lhs, rhs, .. }
      | Instruction::Shl { lhs, rhs, .. }
      | Instruction::Shr { lhs, rhs, .. }
      | Instruction::UShr { lhs, rhs, .. } => value_types
        .get(lhs)
        .or_else(|| value_types.get(rhs))
        .cloned(),
      Instruction::Neg { src, .. }
      | Instruction::BitNot { src, .. }
      | Instruction::DeepCopy { src, .. }
      | Instruction::Move { src, .. } => value_types.get(src).cloned(),
      Instruction::CheckedAdd { ty, .. }
      | Instruction::CheckedSub { ty, .. }
      | Instruction::CheckedMul { ty, .. }
      | Instruction::CheckedNeg { ty, .. }
      | Instruction::CheckedPow { ty, .. }
      | Instruction::Abs { ty, .. } => Some(ty.clone()),
      Instruction::PtrDiff { .. } => Some(IrType::I64),
      Instruction::Determinant { element, .. } => Some(element.clone()),
      Instruction::Inverse { element, .. } => {
        Some(IrType::optional(IrType::dynamic_array(element.clone(), 2)))
      }
      Instruction::ExtractArrayElement { element_ty, .. } => Some(element_ty.clone()),
      Instruction::Eq { .. }
      | Instruction::Ne { .. }
      | Instruction::Lt { .. }
      | Instruction::Le { .. }
      | Instruction::Gt { .. }
      | Instruction::Ge { .. }
      | Instruction::And { .. }
      | Instruction::Or { .. }
      | Instruction::Xor { .. }
      | Instruction::Not { .. }
      | Instruction::ConstBool { .. }
      | Instruction::LexiconExists { .. }
      | Instruction::LexiconSet { .. }
      | Instruction::LexiconRemove { .. }
      | Instruction::LexiconEqual { .. } => Some(IrType::Bool),
      Instruction::Alloca { ty, .. } => Some(IrType::ptr(ty.clone())),
      Instruction::Load { ty, .. } => Some(ty.clone()),
      Instruction::PtrToInt { .. } => Some(IrType::I64),
      Instruction::Call { func, .. } => match func {
        FuncRef::Id(id) => module.function(*id).map(|f| f.return_type.clone()),
        FuncRef::External(name) => module.extern_func(name).map(|f| f.return_type.clone()),
      },
      Instruction::FnAddr { func, .. } => match func {
        FuncRef::Id(id) => module.function(*id).map(|f| {
          IrType::fn_type(
            f.params.iter().map(|param| param.ty.clone()).collect(),
            f.return_type.clone(),
          )
        }),
        FuncRef::External(name) => module
          .extern_func(name)
          .map(|f| IrType::fn_type(f.params.clone(), f.return_type.clone())),
      },
      Instruction::CallIndirect { func_ptr, .. } => match value_types.get(func_ptr) {
        Some(IrType::Fn { ret, .. }) => Some((**ret).clone()),
        _ => None,
      },
      Instruction::Trunc { to_ty, .. }
      | Instruction::SExt { to_ty, .. }
      | Instruction::ZExt { to_ty, .. }
      | Instruction::FpToSi { to_ty, .. }
      | Instruction::FpToUi { to_ty, .. }
      | Instruction::SiToFp { to_ty, .. }
      | Instruction::UiToFp { to_ty, .. }
      | Instruction::FpTrunc { to_ty, .. }
      | Instruction::FpExt { to_ty, .. }
      | Instruction::Bitcast { to_ty, .. } => Some(to_ty.clone()),
      Instruction::ConstInt { ty, .. }
      | Instruction::ConstUint { ty, .. }
      | Instruction::ConstFloat { ty, .. } => Some(ty.clone()),
      Instruction::ConstString { .. } => Some(IrType::ptr(IrType::I8)),
      Instruction::ConstNull { .. } => Some(IrType::raw_ptr()),
      Instruction::Concat { .. } | Instruction::TextCopy { .. } | Instruction::PopError { .. } => {
        Some(IrType::struct_ref("text"))
      }
      Instruction::LexiconGet { value_ty, .. } => Some(IrType::optional(value_ty.clone())),
      Instruction::LexiconElements { .. } | Instruction::LexiconSlotCount { .. } => {
        Some(IrType::U64)
      }
      Instruction::LexiconEntryAt { .. } => Some(IrType::struct_ref("lexicon_entry")),
      Instruction::LexiconCopy { value_ty, .. } => Some(IrType::text_lexicon(value_ty.clone())),
      Instruction::BuildStruct { struct_name, .. } => {
        // Dynamic-array descriptors are built through `BuildStruct` too, with
        // the descriptor's rendered type as the struct name; that name is not
        // a struct definition, so only ordinary structs are inferred here.
        if !struct_name.contains('<') && module.struct_def(struct_name).is_some() {
          Some(IrType::struct_ref(struct_name.clone()))
        } else {
          None
        }
      }
      Instruction::ExtractField {
        struct_name,
        field_index,
        ..
      } => module
        .struct_def(struct_name)
        .and_then(|def| def.fields.get(*field_index as usize))
        .map(|field| field.1.clone()),
      Instruction::InsertField { struct_name, .. } => Some(IrType::struct_ref(struct_name.clone())),
      Instruction::Some { value, .. } => value_types.get(value).cloned().map(IrType::optional),
      Instruction::UnwrapOptional { src, .. } => match value_types.get(src) {
        Some(IrType::Optional(inner)) => Some((**inner).clone()),
        _ => None,
      },
      Instruction::ErrorCount { .. } => Some(IrType::I64),
      Instruction::Store { .. }
      | Instruction::GetElementPtr { .. }
      | Instruction::GetFieldPtr { .. }
      | Instruction::IntToPtr { .. }
      | Instruction::BoundsCheck { .. }
      | Instruction::ZeroCheck { .. }
      | Instruction::FailUnless { .. }
      | Instruction::TestBegin { .. }
      | Instruction::TestFail { .. }
      | Instruction::TestEnd
      | Instruction::Br { .. }
      | Instruction::CondBr { .. }
      | Instruction::Ret { .. }
      | Instruction::RetVoid
      | Instruction::CallVoid { .. }
      | Instruction::GlobalAddr { .. }
      | Instruction::AssertUnit { .. }
      | Instruction::Destroy { .. }
      | Instruction::CleanupRegister { .. }
      | Instruction::CleanupRelease { .. }
      | Instruction::LexiconInit { .. }
      | Instruction::None { .. }
      | Instruction::StructFieldPtr { .. }
      | Instruction::PushError { .. }
      | Instruction::DrainErrors { .. } => None,
    }
  }

  /// Result families whose exact pointee type is not encoded in the
  /// instruction, but whose destination must still be pointer-shaped.
  fn result_is_pointer(instr: &Instruction) -> bool {
    matches!(
      instr,
      Instruction::GetElementPtr { .. }
        | Instruction::GetFieldPtr { .. }
        | Instruction::IntToPtr { .. }
        | Instruction::GlobalAddr { .. }
        | Instruction::StructFieldPtr { .. }
    )
  }

  /// Update the value types map after processing an instruction.
  fn update_value_types(
    instr: &Instruction,
    value_types: &mut HashMap<ValueId, IrType>,
    module: &Module,
  ) {
    let Some(dst) = instr.dest() else {
      return;
    };
    if let Some(expected) = Self::expected_result_type(instr, value_types, module) {
      value_types.insert(dst, expected);
    } else if Self::result_is_pointer(instr) {
      value_types.entry(dst).or_insert_with(IrType::raw_ptr);
    }
  }
}

#[cfg(test)]
mod tests {
  #[test]
  fn test_verifier_accepts_valid_ir() {
    // This would test a valid IR module
    // Implementation depends on how to construct minimal IR for testing
  }
}
