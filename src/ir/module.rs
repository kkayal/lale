//! IR Module
//!
//! The module is the top-level container for an IR program. It holds all
//! functions, global variables, type definitions, and external declarations.

use super::function::{ExternFunc, Function, Linkage};
use super::types::IrType;
use super::values::{FuncId, GlobalId};
use crate::error::{CompileResult, IrError};
use crate::types::NormalizedUnit;
use std::collections::HashMap;

/// A constant value for global variable initialization.
#[derive(Debug, Clone)]
pub enum Constant {
  /// Signed integer
  Int(i64),
  /// Unsigned integer
  Uint(u64),
  /// Floating point
  Float(f64),
  /// Boolean
  Bool(bool),
  /// String literal
  String(String),
  /// Raw byte-literal data (materialised in static storage)
  Binary(Vec<u8>),
  /// Null pointer
  Null,
  /// Array of constants
  Array(Vec<Constant>),
  /// Struct literal
  Struct(Vec<(String, Constant)>),
  /// A compile-time enum value (LDP-0003 §2.1.6).
  ///
  /// An enum's storage is a flat block of 8-byte words: word 0 is the
  /// discriminant and the payload follows. The value names the *variant's*
  /// struct type (for example `Thing__Named`) so the materialiser can lay it
  /// out with the variant's own field offsets; storing that value into an
  /// enum-typed slot copies exactly those words.
  Variant {
    /// The variant's struct type, for example `Thing__Named`.
    variant_type: String,
    /// Field values by name, including `__discriminant`.
    fields: Vec<(String, Constant)>,
  },
  /// A compile-time optional (`T?`, LDP-0003 §2.1.6).
  ///
  /// `Some` carries the payload; `None` is `nothing`. The IR lays an optional out
  /// as `{ is_present: bool, value: T }`, so materialisation builds a
  /// `Value::Optional` and the normal store writes the tag and the payload.
  Optional(Option<Box<Constant>>),
  /// Zero-initialized (all bytes zero)
  Zero,
}

/// A global variable.
#[derive(Debug, Clone)]
pub struct Global {
  /// Unique identifier
  pub id: GlobalId,
  /// Variable name
  pub name: String,
  /// Type
  pub ty: IrType,
  /// Optional physical unit
  pub unit: Option<NormalizedUnit>,
  /// Optional initializer
  pub initializer: Option<Constant>,
  /// Linkage
  pub linkage: Linkage,
}

impl Global {
  /// Create a new global variable.
  pub fn new(id: GlobalId, name: impl Into<String>, ty: IrType, linkage: Linkage) -> Self {
    Global {
      id,
      name: name.into(),
      ty,
      unit: None,
      initializer: None,
      linkage,
    }
  }

  /// Set the initializer.
  pub fn with_initializer(mut self, init: Constant) -> Self {
    self.initializer = Some(init);
    self
  }

  /// Set the physical unit.
  pub fn with_unit(mut self, unit: NormalizedUnit) -> Self {
    self.unit = Some(unit);
    self
  }
}

/// A struct type definition.
#[derive(Debug, Clone)]
pub struct StructDef {
  /// Struct name
  pub name: String,
  /// Fields: (name, type)
  pub fields: Vec<(String, IrType)>,
  /// Physical unit of each field (parallel to `fields`; `None` if unitless).
  pub field_units: Vec<Option<String>>,
  /// Place every field on an eight-byte boundary, ignoring its natural
  /// alignment.
  ///
  /// An enum variant struct sets this: the enum's register value is a fixed slot
  /// of eight-byte words, so a payload field must start on a word boundary or the
  /// slot cannot represent it (T-044). Ordinary structs keep their natural
  /// (AAPCS64) layout.
  pub word_aligned: bool,
}

impl StructDef {
  /// Create a new struct definition.
  pub fn new(name: impl Into<String>) -> Self {
    StructDef {
      name: name.into(),
      fields: Vec::new(),
      field_units: Vec::new(),
      word_aligned: false,
    }
  }

  /// Add a unitless field to this struct.
  pub fn add_field(&mut self, name: impl Into<String>, ty: IrType) {
    self.fields.push((name.into(), ty));
    self.field_units.push(None);
  }

