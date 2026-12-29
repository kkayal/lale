//! IR Printer
//!
//! Pretty-prints IR modules in a human-readable format for debugging
//! and verification.

use super::function::{ExternFunc, Function, Linkage};
use super::instructions::{Instruction, RenderPart};
use super::module::{Constant, Global, Module, StructDef};
use super::values::BlockId;
use crate::types::NormalizedUnit;

/// Pretty-print an IR module to a string.
pub fn print_module(module: &Module) -> String {
  let mut printer = IrPrinter::new();
  printer.print_module(module);
  printer.output
}

/// IR printer state.
struct IrPrinter {
  output: String,
  indent: usize,
  module: Option<*const Module>, // Reference to module for function name lookups
  /// Unique label for every block of the function currently being printed.
  /// Nested constructs can produce duplicate block names; the text format is
  /// label-based, so duplicates must be disambiguated before printing.
  block_labels: std::collections::HashMap<BlockId, String>,
}

impl IrPrinter {
  fn new() -> Self {
    IrPrinter {
      output: String::new(),
      indent: 0,
      module: None,
      block_labels: std::collections::HashMap::new(),
    }
  }

  fn line(&mut self, s: &str) {
    for _ in 0..self.indent {
      self.output.push_str("    ");
    }
    self.output.push_str(s);
    self.output.push('\n');
  }

  /// Format a function reference with proper name lookup
  fn format_func_ref(&self, func_ref: &super::instructions::FuncRef, module: &Module) -> String {
    match func_ref {
      super::instructions::FuncRef::Id(id) => {
        // Look up the actual function name from the module.
        match module.function(*id) {
          Some(func) => format!("@{}", func.name),
          None => crate::ice!(
            "FuncRef::Id({}) does not reference a function in the module",
            id
          ),
        }
      }
      super::instructions::FuncRef::External(name) => format!("@{}", name),
    }
  }

  /// Check if a function call is a struct constructor
  fn get_constructor_comment(
    &self,
    func_ref: &super::instructions::FuncRef,
    module: &Module,
  ) -> Option<String> {
    match func_ref {
      super::instructions::FuncRef::Id(id) => {
        // Look up the function name
        if let Some(func) = module.function(*id) {
          // Check if it's registered as a struct constructor
          if module.is_struct_constructor(&func.name) {
            return Some(format!("struct constructor: {}", func.name));
          }

          // Heuristic: if function has no body and capitalized name, likely a constructor
          // (This helps until structs are fully integrated with IR)
          if func.blocks.is_empty() && func.name.chars().next().is_some_and(|c| c.is_uppercase()) {
            return Some(format!("struct constructor: {}", func.name));
          }
        }
        None
      }
      super::instructions::FuncRef::External(name) => {
        // Check if external function name looks like a constructor (capitalized)
        // This works for struct constructors that haven't been fully integrated
        if name.chars().next().is_some_and(|c| c.is_uppercase()) {
          return Some(format!("struct constructor: {}", name));
        }
        None
      }
    }
  }

  fn print_module(&mut self, module: &Module) {
    self.module = Some(module as *const Module); // Store module reference for function name lookups
    self.line(&format!(
      "; ir-version: {}.{}",
      crate::ir::IR_FORMAT_MAJOR,
      crate::ir::IR_FORMAT_MINOR
    ));
    self.line(&format!("; Module: {}", module.name));
    self.output.push('\n');

    // Print struct definitions
    if !module.structs.is_empty() {
      self.line("; Struct definitions");
      for s in &module.structs {
        self.print_struct(s);
      }
      self.output.push('\n');
    }

    // Print external function declarations
    if !module.extern_funcs.is_empty() {
      self.line("; External functions");
      for ext in &module.extern_funcs {
        self.print_extern_func(ext);
      }
      self.output.push('\n');
    }

    // Print global variables
    if !module.globals.is_empty() {
      self.line("; Global variables");
      for global in &module.globals {
        self.print_global(global);
      }
      self.output.push('\n');
    }

    // Print function definitions
    for func in &module.functions {
      self.print_function(func, module);
      self.output.push('\n');
    }
  }

