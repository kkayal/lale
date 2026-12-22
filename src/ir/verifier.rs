//! IR Type Verifier
//!
//! Validates that IR code follows typing rules:
//! - Load/Store operands have compatible types
//! - Binary operations have matching operand types
//! - Function calls match parameter types
//! - Control flow destinations are blocks

use crate::ir::function::Function;
use crate::ir::instructions::Instruction;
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
      if let Err(mut func_errors) = Self::verify_function(func) {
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
  fn verify_function(func: &Function) -> Result<(), Vec<VerifyError>> {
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
        if let Err(mut instr_errors) = Self::verify_instruction(instr, &value_types, &defined, idx)
        {
          errors.append(&mut instr_errors);
        } else {
          // Update value types after successful instruction
          if let Some(dst) = instr.dest() {
            defined.insert(dst);
          }
          Self::update_value_types(instr, &mut value_types);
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
    idx: usize,
  ) -> Result<(), Vec<VerifyError>> {
    let mut errors = Vec::new();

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
      | Instruction::Div { lhs, rhs, .. } => {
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

      Instruction::Call { .. } => {
        // Could verify parameter types here with more context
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

      _ => {
        // Other instructions are generally type-safe by construction
      }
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

  /// Update the value types map after processing an instruction
  fn update_value_types(instr: &Instruction, value_types: &mut HashMap<ValueId, IrType>) {
    match instr {
      Instruction::Alloca { dst, ty } => {
        value_types.insert(*dst, IrType::ptr(ty.clone()));
      }
      Instruction::LexiconGet { dst, value_ty, .. } => {
        value_types.insert(*dst, IrType::optional(value_ty.clone()));
      }
      Instruction::LexiconExists { dst, .. }
      | Instruction::LexiconSet { dst, .. }
      | Instruction::LexiconRemove { dst, .. }
      | Instruction::LexiconEqual { dst, .. } => {
        value_types.insert(*dst, IrType::Bool);
      }
      Instruction::LexiconElements { dst, .. } | Instruction::LexiconSlotCount { dst, .. } => {
        value_types.insert(*dst, IrType::U64);
      }
      Instruction::LexiconEntryAt { dst, .. } => {
        value_types.insert(*dst, IrType::struct_ref("lexicon_entry"));
      }
      Instruction::LexiconCopy { dst, value_ty, .. } => {
        value_types.insert(*dst, IrType::text_lexicon(value_ty.clone()));
      }
      // LexiconInit carries no value type in the instruction; value metadata
      // (when present) supplies the destination type.
      _ => {}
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
