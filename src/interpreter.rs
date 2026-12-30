//! Lale IR Interpreter
//!
//! This module executes the Lale IR by interpreting it directly (without compilation).
//! It calls C library functions when needed (like puts for output) and supports
//! control flow (branches, loops) and multiple basic blocks.
//!
//! Note: This is a pure Rust interpreter that walks the IR and executes each instruction.
//!
//! Quick navigation:
//!   line   24 — Value enum (String, Int, Uint, Float, Bool, Null, Pointer, Struct, Optional)
//!
//! The line numbers below are a rough index into `execute_instruction_with_memory`;
//! they shift, so treat them as hints, not references.
//!   line   55 — MemoryRegion / MemoryManager types (static memory for globals, heap allocator)
//!   line  315 — Value::to_c_string
//!   line  350 — extract_value_string helper
//!   line  511 — ControlFlow enum (Continue, Jump, Return)
//!   line  600 — write_error_and_abort / render_parts_and_abort helpers
//!   line  621 — execute_module (entry point)
//!   line  668 — execute_function
//!   line  741 — execute_block
//!   line  761 — execute_block_with_return
//!   line  847 — execute_function_with_args
//!   line  983 — execute_instruction_with_memory (giant match; sub-sections below)
//!   line  992   ├─ Constants (ConstString, ConstInt, ConstUint, ConstFloat, ConstBool, ConstNull)
//!   line 1029   ├─ String concatenation (Concat)
//!   line 1062   ├─ Memory ops (Alloca, Store, BoundsCheck, ZeroCheck, Load, GetElementPtr, GetFieldPtr, PtrToInt)
//!   line 1328   ├─ Arithmetic (Add, Sub, Mul, Cross, Dot, Div, Pow, Rem, Neg)
//!   line 1640   ├─ Bitwise (BitAnd, BitOr, BitXor, BitNot, Shl, Shr, UShr)
//!   line 1805   ├─ Comparison (Eq, Ne, Lt, Le, Gt, Ge)
//!   line 2191   ├─ Logical (And, Or, Xor, Not)
//!   line 2251   ├─ Type Conversions (SExt, ZExt, SiToFp, UiToFp, FpToSi, FpToUi, Trunc, FpTrunc, FpExt, IntToPtr)
//!   line 2407   ├─ Function Calls — CallVoid (puts, exit)
//!   line 2451   ├─ Function Calls — Call with return (write, malloc, to_str, pow, open, read, write, close, parse, read_line, Lale function dispatch)
//!   line 3095   ├─ Struct ops (BuildStruct, ExtractField, InsertField, StructFieldPtr)
//!   line 3287   ├─ Optional ops (Some, None, UnwrapOptional)
//!   line 3346   ├─ Bitcast
//!   line 3386   ├─ Error Stack (PushError, PopError, ErrorCount, DrainErrors)
//!   line 3455   └─ Branch/Return passthrough (Br, CondBr, Ret, RetVoid)
//!   line 3465 — puts (extern C)
//!   line 3472 — tests module

use crate::ir::module::Constant;
use crate::ir::values::{BlockId, GlobalId};
use crate::ir::{
  BasicBlock, FuncRef, Function, Instruction, IrType, Module, RenderPart, ValueId,
  dynamic_array_descriptor_fields,
};
use crate::output_format::{
  FormatOptions, format_binary, format_bool, format_byte, format_char_string, format_float,
  format_pointer, format_signed, format_text, format_unsigned,
};
use std::cell::Cell;
use std::collections::HashMap;
use std::error::Error;
use std::fs::File;
use std::sync::Mutex;

use std::alloc::{Layout, alloc, dealloc};

// Thread-local file handle manager for POSIX syscalls
thread_local! {
  static FILE_HANDLES: Mutex<HashMap<i32, File>> = Mutex::new(HashMap::new());
  static NEXT_FD: Mutex<i32> = const { Mutex::new(3) }; // Start fd numbering at 3 (0=stdin, 1=stdout, 2=stderr)
  /// V3 real-heap allocation log.
  static ALLOC_LOG: Mutex<AllocLog> = const { Mutex::new(AllocLog { entries: Vec::new() }) };
  /// Test facility: the number of heap allocations still allowed before the
  /// next `__lale_malloc_u64` reports failure. `None` when not armed, which is
  /// the normal case (`--alloc-fail-at` arms it, see [`arm_alloc_failure`]).
  static ALLOC_FAILURES_LEFT: Cell<Option<u64>> = const { Cell::new(None) };
  /// True while `--alloc-fail-at` is in effect, so a failing run can report the
  /// heap buffers it left behind: the ordinary leak report is skipped when
  /// execution aborts, and cleanup of a partial copy is exactly what Z3.17 must
  /// make observable.
  static ALLOC_FAILURE_TESTS: Cell<bool> = const { Cell::new(false) };
  /// Identifier of the Lale function frame currently executing. `ValueId`s are
  /// per-function, so failure-path cleanup registrations are keyed by
  /// `(frame id, ValueId)` to keep equal ids in different frames apart
  /// (LDP-0005 criterion 49).
  static CURRENT_FRAME_ID: Cell<u64> = const { Cell::new(0) };
  static NEXT_FRAME_ID: Cell<u64> = const { Cell::new(1) };
}

/// Represents a value during IR execution
#[derive(Debug, Clone)]
enum Value {
  String(String),
  Int(i64),
  Uint(u64),
  Float(f64),
  Bool(bool),
  Null,
  /// A pointer into the simulated address space (`MemoryManager` regions), or
  /// to a real host heap block (V3). Stored as `u64` so synthetic 64-bit static
  /// addresses (`STATIC_ADDR_BASE`) survive on 32-bit hosts such as wasm32.
  Pointer(u64),
  /// A struct value with name and field values
  Struct(String, Vec<Value>),
  /// An in-register fixed-array value: the elements of an `inline` struct field
  /// (`[N x T]`), flattened in row-major order (LDP-0003 §3.2.1). Keeping the
  /// elements in the value means a copied struct carries its own inline bytes
  /// instead of aliasing a frame slot that dies with the constructor.
  Array(Vec<Value>),
  /// An optional value: Some(value) or None
  Optional {
    is_some: bool,
    value: Box<Value>,
  },
  /// A typed function pointer (T-023): the identity of the code it names.
  FnPtr(FuncRef),
}

impl Value {
  /// Name of the struct value that represents a dynamic array's descriptor.
  ///
  /// A descriptor is four (or `2 + rank`) 8-byte words; carrying it as a struct
  /// value is what lets a by-value copy touch the words without aliasing the
  /// storage they describe (LDP-0003 §4.2.4). Mirrors `IrType`'s rendering, so
  /// `array<i32>` and `3D array<f64>` are recognisable by name.
  fn descriptor_name(ty: &IrType) -> String {
    ty.to_string()
  }

  /// True when `name` denotes a dynamic-array descriptor value.
  fn is_descriptor_struct(name: &str) -> bool {
    name.ends_with('>') && (name.starts_with("array<") || name.contains("D array<"))
  }

  /// True when `name` denotes a lexicon descriptor value (either the generic
  /// `lexicon` spelling used by `LexiconInit`/`LexiconCopy`, or the type-derived
  /// `lexicon<key, value>` name). LDP-0005 §3.7.
  fn is_lexicon_descriptor(name: &str) -> bool {
    name == "lexicon" || (name.starts_with("lexicon<") && name.ends_with('>'))
  }
}

/// Represents an allocated memory region (for records/structs)
#[derive(Debug, Clone)]
struct MemoryRegion {
  base_address: i64,
  size: i64,
  fields: HashMap<i64, Value>, // offset -> value
  /// Where this buffer lives, and therefore whether a destructor may release it.
  storage: Storage,
}

/// Where an owning buffer lives.
///
/// Destruction releases only buffers the program owns. A static payload — a
/// global's compile-time initialiser, living in `.data`/`.rodata` — is never
/// freed, even when a shallow copy of the owning value reaches a destructor
/// (LDP-0003 §3.1.2, §8.1.2). Without this marker, freeing a local copy of a
/// global `text` destroys the global's payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Storage {
  /// A runtime allocation on the real heap.
  Heap,
  /// A stack-frame slot. Frames also live on the real heap in the interpreter,
  /// so they are released through the same path as `Heap`; the variant records
  /// the intent the ABI describes.
  Stack,
  /// `.data`/`.rodata`: allocated for the lifetime of the program, never freed.
  Static,
}

/// Sentinel base address for static (global) memory regions.
/// Emulates the `.data`/`.rodata` section an AOT backend would use.
/// Globals allocated from this range are never tracked by AllocLog
/// and never reported as heap leaks.
const STATIC_ADDR_BASE: i64 = 0x7fff_0000_0000_0000;

/// Memory manager that tracks allocated regions
#[derive(Debug)]
struct MemoryManager {
  regions: HashMap<i64, MemoryRegion>, // base_address -> region
  global_addresses: HashMap<GlobalId, i64>, // GlobalId -> base address
  /// Bump allocator for static (global) memory — emulates .data/.rodata.
  /// Incremented by each global's type size + alignment padding.
  next_static_addr: i64,
  /// Owned values registered for failure-path cleanup (LDP-0005 §2.2.1,
  /// criterion 49). Registered values are released if execution aborts or
  /// returns an error before their normal destruction; `CleanupRelease`
  /// removes the registration on the path that takes ownership.
  cleanup_stack: Vec<CleanupEntry>,
}

/// One owned value on the failure-path cleanup stack.
#[derive(Debug)]
struct CleanupEntry {
  /// Execution frame that registered the value, so a release only removes an
  /// entry from its own frame even when `ValueId`s coincide across frames.
  frame: u64,
  key: ValueId,
  value: Value,
  ty: IrType,
}

/// A new execution frame's id, restored when the frame exits.
struct FrameIdGuard {
  previous: u64,
}

impl Drop for FrameIdGuard {
  fn drop(&mut self) {
    CURRENT_FRAME_ID.with(|id| id.set(self.previous));
  }
}

/// Assign a fresh frame id for the duration of a function execution.
fn enter_frame() -> FrameIdGuard {
  let id = NEXT_FRAME_ID.with(|next| {
    let id = next.get();
    next.set(id + 1);
    id
  });
  let previous = CURRENT_FRAME_ID.with(|current| {
    let previous = current.get();
    current.set(id);
    previous
  });
  FrameIdGuard { previous }
}

// ── V3 AllocLog: real-heap allocation tracking ──────────────────

/// Tracks allocations on the real host heap for leak detection.
/// This is the V3 replacement for `MemoryManager`'s simulated heap tracking.
/// Each entry records source location for actionable leak reports.
#[derive(Debug, Default)]
struct AllocLog {
  entries: Vec<AllocEntry>,
}

#[derive(Debug, Clone)]
struct AllocEntry {
  ptr: *mut u8,
  size: usize,
  /// Allocation alignment used for the real-heap layout; deallocation must use
  /// the same value (LDP-0005 §3.7, IV-5).
  align: usize,
  /// Where the buffer lives. A frame slot is tracked so frame reclamation can
  /// release it through the same path, but it is not a *program* allocation: an
  /// abort keeps its frame alive, so only heap entries are leftovers Z3.17 can
  /// blame on a partial copy.
  storage: Storage,
  source_file: Option<String>,
  source_line: Option<i64>,
}

// SAFETY: AllocLog is only accessed from the single-threaded interpreter.
unsafe impl Send for AllocLog {}

#[allow(dead_code)]
impl AllocLog {
  fn new() -> Self {
    Self {
      entries: Vec::new(),
    }
  }

  /// Allocate memory on the real heap and log the allocation.
  fn alloc_log(
    &mut self,
    size: usize,
    storage: Storage,
    file: Option<&str>,
    line: Option<i64>,
  ) -> *mut u8 {
    self.alloc_log_aligned(size, 8, storage, file, line)
  }

  /// Allocate memory with an explicit power-of-two alignment and log it.
  ///
  /// The lexicon entry buffer uses `max(8, align(T))` and must honour
  /// over-alignment when `align(T) > 8` (LDP-0005 §3.7, IV-5).
  fn alloc_log_aligned(
    &mut self,
    size: usize,
    align: usize,
    storage: Storage,
    file: Option<&str>,
    line: Option<i64>,
  ) -> *mut u8 {
    debug_assert!(
      align.is_power_of_two() && align >= 8,
      "allocation alignment must be a power of two >= 8"
    );
    // A valid power-of-two alignment still lets `Layout` reject a size whose
    // rounded value exceeds `isize::MAX`. A byte-size overflow must fail
    // cleanly, never reach `unreachable!` (LDP-0003 Z4.03).
    let layout = match Layout::from_size_align(size, align) {
      Ok(layout) => layout,
      Err(_) => write_error_and_abort(
        &format!("ERROR: an allocation of {size} bytes exceeds the addressable size\n"),
        None,
      ),
    };
    let ptr = unsafe { alloc(layout) };
    if ptr.is_null() {
      panic!("AllocLog: allocation of {} bytes failed", size);
    }
    self.entries.push(AllocEntry {
      ptr,
      size,
      align,
      storage,
      source_file: file.map(|s| s.to_string()),
      source_line: line,
    });
    ptr
  }

  /// Free memory on the real heap and remove from log.
  fn dealloc_log(&mut self, ptr: *mut u8) {
    self.entries.retain(|e| {
      if std::ptr::eq(e.ptr, ptr) {
        // The recorded alignment is valid, but a recorded size whose rounded
        // value exceeds `isize::MAX` is corrupt bookkeeping (LDP-0003 Z4.03).
        let layout = match Layout::from_size_align(e.size, e.align) {
          Ok(layout) => layout,
          Err(_) => write_error_and_abort(
            &format!(
              "ERROR: allocator bookkeeping is corrupt (allocated size {})\n",
              e.size
            ),
            None,
          ),
        };
        unsafe { dealloc(e.ptr, layout) };
        false
      } else {
        true
      }
    });
  }

  /// Report heap leaks only, ignoring frame slots.
  ///
  /// A successful run has already reclaimed its frames, so this differs from
  /// [`Self::report_leaks`] only after an abort: the abandoned frames are not
  /// leaks the program could have avoided, while a residual heap buffer is
  /// exactly what an allocation-failure test looks for (LDP-0003 Z3.17).
  fn report_heap_leaks(&self) -> usize {
    let leaks: Vec<&AllocEntry> = self
      .entries
      .iter()
      .filter(|entry| entry.storage != Storage::Stack)
      .collect();
    if !leaks.is_empty() {
      eprintln!("HEAP LEAK: {} allocation(s) not freed", leaks.len());
      for entry in &leaks {
        let src = match (&entry.source_file, entry.source_line) {
          (Some(f), Some(l)) => format!(" ({}:{})", f, l),
          _ => String::new(),
        };
        eprintln!("  leaked {:p} ({} bytes){}", entry.ptr, entry.size, src);
      }
    }
    leaks.len()
  }

  /// Check for unfreed allocations. Returns count of leaks.
  fn check_leaks(&self) -> usize {
    self.entries.len()
  }

  /// Report leaks with source location. Returns the number of leaked
  /// allocations so callers can force a non-zero exit when appropriate.
  fn report_leaks(&self) -> usize {
    let leaks = self.check_leaks();
    if leaks > 0 {
      eprintln!("HEAP LEAK: {} allocation(s) not freed", leaks);
      for entry in &self.entries {
        let src = match (&entry.source_file, entry.source_line) {
          (Some(f), Some(l)) => format!(" ({}:{})", f, l),
          _ => String::new(),
        };
        eprintln!("  leaked {:p} ({} bytes){}", entry.ptr, entry.size, src);
      }
    }
    leaks
  }
}

// ── V2 MemoryManager (deprecated, replaced by AllocLog in V3) ──

/// Memory manager that tracks allocated regions
impl MemoryManager {
  fn new() -> Self {
    Self {
      regions: HashMap::new(),
      global_addresses: HashMap::new(),
      next_static_addr: STATIC_ADDR_BASE,
      cleanup_stack: Vec::new(),
    }
  }

  /// Initialize global variables from the module.
  ///
  /// Global memory uses synthetic addresses from a static pool (bump allocator
  /// starting at `STATIC_ADDR_BASE`). This emulates the `.data`/`.rodata`
  /// section an AOT backend would use — globals are not tracked by AllocLog
  /// and never appear in heap leak reports.
  fn init_globals(&mut self, module: &Module) -> Result<(), Box<dyn Error>> {
    // Align to 8 bytes between globals to prevent accidental overlaps.
    const ALIGN: i64 = 8;

    for global in &module.globals {
      let size = Self::compute_type_size(&global.ty, module);
      let base = self.next_static_addr;
      // Advance the bump pointer: size rounded up to 8-byte alignment.
      self.next_static_addr += (size + ALIGN - 1) & !(ALIGN - 1);

      self.global_addresses.insert(global.id, base);
      self.regions.insert(
        base,
        MemoryRegion {
          base_address: base,
          size,
          fields: HashMap::new(),
          storage: Storage::Static,
        },
      );

      if let Some(init) = &global.initializer
        && !matches!(init, Constant::Zero)
      {
        // Build the value the same expression would produce at run time, then
        // place it with the normal store layout: text bytes go to static
        // storage, dynamic-array payloads to their own static block, and struct
        // fields at their ABI offsets (LDP-0003 §2.1.6).
        self.init_value_at(base, &global.ty, init, module)?;
      }
    }
    Ok(())
  }

  /// Recursively compute the byte size of an IR type (module-aware for structs).
  fn compute_type_size(ty: &IrType, module: &Module) -> i64 {
    match ty {
      IrType::Array { element, size } => {
        let elem_size = Self::compute_type_size(element, module);
        (*size as i64) * elem_size
      }
      IrType::Struct { .. } => match module.type_size(ty) {
        Some(size) => size as i64,
        None => ice!(
          "compute_type_size: struct layout unavailable for '{:?}'",
          ty
        ),
      },
      IrType::Ptr(_) => 8,
      IrType::I8 | IrType::U8 | IrType::Byte => 1,
      IrType::I16 | IrType::U16 | IrType::F16 => 2,
      IrType::I32 | IrType::U32 | IrType::F32 => 4,
      IrType::I64 | IrType::U64 | IrType::F64 => 8,
      IrType::Bool => 1,
      IrType::Char => 4,
      IrType::Void => 0,
      IrType::Optional(_) => match module.type_size(ty) {
        Some(size) => size as i64,
        None => ice!(
          "compute_type_size: optional layout unavailable for '{:?}'",
          ty
        ),
      },
      IrType::DynamicArray { rank, .. } => {
        // The value is the fixed-size descriptor; the element payload is heap
        // allocated and owned by it (LDP-0003 §4.2.4). A rank of 0 or an
        // overflowing descriptor size cannot arise from a constructed type.
        match crate::ir::dynamic_array_descriptor_size(*rank) {
          Some(bytes) => bytes as i64,
          None => ice!("invalid dynamic-array rank {rank} in compute_type_size"),
        }
      }
      IrType::Reference { .. } => {
        // A reference value is an 8-byte pointer to a descriptor copy
        // (LDP-0003 §3.1.4); it owns no buffer.
        8
      }
      IrType::Fn { .. } => {
        // A function pointer is one code-pointer word (T-023).
        8
      }
      IrType::Lexicon { .. } => {
        // The value is the fixed-size 56-byte descriptor; the entry and index
        // buffers are heap-allocated and owned by it (LDP-0005 §3.7).
        crate::lexicon::DESCRIPTOR_SIZE as i64
      }
    }
  }

  /// Reserve `size` bytes of static (`.data`-like) storage and return its
  /// address.
  ///
  /// Static storage is laid out once, ahead of the program, and is never tracked
  /// by the heap allocator, so materialising a folded constant here is not a
  /// runtime allocation (LDP-0003 §2.1.6). The region is marked
  /// `Storage::Static`, which is what makes every later destructor treat a value
  /// that points into it as non-owning.
  fn alloc_static_bytes(&mut self, size: usize) -> i64 {
    const ALIGN: i64 = 8;
    let size = (size as i64).max(1);
    let base = self.next_static_addr;
    self.next_static_addr += (size + ALIGN - 1) & !(ALIGN - 1);
    self.regions.insert(
      base,
      MemoryRegion {
        base_address: base,
        size,
        fields: HashMap::new(),
        storage: Storage::Static,
      },
    );
    base
  }

  /// Flatten a (possibly nested) array constant to its per-dimension extents and
  /// its flat row-major element list.
  ///
  /// The constant keeps the source literal's nesting, which is what lets the IR
  /// text render a folded global exactly like the literal that produced it.
  /// Returns `None` when the nesting does not match `rank` or the rows are
  /// ragged, which a compiler-generated constant never is.
  fn flatten_array_constant(constant: &Constant, rank: u64) -> Option<(Vec<u64>, Vec<&Constant>)> {
    let mut extents = Vec::with_capacity(rank as usize);
    let mut level: Vec<&Constant> = match constant {
      Constant::Array(elements) => elements.iter().collect(),
      _ => return None,
    };
    extents.push(level.len() as u64);
    for _ in 1..rank {
      let mut next = Vec::new();
      let mut extent: Option<usize> = None;
      for element in &level {
        let Constant::Array(row) = element else {
          return None;
        };
        if let Some(expected) = extent {
          if row.len() != expected {
            return None;
          }
        } else {
          extent = Some(row.len());
        }
        next.extend(row.iter());
      }
      // A dimension with no rows has extent zero: the product is then zero and
      // the descriptor takes the zero-product shape.
      let extent = match extent {
        Some(extent) => extent as u64,
        None => 0,
      };
      extents.push(extent);
      level = next;
    }
    Some((extents, level))
  }

  /// Materialise a constant of `ty` at `address` in static storage.
  ///
  /// The constant is first built as the value the same expression would produce
  /// at run time — `text` bytes going into their own static region, the
  /// `.rodata` equivalent — and then placed with the same layout rules a `Store`
  /// uses, so a folded value is indistinguishable from one written by module
  /// load (LDP-0003 §2.1.6).
  fn init_value_at(
    &mut self,
    address: i64,
    ty: &IrType,
    constant: &Constant,
    module: &Module,
  ) -> Result<(), Box<dyn Error>> {
    let value = self.constant_value(ty, constant, module)?;
    self.store_value(address, &value, ty, module)
  }

  /// Build the in-register value of a folded constant (LDP-0003 §2.1.6).
  fn constant_value(
    &mut self,
    ty: &IrType,
    constant: &Constant,
    module: &Module,
  ) -> Result<Value, Box<dyn Error>> {
    match (ty, constant) {
      (IrType::Struct { name }, Constant::String(bytes))
        if matches!(name.as_str(), "text" | "binary") =>
      {
        let data = self.alloc_static_string(bytes);
        let mut fields = vec![Value::Pointer(data as u64), Value::Uint(bytes.len() as u64)];
        if name == "text" {
          fields.push(Value::Uint(bytes.chars().count() as u64));
        }
        Ok(Value::Struct(name.clone(), fields))
      }
      (IrType::Struct { name }, Constant::Binary(bytes)) if name == "binary" => {
        let data = self.alloc_static_bytes(bytes.len());
        for (index, byte) in bytes.iter().enumerate() {
          self.store(data + index as i64, Value::Uint(*byte as u64))?;
        }
        Ok(Value::Struct(
          name.clone(),
          vec![Value::Pointer(data as u64), Value::Uint(bytes.len() as u64)],
        ))
      }
      (
        IrType::Struct { name },
        Constant::Variant {
          variant_type,
          fields,
        },
      ) => {
        // An enum slot stores the variant's words: the discriminant at word 0
        // and the payload from word 1. Build the variant's own struct value so
        // `store_value` lays it out with the variant's field offsets.
        if !variant_type.starts_with(&format!("{name}__")) {
          return Err(
            format!("folded enum value '{variant_type}' does not belong to '{name}'").into(),
          );
        }
        let field_defs = match module.struct_def(variant_type) {
          Some(def) => def.fields.clone(),
          None => {
            return Err(format!("folded variant '{variant_type}' has no struct definition").into());
          }
        };
        let mut field_values = Vec::with_capacity(field_defs.len());
        for (field_name, field_ty) in &field_defs {
          match fields.iter().find(|(candidate, _)| candidate == field_name) {
            Some((_, value)) => field_values.push(self.constant_value(field_ty, value, module)?),
            None => field_values.push(Value::Int(0)),
          }
        }
        Ok(Value::Struct(variant_type.clone(), field_values))
      }
      // A folded optional: the tag is the constant's shape and the payload is
      // materialised with the inner type's own rules (LDP-0003 §2.1.6).
      (IrType::Optional(inner), Constant::Optional(payload)) => {
        let value = match payload {
          Some(payload) => self.constant_value(inner, payload, module)?,
          // An absent optional's payload is never read; the runtime's `None`
          // carries the same zero word, so both shapes agree.
          None => Value::Int(0),
        };
        Ok(Value::Optional {
          is_some: payload.is_some(),
          value: Box::new(value),
        })
      }
      (IrType::Struct { name }, Constant::Struct(values)) => {
        let fields = match module.struct_def(name) {
          Some(def) => def.fields.clone(),
          None => {
            return Err(format!("folded '{name}' value has no struct definition").into());
          }
        };
        let mut field_values = Vec::with_capacity(fields.len());
        for (field_name, field_ty) in &fields {
          match values.iter().find(|(candidate, _)| candidate == field_name) {
            Some((_, value)) => field_values.push(self.constant_value(field_ty, value, module)?),
            // An unmentioned field keeps the zeroed storage it would have.
            None => field_values.push(Value::Int(0)),
          }
        }
        Ok(Value::Struct(name.clone(), field_values))
      }
      (IrType::DynamicArray { element, rank }, Constant::Array(_)) => {
        // Materialise the payload in its own static block and build the
        // descriptor value the runtime uses (LDP-0003 §2.1.6, §4.2.4).
        let (extents, elements) =
          Self::flatten_array_constant(constant, *rank).ok_or_else(|| {
            format!(
              "folded dynamic-array initialiser does not nest {rank} levels deep with equal rows"
            )
          })?;
        // A zero extent anywhere yields a zero count; do not multiply the
        // earlier nonzero extents first (LDP-0003 §2.1.3, Z4.04).
        let count = if extents.contains(&0) {
          0
        } else {
          extents
            .iter()
            .try_fold(1u64, |product, extent| product.checked_mul(*extent))
            .ok_or_else(|| {
              "folded dynamic-array initialiser overflows its element count".to_string()
            })?
        };
        let element_size = Self::compute_type_size(element.as_ref(), module);
        let payload = if count == 0 {
          0
        } else {
          let bytes = count.checked_mul(element_size as u64).ok_or_else(|| {
            format!("folded dynamic-array payload of {count} x {element_size} bytes is too large")
          })?;
          let bytes = usize::try_from(bytes).map_err(|_| {
            format!("folded dynamic-array payload of {bytes} bytes does not fit in memory")
          })?;
          let payload = self.alloc_static_bytes(bytes);
          for (index, value) in elements.iter().enumerate() {
            let address = payload + (index as i64) * element_size;
            self.init_value_at(address, element.as_ref(), value, module)?;
          }
          payload
        };
        let mut fields = vec![
          if payload == 0 {
            Value::Null
          } else {
            Value::Pointer(payload as u64)
          },
          Value::Uint(*rank),
        ];
        if *rank == 1 {
          fields.push(Value::Uint(extents[0]));
          fields.push(Value::Uint(count));
        } else {
          for extent in &extents {
            fields.push(Value::Uint(*extent));
          }
        }
        Ok(Value::Struct(Value::descriptor_name(ty), fields))
      }
      (IrType::DynamicArray { rank, .. }, Constant::Struct(values)) => {
        // A descriptor supplied as static data (LDP-0003 §2.1.6). The named
        // form is what makes a zero-product shape expressible: `0 by 5` has no
        // rows to nest, so `Constant::Array` cannot carry the second extent.
        // Such a shape owns no payload, so `ptr` is null and every word is a
        // constant.
        let fields = crate::ir::dynamic_array_descriptor_fields(*rank).ok_or_else(|| {
          format!("static dynamic-array descriptor has no layout for rank {rank}")
        })?;
        let mut words = Vec::with_capacity(fields.len());
        for field in fields {
          let value = match values.iter().find(|(name, _)| *name == field.name) {
            Some((_, Constant::Null)) if field.name == "ptr" => Value::Null,
            Some((_, Constant::Uint(value))) => Value::Uint(*value),
            Some((_, Constant::Int(value))) => Value::Uint(*value as u64),
            Some((_, other)) => {
              return Err(
                format!(
                  "static dynamic-array descriptor field '{}' is not an integer word: {other:?}",
                  field.name
                )
                .into(),
              );
            }
            None => {
              return Err(
                format!(
                  "static dynamic-array descriptor for rank {rank} has no '{}' field",
                  field.name
                )
                .into(),
              );
            }
          };
          words.push(value);
        }
        Ok(Value::Struct(Value::descriptor_name(ty), words))
      }
      (_, Constant::Int(value)) => Ok(Value::Int(*value)),
      (_, Constant::Uint(value)) => Ok(Value::Uint(*value)),
      (_, Constant::Float(value)) => Ok(Value::Float(*value)),
      (_, Constant::Bool(value)) => Ok(Value::Bool(*value)),
      (_, Constant::Null) => Ok(Value::Null),
      (_, other) => {
        Err(format!("folded value {other:?} does not match declared type '{ty}'").into())
      }
    }
  }

  /// Place a value of `ty` at `address`, laying it out the way the ABI does: a
  /// descriptor as one 8-byte word per field; an ordinary struct's fields at
  /// their ABI offsets, with a struct-typed field flattened recursively; an enum
  /// slot's words whole (a variant's payload is an in-register value, T-044); an
  /// optional as its tag and payload; a fixed array as its elements; and a
  /// scalar as a single entry.
  ///
  /// This is the single layout authority for `Instruction::Store`, the constant
  /// materialiser, and `GetFieldPtr`'s in-register materialisation, so a folded
  /// value is laid out exactly as the same value written at run time (LDP-0003
  /// §2.1.6, §2.1.8).
  fn store_value(
    &mut self,
    address: i64,
    value: &Value,
    ty: &IrType,
    ir_module: &Module,
  ) -> Result<(), Box<dyn Error>> {
    // A descriptor value is a sequence of 8-byte words regardless of how its
    // slot's type is spelled (LDP-0003 §4.2.4, LDP-0005 §3.7).
    if let Value::Struct(name, fields) = value
      && (Value::is_descriptor_struct(name) || Value::is_lexicon_descriptor(name))
    {
      for (index, field) in fields.iter().enumerate() {
        self.store(address + 8 * index as i64, field.clone())?;
      }
      return Ok(());
    }

    match ty {
      // A fixed `[N x T]` value is a sequence of element entries — the same
      // representation an `inline` field occupies inside its struct — so a slot
      // holding one stays addressable through a synthesised array descriptor
      // (LDP-0003 §3.2.1).
      IrType::Array { .. } => {
        let elements = match value {
          Value::Array(elements) => elements.clone(),
          Value::Pointer(source) => {
            match load_fixed_array_value(self, *source as i64, ty, ir_module, &HashMap::new())? {
              Value::Array(elements) => elements,
              other => {
                return Err(
                  format!(
                    "Store: fixed array type '{ty}' did not load as an array value, got {other:?}"
                  )
                  .into(),
                );
              }
            }
          }
          other => {
            return Err(
              format!("Store: fixed array type '{ty}' needs an array value, got {other:?}").into(),
            );
          }
        };
        store_fixed_array_value(self, address, &elements, ty, ir_module)
      }
      IrType::Optional(inner) => {
        // The payload sits wherever this module's optional representation puts
        // it; see `optional_payload_offset`. Two in-register shapes denote the
        // same slot: the interpreter's `Value::Optional` and the named
        // `{is_present, value}` struct a constructor or `Inverse` produces.
        let payload_offset = optional_payload_offset(ir_module, inner);
        match value {
          Value::Optional {
            is_some,
            value: payload,
          } => {
            self.store(address, Value::Bool(*is_some))?;
            self.store_value(address + payload_offset, payload, inner, ir_module)
          }
          Value::Struct(_, fields) if fields.len() == 2 => {
            self.store(address, fields[0].clone())?;
            self.store_value(address + payload_offset, &fields[1], inner, ir_module)
          }
          // A non-optional value in an optional slot has always been a raw
          // single word; keep that behaviour.
          other => {
            self.store(address, other.clone())?;
            Ok(())
          }
        }
      }
      IrType::Struct { .. } => {
        let Value::Struct(name, fields) = value else {
          // `text` / `binary` literals arrive as `Value::String`; any other
          // non-struct value is a single word.
          self.store(address, value.clone())?;
          return Ok(());
        };
        // The value's own struct name is the layout authority: an enum slot can
        // receive a variant value (`Thing__Named` into `Thing`), and the
        // variant's fields are the first words of the slot. The old value-driven
        // store used the same rule (T-044).
        let is_static = address >= STATIC_ADDR_BASE;
        // Field offsets come from the shared ABI layout, not an 8-byte slot
        // convention: a struct such as `{ u32, u32 }` is 8 bytes in total and
        // writing slot 1 at +8 would leave its own region.
        let offsets = match ir_module.struct_layout(name) {
          Some(layout) => layout.offsets,
          None => ice!("Store: no ABI layout for struct '{name}'; cannot place its fields"),
        };
        if offsets.len() != fields.len() {
          return Err(
            format!(
              "Store: struct '{name}' has {} fields but {} layout offsets",
              fields.len(),
              offsets.len()
            )
            .into(),
          );
        }
        // An enum's slot is an in-register word representation: a variant's
        // payload field is stored whole at its word offset, and an enum value's
        // fields are those words. Flattening them would lose the nested payload
        // value the destructor and `switch` binding read (T-044).
        let whole_fields = ir_module
          .struct_def(name)
          .is_some_and(|def| def.word_aligned)
          || is_enum_type(ir_module, name);
        let field_types = struct_field_types(ir_module, name);
        for (index, (field, field_offset)) in fields.iter().zip(offsets).enumerate() {
          let at = address + field_offset as i64;
          if whole_fields {
            // A variant payload field is laid out with its own type, exactly
            // like an ordinary struct field: the enum slot is word-sized for
            // the widest variant, and field offsets from the variant layout
            // keep every field addressable (T-044). A descriptor or lexicon
            // field lands word by word, a struct payload recursively, and a
            // scalar occupies a single word.
            match field_types
              .as_ref()
              .and_then(|types| types.get(index))
              .cloned()
            {
              Some(field_ty) => self.store_value(at, field, &field_ty, ir_module)?,
              None => self.store(at, field.clone())?,
            }
            continue;
          }
          // A `text` / `binary` value's first word holds its bytes; a String is
          // materialised there instead of being kept as an aggregate entry.
          let field_val = if (name == "text" || name == "binary") && field_offset == 0 {
            match field {
              Value::String(s) => {
                let ptr = if is_static {
                  self.alloc_static_string(s)
                } else {
                  self.alloc_null_terminated_string(s)?
                };
                Value::Pointer(ptr as u64)
              }
              other => other.clone(),
            }
          } else {
            field.clone()
          };
          // An ordinary struct's field is laid out at its ABI offset with its
          // own fields recursively flattened, so `outer + inner + field` is a
          // real address (LDP-0003 §2.1.8). Scalars end at a single word either
          // way.
          match field_types
            .as_ref()
            .and_then(|types| types.get(index))
            .cloned()
          {
            Some(field_ty) => self.store_value(at, &field_val, &field_ty, ir_module)?,
            None => self.store(at, field_val)?,
          }
        }
        Ok(())
      }
      _ => {
        self.store(address, value.clone())?;
        Ok(())
      }
    }
  }

  /// Release the bookkeeping for an owning buffer, honouring provenance.
  ///
  /// Returns `true` when the caller should deallocate `base` on the real heap.
  /// A static buffer is never released: a shallow copy of a global's payload
  /// must not free the global's storage (LDP-0003 §3.1.2).
  fn release_owned(&mut self, base: i64) -> bool {
    match self.regions.get(&base).map(|region| region.storage) {
      Some(Storage::Static) => false,
      Some(Storage::Heap | Storage::Stack) | None => {
        self.regions.remove(&base);
        true
      }
    }
  }

  /// Get the address of a global variable
  fn global_addr(&self, id: GlobalId) -> Result<i64, Box<dyn Error>> {
    self
      .global_addresses
      .get(&id)
      .copied()
      .ok_or_else(|| format!("Global variable {:?} not found in address map", id).into())
  }

  /// Allocate and store a null-terminated string (for FFI compatibility).
  /// Uses the real heap via ALLOC_LOG for zero-copy FFI.
  /// Returns the real host address of the allocated string.
  fn alloc_null_terminated_string(&mut self, s: &str) -> Result<i64, Box<dyn Error>> {
    self.alloc_null_terminated_string_impl(s, false)
  }

  /// [`Self::alloc_null_terminated_string`] for a **copy**: the allocation
  /// counts against the `--alloc-fail-at` cap, and exhausting it is an error.
  fn alloc_checked_string_copy(&mut self, s: &str) -> Result<i64, Box<dyn Error>> {
    self.alloc_null_terminated_string_impl(s, true)
  }

  fn alloc_null_terminated_string_impl(
    &mut self,
    s: &str,
    capped: bool,
  ) -> Result<i64, Box<dyn Error>> {
    if capped && allocation_capped() {
      return Err("allocation failed while copying a text value".into());
    }
    let bytes = s.as_bytes();
    let size = bytes.len() + 1;
    let ptr = ALLOC_LOG.with(|log| {
      #[allow(clippy::unwrap_used, clippy::expect_used)]
      log
        .lock()
        .expect("mutex poisoned")
        .alloc_log(size, Storage::Heap, None, None)
    });
    // Write raw bytes to real heap (for FFI).
    unsafe {
      std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
      ptr.add(bytes.len()).write(0u8);
    }
    // Also store to MemoryManager so readers find the data.
    let base = ptr as i64;
    self.regions.insert(
      base,
      MemoryRegion {
        base_address: base,
        size: size as i64,
        fields: HashMap::new(),
        storage: Storage::Heap,
      },
    );
    for (i, &b) in bytes.iter().enumerate() {
      self.store(base + i as i64, Value::Uint(b as u64))?;
    }
    Ok(base)
  }

  /// Allocate a raw, unowned-in-C byte buffer of exactly `bytes.len()` bytes
  /// (no null terminator) and copy `bytes` into it. Used to deep-copy `binary`
  /// values. Returns the real host address of the allocation.
  #[cfg(test)]
  fn alloc_bytes_copy(&mut self, bytes: &[u8]) -> Result<i64, Box<dyn Error>> {
    self.alloc_bytes_copy_impl(bytes, false)
  }

  /// [`Self::alloc_bytes_copy`] for a **copy**: capped like a text copy.
  fn alloc_checked_bytes_copy(&mut self, bytes: &[u8]) -> Result<i64, Box<dyn Error>> {
    self.alloc_bytes_copy_impl(bytes, true)
  }

  fn alloc_bytes_copy_impl(&mut self, bytes: &[u8], capped: bool) -> Result<i64, Box<dyn Error>> {
    if capped && allocation_capped() {
      return Err("allocation failed while copying a binary value".into());
    }
    let size = bytes.len();
    let ptr = ALLOC_LOG.with(|log| {
      #[allow(clippy::unwrap_used, clippy::expect_used)]
      log
        .lock()
        .expect("mutex poisoned")
        .alloc_log(size, Storage::Heap, None, None)
    });
    unsafe {
      std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
    }
    let base = ptr as i64;
    self.regions.insert(
      base,
      MemoryRegion {
        base_address: base,
        size: size as i64,
        fields: HashMap::new(),
        storage: Storage::Heap,
      },
    );
    for (i, &b) in bytes.iter().enumerate() {
      self.store(base + i as i64, Value::Uint(b as u64))?;
    }
    Ok(base)
  }

  /// Allocate a heap region with no byte image, for values the memory model stores
  /// as typed entries (a dynamic-array payload copy, for instance).
  fn alloc_raw(&mut self, size: usize) -> i64 {
    self.alloc_raw_aligned(size, 8)
  }

  /// [`Self::alloc_raw`] with an explicit power-of-two alignment. The lexicon
  /// entry buffer uses this for its `max(8, align(T))` obligation
  /// (LDP-0005 §3.7, IV-5).
  fn alloc_raw_aligned(&mut self, size: usize, align: usize) -> i64 {
    let ptr = ALLOC_LOG.with(|log| {
      #[allow(clippy::unwrap_used, clippy::expect_used)]
      log
        .lock()
        .expect("mutex poisoned")
        .alloc_log_aligned(size, align, Storage::Heap, None, None)
    });
    let base = ptr as i64;
    self.regions.insert(
      base,
      MemoryRegion {
        base_address: base,
        size: size as i64,
        fields: HashMap::new(),
        storage: Storage::Heap,
      },
    );
    base
  }

  /// [`Self::alloc_raw`] for a **copy**: returns `None` when the allocation cap
  /// is exhausted, so the copy can report the failure (LDP-0003 Annex B).
  fn alloc_checked_raw(&mut self, size: usize) -> Option<i64> {
    if allocation_capped() {
      None
    } else {
      Some(self.alloc_raw(size))
    }
  }

  /// [`Self::alloc_raw_aligned`] for a copy: returns `None` when the allocation
  /// cap is exhausted.
  fn alloc_checked_raw_aligned(&mut self, size: usize, align: usize) -> Option<i64> {
    if allocation_capped() {
      None
    } else {
      Some(self.alloc_raw_aligned(size, align))
    }
  }

  /// Allocate string data in the static memory pool (emulating .rodata).
  /// Does NOT use AllocLog — static data lives for the program's lifetime
  /// and never appears in heap leak reports.
  fn alloc_static_string(&mut self, s: &str) -> i64 {
    let bytes = s.as_bytes();
    let size = (bytes.len() + 1) as i64;
    let base = self.next_static_addr;
    // Align to 8 bytes, reserving space for the null terminator.
    const ALIGN: i64 = 8;
    self.next_static_addr += (size + ALIGN - 1) & !(ALIGN - 1);

    self.regions.insert(
      base,
      MemoryRegion {
        base_address: base,
        size,
        fields: HashMap::new(),
        storage: Storage::Static,
      },
    );
    for (i, &b) in bytes.iter().enumerate() {
      if let Err(e) = self.store(base + i as i64, Value::Uint(b as u64)) {
        ice!(
          "alloc_static_string failed to store byte {} of {}: {}",
          i,
          bytes.len(),
          e
        );
      }
    }
    base
  }

  fn store(&mut self, address: i64, value: Value) -> Result<(), Box<dyn Error>> {
    // Find all regions containing this address
    let matching_regions: Vec<i64> = self
      .regions
      .iter()
      .filter_map(|(&base, region)| {
        let offset = address - region.base_address;
        if offset >= 0 && offset < region.size {
          Some(base)
        } else {
          None
        }
      })
      .collect();

    match matching_regions.len() {
      0 => {
        // If no region found, create a simple one for this address
        self.regions.insert(
          address,
          MemoryRegion {
            base_address: address,
            size: 8,
            fields: HashMap::from([(0, value)]),
            // Conservative: an untracked address is not ours to free.
            storage: Storage::Static,
          },
        );
      }
      1 => {
        // Exactly one region found - store normally
        let region_base = matching_regions[0];
        let offset = address - region_base;
        if let Some(region) = self.regions.get_mut(&region_base) {
          region.fields.insert(offset, value);
        }
      }
      _ => {
        return Err(
          format!(
            "Memory address {:#x} is contained in {} overlapping regions — memory safety violation",
            address,
            matching_regions.len()
          )
          .into(),
        );
      }
    }
    Ok(())
  }

  /// Load a value from an address
  fn load(&self, address: i64) -> Value {
    // Find the region containing this address
    for region in self.regions.values() {
      let offset = address - region.base_address;
      if offset >= 0 && offset < region.size {
        if let Some(value) = region.fields.get(&offset) {
          return value.clone();
        }
        return Value::Int(0); // Uninitialized memory
      }
    }
    Value::Int(0) // Address not in any region
  }

  /// Allocate and store a null-terminated string (for FFI compatibility).
  fn read_c_string(&self, base: i64, offset: i64) -> String {
    self.read_c_string_sim(base + offset)
  }

  fn read_c_string_sim(&self, addr: i64) -> String {
    let mut result = String::new();
    let mut pos = 0i64;
    let max_len = 1024; // Prevent infinite loops

    for _ in 0..max_len {
      if let Value::Uint(byte) = self.load(addr + pos) {
        if byte == 0 {
          break;
        }
        // Only accept valid ASCII characters
        if byte < 128 {
          result.push(byte as u8 as char);
        }
        pos += 1;
      } else {
        break;
      }
    }

    result
  }

  fn read_byte(&self, base: i64, offset: i64) -> Option<u8> {
    match self.load(base + offset) {
      Value::Uint(byte) => Some(byte as u8),
      Value::Int(byte) => Some(byte as u8),
      _ => None,
    }
  }

  /// Write a single byte to memory
  #[allow(dead_code)]
  fn write_byte(&mut self, base: i64, offset: i64, byte: u8) -> Result<(), Box<dyn Error>> {
    self.store(base + offset, Value::Uint(byte as u64))
  }
}

impl Value {
  /// Convert to C string for puts()
  fn to_c_string(&self) -> Option<Vec<u8>> {
    match self {
      Value::String(s) => {
        let mut bytes = s.as_bytes().to_vec();
        bytes.push(0); // null terminator
        Some(bytes)
      }
      _ => None,
    }
  }
}

/// Extract a human-readable string representation from a Value.
/// Supports recursive unwrapping of Optional values.
fn extract_value_string(val: &Value, mm: &MemoryManager) -> String {
  match val {
    Value::String(s) => s.clone(),
    Value::Int(i) => format!("{}", i),
    Value::Uint(u) => format!("{}", u),
    Value::Float(f) => format!("{}", f),
    Value::Bool(b) => {
      if *b {
        "true".to_string()
      } else {
        "false".to_string()
      }
    }
    Value::Null => "null".to_string(),
    Value::FnPtr(_) => "<function pointer>".to_string(),
    Value::Struct(name, fields) if name == "text" && fields.len() >= 3 => {
      // text struct: {ptr, bytes, chars}
      let ptr_val = &fields[0];
      let len_val = &fields[1];

      let len = match len_val {
        Value::Int(l) => *l as usize,
        Value::Uint(l) => *l as usize,
        _ => 0,
      };

      match ptr_val {
        Value::String(s) => {
          if len <= s.len() {
            s[..len].to_string()
          } else {
            s.clone()
          }
        }
        Value::Pointer(p_ptr) => {
          let mut bytes = Vec::with_capacity(len);
          for i in 0..len {
            let addr = *p_ptr as i64 + i as i64;
            if let Some(b) = mm.read_byte(addr, 0) {
              bytes.push(b);
            } else {
              bytes.push(0);
            }
          }
          String::from_utf8_lossy(&bytes).to_string()
        }
        _ => String::new(),
      }
    }
    Value::Optional { is_some, value } => {
      if *is_some {
        extract_value_string(value, mm)
      } else {
        "none".to_string()
      }
    }
    Value::Pointer(addr) => {
      // This is a pointer to a text struct - extract ptr (field 0) and bytes (field 1)
      let combined_addr = *addr as i64;
      let ptr_val = mm.load(combined_addr); // field 0: ptr
      let len_val = mm.load(combined_addr + 8); // field 1: bytes

      let len = match len_val {
        Value::Int(l) => l as usize,
        Value::Uint(l) => l as usize,
        _ => 0,
      };

      // Get the actual string data
      match ptr_val {
        Value::String(s) => {
          if len <= s.len() {
            s[..len].to_string()
          } else {
            s
          }
        }
        Value::Pointer(p_ptr) => {
          let mut bytes = Vec::with_capacity(len);
          for i in 0..len {
            if let Some(b) = mm.read_byte(p_ptr as i64, i as i64) {
              bytes.push(b);
            }
          }
          String::from_utf8_lossy(&bytes).to_string()
        }
        Value::Int(pa) => {
          let mut bytes = Vec::with_capacity(len);
          for i in 0..len {
            if let Some(b) = mm.read_byte(pa, i as i64) {
              bytes.push(b);
            }
          }
          String::from_utf8_lossy(&bytes).to_string()
        }
        Value::Uint(pa) => {
          let mut bytes = Vec::with_capacity(len);
          for i in 0..len {
            if let Some(b) = mm.read_byte(pa as i64, i as i64) {
              bytes.push(b);
            }
          }
          String::from_utf8_lossy(&bytes).to_string()
        }
        _ => String::new(),
      }
    }
    Value::Struct(name, fields) if name.starts_with("optional_") && fields.len() >= 2 => {
      // Optional struct: {is_present, value}
      let is_present = match &fields[0] {
        Value::Bool(b) => *b,
        _ => false,
      };
      if is_present {
        extract_value_string(&fields[1], mm)
      } else {
        "nothing".to_string()
      }
    }
    Value::Struct(_, _) => "{struct}".to_string(),
    // A fixed inline array (`[N x T]`) renders like the plain array form of
    // LDP-0003 §3.4: `[1, 2, 3]`, with nested brackets restored from the flat
    // row-major element list.
    Value::Array(elements) => {
      let rendered: Vec<String> = elements
        .iter()
        .map(|element| extract_value_string(element, mm))
        .collect();
      format!("[{}]", rendered.join(", "))
    }
  }
}

/// Recursively deep-copy a `Value`. Nested `str` buffers are freshly allocated;
/// primitives and pointers are cloned (shallow). Structs, optionals, and inline
/// arrays recurse into their fields/components.
fn deep_copy_value(val: &Value, mem: &mut MemoryManager) -> Result<Value, Box<dyn Error>> {
  match val {
    Value::Struct(name, fields) if Value::is_descriptor_struct(name) => {
      deep_copy_descriptor(name, fields, mem)
    }
    // A lexicon descriptor needs its value type to lay out and recursively
    // deep-copy entries; the dedicated `LexiconCopy` instruction supplies it.
    Value::Struct(name, _) if Value::is_lexicon_descriptor(name) => Err(
      format!(
        "DeepCopy: a lexicon descriptor ('{name}') must be copied with LexiconCopy, which \
         carries the value type (LDP-0005 §3.7.3)"
      )
      .into(),
    ),
    Value::Struct(name, fields) if name == "text" => {
      let s = extract_value_string(val, mem);
      // A copy allocates: it counts against the `--alloc-fail-at` cap, and an
      // exhausted cap is a clean failure (LDP-0003 Z3.17).
      let data_addr = mem.alloc_checked_string_copy(&s)?;
      Ok(Value::Struct(
        "text".to_string(),
        vec![
          Value::Pointer(data_addr as u64),
          Value::Uint(s.len() as u64),
          Value::Uint(s.chars().count() as u64),
        ],
      ))
    }
    Value::Struct(name, fields) if name == "binary" => deep_copy_binary(val, mem),
    Value::Struct(name, fields) => {
      let mut copied = Vec::with_capacity(fields.len());
      for field in fields {
        match deep_copy_value(field, mem) {
          Ok(copied_field) => copied.push(copied_field),
          Err(err) => {
            for done in &copied {
              destroy_value(done, mem);
            }
            return Err(err);
          }
        }
      }
      Ok(Value::Struct(name.clone(), copied))
    }
    Value::Optional { is_some, value } => {
      let inner = deep_copy_value(value, mem)?;
      Ok(Value::Optional {
        is_some: *is_some,
        value: Box::new(inner),
      })
    }
    // An inline array value owns its element values outright. No element type
    // that owns heap data is allowed in an `inline` field in 1.0.0
    // (LDP-0003 §3.2.1), but the recursion keeps the copy complete if that
    // restriction is ever relaxed.
    Value::Array(elements) => {
      let mut copied = Vec::with_capacity(elements.len());
      for element in elements {
        match deep_copy_value(element, mem) {
          Ok(copied_element) => copied.push(copied_element),
          Err(err) => {
            for done in &copied {
              destroy_value(done, mem);
            }
            return Err(err);
          }
        }
      }
      Ok(Value::Array(copied))
    }
    other => Ok(other.clone()),
  }
}

/// Deep-copy a dynamic-array descriptor value (LDP-0003 §3.1.1).
///
/// The descriptor's words are copied verbatim and its payload is duplicated, so
/// the copy owns an independent buffer with the same live elements. The payload's
/// byte size is the size of the region the descriptor points at (a constructed
/// array is compact, so this covers exactly `product(count_i)` element slots);
/// the element type is not needed here.
///
/// The element values are copied at the word level, which is complete only for
/// an element type that owns no heap data of its own. An owning element type
/// (`text`, a struct with an owning field, an owning optional) is copied
/// element by element by the code generator, which emits a `DeepCopy` for each
/// element before this instruction can see the descriptor, so this function is
/// never reached with aliased element payloads.
///
/// The descriptor layout depends on the rank: rank 1 is
/// `{ ptr, rank, count, capacity }`, a rectangular rank `r` is
/// `{ ptr, rank, count_1, ..., count_r }` with no capacity (LDP-0003 §4.2.4).
fn deep_copy_descriptor(
  name: &str,
  fields: &[Value],
  mem: &mut MemoryManager,
) -> Result<Value, Box<dyn Error>> {
  let rank = match fields.get(1) {
    Some(Value::Uint(rank)) => *rank,
    Some(Value::Int(rank)) => *rank as u64,
    other => {
      return Err(
        format!(
          "dynamic-array deep-copy: descriptor `rank` word is not an integer, got {:?}",
          other
        )
        .into(),
      );
    }
  };
  if fields.len() as u64 != if rank == 1 { 4 } else { rank + 2 } {
    return Err(
      format!(
        "dynamic-array deep-copy: rank {rank} descriptor has {} words",
        fields.len()
      )
      .into(),
    );
  }
  let base = match fields.first() {
    Some(Value::Pointer(addr)) => *addr as i64,
    Some(Value::Int(0) | Value::Uint(0) | Value::Null) => {
      // A zero-product array owns no payload; its null `ptr` word is the value.
      return Ok(Value::Struct(name.to_string(), fields.to_vec()));
    }
    other => {
      return Err(
        format!(
          "dynamic-array deep-copy: descriptor `ptr` word is not a pointer, got {:?}",
          other
        )
        .into(),
      );
    }
  };
  // Extents live in the words after `ptr` and `rank`; their product is the live
  // element count (a capacity word exists only at rank 1, after the count).
  let mut count: u64 = 1;
  for word in fields.iter().skip(2).take(rank as usize) {
    let extent = match word {
      Value::Uint(extent) => *extent,
      Value::Int(extent) => *extent as u64,
      other => {
        return Err(
          format!(
            "dynamic-array deep-copy: descriptor extent word is not an integer, got {:?}",
            other
          )
          .into(),
        );
      }
    };
    count = count.checked_mul(extent).ok_or_else(|| {
      format!("dynamic-array deep-copy: extent product overflows u64 ({count} × {extent})")
    })?;
  }
  if count == 0 {
    return Ok(Value::Struct(name.to_string(), fields.to_vec()));
  }
  // A partial-index descriptor (`m[i]` of a rectangular array) points into the
  // middle of the origin's payload, so the payload need not start a region. Find
  // the containing region and copy its suffix from the descriptor's `ptr` on: the
  // descriptor's live elements are the first `product(count_i)` slots of that
  // suffix. Copying the whole suffix is harmless for a compact origin and keeps
  // this path element-type-agnostic.
  let (region_base, region) = match mem
    .regions
    .iter()
    .find(|(region_base, region)| {
      let offset = base - **region_base;
      offset >= 0 && offset < region.size
    })
    .map(|(region_base, region)| (*region_base, region.clone()))
  {
    Some(found) => found,
    None => {
      return Err(
        format!("dynamic-array deep-copy: payload at {base:#x} is not a tracked allocation").into(),
      );
    }
  };
  let start_offset = base - region_base;
  let copied_size = region.size - start_offset;
  let new_base = match mem.alloc_checked_raw(copied_size.max(0) as usize) {
    Some(base) => base,
    None => return Err("allocation failed while copying an array".into()),
  };
  // The element values are richer than a byte image (an `i32` is stored as an
  // integer, not four bytes), so copy the region's typed contents rather than
  // writing a byte image.
  if let Some(new_region) = mem.regions.get_mut(&new_base) {
    new_region.fields = region
      .fields
      .iter()
      .filter(|(offset, _)| **offset >= start_offset)
      .map(|(offset, value)| (offset - start_offset, value.clone()))
      .collect();
  }
  let mut copied = fields.to_vec();
  copied[0] = Value::Pointer(new_base as u64);
  Ok(Value::Struct(name.to_string(), copied))
}

// ── Determinant and inverse (LDP-0003 §3.7) ──────────────────────

/// Read the elements of a square rank-2 descriptor in row-major order.
///
/// `address` is the descriptor's ABI address, so the words are read exactly as
/// the code generator laid them out: `ptr` at +0, `rank` at +8, and the two
/// extents at +16 and +24 (LDP-0003 §4.2.4). The determinant and inverse are
/// defined only for square floating-point matrices (§3.7); a malformed
/// descriptor is an error rather than a silent zero.
fn read_square_matrix(
  address: i64,
  element: &IrType,
  mem: &MemoryManager,
) -> Result<(usize, Vec<f64>), Box<dyn Error>> {
  let rank = matrix_extent(&mem.load(address + 8), "rank")?;
  if rank != 2 {
    return Err(format!("matrix operation: descriptor rank {rank} is not a matrix").into());
  }
  let rows = matrix_extent(&mem.load(address + 16), "count_1")?;
  let columns = matrix_extent(&mem.load(address + 24), "count_2")?;
  if rows != columns {
    return Err(format!("matrix operation requires a square matrix; got {rows}×{columns}").into());
  }
  let n = usize::try_from(rows)
    .map_err(|_| format!("matrix operation: a {rows}×{rows} matrix is too large"))?;
  let count = n
    .checked_mul(n)
    .ok_or_else(|| format!("matrix operation: a {n}×{n} matrix is too large"))?;
  if count == 0 {
    // A zero-product matrix owns no payload, so its null `ptr` is the value.
    return Ok((0, Vec::new()));
  }
  let base = match mem.load(address) {
    Value::Pointer(addr) => addr as i64,
    other => {
      return Err(format!("matrix operation: descriptor 'ptr' word is {other:?}").into());
    }
  };
  if base == 0 {
    return Err("matrix operation: a non-empty matrix has a null payload".into());
  }
  let element_size = element
    .size_bytes()
    .ok_or_else(|| format!("matrix operation: element type '{element}' has no fixed size"))?
    as i64;
  if element_size <= 0 {
    return Err(format!("matrix operation: element size {element_size} is not positive").into());
  }
  let mut matrix = Vec::with_capacity(count);
  for index in 0..count {
    let at = base + index as i64 * element_size;
    matrix.push(match mem.load(at) {
      Value::Float(value) => value,
      other => {
        return Err(
          format!("matrix operation: element {index} is not a float, got {other:?}").into(),
        );
      }
    });
  }
  Ok((n, matrix))
}

/// One extent word of a descriptor.
fn matrix_extent(word: &Value, field: &str) -> Result<u64, Box<dyn Error>> {
  match word {
    Value::Uint(extent) => Ok(*extent),
    Value::Int(extent) if *extent >= 0 => Ok(*extent as u64),
    other => Err(format!("matrix operation: descriptor '{field}' word is {other:?}").into()),
  }
}

/// The descriptor address held by a matrix instruction's source operand.
fn matrix_descriptor_address(
  value: Option<&Value>,
  operation: &str,
) -> Result<i64, Box<dyn Error>> {
  match value {
    Some(Value::Pointer(address)) => Ok(*address as i64),
    Some(Value::Int(address)) => Ok(*address),
    other => Err(format!("{operation}: expected a descriptor address, got {other:?}").into()),
  }
}

/// Gaussian elimination with partial pivoting: the canonical factorization of
/// LDP-0003 §3.7.
///
/// The multipliers are stored in the subdiagonal and the upper triangle holds
/// `U`. Pivot selection is "largest magnitude, ties to the lowest row", except
/// that the **lowest row containing NaN** wins when the active column has a NaN
/// (IEEE comparisons with NaN are false, so a plain magnitude scan would skip
/// it). Singularity is an **exactly-zero** pivot — no tolerance — and a NaN or
/// infinite pivot is not zero.
///
/// Returns the recorded row swaps in the order they happened, or `None` when the
/// matrix is singular.
fn factorize_matrix(matrix: &mut [f64], n: usize) -> Option<Vec<(usize, usize)>> {
  let trace = dump_pivots_enabled();
  let mut swaps = Vec::new();
  for k in 0..n {
    let mut pivot = k;
    let mut found_nan = false;
    for i in k..n {
      if matrix[i * n + k].is_nan() {
        pivot = i;
        found_nan = true;
        break;
      }
    }
    if !found_nan {
      for i in (k + 1)..n {
        if matrix[i * n + k].abs() > matrix[pivot * n + k].abs() {
          pivot = i;
        }
      }
    }
    if trace {
      // 1-based column and row, matching the language's index convention and
      // the acceptance matrix's white-box expectations (P1.03 names pivot row
      // 1). The pivot is reported *before* the singularity check, so a
      // singular matrix's exactly-zero pivot appears in the trace.
      eprintln!(
        "pivot column={} row={} value={:?}",
        k + 1,
        pivot + 1,
        matrix[pivot * n + k]
      );
    }
    if matrix[pivot * n + k] == 0.0 {
      return None;
    }
    if pivot != k {
      for column in 0..n {
        matrix.swap(k * n + column, pivot * n + column);
      }
      swaps.push((k, pivot));
    }
    for i in (k + 1)..n {
      matrix[i * n + k] /= matrix[k * n + k];
      if trace {
        eprintln!(
          "eliminate row={} column={} value={:?}",
          i + 1,
          k + 1,
          matrix[i * n + k]
        );
      }
      for j in (k + 1)..n {
        matrix[i * n + j] -= matrix[i * n + k] * matrix[k * n + j];
        if trace {
          eprintln!(
            "eliminate row={} column={} value={:?}",
            i + 1,
            j + 1,
            matrix[i * n + j]
          );
        }
      }
    }
  }
  Some(swaps)
}

/// Solve `A·X = I` column by column from the factorization (LDP-0003 §3.7).
///
/// Column `j` of the result is `x`. The recorded row swaps are applied to the
/// unit vector `b` in the order they happened, then `L·y = b` is solved forward
/// and `U·x = y` backward, both accumulating in ascending index order so the
/// operation sequence is fixed.
fn solve_inverse(matrix: &[f64], swaps: &[(usize, usize)], n: usize) -> Vec<f64> {
  let mut result = vec![0.0; n * n];
  for column in 0..n {
    let mut b = vec![0.0; n];
    b[column] = 1.0;
    for (k, p) in swaps {
      b.swap(*k, *p);
    }
    let mut y = vec![0.0; n];
    for i in 0..n {
      let mut sum = 0.0;
      for k in 0..i {
        sum += matrix[i * n + k] * y[k];
      }
      y[i] = b[i] - sum;
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
      let mut sum = 0.0;
      for k in (i + 1)..n {
        sum += matrix[i * n + k] * x[k];
      }
      x[i] = (y[i] - sum) / matrix[i * n + i];
    }
    for i in 0..n {
      result[i * n + column] = x[i];
    }
  }
  result
}

/// Build a fresh rank-2 descriptor whose payload holds `values` in row-major
/// order (`n × n`). A zero-product shape keeps a null pointer and allocates
/// nothing (LDP-0003 §2.1.8).
fn build_matrix_value(
  element: &IrType,
  n: usize,
  values: &[f64],
  mem: &mut MemoryManager,
) -> Result<Value, Box<dyn Error>> {
  let ty = IrType::dynamic_array(element.clone(), 2);
  let name = ty.to_string();
  if n == 0 {
    return Ok(Value::Struct(
      name,
      vec![
        Value::Int(0),
        Value::Uint(2),
        Value::Uint(0),
        Value::Uint(0),
      ],
    ));
  }
  let element_size = element
    .size_bytes()
    .ok_or_else(|| format!("matrix operation: element type '{element}' has no fixed size"))?
    as usize;
  let bytes = n
    .checked_mul(n)
    .and_then(|count| count.checked_mul(element_size))
    .ok_or_else(|| format!("matrix operation: a {n}×{n} result is too large"))?;
  let base = mem.alloc_raw(bytes);
  for (index, value) in values.iter().enumerate() {
    mem.store(base + (index * element_size) as i64, Value::Float(*value))?;
  }
  Ok(Value::Struct(
    name,
    vec![
      Value::Pointer(base as u64),
      Value::Uint(2),
      Value::Uint(n as u64),
      Value::Uint(n as u64),
    ],
  ))
}

/// Deep-copy a `binary` value.
fn deep_copy_binary(val: &Value, mem: &mut MemoryManager) -> Result<Value, Box<dyn Error>> {
  let (base, len) = match val {
    Value::Struct(name, fields) if name == "binary" => {
      let base = match fields.first() {
        Some(Value::Pointer(b)) => *b as i64,
        _ => return Err("binary deep-copy: missing ptr field".into()),
      };
      let len = match fields.get(1) {
        Some(Value::Uint(l)) => *l as usize,
        Some(Value::Int(l)) => *l as usize,
        _ => return Err("binary deep-copy: missing bytes field".into()),
      };
      (base, len)
    }
    _ => return Err("deep_copy_binary called on non-binary value".into()),
  };

  let bytes = mem_read_bytes(mem, base, 0, len);
  let data_addr = mem.alloc_checked_bytes_copy(&bytes)?;
  Ok(Value::Struct(
    "binary".to_string(),
    vec![Value::Pointer(data_addr as u64), Value::Uint(len as u64)],
  ))
}

// ── Centralized extern dispatch helpers ──────────────────────────

/// Byte length of the first `chars` UTF-8 code points in a foreign buffer,
/// then require a NUL terminator exactly at that byte (LDP-0003 §3.3.2).
///
/// A code point is counted by its leading byte: every byte that is not a UTF-8
/// continuation byte (`10xxxxxx`) starts one. No UTF-8 validation is performed;
/// the binding author is responsible for the buffer's encoding. `chars == 0`
/// returns zero without dereferencing the pointer, so an empty result may carry
/// a null pointer.
///
/// A terminator before the declared count means the buffer holds fewer code
/// points than declared, and a byte past the count without a terminator means
/// the string is longer than declared. Both are contract violations and abort,
/// as does an address outside the interpreter's known memory. Aborting (rather
/// than returning an error) matches the trap instructions: an FFI contract
/// violation is a fatal runtime error, not a value the program can continue
/// from.
fn ffi_text_scan_fail(
  message: String,
  mem: &mut MemoryManager,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
) -> ! {
  write_error_and_abort(
    &colorize_error(&format!("ERROR: {message}")),
    unwind_cleanup(mem, ir_module, struct_field_counts),
  );
}

fn ffi_text_scan_bytes(
  mem: &mut MemoryManager,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
  base: i64,
  offset: i64,
  chars: u64,
) -> u64 {
  if chars == 0 {
    return 0;
  }
  if base == 0 {
    ffi_text_scan_fail(
      "FFI text return: the foreign function returned a null pointer for a non-empty result \
       (LDP-0003 §3.3.2)"
        .to_string(),
      mem,
      ir_module,
      struct_field_counts,
    );
  }
  let mut bytes: u64 = 0;
  let mut seen: u64 = 0;
  while seen < chars {
    let Some(byte) = mem.read_byte(base, offset + bytes as i64) else {
      ffi_text_scan_fail(
        format!(
          "FFI text return: the buffer ended after {bytes} byte(s), before the declared {chars} \
           code point(s) (LDP-0003 §3.3.2)"
        ),
        mem,
        ir_module,
        struct_field_counts,
      );
    };
    if byte == 0 {
      ffi_text_scan_fail(
        format!(
          "FFI text return: the buffer holds {seen} code point(s), fewer than the declared {chars} \
           (LDP-0003 §3.3.2)"
        ),
        mem,
        ir_module,
        struct_field_counts,
      );
    }
    if byte & 0xC0 != 0x80 {
      seen += 1;
    }
    bytes += 1;
  }
  let Some(terminator) = mem.read_byte(base, offset + bytes as i64) else {
    ffi_text_scan_fail(
      format!(
        "FFI text return: no NUL terminator at byte {bytes}, past the declared {chars} code \
         point(s) (LDP-0003 §3.3.2)"
      ),
      mem,
      ir_module,
      struct_field_counts,
    );
  };
  if terminator != 0 {
    ffi_text_scan_fail(
      format!(
        "FFI text return: expected a NUL terminator at byte {bytes}, found {terminator:#04x} \
         (LDP-0003 §3.3.2)"
      ),
      mem,
      ir_module,
      struct_field_counts,
    );
  }
  bytes
}

/// Extract an integer (i64) from a value argument.
fn get_int_arg(
  args: &[ValueId],
  idx: usize,
  values: &HashMap<ValueId, Value>,
  default: i64,
) -> i64 {
  args
    .get(idx)
    .and_then(|id| values.get(id))
    .map(|v| match v {
      Value::Int(i) => *i,
      Value::Uint(u) => *u as i64,
      _ => default,
    })
    .unwrap_or(default)
}

/// Extract an unsigned integer argument (u64-safe).
fn get_uint_arg(
  args: &[ValueId],
  idx: usize,
  values: &HashMap<ValueId, Value>,
  default: u64,
) -> u64 {
  match args.get(idx).and_then(|id| values.get(id)) {
    Some(Value::Uint(u)) => *u,
    Some(Value::Int(i)) => *i as u64,
    _ => default,
  }
}

/// Read the byte content of a `text` or `binary` descriptor value.
///
/// The descriptor's `ptr` field may already be a pointer (heap or static) or,
/// for a freshly built literal, an inline string value. Reading it here avoids
/// an IR `ExtractField` on field 0, which materialises a fresh C string.
fn descriptor_bytes(value: &Value, mem: &MemoryManager) -> Result<Vec<u8>, Box<dyn Error>> {
  match value {
    Value::Struct(name, fields) if (name == "text" || name == "binary") && fields.len() >= 2 => {
      let len = match &fields[1] {
        Value::Int(i) => (*i).max(0) as usize,
        Value::Uint(u) => *u as usize,
        other => {
          return Err(format!("descriptor_bytes: invalid length field {other:?}").into());
        }
      };
      match &fields[0] {
        Value::String(s) => {
          let bytes = s.as_bytes();
          let take = len.min(bytes.len());
          Ok(bytes[..take].to_vec())
        }
        Value::Pointer(ptr) => Ok(mem_read_bytes(mem, *ptr as i64, 0, len)),
        Value::Uint(ptr) => Ok(mem_read_bytes(mem, *ptr as i64, 0, len)),
        Value::Int(ptr) => Ok(mem_read_bytes(mem, *ptr, 0, len)),
        Value::Null => Ok(Vec::new()),
        other => Err(format!("descriptor_bytes: unsupported pointer field {:?}", other).into()),
      }
    }
    Value::String(s) => Ok(s.as_bytes().to_vec()),
    other => Err(format!("descriptor_bytes: expected text or binary, got {:?}", other).into()),
  }
}

/// Allocate an owned `text` value holding `s` and return the interpreter value.
///
/// Formatting output is a conversion result, not a program copy, so it is
/// allocated outside the `--alloc-fail-at` copy cap (like the existing
/// float-to-text conversion).
fn finish_text_value(s: &str, mem: &mut MemoryManager) -> Result<Value, Box<dyn Error>> {
  // Formatting allocates its result on the heap, so an injected allocation
  // failure surfaces through the normal runtime error path (LDP-0014). The
  // distinct message separates an output allocation from a program copy in
  // `--alloc-fail-at` diagnostics.
  let base = mem
    .alloc_checked_string_copy(s)
    .map_err(|_| "allocation failed while formatting a value".to_string())?;
  Ok(Value::Struct(
    "text".to_string(),
    vec![
      Value::Pointer(base as u64),
      Value::Uint(s.len() as u64),
      Value::Uint(s.chars().count() as u64),
    ],
  ))
}

/// Escape a text value for a composite/debug text field (quotes, backslashes,
/// and control characters).
fn escape_text_field(text: &str) -> String {
  let mut out = String::with_capacity(text.len());
  for ch in text.chars() {
    match ch {
      '"' => out.push_str("\\\""),
      '\\' => out.push_str("\\\\"),
      '\n' => out.push_str("\\n"),
      '\r' => out.push_str("\\r"),
      '\t' => out.push_str("\\t"),
      c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04X}", c as u32)),
      c => out.push(c),
    }
  }
  out
}

/// Extract a pointer (base, offset) from a value argument.
/// String values are lazily allocated as null-terminated C strings.
/// Returns (base, offset, Option<owned_addr>) — caller must free owned_addr after use.
fn get_ptr_arg(
  args: &[ValueId],
  idx: usize,
  values: &HashMap<ValueId, Value>,
  mem: &mut MemoryManager,
) -> Result<(i64, i64, Option<i64>), Box<dyn Error>> {
  match args.get(idx).and_then(|id| values.get(id)) {
    Some(Value::Pointer(addr)) => Ok((*addr as i64, 0, None)),
    Some(Value::String(s)) => {
      let addr = mem.alloc_null_terminated_string(s)?;
      Ok((addr, 0, Some(addr)))
    }
    Some(Value::Int(addr)) => Ok((*addr, 0, None)),
    Some(Value::Uint(addr)) => Ok((*addr as i64, 0, None)),
    other => Err(format!("expected pointer or string, got {:?}", other).into()),
  }
}

/// Read bytes from the interpreter's simulated memory.
fn mem_read_bytes(mem: &MemoryManager, base: i64, offset: i64, count: usize) -> Vec<u8> {
  (0..count)
    .filter_map(|i| mem.read_byte(base, offset + i as i64))
    .collect()
}

/// Write raw bytes to a file descriptor: stdout (fd=1), stderr (fd=2), or a
/// file registered in `FILE_HANDLES` (fd >= 3). Returns the number of bytes
/// written, or -1 on error (matching POSIX `write` semantics).
///
/// This is the single implementation behind the `write` extern, so the
/// runtime-error path can emit through the same user-replaceable I/O hook
/// instead of writing to stderr directly.
fn write_to_fd(fd: i32, buf: &[u8]) -> i64 {
  use std::io::Write;
  match fd {
    1 => std::io::stdout()
      .write_all(buf)
      .map(|_| buf.len() as i64)
      .unwrap_or(-1),
    2 => std::io::stderr()
      .write_all(buf)
      .map(|_| buf.len() as i64)
      .unwrap_or(-1),
    fd if fd >= 3 => FILE_HANDLES.with(|h| {
      #[allow(clippy::unwrap_used, clippy::expect_used)]
      let mut handles = h.lock().expect("mutex poisoned");
      match handles.get_mut(&fd) {
        Some(file) => file.write_all(buf).map(|_| buf.len() as i64).unwrap_or(-1),
        None => -1,
      }
    }),
    _ => -1,
  }
}

// ── Value extraction helpers ─────────────────────────────────────

impl Value {
  #[allow(dead_code)]
  fn as_i64(&self) -> i64 {
    match self {
      Value::Int(i) => *i,
      Value::Uint(u) => *u as i64,
      _ => 0,
    }
  }
  #[allow(dead_code)]
  fn as_u64(&self) -> u64 {
    match self {
      Value::Uint(u) => *u,
      Value::Int(i) => *i as u64,
      _ => 0,
    }
  }
  #[allow(dead_code)]
  fn as_f64(&self) -> f64 {
    match self {
      Value::Float(f) => *f,
      Value::Int(i) => *i as f64,
      Value::Uint(u) => *u as f64,
      _ => 0.0,
    }
  }
  #[allow(dead_code)]
  fn as_bool(&self) -> bool {
    matches!(self, Value::Bool(true))
  }
  #[allow(dead_code)]
  fn as_ptr_addr(&self) -> u64 {
    match self {
      Value::Pointer(a) => *a,
      Value::Int(i) => *i as u64,
      Value::Uint(u) => *u,
      _ => 0,
    }
  }
}

/// Centralized dispatch for all `FuncRef::External` function calls.
/// Returns the result value (None for void functions).
///
/// The 9 parameters are justified: this is the single dispatch point for
/// every extern, needing access to values, memory, the module, and error state.
#[allow(clippy::too_many_arguments)]
/// Format the current system time as an ISO-8601 UTC timestamp (YYYY-MM-DDTHH:MM:SSZ).
fn system_timestamp_utc() -> String {
  use std::time::SystemTime;
  match SystemTime::now().duration_since(SystemTime::UNIX_EPOCH) {
    Ok(dur) => {
      let secs = dur.as_secs();
      let days = secs / 86400;
      let time = secs % 86400;
      let hours = time / 3600;
      let mins = (time % 3600) / 60;
      let secs = time % 60;
      let total_days = days + 719468;
      let era = total_days / 146097;
      let doe = total_days - era * 146097;
      let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
      let y = yoe + era * 400;
      let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
      let mp = (5 * doy + 2) / 153;
      let d = doy - (153 * mp + 2) / 5 + 1;
      let m = if mp < 10 { mp + 3 } else { mp - 9 };
      let y = if m <= 2 { y + 1 } else { y };
      format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        y, m, d, hours, mins, secs
      )
    }
    Err(_) => "unknown".to_string(),
  }
}

/// Monotonic nanoseconds since process start (WASI `CLOCK_MONOTONIC` semantics).
static WASI_CLOCK_ORIGIN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

fn wasi_monotonic_nanos() -> u64 {
  WASI_CLOCK_ORIGIN
    .get_or_init(std::time::Instant::now)
    .elapsed()
    .as_nanos() as u64
}

/// Read a monotonic, suspend-inclusive, boot-relative clock as `(seconds, nanoseconds)`.
///
/// `clock_id` must be `CLOCK_BOOTTIME` (7). The platform branch maps that logical
/// clock onto the host's native suspend-inclusive monotonic clock:
/// - Linux/Android: `clock_gettime(CLOCK_BOOTTIME)` (the same syscall).
/// - macOS: `mach_continuous_time()` (advances across sleep).
/// - Windows: `QueryInterruptTimePrecise()` (100-ns units, includes sleep).
///
/// WASI is not handled here: the stdlib calls `clock_time_get` directly on that
/// target (see `doc/proposals/LDP-0002-builtin-uptime.md`).
fn read_clock(clock_id: i32) -> Result<(i64, i64), Box<dyn Error>> {
  if clock_id != 7 {
    return Err(format!("unsupported clock_id {clock_id} (only CLOCK_BOOTTIME=7)").into());
  }

  #[cfg(target_os = "linux")]
  {
    let mut ts = libc::timespec {
      tv_sec: 0,
      tv_nsec: 0,
    };
    // SAFETY: `ts` is a valid, writable out-parameter of the correct size.
    if unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut ts) } != 0 {
      return Err("clock_gettime(CLOCK_BOOTTIME) failed".into());
    }
    Ok((ts.tv_sec as i64, ts.tv_nsec as i64))
  }

  #[cfg(target_os = "macos")]
  {
    // SAFETY: plain C FFI calls with no aliasing or lifetime hazards.
    let ticks = unsafe { mach2::mach_time::mach_continuous_time() };
    let mut info = mach2::mach_time::mach_timebase_info_data_t { numer: 0, denom: 0 };
    // SAFETY: `info` is a valid, writable out-parameter of the correct size.
    let kr = unsafe { mach2::mach_time::mach_timebase_info(&mut info) };
    if kr != 0 {
      return Err(
        format!("mach_timebase_info failed: kern_return_t {kr} (KERN_SUCCESS = 0)").into(),
      );
    }
    if info.numer == 0 || info.denom == 0 {
      return Err(
        format!(
          "mach_timebase_info returned a zero timebase: numer={}, denom={}",
          info.numer, info.denom
        )
        .into(),
      );
    }
    let nanos = (ticks as u128) * (info.numer as u128) / (info.denom as u128);
    Ok((
      (nanos / 1_000_000_000) as i64,
      (nanos % 1_000_000_000) as i64,
    ))
  }

  #[cfg(target_os = "windows")]
  {
    // SAFETY: plain C FFI call.
    let ticks_100ns =
      unsafe { windows_sys::Win32::System::Performance::QueryInterruptTimePrecise() };
    let nanos = (ticks_100ns as u128) * 100;
    Ok((
      (nanos / 1_000_000_000) as i64,
      (nanos % 1_000_000_000) as i64,
    ))
  }

  #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
  {
    Err("no suspend-inclusive monotonic clock for this host".into())
  }
}

/// Parse and cache the `LALE_LOG_LEVEL` environment variable.
///
/// Values: `log` (default), `warn`, `alert`, `off`. Anything else is an error.
/// The result is cached so the environment is read once, not per statement.
fn log_level_from_env() -> Result<i32, String> {
  static CACHE: std::sync::OnceLock<Result<i32, String>> = std::sync::OnceLock::new();
  CACHE
    .get_or_init(|| {
      let raw = match std::env::var("LALE_LOG_LEVEL") {
        Ok(value) => value,
        Err(std::env::VarError::NotPresent) => return Ok(3),
        Err(std::env::VarError::NotUnicode(value)) => {
          return Err(format!(
            "invalid LALE_LOG_LEVEL value '{}'; expected one of: log, warn, alert, off",
            value.to_string_lossy()
          ));
        }
      };
      match raw.trim() {
        "" | "log" => Ok(3),
        "warn" => Ok(2),
        "alert" => Ok(1),
        "off" => Ok(0),
        other => Err(format!(
          "invalid LALE_LOG_LEVEL value '{other}'; expected one of: log, warn, alert, off"
        )),
      }
    })
    .clone()
}

/// Format an `f64` using the shortest decimal representation that round-trips
/// (the Ryu algorithm, via the `ryu` crate), then apply Lale's documented
/// convention: plain decimal for magnitudes in `[1e-4, 1e16)`, scientific
/// notation outside that range, and trailing zeros stripped.
fn format_f64_shortest(f: f64) -> String {
  // Ryu requires a finite, non-zero input and renders negative zero as "-0.0",
  // so handle the special cases explicitly to match Lale's convention.
  if f == 0.0 {
    // Both +0.0 and -0.0 print as "0".
    return "0".to_string();
  }
  if f.is_nan() {
    return "NaN".to_string();
  }
  if f.is_infinite() {
    return if f.is_sign_negative() {
      "-Infinity".to_string()
    } else {
      "Infinity".to_string()
    };
  }

  let mut buffer = ryu::Buffer::new();
  let printed = buffer.format(f);

  // Ryu's `format` differs from Lale's convention in two small ways:
  // 1. It keeps a trailing ".0" on whole numbers ("21.0"); Lale strips it
  //    ("21").
  // 2. It uses plain decimal down to 1e-5; Lale switches to scientific at
  //    1e-4. Ryu renders [1e-5, 1e-4) as "0.0000…", which we rewrite here as
  //    scientific ("1e-5", "1.2345e-5", …).

  // (1) Whole numbers: drop the trailing ".0".
  if let Some(stripped) = printed.strip_suffix(".0") {
    return stripped.to_string();
  }

  // (2) [1e-5, 1e-4): rewrite "[-]0.0000<digits>" as "[-]d[.ddd]e-5".
  let (negative, digits) = match printed.strip_prefix('-') {
    Some(rest) => (true, rest),
    None => (false, printed),
  };
  if let Some(significant) = digits.strip_prefix("0.0000") {
    let mut out = String::with_capacity(significant.len() + 4);
    if negative {
      out.push('-');
    }
    out.push_str(&significant[..1]);
    if significant.len() > 1 {
      out.push('.');
      out.push_str(&significant[1..]);
    }
    out.push_str("e-5");
    return out;
  }

  printed.to_string()
}

/// Dispatch an external (FFI) call. This function threads the full interpreter
/// context through a single match arm, so it takes many parameters by design.
#[allow(clippy::too_many_arguments)]
fn call_extern(
  name: &str,
  args: &[ValueId],
  values: &mut HashMap<ValueId, Value>,
  mem: &mut MemoryManager,
  ir_module: &Module,
  error_stack: &mut Vec<String>,
  struct_field_counts: &HashMap<String, usize>,
  source_file: Option<&str>,
  source_line: Option<i64>,
) -> Result<Option<Value>, Box<dyn Error>> {
  match name {
    // ── Output ──
    "puts" => {
      if let Some(arg_id) = args.first()
        && let Some(value) = values.get(arg_id)
        && let Some(c_string) = value.to_c_string()
      {
        unsafe { puts(c_string.as_ptr() as *const i8) };
      }
      Ok(None)
    }

    // ── Memory management ──
    "__lale_malloc_u64" | "malloc" => {
      // A test may cap the allocator so the checked paths can be exercised: the
      // `n`-th heap allocation after `arm_alloc_failure(n)` reports failure the
      // way a real allocator does, instead of aborting the host process.
      if allocation_capped() {
        return Ok(Some(Value::Pointer(0)));
      }
      let size = get_int_arg(args, 0, values, 64) as usize;
      let (stack_file, stack_line) = resolve_alloc_source();
      let src_file = stack_file.or(source_file.map(|s| s.to_string()));
      let src_line = stack_line.or(source_line);
      let ptr = ALLOC_LOG.with(|log| {
        #[allow(clippy::unwrap_used, clippy::expect_used)]
        log.lock().expect("mutex poisoned").alloc_log(
          size,
          Storage::Heap,
          src_file.as_deref(),
          src_line,
        )
      });
      // Create a MemoryManager region so subsequent stores don't overlap with nearby allocations.
      #[allow(clippy::unwrap_used, clippy::expect_used)]
      mem.regions.insert(
        ptr as i64,
        MemoryRegion {
          base_address: ptr as i64,
          size: size as i64,
          fields: HashMap::new(),
          storage: Storage::Heap,
        },
      );
      Ok(Some(Value::Pointer(ptr as u64)))
    }
    "__lale_free_pointer" | "free" => {
      if let Some(Value::Pointer(addr)) = args.first().and_then(|id| values.get(id)) {
        let base = *addr as i64;
        if mem.release_owned(base) {
          ALLOC_LOG.with(|log| {
            #[allow(clippy::unwrap_used, clippy::expect_used)]
            log
              .lock()
              .expect("mutex poisoned")
              .dealloc_log(base as *mut u8)
          });
        }
      }
      Ok(None)
    }

    // ── Program control ──
    "__lale_exit" => {
      let code = get_int_arg(args, 0, values, 1) as i32;
      std::process::exit(code);
    }

    // ── Math ──
    "pow" => {
      let base = args
        .first()
        .and_then(|id| values.get(id))
        .map(|v| match v {
          Value::Float(f) => *f,
          Value::Int(i) => *i as f64,
          Value::Uint(u) => *u as f64,
          _ => 0.0,
        })
        .unwrap_or(0.0);
      let exp = args
        .get(1)
        .and_then(|id| values.get(id))
        .map(|v| match v {
          Value::Float(f) => *f,
          Value::Int(i) => *i as f64,
          Value::Uint(u) => *u as f64,
          _ => 1.0,
        })
        .unwrap_or(1.0);
      Ok(Some(Value::Float(base.powf(exp))))
    }

    // ── Float-to-string (shortest round-trip) ──
    // TODO(AOT): An AOT backend must produce the identical string. The digits
    // come from the Ryu algorithm (via the `ryu` crate); an AOT backend links
    // the same crate or the C reference implementation (`ulfjack/ryu`) and
    // applies the identical formatting convention in `format_f64_shortest`.
    "__lale_f64_to_str_f64" => {
      let f = match args.first().and_then(|id| values.get(id)) {
        Some(Value::Float(f)) => *f,
        other => ice!(
          "__lale_f64_to_str_f64 expected a float argument, got {:?}",
          other
        ),
      };
      let s = format_f64_shortest(f);
      let base = mem.alloc_null_terminated_string(&s)?;
      Ok(Some(Value::Struct(
        "text".to_string(),
        vec![
          Value::Pointer(base as u64),
          Value::Uint(s.len() as u64),
          Value::Uint(s.chars().count() as u64),
        ],
      )))
    }

    // ── Output formatting (LDP-0014) ──
    "__lale_format_i64"
    | "__lale_format_u64"
    | "__lale_format_f64"
    | "__lale_format_bool"
    | "__lale_format_char"
    | "__lale_format_byte"
    | "__lale_format_pointer" => {
      let flags = get_uint_arg(args, 1, values, 0) as u32;
      let width = get_uint_arg(args, 2, values, 0) as u32;
      let places = get_uint_arg(args, 3, values, 0) as u32;
      let significant = get_uint_arg(args, 4, values, 0) as u32;
      let limit = get_uint_arg(args, 5, values, 0) as u32;
      let group = get_uint_arg(args, 6, values, 0) as u32;
      let opts = FormatOptions::from_packed(flags, width, places, significant, limit, group)?;
      let rendered = match name {
        "__lale_format_i64" => format_signed(get_int_arg(args, 0, values, 0), &opts)?,
        "__lale_format_u64" => format_unsigned(get_uint_arg(args, 0, values, 0), &opts)?,
        "__lale_format_f64" => {
          let value = match args.first().and_then(|id| values.get(id)) {
            Some(Value::Float(f)) => *f,
            other => {
              return Err(
                format!(
                  "__lale_format_f64 expected a float argument, got {:?}",
                  other
                )
                .into(),
              );
            }
          };
          format_float(value, &opts)?
        }
        "__lale_format_bool" => {
          let value = match args.first().and_then(|id| values.get(id)) {
            Some(Value::Bool(b)) => *b,
            other => {
              return Err(
                format!(
                  "__lale_format_bool expected a bool argument, got {:?}",
                  other
                )
                .into(),
              );
            }
          };
          format_bool(value, &opts)?
        }
        "__lale_format_char" => format_char_string(get_uint_arg(args, 0, values, 0) as u32, &opts)?,
        "__lale_format_byte" => format_byte(get_uint_arg(args, 0, values, 0) as u8, &opts)?,
        "__lale_format_pointer" => format_pointer(get_uint_arg(args, 0, values, 0), &opts)?,
        _ => return Err(format!("unknown formatting hook '{}'", name).into()),
      };
      Ok(Some(finish_text_value(&rendered, mem)?))
    }
    "__lale_format_text" => {
      let flags = get_uint_arg(args, 1, values, 0) as u32;
      let width = get_uint_arg(args, 2, values, 0) as u32;
      let places = get_uint_arg(args, 3, values, 0) as u32;
      let significant = get_uint_arg(args, 4, values, 0) as u32;
      let limit = get_uint_arg(args, 5, values, 0) as u32;
      let group = get_uint_arg(args, 6, values, 0) as u32;
      let opts = FormatOptions::from_packed(flags, width, places, significant, limit, group)?;
      let value = args
        .first()
        .and_then(|id| values.get(id))
        .ok_or("__lale_format_text: missing argument")?;
      let data = descriptor_bytes(value, mem)?;
      let text = String::from_utf8(data)
        .map_err(|_| "__lale_format_text: argument is not valid UTF-8".to_string())?;
      let rendered = format_text(&text, &opts)?;
      Ok(Some(finish_text_value(&rendered, mem)?))
    }
    "__lale_format_binary" => {
      let flags = get_uint_arg(args, 1, values, 0) as u32;
      let width = get_uint_arg(args, 2, values, 0) as u32;
      let places = get_uint_arg(args, 3, values, 0) as u32;
      let significant = get_uint_arg(args, 4, values, 0) as u32;
      let limit = get_uint_arg(args, 5, values, 0) as u32;
      let group = get_uint_arg(args, 6, values, 0) as u32;
      let opts = FormatOptions::from_packed(flags, width, places, significant, limit, group)?;
      let value = args
        .first()
        .and_then(|id| values.get(id))
        .ok_or("__lale_format_binary: missing argument")?;
      let data = descriptor_bytes(value, mem)?;
      let rendered = format_binary(&data, &opts)?;
      Ok(Some(finish_text_value(&rendered, mem)?))
    }
    "__lale_escape_text_field" => {
      let value = args
        .first()
        .and_then(|id| values.get(id))
        .ok_or("__lale_escape_text_field: missing argument")?;
      let data = descriptor_bytes(value, mem)?;
      let text = String::from_utf8(data)
        .map_err(|_| "__lale_escape_text_field: argument is not valid UTF-8".to_string())?;
      let escaped = escape_text_field(&text);
      Ok(Some(finish_text_value(&escaped, mem)?))
    }

    // ── POSIX I/O ──
    "write" => {
      let fd = get_int_arg(args, 0, values, -1) as i32;
      let (buf_base, buf_off, owned) = get_ptr_arg(args, 1, values, mem)?;
      let count = get_int_arg(args, 2, values, 0) as usize;
      let buf = mem_read_bytes(mem, buf_base, buf_off, count);

      let result = write_to_fd(fd, &buf);

      if let Some(addr) = owned
        && mem.release_owned(addr)
      {
        ALLOC_LOG.with(|log| {
          #[allow(clippy::unwrap_used, clippy::expect_used)]
          log
            .lock()
            .expect("mutex poisoned")
            .dealloc_log(addr as usize as *mut u8);
        });
      }
      Ok(Some(Value::Int(result)))
    }

    "read" => {
      let fd = get_int_arg(args, 0, values, -1) as i32;
      let (buf_base, buf_off, _) = get_ptr_arg(args, 1, values, mem)?;
      let count = get_int_arg(args, 2, values, 0) as usize;

      let bytes_read = if fd == 0 {
        // stdin
        use std::io::Read;
        let mut buf = vec![0u8; count];
        match std::io::stdin().read(&mut buf) {
          Ok(n) => {
            for (i, &b) in buf[..n].iter().enumerate() {
              mem.store(buf_base + buf_off + i as i64, Value::Int(b as i64))?;
            }
            n as i64
          }
          Err(_) => -1,
        }
      } else if fd >= 3 {
        FILE_HANDLES.with(|h| -> Result<i64, Box<dyn Error>> {
          #[allow(clippy::unwrap_used, clippy::expect_used)]
          let mut handles = h.lock().expect("mutex poisoned");
          if let Some(file) = handles.get_mut(&fd) {
            use std::io::Read;
            let mut buf = vec![0u8; count];
            match file.read(&mut buf) {
              Ok(n) => {
                for (i, &b) in buf[..n].iter().enumerate() {
                  mem.store(buf_base + buf_off + i as i64, Value::Int(b as i64))?;
                }
                Ok(n as i64)
              }
              Err(_) => Ok(-1),
            }
          } else {
            Ok(-1)
          }
        })?
      } else {
        -1 // stdin/stdout/stderr not supported via 'read' extern
      };
      Ok(Some(Value::Int(bytes_read)))
    }

    "open" => {
      let (path_base, path_off, owned) = get_ptr_arg(args, 0, values, mem)?;
      let flags = get_int_arg(args, 1, values, 0) as i32;
      let path_str = mem.read_c_string(path_base, path_off);
      let is_readonly = (flags & 0x3) == 0;

      let open_result = if is_readonly {
        std::fs::File::open(&path_str)
      } else {
        std::fs::OpenOptions::new()
          .write(true)
          .create(true)
          .truncate(true)
          .open(&path_str)
      };

      if let Some(addr) = owned
        && mem.release_owned(addr)
      {
        ALLOC_LOG.with(|log| {
          #[allow(clippy::unwrap_used, clippy::expect_used)]
          log
            .lock()
            .expect("mutex poisoned")
            .dealloc_log(addr as usize as *mut u8);
        });
      }

      let fd = match open_result {
        Ok(file) => {
          let new_fd = NEXT_FD.with(|c| {
            #[allow(clippy::unwrap_used, clippy::expect_used)]
            let mut fd = c.lock().expect("mutex poisoned");
            let cur = *fd;
            *fd += 1;
            cur
          });
          FILE_HANDLES.with(|h| {
            #[allow(clippy::unwrap_used, clippy::expect_used)]
            h.lock().expect("mutex poisoned").insert(new_fd, file);
          });
          new_fd as i64
        }
        Err(_) => -1,
      };
      Ok(Some(Value::Int(fd)))
    }

    "close" => {
      let fd = get_int_arg(args, 0, values, -1) as i32;
      let result = if fd >= 3 {
        FILE_HANDLES.with(|h| {
          #[allow(clippy::unwrap_used, clippy::expect_used)]
          if h.lock().expect("mutex poisoned").remove(&fd).is_some() {
            0
          } else {
            -1
          }
        })
      } else {
        -1
      };
      Ok(Some(Value::Int(result)))
    }

    "lseek" => {
      let fd = get_int_arg(args, 0, values, -1) as i32;
      let offset = get_int_arg(args, 1, values, 0);
      let whence = get_int_arg(args, 2, values, 0) as i32;

      let result = if fd >= 3 {
        FILE_HANDLES.with(|h| {
          #[allow(clippy::unwrap_used, clippy::expect_used)]
          let mut handles = h.lock().expect("mutex poisoned");
          if let Some(file) = handles.get_mut(&fd) {
            use std::io::Seek;
            let seek_from = match whence {
              0 if offset >= 0 => std::io::SeekFrom::Start(offset as u64),
              1 => std::io::SeekFrom::Current(offset),
              2 => std::io::SeekFrom::End(offset),
              _ => return -1,
            };
            match file.seek(seek_from) {
              Ok(pos) => pos as i64,
              Err(_) => -1,
            }
          } else {
            -1
          }
        })
      } else {
        -1
      };
      Ok(Some(Value::Int(result)))
    }

    // ── String parsing (libc strto*) ──
    // TODO(AOT): When an AOT backend exists, replace these interpreter handlers
    // with real FFI calls to libc's strtod/strtol/strtoul. The interpreter
    // emulates the libc API (reads C strings from MemoryManager, writes endptr
    // back to memory). AOT would link directly against libc.
    "strtod" => {
      if args.len() < 2 {
        return Err("strtod requires 2 arguments (nptr, endptr)".into());
      }
      let (nptr_base, nptr_off, _) = get_ptr_arg(args, 0, values, mem)?;
      let endptr_addr = match values.get(&args[1]) {
        Some(Value::Pointer(addr)) => *addr as i64,
        Some(Value::Int(p)) => *p,
        _ => {
          return Err("strtod: endptr argument must be a pointer".into());
        }
      };
      let s = mem.read_c_string(nptr_base, nptr_off);
      // libc `strtod` returns 0.0 (and leaves `*endptr == nptr`) when no
      // conversion is performed; overflow to `±Inf` traps, matching Lale's
      // non-finite policy (see `reject_non_finite`). The whole string must be a
      // valid number — leading or trailing whitespace is not tolerated.
      let (result, consumed) = match s.parse::<f64>() {
        Ok(val) => (
          Value::Float(reject_non_finite(
            val,
            "strtod",
            unwind_cleanup(mem, ir_module, struct_field_counts),
          )),
          s.len(),
        ),
        Err(_) => (Value::Float(0.0), 0),
      };
      mem.store(
        endptr_addr,
        Value::Pointer((nptr_base + nptr_off + consumed as i64) as u64),
      )?;
      Ok(Some(result))
    }

    "strtol" => {
      if args.len() < 3 {
        return Err("strtol requires 3 arguments (nptr, endptr, base)".into());
      }
      let (nptr_base, nptr_off, _) = get_ptr_arg(args, 0, values, mem)?;
      let endptr_addr = match values.get(&args[1]) {
        Some(Value::Pointer(addr)) => *addr as i64,
        Some(Value::Int(p)) => *p,
        _ => {
          return Err("strtol: endptr argument must be a pointer".into());
        }
      };
      let base = get_int_arg(args, 2, values, 10);
      if !(2..=36).contains(&base) {
        return Err(format!("strtol: base must be in 2..=36, got {}", base).into());
      }
      let s = mem.read_c_string(nptr_base, nptr_off);
      // libc `strtol` returns 0 (and leaves `*endptr == nptr`) when no conversion
      // is performed; overflow saturates to `i64::MAX`/`i64::MIN` (LONG_MAX/LONG_MIN).
      // The base argument is honored (2–36), and the whole string must be a valid
      // number — leading or trailing whitespace is not tolerated.
      let (result, consumed) = match i128::from_str_radix(&s, base as u32) {
        Ok(v) => {
          let clamped = v.clamp(i64::MIN as i128, i64::MAX as i128) as i64;
          (Value::Int(clamped), s.len())
        }
        Err(_) => (Value::Int(0), 0),
      };
      mem.store(
        endptr_addr,
        Value::Pointer((nptr_base + nptr_off + consumed as i64) as u64),
      )?;
      Ok(Some(result))
    }

    "strtoul" => {
      if args.len() < 3 {
        return Err("strtoul requires 3 arguments (nptr, endptr, base)".into());
      }
      let (nptr_base, nptr_off, _) = get_ptr_arg(args, 0, values, mem)?;
      let endptr_addr = match values.get(&args[1]) {
        Some(Value::Pointer(addr)) => *addr as i64,
        Some(Value::Int(p)) => *p,
        _ => {
          return Err("strtoul: endptr argument must be a pointer".into());
        }
      };
      let base = get_int_arg(args, 2, values, 10);
      if !(2..=36).contains(&base) {
        return Err(format!("strtoul: base must be in 2..=36, got {}", base).into());
      }
      let s = mem.read_c_string(nptr_base, nptr_off);
      // libc `strtoul` returns 0 (and leaves `*endptr == nptr`) when no conversion
      // is performed; overflow saturates to `u64::MAX` (ULONG_MAX). The base
      // argument is honored (2–36), and the whole string must be a valid number —
      // leading or trailing whitespace is not tolerated.
      let (result, consumed) = match u128::from_str_radix(&s, base as u32) {
        Ok(v) => {
          let clamped = v.clamp(0, u64::MAX as u128) as u64;
          (Value::Uint(clamped), s.len())
        }
        Err(_) => (Value::Uint(0), 0),
      };
      mem.store(
        endptr_addr,
        Value::Pointer((nptr_base + nptr_off + consumed as i64) as u64),
      )?;
      Ok(Some(result))
    }

    // ── stdin read ──
    // TODO(AOT): When an AOT backend exists, replace this interpreter handler
    // with a real FFI call to libc getline/fgets. The interpreter reads from
    // Rust's stdin, allocates on the real heap, and populates MemoryManager
    // for the text return value. AOT would link directly against libc and let
    // the linker dead-code-eliminate the handler.
    "__lale_read_line" => {
      let mut input = String::new();
      if let Err(e) = std::io::stdin().read_line(&mut input) {
        return Err(format!("__lale_read_line: failed to read stdin: {e}").into());
      }
      let input = input.trim_end_matches(['\n', '\r']);
      let size = input.len() + 1;
      let base = ALLOC_LOG.with(|log| {
        #[allow(clippy::unwrap_used, clippy::expect_used)]
        log
          .lock()
          .expect("mutex poisoned")
          .alloc_log(size, Storage::Heap, None, None)
      });
      let base_i64 = base as i64;
      mem.regions.insert(
        base_i64,
        MemoryRegion {
          base_address: base_i64,
          size: size as i64,
          fields: HashMap::new(),
          storage: Storage::Heap,
        },
      );
      for (i, &b) in input.as_bytes().iter().enumerate() {
        unsafe {
          base.add(i).write(b);
        }
        mem.store(base_i64 + i as i64, Value::Uint(b as u64))?;
      }
      unsafe {
        base.add(input.len()).write(0u8);
      }
      Ok(Some(Value::Struct(
        "text".to_string(),
        vec![
          Value::Pointer(base as u64),
          Value::Uint(input.len() as u64),
          Value::Uint(input.chars().count() as u64),
        ],
      )))
    }

    // ── FFI text-return scan ──
    // A contracted `text` return counts code points but carries no byte length
    // (LDP-0003 §3.3.2). Return the byte length of the first `chars` code
    // points, then require a NUL terminator exactly there. `chars == 0` reads no
    // byte at all, so a null pointer is acceptable for an empty result.
    "__lale_text_scan_bytes" => {
      let (base, offset, owned) = get_ptr_arg(args, 0, values, mem)?;
      let chars = get_int_arg(args, 1, values, 0).max(0) as u64;
      let bytes = ffi_text_scan_bytes(mem, ir_module, struct_field_counts, base, offset, chars);
      if let Some(addr) = owned
        && mem.release_owned(addr)
      {
        ALLOC_LOG.with(|log| {
          #[allow(clippy::unwrap_used, clippy::expect_used)]
          log
            .lock()
            .expect("mutex poisoned")
            .dealloc_log(addr as usize as *mut u8);
        });
      }
      Ok(Some(Value::Uint(bytes)))
    }

    // ── POSIX time (clock_gettime) ──
    "clock_gettime" => {
      let clock_id = get_int_arg(args, 0, values, -1) as i32;
      let (base, off, _) = get_ptr_arg(args, 1, values, mem)?;
      let (tv_sec, tv_nsec) = read_clock(clock_id)?;
      // POSIX struct timespec layout: tv_sec (i64) at offset 0, tv_nsec (i64) at offset 8.
      mem.store(base + off, Value::Int(tv_sec))?;
      mem.store(base + off + 8, Value::Int(tv_nsec))?;
      Ok(Some(Value::Int(0))) // 0 = success
    }

    // ── Mach time (Darwin platform boundary) ──
    //
    // Permitted non-C handlers: macOS exposes no libc clock that includes
    // suspended time, so the stdlib calls the Mach API. See AGENTS.md
    // (handler constraints) and ARCHITECTURE.md §4.8.
    #[cfg(target_os = "macos")]
    "mach_continuous_time" => {
      let ticks = unsafe { mach2::mach_time::mach_continuous_time() };
      Ok(Some(Value::Uint(ticks)))
    }
    #[cfg(target_os = "macos")]
    "mach_timebase_info" => {
      let (base, off, _) = get_ptr_arg(args, 0, values, mem)?;
      let mut info = mach2::mach_time::mach_timebase_info_data_t { numer: 0, denom: 0 };
      // SAFETY: `info` is a valid, writable out-parameter of the correct size.
      let kr = unsafe { mach2::mach_time::mach_timebase_info(&mut info) };
      // struct mach_timebase_info_data_t { uint32_t numer; uint32_t denom; }
      // The C ABI packs the two 32-bit fields at offsets 0 and 4, which is how
      // struct store/load now addresses fields.
      mem.store(base + off, Value::Uint(info.numer as u64))?;
      mem.store(base + off + 4, Value::Uint(info.denom as u64))?;
      Ok(Some(Value::Int(kr as i64)))
    }
    #[cfg(not(target_os = "macos"))]
    "mach_continuous_time" => Err("mach_continuous_time is only available on Darwin".into()),
    #[cfg(not(target_os = "macos"))]
    "mach_timebase_info" => Err("mach_timebase_info is only available on Darwin".into()),

    // ── WASI time (platform boundary) ──
    //
    // WASI preview1 `clock_time_get`. Clock id 1 is CLOCK_MONOTONIC, which
    // excludes suspend and counts from this run's start (reduced conformance).
    "clock_time_get" => {
      let clock_id = get_int_arg(args, 0, values, -1) as i32;
      if clock_id != 1 {
        return Err(
          format!("unsupported WASI clock id {clock_id} (only CLOCK_MONOTONIC=1)").into(),
        );
      }
      let (base, off, _) = get_ptr_arg(args, 2, values, mem)?;
      mem.store(base + off, Value::Uint(wasi_monotonic_nanos()))?;
      Ok(Some(Value::Int(0))) // 0 = success
    }

    // ── Runtime timestamp ──
    "__lale_timestamp" => {
      let ts = system_timestamp_utc();
      let size = ts.len() + 1;
      let base = ALLOC_LOG.with(|log| {
        #[allow(clippy::unwrap_used, clippy::expect_used)]
        log
          .lock()
          .expect("mutex poisoned")
          .alloc_log(size, Storage::Heap, None, None)
      });
      let base_i64 = base as i64;
      mem.regions.insert(
        base_i64,
        MemoryRegion {
          base_address: base_i64,
          size: size as i64,
          fields: HashMap::new(),
          storage: Storage::Heap,
        },
      );
      for (i, &b) in ts.as_bytes().iter().enumerate() {
        unsafe {
          base.add(i).write(b);
        }
        mem.store(base_i64 + i as i64, Value::Uint(b as u64))?;
      }
      unsafe {
        base.add(ts.len()).write(0u8);
      }
      Ok(Some(Value::Struct(
        "text".to_string(),
        vec![
          Value::Pointer(base as u64),
          Value::Uint(ts.len() as u64),
          Value::Uint(ts.chars().count() as u64),
        ],
      )))
    }

    // ── Runtime log level ──
    "__lale_log_level" => {
      let level = log_level_from_env()?;
      Ok(Some(Value::Int(level as i64)))
    }

    // ── Fallback: look up in module (stdlib functions) ──
    _ => {
      if let Some(called_func) = ir_module.functions.iter().find(|f| f.name == name) {
        let result = execute_function_with_args(
          ir_module,
          called_func,
          args,
          values,
          mem,
          struct_field_counts,
          error_stack,
          source_file,
          source_line,
        )?;
        Ok(Some(result))
      } else {
        Err(
          format!(
            "Undefined function: '{}' not found in module or as a built-in",
            name
          )
          .into(),
        )
      }
    }
  }
}

/// Control flow result from executing a block
#[derive(Debug, Clone)]
enum ControlFlow {
  /// Continue to next block (or exit if no next block)
  Continue,
  /// Jump to a specific block
  Jump(BlockId),
  /// Return from function with optional value
  Return(Option<Value>),
}

thread_local! {
  /// Whether the interpreter emits ANSI color in runtime-error output. Set by
  /// the CLI (`--color auto|always|never`); defaults to enabled so the library
  /// behaves sensibly when used without the CLI.
  static COLOR_ENABLED: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Set whether the interpreter colors its runtime-error output. The CLI resolves
/// `--color` (and the legacy `--no-color`) to a single boolean and calls this
/// once before execution.
pub fn set_color_enabled(enabled: bool) {
  COLOR_ENABLED.with(|cell| cell.set(enabled));
}

fn color_enabled() -> bool {
  COLOR_ENABLED.with(|cell| cell.get())
}

/// Wrap a plain error line in the runtime-error presentation: red (when color
/// is enabled) plus a trailing newline.
fn colorize_error(line: &str) -> String {
  if color_enabled() {
    format!("\x1b[31m{}\x1b[0m\n", line)
  } else {
    format!("{}\n", line)
  }
}

/// Context needed to release registered cleanup values on an unwinding path.
struct UnwindCleanup<'a> {
  mem: &'a mut MemoryManager,
  ir_module: &'a Module,
  struct_field_counts: &'a HashMap<String, usize>,
}

/// Build the unwind context for a trap site that has the interpreter state.
fn unwind_cleanup<'a>(
  mem: &'a mut MemoryManager,
  ir_module: &'a Module,
  struct_field_counts: &'a HashMap<String, usize>,
) -> Option<UnwindCleanup<'a>> {
  Some(UnwindCleanup {
    mem,
    ir_module,
    struct_field_counts,
  })
}

impl UnwindCleanup<'_> {
  fn run(self) {
    let UnwindCleanup {
      mem,
      ir_module,
      struct_field_counts,
    } = self;
    run_unwind_cleanup(mem, ir_module, struct_field_counts);
  }
}

/// Release every value still registered on the failure-path cleanup stack
/// (LDP-0005 §2.2.1, criterion 49).
///
/// Registered values are released in reverse registration order. Destruction is
/// best-effort because the program is already aborting: a destructor error must
/// not mask the original failure. An in-memory descriptor (a pointer value) is
/// materialised first so the typed destructor sees its words, exactly as a
/// normal `Destroy` would.
fn run_unwind_cleanup(
  mem: &mut MemoryManager,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
) {
  let entries: Vec<CleanupEntry> = mem.cleanup_stack.drain(..).collect();
  for entry in entries.into_iter().rev() {
    let value = match (&entry.ty, &entry.value) {
      (IrType::DynamicArray { .. } | IrType::Lexicon { .. }, Value::Pointer(address)) => {
        match load_value_at(
          *address as i64,
          &entry.ty,
          mem,
          struct_field_counts,
          ir_module,
        ) {
          Ok(loaded) => loaded,
          Err(err) => ice!("run_unwind_cleanup: failed to reload cleanup entry: {err}"),
        }
      }
      _ => entry.value.clone(),
    };
    if let Err(err) =
      lexicon_destroy_value_typed(mem, ir_module, struct_field_counts, &value, &entry.ty)
    {
      // Unwinding is already fatal; report the destructor failure and keep
      // releasing the remaining entries so one bad value does not mask them.
      let _report = write_to_fd(
        2,
        format!("WARNING: failure-path cleanup failed: {err}\n").as_bytes(),
      );
    }
  }
}

/// Write an already-formatted error message through the `write` hook (fd=2),
/// print the call stack, release any registered cleanup captures, and abort.
/// Shared by `render_parts_and_abort` (IR trap instructions, with source
/// location) and `reject_non_finite` (no source location).
fn write_error_and_abort(msg: &str, cleanup: Option<UnwindCleanup<'_>>) -> ! {
  let _ = write_to_fd(2, msg.as_bytes());
  print_call_stack();
  if let Some(cleanup) = cleanup {
    cleanup.run();
  }
  // Under allocation-failure injection the abandoned heap buffers are exactly
  // what the test is about: the compiled cleanup should have released every
  // partial copy before reaching this point (LDP-0003 Z3.17). Frame slots are
  // excluded — the abandoned frames are not a program leak.
  if ALLOC_FAILURE_TESTS.with(|active| active.get()) {
    ALLOC_LOG.with(|log| {
      #[allow(clippy::unwrap_used, clippy::expect_used)]
      log.lock().expect("mutex poisoned").report_heap_leaks();
    });
  }
  std::process::abort();
}

/// Render a trap instruction's message spec into a plain, color-free string.
/// `Text` parts are emitted verbatim; `Value` parts are rendered as a decimal
/// integer by looking up the SSA operand in the current value map. The operand
/// must already be an integer (array indices and lengths are the only callers).
fn render_error_message(parts: &[RenderPart], values: &HashMap<ValueId, Value>) -> String {
  let mut out = String::new();
  for part in parts {
    match part {
      RenderPart::Text(s) => out.push_str(s),
      RenderPart::Value(id) => {
        let rendered = match values.get(id) {
          Some(Value::Int(i)) => i.to_string(),
          Some(Value::Uint(u)) => u.to_string(),
          other => {
            ice!(
              "render_error_message: value operand is not an integer: {:?}",
              other
            );
          }
        };
        out.push_str(&rendered);
      }
    }
  }
  out
}

/// Render a trap instruction's message, wrap it in the runtime-error
/// presentation (color + trailing newline), write it through the `write` hook,
/// print the call stack, and abort. The render spec itself is color-free; this
/// function owns the presentation so the `--color` flag lives entirely at the
/// output boundary.
fn render_parts_and_abort(
  parts: &[RenderPart],
  values: &HashMap<ValueId, Value>,
  cleanup: Option<UnwindCleanup<'_>>,
) -> ! {
  let error_msg = colorize_error(&render_error_message(parts, values));
  write_error_and_abort(&error_msg, cleanup);
}

/// Reject a non-finite floating-point value (`NaN` or `±Inf`).
///
/// `NaN` is IEEE 754's silent-error vector: it propagates through arithmetic and
/// makes every comparison false, silently corrupting results. `±Inf` (overflow to
/// infinity) is likewise a silent loss of precision that propagates into later
/// arithmetic. Per Lale's "no silent errors" policy, both are runtime errors that
/// abort execution — the float counterpart of the checked-integer overflow trap
/// (§5.25).
///
/// Abort when `value` is `NaN` or `±Inf`; a finite value is a no-op.
fn check_finite(value: f64, op: &str, cleanup: Option<UnwindCleanup<'_>>) {
  let message = if value.is_nan() {
    Some(format!(
      "ERROR: float {op} produced NaN — Lale treats NaN as an error"
    ))
  } else if value.is_infinite() {
    Some(format!(
      "ERROR: float {op} produced infinity — Lale treats infinity as an error"
    ))
  } else {
    None
  };
  if let Some(message) = message {
    write_error_and_abort(&colorize_error(&message), cleanup);
  }
}

/// Returns `value` unchanged when it is finite.
fn reject_non_finite(value: f64, op: &str, cleanup: Option<UnwindCleanup<'_>>) -> f64 {
  check_finite(value, op, cleanup);
  value
}

/// Returns true for compiler-managed heap-backed types (`text` and `binary`).
/// These types own their `ptr` field: they are auto-freed at scope exit,
/// deep-copied when passed by value, and tracked by the leak detector.
fn is_managed_type(name: &str) -> bool {
  matches!(name, "text" | "binary")
}

/// If the value is a text/binary struct with a heap-allocated ptr field, free that
/// heap memory and remove its MemoryRegion. Silently ignores non-managed and
/// non-heap values.
fn free_text_data(val: &Value, mm: &mut MemoryManager) {
  let ptr = match val {
    Value::Struct(name, fields) if is_managed_type(name) => match fields.first() {
      Some(Value::Pointer(base)) => Some(*base),
      _ => None,
    },
    Value::Pointer(addr) => {
      if let Value::Pointer(inner_base) = mm.load(*addr as i64) {
        Some(inner_base)
      } else {
        None
      }
    }
    _ => None,
  };
  if let Some(base) = ptr {
    // Static payloads (a global's initialiser) belong to the program, not to
    // this value, so a destructor must not release them.
    release_buffer(mm, base as i64);
  }
}

/// Release the payload a dynamic-array descriptor owns.
///
/// The descriptor's first word is its `ptr` field (LDP-0003 §4.2.4). Releasing it
/// honours provenance, so a static payload survives; the field is then cleared,
/// which makes a second destroy a no-op. A zero-product shape stores a null `ptr`
/// and no payload (§4.2.4); the memory model materialises that word as a zero
/// integer, and a moved-from value as `null`, so both mean "nothing to release".
///
/// A descriptor may also arrive as an **aggregate value**: an optional array's
/// payload is stored as the in-register `array<T>` struct, not as four separate
/// words. Its `ptr` is the first field, and clearing replaces the blob with a
/// null pointer, which a later destroy treats as nothing to release.
fn destroy_descriptor(mm: &mut MemoryManager, descriptor: i64) -> Result<(), Box<dyn Error>> {
  let payload = match mm.load(descriptor) {
    Value::Pointer(addr) => Some(addr as i64),
    Value::Int(0) | Value::Uint(0) | Value::Null => None,
    Value::Struct(name, fields) if name.contains("array<") => match fields.first() {
      Some(Value::Pointer(addr)) => Some(*addr as i64),
      Some(Value::Int(0) | Value::Uint(0) | Value::Null) | None => None,
      Some(other) => {
        return Err(
          format!(
            "Destroy: descriptor struct at {:#x} has a non-pointer first field, got {:?}",
            descriptor, other
          )
          .into(),
        );
      }
    },
    other => {
      return Err(
        format!(
          "Destroy: descriptor at {:#x} does not start with a pointer, got {:?}",
          descriptor, other
        )
        .into(),
      );
    }
  };
  if let Some(payload) = payload
    && payload != 0
  {
    release_buffer(mm, payload);
    mm.store(descriptor, Value::Pointer(0))?;
  }
  Ok(())
}

/// Release `base` when the program owns it, and deallocate a heap buffer.
/// Static payloads are never released (LDP-0003 §3.1.2). A stack-lowered
/// payload lives in a frame slot (`Storage::Stack`), which the frame cleanup
/// reclaims; destroying its descriptor must clear the pointer but leave the
/// slot alone (LDP-0003 §6.1.3).
fn release_buffer(mm: &mut MemoryManager, base: i64) {
  if matches!(
    mm.regions.get(&base).map(|region| region.storage),
    Some(Storage::Stack)
  ) {
    return;
  }
  if mm.release_owned(base) {
    ALLOC_LOG.with(|log| {
      #[allow(clippy::unwrap_used, clippy::expect_used)]
      log
        .lock()
        .expect("mutex poisoned")
        .dealloc_log(base as *mut u8);
    });
  }
}

/// Release every heap-owned buffer reachable from `val`, recursively.
///
/// This is the ownership-aware destructor: `text`/`binary` payloads are freed
/// only when provenance says the program owns them, and struct fields,
/// optional payloads, and vector elements are visited in turn. Raw pointers
/// are opaque, so they are not followed; a moved-from value (`null`) owns
/// nothing.
fn destroy_value(val: &Value, mm: &mut MemoryManager) {
  match val {
    Value::Struct(name, fields) if is_managed_type(name) => {
      if let Some(Value::Pointer(base)) = fields.first() {
        release_buffer(mm, *base as i64);
      }
    }
    // A descriptor value owns the payload its `ptr` word addresses, exactly as
    // the in-memory descriptor destructor does (LDP-0003 §3.1.2).
    Value::Struct(name, fields) if Value::is_descriptor_struct(name) => {
      if let Some(Value::Pointer(base)) = fields.first() {
        release_buffer(mm, *base as i64);
      }
    }
    // A lexicon owns two buffers and every live entry's key and value, so its
    // destruction needs the value type. `Destroy` intercepts `IrType::Lexicon`
    // before reaching this untyped walk.
    Value::Struct(name, _) if Value::is_lexicon_descriptor(name) => {
      ice!(
        "destroy_value: lexicon descriptor '{name}' needs the typed Destroy path (LDP-0005 §3.7.3)"
      );
    }
    Value::Struct(_, fields) => {
      for field in fields {
        destroy_value(field, mm);
      }
    }
    Value::Array(elements) => {
      for element in elements {
        destroy_value(element, mm);
      }
    }
    Value::Optional { is_some, value } if *is_some => {
      destroy_value(value, mm);
    }
    _ => {}
  }
}

// ── Lexicon runtime (LDP-0005 §3.7) ──────────────────────────────
//
// A lexicon descriptor is the 56-byte seven-word record of §3.7. In the
// interpreter it lives in a `MemoryRegion` (a slot or an in-register
// `Value::Struct("lexicon", ...)`), and its entry and index buffers are real
// tracked heap regions addressed by the first and fifth words. The algorithm
// mirror the reference table in `src/lexicon.rs`.

/// Read one descriptor word as an unsigned integer.
fn lexicon_word_u64(value: &Value) -> u64 {
  match value {
    Value::Uint(value) => *value,
    Value::Int(value) => *value as u64,
    Value::Pointer(value) => *value,
    Value::Bool(value) => u64::from(*value),
    Value::Null => 0,
    other => ice!(
      "lexicon descriptor word is not an integer/pointer: {:?}",
      other
    ),
  }
}

/// The seven descriptor fields (LDP-0005 §3.7).
#[derive(Debug, Clone, Copy)]
struct LexiconState {
  entries: i64,
  live: u64,
  used: u64,
  entries_capacity: u64,
  index: i64,
  index_capacity: u64,
  index_used: u64,
}

impl LexiconState {
  fn empty() -> Self {
    LexiconState {
      entries: 0,
      live: 0,
      used: 0,
      entries_capacity: 0,
      index: 0,
      index_capacity: 0,
      index_used: 0,
    }
  }

  fn from_memory(mem: &MemoryManager, address: i64) -> Self {
    LexiconState {
      entries: lexicon_word_u64(&mem.load(address)) as i64,
      live: lexicon_word_u64(&mem.load(address + 8)),
      used: lexicon_word_u64(&mem.load(address + 16)),
      entries_capacity: lexicon_word_u64(&mem.load(address + 24)),
      index: lexicon_word_u64(&mem.load(address + 32)) as i64,
      index_capacity: lexicon_word_u64(&mem.load(address + 40)),
      index_used: lexicon_word_u64(&mem.load(address + 48)),
    }
  }

  /// Read the descriptor from an in-register descriptor value. Used when a
  /// lexicon is stored as a value (a nested lexicon entry, an array element, or
  /// a by-value parameter), where the buffers are still real heap addresses.
  fn from_value(value: &Value) -> Option<Self> {
    let Value::Struct(name, fields) = value else {
      return None;
    };
    if !Value::is_lexicon_descriptor(name) || fields.len() != 7 {
      return None;
    }
    Some(LexiconState {
      entries: lexicon_word_u64(&fields[0]) as i64,
      live: lexicon_word_u64(&fields[1]),
      used: lexicon_word_u64(&fields[2]),
      entries_capacity: lexicon_word_u64(&fields[3]),
      index: lexicon_word_u64(&fields[4]) as i64,
      index_capacity: lexicon_word_u64(&fields[5]),
      index_used: lexicon_word_u64(&fields[6]),
    })
  }

  fn words(&self) -> Vec<Value> {
    vec![
      Value::Pointer(self.entries as u64),
      Value::Uint(self.live),
      Value::Uint(self.used),
      Value::Uint(self.entries_capacity),
      Value::Pointer(self.index as u64),
      Value::Uint(self.index_capacity),
      Value::Uint(self.index_used),
    ]
  }

  fn to_value(self) -> Value {
    Value::Struct("lexicon".to_string(), self.words())
  }

  fn write_to(&self, mem: &mut MemoryManager, address: i64) -> Result<(), Box<dyn Error>> {
    for (index, word) in self.words().into_iter().enumerate() {
      mem.store(address + 8 * index as i64, word)?;
    }
    Ok(())
  }
}

/// Entry-record value offset and stride for a value type (LDP-0005 §3.7).
fn lexicon_entry_geometry(ir_module: &Module, value_ty: &IrType) -> (i64, i64, usize) {
  let align = match ir_module.type_align(value_ty) {
    Some(align) if align > 0 => align as usize,
    _ => ice!("lexicon: value type '{}' has no layout alignment", value_ty),
  };
  let value_size = match ir_module.type_size(value_ty) {
    Some(size) => size as usize,
    None => ice!("lexicon: value type '{}' has no layout size", value_ty),
  };
  let value_offset = crate::lexicon::entry_value_offset(align) as i64;
  let record_size = crate::lexicon::entry_record_size(value_size, align) as i64;
  (
    value_offset,
    record_size,
    crate::lexicon::entry_alignment(align),
  )
}

fn lexicon_entry_layout(ir_module: &Module, value_ty: &IrType) -> (i64, i64) {
  let (value_offset, record_size, _) = lexicon_entry_geometry(ir_module, value_ty);
  (value_offset, record_size)
}

fn lexicon_entry_address(state: &LexiconState, record_size: i64, slot: u64) -> i64 {
  state.entries + (slot as i64) * record_size
}

fn lexicon_entry_alive(mem: &MemoryManager, address: i64) -> bool {
  lexicon_word_u64(&mem.load(address)) != 0
}

fn lexicon_entry_hash(mem: &MemoryManager, address: i64) -> u64 {
  lexicon_word_u64(&mem.load(address + 8))
}

fn lexicon_key_bytes(value: &Value, mem: &MemoryManager) -> Result<Vec<u8>, Box<dyn Error>> {
  match value {
    Value::String(text) => Ok(text.as_bytes().to_vec()),
    Value::Struct(name, fields) if name == "text" => {
      let bytes = fields.get(1).map_or(0, lexicon_word_u64) as usize;
      match fields.first() {
        Some(Value::Pointer(pointer)) => {
          let base = *pointer as i64;
          let mut out = Vec::with_capacity(bytes);
          for offset in 0..bytes {
            match mem.read_byte(base + offset as i64, 0) {
              Some(byte) => out.push(byte),
              None => {
                return Err(format!("lexicon key: unreadable key byte at offset {offset}").into());
              }
            }
          }
          Ok(out)
        }
        Some(Value::String(text)) => Ok(text.as_bytes().to_vec()),
        other => Err(format!("lexicon key text has no byte source, got {:?}", other).into()),
      }
    }
    other => Err(format!("lexicon key must be `text`, got {:?}", other).into()),
  }
}

fn lexicon_hash_bytes(bytes: &[u8]) -> Result<u64, Box<dyn Error>> {
  let secret =
    crate::lexicon::process_secret().map_err(|message| -> Box<dyn Error> { message.into() })?;
  Ok(secret.hash(bytes))
}

fn lexicon_load_key(
  mem: &MemoryManager,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
  entry_address: i64,
) -> Result<Value, Box<dyn Error>> {
  load_value_at(
    entry_address + 16,
    &IrType::struct_ref("text"),
    mem,
    struct_field_counts,
    ir_module,
  )
}

fn lexicon_index_get(mem: &MemoryManager, base: i64, slot: usize) -> u32 {
  lexicon_word_u64(&mem.load(base + (slot as i64) * 4)) as u32
}

fn lexicon_index_set(
  mem: &mut MemoryManager,
  base: i64,
  slot: usize,
  value: u32,
) -> Result<(), Box<dyn Error>> {
  mem.store(base + (slot as i64) * 4, Value::Uint(u64::from(value)))
}

#[allow(clippy::too_many_arguments)]
fn lexicon_find_slot(
  mem: &MemoryManager,
  state: &LexiconState,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
  _value_offset: i64,
  record_size: i64,
  key: &[u8],
  hash: u64,
) -> Result<Option<u64>, Box<dyn Error>> {
  if state.index != 0 && state.index_capacity > 0 {
    let capacity = state.index_capacity as usize;
    let mask = capacity - 1;
    let mut pos = (hash as usize) & mask;
    for _ in 0..=capacity {
      let pointer = lexicon_index_get(mem, state.index, pos);
      match pointer {
        0 => return Ok(None),
        u32::MAX => {}
        pointer => {
          let slot = u64::from(pointer - 1);
          let address = lexicon_entry_address(state, record_size, slot);
          if lexicon_entry_alive(mem, address) && lexicon_entry_hash(mem, address) == hash {
            let key_value = lexicon_load_key(mem, ir_module, struct_field_counts, address)?;
            if lexicon_key_bytes(&key_value, mem)? == key {
              return Ok(Some(slot));
            }
          }
        }
      }
      pos = (pos + 1) & mask;
    }
    return Ok(None);
  }

  for slot in 0..state.used {
    let address = lexicon_entry_address(state, record_size, slot);
    if lexicon_entry_alive(mem, address) && lexicon_entry_hash(mem, address) == hash {
      let key_value = lexicon_load_key(mem, ir_module, struct_field_counts, address)?;
      if lexicon_key_bytes(&key_value, mem)? == key {
        return Ok(Some(slot));
      }
    }
  }
  Ok(None)
}

#[allow(clippy::too_many_arguments)]
fn lexicon_write_entry(
  mem: &mut MemoryManager,
  ir_module: &Module,
  address: i64,
  value_offset: i64,
  value_ty: &IrType,
  alive: bool,
  hash: u64,
  key: &Value,
  value: &Value,
) -> Result<(), Box<dyn Error>> {
  mem.store(address, Value::Uint(u64::from(alive)))?;
  mem.store(address + 8, Value::Uint(hash))?;
  mem.store_value(address + 16, key, &IrType::struct_ref("text"), ir_module)?;
  mem.store_value(address + value_offset, value, value_ty, ir_module)?;
  Ok(())
}

#[allow(clippy::too_many_arguments)]
fn lexicon_copy_entry(
  mem: &mut MemoryManager,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
  value_ty: &IrType,
  value_offset: i64,
  from: i64,
  to: i64,
) -> Result<(), Box<dyn Error>> {
  let hash = lexicon_entry_hash(mem, from);
  let key = lexicon_load_key(mem, ir_module, struct_field_counts, from)?;
  let value = load_value_at(
    from + value_offset,
    value_ty,
    mem,
    struct_field_counts,
    ir_module,
  )?;
  lexicon_write_entry(
    mem,
    ir_module,
    to,
    value_offset,
    value_ty,
    true,
    hash,
    &key,
    &value,
  )
}

#[allow(clippy::too_many_arguments)]
fn lexicon_compact_entries(
  mem: &mut MemoryManager,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
  value_ty: &IrType,
  state: &mut LexiconState,
  value_offset: i64,
  record_size: i64,
) -> Result<(), Box<dyn Error>> {
  let mut write = 0u64;
  for read in 0..state.used {
    let from = lexicon_entry_address(state, record_size, read);
    if !lexicon_entry_alive(mem, from) {
      continue;
    }
    let to = lexicon_entry_address(state, record_size, write);
    if write != read {
      lexicon_copy_entry(
        mem,
        ir_module,
        struct_field_counts,
        value_ty,
        value_offset,
        from,
        to,
      )?;
    }
    write += 1;
  }
  state.used = write;
  Ok(())
}

fn lexicon_fill_index(
  mem: &mut MemoryManager,
  state: &LexiconState,
  index_base: i64,
  index_capacity: u64,
  record_size: i64,
) -> Result<(), Box<dyn Error>> {
  let capacity = index_capacity as usize;
  if capacity == 0 {
    return Ok(());
  }
  let mask = capacity - 1;
  for slot in 0..state.used {
    let address = lexicon_entry_address(state, record_size, slot);
    if !lexicon_entry_alive(mem, address) {
      continue;
    }
    let hash = lexicon_entry_hash(mem, address);
    let mut pos = (hash as usize) & mask;
    loop {
      let current = lexicon_index_get(mem, index_base, pos);
      if current == 0 || current == u32::MAX {
        let pointer = match u32::try_from(slot + 1) {
          Ok(pointer) => pointer,
          Err(_) => ice!("lexicon slot index exceeds the u32 slot encoding"),
        };
        lexicon_index_set(mem, index_base, pos, pointer)?;
        break;
      }
      pos = (pos + 1) & mask;
    }
  }
  Ok(())
}

fn lexicon_index_insert(
  mem: &mut MemoryManager,
  index_base: i64,
  index_capacity: u64,
  hash: u64,
  slot: u64,
) -> Result<bool, Box<dyn Error>> {
  let capacity = index_capacity as usize;
  if capacity == 0 {
    return Err("lexicon index insert with zero capacity".into());
  }
  let mask = capacity - 1;
  let mut pos = (hash as usize) & mask;
  let mut first_tombstone: Option<usize> = None;
  loop {
    let current = lexicon_index_get(mem, index_base, pos);
    match current {
      0 => {
        let target = match first_tombstone {
          Some(tombstone) => tombstone,
          None => pos,
        };
        let pointer = match u32::try_from(slot + 1) {
          Ok(pointer) => pointer,
          Err(_) => ice!("lexicon slot index exceeds the u32 slot encoding"),
        };
        lexicon_index_set(mem, index_base, target, pointer)?;
        return Ok(first_tombstone.is_none());
      }
      u32::MAX => {
        first_tombstone = first_tombstone.or(Some(pos));
      }
      _ => {}
    }
    pos = (pos + 1) & mask;
  }
}

fn lexicon_index_tombstone(
  mem: &mut MemoryManager,
  index_base: i64,
  index_capacity: u64,
  hash: u64,
  slot: u64,
) -> Result<(), Box<dyn Error>> {
  let capacity = index_capacity as usize;
  if capacity == 0 {
    return Ok(());
  }
  let mask = capacity - 1;
  let mut pos = (hash as usize) & mask;
  let pointer = match u32::try_from(slot + 1) {
    Ok(pointer) => pointer,
    Err(_) => ice!("lexicon slot index exceeds the u32 slot encoding"),
  };
  for _ in 0..=capacity {
    let current = lexicon_index_get(mem, index_base, pos);
    match current {
      0 => return Ok(()),
      u32::MAX => {}
      value if value == pointer => {
        lexicon_index_set(mem, index_base, pos, u32::MAX)?;
        return Ok(());
      }
      _ => {}
    }
    pos = (pos + 1) & mask;
  }
  Ok(())
}

/// The payload address and total live element count of a dynamic-array
/// descriptor value. A zero-product descriptor yields `(0, 0)`, and a
/// malformed representation returns `None`.
fn dynamic_array_descriptor_view(value: &Value, rank: u64) -> Option<(i64, u64)> {
  let Value::Struct(name, fields) = value else {
    return None;
  };
  if !Value::is_descriptor_struct(name) || fields.len() < rank as usize + 2 {
    return None;
  }
  let base = match fields.first()? {
    Value::Pointer(addr) => *addr as i64,
    Value::Int(0) | Value::Uint(0) | Value::Null => 0,
    _ => return None,
  };
  let mut count = 1u64;
  for word in fields.iter().skip(2).take(rank as usize) {
    let extent = match word {
      Value::Uint(extent) => *extent,
      Value::Int(extent) if *extent >= 0 => *extent as u64,
      _ => return None,
    };
    count = count.checked_mul(extent)?;
  }
  Some(if count == 0 { (0, 0) } else { (base, count) })
}

/// Destroy the first `copied` elements built in a partial dynamic-array copy
/// and release its new payload buffer.
fn lexicon_release_partial_dynamic(
  mem: &mut MemoryManager,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
  base: i64,
  copied: u64,
  element: &IrType,
  stride: i64,
) -> Result<(), Box<dyn Error>> {
  for index in 0..copied {
    lexicon_destroy_at_typed(
      mem,
      ir_module,
      struct_field_counts,
      base + (index as i64) * stride,
      element,
    )?;
  }
  release_buffer(mem, base);
  Ok(())
}

/// Deep-copy a value of `value_ty` for storage in a lexicon entry. Nested
/// lexicon values are copied recursively with `LexiconCopy` semantics,
/// including through structs, optionals, and fixed arrays (criterion 50);
/// anything else uses the general `deep_copy_value`.
fn lexicon_copy_value_typed(
  mem: &mut MemoryManager,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
  value: &Value,
  value_ty: &IrType,
) -> Result<Value, Box<dyn Error>> {
  match value_ty {
    IrType::Lexicon { value: inner, .. } => {
      let source = match value {
        Value::Pointer(address) => LexiconState::from_memory(mem, *address as i64),
        Value::Struct(name, _) if Value::is_lexicon_descriptor(name) => {
          LexiconState::from_value(value)
            .ok_or("lexicon: malformed descriptor value while copying")?
        }
        other => {
          return Err(
            format!("lexicon: expected a lexicon descriptor value, got {other:?}").into(),
          );
        }
      };
      lexicon_copy_from_state(mem, ir_module, struct_field_counts, source, inner)
    }
    IrType::Optional(inner) => match value {
      Value::Optional {
        is_some,
        value: payload,
      } => {
        if !*is_some {
          return Ok(Value::Optional {
            is_some: false,
            value: Box::new(Value::Int(0)),
          });
        }
        let copied = lexicon_copy_value_typed(mem, ir_module, struct_field_counts, payload, inner)?;
        Ok(Value::Optional {
          is_some: true,
          value: Box::new(copied),
        })
      }
      Value::Struct(name, fields) if fields.len() == 2 => {
        let present = matches!(fields.first(), Some(Value::Bool(true)));
        let payload = if present {
          lexicon_copy_value_typed(mem, ir_module, struct_field_counts, &fields[1], inner)?
        } else {
          Value::Int(0)
        };
        Ok(Value::Struct(
          name.clone(),
          vec![Value::Bool(present), payload],
        ))
      }
      other => deep_copy_value(other, mem),
    },
    IrType::Struct { name } if name != "text" && name != "binary" => {
      let Value::Struct(struct_name, fields) = value else {
        return deep_copy_value(value, mem);
      };
      // An enum value is represented by its active variant struct (T-044), so
      // the value's own struct definition supplies the payload field types.
      let def = ir_module
        .struct_def(struct_name)
        .filter(|def| def.fields.len() == fields.len())
        .or_else(|| {
          ir_module
            .struct_def(name)
            .filter(|def| def.fields.len() == fields.len())
        });
      let Some(def) = def else {
        return deep_copy_value(value, mem);
      };
      let mut copied = Vec::with_capacity(fields.len());
      for (field, (_, field_ty)) in fields.iter().zip(def.fields.iter()) {
        match lexicon_copy_value_typed(mem, ir_module, struct_field_counts, field, field_ty) {
          Ok(copied_field) => copied.push(copied_field),
          Err(err) => {
            for (done, (_, done_ty)) in copied.iter().zip(def.fields.iter()) {
              lexicon_destroy_value_typed(mem, ir_module, struct_field_counts, done, done_ty)?;
            }
            return Err(err);
          }
        }
      }
      Ok(Value::Struct(struct_name.clone(), copied))
    }
    IrType::Array { element, size } => {
      let Value::Array(elements) = value else {
        return deep_copy_value(value, mem);
      };
      if *size != elements.len() as u64 {
        return deep_copy_value(value, mem);
      }
      let mut copied = Vec::with_capacity(elements.len());
      for element_value in elements {
        match lexicon_copy_value_typed(mem, ir_module, struct_field_counts, element_value, element)
        {
          Ok(copied_element) => copied.push(copied_element),
          Err(err) => {
            for done in &copied {
              lexicon_destroy_value_typed(mem, ir_module, struct_field_counts, done, element)?;
            }
            return Err(err);
          }
        }
      }
      Ok(Value::Array(copied))
    }
    IrType::DynamicArray { element, rank } => {
      let Some((base, count)) = dynamic_array_descriptor_view(value, *rank) else {
        return deep_copy_value(value, mem);
      };
      let Value::Struct(name, fields) = value else {
        return deep_copy_value(value, mem);
      };
      let Some(element_size) = ir_module.type_size(element) else {
        return deep_copy_value(value, mem);
      };
      let stride = element_size as i64;
      if count == 0 || base == 0 || stride <= 0 {
        return Ok(value.clone());
      }
      let Some(bytes) = (count as usize).checked_mul(stride as usize) else {
        return Err("dynamic-array copy: payload size overflows usize".into());
      };
      let Some(new_base) = mem.alloc_checked_raw(bytes) else {
        return Err("allocation failed while copying an array".into());
      };
      for (copied, index) in (0..count).enumerate() {
        let copied = copied as u64;
        let source_address = base + (index as i64) * stride;
        let destination_address = new_base + (index as i64) * stride;
        let element_value =
          match load_value_at(source_address, element, mem, struct_field_counts, ir_module) {
            Ok(value) => value,
            Err(err) => {
              lexicon_release_partial_dynamic(
                mem,
                ir_module,
                struct_field_counts,
                new_base,
                copied,
                element,
                stride,
              )?;
              return Err(err);
            }
          };
        let copied_value = match lexicon_copy_value_typed(
          mem,
          ir_module,
          struct_field_counts,
          &element_value,
          element,
        ) {
          Ok(value) => value,
          Err(err) => {
            lexicon_release_partial_dynamic(
              mem,
              ir_module,
              struct_field_counts,
              new_base,
              copied,
              element,
              stride,
            )?;
            return Err(err);
          }
        };
        if let Err(err) = mem.store_value(destination_address, &copied_value, element, ir_module) {
          lexicon_destroy_value_typed(mem, ir_module, struct_field_counts, &copied_value, element)?;
          lexicon_release_partial_dynamic(
            mem,
            ir_module,
            struct_field_counts,
            new_base,
            copied,
            element,
            stride,
          )?;
          return Err(err);
        }
      }
      let mut new_fields = fields.clone();
      new_fields[0] = Value::Pointer(new_base as u64);
      Ok(Value::Struct(name.clone(), new_fields))
    }
    _ => deep_copy_value(value, mem),
  }
}

/// Destroy an owning value in memory according to `value_ty`, including
/// nested lexicon descriptors and composites that contain them.
fn lexicon_destroy_at_typed(
  mem: &mut MemoryManager,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
  address: i64,
  value_ty: &IrType,
) -> Result<(), Box<dyn Error>> {
  match value_ty {
    IrType::Lexicon { value: inner, .. } => {
      let state = LexiconState::from_memory(mem, address);
      lexicon_destroy_state(mem, ir_module, struct_field_counts, state, inner)?;
      LexiconState::empty().write_to(mem, address)?;
      Ok(())
    }
    IrType::Struct { name } if name != "text" && name != "binary" => {
      if let Some(def) = ir_module.struct_def(name)
        && !is_enum_type(ir_module, name)
        && !def.word_aligned
        && let Some(layout) = ir_module.struct_layout(name)
      {
        for (offset, (_, field_ty)) in layout.offsets.iter().zip(def.fields.iter()) {
          lexicon_destroy_at_typed(
            mem,
            ir_module,
            struct_field_counts,
            address + *offset as i64,
            field_ty,
          )?;
        }
        return Ok(());
      }
      let value = load_value_at(address, value_ty, mem, struct_field_counts, ir_module)?;
      lexicon_destroy_value_typed(mem, ir_module, struct_field_counts, &value, value_ty)
    }
    IrType::Optional(inner) => {
      if matches!(mem.load(address), Value::Bool(true)) {
        let payload_offset = optional_payload_offset(ir_module, inner);
        lexicon_destroy_at_typed(
          mem,
          ir_module,
          struct_field_counts,
          address + payload_offset,
          inner,
        )?;
      }
      Ok(())
    }
    IrType::Array { element, size } => {
      let Some(element_size) = ir_module.type_size(element) else {
        let value = load_value_at(address, value_ty, mem, struct_field_counts, ir_module)?;
        destroy_value(&value, mem);
        return Ok(());
      };
      for index in 0..*size {
        lexicon_destroy_at_typed(
          mem,
          ir_module,
          struct_field_counts,
          address + (index as i64) * (element_size as i64),
          element,
        )?;
      }
      Ok(())
    }
    IrType::DynamicArray { element, rank } => {
      let descriptor = load_value_at(address, value_ty, mem, struct_field_counts, ir_module)?;
      if let Some((base, count)) = dynamic_array_descriptor_view(&descriptor, *rank)
        && count > 0
        && base != 0
        && let Some(element_size) = ir_module.type_size(element)
      {
        let stride = element_size as i64;
        for index in 0..count {
          lexicon_destroy_at_typed(
            mem,
            ir_module,
            struct_field_counts,
            base + (index as i64) * stride,
            element,
          )?;
        }
      }
      destroy_value(&descriptor, mem);
      Ok(())
    }
    _ => {
      let value = load_value_at(address, value_ty, mem, struct_field_counts, ir_module)?;
      destroy_value(&value, mem);
      Ok(())
    }
  }
}

/// Destroy a value already loaded into the register representation.
fn lexicon_destroy_value_typed(
  mem: &mut MemoryManager,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
  value: &Value,
  value_ty: &IrType,
) -> Result<(), Box<dyn Error>> {
  match (value, value_ty) {
    (Value::Struct(name, _), IrType::Lexicon { value: inner, .. })
      if Value::is_lexicon_descriptor(name) =>
    {
      let Some(state) = LexiconState::from_value(value) else {
        return Ok(());
      };
      lexicon_destroy_state(mem, ir_module, struct_field_counts, state, inner)
    }
    (Value::Struct(struct_name, fields), IrType::Struct { name: ty_name })
      if ty_name != "text" && ty_name != "binary" =>
    {
      // The value's own struct name is the layout authority: an enum value is
      // represented by its active variant struct (T-044), whose fields carry
      // the real payload types.
      let def = ir_module
        .struct_def(struct_name)
        .filter(|def| def.fields.len() == fields.len())
        .or_else(|| {
          ir_module
            .struct_def(ty_name)
            .filter(|def| def.fields.len() == fields.len())
        });
      if let Some(def) = def {
        for (field, (_, field_ty)) in fields.iter().zip(def.fields.iter()) {
          lexicon_destroy_value_typed(mem, ir_module, struct_field_counts, field, field_ty)?;
        }
        return Ok(());
      }
      destroy_value(value, mem);
      Ok(())
    }
    (
      Value::Optional {
        is_some,
        value: payload,
      },
      IrType::Optional(inner),
    ) => {
      if *is_some {
        lexicon_destroy_value_typed(mem, ir_module, struct_field_counts, payload, inner)?;
      }
      Ok(())
    }
    (Value::Struct(_, fields), IrType::Optional(inner)) if fields.len() == 2 => {
      if matches!(fields.first(), Some(Value::Bool(true))) {
        lexicon_destroy_value_typed(mem, ir_module, struct_field_counts, &fields[1], inner)?;
      }
      Ok(())
    }
    (Value::Array(elements), IrType::Array { element, .. }) => {
      for element_value in elements {
        lexicon_destroy_value_typed(mem, ir_module, struct_field_counts, element_value, element)?;
      }
      Ok(())
    }
    (Value::Struct(name, _), IrType::DynamicArray { element, rank })
      if Value::is_descriptor_struct(name) =>
    {
      if let Some((base, count)) = dynamic_array_descriptor_view(value, *rank)
        && count > 0
        && base != 0
        && let Some(element_size) = ir_module.type_size(element)
      {
        let stride = element_size as i64;
        for index in 0..count {
          lexicon_destroy_at_typed(
            mem,
            ir_module,
            struct_field_counts,
            base + (index as i64) * stride,
            element,
          )?;
        }
      }
      destroy_value(value, mem);
      Ok(())
    }
    _ => {
      destroy_value(value, mem);
      Ok(())
    }
  }
}

/// True when a lexicon copy error is an allocation failure, which LDP-0005 §2.2
/// turns into an ordinary insertion failure. Other errors (malformed
/// descriptors, size overflows, capacity violations, load/store faults) are
/// real failures and must propagate instead of masquerading as `Ok(false)`.
fn is_allocation_failure(err: &(dyn Error + 'static)) -> bool {
  matches!(
    err.downcast_ref::<crate::lexicon::LexiconError>(),
    Some(crate::lexicon::LexiconError::AllocationFailed)
  ) || err.to_string().starts_with("allocation failed")
}

/// Insert or overwrite `key` with `value` on the lexicon descriptor at
/// `descriptor_address`. Returns `false` when an allocation fails (the
/// descriptor and buffers are left observably intact; LDP-0005 §3.7.2).
#[allow(clippy::too_many_arguments)]
fn lexicon_insert_or_assign(
  mem: &mut MemoryManager,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
  descriptor_address: i64,
  value_ty: &IrType,
  key_bytes: &[u8],
  key_value: &Value,
  value: &Value,
) -> Result<bool, Box<dyn Error>> {
  let mut state = LexiconState::from_memory(mem, descriptor_address);
  let hash = lexicon_hash_bytes(key_bytes)?;
  let (value_offset, record_size, buffer_alignment) = lexicon_entry_geometry(ir_module, value_ty);

  // Overwrite: copy the new value first, then replace the stored value in
  // place. Key, hash, slot position, and the index stay unchanged.
  if let Some(slot) = lexicon_find_slot(
    mem,
    &state,
    ir_module,
    struct_field_counts,
    value_offset,
    record_size,
    key_bytes,
    hash,
  )? {
    let address = lexicon_entry_address(&state, record_size, slot);
    let value_copy =
      match lexicon_copy_value_typed(mem, ir_module, struct_field_counts, value, value_ty) {
        Ok(copied) => copied,
        // A failed allocation is an ordinary insertion failure: the stored value
        // (and every key) is unchanged (LDP-0005 §2.2, criterion 21). Other
        // copy errors are real faults and must not look like insertion failure.
        Err(err) if is_allocation_failure(err.as_ref()) => return Ok(false),
        Err(err) => return Err(err),
      };
    lexicon_destroy_at_typed(
      mem,
      ir_module,
      struct_field_counts,
      address + value_offset,
      value_ty,
    )?;
    mem.store_value(address + value_offset, &value_copy, value_ty, ir_module)?;
    return Ok(true);
  }

  // Insertion: plan the layout, perform every allocation, then commit.
  let live = state.live;
  let used = state.used;
  let full = used == state.entries_capacity;
  let has_dead = live < used;
  let compact_before_append = full && has_dead;
  let grow_buffer = full && !has_dead;
  let post_live = live + 1;
  if post_live > crate::lexicon::MAX_ENTRIES {
    return Ok(false);
  }
  let new_entries_capacity = if grow_buffer {
    // `planned_entries_capacity` only returns `LexiconError::AllocationFailed`
    // (the capacity bound is an ordinary insertion failure, LDP-0005 §3.7.2).
    match crate::lexicon::planned_entries_capacity(state.entries_capacity) {
      Ok(capacity) => capacity,
      Err(_) => return Ok(false),
    }
  } else {
    state.entries_capacity
  };
  let index_needed = post_live > crate::lexicon::SMALL_LIMIT;
  let existing_index_capacity = state.index_capacity;
  let rebuild_index = index_needed
    && (state.index == 0
      || compact_before_append
      || state.index_used + 1 > existing_index_capacity / 2);
  let new_index_capacity = if rebuild_index {
    let requested = crate::lexicon::next_pow2(post_live.saturating_mul(2));
    let capacity = requested.max(existing_index_capacity);
    if capacity > usize::MAX as u64 {
      return Ok(false);
    }
    capacity
  } else {
    0
  };

  // Prepare owned copies before touching the table. A copy that cannot be
  // allocated is an ordinary insertion failure: release what was prepared and
  // leave the table as it was (LDP-0005 §2.2, criterion 21).
  let key_copy = match deep_copy_value(key_value, mem) {
    Ok(copied) => copied,
    Err(err) if is_allocation_failure(err.as_ref()) => return Ok(false),
    Err(err) => return Err(err),
  };
  let value_copy =
    match lexicon_copy_value_typed(mem, ir_module, struct_field_counts, value, value_ty) {
      Ok(copied) => copied,
      Err(err) if is_allocation_failure(err.as_ref()) => {
        destroy_value(&key_copy, mem);
        return Ok(false);
      }
      Err(err) => {
        destroy_value(&key_copy, mem);
        return Err(err);
      }
    };
  let prepared_failed = |mem: &mut MemoryManager,
                         key_copy: &Value,
                         value_copy: &Value,
                         new_entries_base: Option<i64>| {
    destroy_value(value_copy, mem);
    destroy_value(key_copy, mem);
    if let Some(base) = new_entries_base {
      release_buffer(mem, base);
    }
  };

  let mut new_entries_base: Option<i64> = None;
  if grow_buffer {
    let bytes = match (new_entries_capacity as usize).checked_mul(record_size as usize) {
      Some(bytes) => bytes,
      None => {
        prepared_failed(mem, &key_copy, &value_copy, None);
        return Ok(false);
      }
    };
    match mem.alloc_checked_raw_aligned(bytes, buffer_alignment) {
      Some(base) => new_entries_base = Some(base),
      None => {
        prepared_failed(mem, &key_copy, &value_copy, None);
        return Ok(false);
      }
    }
  }

  let mut new_index_base: Option<i64> = None;
  if rebuild_index {
    let bytes = match (new_index_capacity as usize).checked_mul(4) {
      Some(bytes) => bytes,
      None => {
        prepared_failed(mem, &key_copy, &value_copy, new_entries_base);
        return Ok(false);
      }
    };
    match mem.alloc_checked_raw(bytes) {
      Some(base) => new_index_base = Some(base),
      None => {
        prepared_failed(mem, &key_copy, &value_copy, new_entries_base);
        return Ok(false);
      }
    }
  }

  let old_entries = state.entries;
  let old_index = state.index;
  if compact_before_append {
    lexicon_compact_entries(
      mem,
      ir_module,
      struct_field_counts,
      value_ty,
      &mut state,
      value_offset,
      record_size,
    )?;
  }
  if let Some(new_base) = new_entries_base {
    for slot in 0..state.used {
      let from = lexicon_entry_address(&state, record_size, slot);
      let to = new_base + (slot as i64) * record_size;
      if lexicon_entry_alive(mem, from) {
        lexicon_copy_entry(
          mem,
          ir_module,
          struct_field_counts,
          value_ty,
          value_offset,
          from,
          to,
        )?;
      }
    }
    state.entries = new_base;
    state.entries_capacity = new_entries_capacity;
  }

  let new_slot = state.used;
  let new_entry_address = lexicon_entry_address(&state, record_size, new_slot);
  lexicon_write_entry(
    mem,
    ir_module,
    new_entry_address,
    value_offset,
    value_ty,
    true,
    hash,
    &key_copy,
    &value_copy,
  )?;
  state.used += 1;
  state.live += 1;

  if index_needed {
    if let Some(new_base) = new_index_base {
      state.index = new_base;
      state.index_capacity = new_index_capacity;
      state.index_used = state.live;
      lexicon_fill_index(mem, &state, new_base, new_index_capacity, record_size)?;
    } else {
      let used_empty =
        lexicon_index_insert(mem, state.index, state.index_capacity, hash, new_slot)?;
      if used_empty {
        state.index_used += 1;
      }
    }
  } else {
    state.index_used = 0;
  }

  state.write_to(mem, descriptor_address)?;

  // Free obsolete buffers only after the descriptor has been committed.
  if let Some(new_base) = new_entries_base
    && old_entries != 0
    && old_entries != new_base
  {
    release_buffer(mem, old_entries);
  }
  if rebuild_index
    && let Some(new_base) = new_index_base
    && old_index != 0
    && old_index != new_base
  {
    release_buffer(mem, old_index);
  }
  Ok(true)
}

/// Remove `key` from the lexicon descriptor at `descriptor_address`. Returns
/// `false` for a missing key without mutating the lexicon.
#[allow(clippy::too_many_arguments)]
fn lexicon_remove_entry(
  mem: &mut MemoryManager,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
  descriptor_address: i64,
  value_ty: &IrType,
  key_bytes: &[u8],
) -> Result<bool, Box<dyn Error>> {
  let mut state = LexiconState::from_memory(mem, descriptor_address);
  let hash = lexicon_hash_bytes(key_bytes)?;
  let (value_offset, record_size) = lexicon_entry_layout(ir_module, value_ty);
  let Some(slot) = lexicon_find_slot(
    mem,
    &state,
    ir_module,
    struct_field_counts,
    value_offset,
    record_size,
    key_bytes,
    hash,
  )?
  else {
    return Ok(false);
  };

  let address = lexicon_entry_address(&state, record_size, slot);
  let key_value = lexicon_load_key(mem, ir_module, struct_field_counts, address)?;
  destroy_value(&key_value, mem);
  lexicon_destroy_at_typed(
    mem,
    ir_module,
    struct_field_counts,
    address + value_offset,
    value_ty,
  )?;
  mem.store(address, Value::Uint(0))?;
  if state.index != 0 {
    lexicon_index_tombstone(mem, state.index, state.index_capacity, hash, slot)?;
  }
  state.live -= 1;

  if state.live == 0 {
    if state.entries != 0 {
      release_buffer(mem, state.entries);
    }
    if state.index != 0 {
      release_buffer(mem, state.index);
    }
    state = LexiconState::empty();
    state.write_to(mem, descriptor_address)?;
    return Ok(true);
  }
  if state.live <= crate::lexicon::SMALL_LIMIT {
    lexicon_compact_entries(
      mem,
      ir_module,
      struct_field_counts,
      value_ty,
      &mut state,
      value_offset,
      record_size,
    )?;
    if state.index != 0 {
      release_buffer(mem, state.index);
      state.index = 0;
    }
    state.index_capacity = 0;
    state.index_used = 0;
  } else if state.used > 2 * state.live + crate::lexicon::SMALL_LIMIT {
    lexicon_compact_entries(
      mem,
      ir_module,
      struct_field_counts,
      value_ty,
      &mut state,
      value_offset,
      record_size,
    )?;
    if state.index == 0 {
      ice!("lexicon with live > SMALL_LIMIT has no index during removal compaction");
    }
    let capacity = state.index_capacity as usize;
    for pos in 0..capacity {
      lexicon_index_set(mem, state.index, pos, 0)?;
    }
    state.index_used = state.live;
    lexicon_fill_index(mem, &state, state.index, state.index_capacity, record_size)?;
  }

  state.write_to(mem, descriptor_address)?;
  Ok(true)
}

/// Destroy a lexicon descriptor: destruct every live entry, free both buffers,
/// and leave the empty descriptor (LDP-0005 §3.7.3).
fn lexicon_destroy(
  mem: &mut MemoryManager,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
  descriptor_address: i64,
  value_ty: &IrType,
) -> Result<(), Box<dyn Error>> {
  let state = LexiconState::from_memory(mem, descriptor_address);
  lexicon_destroy_state(mem, ir_module, struct_field_counts, state, value_ty)?;
  LexiconState::empty().write_to(mem, descriptor_address)?;
  Ok(())
}

/// Destruct every live entry and both buffers of a descriptor state. The
/// descriptor itself is not rewritten (used by nested descriptor values).
fn lexicon_destroy_state(
  mem: &mut MemoryManager,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
  state: LexiconState,
  value_ty: &IrType,
) -> Result<(), Box<dyn Error>> {
  let (value_offset, record_size) = lexicon_entry_layout(ir_module, value_ty);
  for slot in 0..state.used {
    let address = lexicon_entry_address(&state, record_size, slot);
    if !lexicon_entry_alive(mem, address) {
      continue;
    }
    let key = lexicon_load_key(mem, ir_module, struct_field_counts, address)?;
    destroy_value(&key, mem);
    lexicon_destroy_at_typed(
      mem,
      ir_module,
      struct_field_counts,
      address + value_offset,
      value_ty,
    )?;
  }
  if state.entries != 0 {
    release_buffer(mem, state.entries);
  }
  if state.index != 0 {
    release_buffer(mem, state.index);
  }
  Ok(())
}

/// Release the entries written so far in a partially built lexicon copy and
/// the entry buffer itself, so a failed allocation leaves no key, value, or
/// buffer behind.
#[allow(clippy::too_many_arguments)]
fn lexicon_release_partial(
  mem: &mut MemoryManager,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
  entries_base: i64,
  slots_written: u64,
  value_offset: i64,
  record_size: i64,
  value_ty: &IrType,
) -> Result<(), Box<dyn Error>> {
  for slot in 0..slots_written {
    let address = entries_base + (slot as i64) * record_size;
    if let Ok(key) = lexicon_load_key(mem, ir_module, struct_field_counts, address) {
      destroy_value(&key, mem);
    }
    lexicon_destroy_at_typed(
      mem,
      ir_module,
      struct_field_counts,
      address + value_offset,
      value_ty,
    )?;
  }
  release_buffer(mem, entries_base);
  Ok(())
}

/// Deep-copy a lexicon descriptor with fresh buffers (LDP-0005 §3.7.3).
fn lexicon_copy_descriptor(
  mem: &mut MemoryManager,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
  source_address: i64,
  value_ty: &IrType,
) -> Result<Value, Box<dyn Error>> {
  let source = LexiconState::from_memory(mem, source_address);
  lexicon_copy_from_state(mem, ir_module, struct_field_counts, source, value_ty)
}

/// Deep-copy a lexicon from an already-read descriptor state. The buffers the
/// state addresses are the copy source.
fn lexicon_copy_from_state(
  mem: &mut MemoryManager,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
  source: LexiconState,
  value_ty: &IrType,
) -> Result<Value, Box<dyn Error>> {
  if source.live == 0 {
    return Ok(LexiconState::empty().to_value());
  }
  let (value_offset, record_size, buffer_alignment) = lexicon_entry_geometry(ir_module, value_ty);
  let entries_capacity = source.live.max(crate::lexicon::SMALL_LIMIT);
  if entries_capacity > crate::lexicon::MAX_ENTRIES {
    return Err("lexicon copy exceeds the entry capacity bound".into());
  }
  let entries_bytes = match (entries_capacity as usize).checked_mul(record_size as usize) {
    Some(bytes) => bytes,
    None => return Err("lexicon copy entry buffer size overflow".into()),
  };
  let entries_base = match mem.alloc_checked_raw_aligned(entries_bytes, buffer_alignment) {
    Some(base) => base,
    None => return Err("allocation failed while copying a lexicon".into()),
  };
  let mut copy = LexiconState {
    entries: entries_base,
    live: source.live,
    used: 0,
    entries_capacity,
    index: 0,
    index_capacity: 0,
    index_used: 0,
  };
  let mut destination_slot = 0u64;
  for slot in 0..source.used {
    let source_address = lexicon_entry_address(&source, record_size, slot);
    if !lexicon_entry_alive(mem, source_address) {
      continue;
    }
    let key = match lexicon_load_key(mem, ir_module, struct_field_counts, source_address) {
      Ok(key) => key,
      Err(err) => {
        lexicon_release_partial(
          mem,
          ir_module,
          struct_field_counts,
          entries_base,
          destination_slot,
          value_offset,
          record_size,
          value_ty,
        )?;
        return Err(err);
      }
    };
    let key_copy = match deep_copy_value(&key, mem) {
      Ok(copied) => copied,
      Err(err) => {
        lexicon_release_partial(
          mem,
          ir_module,
          struct_field_counts,
          entries_base,
          destination_slot,
          value_offset,
          record_size,
          value_ty,
        )?;
        return Err(err);
      }
    };
    let value_copy = {
      let value = match load_value_at(
        source_address + value_offset,
        value_ty,
        mem,
        struct_field_counts,
        ir_module,
      ) {
        Ok(value) => value,
        Err(err) => {
          destroy_value(&key_copy, mem);
          lexicon_release_partial(
            mem,
            ir_module,
            struct_field_counts,
            entries_base,
            destination_slot,
            value_offset,
            record_size,
            value_ty,
          )?;
          return Err(err);
        }
      };
      match lexicon_copy_value_typed(mem, ir_module, struct_field_counts, &value, value_ty) {
        Ok(copied) => copied,
        Err(err) => {
          destroy_value(&key_copy, mem);
          lexicon_release_partial(
            mem,
            ir_module,
            struct_field_counts,
            entries_base,
            destination_slot,
            value_offset,
            record_size,
            value_ty,
          )?;
          return Err(err);
        }
      }
    };
    let hash = lexicon_entry_hash(mem, source_address);
    let destination = lexicon_entry_address(&copy, record_size, destination_slot);
    if let Err(err) = lexicon_write_entry(
      mem,
      ir_module,
      destination,
      value_offset,
      value_ty,
      true,
      hash,
      &key_copy,
      &value_copy,
    ) {
      destroy_value(&value_copy, mem);
      destroy_value(&key_copy, mem);
      lexicon_release_partial(
        mem,
        ir_module,
        struct_field_counts,
        entries_base,
        destination_slot,
        value_offset,
        record_size,
        value_ty,
      )?;
      return Err(err);
    }
    destination_slot += 1;
  }
  copy.used = destination_slot;

  if copy.live > crate::lexicon::SMALL_LIMIT {
    let index_capacity = crate::lexicon::next_pow2(copy.live.saturating_mul(2));
    let index_bytes = match (index_capacity as usize).checked_mul(4) {
      Some(bytes) => bytes,
      None => {
        lexicon_release_partial(
          mem,
          ir_module,
          struct_field_counts,
          entries_base,
          destination_slot,
          value_offset,
          record_size,
          value_ty,
        )?;
        return Err("lexicon copy index buffer size overflow".into());
      }
    };
    let index_base = match mem.alloc_checked_raw(index_bytes) {
      Some(base) => base,
      None => {
        lexicon_release_partial(
          mem,
          ir_module,
          struct_field_counts,
          entries_base,
          destination_slot,
          value_offset,
          record_size,
          value_ty,
        )?;
        return Err("allocation failed while copying a lexicon index".into());
      }
    };
    copy.index = index_base;
    copy.index_capacity = index_capacity;
    copy.index_used = copy.live;
    if let Err(err) = lexicon_fill_index(mem, &copy, index_base, index_capacity, record_size) {
      release_buffer(mem, index_base);
      lexicon_release_partial(
        mem,
        ir_module,
        struct_field_counts,
        entries_base,
        destination_slot,
        value_offset,
        record_size,
        value_ty,
      )?;
      return Err(err);
    }
  }
  Ok(copy.to_value())
}

fn lexicon_text_bytes_opt(
  value: &Value,
  mem: &MemoryManager,
) -> Result<Option<Vec<u8>>, Box<dyn Error>> {
  match value {
    Value::String(text) => Ok(Some(text.as_bytes().to_vec())),
    Value::Struct(name, _) if name == "text" => Ok(Some(lexicon_key_bytes(value, mem)?)),
    _ => Ok(None),
  }
}

/// Deep content equality for two loaded values (insertion-order-independence is
/// handled by the caller).
fn lexicon_values_equal(
  left: &Value,
  right: &Value,
  mem: &MemoryManager,
) -> Result<bool, Box<dyn Error>> {
  if let (Some(left_bytes), Some(right_bytes)) = (
    lexicon_text_bytes_opt(left, mem)?,
    lexicon_text_bytes_opt(right, mem)?,
  ) {
    return Ok(left_bytes == right_bytes);
  }
  match (left, right) {
    (Value::Int(a), Value::Int(b)) => Ok(a == b),
    (Value::Uint(a), Value::Uint(b)) => Ok(a == b),
    (Value::Int(a), Value::Uint(b)) => Ok(*a >= 0 && *a as u64 == *b),
    (Value::Uint(a), Value::Int(b)) => Ok(*b >= 0 && *a == *b as u64),
    (Value::Float(a), Value::Float(b)) => Ok(a == b),
    (Value::Bool(a), Value::Bool(b)) => Ok(a == b),
    (Value::Pointer(a), Value::Pointer(b)) => Ok(a == b),
    (Value::Null, Value::Null) => Ok(true),
    (Value::Struct(a_name, a_fields), Value::Struct(b_name, b_fields)) => {
      if a_name != b_name || a_fields.len() != b_fields.len() {
        return Ok(false);
      }
      for (a, b) in a_fields.iter().zip(b_fields) {
        if !lexicon_values_equal(a, b, mem)? {
          return Ok(false);
        }
      }
      Ok(true)
    }
    (Value::Array(a), Value::Array(b)) => {
      if a.len() != b.len() {
        return Ok(false);
      }
      for (a, b) in a.iter().zip(b) {
        if !lexicon_values_equal(a, b, mem)? {
          return Ok(false);
        }
      }
      Ok(true)
    }
    (
      Value::Optional {
        is_some: a_some,
        value: a_value,
      },
      Value::Optional {
        is_some: b_some,
        value: b_value,
      },
    ) => {
      if a_some != b_some {
        return Ok(false);
      }
      if !*a_some {
        return Ok(true);
      }
      lexicon_values_equal(a_value, b_value, mem)
    }
    _ => Ok(false),
  }
}

fn lexicon_content_equal(
  mem: &MemoryManager,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
  left_address: i64,
  right_address: i64,
  value_ty: &IrType,
) -> Result<bool, Box<dyn Error>> {
  let left = LexiconState::from_memory(mem, left_address);
  let right = LexiconState::from_memory(mem, right_address);
  lexicon_content_equal_states(mem, ir_module, struct_field_counts, left, right, value_ty)
}

fn lexicon_content_equal_states(
  mem: &MemoryManager,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
  left: LexiconState,
  right: LexiconState,
  value_ty: &IrType,
) -> Result<bool, Box<dyn Error>> {
  if left.live != right.live {
    return Ok(false);
  }
  let (value_offset, record_size) = lexicon_entry_layout(ir_module, value_ty);
  for slot in 0..left.used {
    let left_entry = lexicon_entry_address(&left, record_size, slot);
    if !lexicon_entry_alive(mem, left_entry) {
      continue;
    }
    let key_value = lexicon_load_key(mem, ir_module, struct_field_counts, left_entry)?;
    let key_bytes = lexicon_key_bytes(&key_value, mem)?;
    let hash = lexicon_hash_bytes(&key_bytes)?;
    let Some(right_slot) = lexicon_find_slot(
      mem,
      &right,
      ir_module,
      struct_field_counts,
      value_offset,
      record_size,
      &key_bytes,
      hash,
    )?
    else {
      return Ok(false);
    };
    let right_entry = lexicon_entry_address(&right, record_size, right_slot);
    if !lexicon_values_equal_at(
      mem,
      ir_module,
      struct_field_counts,
      left_entry + value_offset,
      right_entry + value_offset,
      value_ty,
    )? {
      return Ok(false);
    }
  }
  Ok(true)
}

/// Compare two stored values according to `value_ty`, recursing through nested
/// lexicons and composites that contain them (criterion 50).
fn lexicon_values_equal_at(
  mem: &MemoryManager,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
  left_address: i64,
  right_address: i64,
  value_ty: &IrType,
) -> Result<bool, Box<dyn Error>> {
  match value_ty {
    IrType::Lexicon { value: inner, .. } => {
      let left = LexiconState::from_memory(mem, left_address);
      let right = LexiconState::from_memory(mem, right_address);
      lexicon_content_equal_states(mem, ir_module, struct_field_counts, left, right, inner)
    }
    IrType::Struct { name } if name != "text" && name != "binary" => {
      if let Some(def) = ir_module.struct_def(name)
        && !def.word_aligned
        && let Some(layout) = ir_module.struct_layout(name)
      {
        for (offset, (_, field_ty)) in layout.offsets.iter().zip(def.fields.iter()) {
          if !lexicon_values_equal_at(
            mem,
            ir_module,
            struct_field_counts,
            left_address + *offset as i64,
            right_address + *offset as i64,
            field_ty,
          )? {
            return Ok(false);
          }
        }
        return Ok(true);
      }
      let left = load_value_at(left_address, value_ty, mem, struct_field_counts, ir_module)?;
      let right = load_value_at(right_address, value_ty, mem, struct_field_counts, ir_module)?;
      lexicon_values_equal(&left, &right, mem)
    }
    IrType::Optional(inner) => {
      let left_present = matches!(mem.load(left_address), Value::Bool(true));
      let right_present = matches!(mem.load(right_address), Value::Bool(true));
      if left_present != right_present {
        return Ok(false);
      }
      if !left_present {
        return Ok(true);
      }
      let offset = optional_payload_offset(ir_module, inner);
      lexicon_values_equal_at(
        mem,
        ir_module,
        struct_field_counts,
        left_address + offset,
        right_address + offset,
        inner,
      )
    }
    IrType::Array { element, size } => {
      if let Some(element_size) = ir_module.type_size(element) {
        let stride = element_size as i64;
        if stride > 0 {
          for index in 0..*size {
            if !lexicon_values_equal_at(
              mem,
              ir_module,
              struct_field_counts,
              left_address + (index as i64) * stride,
              right_address + (index as i64) * stride,
              element,
            )? {
              return Ok(false);
            }
          }
          return Ok(true);
        }
      }
      let left = load_value_at(left_address, value_ty, mem, struct_field_counts, ir_module)?;
      let right = load_value_at(right_address, value_ty, mem, struct_field_counts, ir_module)?;
      lexicon_values_equal(&left, &right, mem)
    }
    IrType::DynamicArray { element, rank } => {
      let left = load_value_at(left_address, value_ty, mem, struct_field_counts, ir_module)?;
      let right = load_value_at(right_address, value_ty, mem, struct_field_counts, ir_module)?;
      let (Some((left_base, left_count)), Some((right_base, right_count))) = (
        dynamic_array_descriptor_view(&left, *rank),
        dynamic_array_descriptor_view(&right, *rank),
      ) else {
        return lexicon_values_equal(&left, &right, mem);
      };
      if left_count != right_count {
        return Ok(false);
      }
      if left_count == 0 {
        return Ok(true);
      }
      let Some(element_size) = ir_module.type_size(element) else {
        return lexicon_values_equal(&left, &right, mem);
      };
      let stride = element_size as i64;
      if left_base == 0 || right_base == 0 || stride <= 0 {
        return Ok(false);
      }
      for index in 0..left_count {
        if !lexicon_values_equal_at(
          mem,
          ir_module,
          struct_field_counts,
          left_base + (index as i64) * stride,
          right_base + (index as i64) * stride,
          element,
        )? {
          return Ok(false);
        }
      }
      Ok(true)
    }
    _ => {
      let left = load_value_at(left_address, value_ty, mem, struct_field_counts, ir_module)?;
      let right = load_value_at(right_address, value_ty, mem, struct_field_counts, ir_module)?;
      lexicon_values_equal(&left, &right, mem)
    }
  }
}

fn lexicon_operand_pointer(
  values: &HashMap<ValueId, Value>,
  operand: ValueId,
  op: &str,
) -> Result<i64, Box<dyn Error>> {
  match values.get(&operand) {
    Some(Value::Pointer(address)) => Ok(*address as i64),
    Some(Value::Int(address)) => Ok(*address),
    other => Err(
      format!(
        "{op}: lexicon descriptor operand is not a pointer, got {:?}",
        other
      )
      .into(),
    ),
  }
}

/// Mutable test-runner state shared across IR instructions via a thread-local.
/// The interpreter is single-threaded per execution, so a thread-local is safe.
#[derive(Default)]
struct TestState {
  current_suite: Option<String>,
  current_case: Option<String>,
  current_case_failed: bool,
  any_failed: bool,
  /// Set when at least one TestBegin executed. Used to gate the
  /// "heap leak forces non-zero exit" rule to test mode only.
  ran_any_test: bool,
}

thread_local! {
  static TEST_STATE: std::cell::RefCell<TestState> =
    const { std::cell::RefCell::new(TestState {
      current_suite: None,
      current_case: None,
      current_case_failed: false,
      any_failed: false,
      ran_any_test: false,
    }) };
}

thread_local! {
  /// `--dump-pivots`: print the full Gaussian-elimination trace (LDP-0003
  /// P1.12). A test facility, not part of the language contract, so the value
  /// is process-wide rather than carried on the interpreter.
  static DUMP_PIVOTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Enable the `--dump-pivots` elimination trace for this process (LDP-0003
/// P1.12).
///
pub fn set_dump_pivots(enabled: bool) {
  DUMP_PIVOTS.with(|flag| flag.set(enabled));
}

/// Whether the elimination trace is enabled.
fn dump_pivots_enabled() -> bool {
  DUMP_PIVOTS.with(std::cell::Cell::get)
}

/// Test facility: make the `index`-th heap allocation fail (1-based).
///
/// Counts both the compiled allocations (`__lale_malloc_u64`) and the copies the
/// interpreter performs itself, so a deep copy is testable at every buffer it
/// builds (LDP-0003 Z3.17).
///
/// Failing once is enough — the failure aborts the program — so the cap disarms
/// itself when it fires. It also makes a failing run report the heap buffers it
/// left behind, because the ordinary leak report only runs on success.
pub fn arm_alloc_failure(index: u64) {
  ALLOC_FAILURE_TESTS.with(|active| active.set(true));
  ALLOC_FAILURES_LEFT.with(|left| left.set(index.checked_sub(1)));
}

/// Consume one heap-allocation permit for `--alloc-fail-at`.
///
/// Returns `true` when the cap is armed and exhausted, meaning the allocation
/// about to be made must fail. Shared by `__lale_malloc_u64` and the
/// interpreter's own **copy** allocations (a deep copy of `text`, `binary`, or
/// an array payload), so the cap counts every heap allocation a real allocator
/// would perform (LDP-0003 Z3.17). A literal's bytes and a `concat` result are
/// not copies and stay outside the cap.
fn allocation_capped() -> bool {
  ALLOC_FAILURES_LEFT.with(|left| match left.get() {
    None => false,
    Some(0) => {
      left.set(None);
      true
    }
    Some(remaining) => {
      left.set(Some(remaining - 1));
      false
    }
  })
}

/// Execute an Lale IR module by interpreting it
pub fn execute_module(ir_module: &Module, is_debug: bool) -> Result<i32, Box<dyn Error>> {
  // Reset test state for this execution.
  TEST_STATE.with(|ts| {
    *ts.borrow_mut() = TestState {
      current_suite: None,
      current_case: None,
      current_case_failed: false,
      any_failed: false,
      ran_any_test: false,
    };
  });

  // Validate the log-level environment variable once at startup, but only when
  // the default `__lale_log_level` extern is in play (stdlib mode). In
  // no-stdlib/embedded mode the user supplies their own hook, so the env var
  // does not apply. An invalid value aborts before any program code runs.
  if ir_module.has_extern_func("__lale_log_level") {
    log_level_from_env()?;
  }

  // Find main function
  let main_fn = ir_module
    .functions
    .iter()
    .find(|f| f.name == "main")
    .ok_or("No main function found in module")?;

  // Execute main function
  let result = execute_function(ir_module, main_fn);
  if result.is_err() {
    print_call_stack();
    // Under allocation-failure injection an interpreted copy can be the failing
    // allocation; report the heap residual the same way the compiled check does,
    // so both paths are measured alike (LDP-0003 Z3.17).
    if ALLOC_FAILURE_TESTS.with(|active| active.get()) {
      ALLOC_LOG.with(|log| {
        #[allow(clippy::unwrap_used, clippy::expect_used)]
        log.lock().expect("mutex poisoned").report_heap_leaks();
      });
    }
    return result;
  }

  // Report heap leaks in Lale debug mode (`#debug`, i.e. without `--release`).
  // This deliberately follows the program's build mode, not the Rust build
  // profile of the compiler binary: a debug-mode program must report leaks
  // even when the compiler itself was compiled with `cargo build --release`
  // (as the wasm demo is).
  let leak_count = if is_debug {
    ALLOC_LOG.with(|log| {
      #[allow(clippy::unwrap_used, clippy::expect_used)]
      log.lock().expect("mutex poisoned").report_leaks()
    })
  } else {
    0
  };

  // A failing test case forces a non-zero exit code. A heap leak likewise
  // fails the run in test mode (but not in plain run mode) so the stdlib's
  // leak detector is trustworthy: `lale test` must exit non-zero when a test
  // leaked memory.
  let (any_failed, ran_any_test) = TEST_STATE.with(|ts| {
    let ts = ts.borrow();
    (ts.any_failed, ts.ran_any_test)
  });
  if any_failed || (ran_any_test && leak_count > 0) {
    Ok(1)
  } else {
    result
  }
}

// ---------------------------------------------------------------------------
// Call stack for runtime error reporting
// ---------------------------------------------------------------------------

type StackFrame = (String, Option<String>, Option<i64>);

thread_local! {
  static CALL_STACK: std::cell::RefCell<Vec<StackFrame>> =
    const { std::cell::RefCell::new(Vec::new()) };
}

/// Walk the call stack to find the outermost user frame (not stdlib/builtins).
/// Returns (file, line) for the allocation site, or (None, None) if stack is empty.
fn resolve_alloc_source() -> (Option<String>, Option<i64>) {
  CALL_STACK.with(|stack| {
    let stack = stack.borrow();
    // Search from most recent to oldest, skipping stdlib/builtins frames
    for (_name, file, line) in stack.iter().rev() {
      if let Some(f) = file
        && !f.contains("stdlib/")
        && !f.contains("builtins/")
      {
        return (Some(f.clone()), *line);
      }
    }
    // Fall back to the top frame if all are internal
    stack
      .last()
      .map_or((None, None), |(_, f, l)| (f.clone(), *l))
  })
}

fn print_call_stack() {
  CALL_STACK.with(|stack| {
    let stack = stack.borrow();
    if stack.is_empty() {
      return;
    }
    let mut out = String::from("\nCall stack (most recent first):\n");
    for (i, (name, file, line)) in stack.iter().rev().enumerate() {
      match (file, line) {
        (Some(f), Some(l)) => {
          out.push_str(&format!("  {}. {}  at {}:{}\n", i + 1, name, f, l));
        }
        _ => {
          out.push_str(&format!("  {}. {}\n", i + 1, name));
        }
      }
    }
    let _ = write_to_fd(2, out.as_bytes());
  });
}

/// Execute a single function from the IR with proper control flow handling
fn execute_function(ir_module: &Module, func: &Function) -> Result<i32, Box<dyn Error>> {
  // Execute the first basic block (entry)
  if func.blocks.is_empty() {
    return Err("Function has no basic blocks".into());
  }
  let _frame = enter_frame();

  let mut values: HashMap<ValueId, Value> = HashMap::new();
  let mut mem_manager = MemoryManager::new();
  let mut error_stack: Vec<String> = Vec::new();

  // Initialize global variables before execution
  mem_manager.init_globals(ir_module)?;

  // Add function parameters to values
  // Note: For the main entry point, parameters should always be empty.
  // Regular function calls use execute_function_with_args() which properly
  // binds arguments to parameters (see lines 630-684 for parameter binding logic).
  // This initialization to 0 is a safety measure for edge cases.
  for param in func.params.iter() {
    values.insert(param.value_id, Value::Int(0));
  }

  // Build struct field count map from module
  let struct_field_counts: HashMap<String, usize> = ir_module
    .structs
    .iter()
    .map(|s| (s.name.clone(), s.fields.len()))
    .collect();

  // Start with entry block (first block)
  let mut current_block_idx = 0;

  // Control flow loop: execute blocks until we return or exit
  loop {
    // Get current block by index (blocks are in order, first is entry)
    if current_block_idx >= func.blocks.len() {
      break;
    }

    let block = &func.blocks[current_block_idx];

    // Execute this block's instructions
    match execute_block(
      ir_module,
      block,
      &mut values,
      &mut mem_manager,
      &struct_field_counts,
      &mut error_stack,
    )? {
      ControlFlow::Continue => {
        // No explicit control flow, assume we're done
        break;
      }
      ControlFlow::Jump(target_id) => {
        // Find the target block by ID
        if let Some(idx) = func.blocks.iter().position(|b| b.id == target_id) {
          current_block_idx = idx;
        } else {
          return Err(format!("Block {} not found", target_id.0).into());
        }
      }
      ControlFlow::Return(_) => {
        // Function returned
        break;
      }
    }
  }

  Ok(0)
}

/// Execute all instructions in a basic block and return where to go next
fn execute_block(
  ir_module: &Module,
  block: &BasicBlock,
  values: &mut HashMap<ValueId, Value>,
  mem_manager: &mut MemoryManager,
  struct_field_counts: &HashMap<String, usize>,
  error_stack: &mut Vec<String>,
) -> Result<ControlFlow, Box<dyn Error>> {
  let (cf, _ret) = execute_block_with_return(
    ir_module,
    block,
    values,
    mem_manager,
    struct_field_counts,
    error_stack,
  )?;
  Ok(cf)
}

/// Execute all instructions in a basic block and return control flow + return value
fn execute_block_with_return(
  ir_module: &Module,
  block: &BasicBlock,
  values: &mut HashMap<ValueId, Value>,
  mem_manager: &mut MemoryManager,
  struct_field_counts: &HashMap<String, usize>,
  error_stack: &mut Vec<String>,
) -> Result<(ControlFlow, Option<Value>), Box<dyn Error>> {
  for instr in block.instructions.iter() {
    match instr {
      Instruction::Br { target } => {
        // Unconditional branch
        return Ok((ControlFlow::Jump(*target), None));
      }
      Instruction::CondBr {
        cond,
        then_block,
        else_block,
      } => {
        // Conditional branch
        let cond_val = values
          .get(cond)
          .ok_or(format!("Condition value {} not found", cond.0))?;
        let is_true = match cond_val {
          Value::Int(i) => *i != 0,
          Value::Uint(u) => *u != 0,
          Value::Bool(b) => *b,
          Value::Optional { is_some, .. } => *is_some,
          other => {
            return Err(
              format!(
                "Condition value {} has type {other:?}; a branch condition must be an int, \
                 uint, bool, or optional",
                cond.0
              )
              .into(),
            );
          }
        };

        let target = if is_true { *then_block } else { *else_block };
        return Ok((ControlFlow::Jump(target), None));
      }
      Instruction::RetVoid => {
        // Return void
        return Ok((ControlFlow::Return(None), None));
      }
      Instruction::Ret { val } => {
        let ret_val = values
          .get(val)
          .cloned()
          .ok_or_else(|| format!("Return value {} not found", val.0))?;
        return Ok((ControlFlow::Return(Some(ret_val.clone())), Some(ret_val)));
      }
      _ => {
        // Every other instruction, calls included, propagates its error. A
        // runtime failure must abort the run: continuing would hide a missing
        // or wrong value (silent-errors audit, HIGH). Registered cleanup
        // captures and temporaries are released during this unwinding path
        // (LDP-0005 criterion 49).
        if let Err(err) = execute_instruction_with_memory(
          ir_module,
          instr,
          values,
          mem_manager,
          struct_field_counts,
          error_stack,
        ) {
          run_unwind_cleanup(mem_manager, ir_module, struct_field_counts);
          return Err(err);
        }
      }
    }
  }

  // Block ended without explicit control flow
  Ok((ControlFlow::Continue, None))
}

/// Execute a function with provided arguments
#[allow(clippy::too_many_arguments)]
fn execute_function_with_args(
  ir_module: &Module,
  func: &Function,
  args: &[ValueId],
  parent_values: &HashMap<ValueId, Value>,
  parent_mem_manager: &mut MemoryManager,
  struct_field_counts: &HashMap<String, usize>,
  error_stack: &mut Vec<String>,
  source_file: Option<&str>,
  source_line: Option<i64>,
) -> Result<Value, Box<dyn Error>> {
  CALL_STACK.with(|stack| {
    stack.borrow_mut().push((
      func.name.clone(),
      source_file.map(|s| s.to_string()),
      source_line,
    ));
  });
  let result = execute_function_with_args_inner(
    ir_module,
    func,
    args,
    parent_values,
    parent_mem_manager,
    struct_field_counts,
    error_stack,
  );
  CALL_STACK.with(|stack| {
    stack.borrow_mut().pop();
  });
  if result.is_err() {
    print_call_stack();
  }
  result
}

fn execute_function_with_args_inner(
  ir_module: &Module,
  func: &Function,
  args: &[ValueId],
  parent_values: &HashMap<ValueId, Value>,
  parent_mem_manager: &mut MemoryManager,
  struct_field_counts: &HashMap<String, usize>,
  error_stack: &mut Vec<String>,
) -> Result<Value, Box<dyn Error>> {
  if func.blocks.is_empty() {
    return Ok(Value::Float(0.0));
  }
  let _frame = enter_frame();

  let mut values: HashMap<ValueId, Value> = HashMap::new();

  // Track freshly-allocated text parameter bases for cleanup at function exit.
  // String literals passed as text params are heap-allocated and must be freed.
  let mut fresh_text_param_bases: Vec<i64> = Vec::new();

  // Bind function parameters to arguments
  for (idx, param) in func.params.iter().enumerate() {
    if idx < args.len() {
      let arg_id = &args[idx];
      if let Some(arg_value) = parent_values.get(arg_id) {
        // Check if parameter expects a text struct but we have a Value::String
        let converted_value = if let IrType::Struct { name } = &param.ty {
          if name == "text" {
            match arg_value {
              Value::String(s) => {
                // Convert string to text struct: {ptr, len}
                // Allocate null-terminated string data
                let data_addr = parent_mem_manager.alloc_null_terminated_string(s)?;
                fresh_text_param_bases.push(data_addr);
                // Create struct with ptr (pointer to data) and len (string length)
                Value::Struct(
                  "text".to_string(),
                  vec![
                    Value::Pointer(data_addr as u64),
                    Value::Uint(s.len() as u64),
                    Value::Uint(s.chars().count() as u64),
                  ],
                )
              }
              _ => arg_value.clone(),
            }
          } else {
            arg_value.clone()
          }
        } else {
          arg_value.clone()
        };
        values.insert(param.value_id, converted_value);
      } else {
        values.insert(param.value_id, Value::Float(0.0));
      }
    }
  }

  // After binding, eagerly convert any text parameters whose ptr field is
  // still a Value::String (from string literals wrapped in buildstruct).
  // This mirrors what the Store handler does, but tracks the allocation
  // for cleanup at function exit.
  for param in &func.params {
    if matches!(&param.ty, IrType::Struct { name } if name == "text")
      && let Some(value) = values.get(&param.value_id)
      && let Value::Struct(name, fields) = value
      && name == "text"
      && let Some(Value::String(s)) = fields.first()
    {
      let data_addr = parent_mem_manager.alloc_null_terminated_string(s)?;
      fresh_text_param_bases.push(data_addr);
      values.insert(
        param.value_id,
        Value::Struct(
          "text".to_string(),
          vec![
            Value::Pointer(data_addr as u64),
            fields[1].clone(),
            fields[2].clone(),
          ],
        ),
      );
    }
  }

  // Execute with control flow, tracking return value
  let mut return_value = Value::Float(0.0);
  let mut current_block_idx = 0;
  let mut block_execution_count = 0;
  const MAX_BLOCK_EXECUTIONS: usize = 10000; // Prevent infinite loops

  loop {
    block_execution_count += 1;
    if block_execution_count > MAX_BLOCK_EXECUTIONS {
      return Err(
        format!(
          "Function '{}' exceeded maximum block executions ({}). Possible infinite loop detected.",
          func.name, MAX_BLOCK_EXECUTIONS
        )
        .into(),
      );
    }
    // Get current block by index
    if current_block_idx >= func.blocks.len() {
      break;
    }

    let block = &func.blocks[current_block_idx];

    // Execute block
    match execute_block_with_return(
      ir_module,
      block,
      &mut values,
      parent_mem_manager,
      struct_field_counts,
      error_stack,
    )? {
      (ControlFlow::Continue, None) => {
        // Move to the next block sequentially
        // But don't go past the last block to prevent infinite loops
        if current_block_idx + 1 < func.blocks.len() {
          current_block_idx += 1;
        } else {
          break;
        }
      }
      (ControlFlow::Continue, Some(val)) => {
        return_value = val;
        // Move to the next block sequentially
        // But don't go past the last block to prevent infinite loops
        if current_block_idx + 1 < func.blocks.len() {
          current_block_idx += 1;
        } else {
          break;
        }
      }
      (ControlFlow::Jump(target_id), ret_val) => {
        if let Some(ret) = ret_val {
          return_value = ret;
        }
        // Find the target block by ID
        if let Some(idx) = func.blocks.iter().position(|b| b.id == target_id) {
          current_block_idx = idx;
        } else {
          return Err(format!("Block {} not found", target_id.0).into());
        }
      }
      (ControlFlow::Return(ret_val), _) => {
        if let Some(val) = ret_val {
          return_value = val;
        }
        break;
      }
    }
  }

  // Free freshly-allocated text parameter data before returning.
  // These are string literals converted to heap str during parameter binding.
  for base in &fresh_text_param_bases {
    if parent_mem_manager.release_owned(*base) {
      ALLOC_LOG.with(|log| {
        #[allow(clippy::unwrap_used, clippy::expect_used)]
        log
          .lock()
          .expect("mutex poisoned")
          .dealloc_log(*base as usize as *mut u8);
      });
    }
  }

  Ok(return_value)
}

/// Load complex types (structs, optionals, vectors, arrays) from MemoryManager.
/// Fallback for types not yet migrated to V3 real-heap.
/// Byte offset of an optional's payload field.
///
/// Optionals have two producers: `build_optional_wrap`, which builds the named
/// struct `optional_<T>` (`{ is_present, value }` laid out by the ABI), and
/// `Some`, which builds the intrinsic `{ bool, value }` pair whose payload sits
/// at +8. Store and Load must agree on where the payload is, so both consult
/// this function: the named struct's ABI offset when the module defines it,
/// otherwise the intrinsic +8 slot.
fn optional_payload_offset(ir_module: &Module, inner: &IrType) -> i64 {
  // The payload offset is `align_up(1, align(T))` per the AAPCS64 packing of
  // `{ is_present: bool, value: T }` (§2). The module computes it from the
  // inner type's natural alignment, so the interpreter and FFI agree without
  // depending on a synthetic `optional_<T>` struct having been registered.
  match ir_module.optional_payload_offset(inner) {
    Some(offset) => offset as i64,
    // Only a recursive by-value struct (already a type error) yields `None`;
    // 8 is the 64-bit alignment fallback and is unreachable for valid input.
    None => 8,
  }
}

/// The innermost element type and flattened element count of a fixed array type.
///
/// `inline 2D array of i32 of 2 by 3 elements` has IR type `[2 x [3 x i32]]`.
/// Its value form is a flat six-element list in row-major order, because the
/// bytes are contiguous with no padding between elements (LDP-0003 §3.2.1).
fn fixed_array_flat_layout(ty: &IrType) -> Option<(&IrType, u64)> {
  let mut current = ty;
  let mut count: u64 = 1;
  loop {
    match current {
      IrType::Array { element, size } => {
        count = count.checked_mul(*size)?;
        current = element.as_ref();
      }
      other => return Some((other, count)),
    }
  }
}

/// Read a fixed array's inline bytes as a flat `Value::Array` (row-major).
///
/// The element type may be an aggregate (an inline array of C-compatible
/// structs), so each element is loaded through the same typed loader a struct
/// field uses (LDP-0003 §2.1.8).
fn load_fixed_array_value(
  mem: &MemoryManager,
  address: i64,
  ty: &IrType,
  ir_module: &Module,
  struct_field_counts: &HashMap<String, usize>,
) -> Result<Value, Box<dyn Error>> {
  let (element, count) = fixed_array_flat_layout(ty).ok_or_else(|| {
    format!("fixed array type '{ty}' has an extent product that overflows u64").to_string()
  })?;
  let stride = MemoryManager::compute_type_size(element, ir_module);
  let mut elements = Vec::with_capacity(count as usize);
  for position in 0..count {
    let at = address + (position as i64) * stride;
    elements.push(load_value_at(
      at,
      element,
      mem,
      struct_field_counts,
      ir_module,
    )?);
  }
  Ok(Value::Array(elements))
}

/// Flatten a possibly nested `Value::Array` into its row-major element list.
fn flatten_fixed_array_elements(elements: &[Value], out: &mut Vec<Value>) {
  for element in elements {
    match element {
      Value::Array(inner) => flatten_fixed_array_elements(inner, out),
      other => out.push(other.clone()),
    }
  }
}

/// Place a fixed array value's elements at `address` in row-major order.
///
/// The bytes are the field's own storage, so this is what makes an `inline`
/// field inline: a descriptor or pointer that addresses the field can index the
/// elements afterwards (LDP-0003 §3.2.1).
fn store_fixed_array_value(
  mem: &mut MemoryManager,
  address: i64,
  elements: &[Value],
  ty: &IrType,
  ir_module: &Module,
) -> Result<(), Box<dyn Error>> {
  let (element, count) = fixed_array_flat_layout(ty).ok_or_else(|| {
    format!("fixed array type '{ty}' has an extent product that overflows u64").to_string()
  })?;
  let mut flat = Vec::with_capacity(elements.len());
  flatten_fixed_array_elements(elements, &mut flat);
  if flat.len() as u64 != count {
    return Err(
      format!(
        "fixed array of type '{ty}' needs {count} elements, got {}",
        flat.len()
      )
      .into(),
    );
  }
  let stride = MemoryManager::compute_type_size(element, ir_module);
  for (position, value) in flat.iter().enumerate() {
    mem.store_value(
      address + (position as i64) * stride,
      value,
      element,
      ir_module,
    )?;
  }
  Ok(())
}

/// The declared field types of a struct, in field order, when the module has a
/// definition for it.
fn struct_field_types(ir_module: &Module, name: &str) -> Option<Vec<IrType>> {
  ir_module
    .struct_def(name)
    .map(|def| def.fields.iter().map(|(_, ty)| ty.clone()).collect())
}

/// True when `name` is an enum type.
///
/// The module carries a variant struct `{name}__{variant}` for every variant,
/// and only a variant struct is word-aligned (T-044), so the prefix plus that
/// flag identifies the enum without extra metadata.
fn is_enum_type(ir_module: &Module, name: &str) -> bool {
  let prefix = format!("{name}__");
  ir_module
    .structs
    .iter()
    .any(|def| def.word_aligned && def.name.starts_with(&prefix) && def.name.len() > prefix.len())
}

/// The variant structs of an enum in discriminant order.
///
/// Variant structs are added to the module in declaration order, which is the
/// same order that assigns discriminants, and only a variant struct is
/// word-aligned (T-044), so filtering by the enum prefix and preserving module
/// order recovers the discriminant mapping.
fn enum_variant_struct_names(ir_module: &Module, enum_name: &str) -> Vec<String> {
  let prefix = format!("{enum_name}__");
  ir_module
    .structs
    .iter()
    .filter(|def| {
      def.word_aligned && def.name.starts_with(&prefix) && def.name.len() > prefix.len()
    })
    .map(|def| def.name.clone())
    .collect()
}

/// Read a scalar word as a signed integer (a discriminant is stored one word).
fn integer_word(value: &Value) -> Option<i64> {
  match value {
    Value::Int(value) => Some(*value),
    Value::Uint(value) => Some(*value as i64),
    Value::Pointer(value) => Some(*value as i64),
    Value::Bool(value) => Some(i64::from(*value)),
    Value::Null => Some(0),
    _ => None,
  }
}

/// Materialise a dynamic array's descriptor at `address` as an aggregate value:
/// one 8-byte word per ABI field (LDP-0003 §4.2.4).
///
/// The same representation is used whether the descriptor is a variable's slot,
/// a struct field, or an element of a jagged array, so a by-value copy of any
/// of them touches the words without aliasing the storage they describe.
fn load_descriptor_value(
  mem_manager: &MemoryManager,
  address: i64,
  ty: &IrType,
) -> Result<Value, Box<dyn Error>> {
  let IrType::DynamicArray { rank, .. } = ty else {
    ice!("load_descriptor_value called with non-array type '{ty}'");
  };
  let descriptor_fields = match dynamic_array_descriptor_fields(*rank) {
    Some(fields) => fields,
    None => {
      return Err(format!("Load: invalid dynamic-array rank {rank}").into());
    }
  };
  let field_values = descriptor_fields
    .iter()
    .map(|field| mem_manager.load(address + field.offset as i64))
    .collect();
  Ok(Value::Struct(Value::descriptor_name(ty), field_values))
}

/// Load a value of `ty` from `address`, expanding aggregates recursively.
///
/// A struct field is stored at its ABI offset with its own fields flattened, so
/// `outer + inner + field` is a real address and a nested `inline` field can be
/// written through a reference (LDP-0003 §2.1.8). A raw aggregate entry — a
/// scalar `text` kept as a `String`, or an aggregate a legacy path stored as one
/// value — is returned as it stands.
fn load_value_at(
  address: i64,
  ty: &IrType,
  mem_manager: &MemoryManager,
  struct_field_counts: &HashMap<String, usize>,
  ir_module: &Module,
) -> Result<Value, Box<dyn Error>> {
  // Optionals are first-class values with a fixed two-slot layout
  // `{ is_some: bool, value: T }`. Load them directly instead of going through
  // the struct-definition table, so `T?` works for aggregate inners like `str`
  // without requiring a synthetic `optional_*` struct in the module.
  if let IrType::Optional(inner) = ty {
    // A raw optional value is still a valid representation (a field written by
    // an in-register materialisation before the flattening change).
    if let Value::Optional { .. } = mem_manager.load(address) {
      return Ok(mem_manager.load(address));
    }
    let is_some = matches!(mem_manager.load(address), Value::Bool(true));
    let value = load_value_at(
      address + optional_payload_offset(ir_module, inner),
      inner,
      mem_manager,
      struct_field_counts,
      ir_module,
    )?;
    return Ok(Value::Optional {
      is_some,
      value: Box::new(value),
    });
  }

  // A dynamic array's value is its descriptor: one 8-byte word per ABI field
  // (LDP-0003 §4.2.4). Materialise the words as a struct value so a by-value
  // pass or return can copy the descriptor without aliasing its storage.
  if matches!(ty, IrType::DynamicArray { .. }) {
    let raw = mem_manager.load(address);
    if let Value::Struct(name, _) = &raw
      && Value::is_descriptor_struct(name)
    {
      return Ok(raw);
    }
    return load_descriptor_value(mem_manager, address, ty);
  }

  // A lexicon's value is its 56-byte descriptor: seven 8-byte words
  // (`entries, live, used, entries_capacity, index, index_capacity,
  // index_used`; LDP-0005 §3.7).
  if matches!(ty, IrType::Lexicon { .. }) {
    let raw = mem_manager.load(address);
    if let Value::Struct(name, _) = &raw
      && Value::is_lexicon_descriptor(name)
    {
      return Ok(raw);
    }
    let words: Vec<Value> = (0..7)
      .map(|index| mem_manager.load(address + 8 * index as i64))
      .collect();
    return Ok(Value::Struct(Value::descriptor_name(ty), words));
  }

  // A fixed `[N x T]` value loads element-wise from its own bytes, mirroring
  // the way an `inline` field is placed inside its struct (LDP-0003 §3.2.1).
  if matches!(ty, IrType::Array { .. }) {
    return load_fixed_array_value(mem_manager, address, ty, ir_module, struct_field_counts);
  }

  let IrType::Struct { name } = ty else {
    let value = mem_manager.load(address);
    return Ok(coerce_load_value(value, ty));
  };

  // An enum's stored image is the discriminant at offset 0 followed by the
  // active variant's fields at that variant's own offsets (T-044). Loading the
  // enum as its active variant reconstructs every payload field with its real
  // type, so descriptors, lexicons, text, and nested aggregates come back as
  // values and their memory stays addressable through a field pointer.
  if is_enum_type(ir_module, name) {
    let raw = mem_manager.load(address);
    let disc = match &raw {
      Value::Struct(variant_name, fields) if variant_name.starts_with(&format!("{name}__")) => {
        match fields.first() {
          Some(disc) => integer_word(disc),
          None => None,
        }
      }
      other => integer_word(other),
    };
    let variants = enum_variant_struct_names(ir_module, name);
    let variant_name = match disc {
      Some(disc) => match usize::try_from(disc) {
        Ok(index) => variants.get(index).cloned(),
        Err(_) => None,
      },
      None => None,
    };
    if let Some(variant_name) = variant_name {
      if let Value::Struct(stored_name, fields) = &raw
        && stored_name == &variant_name
        && let Some(def) = ir_module.struct_def(&variant_name)
        && fields.len() == def.fields.len()
      {
        return Ok(raw);
      }
      return load_value_at(
        address,
        &IrType::struct_ref(&variant_name),
        mem_manager,
        struct_field_counts,
        ir_module,
      );
    }
    // A malformed or zeroed slot keeps the word-slot view rather than failing a
    // destructor that is expected to treat it as empty.
  }

  // A raw aggregate entry (an in-register struct materialised in an array slot,
  // or a `text` kept as a `String`) is already the value.
  let raw = mem_manager.load(address);
  if let Value::Struct(stored_name, _) = &raw
    && stored_name == name
  {
    return Ok(raw);
  }
  if (name == "text" || name == "binary")
    && let Value::String(_) = &raw
  {
    return Ok(raw);
  }

  let field_count = struct_field_counts
    .get(name)
    .copied()
    .or_else(|| ir_module.struct_def(name).map(|def| def.fields.len()))
    .unwrap_or_else(|| ice!("Load: struct '{}' not found in field_counts", name));
  // Read each field at its ABI offset. The 8-byte slot convention this
  // replaced read past the end of structs whose fields are narrower than
  // eight bytes (e.g. `{ u32, u32 }`).
  let offsets = match ir_module.struct_layout(name) {
    Some(layout) => layout.offsets,
    None => ice!(
      "Load: no ABI layout for struct '{}'; cannot locate its fields",
      name
    ),
  };
  if offsets.len() != field_count {
    ice!(
      "Load: struct '{}' reports {} fields but {} layout offsets",
      name,
      field_count,
      offsets.len()
    );
  }
  let field_types = struct_field_types(ir_module, name);
  // A word-aligned variant's payload field is loaded with its own type, so a
  // descriptor stored word by word, a nested aggregate, and a scalar each read
  // back in their register shape. A field without a declared type has no
  // layout to follow; its raw entry is the only representation available.
  let mut fields = Vec::with_capacity(offsets.len());
  for (index, offset) in offsets.iter().enumerate() {
    let at = address + *offset as i64;
    let value = match field_types.as_ref().and_then(|types| types.get(index)) {
      Some(field_ty) => load_value_at(at, field_ty, mem_manager, struct_field_counts, ir_module)?,
      None => mem_manager.load(at),
    };
    fields.push(value);
  }
  if fields.is_empty() {
    fields.push(Value::Int(0));
  }
  Ok(Value::Struct(name.clone(), fields))
}

fn load_complex_mem(
  dst: &ValueId,
  address: i64,
  ty: &IrType,
  values: &mut HashMap<ValueId, Value>,
  mem_manager: &MemoryManager,
  struct_field_counts: &HashMap<String, usize>,
  ir_module: &Module,
) -> Result<(), Box<dyn Error>> {
  let value = load_value_at(address, ty, mem_manager, struct_field_counts, ir_module)?;
  values.insert(*dst, value);
  Ok(())
}

/// When a `Load` instruction requests a type that differs from the stored
/// value's Rust variant, perform an implicit bit reinterpretation. This is
/// required for the `value at p unsafe bitcast` pattern where e.g. f64 memory
/// is loaded as i64 for IEEE 754 bit manipulation.
fn coerce_load_value(value: Value, load_ty: &IrType) -> Value {
  match (&value, load_ty) {
    // Float → Int: reinterpret IEEE 754 bits as integer (f64→i64, f32→i32)
    (Value::Float(f), IrType::I64) => Value::Int(f64::to_bits(*f) as i64),
    (Value::Float(f), IrType::U64) => Value::Uint(f64::to_bits(*f)),
    (Value::Float(f), IrType::I32) => Value::Int(f32::to_bits(*f as f32) as i64),
    (Value::Float(f), IrType::U32) => Value::Uint(f32::to_bits(*f as f32) as u64),
    // Int → Float: reinterpret integer bits as IEEE 754
    (Value::Int(i), IrType::F64) => Value::Float(f64::from_bits(*i as u64)),
    (Value::Int(i), IrType::F32) => Value::Float(f32::from_bits(*i as u32) as f64),
    (Value::Uint(u), IrType::F64) => Value::Float(f64::from_bits(*u)),
    (Value::Uint(u), IrType::F32) => Value::Float(f32::from_bits(*u as u32) as f64),
    // Default: return as-is. The int ↔ uint reinterpretation above is the only
    // place a signed/unsigned width may change; ordinary typed loads rely on the
    // producer having stored the correct variant for the declared type, so no
    // further normalisation is applied here (see LDP-0003 §4.2.16 and the
    // descriptor producers, which store `bytes`/`chars`/count words as `Uint`).
    _ => value,
  }
}

/// Integer arithmetic operation kind used by the checked arithmetic helpers.
/// This enum deliberately has no `name()` accessor: the human-readable trap
/// message lives in the IR instruction's render spec (`checked_trap_message`
/// in `src/ir/builder.rs`), not in the runtime arithmetic helpers.
#[derive(Debug, Clone, Copy)]
enum CheckedArithOp {
  Add,
  Sub,
  Mul,
  Neg,
  Pow,
}

/// Compute a checked signed-integer operation against the declared `ty` width.
/// Returns the truncated result on success, or `Err(())` when the operation
/// overflows. The trap message itself lives in the IR instruction's render spec.
fn checked_signed_arith(ty: &IrType, lhs: i64, rhs: i64, op: CheckedArithOp) -> Result<i64, ()> {
  let (min, max) = match ty {
    IrType::I8 => (i8::MIN as i128, i8::MAX as i128),
    IrType::I16 => (i16::MIN as i128, i16::MAX as i128),
    IrType::I32 => (i32::MIN as i128, i32::MAX as i128),
    IrType::I64 => (i64::MIN as i128, i64::MAX as i128),
    other => unreachable!(
      "checked arithmetic applied to non-signed-integer type {}",
      other
    ),
  };

  let l = lhs as i128;
  let r = rhs as i128;
  let result = match op {
    CheckedArithOp::Add => l + r,
    CheckedArithOp::Sub => l - r,
    CheckedArithOp::Mul => l * r,
    CheckedArithOp::Neg => -l,
    CheckedArithOp::Pow => {
      if r < 0 {
        return Err(());
      }
      match checked_pow_i128(l, r as u128, min, max) {
        Some(v) => v,
        None => return Err(()),
      }
    }
  };

  if result < min || result > max {
    return Err(());
  }
  Ok(result as i64)
}

/// Compute a checked unsigned-integer operation against the declared `ty` width.
/// Returns the truncated result on success, or `Err(())` on overflow/underflow.
fn checked_unsigned_arith(ty: &IrType, lhs: u64, rhs: u64, op: CheckedArithOp) -> Result<u64, ()> {
  let max = match ty {
    IrType::U8 => u8::MAX as u128,
    IrType::U16 => u16::MAX as u128,
    IrType::U32 => u32::MAX as u128,
    IrType::U64 => u64::MAX as u128,
    other => unreachable!(
      "checked arithmetic applied to non-unsigned-integer type {}",
      other
    ),
  };

  let l = lhs as u128;
  let r = rhs as u128;
  let result = match op {
    CheckedArithOp::Add => l + r,
    CheckedArithOp::Sub => match l.checked_sub(r) {
      Some(v) => v,
      None => return Err(()),
    },
    CheckedArithOp::Mul => l * r,
    CheckedArithOp::Neg => {
      unreachable!("unsigned negation is not a valid Lale operation")
    }
    CheckedArithOp::Pow => match checked_pow_u128(l, r, max) {
      Some(v) => v,
      None => return Err(()),
    },
  };

  if result > max {
    return Err(());
  }
  Ok(result as u64)
}

/// Execute a single IR instruction, dispatching to the appropriate handler.
///
/// This is the core of the interpreter — every IR instruction flows through
/// this match statement. Each instruction type reads from / writes to the
/// `values` map (SSA register file), `mem_manager` (heap allocations), and
/// `error_stack` (error messages for the error stack feature).
/// Reinterpret a runtime value as a signed i64, matching its two's-complement
/// bit pattern regardless of whether it is tagged `Int` or `Uint`. Same-width
/// `as` conversions are IR bitcasts and do not change the runtime tag, so the
/// tag alone is not a reliable sign indicator here.
fn value_as_signed(v: &Value) -> Option<i64> {
  match v {
    Value::Int(i) => Some(*i),
    Value::Uint(u) => Some(*u as i64),
    _ => None,
  }
}

/// Reinterpret a runtime value as an unsigned u64, matching its bit pattern.
fn value_as_unsigned(v: &Value) -> Option<u64> {
  match v {
    Value::Uint(u) => Some(*u),
    Value::Int(i) => Some(*i as u64),
    _ => None,
  }
}

/// Perform a checked binary integer operation, interpreting both operands in
/// the signedness declared by `ty`.
fn checked_binary(ty: &IrType, lhs: &Value, rhs: &Value, op: CheckedArithOp) -> Result<Value, ()> {
  if ty.is_signed_int() {
    let l = match value_as_signed(lhs) {
      Some(i) => i,
      None => unreachable!("checked arithmetic expected integer operand, got {:?}", lhs),
    };
    let r = match value_as_signed(rhs) {
      Some(i) => i,
      None => unreachable!("checked arithmetic expected integer operand, got {:?}", rhs),
    };
    checked_signed_arith(ty, l, r, op).map(Value::Int)
  } else if ty.is_unsigned_int() {
    let l = match value_as_unsigned(lhs) {
      Some(u) => u,
      None => unreachable!("checked arithmetic expected integer operand, got {:?}", lhs),
    };
    let r = match value_as_unsigned(rhs) {
      Some(u) => u,
      None => unreachable!("checked arithmetic expected integer operand, got {:?}", rhs),
    };
    checked_unsigned_arith(ty, l, r, op).map(Value::Uint)
  } else {
    unreachable!("checked arithmetic applied to non-integer type {}", ty)
  }
}

/// Integer exponentiation by squaring within the inclusive `[min, max]`
/// range, returning `None` on overflow/underflow.
fn checked_pow_i128(mut base: i128, mut exp: u128, min: i128, max: i128) -> Option<i128> {
  let mut acc: i128 = 1;
  while exp > 0 {
    if exp & 1 == 1 {
      acc = acc.checked_mul(base)?;
      if acc < min || acc > max {
        return None;
      }
    }
    exp >>= 1;
    if exp > 0 {
      base = base.checked_mul(base)?;
      if base < min || base > max {
        return None;
      }
    }
  }
  Some(acc)
}

/// Unsigned integer exponentiation by squaring within `[0, max]`, returning
/// `None` on overflow.
fn checked_pow_u128(mut base: u128, mut exp: u128, max: u128) -> Option<u128> {
  let mut acc: u128 = 1;
  while exp > 0 {
    if exp & 1 == 1 {
      acc = acc.checked_mul(base)?;
      if acc > max {
        return None;
      }
    }
    exp >>= 1;
    if exp > 0 {
      base = base.checked_mul(base)?;
      if base > max {
        return None;
      }
    }
  }
  Some(acc)
}

/// Wrapping signed integer exponentiation (`--unchecked-overflow`).
fn wrapping_pow_i64(mut base: i64, mut exp: u64) -> i64 {
  let mut acc: i64 = 1;
  while exp > 0 {
    if exp & 1 == 1 {
      acc = acc.wrapping_mul(base);
    }
    exp >>= 1;
    if exp > 0 {
      base = base.wrapping_mul(base);
    }
  }
  acc
}

/// Wrapping unsigned integer exponentiation (`--unchecked-overflow`).
fn wrapping_pow_u64(mut base: u64, mut exp: u64) -> u64 {
  let mut acc: u64 = 1;
  while exp > 0 {
    if exp & 1 == 1 {
      acc = acc.wrapping_mul(base);
    }
    exp >>= 1;
    if exp > 0 {
      base = base.wrapping_mul(base);
    }
  }
  acc
}

/// Absolute value of a numeric scalar. A signed minimum has no positive
/// representation in the same type, so it traps (`Err(())`).
fn abs_value(ty: &IrType, src: &Value) -> Result<Value, ()> {
  if ty.is_signed_int() {
    let i = value_as_signed(src).ok_or(())?;
    if i < 0 {
      checked_signed_arith(ty, 0, i, CheckedArithOp::Sub).map(Value::Int)
    } else {
      Ok(Value::Int(i))
    }
  } else if ty.is_unsigned_int() {
    value_as_unsigned(src).map(Value::Uint).ok_or(())
  } else if matches!(ty, IrType::F16 | IrType::F32 | IrType::F64) {
    match src {
      Value::Float(f) if f.is_finite() => Ok(Value::Float(f.abs())),
      _ => Err(()),
    }
  } else {
    Err(())
  }
}

/// Perform a checked negation, interpreting the operand as the signed `ty`.
fn checked_neg_value(ty: &IrType, src: &Value) -> Result<Value, ()> {
  if ty.is_signed_int() {
    let i = match value_as_signed(src) {
      Some(i) => i,
      None => unreachable!("checked negation expected integer operand, got {:?}", src),
    };
    checked_signed_arith(ty, i, 0, CheckedArithOp::Neg).map(Value::Int)
  } else {
    unreachable!("checked negation applied to non-signed-integer type {}", ty)
  }
}

/// Execute a resolved function reference: an extern via the FFI dispatcher or
/// an internal IR function via the normal call path (T-023).
#[allow(clippy::too_many_arguments)]
fn invoke_call_target(
  func: &FuncRef,
  args: &[ValueId],
  values: &mut HashMap<ValueId, Value>,
  mem_manager: &mut MemoryManager,
  ir_module: &Module,
  error_stack: &mut Vec<String>,
  struct_field_counts: &HashMap<String, usize>,
  source_file: Option<&str>,
  source_line: Option<i64>,
) -> Result<Option<Value>, Box<dyn Error>> {
  match func {
    FuncRef::External(name) => call_extern(
      name,
      args,
      values,
      mem_manager,
      ir_module,
      error_stack,
      struct_field_counts,
      source_file,
      source_line,
    ),
    FuncRef::Id(func_id) => {
      let called_func = ir_module
        .functions
        .iter()
        .find(|f| f.id == *func_id)
        .ok_or_else(|| format!("call: function id {} not found", func_id.0))?;
      let result = execute_function_with_args(
        ir_module,
        called_func,
        args,
        values,
        mem_manager,
        struct_field_counts,
        error_stack,
        source_file,
        source_line,
      )?;
      Ok(Some(result))
    }
  }
}

fn execute_instruction_with_memory(
  ir_module: &Module,
  instr: &Instruction,
  values: &mut HashMap<ValueId, Value>,
  mem_manager: &mut MemoryManager,
  struct_field_counts: &HashMap<String, usize>,
  error_stack: &mut Vec<String>,
) -> Result<(), Box<dyn Error>> {
  match instr {
    // Constants - store their values
    Instruction::ConstString { dst, val } => {
      values.insert(*dst, Value::String(val.clone()));
      Ok(())
    }
    Instruction::ConstInt { dst, ty, val } => {
      // Produce the correct Value variant based on the IR type
      match ty {
        IrType::U8 | IrType::U16 | IrType::U32 | IrType::U64 => {
          values.insert(*dst, Value::Uint(*val as u64));
        }
        IrType::F16 | IrType::F32 | IrType::F64 => {
          values.insert(*dst, Value::Float(*val as f64));
        }
        IrType::I8 | IrType::I16 | IrType::I32 | IrType::I64 | IrType::Ptr(_) => {
          values.insert(*dst, Value::Int(*val));
        }
        other => {
          return Err(
            format!(
              "ConstInt: unsupported type {:?} — expected integer type",
              other
            )
            .into(),
          );
        }
      }
      Ok(())
    }
    Instruction::ConstUint { dst, val, .. } => {
      values.insert(*dst, Value::Uint(*val));
      Ok(())
    }
    Instruction::ConstFloat { dst, val, .. } => {
      values.insert(*dst, Value::Float(*val));
      Ok(())
    }
    Instruction::ConstBool { dst, val } => {
      values.insert(*dst, Value::Bool(*val));
      Ok(())
    }
    Instruction::ConstNull { dst } => {
      values.insert(*dst, Value::Null);
      Ok(())
    }

    // String concatenation - combine strings (supports text structs)
    Instruction::Concat { dst, lhs, rhs } => {
      let left = values.get(lhs).cloned().ok_or("Value not found")?;
      let right = values.get(rhs).cloned().ok_or("Value not found")?;

      let left_str = extract_value_string(&left, mem_manager);
      let right_str = extract_value_string(&right, mem_manager);
      let result = format!("{}{}", left_str, right_str);

      // Allocate null-terminated string data for the result
      let data_addr = mem_manager.alloc_null_terminated_string(&result)?;

      // Free the source strings' data — concat consumed them
      free_text_data(&left, mem_manager);
      free_text_data(&right, mem_manager);

      // Build the text struct as an in-register value (not heap-allocated).
      // This matches the IR type IrType::struct_ref("text").
      // The struct will be stored to an alloca by a subsequent Store instruction.
      values.insert(
        *dst,
        Value::Struct(
          "text".to_string(),
          vec![
            Value::Pointer(data_addr as u64),
            Value::Uint(result.len() as u64),
            Value::Uint(result.chars().count() as u64),
          ],
        ),
      );
      Ok(())
    }

    // Deep-copy a `text` without freeing the source (used by embedding).
    Instruction::TextCopy { dst, src } => {
      let src_val = values.get(src).cloned().ok_or("Value not found")?;
      let s = extract_value_string(&src_val, mem_manager);
      let data_addr = mem_manager.alloc_null_terminated_string(&s)?;
      values.insert(
        *dst,
        Value::Struct(
          "text".to_string(),
          vec![
            Value::Pointer(data_addr as u64),
            Value::Uint(s.len() as u64),
            Value::Uint(s.chars().count() as u64),
          ],
        ),
      );
      Ok(())
    }

    // Recursively deep-copy an aggregate value (by-value aggregate parameters).
    Instruction::DeepCopy { dst, src } => {
      let src_val = values.get(src).cloned().ok_or("Value not found")?;
      let copied = deep_copy_value(&src_val, mem_manager)?;
      values.insert(*dst, copied);
      Ok(())
    }

    // Ownership primitives (LDP-0003 §3.1.2).
    Instruction::Move { dst, src } => {
      let src_val = values
        .get(src)
        .cloned()
        .ok_or("Move: source value not found")?;
      values.insert(*dst, src_val);
      // A moved-from value owns nothing, so a later destroy is a no-op.
      values.insert(*src, Value::Null);
      Ok(())
    }
    Instruction::Destroy { value, ty } => {
      let val = values
        .get(value)
        .cloned()
        .ok_or("Destroy: value not found")?;
      match ty {
        IrType::Reference { .. } => {
          // A reference owns nothing: its descriptor copy lives in a frame slot
          // and the target payload belongs to the origin (LDP-0003 §3.1.4).
          return Ok(());
        }
        IrType::DynamicArray { .. } => {
          // The value is a pointer to a descriptor in memory. The buffer the
          // descriptor owns is its `ptr` field at offset 0; releasing it must
          // honour provenance, so a static or referenced payload survives.
          let descriptor = match val {
            Value::Pointer(addr) => addr as i64,
            other => ice!(
              "Destroy: dynamic-array value must be a descriptor pointer, got {:?}",
              other
            ),
          };
          destroy_descriptor(mem_manager, descriptor)?;
          // The value is the descriptor's *address*, not the descriptor itself,
          // so it stays live: the frame reclamation that frees the slot still
          // needs it. The destructor cleared the `ptr` field instead, which is
          // what makes a second destroy a no-op.
          return Ok(());
        }
        IrType::Lexicon {
          value: value_ty, ..
        } => {
          let descriptor = match &val {
            Value::Pointer(addr) => *addr as i64,
            other => ice!(
              "Destroy: lexicon value must be a descriptor pointer, got {:?}",
              other
            ),
          };
          lexicon_destroy(
            mem_manager,
            ir_module,
            struct_field_counts,
            descriptor,
            value_ty,
          )?;
          return Ok(());
        }
        // Register aggregates may contain nested lexicon descriptors; the
        // type-directed walk destroys nested lexicons and falls back to the
        // generic destructor for every other value.
        _ => lexicon_destroy_value_typed(mem_manager, ir_module, struct_field_counts, &val, ty)?,
      }
      values.insert(*value, Value::Null);
      Ok(())
    }
    Instruction::CleanupRegister { value, ty } => {
      let val = values
        .get(value)
        .cloned()
        .ok_or("CleanupRegister: value not found")?;
      let frame = CURRENT_FRAME_ID.with(|id| id.get());
      mem_manager.cleanup_stack.push(CleanupEntry {
        frame,
        key: *value,
        value: val,
        ty: ty.clone(),
      });
      Ok(())
    }
    Instruction::CleanupRelease { value } => {
      let frame = CURRENT_FRAME_ID.with(|id| id.get());
      if let Some(position) = mem_manager
        .cleanup_stack
        .iter()
        .rposition(|entry| entry.frame == frame && entry.key == *value)
      {
        mem_manager.cleanup_stack.remove(position);
      }
      Ok(())
    }

    // Lexicon operations (LDP-0005 §3.7). Mutating instructions take a pointer
    // to the caller's descriptor slot so their updates persist in place.
    Instruction::LexiconInit { dst } => {
      values.insert(*dst, LexiconState::empty().to_value());
      Ok(())
    }
    Instruction::LexiconGet {
      dst,
      container,
      key,
      value_ty,
    } => {
      let descriptor = lexicon_operand_pointer(values, *container, "LexiconGet")?;
      let state = LexiconState::from_memory(mem_manager, descriptor);
      let key_value = values
        .get(key)
        .cloned()
        .ok_or("LexiconGet: key value not found")?;
      let key_bytes = lexicon_key_bytes(&key_value, mem_manager)?;
      let hash = lexicon_hash_bytes(&key_bytes)?;
      let (value_offset, record_size) = lexicon_entry_layout(ir_module, value_ty);
      let slot = lexicon_find_slot(
        mem_manager,
        &state,
        ir_module,
        struct_field_counts,
        value_offset,
        record_size,
        &key_bytes,
        hash,
      )?;
      let result = match slot {
        Some(slot) => {
          let address = lexicon_entry_address(&state, record_size, slot);
          let stored = load_value_at(
            address + value_offset,
            value_ty,
            mem_manager,
            struct_field_counts,
            ir_module,
          )?;
          let copied = lexicon_copy_value_typed(
            mem_manager,
            ir_module,
            struct_field_counts,
            &stored,
            value_ty,
          )?;
          Value::Optional {
            is_some: true,
            value: Box::new(copied),
          }
        }
        None => Value::Optional {
          is_some: false,
          value: Box::new(Value::Int(0)),
        },
      };
      values.insert(*dst, result);
      Ok(())
    }
    Instruction::LexiconExists {
      dst,
      container,
      key,
      value_ty,
    } => {
      let descriptor = lexicon_operand_pointer(values, *container, "LexiconExists")?;
      let state = LexiconState::from_memory(mem_manager, descriptor);
      let key_value = values
        .get(key)
        .cloned()
        .ok_or("LexiconExists: key value not found")?;
      let key_bytes = lexicon_key_bytes(&key_value, mem_manager)?;
      let hash = lexicon_hash_bytes(&key_bytes)?;
      let (value_offset, record_size) = lexicon_entry_layout(ir_module, value_ty);
      let found = lexicon_find_slot(
        mem_manager,
        &state,
        ir_module,
        struct_field_counts,
        value_offset,
        record_size,
        &key_bytes,
        hash,
      )?;
      values.insert(*dst, Value::Bool(found.is_some()));
      Ok(())
    }
    Instruction::LexiconSet {
      dst,
      container,
      key,
      value,
      value_ty,
    } => {
      let descriptor = lexicon_operand_pointer(values, *container, "LexiconSet")?;
      let key_value = values
        .get(key)
        .cloned()
        .ok_or("LexiconSet: key value not found")?;
      let key_bytes = lexicon_key_bytes(&key_value, mem_manager)?;
      let value_value = values
        .get(value)
        .cloned()
        .ok_or("LexiconSet: value not found")?;
      let ok = lexicon_insert_or_assign(
        mem_manager,
        ir_module,
        struct_field_counts,
        descriptor,
        value_ty,
        &key_bytes,
        &key_value,
        &value_value,
      )?;
      if !ok {
        error_stack.push("lexicon insertion failed: allocation failed".to_string());
      }
      values.insert(*dst, Value::Bool(ok));
      Ok(())
    }
    Instruction::LexiconRemove {
      dst,
      container,
      key,
      value_ty,
    } => {
      let descriptor = lexicon_operand_pointer(values, *container, "LexiconRemove")?;
      let key_value = values
        .get(key)
        .cloned()
        .ok_or("LexiconRemove: key value not found")?;
      let key_bytes = lexicon_key_bytes(&key_value, mem_manager)?;
      let ok = lexicon_remove_entry(
        mem_manager,
        ir_module,
        struct_field_counts,
        descriptor,
        value_ty,
        &key_bytes,
      )?;
      if !ok {
        error_stack.push("lexicon removal failed: key absent".to_string());
      }
      values.insert(*dst, Value::Bool(ok));
      Ok(())
    }
    Instruction::LexiconElements { dst, container } => {
      let descriptor = lexicon_operand_pointer(values, *container, "LexiconElements")?;
      let state = LexiconState::from_memory(mem_manager, descriptor);
      values.insert(*dst, Value::Uint(state.live));
      Ok(())
    }
    Instruction::LexiconSlotCount { dst, container } => {
      let descriptor = lexicon_operand_pointer(values, *container, "LexiconSlotCount")?;
      let state = LexiconState::from_memory(mem_manager, descriptor);
      values.insert(*dst, Value::Uint(state.used));
      Ok(())
    }
    Instruction::LexiconEntryAt {
      dst,
      container,
      slot,
      value_ty,
    } => {
      let descriptor = lexicon_operand_pointer(values, *container, "LexiconEntryAt")?;
      let state = LexiconState::from_memory(mem_manager, descriptor);
      let slot = match values.get(slot) {
        Some(Value::Int(slot)) if *slot >= 0 => *slot as u64,
        Some(Value::Uint(slot)) => *slot,
        other => {
          return Err(format!("LexiconEntryAt: slot is not an integer, got {:?}", other).into());
        }
      };
      if slot >= state.used {
        return Err(
          format!(
            "LexiconEntryAt: slot {slot} is beyond the used slot count {}",
            state.used
          )
          .into(),
        );
      }
      let (value_offset, record_size) = lexicon_entry_layout(ir_module, value_ty);
      let address = lexicon_entry_address(&state, record_size, slot);
      let entry = if lexicon_entry_alive(mem_manager, address) {
        let key = lexicon_load_key(mem_manager, ir_module, struct_field_counts, address)?;
        let key_copy = deep_copy_value(&key, mem_manager)?;
        let value = match load_value_at(
          address + value_offset,
          value_ty,
          mem_manager,
          struct_field_counts,
          ir_module,
        ) {
          Ok(value) => value,
          Err(err) => {
            destroy_value(&key_copy, mem_manager);
            return Err(err);
          }
        };
        let value_copy = match lexicon_copy_value_typed(
          mem_manager,
          ir_module,
          struct_field_counts,
          &value,
          value_ty,
        ) {
          Ok(value) => value,
          Err(err) => {
            destroy_value(&key_copy, mem_manager);
            return Err(err);
          }
        };
        Value::Struct(
          "lexicon_entry".to_string(),
          vec![Value::Bool(true), key_copy, value_copy],
        )
      } else {
        Value::Struct(
          "lexicon_entry".to_string(),
          vec![
            Value::Bool(false),
            Value::String(String::new()),
            Value::Int(0),
          ],
        )
      };
      values.insert(*dst, entry);
      Ok(())
    }
    Instruction::LexiconCopy {
      dst,
      container,
      value_ty,
    } => {
      let descriptor = lexicon_operand_pointer(values, *container, "LexiconCopy")?;
      let copied = lexicon_copy_descriptor(
        mem_manager,
        ir_module,
        struct_field_counts,
        descriptor,
        value_ty,
      )?;
      values.insert(*dst, copied);
      Ok(())
    }
    Instruction::LexiconEqual {
      dst,
      lhs,
      rhs,
      value_ty,
    } => {
      let left = lexicon_operand_pointer(values, *lhs, "LexiconEqual")?;
      let right = lexicon_operand_pointer(values, *rhs, "LexiconEqual")?;
      let equal = lexicon_content_equal(
        mem_manager,
        ir_module,
        struct_field_counts,
        left,
        right,
        value_ty,
      )?;
      values.insert(*dst, Value::Bool(equal));
      Ok(())
    }

    // Memory operations
    Instruction::Alloca { dst, ty } => {
      let size = MemoryManager::compute_type_size(ty, ir_module);
      let ptr = ALLOC_LOG.with(|log| {
        #[allow(clippy::unwrap_used, clippy::expect_used)]
        log
          .lock()
          .expect("mutex poisoned")
          .alloc_log(size as usize, Storage::Stack, None, None)
      });
      // Create a properly‑sized MemoryManager region at the real address.
      // This prevents byte‑level stores from creating overlapping 8‑byte regions.
      mem_manager.regions.insert(
        ptr as i64,
        MemoryRegion {
          base_address: ptr as i64,
          size,
          fields: HashMap::new(),
          storage: Storage::Stack,
        },
      );
      values.insert(*dst, Value::Pointer(ptr as u64));
      Ok(())
    }
    Instruction::Store { val, ptr, ty } => {
      // Store value to memory location
      if let Some(value) = values.get(val).cloned() {
        let address = match values.get(ptr) {
          Some(Value::Pointer(addr)) => *addr as i64,
          Some(Value::Int(addr)) => *addr,
          _ => {
            return Err(
              format!(
                "Store: pointer operand is not a pointer, got {:?}",
                values.get(ptr)
              )
              .into(),
            );
          }
        };

        mem_manager.store_value(address, &value, ty, ir_module)?;
      }
      Ok(())
    }
    Instruction::BoundsCheck {
      index,
      length,
      parts,
    } => {
      // Check if index < length; call __lale_error if violated
      let index_val = match values.get(index) {
        Some(Value::Int(i)) => *i,
        Some(Value::Uint(u)) => *u as i64,
        _ => return Err("Invalid index value".into()),
      };

      let length_val = match values.get(length) {
        Some(Value::Int(l)) => *l,
        Some(Value::Uint(u)) => *u as i64,
        _ => return Err("Invalid length value".into()),
      };

      // Lale uses 1-based indexing; valid indices are 1..length (inclusive)
      // So check: index >= 1 && index <= length
      if !(index_val >= 1 && index_val <= length_val) {
        render_parts_and_abort(
          parts,
          values,
          unwind_cleanup(mem_manager, ir_module, struct_field_counts),
        );
      }
      Ok(())
    }
    Instruction::ZeroCheck { operand, parts } => {
      // Check if operand is zero; call __lale_error if violated
      let is_zero = match values.get(operand) {
        Some(Value::Int(i)) => *i == 0,
        Some(Value::Uint(u)) => *u == 0,
        Some(Value::Float(f)) => *f == 0.0,
        _ => false,
      };
      if is_zero {
        render_parts_and_abort(
          parts,
          values,
          unwind_cleanup(mem_manager, ir_module, struct_field_counts),
        );
      }
      Ok(())
    }
    Instruction::FailUnless { condition, parts } => {
      // Abort with the rendered message unless the condition holds. The resize
      // paths emit a bool or integer condition; any other value is an IR
      // invariant violation, not a false condition.
      let holds = match values.get(condition) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Int(i)) => *i != 0,
        Some(Value::Uint(u)) => *u != 0,
        Some(other) => {
          return Err(
            format!("FailUnless condition must be bool, int, or uint, got {other:?}").into(),
          );
        }
        None => {
          return Err(format!("FailUnless condition value {condition} is not defined").into());
        }
      };
      if !holds {
        render_parts_and_abort(
          parts,
          values,
          unwind_cleanup(mem_manager, ir_module, struct_field_counts),
        );
      }
      Ok(())
    }
    Instruction::TestBegin { suite, case } => {
      TEST_STATE.with(|ts| {
        let mut ts = ts.borrow_mut();
        ts.current_suite = Some(suite.clone());
        ts.current_case = Some(case.clone());
        ts.current_case_failed = false;
        ts.ran_any_test = true;
      });
      Ok(())
    }
    Instruction::TestFail {
      file,
      line,
      column,
      expected,
      found,
    } => {
      // Format optional expected/found operands (e.g. an `assert a == b`).
      let expected_str = expected
        .as_ref()
        .and_then(|id| values.get(id))
        .map(|v| extract_value_string(v, mem_manager));
      let found_str = found
        .as_ref()
        .and_then(|id| values.get(id))
        .map(|v| extract_value_string(v, mem_manager));
      TEST_STATE.with(|ts| -> Result<(), Box<dyn Error>> {
        let mut ts = ts.borrow_mut();
        ts.current_case_failed = true;
        ts.any_failed = true;
        let suite = match ts.current_suite.clone() {
          Some(s) => s,
          None => return Err("TestFail executed without a TestBegin context".into()),
        };
        let case = match ts.current_case.clone() {
          Some(c) => c,
          None => return Err("TestFail executed without a TestBegin context".into()),
        };
        let msg = match (expected_str.as_deref(), found_str.as_deref()) {
          (Some(exp), Some(fnd)) => format!(
            "Fail: {} / {}: expected {}, found {} ({}:{}:{})\n",
            suite, case, exp, fnd, file, line, column
          ),
          _ => format!(
            "Fail: {} / {} ({}:{}:{})\n",
            suite, case, file, line, column
          ),
        };
        std::io::Write::write_all(&mut std::io::stderr(), msg.as_bytes())?;
        Ok(())
      })?;
      Ok(())
    }
    Instruction::TestEnd => {
      TEST_STATE.with(|ts| -> Result<(), Box<dyn Error>> {
        let mut ts = ts.borrow_mut();
        if !ts.current_case_failed {
          let suite = match ts.current_suite.clone() {
            Some(s) => s,
            None => return Err("TestEnd executed without a TestBegin context".into()),
          };
          let case = match ts.current_case.clone() {
            Some(c) => c,
            None => return Err("TestEnd executed without a TestBegin context".into()),
          };
          let msg = format!("Pass: {} / {}\n", suite, case);
          std::io::Write::write_all(&mut std::io::stderr(), msg.as_bytes())?;
        }
        ts.current_case = None;
        ts.current_case_failed = false;
        Ok(())
      })?;
      Ok(())
    }
    Instruction::Load { dst, ptr, ty } => {
      // Load value from memory location
      let address = match values.get(ptr) {
        Some(Value::Pointer(addr)) => *addr as i64,
        Some(Value::Int(addr)) => *addr,
        _ => {
          return Err(format!("Load from non-pointer value: {:?}", values.get(ptr)).into());
        }
      };

      load_complex_mem(
        dst,
        address,
        ty,
        values,
        mem_manager,
        struct_field_counts,
        ir_module,
      )?;
      Ok(())
    }
    Instruction::GetElementPtr { dst, base, indices } => {
      // Compute element pointer: base + sum of indices
      // For byte arrays (u8), each index is 1 byte offset
      // For other types, we'd need type info, but default to 1 byte for string buffers
      let base_ptr = match values.get(base) {
        Some(Value::Pointer(addr)) => (*addr as i64, 0),
        Some(Value::Int(addr)) => (*addr, 0),
        _ => {
          return Err(
            format!(
              "GetElementPtr: base operand is not a pointer or int, got {:?}",
              values.get(base)
            )
            .into(),
          );
        }
      };

      // Sum all indices - assume 1-byte elements (for u8 arrays used in string buffers)
      let mut total_offset = base_ptr.1;
      for idx in indices {
        if let Some(Value::Int(i)) = values.get(idx) {
          total_offset += i; // 1 byte per element for u8 arrays
        } else if let Some(Value::Uint(u)) = values.get(idx) {
          total_offset += *u as i64;
        }
      }

      values.insert(*dst, Value::Pointer((base_ptr.0 + total_offset) as u64));
      Ok(())
    }
    Instruction::GetFieldPtr {
      dst,
      base,
      byte_offset,
      struct_name,
      ..
    } => {
      // Compute field pointer: base + pre-computed byte_offset
      match values.get(base) {
        Some(Value::Pointer(addr)) => {
          values.insert(
            *dst,
            Value::Pointer((*addr as i64 + *byte_offset as i64) as u64),
          );
          Ok(())
        }
        Some(Value::Int(addr)) => {
          values.insert(*dst, Value::Pointer((*addr + *byte_offset as i64) as u64));
          Ok(())
        }
        Some(Value::String(s)) => {
          // Lazily allocate a Value::String in memory when accessing its fields
          // This creates a text type: {ptr, bytes, chars}
          let text_data_addr = mem_manager.alloc_null_terminated_string(s)?;
          let struct_addr = ALLOC_LOG.with(|log| {
            #[allow(clippy::unwrap_used, clippy::expect_used)]
            log
              .lock()
              .expect("mutex poisoned")
              .alloc_log(24, Storage::Heap, None, None)
          }) as i64;
          mem_manager.store(struct_addr, Value::Pointer(text_data_addr as u64))?;
          mem_manager.store(struct_addr + 8, Value::Uint(s.len() as u64))?;
          mem_manager.store(struct_addr + 16, Value::Uint(s.chars().count() as u64))?;

          // Update the value map to use the allocated version going forward
          values.insert(*base, Value::Pointer(struct_addr as u64));

          values.insert(
            *dst,
            Value::Pointer((struct_addr + *byte_offset as i64) as u64),
          );
          Ok(())
        }
        Some(Value::Struct(..)) => {
          // In-register struct: find the field whose ABI layout offset equals
          // the pre-computed `byte_offset`, then materialise it in its own slot
          // with the same typed layout a stored field uses (LDP-0003 §2.1.8).
          let field_value_and_size: Option<(Value, i64, IrType)> =
            ir_module.struct_layout(struct_name).and_then(|layout| {
              let idx = layout.offsets.iter().position(|&o| o == *byte_offset)?;
              let field_type = &ir_module.struct_def(struct_name)?.fields.get(idx)?.1;
              let size = ir_module.type_size(field_type)? as i64;
              let Value::Struct(_, fields) = values.get(base)? else {
                return None;
              };
              let fv = fields.get(idx)?.clone();
              Some((fv, size, field_type.clone()))
            });
          match field_value_and_size {
            Some((fv, size, field_type)) => {
              let field_addr = ALLOC_LOG.with(|log| {
                #[allow(clippy::unwrap_used, clippy::expect_used)]
                log.lock().expect("mutex poisoned").alloc_log(
                  size as usize,
                  Storage::Heap,
                  None,
                  None,
                )
              }) as i64;
              mem_manager.store_value(field_addr, &fv, &field_type, ir_module)?;
              values.insert(*dst, Value::Pointer(field_addr as u64));
            }
            None => {
              ice!(
                "GetFieldPtr: struct '{}' has no field at byte_offset={}",
                struct_name,
                byte_offset
              )
            }
          }
          Ok(())
        }
        Some(v) => {
          ice!(
            "GetFieldPtr: unhandled value type {:?} at byte_offset={}",
            v,
            byte_offset
          )
        }
        None => {
          ice!("GetFieldPtr: base ValueId not found in values map")
        }
      }
    }
    Instruction::PtrToInt { dst, src } => {
      // Convert pointer to integer
      match values.get(src) {
        Some(Value::Pointer(addr)) => {
          values.insert(*dst, Value::Int(*addr as i64));
        }
        Some(Value::Int(i)) => {
          values.insert(*dst, Value::Int(*i));
        }
        Some(Value::Null) => {
          values.insert(*dst, Value::Int(0));
        }
        other => {
          return Err(format!("PtrToInt requires pointer operand, got {:?}", other).into());
        }
      }
      Ok(())
    }

    // Arithmetic operations - handle pointer arithmetic
    Instruction::Add { dst, lhs, rhs } => {
      match (values.get(lhs), values.get(rhs)) {
        // Pointer + Int = Pointer (address arithmetic for field access)
        (Some(Value::Pointer(ptr)), Some(Value::Int(r))) => {
          values.insert(*dst, Value::Pointer((*ptr as i64 + *r) as u64));
        }
        (Some(Value::Int(l)), Some(Value::Pointer(ptr))) => {
          values.insert(*dst, Value::Pointer((*ptr as i64 + *l) as u64));
        }
        (Some(Value::Pointer(ptr)), Some(Value::Uint(r))) => {
          values.insert(*dst, Value::Pointer((*ptr as i64 + *r as i64) as u64));
        }
        (Some(Value::Int(l)), Some(Value::Int(r))) => {
          values.insert(*dst, Value::Int(l.wrapping_add(*r)));
        }
        (Some(Value::Uint(l)), Some(Value::Uint(r))) => {
          values.insert(*dst, Value::Uint(l.wrapping_add(*r)));
        }
        (Some(Value::Float(l)), Some(Value::Float(r))) => {
          let result = reject_non_finite(
            l + r,
            "addition",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          values.insert(*dst, Value::Float(result));
        }
        // Coerce mixed int/uint to i64
        (Some(Value::Int(l)), Some(Value::Uint(r))) => {
          values.insert(*dst, Value::Int(l.wrapping_add(*r as i64)));
        }
        (Some(Value::Uint(l)), Some(Value::Int(r))) => {
          values.insert(*dst, Value::Int((*l as i64).wrapping_add(*r)));
        }
        // Type mismatch: strict type checking
        _ => {
          return Err(
            format!(
              "Add: operand type mismatch. Got {:?} + {:?}",
              values.get(lhs).map(|v| format!("{:?}", v)),
              values.get(rhs).map(|v| format!("{:?}", v))
            )
            .into(),
          );
        }
      }
      Ok(())
    }
    Instruction::Sub { dst, lhs, rhs } => {
      match (values.get(lhs), values.get(rhs)) {
        (Some(Value::Int(l)), Some(Value::Int(r))) => {
          values.insert(*dst, Value::Int(l.wrapping_sub(*r)));
        }
        (Some(Value::Uint(l)), Some(Value::Uint(r))) => {
          values.insert(*dst, Value::Uint(l.wrapping_sub(*r)));
        }
        (Some(Value::Float(l)), Some(Value::Float(r))) => {
          let result = reject_non_finite(
            l - r,
            "subtraction",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          values.insert(*dst, Value::Float(result));
        }
        // Coerce mixed int/uint to i64
        (Some(Value::Int(l)), Some(Value::Uint(r))) => {
          values.insert(*dst, Value::Int(l.wrapping_sub(*r as i64)));
        }
        (Some(Value::Uint(l)), Some(Value::Int(r))) => {
          values.insert(*dst, Value::Int((*l as i64).wrapping_sub(*r)));
        }
        // Type mismatch: strict type checking
        _ => {
          return Err(
            format!(
              "Sub: operand type mismatch. Got {:?} - {:?}",
              values.get(lhs).map(|v| format!("{:?}", v)),
              values.get(rhs).map(|v| format!("{:?}", v))
            )
            .into(),
          );
        }
      }
      Ok(())
    }
    Instruction::PtrDiff { dst, lhs, rhs } => {
      // Pointer difference: ptr1 - ptr2 → signed i64 byte offset
      match (values.get(lhs), values.get(rhs)) {
        (Some(Value::Pointer(a1)), Some(Value::Pointer(a2))) => {
          values.insert(*dst, Value::Int((*a1 as i64).wrapping_sub(*a2 as i64)));
        }
        (Some(Value::Pointer(a1)), Some(Value::Null)) => {
          values.insert(*dst, Value::Int(*a1 as i64));
        }
        (Some(Value::Null), Some(Value::Pointer(a2))) => {
          values.insert(*dst, Value::Int(0i64.wrapping_sub(*a2 as i64)));
        }
        (Some(Value::Null), Some(Value::Null)) => {
          values.insert(*dst, Value::Int(0));
        }
        _ => {
          return Err(
            format!(
              "PtrDiff: expected pointer operands, got {:?} - {:?}",
              values.get(lhs).map(|v| format!("{:?}", v)),
              values.get(rhs).map(|v| format!("{:?}", v))
            )
            .into(),
          );
        }
      }
      Ok(())
    }
    Instruction::Mul { dst, lhs, rhs } => {
      match (values.get(lhs), values.get(rhs)) {
        (Some(Value::Int(l)), Some(Value::Int(r))) => {
          values.insert(*dst, Value::Int(l.wrapping_mul(*r)));
        }
        (Some(Value::Uint(l)), Some(Value::Uint(r))) => {
          values.insert(*dst, Value::Uint(l.wrapping_mul(*r)));
        }
        (Some(Value::Float(l)), Some(Value::Float(r))) => {
          let result = reject_non_finite(
            l * r,
            "multiplication",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          values.insert(*dst, Value::Float(result));
        }
        // Coerce mixed int/uint to i64
        (Some(Value::Int(l)), Some(Value::Uint(r))) => {
          values.insert(*dst, Value::Int(l.wrapping_mul(*r as i64)));
        }
        (Some(Value::Uint(l)), Some(Value::Int(r))) => {
          values.insert(*dst, Value::Int((*l as i64).wrapping_mul(*r)));
        }
        // Type mismatch: strict type checking
        _ => {
          return Err(
            format!(
              "Mul: operand type mismatch. Got {:?} * {:?}",
              values.get(lhs).map(|v| format!("{:?}", v)),
              values.get(rhs).map(|v| format!("{:?}", v))
            )
            .into(),
          );
        }
      }
      Ok(())
    }
    Instruction::Dot { dst, lhs, rhs } => {
      // Scalar dot product: `a ⋅ b` on two numbers is their product. Array dot
      // products are generated as loops (LDP-0003 §3.7, §4.7.10), so the
      // instruction only sees scalars.
      let lv = values.get(lhs).cloned();
      let rv = values.get(rhs).cloned();
      match (lv, rv) {
        (Some(Value::Int(l)), Some(Value::Int(r))) => {
          values.insert(*dst, Value::Int(l.wrapping_mul(r)));
        }
        (Some(Value::Uint(l)), Some(Value::Uint(r))) => {
          values.insert(*dst, Value::Uint(l.wrapping_mul(r)));
        }
        (Some(Value::Float(l)), Some(Value::Float(r))) => {
          let result = reject_non_finite(
            l * r,
            "dot product",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          values.insert(*dst, Value::Float(result));
        }
        _ => {
          return Err(
            format!(
              "Dot product type mismatch: {:?} · {:?}",
              values.get(lhs),
              values.get(rhs)
            )
            .into(),
          );
        }
      }
      Ok(())
    }
    Instruction::Determinant { dst, src, element } => {
      // The canonical partial-pivoting LU of LDP-0003 §3.7. The elimination
      // runs on f64 values and does not trap on a non-finite intermediate: the
      // spec defines the result as whatever IEEE 754 produces, including infinity
      // and NaN, and decides singularity by an exactly-zero pivot only.
      let address = matrix_descriptor_address(values.get(src), "Determinant")?;
      let (n, mut matrix) = read_square_matrix(address, element, mem_manager)?;
      let determinant = match factorize_matrix(&mut matrix, n) {
        // An exactly-zero pivot: singular, so the determinant is zero.
        None => 0.0,
        Some(swaps) => {
          let mut determinant = 1.0;
          for k in 0..n {
            determinant *= matrix[k * n + k];
          }
          if swaps.len() % 2 == 1 {
            determinant = -determinant;
          }
          determinant
        }
      };
      values.insert(*dst, Value::Float(determinant));
      Ok(())
    }
    Instruction::Inverse { dst, src, element } => {
      let address = matrix_descriptor_address(values.get(src), "Inverse")?;
      let (n, mut matrix) = read_square_matrix(address, element, mem_manager)?;
      let value = match factorize_matrix(&mut matrix, n) {
        // Singular: the optional is absent (no trap, LDP-0003 §3.7). This is
        // the same shape `None` produces, so `has value` and `ExtractField`
        // read it identically.
        None => Value::Optional {
          is_some: false,
          value: Box::new(Value::Int(0)),
        },
        Some(swaps) => {
          let solved = solve_inverse(&matrix, &swaps, n);
          let array = build_matrix_value(element, n, &solved, mem_manager)?;
          // A present result is the named struct `{is_present: true, value}`
          // that `build_optional_wrap` produces, so a store lays the payload
          // out at the descriptor's ABI offset.
          let inner = IrType::dynamic_array(element.clone(), 2);
          Value::Struct(
            crate::ir::optional_struct_name(&inner),
            vec![Value::Bool(true), array],
          )
        }
      };
      values.insert(*dst, value);
      Ok(())
    }
    Instruction::Div { dst, lhs, rhs } => {
      // ZeroCheck emitted by IR gen guarantees rhs != 0
      match (values.get(lhs), values.get(rhs)) {
        (Some(Value::Int(l)), Some(Value::Int(r))) => {
          values.insert(*dst, Value::Int(l.wrapping_div(*r)));
        }
        (Some(Value::Uint(l)), Some(Value::Uint(r))) => {
          values.insert(*dst, Value::Uint(l / r));
        }
        (Some(Value::Float(l)), Some(Value::Float(r))) => {
          let result = reject_non_finite(
            l / r,
            "division",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          values.insert(*dst, Value::Float(result));
        }
        // Coerce mixed int/uint to i64
        (Some(Value::Int(l)), Some(Value::Uint(r))) => {
          values.insert(*dst, Value::Int(l.wrapping_div(*r as i64)));
        }
        (Some(Value::Uint(l)), Some(Value::Int(r))) => {
          values.insert(*dst, Value::Int((*l as i64).wrapping_div(*r)));
        }
        _ => {
          return Err(
            format!(
              "Div: operand type mismatch. Got {:?} / {:?}",
              values.get(lhs).map(|v| format!("{:?}", v)),
              values.get(rhs).map(|v| format!("{:?}", v))
            )
            .into(),
          );
        }
      }
      Ok(())
    }
    Instruction::Pow { dst, base, exp } => {
      match (values.get(base), values.get(exp)) {
        (Some(Value::Int(b)), Some(Value::Int(e))) => {
          if *e < 0 {
            return Err(format!("Pow: negative exponent {} for integer base", e).into());
          }
          let result = wrapping_pow_i64(*b, *e as u64);
          values.insert(*dst, Value::Int(result));
        }
        (Some(Value::Uint(b)), Some(Value::Uint(e))) => {
          let result = wrapping_pow_u64(*b, *e);
          values.insert(*dst, Value::Uint(result));
        }
        (Some(Value::Float(b)), Some(Value::Float(e))) => {
          let result = reject_non_finite(
            b.powf(*e),
            "power",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          values.insert(*dst, Value::Float(result));
        }
        (Some(Value::Float(b)), Some(Value::Int(e))) => {
          let result = reject_non_finite(
            b.powf(*e as f64),
            "power",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          values.insert(*dst, Value::Float(result));
        }
        (Some(Value::Float(b)), Some(Value::Uint(e))) => {
          let result = reject_non_finite(
            b.powf(*e as f64),
            "power",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          values.insert(*dst, Value::Float(result));
        }
        _ => {
          return Err(
            format!(
              "Pow: operand type mismatch. Got {:?} ^ {:?}",
              values.get(base).map(|v| format!("{:?}", v)),
              values.get(exp).map(|v| format!("{:?}", v))
            )
            .into(),
          );
        }
      }
      Ok(())
    }
    Instruction::Rem { dst, lhs, rhs } => {
      // ZeroCheck emitted by IR gen guarantees rhs != 0
      match (values.get(lhs), values.get(rhs)) {
        (Some(Value::Int(l)), Some(Value::Int(r))) => {
          // Euclidean remainder: the result is always non-negative.
          values.insert(*dst, Value::Int(l.rem_euclid(*r)));
        }
        (Some(Value::Uint(l)), Some(Value::Uint(r))) => {
          values.insert(*dst, Value::Uint(l % r));
        }
        (Some(Value::Float(l)), Some(Value::Float(r))) => {
          let result = reject_non_finite(
            l % r,
            "remainder",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          values.insert(*dst, Value::Float(result));
        }
        // Coerce mixed int/uint to i64
        (Some(Value::Int(l)), Some(Value::Uint(r))) => {
          values.insert(*dst, Value::Int(l.rem_euclid(*r as i64)));
        }
        (Some(Value::Uint(l)), Some(Value::Int(r))) => {
          values.insert(*dst, Value::Int((*l as i64).rem_euclid(*r)));
        }
        _ => {
          return Err(
            format!(
              "Rem: operand type mismatch. Got {:?} % {:?}",
              values.get(lhs).map(|v| format!("{:?}", v)),
              values.get(rhs).map(|v| format!("{:?}", v))
            )
            .into(),
          );
        }
      }
      Ok(())
    }
    Instruction::Neg { dst, src } => {
      match values.get(src) {
        Some(Value::Int(i)) => {
          values.insert(*dst, Value::Int(i.wrapping_neg()));
        }
        Some(Value::Float(f)) => {
          let result = reject_non_finite(
            -f,
            "negation",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          values.insert(*dst, Value::Float(result));
        }
        _ => {
          return Err(
            format!(
              "Neg: invalid operand type {:?}",
              values.get(src).map(|v| format!("{:?}", v))
            )
            .into(),
          );
        }
      }
      Ok(())
    }
    Instruction::CheckedAdd {
      dst,
      lhs,
      rhs,
      ty,
      parts,
    } => {
      let result = match (values.get(lhs), values.get(rhs)) {
        (Some(l), Some(r)) => checked_binary(ty, l, r, CheckedArithOp::Add),
        _ => return Err("CheckedAdd: missing operands".into()),
      };
      match result {
        Ok(v) => values.insert(*dst, v),
        Err(_) => render_parts_and_abort(
          parts,
          values,
          unwind_cleanup(mem_manager, ir_module, struct_field_counts),
        ),
      };
      Ok(())
    }
    Instruction::CheckedSub {
      dst,
      lhs,
      rhs,
      ty,
      parts,
    } => {
      let result = match (values.get(lhs), values.get(rhs)) {
        (Some(l), Some(r)) => checked_binary(ty, l, r, CheckedArithOp::Sub),
        _ => return Err("CheckedSub: missing operands".into()),
      };
      match result {
        Ok(v) => values.insert(*dst, v),
        Err(_) => render_parts_and_abort(
          parts,
          values,
          unwind_cleanup(mem_manager, ir_module, struct_field_counts),
        ),
      };
      Ok(())
    }
    Instruction::CheckedMul {
      dst,
      lhs,
      rhs,
      ty,
      parts,
    } => {
      let result = match (values.get(lhs), values.get(rhs)) {
        (Some(l), Some(r)) => checked_binary(ty, l, r, CheckedArithOp::Mul),
        _ => return Err("CheckedMul: missing operands".into()),
      };
      match result {
        Ok(v) => values.insert(*dst, v),
        Err(_) => render_parts_and_abort(
          parts,
          values,
          unwind_cleanup(mem_manager, ir_module, struct_field_counts),
        ),
      };
      Ok(())
    }
    Instruction::CheckedNeg {
      dst,
      src,
      ty,
      parts,
    } => {
      let result = match values.get(src) {
        Some(s) => checked_neg_value(ty, s),
        None => return Err("CheckedNeg: missing operand".into()),
      };
      match result {
        Ok(v) => values.insert(*dst, v),
        Err(_) => render_parts_and_abort(
          parts,
          values,
          unwind_cleanup(mem_manager, ir_module, struct_field_counts),
        ),
      };
      Ok(())
    }
    Instruction::CheckedPow {
      dst,
      base,
      exp,
      ty,
      parts,
    } => {
      let result = match (values.get(base), values.get(exp)) {
        (Some(l), Some(r)) => checked_binary(ty, l, r, CheckedArithOp::Pow),
        _ => return Err("CheckedPow: missing operands".into()),
      };
      match result {
        Ok(v) => values.insert(*dst, v),
        Err(_) => render_parts_and_abort(
          parts,
          values,
          unwind_cleanup(mem_manager, ir_module, struct_field_counts),
        ),
      };
      Ok(())
    }
    Instruction::Abs {
      dst,
      src,
      ty,
      parts,
    } => {
      let result = match values.get(src) {
        Some(s) => abs_value(ty, s),
        None => return Err("Abs: missing operand".into()),
      };
      match result {
        Ok(v) => values.insert(*dst, v),
        Err(_) => render_parts_and_abort(
          parts,
          values,
          unwind_cleanup(mem_manager, ir_module, struct_field_counts),
        ),
      };
      Ok(())
    }

    // Bitwise operations
    Instruction::BitAnd { dst, lhs, rhs } => {
      match (values.get(lhs), values.get(rhs)) {
        (Some(Value::Int(a)), Some(Value::Int(b))) => {
          values.insert(*dst, Value::Int(a & b));
        }
        (Some(Value::Uint(a)), Some(Value::Uint(b))) => {
          values.insert(*dst, Value::Uint(a & b));
        }
        _ => {
          return Err(
            format!(
              "BitAnd: operand type mismatch. Got {:?} & {:?}",
              values.get(lhs).map(|v| format!("{:?}", v)),
              values.get(rhs).map(|v| format!("{:?}", v))
            )
            .into(),
          );
        }
      }
      Ok(())
    }
    Instruction::BitOr { dst, lhs, rhs } => {
      match (values.get(lhs), values.get(rhs)) {
        (Some(Value::Int(a)), Some(Value::Int(b))) => {
          values.insert(*dst, Value::Int(a | b));
        }
        (Some(Value::Uint(a)), Some(Value::Uint(b))) => {
          values.insert(*dst, Value::Uint(a | b));
        }
        _ => {
          return Err(
            format!(
              "BitOr: operand type mismatch. Got {:?} | {:?}",
              values.get(lhs).map(|v| format!("{:?}", v)),
              values.get(rhs).map(|v| format!("{:?}", v))
            )
            .into(),
          );
        }
      }
      Ok(())
    }
    Instruction::BitXor { dst, lhs, rhs } => {
      match (values.get(lhs), values.get(rhs)) {
        (Some(Value::Int(a)), Some(Value::Int(b))) => {
          values.insert(*dst, Value::Int(a ^ b));
        }
        (Some(Value::Uint(a)), Some(Value::Uint(b))) => {
          values.insert(*dst, Value::Uint(a ^ b));
        }
        _ => {
          return Err(
            format!(
              "BitXor: operand type mismatch. Got {:?} ^ {:?}",
              values.get(lhs).map(|v| format!("{:?}", v)),
              values.get(rhs).map(|v| format!("{:?}", v))
            )
            .into(),
          );
        }
      }
      Ok(())
    }
    Instruction::BitNot { dst, src } => {
      match values.get(src) {
        Some(Value::Int(a)) => {
          values.insert(*dst, Value::Int(!a));
        }
        Some(Value::Uint(a)) => {
          values.insert(*dst, Value::Uint(!a));
        }
        _ => {
          return Err(
            format!(
              "BitNot: invalid operand type {:?}",
              values.get(src).map(|v| format!("{:?}", v))
            )
            .into(),
          );
        }
      }
      Ok(())
    }
    Instruction::Shl { dst, lhs, rhs } => {
      match (values.get(lhs), values.get(rhs)) {
        (Some(Value::Int(a)), Some(Value::Int(b))) => {
          if *b >= 0 && *b < 64 {
            values.insert(*dst, Value::Int(a << b));
          } else {
            values.insert(*dst, Value::Int(0));
          }
        }
        (Some(Value::Uint(a)), Some(Value::Uint(b))) => {
          if *b < 64 {
            values.insert(*dst, Value::Uint(a << b));
          } else {
            values.insert(*dst, Value::Uint(0));
          }
        }
        _ => {
          return Err(
            format!(
              "Shl: operand type mismatch. Got {:?} << {:?}",
              values.get(lhs).map(|v| format!("{:?}", v)),
              values.get(rhs).map(|v| format!("{:?}", v))
            )
            .into(),
          );
        }
      }
      Ok(())
    }
    Instruction::Shr { dst, lhs, rhs } => {
      match (values.get(lhs), values.get(rhs)) {
        (Some(Value::Int(a)), Some(Value::Int(b))) => {
          if *b >= 0 && *b < 64 {
            values.insert(*dst, Value::Int(a >> b));
          } else {
            values.insert(*dst, Value::Int(0));
          }
        }
        (Some(Value::Uint(a)), Some(Value::Uint(b))) => {
          if *b < 64 {
            values.insert(*dst, Value::Uint(a >> b));
          } else {
            values.insert(*dst, Value::Uint(0));
          }
        }
        _ => {
          return Err(
            format!(
              "Shr: operand type mismatch. Got {:?} >> {:?}",
              values.get(lhs).map(|v| format!("{:?}", v)),
              values.get(rhs).map(|v| format!("{:?}", v))
            )
            .into(),
          );
        }
      }
      Ok(())
    }
    Instruction::UShr { dst, lhs, rhs } => {
      match (values.get(lhs), values.get(rhs)) {
        (Some(Value::Uint(a)), Some(Value::Uint(b))) => {
          if *b < 64 {
            values.insert(*dst, Value::Uint(a >> b));
          } else {
            values.insert(*dst, Value::Uint(0));
          }
        }
        (Some(Value::Int(a)), Some(Value::Int(b))) => {
          // Treat as unsigned: reinterpret i64 bits as u64, shift, reinterpret back
          let ua = *a as u64;
          let ub = *b as u64;
          let result = if ub < 64 { ua >> ub } else { 0u64 };
          values.insert(*dst, Value::Int(result as i64));
        }
        (Some(Value::Uint(a)), Some(Value::Int(b))) => {
          if *b >= 0 && *b < 64 {
            values.insert(*dst, Value::Uint(a >> (*b as u64)));
          } else {
            values.insert(*dst, Value::Uint(0));
          }
        }
        (Some(Value::Int(a)), Some(Value::Uint(b))) => {
          let ua = *a as u64;
          let result = if *b < 64 { ua >> b } else { 0u64 };
          values.insert(*dst, Value::Int(result as i64));
        }
        _ => {
          return Err(
            format!(
              "UShr: operand type mismatch. Got {:?} >> {:?}",
              values.get(lhs).map(|v| format!("{:?}", v)),
              values.get(rhs).map(|v| format!("{:?}", v))
            )
            .into(),
          );
        }
      }
      Ok(())
    }

    // Comparison operations
    Instruction::Eq { dst, lhs, rhs } => {
      let result = match (values.get(lhs), values.get(rhs)) {
        (Some(Value::Int(a)), Some(Value::Int(b))) => a == b,
        (Some(Value::Uint(a)), Some(Value::Uint(b))) => a == b,
        (Some(Value::Float(a)), Some(Value::Float(b))) => {
          check_finite(
            *a,
            "comparison",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          check_finite(
            *b,
            "comparison",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          (a - b).abs() < 1e-10
        }
        (Some(Value::String(a)), Some(Value::String(b))) => a == b,
        (Some(Value::Bool(a)), Some(Value::Bool(b))) => a == b,
        // Pointer comparisons
        (Some(Value::Pointer(a)), Some(Value::Pointer(b))) => a == b,
        // Null pointer comparisons
        (Some(Value::Null), Some(Value::Null)) => true,
        // Struct comparisons (e.g., text structs)
        (Some(Value::Struct(name_a, fields_a)), Some(Value::Struct(name_b, fields_b))) => {
          if name_a != name_b || fields_a.len() != fields_b.len() {
            false
          } else if name_a == "text" {
            // text structs compare by content, not pointer identity.
            let a_str = extract_value_string(
              &Value::Struct(name_a.clone(), fields_a.clone()),
              mem_manager,
            );
            let b_str = extract_value_string(
              &Value::Struct(name_b.clone(), fields_b.clone()),
              mem_manager,
            );
            a_str == b_str
          } else {
            // For other structs, compare all fields
            fields_a
              .iter()
              .zip(fields_b.iter())
              .all(|(a, b)| match (a, b) {
                (Value::Int(x), Value::Int(y)) => x == y,
                (Value::Uint(x), Value::Uint(y)) => x == y,
                (Value::Pointer(ab), Value::Pointer(bb)) => ab == bb,
                (Value::String(x), Value::String(y)) => x == y,
                _ => false,
              })
          }
        }
        // Mixed: Struct (loaded from pointer) vs Pointer (string literal)
        // This happens when comparing a dereferenced pointer to a string literal pointer
        (Some(Value::Struct(name_a, fields_a)), Some(Value::Pointer(ptr_base)))
        | (Some(Value::Pointer(ptr_base)), Some(Value::Struct(name_a, fields_a)))
          if name_a == "text" && fields_a.len() == 3 =>
        {
          // Load the struct from the pointer and compare
          match (&fields_a[0], &fields_a[1]) {
            (Value::Pointer(struct_ptr_base), Value::Uint(len)) => {
              // Compare: does this dereferenced struct equal the literal pointer?
              // For text structs, they're equal only if they point to the same address and have the same length
              struct_ptr_base == ptr_base && *len == 0
            }
            _ => false,
          }
        }
        // Coerce mixed int/uint
        (Some(Value::Int(a)), Some(Value::Uint(b))) => *a == *b as i64,
        (Some(Value::Uint(a)), Some(Value::Int(b))) => *a as i64 == *b,
        // Optional comparisons
        (
          Some(Value::Optional {
            is_some: a_some,
            value: a_val,
          }),
          Some(Value::Optional {
            is_some: b_some,
            value: b_val,
          }),
        ) => {
          match (a_some, b_some) {
            (false, false) => true,
            (true, true) => {
              // Two Some values: compare inner values recursively
              // Create a temporary map and call the comparison
              match (a_val.as_ref(), b_val.as_ref()) {
                (Value::Int(x), Value::Int(y)) => x == y,
                (Value::Uint(x), Value::Uint(y)) => x == y,
                (Value::Float(x), Value::Float(y)) => (x - y).abs() < 1e-10,
                (Value::String(x), Value::String(y)) => x == y,
                (Value::Bool(x), Value::Bool(y)) => x == y,
                (Value::Null, Value::Null) => true,
                _ => false,
              }
            }
            _ => false,
          }
        }
        _ => {
          return Err(
            format!(
              "Eq: operand type mismatch — expected matching types, got {:?} and {:?}",
              values.get(lhs),
              values.get(rhs)
            )
            .into(),
          );
        }
      };
      values.insert(*dst, Value::Bool(result));
      Ok(())
    }
    Instruction::Ne { dst, lhs, rhs } => {
      let result = match (values.get(lhs), values.get(rhs)) {
        (Some(Value::Int(a)), Some(Value::Int(b))) => a != b,
        (Some(Value::Uint(a)), Some(Value::Uint(b))) => a != b,
        (Some(Value::Float(a)), Some(Value::Float(b))) => {
          check_finite(
            *a,
            "comparison",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          check_finite(
            *b,
            "comparison",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          (a - b).abs() >= 1e-10
        }
        (Some(Value::String(a)), Some(Value::String(b))) => a != b,
        (Some(Value::Bool(a)), Some(Value::Bool(b))) => a != b,
        // Pointer comparisons
        (Some(Value::Pointer(a)), Some(Value::Pointer(b))) => a != b,
        // Null pointer comparisons
        (Some(Value::Null), Some(Value::Null)) => false,
        // Struct comparisons (e.g., text structs)
        (Some(Value::Struct(name_a, fields_a)), Some(Value::Struct(name_b, fields_b))) => {
          if name_a != name_b || fields_a.len() != fields_b.len() {
            true
          } else if name_a == "text" {
            // text structs compare by content, not pointer identity.
            let a_str = extract_value_string(
              &Value::Struct(name_a.clone(), fields_a.clone()),
              mem_manager,
            );
            let b_str = extract_value_string(
              &Value::Struct(name_b.clone(), fields_b.clone()),
              mem_manager,
            );
            a_str != b_str
          } else {
            // For other structs, compare all fields
            !fields_a
              .iter()
              .zip(fields_b.iter())
              .all(|(a, b)| match (a, b) {
                (Value::Int(x), Value::Int(y)) => x == y,
                (Value::Uint(x), Value::Uint(y)) => x == y,
                (Value::Pointer(ab), Value::Pointer(bb)) => ab == bb,
                (Value::String(x), Value::String(y)) => x == y,
                _ => false,
              })
          }
        }
        // Mixed: Struct (loaded from pointer) vs Pointer (string literal)
        // This happens when comparing a dereferenced pointer to a string literal pointer
        (Some(Value::Struct(name_a, fields_a)), Some(Value::Pointer(ptr_base)))
        | (Some(Value::Pointer(ptr_base)), Some(Value::Struct(name_a, fields_a)))
          if name_a == "text" && fields_a.len() == 3 =>
        {
          // Load the struct from the pointer and compare
          match (&fields_a[0], &fields_a[1]) {
            (Value::Pointer(struct_ptr_base), Value::Uint(len)) => {
              // Compare: does this dereferenced struct NOT equal the literal pointer?
              // For text structs, they're different if they don't point to the same address or don't have the same length
              struct_ptr_base != ptr_base || *len != 0
            }
            _ => true, // If format is unexpected, consider them different
          }
        }
        // Coerce mixed int/uint
        (Some(Value::Int(a)), Some(Value::Uint(b))) => *a != *b as i64,
        (Some(Value::Uint(a)), Some(Value::Int(b))) => *a as i64 != *b,
        // Optional comparisons
        (
          Some(Value::Optional {
            is_some: a_some,
            value: a_val,
          }),
          Some(Value::Optional {
            is_some: b_some,
            value: b_val,
          }),
        ) => {
          match (a_some, b_some) {
            (false, false) => false,
            (true, true) => {
              // Two Some values: compare inner values recursively
              match (a_val.as_ref(), b_val.as_ref()) {
                (Value::Int(x), Value::Int(y)) => x != y,
                (Value::Uint(x), Value::Uint(y)) => x != y,
                (Value::Float(x), Value::Float(y)) => (x - y).abs() >= 1e-10,
                (Value::String(x), Value::String(y)) => x != y,
                (Value::Bool(x), Value::Bool(y)) => x != y,
                (Value::Null, Value::Null) => false,
                _ => true,
              }
            }
            _ => true,
          }
        }
        _ => {
          return Err(
            format!(
              "Ne: operand type mismatch. Got {:?} != {:?}",
              values.get(lhs).map(|v| format!("{:?}", v)),
              values.get(rhs).map(|v| format!("{:?}", v))
            )
            .into(),
          );
        }
      };
      values.insert(*dst, Value::Bool(result));
      Ok(())
    }
    Instruction::Lt { dst, lhs, rhs } => {
      let result = match (values.get(lhs), values.get(rhs)) {
        (Some(Value::Int(a)), Some(Value::Int(b))) => a < b,
        (Some(Value::Uint(a)), Some(Value::Uint(b))) => a < b,
        (Some(Value::Float(a)), Some(Value::Float(b))) => {
          check_finite(
            *a,
            "comparison",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          check_finite(
            *b,
            "comparison",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          a < b
        }
        (Some(Value::Bool(a)), Some(Value::Bool(b))) => a < b,
        // Pointer comparisons (by combined address + offset)
        (Some(Value::Pointer(a)), Some(Value::Pointer(b))) => (*a as i64) < (*b as i64),
        // Coerce mixed int/uint
        (Some(Value::Int(a)), Some(Value::Uint(b))) => *a < *b as i64,
        (Some(Value::Uint(a)), Some(Value::Int(b))) => (*a as i64) < *b,
        _ => {
          return Err(
            format!(
              "Lt: operand type mismatch. Got {:?} < {:?}",
              values.get(lhs).map(|v| format!("{:?}", v)),
              values.get(rhs).map(|v| format!("{:?}", v))
            )
            .into(),
          );
        }
      };
      values.insert(*dst, Value::Bool(result));
      Ok(())
    }
    Instruction::Le { dst, lhs, rhs } => {
      let result = match (values.get(lhs), values.get(rhs)) {
        (Some(Value::Int(a)), Some(Value::Int(b))) => a <= b,
        (Some(Value::Uint(a)), Some(Value::Uint(b))) => a <= b,
        (Some(Value::Float(a)), Some(Value::Float(b))) => {
          check_finite(
            *a,
            "comparison",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          check_finite(
            *b,
            "comparison",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          a <= b
        }
        (Some(Value::Bool(a)), Some(Value::Bool(b))) => a <= b,
        // Pointer comparisons (by combined address + offset)
        (Some(Value::Pointer(a)), Some(Value::Pointer(b))) => (*a as i64) <= (*b as i64),
        // Coerce mixed int/uint
        (Some(Value::Int(a)), Some(Value::Uint(b))) => *a <= *b as i64,
        (Some(Value::Uint(a)), Some(Value::Int(b))) => (*a as i64) <= *b,
        _ => {
          return Err(
            format!(
              "Le: operand type mismatch. Got {:?} <= {:?}",
              values.get(lhs).map(|v| format!("{:?}", v)),
              values.get(rhs).map(|v| format!("{:?}", v))
            )
            .into(),
          );
        }
      };
      values.insert(*dst, Value::Bool(result));
      Ok(())
    }
    Instruction::Gt { dst, lhs, rhs } => {
      let result = match (values.get(lhs), values.get(rhs)) {
        (Some(Value::Int(a)), Some(Value::Int(b))) => a > b,
        (Some(Value::Uint(a)), Some(Value::Uint(b))) => a > b,
        (Some(Value::Float(a)), Some(Value::Float(b))) => {
          check_finite(
            *a,
            "comparison",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          check_finite(
            *b,
            "comparison",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          a > b
        }
        (Some(Value::Bool(a)), Some(Value::Bool(b))) => a > b,
        // Pointer comparisons (by combined address + offset)
        (Some(Value::Pointer(a)), Some(Value::Pointer(b))) => (*a as i64) > (*b as i64),
        // Coerce mixed int/uint
        (Some(Value::Int(a)), Some(Value::Uint(b))) => *a > *b as i64,
        (Some(Value::Uint(a)), Some(Value::Int(b))) => (*a as i64) > *b,
        _ => {
          return Err(
            format!(
              "Gt: operand type mismatch. Got {:?} > {:?}",
              values.get(lhs).map(|v| format!("{:?}", v)),
              values.get(rhs).map(|v| format!("{:?}", v))
            )
            .into(),
          );
        }
      };
      values.insert(*dst, Value::Bool(result));
      Ok(())
    }
    Instruction::Ge { dst, lhs, rhs } => {
      let result = match (values.get(lhs), values.get(rhs)) {
        (Some(Value::Int(a)), Some(Value::Int(b))) => a >= b,
        (Some(Value::Uint(a)), Some(Value::Uint(b))) => a >= b,
        (Some(Value::Float(a)), Some(Value::Float(b))) => {
          check_finite(
            *a,
            "comparison",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          check_finite(
            *b,
            "comparison",
            unwind_cleanup(mem_manager, ir_module, struct_field_counts),
          );
          a >= b
        }
        (Some(Value::Bool(a)), Some(Value::Bool(b))) => a >= b,
        // Pointer comparisons (by combined address + offset)
        (Some(Value::Pointer(a)), Some(Value::Pointer(b))) => (*a as i64) >= (*b as i64),
        // Coerce mixed int/uint
        (Some(Value::Int(a)), Some(Value::Uint(b))) => *a >= *b as i64,
        (Some(Value::Uint(a)), Some(Value::Int(b))) => (*a as i64) >= *b,
        _ => {
          return Err(
            format!(
              "Ge: operand type mismatch. Got {:?} >= {:?}",
              values.get(lhs).map(|v| format!("{:?}", v)),
              values.get(rhs).map(|v| format!("{:?}", v))
            )
            .into(),
          );
        }
      };
      values.insert(*dst, Value::Bool(result));
      Ok(())
    }

    // Logical operations
    Instruction::And { dst, lhs, rhs } => {
      let l_val = match values.get(lhs) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Int(i)) => *i != 0,
        Some(Value::Uint(u)) => *u != 0,
        _ => false,
      };
      let r_val = match values.get(rhs) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Int(i)) => *i != 0,
        Some(Value::Uint(u)) => *u != 0,
        _ => false,
      };
      values.insert(*dst, Value::Bool(l_val && r_val));
      Ok(())
    }
    Instruction::Or { dst, lhs, rhs } => {
      let l_val = match values.get(lhs) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Int(i)) => *i != 0,
        Some(Value::Uint(u)) => *u != 0,
        _ => false,
      };
      let r_val = match values.get(rhs) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Int(i)) => *i != 0,
        Some(Value::Uint(u)) => *u != 0,
        _ => false,
      };
      values.insert(*dst, Value::Bool(l_val || r_val));
      Ok(())
    }
    Instruction::Xor { dst, lhs, rhs } => {
      let l_val = match values.get(lhs) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Int(i)) => *i != 0,
        Some(Value::Uint(u)) => *u != 0,
        _ => false,
      };
      let r_val = match values.get(rhs) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Int(i)) => *i != 0,
        Some(Value::Uint(u)) => *u != 0,
        _ => false,
      };
      values.insert(*dst, Value::Bool(l_val ^ r_val));
      Ok(())
    }
    Instruction::Not { dst, src } => {
      let val = match values.get(src) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Int(i)) => *i != 0,
        Some(Value::Uint(u)) => *u != 0,
        _ => false,
      };
      values.insert(*dst, Value::Bool(!val));
      Ok(())
    }

    // Type conversions
    // Type extension
    Instruction::SExt { dst, src, to_ty: _ } => {
      match values.get(src) {
        Some(Value::Int(i)) => {
          values.insert(*dst, Value::Int(*i));
        }
        Some(Value::Uint(u)) => {
          values.insert(*dst, Value::Uint(*u));
        }
        other => {
          return Err(format!("SExt requires int/uint operand, got {:?}", other).into());
        }
      }
      Ok(())
    }
    Instruction::ZExt { dst, src, to_ty: _ } => {
      match values.get(src) {
        Some(Value::Int(i)) => {
          values.insert(*dst, Value::Uint(*i as u64));
        }
        Some(Value::Uint(u)) => {
          values.insert(*dst, Value::Uint(*u));
        }
        other => {
          return Err(format!("ZExt requires int/uint operand, got {:?}", other).into());
        }
      }
      Ok(())
    }

    Instruction::SiToFp { dst, src, to_ty: _ } => {
      match values.get(src) {
        Some(Value::Int(i)) => {
          values.insert(*dst, Value::Float(*i as f64));
        }
        Some(Value::Float(f)) => {
          values.insert(*dst, Value::Float(*f));
        }
        Some(Value::Uint(u)) => {
          values.insert(*dst, Value::Float(*u as f64));
        }
        other => {
          return Err(format!("SiToFp requires int/float/uint operand, got {:?}", other).into());
        }
      }
      Ok(())
    }
    Instruction::UiToFp { dst, src, to_ty: _ } => {
      match values.get(src) {
        Some(Value::Uint(u)) => {
          values.insert(*dst, Value::Float(*u as f64));
        }
        other => {
          return Err(format!("UiToFp requires uint operand, got {:?}", other).into());
        }
      }
      Ok(())
    }
    Instruction::FpToSi { dst, src, to_ty: _ } => {
      match values.get(src) {
        Some(Value::Float(f)) => {
          values.insert(*dst, Value::Int(*f as i64));
        }
        other => {
          return Err(format!("FpToSi requires float operand, got {:?}", other).into());
        }
      }
      Ok(())
    }
    Instruction::FpToUi { dst, src, to_ty: _ } => {
      match values.get(src) {
        Some(Value::Float(f)) => {
          values.insert(*dst, Value::Uint(if *f >= 0.0 { *f as u64 } else { 0 }));
        }
        other => {
          return Err(format!("FpToUi requires float operand, got {:?}", other).into());
        }
      }
      Ok(())
    }
    Instruction::Trunc { dst, src, to_ty } => {
      // Truncate to smaller integer type
      // The target type determines whether result is signed or unsigned
      let is_signed = matches!(to_ty, IrType::I8 | IrType::I16 | IrType::I32 | IrType::I64);
      match values.get(src) {
        Some(Value::Int(i)) => {
          if is_signed {
            values.insert(*dst, Value::Int(*i));
          } else {
            values.insert(*dst, Value::Uint(*i as u64));
          }
        }
        Some(Value::Uint(u)) => {
          if is_signed {
            values.insert(*dst, Value::Int(*u as i64));
          } else {
            values.insert(*dst, Value::Uint(*u));
          }
        }
        _ => {
          return Err(format!("Trunc requires int/uint operand, got {:?}", values.get(src)).into());
        }
      }
      Ok(())
    }
    Instruction::FpTrunc { dst, src, to_ty: _ } => {
      match values.get(src) {
        Some(Value::Float(f)) => {
          let truncated = (*f as f32) as f64;
          values.insert(*dst, Value::Float(truncated));
        }
        other => {
          return Err(format!("FpTrunc requires float operand, got {:?}", other).into());
        }
      }
      Ok(())
    }
    Instruction::FpExt { dst, src, to_ty: _ } => {
      match values.get(src) {
        Some(Value::Float(f)) => {
          values.insert(*dst, Value::Float(*f));
        }
        other => {
          return Err(format!("FpExt requires float operand, got {:?}", other).into());
        }
      }
      Ok(())
    }
    Instruction::IntToPtr { dst, src } => {
      match values.get(src) {
        Some(Value::Int(i)) => {
          values.insert(*dst, Value::Pointer(*i as u64));
        }
        Some(Value::Uint(u)) => {
          values.insert(*dst, Value::Pointer(*u));
        }
        other => {
          return Err(format!("IntToPtr requires int/uint operand, got {:?}", other).into());
        }
      }
      Ok(())
    }

    // Global access
    Instruction::GlobalAddr { dst, global } => {
      let addr = mem_manager.global_addr(*global)?;
      values.insert(*dst, Value::Pointer(addr as u64));
      Ok(())
    }
    Instruction::FnAddr { dst, func } => {
      if let FuncRef::Id(id) = func
        && ir_module.function(*id).is_none()
      {
        return Err(format!("FnAddr: function id {} not found", id.0).into());
      }
      values.insert(*dst, Value::FnPtr(func.clone()));
      Ok(())
    }

    // Unit assertions
    Instruction::AssertUnit {
      val: _,
      expected: _,
    } => {
      // Unit assertions are compile-time checks; at runtime we just succeed
      // In a full implementation, we would track units and verify at runtime
      Ok(())
    }

    // Function calls - THIS IS WHERE WE OUTPUT
    Instruction::CallVoid {
      func,
      args,
      source_file: _,
      source_line: _,
      source_col: _,
    } => match func {
      FuncRef::External(name) => {
        call_extern(
          name,
          args,
          values,
          mem_manager,
          ir_module,
          error_stack,
          struct_field_counts,
          None,
          None,
        )?;
        Ok(())
      }
      _ => unreachable!("CallVoid with non-external function"),
    },

    // Function calls with return value
    Instruction::Call {
      dst,
      func,
      args,
      source_file,
      source_line,
      source_col: _,
    } => {
      if let Some(val) = invoke_call_target(
        func,
        args,
        values,
        mem_manager,
        ir_module,
        error_stack,
        struct_field_counts,
        source_file.as_deref(),
        *source_line,
      )? {
        values.insert(*dst, val);
      }
      Ok(())
    }

    Instruction::CallIndirect {
      dst,
      func_ptr,
      args,
      source_file,
      source_line,
      source_col: _,
    } => {
      let target = match values.get(func_ptr) {
        Some(Value::FnPtr(target)) => target.clone(),
        other => {
          return Err(
            format!(
              "CallIndirect: function pointer operand is not a function pointer, got {:?}",
              other
            )
            .into(),
          );
        }
      };
      if let Some(val) = invoke_call_target(
        &target,
        args,
        values,
        mem_manager,
        ir_module,
        error_stack,
        struct_field_counts,
        source_file.as_deref(),
        *source_line,
      )? {
        values.insert(*dst, val);
      }
      Ok(())
    }

    // ========== Struct Operations ==========
    Instruction::BuildStruct {
      dst,
      struct_name,
      fields,
    } => {
      // Build a struct value from individual field values
      let mut field_values: Vec<Value> = fields
        .iter()
        .map(|vid| {
          values.get(vid).cloned().unwrap_or_else(|| {
            ice!(
              "BuildStruct '{}': field value {:?} not found",
              struct_name,
              vid
            );
          })
        })
        .collect();
      // An `inline` array field is a value, not an address: the argument is the
      // address of the literal's bytes, which are read into the value here so a
      // copy of the struct carries its own elements (LDP-0003 §3.2.1).
      let field_types = struct_field_types(ir_module, struct_name);
      for (index, field_value) in field_values.iter_mut().enumerate() {
        let Some(field_ty @ IrType::Array { .. }) =
          field_types.as_ref().and_then(|types| types.get(index))
        else {
          continue;
        };
        let current = std::mem::replace(field_value, Value::Null);
        *field_value = match current {
          Value::Array(elements) => Value::Array(elements),
          Value::Pointer(source) => load_fixed_array_value(
            mem_manager,
            source as i64,
            field_ty,
            ir_module,
            struct_field_counts,
          )?,
          other => {
            return Err(
              format!(
                "BuildStruct '{struct_name}': field {index} has fixed-array type '{field_ty}' \
                 but the argument is {other:?}"
              )
              .into(),
            );
          }
        };
      }
      values.insert(*dst, Value::Struct(struct_name.clone(), field_values));
      Ok(())
    }

    Instruction::ExtractArrayElement {
      dst,
      src,
      index,
      element_ty,
    } => {
      // Extract an element from an in-register fixed-array value (an `inline`
      // struct field read out of an rvalue struct, LDP-0003 §3.2.1).
      let array_val = match values.get(src).cloned() {
        Some(value) => value,
        None => ice!("ExtractArrayElement: source value not found"),
      };
      let position = match values.get(index) {
        Some(Value::Int(i)) => *i,
        Some(Value::Uint(u)) => *u as i64,
        other => {
          return Err(
            format!("ExtractArrayElement: index is not an integer, got {other:?}").into(),
          );
        }
      };
      let element = match array_val {
        Value::Array(elements) => {
          if position < 0 || position as usize >= elements.len() {
            return Err(
              format!(
                "array index out of bounds (index={}, elements={})",
                position + 1,
                elements.len()
              )
              .into(),
            );
          }
          elements[position as usize].clone()
        }
        // A zeroed slot means the defining block never ran: nothing to read.
        Value::Int(0) | Value::Uint(0) => Value::Int(0),
        other => {
          return Err(
            format!(
              "ExtractArrayElement: expected a fixed-array value of element type '{element_ty}', \
               got {other:?}"
            )
            .into(),
          );
        }
      };
      values.insert(*dst, element);
      Ok(())
    }

    Instruction::ExtractField {
      dst,
      src,
      struct_name: _,
      field_index,
    } => {
      // Extract a field value from a struct value
      let struct_val = values.get(src).cloned().unwrap_or_else(|| {
        ice!("ExtractField: source struct value not found");
      });

      let field_val = match struct_val {
        Value::Struct(ref name, ref fields) => {
          let field = fields
            .get(*field_index as usize)
            .cloned()
            .unwrap_or_else(|| {
              ice!(
                "ExtractField: field index {} out of bounds for struct '{}' with {} fields",
                *field_index,
                name,
                fields.len()
              );
            });
          // Special case: text struct's ptr field may be a String (from literals).
          // Convert to a Pointer so it can be used as a pointer in syscalls etc.
          if name == "text" && *field_index == 0 {
            match field {
              Value::String(ref s) => {
                let ptr = mem_manager.alloc_null_terminated_string(s)?;
                Value::Pointer(ptr as u64)
              }
              other => other,
            }
          } else {
            field
          }
        }
        Value::Optional { is_some, ref value } => {
          // Optional values have 2 fields: 0 = is_some (bool), 1 = inner value
          if *field_index == 0 {
            Value::Bool(is_some)
          } else if *field_index == 1 {
            value.as_ref().clone()
          } else {
            return Err(
              format!(
                "ExtractField: Optional has only 2 fields, tried to access field {}",
                field_index
              )
              .into(),
            );
          }
        }
        Value::String(s) => {
          // Special case: String has implicit fields .ptr (field 0) and .len (field 1)
          if *field_index == 0 {
            // .ptr field - allocate the string in memory if not already done
            let ptr = mem_manager.alloc_null_terminated_string(&s)?;

            Value::Pointer(ptr as u64)
          } else if *field_index == 1 {
            // .len / .bytes field (the text struct's first width word)
            Value::Uint(s.len() as u64)
          } else {
            return Err(
              format!(
                "ExtractField: String has only 2 fields, tried to access field {}",
                field_index
              )
              .into(),
            );
          }
        }
        _ => {
          // Zeroed slots are the memory model's representation of uninitialized
          // storage (`MemoryManager::load` returns `Int(0)`). The epilogue's
          // auto-free pass legitimately inspects such slots when the defining
          // block was skipped (e.g. a mode-guarded body in the other mode):
          // treat them as "nothing to extract" instead of crashing.
          match struct_val {
            Value::Int(0) | Value::Uint(0) => Value::Int(0),
            other => {
              return Err(
                format!(
                  "ExtractField: expected struct or string value, got {:?}",
                  other
                )
                .into(),
              );
            }
          }
        }
      };
      values.insert(*dst, field_val);
      Ok(())
    }

    Instruction::InsertField {
      dst,
      src,
      struct_name,
      field_index,
      val,
    } => {
      // Insert a value into a struct field, creating a new struct value
      let struct_val = values.get(src).cloned().unwrap_or_else(|| {
        ice!("InsertField: source struct value not found");
      });
      let new_val = values.get(val).cloned().unwrap_or_else(|| {
        ice!("InsertField: new field value not found");
      });

      let new_struct = if let Value::Struct(name, mut fields) = struct_val {
        if (*field_index as usize) < fields.len() {
          fields[*field_index as usize] = new_val;
        }
        Value::Struct(name, fields)
      } else {
        // Create a new struct with the field
        let mut fields = vec![Value::Int(0); (*field_index as usize) + 1];
        fields[*field_index as usize] = new_val;
        Value::Struct(struct_name.clone(), fields)
      };
      values.insert(*dst, new_struct);
      Ok(())
    }

    Instruction::StructFieldPtr {
      dst,
      struct_ptr,
      struct_name,
      field_name,
    } => {
      // Compute a pointer to a named field within a struct.
      // Looks up the struct definition to find the byte offset of the field,
      // then adds it to the base pointer.
      let ptr_val = values
        .get(struct_ptr)
        .cloned()
        .ok_or_else(|| format!("StructFieldPtr: pointer value {} not found", struct_ptr.0))?;

      let (base, offset) = match ptr_val {
        Value::Pointer(addr) => (addr as i64, 0),
        Value::Int(addr) => (addr, 0),
        _ => {
          return Err(format!("StructFieldPtr: expected pointer, got {:?}", ptr_val).into());
        }
      };

      let struct_def = ir_module.struct_def(struct_name).ok_or_else(|| {
        format!(
          "StructFieldPtr: struct '{}' not found in module",
          struct_name
        )
      })?;
      let field_idx = struct_def.field_index(field_name).ok_or_else(|| {
        format!(
          "StructFieldPtr: field '{}' not found in struct '{}'",
          field_name, struct_name
        )
      })?;
      let layout = ir_module.struct_layout(struct_name).ok_or_else(|| {
        format!(
          "StructFieldPtr: layout for struct '{}' unavailable",
          struct_name
        )
      })?;
      let field_offset = *layout.offsets.get(field_idx).ok_or_else(|| {
        format!(
          "StructFieldPtr: offset for field '{}' of struct '{}' unavailable",
          field_name, struct_name
        )
      })?;

      values.insert(
        *dst,
        Value::Pointer((base + offset + field_offset as i64) as u64),
      );
      Ok(())
    }

    // ========== Optional Operations ==========
    Instruction::Some { dst, value } => {
      let inner = values.get(value).cloned().unwrap_or_else(|| {
        ice!("Some: value operand not found");
      });
      values.insert(
        *dst,
        Value::Optional {
          is_some: true,
          value: Box::new(inner),
        },
      );
      Ok(())
    }
    Instruction::None { dst } => {
      values.insert(
        *dst,
        Value::Optional {
          is_some: false,
          value: Box::new(Value::Int(0)),
        },
      );
      Ok(())
    }
    Instruction::UnwrapOptional {
      dst,
      src,
      struct_name: _,
      parts,
    } => {
      // Unwrap a struct-based optional: {is_present: bool, value: T}
      let struct_val = values.get(src).cloned().unwrap_or_else(|| {
        ice!("UnwrapOptional: source optional value not found");
      });
      match struct_val {
        Value::Optional { is_some, value } => {
          if !is_some {
            render_parts_and_abort(
              parts,
              values,
              unwind_cleanup(mem_manager, ir_module, struct_field_counts),
            );
          }
          values.insert(*dst, value.as_ref().clone());
          Ok(())
        }
        Value::Struct(_name, ref fields) => {
          let is_present = match fields.first() {
            Some(Value::Bool(b)) => *b,
            _ => {
              return Err("UnwrapOptional: field 0 (is_present) is not a Bool".into());
            }
          };
          if !is_present {
            render_parts_and_abort(
              parts,
              values,
              unwind_cleanup(mem_manager, ir_module, struct_field_counts),
            );
          }
          // Extract the value (field 1)
          let value = fields.get(1).cloned().unwrap_or_else(|| {
            ice!("UnwrapOptional: value field (index 1) missing from optional struct");
          });
          values.insert(*dst, value);
          Ok(())
        }
        _ => Err(
          format!(
            "UnwrapOptional: expected optional or struct value, got {:?}",
            struct_val
          )
          .into(),
        ),
      }
    }

    // ========== Bitcast ==========
    Instruction::Bitcast { dst, src, to_ty } => {
      let src_val = values
        .get(src)
        .ok_or_else(|| format!("Bitcast: source value {} not found", src.0))?
        .clone();

      // Reinterpret the bits as a different type
      let result = match (&src_val, to_ty) {
        // f64 -> u64 (reinterpret float bits as integer)
        (Value::Float(f), IrType::U64) => Value::Uint(f.to_bits()),
        // f64 -> i64 (reinterpret float bits as signed integer)
        (Value::Float(f), IrType::I64) => Value::Int(f.to_bits() as i64),
        // u64 -> f64 (reinterpret integer bits as float)
        (Value::Uint(u), IrType::F64) => Value::Float(f64::from_bits(*u)),
        // i64 -> f64 (reinterpret signed integer bits as float)
        (Value::Int(i), IrType::F64) => Value::Float(f64::from_bits(*i as u64)),
        // f32 -> u32
        (Value::Float(f), IrType::U32) => Value::Uint((*f as f32).to_bits() as u64),
        // u32 -> f32
        (Value::Uint(u), IrType::F32) => Value::Float(f32::from_bits(*u as u32) as f64),
        // Signed -> unsigned same-width reinterpretation (two's complement bit pattern).
        (Value::Int(i), IrType::U64) => Value::Uint(*i as u64),
        (Value::Int(i), IrType::U32) => Value::Uint((*i as u32) as u64),
        (Value::Int(i), IrType::Char) => Value::Uint((*i as u32) as u64),
        (Value::Uint(u), IrType::U32) => Value::Uint(*u as u32 as u64),
        (Value::Uint(u), IrType::Char) => Value::Uint(*u as u32 as u64),
        (Value::Int(i), IrType::U16) => Value::Uint((*i as u16) as u64),
        (Value::Int(i), IrType::U8) => Value::Uint((*i as u8) as u64),
        // Unsigned -> signed same-width reinterpretation (two's complement bit pattern).
        (Value::Uint(u), IrType::I64) => Value::Int(*u as i64),
        (Value::Uint(u), IrType::I32) => Value::Int((*u as u32) as i32 as i64),
        (Value::Uint(u), IrType::I16) => Value::Int((*u as u16) as i16 as i64),
        (Value::Uint(u), IrType::I8) => Value::Int((*u as u8) as i8 as i64),
        // Pointer to integer and back
        (Value::Pointer(addr), IrType::I64 | IrType::U64) => Value::Uint(*addr),
        (Value::Uint(u), IrType::Ptr(_)) => Value::Pointer(*u),
        (Value::Int(i), IrType::Ptr(_)) => Value::Pointer(*i as u64),
        // Pointer to a same-width pointer-shaped type (a reference value or a
        // typed pointer): the address is the value, so this is an identity
        // reinterpretation (LDP-0003 §3.1.4).
        (Value::Pointer(addr), IrType::Ptr(_) | IrType::Reference { .. }) => Value::Pointer(*addr),
        // Same type - just copy
        _ => {
          return Err(
            format!(
              "Bitcast: unsupported conversion from {:?} to {:?}",
              src_val, to_ty
            )
            .into(),
          );
        }
      };
      values.insert(*dst, result);
      Ok(())
    }

    // ========== Error Stack Operations ==========
    Instruction::PushError { message } => {
      let msg = match values.get(message) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Struct(name, fields)) if name == "text" => {
          extract_value_string(&Value::Struct(name.clone(), fields.clone()), mem_manager)
        }
        Some(val @ Value::Pointer(_)) => extract_value_string(val, mem_manager),
        other => format!("{:?}", other),
      };
      error_stack.push(msg);
      Ok(())
    }
    Instruction::PopError { dst } => {
      let msg = if let Some(msg) = error_stack.pop() {
        msg
      } else {
        "Nothing".to_string()
      };
      // Return as a text struct. Allocate through the memory manager so the
      // buffer has a region `__lale_free_pointer` can release (a raw allocation
      // log entry alone leaks: freeing checks `release_owned`).
      let byte_len = msg.len() as u64;
      let ptr = mem_manager.alloc_raw((byte_len + 1) as usize);
      for (i, byte) in msg.as_bytes().iter().enumerate() {
        mem_manager.store(ptr + i as i64, Value::Int(*byte as i64))?;
      }
      values.insert(
        *dst,
        Value::Struct(
          "text".to_string(),
          vec![
            Value::Pointer(ptr as u64),
            Value::Uint(byte_len),
            Value::Uint(msg.chars().count() as u64),
          ],
        ),
      );
      Ok(())
    }
    Instruction::ErrorCount { dst } => {
      values.insert(*dst, Value::Int(error_stack.len() as i64));
      Ok(())
    }
    Instruction::DrainErrors {
      to_stderr,
      prefix,
      timestamp,
    } => {
      use std::io::Write;
      let write_msg = |msg: &str| {
        let output: &mut dyn Write = if *to_stderr {
          &mut std::io::stderr()
        } else {
          &mut std::io::stdout()
        };
        let line = match (prefix, *timestamp) {
          (Some(p), true) => format!("{}{}\t{}\n", p, system_timestamp_utc(), msg),
          (Some(p), false) => format!("{}{}\n", p, msg),
          (None, true) => format!("{}\t{}\n", system_timestamp_utc(), msg),
          (None, false) => format!("{}\n", msg),
        };
        // Best-effort: if writing the error report fails, there is nothing left to do.
        let _ = output.write_all(line.as_bytes());
        let _ = output.flush();
      };
      if error_stack.is_empty() {
        write_msg("Nothing");
      } else {
        while let Some(msg) = error_stack.pop() {
          write_msg(&msg);
        }
      }
      Ok(())
    }

    // Branch and return instructions are handled at block level, not here
    Instruction::Br { .. }
    | Instruction::CondBr { .. }
    | Instruction::Ret { .. }
    | Instruction::RetVoid => {
      Ok(()) // These should be handled in execute_block()
    }
  }
}

// Link against libc for C functions
#[link(name = "c")]
unsafe extern "C" {
  fn puts(s: *const i8) -> i32;
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::ir::{IrBuilder, Linkage};

  /// A static payload belongs to the program, not to any value that copied it.
  /// Releasing it would destroy a global's initialiser (LDP-0003 §3.1.2).
  #[test]
  fn release_owned_refuses_static_buffers() {
    let mut mem = MemoryManager::new();
    let heap = 0x1000_i64;
    let stat = 0x2000_i64;
    for (base, storage) in [(heap, Storage::Heap), (stat, Storage::Static)] {
      mem.regions.insert(
        base,
        MemoryRegion {
          base_address: base,
          size: 8,
          fields: HashMap::new(),
          storage,
        },
      );
    }

    assert!(
      !mem.release_owned(stat),
      "a static buffer must never be released"
    );
    assert!(
      mem.regions.contains_key(&stat),
      "the static region must survive release"
    );
    assert!(mem.release_owned(heap), "a heap buffer is released");
    assert!(!mem.regions.contains_key(&heap));
    assert!(
      mem.release_owned(0x3000),
      "an untracked pointer carries no bookkeeping to keep"
    );
  }

  /// A clone owns its own buffer: a deep copy is not a descriptor copy.
  #[test]
  fn deep_copy_allocates_an_independent_text_buffer() {
    let mut mem = MemoryManager::new();
    let base = mem
      .alloc_null_terminated_string("hello")
      .expect("allocate text payload");
    let original = Value::Struct(
      "text".to_string(),
      vec![Value::Pointer(base as u64), Value::Int(5), Value::Int(5)],
    );

    let copy = deep_copy_value(&original, &mut mem).expect("deep copy");
    let copy_base = match &copy {
      Value::Struct(_, fields) => match fields.first() {
        Some(Value::Pointer(addr)) => *addr,
        other => panic!("copied text must start with a pointer, got {other:?}"),
      },
      other => panic!("copied text must be a struct, got {other:?}"),
    };

    assert_ne!(
      copy_base, base as u64,
      "a clone must own a freshly allocated buffer"
    );
    assert_eq!(extract_value_string(&copy, &mem), "hello");
    assert_eq!(extract_value_string(&original, &mem), "hello");
  }

  /// Destroy walks nested aggregates and releases only what the program owns.
  #[test]
  fn destroy_releases_heap_buffers_recursively_but_never_static() {
    let mut mem = MemoryManager::new();
    let heap = mem
      .alloc_null_terminated_string("heap")
      .expect("allocate text payload");
    let static_base = 0x7fff_0000_0000_0000_i64;
    mem.regions.insert(
      static_base,
      MemoryRegion {
        base_address: static_base,
        size: 16,
        fields: HashMap::new(),
        storage: Storage::Static,
      },
    );

    let heap_text = Value::Struct("text".to_string(), vec![Value::Pointer(heap as u64)]);
    let static_text = Value::Struct("text".to_string(), vec![Value::Pointer(static_base as u64)]);
    let nested = Value::Struct(
      "Pair".to_string(),
      vec![
        heap_text,
        Value::Optional {
          is_some: true,
          value: Box::new(static_text),
        },
      ],
    );

    destroy_value(&nested, &mut mem);

    assert!(
      !mem.regions.contains_key(&heap),
      "a heap-owned payload must be released"
    );
    assert!(
      mem.regions.contains_key(&static_base),
      "a static payload must survive destruction"
    );
  }

  /// Destroying a descriptor releases only the payload the program owns, and
  /// clears the field so a second destroy is harmless.
  #[test]
  fn destroy_descriptor_releases_only_owned_payloads() {
    let mut mem = MemoryManager::new();
    let heap = mem
      .alloc_null_terminated_string("payload")
      .expect("allocate payload");
    let static_base = 0x7fff_0000_0000_0000_i64;
    mem.regions.insert(
      static_base,
      MemoryRegion {
        base_address: static_base,
        size: 16,
        fields: HashMap::new(),
        storage: Storage::Static,
      },
    );

    let heap_descriptor = 0x1000_i64;
    let static_descriptor = 0x2000_i64;
    for (descriptor, payload) in [(heap_descriptor, heap), (static_descriptor, static_base)] {
      mem.regions.insert(
        descriptor,
        MemoryRegion {
          base_address: descriptor,
          size: 32,
          fields: HashMap::from([(0, Value::Pointer(payload as u64))]),
          storage: Storage::Stack,
        },
      );
    }

    destroy_descriptor(&mut mem, heap_descriptor).expect("destroy heap descriptor");
    assert!(
      !mem.regions.contains_key(&heap),
      "a heap payload must be released"
    );
    assert!(matches!(mem.load(heap_descriptor), Value::Pointer(0)));

    destroy_descriptor(&mut mem, static_descriptor).expect("destroy static descriptor");
    assert!(
      mem.regions.contains_key(&static_base),
      "a static payload must survive"
    );

    // Destroying the same descriptor again releases nothing.
    destroy_descriptor(&mut mem, heap_descriptor).expect("second destroy");
  }

  /// A zero-product array stores a null `ptr` word and owns no payload
  /// (LDP-0003 §4.2.4). The destructor must treat the memory model's zero word as
  /// "nothing to release" instead of failing.
  #[test]
  fn destroy_descriptor_treats_a_null_payload_as_no_payload() {
    let mut mem = MemoryManager::new();
    for (descriptor, word) in [
      (0x3000_i64, Value::Int(0)),
      (0x4000_i64, Value::Uint(0)),
      (0x5000_i64, Value::Null),
    ] {
      mem.regions.insert(
        descriptor,
        MemoryRegion {
          base_address: descriptor,
          size: 32,
          fields: HashMap::from([(0, word)]),
          storage: Storage::Stack,
        },
      );
      destroy_descriptor(&mut mem, descriptor).expect("destroy an empty descriptor");
    }
  }

  /// The Move and Destroy instructions run through the interpreter.
  #[test]
  fn move_and_destroy_execute() {
    let mut builder = IrBuilder::new("ownership");
    builder.start_function("main", IrType::I64, Linkage::Internal);
    let src = builder.const_int(IrType::I64, 7);
    let moved = builder.move_value(src, IrType::I64);
    builder.destroy(src, IrType::I64);
    builder.destroy(moved, IrType::I64);
    let result = builder.const_int(IrType::I64, 1);
    builder.ret(result);
    let module = builder.build();

    let func = &module.functions[0];
    let mut mem = MemoryManager::new();
    let mut error_stack = Vec::new();
    let parent_values = HashMap::new();
    let struct_field_counts = HashMap::new();
    let value = execute_function_with_args(
      &module,
      func,
      &[],
      &parent_values,
      &mut mem,
      &struct_field_counts,
      &mut error_stack,
      None,
      None,
    )
    .expect("move/destroy execution failed");
    assert!(matches!(value, Value::Int(1)));
  }

  /// Build a one-function module that returns `round_half_away_from_zero(n, 1000)`
  /// for a constant `n`, execute it, and return the integer result. This drives
  /// the real IR instructions (arithmetic shift, multiply, add, divide) through
  /// the interpreter rather than re-implementing the rounding in Rust.
  fn eval_round(input: i64) -> i64 {
    let mut builder = IrBuilder::new("round_test");
    builder.start_function("round", IrType::I64, Linkage::Internal);
    let n = builder.const_int(IrType::I64, input);
    let rounded = builder.round_half_away_from_zero(n, 1000);
    builder.ret(rounded);
    let module = builder.build();

    let func = &module.functions[0];
    let mut mem = MemoryManager::new();
    let mut error_stack = Vec::new();
    let parent_values = HashMap::new();
    let struct_field_counts = HashMap::new();
    let result = match execute_function_with_args(
      &module,
      func,
      &[],
      &parent_values,
      &mut mem,
      &struct_field_counts,
      &mut error_stack,
      None,
      None,
    ) {
      Ok(v) => v,
      Err(e) => panic!("round_half_away_from_zero execution failed: {e}"),
    };
    match result {
      Value::Int(v) => v,
      other => panic!("expected integer result, got {other:?}"),
    }
  }

  #[test]
  fn test_round_half_away_from_zero() {
    // Non-negative: round half up.
    assert_eq!(eval_round(0), 0);
    assert_eq!(eval_round(499), 0);
    assert_eq!(eval_round(500), 1);
    assert_eq!(eval_round(1499), 1);
    assert_eq!(eval_round(1500), 2);
    assert_eq!(eval_round(2000), 2);
    // Negative: round half away from zero — keeps the sign visible.
    assert_eq!(eval_round(-1), 0);
    assert_eq!(eval_round(-499), 0);
    assert_eq!(eval_round(-500), -1);
    assert_eq!(eval_round(-1000), -1);
    assert_eq!(eval_round(-1400), -1);
    assert_eq!(eval_round(-1500), -2);
    assert_eq!(eval_round(-2000), -2);
  }

  // ==================== Checked arithmetic helpers ====================

  #[test]
  fn test_checked_signed_add_ok() {
    assert_eq!(
      checked_signed_arith(&IrType::I8, 100, 27, CheckedArithOp::Add).unwrap(),
      127
    );
  }

  #[test]
  fn test_checked_signed_add_overflow() {
    assert!(checked_signed_arith(&IrType::I8, 127, 1, CheckedArithOp::Add).is_err());
  }

  #[test]
  fn test_checked_signed_sub_underflow() {
    assert!(checked_signed_arith(&IrType::I8, -128, 1, CheckedArithOp::Sub).is_err());
  }

  #[test]
  fn test_checked_signed_mul_overflow() {
    assert!(checked_signed_arith(&IrType::I8, 64, 2, CheckedArithOp::Mul).is_err());
  }

  #[test]
  fn test_checked_signed_neg_min_overflow() {
    assert!(checked_signed_arith(&IrType::I64, i64::MIN, 0, CheckedArithOp::Neg).is_err());
  }

  #[test]
  fn test_checked_unsigned_add_overflow() {
    assert!(checked_unsigned_arith(&IrType::U8, 255, 1, CheckedArithOp::Add).is_err());
  }

  #[test]
  fn test_checked_unsigned_mul_overflow() {
    assert!(checked_unsigned_arith(&IrType::U8, 16, 16, CheckedArithOp::Mul).is_err());
  }

  #[test]
  fn test_checked_unsigned_sub_underflow() {
    assert!(checked_unsigned_arith(&IrType::U8, 0, 1, CheckedArithOp::Sub).is_err());
  }

  #[test]
  fn test_checked_binary_mixed_tag_signed_ty() {
    // A same-width `as i64` on a u64 value is an IR bitcast and can leave the
    // runtime tag as Uint while the declared type is signed. The checked path
    // must interpret by declared type, not by tag.
    let result = checked_binary(
      &IrType::I64,
      &Value::Uint(3),
      &Value::Int(1),
      CheckedArithOp::Sub,
    )
    .unwrap();
    assert!(matches!(result, Value::Int(2)));
  }

  #[test]
  fn test_checked_neg_value_ok() {
    let result = checked_neg_value(&IrType::I8, &Value::Int(5)).unwrap();
    assert!(matches!(result, Value::Int(-5)));
  }

  /// The FFI text scan counts code points by leading bytes and returns the
  /// number of bytes they occupy, then requires a terminator there
  /// (LDP-0003 §3.3.2). "héllo" is five code points in six bytes.
  #[test]
  fn ffi_text_scan_counts_leading_bytes() {
    let mut mem = MemoryManager::new();
    let module = Module::new("test");
    let base = mem
      .alloc_bytes_copy(b"h\xC3\xA9llo\0")
      .expect("allocate a terminated UTF-8 buffer");
    assert_eq!(
      ffi_text_scan_bytes(&mut mem, &module, &HashMap::new(), base, 0, 5),
      6
    );
  }

  /// A zero-count text return reads no byte, so a null pointer is acceptable
  /// (the `n == 0` rule of LDP-0003 §3.3.2).
  #[test]
  fn ffi_text_scan_zero_count_dereferences_nothing() {
    let mut mem = MemoryManager::new();
    let module = Module::new("test");
    assert_eq!(
      ffi_text_scan_bytes(&mut mem, &module, &HashMap::new(), 0, 0, 0),
      0
    );
  }

  /// A missing `Ret` operand is an internal error, not a silent `None` that the
  /// caller turns into a default return value (silent-errors audit, HIGH).
  #[test]
  fn block_execution_rejects_a_missing_return_value() {
    let module = Module::new_empty("test");
    let mut block = BasicBlock::new(BlockId::new(0), "entry");
    block.push(Instruction::Ret {
      val: ValueId::new(7),
    });
    let mut values = HashMap::new();
    let mut mem = MemoryManager::new();
    let mut error_stack = Vec::new();

    let result = execute_block_with_return(
      &module,
      &block,
      &mut values,
      &mut mem,
      &HashMap::new(),
      &mut error_stack,
    );
    assert!(
      result.is_err(),
      "a missing Ret operand must fail instead of returning a default"
    );
  }

  /// An unexpected branch-condition type is a runtime error, not `false`.
  #[test]
  fn block_execution_rejects_a_non_boolean_branch_condition() {
    let module = Module::new_empty("test");
    let mut block = BasicBlock::new(BlockId::new(0), "entry");
    block.push(Instruction::CondBr {
      cond: ValueId::new(1),
      then_block: BlockId::new(0),
      else_block: BlockId::new(0),
    });
    let mut values = HashMap::new();
    values.insert(ValueId::new(1), Value::Float(1.0));
    let mut mem = MemoryManager::new();
    let mut error_stack = Vec::new();

    let result = execute_block_with_return(
      &module,
      &block,
      &mut values,
      &mut mem,
      &HashMap::new(),
      &mut error_stack,
    );
    assert!(
      result.is_err(),
      "a float branch condition must fail instead of taking the else path"
    );
  }

  /// A failing non-call instruction propagates its error out of the block.
  #[test]
  fn block_execution_propagates_a_non_call_instruction_error() {
    let module = Module::new_empty("test");
    let mut block = BasicBlock::new(BlockId::new(0), "entry");
    block.push(Instruction::Add {
      dst: ValueId::new(2),
      lhs: ValueId::new(0),
      rhs: ValueId::new(1),
    });
    let mut values = HashMap::new();
    values.insert(ValueId::new(0), Value::Bool(true));
    values.insert(ValueId::new(1), Value::Bool(false));
    let mut mem = MemoryManager::new();
    let mut error_stack = Vec::new();

    let result = execute_block_with_return(
      &module,
      &block,
      &mut values,
      &mut mem,
      &HashMap::new(),
      &mut error_stack,
    );
    assert!(
      result.is_err(),
      "an Add type mismatch must propagate instead of being printed and ignored"
    );
  }
}

#[cfg(test)]
mod lexicon_runtime_tests {
  use super::*;
  use crate::ir::{Instruction, IrType, Module, ValueId};

  fn fresh_slot(mem: &mut MemoryManager) -> i64 {
    let slot = mem.alloc_raw(crate::lexicon::DESCRIPTOR_SIZE);
    LexiconState::empty()
      .write_to(mem, slot)
      .expect("empty descriptor");
    slot
  }

  fn run(
    module: &Module,
    instr: &Instruction,
    values: &mut HashMap<ValueId, Value>,
    mem: &mut MemoryManager,
    errors: &mut Vec<String>,
  ) {
    execute_instruction_with_memory(module, instr, values, mem, &HashMap::new(), errors)
      .expect("lexicon instruction must succeed");
  }

  fn assert_invariants(state: &LexiconState) {
    assert!(state.live <= state.used);
    assert!(state.used <= state.entries_capacity);
    assert!(state.used - state.live <= state.live + crate::lexicon::SMALL_LIMIT);
    if state.live <= crate::lexicon::SMALL_LIMIT {
      assert_eq!(state.used, state.live);
      assert_eq!(state.index, 0);
      assert_eq!(state.index_used, 0);
    } else {
      assert_ne!(state.index, 0);
      assert!(state.index_capacity.is_power_of_two());
      assert!(state.index_capacity >= 2 * state.live);
      assert!(state.index_used >= state.live);
      assert!(state.index_used <= state.index_capacity / 2);
    }
  }

  /// LDP-0005 IV-5: an entry buffer for a value type with `align(T) = 16`
  /// must be allocated on a 16-byte boundary. No 1.0.0 IR type has natural
  /// alignment 16, so this exercises the allocator contract directly at the
  /// alignment the lexicon entry buffer requests.
  #[test]
  fn entry_buffer_allocation_honours_16_byte_alignment() {
    let mut mem = MemoryManager::new();
    let alignment = crate::lexicon::entry_alignment(16);
    assert_eq!(alignment, 16);
    let base = mem.alloc_raw_aligned(64, alignment);
    assert_eq!(
      (base as usize) % alignment,
      0,
      "an over-aligned lexicon entry buffer must honour align(T) = 16"
    );
    release_buffer(&mut mem, base);
  }

  #[test]
  fn instruction_family_round_trips_through_interpreter() {
    let module = Module::new_empty("lexicon_runtime");
    let mut mem = MemoryManager::new();
    let mut errors = Vec::new();
    let slot = fresh_slot(&mut mem);
    let slot2 = fresh_slot(&mut mem);
    let container = ValueId::new(1);
    let key_id = ValueId::new(2);
    let value_id = ValueId::new(3);
    let mut values = HashMap::new();
    values.insert(container, Value::Pointer(slot as u64));
    values.insert(key_id, Value::String("alpha".to_string()));
    values.insert(value_id, Value::Int(42));

    run(
      &module,
      &Instruction::LexiconSet {
        dst: ValueId::new(0),
        container,
        key: key_id,
        value: value_id,
        value_ty: IrType::I64,
      },
      &mut values,
      &mut mem,
      &mut errors,
    );
    assert!(matches!(
      values.get(&ValueId::new(0)),
      Some(Value::Bool(true))
    ));

    run(
      &module,
      &Instruction::LexiconExists {
        dst: ValueId::new(4),
        container,
        key: key_id,
        value_ty: IrType::I64,
      },
      &mut values,
      &mut mem,
      &mut errors,
    );
    assert!(matches!(
      values.get(&ValueId::new(4)),
      Some(Value::Bool(true))
    ));

    run(
      &module,
      &Instruction::LexiconGet {
        dst: ValueId::new(5),
        container,
        key: key_id,
        value_ty: IrType::I64,
      },
      &mut values,
      &mut mem,
      &mut errors,
    );
    match values.get(&ValueId::new(5)) {
      Some(Value::Optional {
        is_some: true,
        value,
      }) => assert!(matches!(value.as_ref(), Value::Int(42))),
      other => panic!("expected a present optional 42, got {other:?}"),
    }

    for (dst, expected) in [(6u32, 1u64), (7, 1)] {
      let instr = if dst == 6 {
        Instruction::LexiconElements {
          dst: ValueId::new(dst),
          container,
        }
      } else {
        Instruction::LexiconSlotCount {
          dst: ValueId::new(dst),
          container,
        }
      };
      run(&module, &instr, &mut values, &mut mem, &mut errors);
      assert!(matches!(
        values.get(&ValueId::new(dst)),
        Some(Value::Uint(value)) if *value == expected
      ));
    }

    values.insert(ValueId::new(20), Value::Int(0));
    run(
      &module,
      &Instruction::LexiconEntryAt {
        dst: ValueId::new(8),
        container,
        slot: ValueId::new(20),
        value_ty: IrType::I64,
      },
      &mut values,
      &mut mem,
      &mut errors,
    );
    match values.get(&ValueId::new(8)) {
      Some(Value::Struct(name, fields)) => {
        assert_eq!(name, "lexicon_entry");
        assert!(matches!(fields[0], Value::Bool(true)));
        assert!(matches!(fields[2], Value::Int(42)));
      }
      other => panic!("expected an entry struct, got {other:?}"),
    }

    // Deep copy -> fresh descriptor with the same content.
    run(
      &module,
      &Instruction::LexiconCopy {
        dst: ValueId::new(9),
        container,
        value_ty: IrType::I64,
      },
      &mut values,
      &mut mem,
      &mut errors,
    );
    let copied = values
      .get(&ValueId::new(9))
      .cloned()
      .expect("copied descriptor");
    mem
      .store_value(slot2, &copied, &IrType::text_lexicon(IrType::I64), &module)
      .expect("store copied descriptor");
    values.insert(ValueId::new(10), Value::Pointer(slot2 as u64));
    run(
      &module,
      &Instruction::LexiconEqual {
        dst: ValueId::new(11),
        lhs: container,
        rhs: ValueId::new(10),
        value_ty: IrType::I64,
      },
      &mut values,
      &mut mem,
      &mut errors,
    );
    assert!(matches!(
      values.get(&ValueId::new(11)),
      Some(Value::Bool(true))
    ));

    run(
      &module,
      &Instruction::LexiconRemove {
        dst: ValueId::new(12),
        container,
        key: key_id,
        value_ty: IrType::I64,
      },
      &mut values,
      &mut mem,
      &mut errors,
    );
    assert!(matches!(
      values.get(&ValueId::new(12)),
      Some(Value::Bool(true))
    ));
    assert!(errors.is_empty());
    let state = LexiconState::from_memory(&mem, slot);
    assert_eq!(state.live, 0);
    assert_invariants(&state);

    // Removing a missing key is reported through the error stack, not a panic.
    run(
      &module,
      &Instruction::LexiconRemove {
        dst: ValueId::new(13),
        container,
        key: key_id,
        value_ty: IrType::I64,
      },
      &mut values,
      &mut mem,
      &mut errors,
    );
    assert!(matches!(
      values.get(&ValueId::new(13)),
      Some(Value::Bool(false))
    ));
    assert!(errors.iter().any(|message| message.contains("key absent")));

    // Typed Destroy releases both buffers and leaves the empty descriptor.
    values.insert(ValueId::new(14), Value::Pointer(slot2 as u64));
    run(
      &module,
      &Instruction::Destroy {
        value: ValueId::new(14),
        ty: IrType::text_lexicon(IrType::I64),
      },
      &mut values,
      &mut mem,
      &mut errors,
    );
    let destroyed = LexiconState::from_memory(&mem, slot2);
    assert_eq!(destroyed.live, 0);
    assert_eq!(destroyed.entries, 0);
    assert_eq!(destroyed.index, 0);

    release_buffer(&mut mem, slot);
    release_buffer(&mut mem, slot2);
  }

  #[test]
  fn index_growth_and_removal_compaction_through_helpers() {
    let module = Module::new_empty("lexicon_grow");
    let mut mem = MemoryManager::new();
    let slot = fresh_slot(&mut mem);
    let counts = HashMap::new();
    for i in 0..20u32 {
      let key_text = format!("k{i}");
      let key = Value::String(key_text.clone());
      let value = Value::Int(i as i64);
      let ok = lexicon_insert_or_assign(
        &mut mem,
        &module,
        &counts,
        slot,
        &IrType::I64,
        key_text.as_bytes(),
        &key,
        &value,
      )
      .expect("insert");
      assert!(ok);
      let state = LexiconState::from_memory(&mem, slot);
      assert_invariants(&state);
    }
    let state = LexiconState::from_memory(&mem, slot);
    assert_eq!(state.live, 20);
    assert_eq!(state.index_capacity, 64);
    assert_eq!(state.index_used, 20);

    // Removing 12 entries drops live to 8: small mode compacts and frees the
    // index while keeping entries_capacity.
    for i in 0..12u32 {
      let key_text = format!("k{i}");
      let ok = lexicon_remove_entry(
        &mut mem,
        &module,
        &counts,
        slot,
        &IrType::I64,
        key_text.as_bytes(),
      )
      .expect("remove");
      assert!(ok);
    }
    let state = LexiconState::from_memory(&mem, slot);
    assert_eq!(state.live, 8);
    assert_eq!(state.used, 8);
    assert_eq!(state.entries_capacity, 32);
    assert_eq!(state.index, 0);
    assert_invariants(&state);

    for i in 0..20u32 {
      let key_text = format!("k{i}");
      let hash = lexicon_hash_bytes(key_text.as_bytes()).expect("hash");
      let (value_offset, record_size) = lexicon_entry_layout(&module, &IrType::I64);
      let slot_found = lexicon_find_slot(
        &mem,
        &state,
        &module,
        &counts,
        value_offset,
        record_size,
        key_text.as_bytes(),
        hash,
      )
      .expect("lookup");
      if i < 12 {
        assert!(slot_found.is_none(), "k{i} must be removed");
      } else {
        let slot_index = slot_found.expect("remaining key must be found");
        let address = lexicon_entry_address(&state, record_size, slot_index);
        let stored = load_value_at(address + value_offset, &IrType::I64, &mem, &counts, &module)
          .expect("load value");
        assert!(matches!(stored, Value::Int(value) if value == i as i64));
      }
    }

    lexicon_destroy(&mut mem, &module, &counts, slot, &IrType::I64).expect("destroy");
    release_buffer(&mut mem, slot);
  }

  #[test]
  fn insertion_allocation_failure_is_atomic_through_interpreter() {
    let module = Module::new_empty("lexicon_alloc");
    let mut mem = MemoryManager::new();
    let slot = fresh_slot(&mut mem);
    let counts = HashMap::new();
    for i in 0..8u32 {
      let key_text = format!("k{i}");
      let key = Value::String(key_text.clone());
      let value = Value::Int(i as i64);
      assert!(
        lexicon_insert_or_assign(
          &mut mem,
          &module,
          &counts,
          slot,
          &IrType::I64,
          key_text.as_bytes(),
          &key,
          &value,
        )
        .expect("insert")
      );
    }
    let before = LexiconState::from_memory(&mem, slot);
    let regions_before = mem.regions.len();

    // The 8 -> 9 transition needs two allocations: the entry buffer and the
    // index. Failing the second must release the first and leave the table
    // observably unchanged.
    arm_alloc_failure(2);
    let key_text = "k8";
    let key = Value::String(key_text.to_string());
    let value = Value::Int(8);
    let ok = lexicon_insert_or_assign(
      &mut mem,
      &module,
      &counts,
      slot,
      &IrType::I64,
      key_text.as_bytes(),
      &key,
      &value,
    )
    .expect("insert attempt");
    assert!(!ok, "the second allocation must fail");
    let after = LexiconState::from_memory(&mem, slot);
    assert_eq!(after.live, before.live);
    assert_eq!(after.used, before.used);
    assert_eq!(after.entries, before.entries);
    assert_eq!(after.entries_capacity, before.entries_capacity);
    assert_eq!(after.index, before.index);
    assert_eq!(after.index_capacity, before.index_capacity);
    assert_eq!(mem.regions.len(), regions_before, "no buffer may leak");

    // Without the cap the same insertion succeeds.
    let ok = lexicon_insert_or_assign(
      &mut mem,
      &module,
      &counts,
      slot,
      &IrType::I64,
      key_text.as_bytes(),
      &key,
      &value,
    )
    .expect("insert");
    assert!(ok);
    let state = LexiconState::from_memory(&mem, slot);
    assert_eq!(state.live, 9);
    assert_invariants(&state);

    lexicon_destroy(&mut mem, &module, &counts, slot, &IrType::I64).expect("destroy");
    release_buffer(&mut mem, slot);
  }
}