  fn print_struct(&mut self, s: &StructDef) {
    let fields: Vec<String> = s
      .fields
      .iter()
      .enumerate()
      .map(
        |(index, (name, ty))| match s.field_units.get(index).and_then(Option::as_ref) {
          // `field_units` stores the unit text as written, which may use the
          // bracketed form (`<bytes>`). Print the canonical form so the result
          // is a single token the parser can read back.
          Some(unit) => format!("{}: {} <{}>", name, ty, NormalizedUnit::parse(unit)),
          None => format!("{}: {}", name, ty),
        },
      )
      .collect();
    self.line(&format!(
      "%{} = type{} {{ {} }}",
      s.name,
      if s.word_aligned { " word-aligned" } else { "" },
      fields.join(", ")
    ));
  }

  fn print_extern_func(&mut self, ext: &ExternFunc) {
    let params: Vec<String> = ext.params.iter().map(|t| format!("{}", t)).collect();
    let variadic = if ext.variadic { ", ..." } else { "" };
    // The contract is printed only when present, so existing externs keep their
    // exact historical spelling (and therefore their round-trip hashes).
    let contract = match &ext.ffi_return {
      Some(spec) => format!(" [{}]", spec.render()),
      None => String::new(),
    };
    self.line(&format!(
      "declare @{}({}{}) -> {}{}",
      ext.name,
      params.join(", "),
      variadic,
      ext.return_type,
      contract
    ));
  }

  fn print_global(&mut self, global: &Global) {
    let linkage = match global.linkage {
      Linkage::Export => "export ",
      Linkage::Import => "import ",
      Linkage::Internal => "",
    };

    let init = match &global.initializer {
      Some(c) => format!(" = {}", Self::format_constant(c)),
      None => String::new(),
    };

    // The unit precedes the initialiser so that it lands in a token the parser
    // reads. Emitting it as a trailing `; unit:` comment loses it on reload.
    let unit = match &global.unit {
      Some(u) => format!(" <{}>", u),
      None => String::new(),
    };

    self.line(&format!(
      "{}@{}: {}{}{}",
      linkage, global.name, global.ty, unit, init
    ));
  }

  fn format_constant(c: &Constant) -> String {
    match c {
      Constant::Int(v) => format!("{}", v),
      Constant::Uint(v) => format!("{}u", v),
      // `{:?}` keeps the value a float on the way back: an integral float prints
      // as `2.0` instead of `2`, and `inf` / `NaN` are spellings `f64` parsing
      // accepts, so a deserialised global keeps its element type.
      Constant::Float(v) => format!("{:?}", v),
      Constant::Bool(v) => format!("{}", v),
      Constant::String(s) => format!("\"{}\"", s.escape_default()),
      Constant::Binary(bytes) => {
        let encoded: String = bytes.iter().map(|byte| format!("{:02X}", byte)).collect();
        format!("binary \"{}\"", encoded)
      }
      Constant::Null => "null".to_string(),
      Constant::Zero => "zeroinit".to_string(),
      Constant::Array(elems) => {
        let items: Vec<String> = elems.iter().map(Self::format_constant).collect();
        format!("[{}]", items.join(", "))
      }
      Constant::Struct(fields) => {
        let items: Vec<String> = fields
          .iter()
          .map(|(n, v)| format!("{}: {}", n, Self::format_constant(v)))
          .collect();
        format!("{{ {} }}", items.join(", "))
      }
      Constant::Variant {
        variant_type,
        fields,
      } => {
        let items: Vec<String> = fields
          .iter()
          .map(|(n, v)| format!("{}: {}", n, Self::format_constant(v)))
          .collect();
        format!("variant {} {{ {} }}", variant_type, items.join(", "))
      }
      // `optional none` / `optional some <const>` keeps an absent optional
      // distinguishable from a null pointer.
      Constant::Optional(None) => "optional none".to_string(),
      Constant::Optional(Some(value)) => {
        format!("optional some {}", Self::format_constant(value))
      }
    }
  }