  /// Add a field with an optional physical unit.
  ///
  /// `field_units` is parallel to `fields`, so every field must append exactly
  /// one entry to each. Callers that have no unit use [`Self::add_field`].
  pub fn add_field_with_unit(&mut self, name: impl Into<String>, ty: IrType, unit: Option<String>) {
    self.fields.push((name.into(), ty));
    self.field_units.push(unit);
  }

  /// Get the index of a field by name.
  pub fn field_index(&self, name: &str) -> Option<usize> {
    self.fields.iter().position(|(n, _)| n == name)
  }

  /// Get the type of a field by name.
  pub fn field_type(&self, name: &str) -> Option<&IrType> {
    self.fields.iter().find(|(n, _)| n == name).map(|(_, t)| t)
  }
}

/// The top-level IR module.
#[derive(Debug, Clone)]
pub struct Module {
  /// Module name
  pub name: String,
  /// Global variables
  pub globals: Vec<Global>,
  /// Function definitions
  pub functions: Vec<Function>,
  /// Struct type definitions
  pub structs: Vec<StructDef>,
  /// External function declarations
  pub extern_funcs: Vec<ExternFunc>,
  /// Function name to ID mapping
  func_map: HashMap<String, FuncId>,
  /// Global name to ID mapping
  global_map: HashMap<String, GlobalId>,
  /// Struct name to index mapping
  struct_map: HashMap<String, usize>,
  /// Next function ID
  next_func_id: u32,
  /// Next global ID
  next_global_id: u32,
}

impl Module {
  /// Create a new module with no pre-registered definitions.
  pub fn new_empty(name: impl Into<String>) -> Self {
    Module {
      name: name.into(),
      globals: Vec::new(),
      functions: Vec::new(),
      structs: Vec::new(),
      extern_funcs: Vec::new(),
      func_map: HashMap::new(),
      global_map: HashMap::new(),
      struct_map: HashMap::new(),
      next_func_id: 0,
      next_global_id: 0,
    }
  }

  /// Create a new module with no pre-registered definitions.
  ///
  /// `str` and any other builtin types are **not** registered here; they come
  /// from `builtins.lale` (loaded via `IrGenerator::load_builtins_into_module`),
  /// which is the single source of truth for the `str` layout.
  pub fn new(name: impl Into<String>) -> Self {
    Module::new_empty(name)
  }

  /// Add a function to this module.
  pub fn add_function(
    &mut self,
    name: impl Into<String>,
    return_type: IrType,
    linkage: Linkage,
  ) -> FuncId {
    let name = name.into();
    let id = FuncId::new(self.next_func_id);
    self.next_func_id += 1;

    let func = Function::new(id, name.clone(), return_type, linkage);
    self.func_map.insert(name, id);
    self.functions.push(func);
    id
  }

  /// Get a function by ID.
  pub fn function(&self, id: FuncId) -> Option<&Function> {
    self.functions.iter().find(|f| f.id == id)
  }

  /// Get a mutable function by ID.
  pub fn function_mut(&mut self, id: FuncId) -> Option<&mut Function> {
    self.functions.iter_mut().find(|f| f.id == id)
  }

  /// Get a function by ID, returning a Result for error propagation.
  pub fn try_function(&self, id: FuncId) -> CompileResult<&Function> {
    self.function(id).ok_or_else(|| {
      IrError::FunctionNotFound {
        id: format!("{:?}", id),
      }
      .into()
    })
  }

  /// Get a mutable function by ID, returning a Result for error propagation.
  pub fn try_function_mut(&mut self, id: FuncId) -> CompileResult<&mut Function> {
    self.function_mut(id).ok_or_else(|| {
      IrError::FunctionNotFound {
        id: format!("{:?}", id),
      }
      .into()
    })
  }

  /// Get a function by name.
  pub fn function_by_name(&self, name: &str) -> Option<&Function> {
    self.func_map.get(name).and_then(|id| self.function(*id))
  }

  /// Get a mutable function by name.
  pub fn function_by_name_mut(&mut self, name: &str) -> Option<&mut Function> {
    if let Some(&id) = self.func_map.get(name) {
      self.function_mut(id)
    } else {
      None
    }
  }

  /// Check if a function name is a struct constructor.
  pub fn is_struct_constructor(&self, func_name: &str) -> bool {
    self.struct_map.contains_key(func_name)
  }