  fn print_function(&mut self, func: &Function, module: &Module) {
    let linkage = match func.linkage {
      Linkage::Export => "export ",
      Linkage::Import => "import ",
      Linkage::Internal => "",
    };

    let params: Vec<String> = func
      .params
      .iter()
      .map(|p| {
        let unit = match &p.unit {
          Some(u) => format!(" <{}>", u),
          None => String::new(),
        };
        format!("{} {}: {}{}", p.value_id, p.name, p.ty, unit)
      })
      .collect();

    let ret_unit = match &func.return_unit {
      Some(u) => format!(" <{}>", u),
      None => String::new(),
    };

    self.line(&format!(
      "{}func @{}({}) -> {}{} {{",
      linkage,
      func.name,
      params.join(", "),
      func.return_type,
      ret_unit
    ));

    self.indent += 1;
    self.block_labels = Self::block_labels(func);
    for block in &func.blocks {
      self.print_block(block, func, module);
    }
    self.indent -= 1;

    self.line("}");
  }

  fn print_block(&mut self, block: &super::blocks::BasicBlock, func: &Function, module: &Module) {
    let label = match self.block_labels.get(&block.id) {
      Some(label) => label.clone(),
      None => block.name.clone(),
    };
    self.line(&format!("{}:", label));
    self.indent += 1;

    for inst in &block.instructions {
      self.print_instruction(inst, func, module);
    }

    self.indent -= 1;
  }

  fn print_instruction(&mut self, inst: &Instruction, func: &Function, module: &Module) {
    let s = self.format_instruction(inst, func, module);

    // Add variable name comment if available
    let comment = self.get_instruction_comment(inst, func);
    let line = if let Some(c) = comment {
      format!("{} ; {}", s, c)
    } else {
      s
    };
    self.line(&line);
  }

  /// Get a debug comment for an instruction showing variable names.
  fn get_instruction_comment(&self, inst: &Instruction, func: &Function) -> Option<String> {
    match inst {
      Instruction::Alloca { dst, .. } => {
        if let Some(info) = func.values.get(dst) {
          info.name.as_ref().map(|n| format!("var: {}", n))
        } else {
          None
        }
      }
      _ => None,
    }
  }

  fn format_instruction(&self, inst: &Instruction, func: &Function, module: &Module) -> String {
    match inst {
      // Arithmetic
      Instruction::Add { dst, lhs, rhs } => {
        format!("{} = add {}, {}", dst, lhs, rhs)
      }
      Instruction::Sub { dst, lhs, rhs } => {
        format!("{} = sub {}, {}", dst, lhs, rhs)
      }
      Instruction::PtrDiff { dst, lhs, rhs } => {
        format!("{} = ptrdiff {}, {}", dst, lhs, rhs)
      }
      Instruction::Mul { dst, lhs, rhs } => {
        format!("{} = mul {}, {}", dst, lhs, rhs)
      }
      Instruction::Div { dst, lhs, rhs } => {
        format!("{} = div {}, {}", dst, lhs, rhs)
      }
      Instruction::Rem { dst, lhs, rhs } => {
        format!("{} = rem {}, {}", dst, lhs, rhs)
      }
      Instruction::Neg { dst, src } => {
        format!("{} = neg {}", dst, src)
      }
      Instruction::CheckedAdd {
        dst,
        lhs,
        rhs,
        ty,
        parts,
      } => {
        format!(
          "{} = checked_add {} {}, {}, {}",
          dst,
          ty,
          lhs,
          rhs,
          format_parts(parts)
        )
      }
      Instruction::CheckedSub {
        dst,
        lhs,
        rhs,
        ty,
        parts,
      } => {
        format!(
          "{} = checked_sub {} {}, {}, {}",
          dst,
          ty,
          lhs,
          rhs,
          format_parts(parts)
        )
      }
      Instruction::CheckedMul {
        dst,
        lhs,
        rhs,
        ty,
        parts,
      } => {
        format!(
          "{} = checked_mul {} {}, {}, {}",
          dst,
          ty,
          lhs,
          rhs,
          format_parts(parts)
        )
      }
      Instruction::CheckedPow {
        dst,
        base,
        exp,
        ty,
        parts,
      } => {
        format!(
          "{} = checked_pow {} {}, {}, {}",
          dst,
          ty,
          base,
          exp,
          format_parts(parts)
        )
      }
      Instruction::Abs {
        dst,
        src,
        ty,
        parts,
      } => {
        format!("{} = abs {} {}, {}", dst, ty, src, format_parts(parts))
      }
      Instruction::CheckedNeg {
        dst,
        src,
        ty,
        parts,
      } => {
        format!(
          "{} = checked_neg {} {}, {}",
          dst,
          ty,
          src,
          format_parts(parts)
        )
      }
      Instruction::Pow { dst, base, exp } => {
        format!("{} = pow {}, {}", dst, base, exp)
      }
      Instruction::Dot { dst, lhs, rhs } => {
        format!("{} = dot {}, {}", dst, lhs, rhs)
      }

      Instruction::Determinant { dst, src, element } => {
        format!("{} = determinant {}, {}", dst, src, element)
      }

      Instruction::Inverse { dst, src, element } => {
        format!("{} = inverse {}, {}", dst, src, element)
      }

      // Bitwise
      Instruction::BitAnd { dst, lhs, rhs } => {
        format!("{} = bitand {}, {}", dst, lhs, rhs)
      }
      Instruction::BitOr { dst, lhs, rhs } => {
        format!("{} = bitor {}, {}", dst, lhs, rhs)
      }
      Instruction::BitXor { dst, lhs, rhs } => {
        format!("{} = bitxor {}, {}", dst, lhs, rhs)
      }
      Instruction::BitNot { dst, src } => {
        format!("{} = bitnot {}", dst, src)
      }
      Instruction::Shl { dst, lhs, rhs } => {
        format!("{} = shl {}, {}", dst, lhs, rhs)
      }
      Instruction::Shr { dst, lhs, rhs } => {
        format!("{} = shr {}, {}", dst, lhs, rhs)
      }
      Instruction::UShr { dst, lhs, rhs } => {
        format!("{} = ushr {}, {}", dst, lhs, rhs)
      }

      // Comparison
      Instruction::Eq { dst, lhs, rhs } => {
        format!("{} = eq {}, {}", dst, lhs, rhs)
      }
      Instruction::Ne { dst, lhs, rhs } => {
        format!("{} = ne {}, {}", dst, lhs, rhs)
      }
      Instruction::Lt { dst, lhs, rhs } => {
        format!("{} = lt {}, {}", dst, lhs, rhs)
      }
      Instruction::Le { dst, lhs, rhs } => {
        format!("{} = le {}, {}", dst, lhs, rhs)
      }
      Instruction::Gt { dst, lhs, rhs } => {
        format!("{} = gt {}, {}", dst, lhs, rhs)
      }
      Instruction::Ge { dst, lhs, rhs } => {
        format!("{} = ge {}, {}", dst, lhs, rhs)
      }

      // Logical
      Instruction::And { dst, lhs, rhs } => {
        format!("{} = and {}, {}", dst, lhs, rhs)
      }
      Instruction::Or { dst, lhs, rhs } => {
        format!("{} = or {}, {}", dst, lhs, rhs)
      }
      Instruction::Xor { dst, lhs, rhs } => {
        format!("{} = xor {}, {}", dst, lhs, rhs)
      }
      Instruction::Not { dst, src } => {
        format!("{} = not {}", dst, src)
      }

      // Memory
      Instruction::Alloca { dst, ty } => {
        format!("{} = alloca {}", dst, ty)
      }
      Instruction::Load { dst, ptr, ty } => {
        format!("{} = load {} {}", dst, ty, ptr)
      }
      Instruction::Store { val, ptr, ty } => {
        format!("store {}, {}, {}", val, ptr, ty)
      }
      Instruction::GetElementPtr { dst, base, indices } => {
        let idx_str: Vec<String> = indices.iter().map(|i| format!("{}", i)).collect();
        format!("{} = gep {}, {}", dst, base, idx_str.join(", "))
      }
      Instruction::GetFieldPtr {
        dst,
        base,
        struct_name,
        byte_offset,
      } => {
        format!(
          "{} = getfieldptr %{} {}, {}",
          dst, struct_name, base, byte_offset
        )
      }
      Instruction::PtrToInt { dst, src } => {
        format!("{} = ptrtoint {}", dst, src)
      }
      Instruction::IntToPtr { dst, src } => {
        format!("{} = inttoptr {}", dst, src)
      }
      Instruction::BoundsCheck {
        index,
        length,
        parts,
      } => {
        format!("boundscheck {}, {}, {}", index, length, format_parts(parts))
      }
      Instruction::ZeroCheck { operand, parts } => {
        format!("zerocheck {}, {}", operand, format_parts(parts))
      }
      Instruction::FailUnless { condition, parts } => {
        format!("failunless {}, {}", condition, format_parts(parts))
      }
      Instruction::TestBegin { suite, case } => {
        format!("testbegin \"{}\" \"{}\"", suite, case)
      }
      Instruction::TestFail {
        file,
        line,
        column,
        expected,
        found,
      } => {
        let expected = match expected {
          Some(v) => v.to_string(),
          None => "-".to_string(),
        };
        let found = match found {
          Some(v) => v.to_string(),
          None => "-".to_string(),
        };
        format!(
          "testfail \"{}\" {} {} {} {}",
          file, line, column, expected, found
        )
      }
      Instruction::TestEnd => "testend".to_string(),

      // Control flow
      Instruction::Br { target } => {
        format!("br {}", self.format_block_id(*target, func))
      }
      Instruction::CondBr {
        cond,
        then_block,
        else_block,
      } => {
        format!(
          "condbr {}, {}, {}",
          cond,
          self.format_block_id(*then_block, func),
          self.format_block_id(*else_block, func)
        )
      }
      Instruction::Ret { val } => {
        format!("ret {}", val)
      }
      Instruction::RetVoid => "ret void".to_string(),

      // Calls
      Instruction::Call {
        dst,
        func: func_ref,
        args,
        source_file,
        source_line,
        source_col,
      } => {
        let args_str: Vec<String> = args.iter().map(|a| format!("{}", a)).collect();
        let func_name = self.format_func_ref(func_ref, module);
        let mut base = format!("{} = call {}({})", dst, func_name, args_str.join(", "));

        if let Some(source) = format_source_suffix(source_file, source_line, source_col) {
          base.push_str(&source);
        }
        if let Some(comment) = self.get_constructor_comment(func_ref, module) {
          base.push_str(&format!(" ; {}", comment));
        }
        base
      }
      Instruction::CallVoid {
        func: func_ref,
        args,
        source_file,
        source_line,
        source_col,
      } => {
        let args_str: Vec<String> = args.iter().map(|a| format!("{}", a)).collect();
        let func_name = self.format_func_ref(func_ref, module);
        let mut base = format!("call {}({})", func_name, args_str.join(", "));

        if let Some(source) = format_source_suffix(source_file, source_line, source_col) {
          base.push_str(&source);
        }
        if let Some(comment) = self.get_constructor_comment(func_ref, module) {
          base.push_str(&format!(" ; {}", comment));
        }
        base
      }
      Instruction::CallIndirect {
        dst,
        func_ptr,
        args,
        source_file,
        source_line,
        source_col,
      } => {
        let args_str: Vec<String> = args.iter().map(|a| format!("{}", a)).collect();
        let mut base = format!(
          "{} = callindirect {}({})",
          dst,
          func_ptr,
          args_str.join(", ")
        );
        if let Some(source) = format_source_suffix(source_file, source_line, source_col) {
          base.push_str(&source);
        }
        base
      }
      Instruction::FnAddr { dst, func } => {
        format!("{} = fnaddr {}", dst, self.format_func_ref(func, module))
      }

      // Type conversions
      Instruction::Trunc { dst, src, to_ty } => {
        format!("{} = trunc {} to {}", dst, src, to_ty)
      }
      Instruction::SExt { dst, src, to_ty } => {
        format!("{} = sext {} to {}", dst, src, to_ty)
      }
      Instruction::ZExt { dst, src, to_ty } => {
        format!("{} = zext {} to {}", dst, src, to_ty)
      }
      Instruction::FpToSi { dst, src, to_ty } => {
        format!("{} = fptosi {} to {}", dst, src, to_ty)
      }
      Instruction::FpToUi { dst, src, to_ty } => {
        format!("{} = fptoui {} to {}", dst, src, to_ty)
      }
      Instruction::SiToFp { dst, src, to_ty } => {
        format!("{} = sitofp {} to {}", dst, src, to_ty)
      }
      Instruction::UiToFp { dst, src, to_ty } => {
        format!("{} = uitofp {} to {}", dst, src, to_ty)
      }
      Instruction::FpTrunc { dst, src, to_ty } => {
        format!("{} = fptrunc {} to {}", dst, src, to_ty)
      }
      Instruction::FpExt { dst, src, to_ty } => {
        format!("{} = fpext {} to {}", dst, src, to_ty)
      }
      Instruction::Bitcast { dst, src, to_ty } => {
        format!("{} = bitcast {} to {}", dst, src, to_ty)
      }

      // Constants
      Instruction::ConstInt { dst, ty, val } => {
        format!("{} = const {} {}", dst, ty, val)
      }
      Instruction::ConstUint { dst, ty, val } => {
        format!("{} = const {} {}u", dst, ty, val)
      }
      Instruction::ConstFloat { dst, ty, val } => {
        format!("{} = const {} {}", dst, ty, val)
      }
      Instruction::ConstBool { dst, val } => {
        format!("{} = const bool {}", dst, val)
      }
      Instruction::ConstString { dst, val } => {
        format!("{} = const text \"{}\"", dst, val.escape_default())
      }
      Instruction::ConstNull { dst } => {
        format!("{} = const ptr null", dst)
      }

      // Global access
      Instruction::GlobalAddr { dst, global } => {
        let name = match module.global(*global) {
          Some(g) => g.name.as_str(),
          None => crate::ice!("GlobalAddr references unknown global id {}", global),
        };
        format!("{} = globaladdr @{}", dst, name)
      }

      // String ops
      Instruction::Concat { dst, lhs, rhs } => {
        format!("{} = concat {}, {}", dst, lhs, rhs)
      }
      Instruction::TextCopy { dst, src } => {
        format!("{} = textcopy {}", dst, src)
      }
      Instruction::DeepCopy { dst, src } => {
        format!("{} = deepcopy {}", dst, src)
      }
      Instruction::Move { dst, src } => {
        format!("{} = move {}", dst, src)
      }
      Instruction::Destroy { value, ty } => {
        format!("destroy {}, {}", value, ty)
      }
      Instruction::CleanupRegister { value, ty } => {
        format!("cleanupregister {}, {}", value, ty)
      }
      Instruction::CleanupRelease { value } => {
        format!("cleanuprelease {}", value)
      }

      // Lexicon ops (LDP-0005 §3.7, §4.3)
      Instruction::LexiconInit { dst } => {
        format!("{} = lexinit", dst)
      }
      Instruction::LexiconGet {
        dst,
        container,
        key,
        value_ty,
      } => {
        format!("{} = lexget {}, {}, {}", dst, container, key, value_ty)
      }
      Instruction::LexiconExists {
        dst,
        container,
        key,
        value_ty,
      } => {
        format!("{} = lexexists {}, {}, {}", dst, container, key, value_ty)
      }
      Instruction::LexiconSet {
        dst,
        container,
        key,
        value,
        value_ty,
      } => {
        format!(
          "{} = lexset {}, {}, {}, {}",
          dst, container, key, value, value_ty
        )
      }
      Instruction::LexiconRemove {
        dst,
        container,
        key,
        value_ty,
      } => {
        format!("{} = lexremove {}, {}, {}", dst, container, key, value_ty)
      }
      Instruction::LexiconElements { dst, container } => {
        format!("{} = lexelements {}", dst, container)
      }
      Instruction::LexiconSlotCount { dst, container } => {
        format!("{} = lexslots {}", dst, container)
      }
      Instruction::LexiconEntryAt {
        dst,
        container,
        slot,
        value_ty,
      } => {
        format!("{} = lexentryat {}, {}, {}", dst, container, slot, value_ty)
      }
      Instruction::LexiconCopy {
        dst,
        container,
        value_ty,
      } => {
        format!("{} = lexcopy {}, {}", dst, container, value_ty)
      }
      Instruction::LexiconEqual {
        dst,
        lhs,
        rhs,
        value_ty,
      } => {
        format!("{} = lexequal {}, {}, {}", dst, lhs, rhs, value_ty)
      }

      // Struct ops
      Instruction::BuildStruct {
        dst,
        struct_name,
        fields,
      } => {
        let fields_str: Vec<String> = fields.iter().map(|f| format!("{}", f)).collect();
        format!(
          "{} = buildstruct %{} {{ {} }}",
          dst,
          struct_name,
          fields_str.join(", ")
        )
      }

      Instruction::ExtractArrayElement {
        dst,
        src,
        index,
        element_ty,
      } => {
        format!(
          "{} = extractarrayelem {}, {}, {}",
          dst, src, index, element_ty
        )
      }
      Instruction::ExtractField {
        dst,
        src,
        struct_name,
        field_index,
      } => {
        format!(
          "{} = extractfield %{} {}, {}",
          dst, struct_name, src, field_index
        )
      }
      Instruction::InsertField {
        dst,
        src,
        struct_name,
        field_index,
        val,
      } => {
        format!(
          "{} = insertfield %{} {}, {}, {}",
          dst, struct_name, src, field_index, val
        )
      }
      Instruction::StructFieldPtr {
        dst,
        struct_ptr,
        struct_name,
        field_name,
      } => {
        format!(
          "{} = fieldptr %{} {}, {}",
          dst, struct_name, struct_ptr, field_name
        )
      }

      // Unit assertions
      Instruction::AssertUnit { val, expected } => {
        format!("assertunit {}, <{}>", val, expected)
      }

      // Optional ops
      Instruction::Some { dst, value } => {
        format!("{} = some {}", dst, value)
      }
      Instruction::None { dst } => {
        format!("{} = none", dst)
      }
      Instruction::UnwrapOptional {
        dst,
        src,
        struct_name,
        parts,
      } => {
        format!(
          "{} = unwrapoptional %{} {}, {}",
          dst,
          struct_name,
          src,
          format_parts(parts)
        )
      }

      // Error stack ops
      Instruction::PushError { message } => {
        format!("pusherror {}", message)
      }
      Instruction::PopError { dst } => {
        format!("{} = poperror", dst)
      }
      Instruction::ErrorCount { dst } => {
        format!("{} = errorcount", dst)
      }
      Instruction::DrainErrors {
        to_stderr,
        prefix,
        timestamp,
      } => {
        let target = if *to_stderr { "stderr" } else { "stdout" };
        let mut out = format!("drainerrors {}", target);
        if let Some(p) = prefix {
          out.push_str(&format!(" prefix \"{}\"", p.escape_default()));
        }
        if *timestamp {
          out.push_str(" ts");
        }
        out
      }
    }
  }