  /// Add a global variable.
  pub fn add_global(&mut self, name: impl Into<String>, ty: IrType, linkage: Linkage) -> GlobalId {
    let name = name.into();
    let id = GlobalId::new(self.next_global_id);
    self.next_global_id += 1;

    let global = Global::new(id, name.clone(), ty, linkage);
    self.global_map.insert(name, id);
    self.globals.push(global);
    id
  }

  /// Get a global by ID.
  pub fn global(&self, id: GlobalId) -> Option<&Global> {
    self.globals.iter().find(|g| g.id == id)
  }

  /// Get a mutable global by ID.
  pub fn global_mut(&mut self, id: GlobalId) -> Option<&mut Global> {
    self.globals.iter_mut().find(|g| g.id == id)
  }

  /// Get a global by name.
  pub fn global_by_name(&self, name: &str) -> Option<&Global> {
    self.global_map.get(name).and_then(|id| self.global(*id))
  }

  /// Look up a global ID by name.
  pub fn global_id(&self, name: &str) -> Option<GlobalId> {
    self.global_map.get(name).copied()
  }

  /// Look up a function ID by name.
  pub fn func_id(&self, name: &str) -> Option<FuncId> {
    self.func_map.get(name).copied()
  }

  /// Get the next function ID counter value.
  pub fn get_next_func_id(&self) -> u32 {
    self.next_func_id
  }

  /// Set the next function ID counter value (used when merging modules).
  pub fn set_next_func_id(&mut self, id: u32) {
    self.next_func_id = id;
  }

  /// Increment and get the next function ID (returns current value, then increments).
  pub fn alloc_func_id(&mut self) -> FuncId {
    let id = FuncId::new(self.next_func_id);
    self.next_func_id += 1;
    id
  }

  /// Register a function in the func_map with a specific ID (used when merging modules).
  pub fn register_func(&mut self, name: String, id: FuncId) {
    self.func_map.insert(name, id);
  }

  /// Add a struct definition.
  pub fn add_struct(&mut self, def: StructDef) {
    let name = def.name.clone();
    let index = self.structs.len();
    self.struct_map.insert(name, index);
    self.structs.push(def);
  }

  /// Get a struct definition by name.
  pub fn struct_def(&self, name: &str) -> Option<&StructDef> {
    self.struct_map.get(name).map(|&i| &self.structs[i])
  }

  /// Add an external function declaration.
  pub fn add_extern_func(&mut self, func: ExternFunc) {
    self.extern_funcs.push(func);
  }

  /// Mutably borrow an external function declaration by name.
  pub fn extern_func_mut(&mut self, name: &str) -> Option<&mut ExternFunc> {
    self.extern_funcs.iter_mut().find(|func| func.name == name)
  }

  /// Check if an external function exists.
  pub fn has_extern_func(&self, name: &str) -> bool {
    self.extern_funcs.iter().any(|f| f.name == name)
  }

  /// Get an external function by name.
  pub fn extern_func(&self, name: &str) -> Option<&ExternFunc> {
    self.extern_funcs.iter().find(|f| f.name == name)
  }