  /// Assign a unique text label to every block in `func`.
  ///
  /// Block labels are the only way the text format refers to a block, so two
  /// blocks with the same name (which nested `when`/`if` lowering can produce)
  /// would otherwise collapse into one block when the text is parsed again.
  /// The first occurrence keeps the plain name; later occurrences gain a
  /// numeric suffix.
  fn block_labels(func: &Function) -> std::collections::HashMap<BlockId, String> {
    use std::collections::{HashMap, HashSet};

    let mut counts: HashMap<&str, usize> = HashMap::new();
    for block in &func.blocks {
      *counts.entry(block.name.as_str()).or_insert(0) += 1;
    }

    let mut labels = HashMap::new();
    let mut used: HashSet<String> = HashSet::new();
    let mut seen: HashMap<&str, usize> = HashMap::new();

    for block in &func.blocks {
      let mut label = if counts[block.name.as_str()] == 1 {
        block.name.clone()
      } else {
        let occurrence = seen.entry(block.name.as_str()).or_insert(0);
        *occurrence += 1;
        format!("{}.{}", block.name, occurrence)
      };

      // Guard against a pre-existing name that already matches a generated
      // suffix (for example a block literally named `when.body.1`).
      let mut suffix = 2;
      while used.contains(&label) {
        label = format!("{}.{}", block.name, suffix);
        suffix += 1;
      }

      used.insert(label.clone());
      labels.insert(block.id, label);
    }

    labels
  }