  /// Add standard library external functions (hooks).
  ///
  /// These are user-replaceable hooks that enable no-std support. In default mode,
  /// they are linked against libc. In no-std mode, the user must provide implementations.
  ///
  /// **I/O Hooks:**
  /// - `write(fd, ptr, count)` - POSIX write syscall (fd=1 stdout, fd=2 stderr)
  ///
  /// **Runtime Hooks:**
  /// - `write(fd, ptr, count)` - POSIX write syscall (fd=1 stdout, fd=2 stderr)
  /// - `__lale_exit(code)` - program termination
  /// - `pow(base, exp)` - floating-point exponentiation (libc pow)
  /// - `__lale_malloc_u64(size)` - dynamic memory allocation
  /// - `__lale_free_pointer(ptr)` - dynamic memory deallocation
  ///
  /// Names use qualified function naming (simple_name + "_" + param_types)
  /// to match the symbols exported by the stdlib archive (std.a).
  ///
  /// All type-to-string conversions are generated by builtins.lale.
  /// The extern list is manually maintained; it changes infrequently.
  pub fn add_stdlib_externs(&mut self) {
    // Note: The text struct is defined in builtins.lale (loaded separately),
    // not here. Externs only declare C ABI functions with raw pointers/scalars.

    // ========== I/O Hooks ==========

    // POSIX write syscall — used for stdout (fd=1), stderr (fd=2), and file I/O.
    // Replaces the 4 legacy handlers (__lale_write_stdout/stderr/error/alert_pointer_i64).
    self.add_extern_func(ExternFunc::new(
      "write",
      vec![IrType::I32, IrType::ptr(IrType::I8), IrType::I64],
      IrType::I64,
    ));

    // ========== Runtime Hooks ==========

    // Exit program hook
    self.add_extern_func(ExternFunc::new(
      "__lale_exit",
      vec![IrType::I32],
      IrType::Void,
    ));

    // Floating-point exponentiation hook
    self.add_extern_func(ExternFunc::new(
      "pow",
      vec![IrType::F64, IrType::F64],
      IrType::F64,
    ));

    // Memory allocation hook (u64 parameter to match stdlib export)
    self.add_extern_func(ExternFunc::new(
      "__lale_malloc_u64",
      vec![IrType::U64],
      IrType::ptr(IrType::I8),
    ));

    // Memory deallocation hook
    self.add_extern_func(ExternFunc::new(
      "__lale_free_pointer",
      vec![IrType::ptr(IrType::I8)],
      IrType::Void,
    ));

    // Runtime timestamp hook (ISO-8601 UTC)
    self.add_extern_func(ExternFunc::new(
      "__lale_timestamp",
      vec![],
      IrType::struct_ref("text"),
    ));

    // Runtime log-level threshold hook (0=off, 1=alert, 2=warn, 3=log)
    self.add_extern_func(ExternFunc::new("__lale_log_level", vec![], IrType::I32));

    // ========== Type-to-String Conversion Functions ==========
    // The integer/boolean/character conversions are exported from builtins.lale;
    // the f64 conversion is handled by the interpreter (src/interpreter.rs
    // call_extern) because shortest round-trip formatting (Ryu) needs 128-bit
    // arithmetic Lale cannot express. The list is manually maintained
    // and changes infrequently (only when new integer/float types are added).

    self.add_extern_func(ExternFunc::new(
      "__lale_i32_to_str_i32",
      vec![IrType::I32],
      IrType::struct_ref("text"),
    ));

    self.add_extern_func(ExternFunc::new(
      "__lale_i64_to_str_i64",
      vec![IrType::I64],
      IrType::struct_ref("text"),
    ));

    self.add_extern_func(ExternFunc::new(
      "__lale_u64_to_str_u64",
      vec![IrType::U64],
      IrType::struct_ref("text"),
    ));

    self.add_extern_func(ExternFunc::new(
      "__lale_f64_to_str_f64",
      vec![IrType::F64],
      IrType::struct_ref("text"),
    ));

    // ========== Output Formatting Hooks (LDP-0014) ==========
    // One entry per value category. Each takes the value (or text/binary
    // pointer pair), the packed format flags, and the computed width, places,
    // significant, limit, and group parameters. The interpreter implements them
    // in `output_format.rs`; the exact ABI names belong to the ABI appendix.

    let spec_tail = || {
      vec![
        IrType::U32,
        IrType::U32,
        IrType::U32,
        IrType::U32,
        IrType::U32,
        IrType::U32,
      ]
    };

    for (name, value_type) in [
      ("__lale_format_i64", IrType::I64),
      ("__lale_format_u64", IrType::U64),
      ("__lale_format_f64", IrType::F64),
      ("__lale_format_bool", IrType::Bool),
      ("__lale_format_char", IrType::U32),
      ("__lale_format_byte", IrType::Byte),
      ("__lale_format_pointer", IrType::U64),
    ] {
      let mut params = vec![value_type];
      params.extend(spec_tail());
      self.add_extern_func(ExternFunc::new(name, params, IrType::struct_ref("text")));
    }

    let mut text_params = vec![IrType::struct_ref("text")];
    text_params.extend(spec_tail());
    self.add_extern_func(ExternFunc::new(
      "__lale_format_text",
      text_params,
      IrType::struct_ref("text"),
    ));

    let mut binary_params = vec![IrType::struct_ref("binary")];
    binary_params.extend(spec_tail());
    self.add_extern_func(ExternFunc::new(
      "__lale_format_binary",
      binary_params,
      IrType::struct_ref("text"),
    ));

    self.add_extern_func(ExternFunc::new(
      "__lale_escape_text_field",
      vec![IrType::struct_ref("text")],
      IrType::struct_ref("text"),
    ));
  }