  fn format_block_id(&self, id: BlockId, func: &Function) -> String {
    if let Some(label) = self.block_labels.get(&id) {
      return format!("%{}", label);
    }
    match func.block(id) {
      Some(block) => format!("%{}", block.name),
      None => crate::ice!("BlockId {} not found in function '{}'", id, func.name),
    }
  }
}

/// Format an optional call source location as ` at "file" line col`.
fn format_source_suffix(
  source_file: &Option<String>,
  source_line: &Option<i64>,
  source_col: &Option<i64>,
) -> Option<String> {
  match (source_file, source_line, source_col) {
    (Some(file), Some(line), Some(col)) => Some(format!(
      " at \"{}\" {} {}",
      file.escape_default(),
      line,
      col
    )),
    _ => None,
  }
}

/// Format a trap message's render spec as a bracketed part list.
/// `Text` parts become quoted strings; `Value` parts become `%N` operands.
fn format_parts(parts: &[RenderPart]) -> String {
  let items: Vec<String> = parts
    .iter()
    .map(|part| match part {
      RenderPart::Text(s) => format!("\"{}\"", s.escape_default()),
      RenderPart::Value(id) => format!("{}", id),
    })
    .collect();
  format!("[{}]", items.join(", "))
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::ir::builder::IrBuilder;
  use crate::ir::function::Linkage;
  use crate::ir::types::IrType;

  #[test]
  fn test_print_simple_function() {
    let mut builder = IrBuilder::new("test");
    builder.add_stdlib_externs();
    builder.start_function("main", IrType::Void, Linkage::Export);
    let s = builder.const_string("Hello, World!");
    builder.call_void_named("puts", vec![s]);
    builder.ret_void();

    let module = builder.build();
    let output = print_module(&module);

    assert!(output.contains("func @main"));
    assert!(output.contains("const text"));
    assert!(output.contains("call @puts"));
    assert!(output.contains("ret void"));
  }
}