  /// Is the module well-formed?
  pub fn validate(&self) -> Vec<String> {
    let mut errors = Vec::new();

    for func in &self.functions {
      if !func.is_well_formed() {
        errors.push(format!("Function '{}' has unterminated blocks", func.name));
      }
    }

    errors
  }
}

/// Computed ABI layout of a struct: per-field byte offsets, total size, and
/// natural alignment (LDP-0003 §4.2.3 / §4.2.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructLayout {
  /// Byte offset of each field, parallel to `StructDef::fields`.
  pub offsets: Vec<u64>,
  /// Total size in bytes, including trailing padding to the alignment.
  pub size: u64,
  /// Natural alignment in bytes.
  pub align: u64,
}

/// Round `value` up to the next multiple of `align` (a power of two).
pub(crate) fn align_up(value: u64, align: u64) -> u64 {
  if align <= 1 {
    value
  } else {
    (value + align - 1) & !(align - 1)
  }
}

impl Module {
  /// Compute the ABI layout of the named struct: field offsets (with padding),
  /// total size, and alignment, recursively through nested structs.
  pub fn struct_layout(&self, name: &str) -> Option<StructLayout> {
    self.struct_layout_inner(name, &mut Vec::new())
  }

  fn struct_layout_inner(&self, name: &str, stack: &mut Vec<String>) -> Option<StructLayout> {
    // Guard against a by-value recursive struct definition.
    if stack.iter().any(|n| n == name) {
      return None;
    }
    let def = self.struct_def(name)?;
    stack.push(name.to_string());
    let mut offsets = Vec::with_capacity(def.fields.len());
    let mut offset = 0u64;
    let mut align = 1u64;
    for (_, field_type) in &def.fields {
      let natural_align = self.type_align_inner(field_type, stack)?;
      // An enum variant payload field starts on a word boundary, so the enum's
      // eight-byte-word slot can represent it (T-044).
      let field_align = if def.word_aligned {
        natural_align.max(8)
      } else {
        natural_align
      };
      align = align.max(field_align);
      offset = align_up(offset, field_align);
      offsets.push(offset);
      offset = offset.checked_add(self.type_size_inner(field_type, stack)?)?;
    }
    stack.pop();
    Some(StructLayout {
      offsets,
      size: align_up(offset, align),
      align,
    })
  }

  /// Size in bytes of an IR type using the ABI layout (module-aware for structs).
  pub fn type_size(&self, ty: &IrType) -> Option<u64> {
    self.type_size_inner(ty, &mut Vec::new())
  }

  /// Natural alignment in bytes of an IR type using the ABI layout.
  pub fn type_align(&self, ty: &IrType) -> Option<u64> {
    self.type_align_inner(ty, &mut Vec::new())
  }

  /// Byte offset of the payload (field 1) of `{ is_present: bool, value: T }`.
  ///
  /// `bool` occupies 1 byte, so the payload begins at `align_up(1, align(T))`.
  pub fn optional_payload_offset(&self, inner: &IrType) -> Option<u64> {
    let align = self.type_align_inner(inner, &mut Vec::new())?;
    Some(align_up(1, align))
  }

  fn type_size_inner(&self, ty: &IrType, stack: &mut Vec<String>) -> Option<u64> {
    Some(match ty {
      IrType::Void => 0,
      IrType::Bool | IrType::I8 | IrType::U8 | IrType::Byte => 1,
      IrType::I16 | IrType::U16 | IrType::F16 => 2,
      IrType::I32 | IrType::U32 | IrType::F32 | IrType::Char => 4,
      IrType::I64 | IrType::U64 | IrType::F64 | IrType::Ptr(_) => 8,
      // A function pointer is one code-pointer word (T-023).
      IrType::Fn { .. } => 8,
      // A reference is an 8-byte pointer: it points at a descriptor copy for
      // count-carrying targets or at the origin storage slot for storage targets
      // (LDP-0003 §3.1.4, LDP-0013 §3.1.4).
      IrType::Reference { .. } => 8,
      // `{ is_present: bool, value: T }` with AAPCS64 packing (§2): `bool` is
      // 1 byte, `value` is aligned to `T`, and the whole optional is rounded
      // up to `T`'s alignment.
      IrType::Optional(inner) => {
        let inner_align = self.type_align_inner(inner, stack)?;
        let inner_size = self.type_size_inner(inner, stack)?;
        let payload_offset = align_up(1, inner_align);
        align_up(payload_offset + inner_size, inner_align)
      }
      IrType::DynamicArray { rank, .. } => crate::ir::dynamic_array_descriptor_size(*rank)? as u64,
      IrType::Lexicon { .. } => 56,
      IrType::Array { element, size } => self.type_size_inner(element, stack)? * *size,
      IrType::Struct { name } => self.struct_layout_inner(name, stack)?.size,
    })
  }

  fn type_align_inner(&self, ty: &IrType, stack: &mut Vec<String>) -> Option<u64> {
    Some(match ty {
      IrType::Void | IrType::Bool | IrType::I8 | IrType::U8 | IrType::Byte => 1,
      IrType::I16 | IrType::U16 | IrType::F16 => 2,
      IrType::I32 | IrType::U32 | IrType::F32 | IrType::Char => 4,
      IrType::I64 | IrType::U64 | IrType::F64 | IrType::Ptr(_) => 8,
      IrType::Fn { .. } => 8,
      IrType::Reference { .. } => 8,
      IrType::Optional(inner) => self.type_align_inner(inner, stack)?,
      IrType::DynamicArray { .. } => 8,
      IrType::Lexicon { .. } => 8,
      IrType::Array { element, .. } => self.type_align_inner(element, stack)?,
      IrType::Struct { name } => self.struct_layout_inner(name, stack)?.align,
    })
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_struct_layout_alignment_and_padding() {
    let mut module = Module::new("t");
    let mut s = StructDef::new("Inner");
    s.add_field("a", IrType::I8);
    s.add_field("b", IrType::I64);
    module.add_struct(s);
    let layout = module.struct_layout("Inner").expect("layout");
    assert_eq!(layout.offsets, vec![0, 8]);
    assert_eq!(layout.size, 16);
    assert_eq!(layout.align, 8);
  }

  #[test]
  fn test_struct_layout_inline_array_field() {
    let mut module = Module::new("t");
    let mut s = StructDef::new("S");
    s.add_field("tag", IrType::I8);
    s.add_field("vals", IrType::array(IrType::I32, 3));
    module.add_struct(s);
    let layout = module.struct_layout("S").expect("layout");
    assert_eq!(layout.offsets, vec![0, 4]);
    assert_eq!(layout.size, 16);
    assert_eq!(layout.align, 4);
  }

  #[test]
  fn test_struct_layout_dynamic_array_field_rank_one() {
    let mut module = Module::new("t");
    let mut s = StructDef::new("S");
    s.add_field("tag", IrType::I8);
    s.add_field("items", IrType::dynamic_array(IrType::I32, 1));
    s.add_field("tail", IrType::I8);
    module.add_struct(s);
    let layout = module.struct_layout("S").expect("layout");
    // i8 @0; a descriptor aligns to 8 and occupies its four words (32 bytes);
    // the trailing i8 lands at 40 and the struct rounds up to 8.
    assert_eq!(layout.offsets, vec![0, 8, 40]);
    assert_eq!(layout.size, 48);
    assert_eq!(layout.align, 8);
  }

  #[test]
  fn test_struct_layout_dynamic_array_field_rectangular_rank() {
    let mut module = Module::new("t");
    let mut s = StructDef::new("S");
    s.add_field("grid", IrType::dynamic_array(IrType::I32, 2));
    s.add_field("cube", IrType::dynamic_array(IrType::F64, 3));
    module.add_struct(s);
    let layout = module.struct_layout("S").expect("layout");
    // A rectangular rank `r` descriptor is `2 + rank` words: rank 2 is four
    // words (32 bytes) and rank 3 is five (40 bytes).
    assert_eq!(layout.offsets, vec![0, 32]);
    assert_eq!(layout.size, 72);
    assert_eq!(layout.align, 8);
  }

  #[test]
  fn test_optional_layout_is_aapcs64_packed() {
    let module = Module::new("t");

    // bool @0, i32 @4 → size 8, align 4, payload offset 4.
    assert_eq!(module.type_size(&IrType::optional(IrType::I32)), Some(8));
    assert_eq!(module.type_align(&IrType::optional(IrType::I32)), Some(4));
    assert_eq!(module.optional_payload_offset(&IrType::I32), Some(4));

    // 8-byte payloads keep the old offset of 8 and stay 16 bytes.
    assert_eq!(module.type_size(&IrType::optional(IrType::I64)), Some(16));
    assert_eq!(module.type_align(&IrType::optional(IrType::I64)), Some(8));
    assert_eq!(module.optional_payload_offset(&IrType::I64), Some(8));

    // 1-byte payloads need no padding.
    assert_eq!(module.type_size(&IrType::optional(IrType::I8)), Some(2));
    assert_eq!(module.type_align(&IrType::optional(IrType::I8)), Some(1));
    assert_eq!(module.optional_payload_offset(&IrType::I8), Some(1));

    // 2-byte payloads: bool @0, u16 @2 → size 4.
    assert_eq!(module.type_size(&IrType::optional(IrType::U16)), Some(4));
    assert_eq!(module.optional_payload_offset(&IrType::U16), Some(2));

    // bool payload: { bool, bool } = 2 bytes.
    assert_eq!(module.type_size(&IrType::optional(IrType::Bool)), Some(2));
    assert_eq!(module.optional_payload_offset(&IrType::Bool), Some(1));
  }

  #[test]
  fn test_optional_field_in_struct_uses_packed_layout() {
    let mut module = Module::new("t");
    let mut s = StructDef::new("S");
    s.add_field("tag", IrType::I8);
    s.add_field("maybe", IrType::optional(IrType::I32));
    module.add_struct(s);
    let layout = module.struct_layout("S").expect("layout");
    // i8 @0, then `i32?` (align 4, size 8) at offset 4 → total 12, align 4.
    assert_eq!(layout.offsets, vec![0, 4]);
    assert_eq!(layout.size, 12);
    assert_eq!(layout.align, 4);
  }

  #[test]
  fn test_new_module() {
    let module = Module::new("test");
    assert_eq!(module.name, "test");
    assert!(module.functions.is_empty());
    assert!(module.globals.is_empty());
    // text is NOT pre-registered — it comes from builtins.lale.
    assert!(module.struct_def("text").is_none());
  }

  #[test]
  fn test_add_function() {
    let mut module = Module::new("test");
    let id = module.add_function("main", IrType::Void, Linkage::Export);
    assert_eq!(id, FuncId::new(0));
    assert!(module.function(id).is_some());
    assert!(module.function_by_name("main").is_some());
  }

  #[test]
  fn test_add_global() {
    let mut module = Module::new("test");
    let id = module.add_global("counter", IrType::I32, Linkage::Internal);
    assert_eq!(id, GlobalId::new(0));
    assert!(module.global(id).is_some());
    assert!(module.global_by_name("counter").is_some());
  }

  #[test]
  fn test_add_struct() {
    let mut module = Module::new("test");
    let mut point = StructDef::new("Point");
    point.add_field("x", IrType::F64);
    point.add_field("y", IrType::F64);
    module.add_struct(point);

    let def = module.struct_def("Point").unwrap();
    assert_eq!(def.fields.len(), 2);
    assert_eq!(def.field_index("y"), Some(1));
    assert_eq!(def.field_units.len(), 2);
    assert!(def.field_units.iter().all(|u| u.is_none()));
  }

  #[test]
  fn test_stdlib_externs() {
    let mut module = Module::new("test");
    module.add_stdlib_externs();
    // I/O hooks
    assert!(module.has_extern_func("write"));
    // Runtime hooks
    assert!(module.has_extern_func("__lale_exit"));
    assert!(module.has_extern_func("pow"));
    assert!(module.has_extern_func("__lale_malloc_u64"));
    assert!(module.has_extern_func("__lale_free_pointer"));
    // Old function names should NOT be present
    assert!(!module.has_extern_func("puts"));
    assert!(!module.has_extern_func("exit"));
    assert!(!module.has_extern_func("__lale_pow_f64_f64"));
    assert!(!module.has_extern_func("malloc"));
    assert!(!module.has_extern_func("itoa"));
    assert!(!module.has_extern_func("__lale_write_stdout_pointer_i64"));
    assert!(!module.has_extern_func("__lale_write_stderr_pointer_i64"));
    assert!(!module.has_extern_func("__lale_error_pointer_i64"));
    assert!(!module.has_extern_func("__lale_alert_pointer_i64"));
  }
}
